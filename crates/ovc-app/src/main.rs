//! MarkCam — desktop GUI (egui/eframe).
//!
//! Capture runs on a background thread so a slow camera never stalls the UI. The UI thread
//! re-runs the GPU effect chain on the most recent frame every repaint, so effect sliders
//! respond instantly and the preview stays smooth regardless of camera frame rate.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod library;
mod settings;
mod theme;
mod active;
mod audio;
mod autostart;

/// A build to share with everyone (MARKCAM_PUBLIC=1 at build time): the VB-CABLE name kept
/// visible on the microphone, and a daily look for a newer release.
pub const PUBLIC: bool = option_env!("MARKCAM_PUBLIC").is_some();

/// What the system asks before an admin step (in "confirm the … prompt").
const ADMIN_PROMPT: &str = if cfg!(windows) { "Windows prompt" } else { "password prompt" };

/// Show a folder in the file manager.
fn open_folder(dir: &Path) {
    let opener = if cfg!(windows) { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(opener).arg(dir).spawn();
}
mod banner;
mod camctl;
mod classtools;
mod crashlog;
mod boost;
mod maker;
mod nametag;
mod ipcam;
mod link;
mod screen;
mod selfupdate;
mod tools;
mod vbg;
mod vcam;
mod video;
mod voice;
mod words;
mod rewards;
mod hotkeys;
mod card;
mod groups;
mod sounds;
mod wheel;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use eframe::egui;
use ovc_capture::{list_cameras, CamMode, CameraInfo, CameraSource, CaptureSource, TestPatternSource};
use ovc_core::{PixelFormat, VideoFormat};
use ovc_effects::{
    builtin::{BackgroundBlur, ChromaKey, ColorGrade},
    anim::AnimKind,
    cpu::{Filter, Look, Warp, WarpKind},
    Effect,
};
use ovc_gpu::{EffectChain, GpuContext, OutputMode};

/// What the capture thread should produce. `Send` (just numbers).
#[derive(Clone, PartialEq)]
enum Spec {
    Test,
    Camera { idx: u32, w: u32, h: u32, fps: u32 },
    /// A screen area (or the whole screen), in physical pixels.
    Screen(screen::Area),
    /// A video file, looping.
    Media(PathBuf),
    /// A web link (YouTube, Twitch… live or not), with sound, at most this many lines.
    Link(String, u32),
    /// An IP camera or a phone's camera app, by its stream address.
    IpCam(String),
}

/// What the capture thread reports back about the currently open source.
#[derive(Clone)]
struct CamStatus {
    negotiated: VideoFormat,
    modes: Vec<CamMode>,
}

/// Background capture: builds the source on its own thread (nokhwa `Camera` is !Send, so it
/// is never moved across threads), publishes the latest RGBA frame, the measured capture
/// fps, and the device's negotiated format + supported modes.
struct Capture {
    latest: Arc<Mutex<Option<(u64, u32, u32, Arc<[u8]>)>>>,
    spec: Arc<Mutex<Spec>>,
    gen: Arc<AtomicU64>,
    run: Arc<AtomicBool>,
    err: Arc<Mutex<Option<String>>>,
    status: Arc<Mutex<Option<CamStatus>>>,
    cam_fps: Arc<Mutex<f32>>,
    handle: Option<JoinHandle<()>>,
}

impl Capture {
    /// `ui` is woken whenever a new frame lands, so the UI repaints at the camera rate
    /// instead of polling.
    fn start(ui: egui::Context, fx: Arc<Mutex<Fx>>) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let spec = Arc::new(Mutex::new(Spec::Test));
        let gen = Arc::new(AtomicU64::new(1));
        let run = Arc::new(AtomicBool::new(true));
        let err = Arc::new(Mutex::new(None));
        let status = Arc::new(Mutex::new(None));
        let cam_fps = Arc::new(Mutex::new(0.0));
        let handle = thread::spawn({
            let (latest, spec, gen, run, err, status, cam_fps) = (
                latest.clone(),
                spec.clone(),
                gen.clone(),
                run.clone(),
                err.clone(),
                status.clone(),
                cam_fps.clone(),
            );
            move || worker(latest, spec, gen, run, err, status, cam_fps, ui, fx)
        });
        Capture { latest, spec, gen, run, err, status, cam_fps, handle: Some(handle) }
    }

    fn set(&self, s: Spec) {
        *self.spec.lock().unwrap() = s;
        self.gen.fetch_add(1, Ordering::SeqCst);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.run.store(false, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn build_source(spec: &Spec) -> anyhow::Result<Box<dyn CaptureSource>> {
    match spec {
        Spec::Test => Ok(Box::new(TestPatternSource::new(1280, 720, 30, 1))),
        &Spec::Camera { idx, w, h, fps } => {
            let req = VideoFormat { format: PixelFormat::Rgba8, width: w, height: h, fps_num: fps, fps_den: 1 };
            Ok(Box::new(CameraSource::open(idx, req)?))
        }
        Spec::Screen(area) => Ok(Box::new(screen::ScreenSource::open(*area)?)),
        // With ffmpeg available a file plays with its sound; otherwise Media Foundation
        // (picture only).
        Spec::Media(path) if tools::ffmpeg().is_file() => Ok(Box::new(link::LinkSource::open_file(path)?)),
        Spec::Media(path) => Ok(Box::new(video::MediaSource::open(path)?)),
        Spec::Link(url, q) => Ok(Box::new(link::LinkSource::open_url(url, *q)?)),
        Spec::IpCam(url) => Ok(Box::new(ipcam::IpCamSource::open(url)?)),
    }
}

#[allow(clippy::too_many_arguments)]
fn worker(
    latest: Arc<Mutex<Option<(u64, u32, u32, Arc<[u8]>)>>>,
    spec: Arc<Mutex<Spec>>,
    gen: Arc<AtomicU64>,
    run: Arc<AtomicBool>,
    err: Arc<Mutex<Option<String>>>,
    status: Arc<Mutex<Option<CamStatus>>>,
    cam_fps: Arc<Mutex<f32>>,
    ui: egui::Context,
    fx: Arc<Mutex<Fx>>,
) {
    crashlog::picture_thread();
    // For the stall log: how long the last pass waited for the lock and ran.
    let mut last_pass = (0.0f32, 0.0f32);
    let mut cur_gen = 0u64;
    let mut src: Option<Box<dyn CaptureSource>> = None;
    let mut seq = 0u64;
    // Capture-fps measurement.
    let mut frames = 0u32;
    let mut tick = std::time::Instant::now();
    let mut last_frame: Option<std::time::Instant> = None;
    // Idle webcam: closed while nobody sees the picture (MarkCam minimized, no app using the
    // virtual camera) — the app then costs next to nothing. Checked twice a
    // second; reopened as soon as an app starts pulling frames or the window comes back.
    let mut idle = false;
    let mut unseen_since: Option<std::time::Instant> = None;
    let mut idle_check = std::time::Instant::now();
    while run.load(Ordering::SeqCst) {
        if idle_check.elapsed() >= std::time::Duration::from_millis(if idle { 200 } else { 500 }) {
            idle_check = std::time::Instant::now();
            // Webcam (and the test pattern standing in for one); never a video or link,
            // which would lose their place.
            let is_camera = matches!(*spec.lock().unwrap(), Spec::Camera { .. } | Spec::Test);
            let unseen = is_camera && {
                let mut f = fx.lock().unwrap();
                f.idle_camera && f.ui_every == 0 && !f.vcam.watched()
            };
            if unseen {
                let since = *unseen_since.get_or_insert_with(std::time::Instant::now);
                if !idle && since.elapsed() >= std::time::Duration::from_secs(2) {
                    idle = true;
                    src = None; // closes the webcam (its light goes off)
                    *cam_fps.lock().unwrap() = 0.0;
                    fx.lock().unwrap().camera_idle = true;
                }
            } else {
                unseen_since = None;
                if idle {
                    idle = false;
                    cur_gen = 0; // reopen below
                    last_frame = None;
                    fx.lock().unwrap().camera_idle = false;
                }
            }
        }
        if idle {
            thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        let g = gen.load(Ordering::SeqCst);
        if g != cur_gen {
            cur_gen = g;
            last_frame = None;
            let s = spec.lock().unwrap().clone();
            *err.lock().unwrap() = None;
            *status.lock().unwrap() = None;
            *cam_fps.lock().unwrap() = 0.0;
            frames = 0;
            tick = std::time::Instant::now();
            match build_source(&s) {
                Ok(x) => {
                    *status.lock().unwrap() =
                        Some(CamStatus { negotiated: x.format(), modes: x.modes() });
                    src = Some(x);
                }
                Err(e) => {
                    *err.lock().unwrap() = Some(e.to_string());
                    src = None;
                }
            }
        }
        match src.as_mut() {
            Some(s) => {
                let t_camera = std::time::Instant::now();
                match s.next_frame() {
                Ok(Some(f)) => {
                    seq += 1;
                    // The face tracker reads the raw frame; the pipeline makes the picture
                    // (and wakes the UI when it hands over a preview).
                    *latest.lock().unwrap() = Some((seq, f.format.width, f.format.height, f.data.clone()));
                    let t_lock = std::time::Instant::now();
                    if let Some(prev) = last_frame.replace(t_lock) {
                        let gap = (t_lock - prev).as_micros() as u64;
                        JITTER[0].fetch_max(gap, Ordering::Relaxed);
                        if gap > 40_000 {
                            JITTER[3].fetch_add(1, Ordering::Relaxed);
                        }
                        if gap > 300_000 && matches!(*spec.lock().unwrap(), Spec::Camera { .. }) {
                            crashlog::stall(gap as f32 / 1e6, (t_lock - t_camera).as_secs_f32(), last_pass.0, last_pass.1);
                        }
                    }
                    let mut guard = fx.lock().unwrap();
                    guard.in_seq = seq;
                    let t_run = std::time::Instant::now();
                    guard.run(&ui, Some((&f.data, f.format.width, f.format.height)));
                    drop(guard);
                    last_pass = ((t_run - t_lock).as_secs_f32(), t_run.elapsed().as_secs_f32());
                    JITTER[1].fetch_max((t_run - t_lock).as_micros() as u64, Ordering::Relaxed);
                    JITTER[2].fetch_max(t_run.elapsed().as_micros() as u64, Ordering::Relaxed);
                    frames += 1;
                    let dt = tick.elapsed().as_secs_f32();
                    if dt >= 0.5 {
                        *cam_fps.lock().unwrap() = frames as f32 / dt;
                        frames = 0;
                        tick = std::time::Instant::now();
                    }
                }
                Ok(None) => {
                    rerun_if_due(&fx, &ui);
                    thread::sleep(std::time::Duration::from_millis(5))
                }
                Err(e) => {
                    *err.lock().unwrap() = Some(e.to_string());
                    src = None;
                    thread::sleep(std::time::Duration::from_millis(300));
                }
                }
            }
            None => {
                rerun_if_due(&fx, &ui);
                thread::sleep(std::time::Duration::from_millis(30))
            }
        }
    }
}

/// No new frames (paused video, frozen, no camera): re-run the pipeline on the held picture
/// when settings changed or something animates on it (~30×/s at most).
fn rerun_if_due(fx: &Mutex<Fx>, ui: &egui::Context) {
    let mut fx = fx.lock().unwrap();
    let animating = fx.frozen || !fx.anims.is_empty() || fx.word.is_some() || fx.tools.active() || fx.overlays.iter().any(|o| o.on && (o.frames.len() > 1 || o.video.is_some()));
    if (fx.dirty || animating) && fx.last_run.elapsed() >= std::time::Duration::from_millis(33) {
        fx.run(ui, None);
    }
}

/// A visual composited on top of the processed frame: a picture, an animation, a video or a
/// face sticker. Placed at a normalized rectangle (fractions of the frame) and
/// alpha-blended on the CPU after the GPU chain.
/// Animated effects advance frames by their per-frame GIF delays.
struct Overlay {
    name: String,
    frames: Vec<ovc_mcam::Frame>,
    repeat: bool,
    pos: [f32; 2],  // top-left, fraction of frame
    size: [f32; 2], // base size, fraction of frame
    scale: f32,     // user multiplier on size
    /// Rotation in radians around the layer's center (freely placed layers).
    angle: f32,
    /// Width / height of the picture it was last drawn on (rotated outlines need it).
    aspect: f32,
    opacity: f32,
    on: bool,
    // animation playback
    cur: usize,
    started: std::time::Instant,
    // current frame rescaled to a pixel rect, cached by (frame index, dst w, dst h)
    cache: Vec<u8>,
    cache_key: (usize, u32, u32),
    /// Every animation frame already resized to `scaled_size` (empty = not yet), so a
    /// looping GIF is resized once, not 30 times a second.
    scaled: Vec<Vec<u8>>,
    scaled_size: (u32, u32),
    /// Face sticker (hats, glasses, beards, emoji faces; `<image>.face.json`):
    /// `(center offset, size)` in face units, where the origin is the
    /// point between the eyes, +y points down the face, and 1 unit ≈ 0.84 × eye distance.
    anchor: Option<([f32; 2], [f32; 2])>,
    /// Face sticker moved by the user from its usual place (face units; dragged on the
    /// preview: a hat a little higher, glasses a little lower).
    nudge: [f32; 2],
    /// Smoothed face pose `(cx, cy, unit, angle)` in pixels/radians, so stickers don't
    /// jitter with landmark noise.
    pose: Option<[f32; 4]>,
    /// Normalized bounding box `[x0, y0, x1, y1]` of where it was last drawn (for clicking
    /// / selecting face-following layers, whose position isn't `pos`).
    drawn: Option<[f32; 4]>,
    /// Face sticker: where it was blitted this frame `(center px, size px, angle)`, so the
    /// mirrored preview can draw it again without stepping the animation.
    last_face: Option<((f32, f32), (u32, u32), f32)>,
    /// Video layer: frames come from a background decoder instead of `frames`.
    video: Option<video::VideoStream>,
    video_seq: u64,
    /// Key out a green-screen background (for green-screen videos / images).
    remove_green: bool,
    /// Where it was loaded from (persisted so the layer comes back on the next start).
    source: Option<settings::LayerSource>,
    /// Library thumbnail key, for the layers list.
    thumb_key: Option<String>,
}

/// Make green-screen pixels transparent (and remove green spill on the edges): alpha
/// falls from 1 to 0 as green dominates red/blue by 20 → 60 levels.
fn key_out_green(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
        let excess = g - r.max(b);
        if excess > 20 && g > 60 {
            let keep = (1.0 - (excess - 20) as f32 / 40.0).clamp(0.0, 1.0);
            px[3] = (px[3] as f32 * keep) as u8;
            px[1] = r.max(b) as u8; // despill
        }
    }
}

/// The face unit relative to the distance between the eye centers: glasses ≈ 2.9 units
/// wide (≈ face width ≈ 2.4 eye distances), mouth at +1.19 units below the eyes (≈ one
/// eye distance).
const FACE_UNIT_PER_IPD: f32 = 0.84;

/// A PNG / JPG / (animated) GIF as an effect layer.
fn overlay_from_file(path: &Path) -> anyhow::Result<Overlay> {
    let mut e = ovc_mcam::load_image_effect(path)?;
    nametag::write(path, &mut e.frames);
    let mut ov = overlay_from_effect(e);
    ov.source = Some(settings::LayerSource::Image(path.to_path_buf()));
    ov.thumb_key = Some(path.to_string_lossy().into_owned());
    Ok(ov)
}

/// A video file (MP4…) as a looping effect layer.
fn overlay_from_video(path: &Path) -> anyhow::Result<Overlay> {
    let v = video::VideoStream::open(path)?;
    let (_, rgba, w, h) = v.latest().ok_or_else(|| anyhow::anyhow!("no video frame"))?;
    let e = ovc_mcam::Effect {
        name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        kind: ovc_mcam::Kind::Animation,
        fullscreen: false,
        position: [0.0, 0.0],
        size: [1.0, 1.0],
        repeat: true,
        frames: vec![ovc_mcam::Frame { rgba: rgba.as_ref().clone(), w, h, delay_ms: 0 }],
    };
    let mut ov = overlay_from_effect(e);
    ov.video = Some(v);
    ov.source = Some(settings::LayerSource::Video(path.to_path_buf()));
    ov.thumb_key = Some(path.to_string_lossy().into_owned());
    Ok(ov)
}

fn layer_source(r: &ovc_mcam::EffectRef) -> settings::LayerSource {
    if video::is_video_file(&r.file) {
        settings::LayerSource::Video(r.file.clone())
    } else {
        settings::LayerSource::Image(r.file.clone())
    }
}

/// An effect that a newer MarkCam keeps in another category: the file of the same name there.
fn moved_file(p: &Path) -> PathBuf {
    let found = || {
        let packs = library::markcam_pack_dirs().into_iter().find(|d| p.starts_with(d))?;
        let name = p.file_name()?;
        std::fs::read_dir(packs).ok()?.flatten().map(|d| d.path().join(name)).find(|f| f.is_file())
    };
    if p.is_file() { p.to_path_buf() } else { found().unwrap_or_else(|| p.to_path_buf()) }
}

/// Re-create a saved layer (on startup). `None` if its file is gone.
fn overlay_from_saved(s: &settings::SavedLayer) -> Option<Overlay> {
    use settings::LayerSource as L;
    let (mut ov, key) = match &s.source {
        L::Image(p) => {
            let p = &moved_file(p);
            (overlay_from_file(p).ok()?, Some(p.to_string_lossy().into_owned()))
        }
        L::Video(p) => (overlay_from_video(p).ok()?, Some(p.to_string_lossy().into_owned())),
    };
    ov.remove_green = s.remove_green;
    ov.source = Some(s.source.clone());
    ov.thumb_key = key;
    ov.pos = s.pos;
    ov.size = s.size;
    ov.scale = s.scale;
    ov.angle = s.angle;
    ov.opacity = s.opacity;
    ov.on = s.on;
    ov.nudge = s.nudge;
    Some(ov)
}

fn overlay_from_effect(e: ovc_mcam::Effect) -> Overlay {
    // Start at a sensible size: full-frame for borders, otherwise ~1/3 of the frame height,
    // aspect-correct (assuming a ~16:9 preview), centered.
    let (pos, size) = if e.fullscreen {
        ([0.0, 0.0], [1.0, 1.0])
    } else {
        let (iw, ih) = e.frames.first().map(|f| (f.w as f32, f.h as f32)).unwrap_or((1.0, 1.0));
        let hfrac = 0.33_f32;
        let wfrac = (hfrac * (iw / ih.max(1.0)) * (9.0 / 16.0)).clamp(0.05, 0.9);
        ([0.5 - wfrac / 2.0, 0.5 - hfrac / 2.0], [wfrac, hfrac])
    };
    let anchor = (e.kind == ovc_mcam::Kind::FaceMask).then_some((e.position, e.size));
    let mut o = Overlay::new(e.name, e.frames, e.repeat, pos, size);
    o.anchor = anchor;
    o
}

impl Overlay {
    fn new(name: String, frames: Vec<ovc_mcam::Frame>, repeat: bool, pos: [f32; 2], size: [f32; 2]) -> Self {
        Overlay {
            name,
            frames,
            repeat,
            pos,
            size,
            scale: 1.0,
            angle: 0.0,
            aspect: 16.0 / 9.0,
            opacity: 1.0,
            on: true,
            cur: 0,
            started: std::time::Instant::now(),
            cache: Vec::new(),
            cache_key: (usize::MAX, 0, 0),
            scaled: Vec::new(),
            scaled_size: (0, 0),
            anchor: None,
            nudge: [0.0, 0.0],
            pose: None,
            drawn: None,
            last_face: None,
            video: None,
            video_seq: 0,
            remove_green: false,
            source: None,
            thumb_key: None,
        }
    }

    /// Follows the face (a face sticker) rather than sitting at `pos`.
    fn follows_face(&self) -> bool {
        self.anchor.is_some()
    }

    /// Normalized rect for hit-testing / the selection outline.
    fn hit_rect(&self) -> Option<[f32; 4]> {
        if self.follows_face() {
            return self.drawn;
        }
        let c = self.corners();
        let (xs, ys) = (c.map(|p| p[0]), c.map(|p| p[1]));
        let min = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
        let max = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
        Some([min(xs), min(ys), max(xs), max(ys)])
    }

    /// Center of a freely placed layer, normalized.
    fn center(&self) -> [f32; 2] {
        [self.pos[0] + self.size[0] * self.scale / 2.0, self.pos[1] + self.size[1] * self.scale / 2.0]
    }

    /// The (rotated) corners of a freely placed layer, normalized: top-left, top-right,
    /// bottom-right, bottom-left.
    fn corners(&self) -> [[f32; 2]; 4] {
        let [cx, cy] = self.center();
        // Rotate in square units (x scaled by the picture's aspect), then back.
        let (hw, hh) = (self.size[0] * self.scale / 2.0 * self.aspect, self.size[1] * self.scale / 2.0);
        let (sn, cs) = self.angle.sin_cos();
        [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(x, y)| [cx + (x * cs - y * sn) / self.aspect, cy + x * sn + y * cs])
    }

    /// Step the GIF animation by wall-clock time.
    fn advance(&mut self) {
        if self.frames.len() > 1 {
            let d = self.frames[self.cur].delay_ms.max(20) as u128;
            if self.started.elapsed().as_millis() >= d {
                let next = self.cur + 1;
                self.cur = if next >= self.frames.len() {
                    if self.repeat {
                        0
                    } else {
                        self.frames.len() - 1
                    }
                } else {
                    next
                };
                self.started = std::time::Instant::now();
            }
        }
    }

    /// The current frame resized to `tw`x`th` in `self.cache` (green keyed out if asked).
    fn ensure_cache(&mut self, tw: u32, th: u32) -> bool {
        if self.cache_key == (self.cur, tw, th) {
            return true;
        }
        if self.scaled_size != (tw, th) || self.scaled.len() != self.frames.len() {
            self.scaled = vec![Vec::new(); self.frames.len()];
            self.scaled_size = (tw, th);
        } else if self.cache_key.0 < self.scaled.len() && (self.cache_key.1, self.cache_key.2) == (tw, th) {
            // Park the frame we leave; it comes back on the next loop.
            self.scaled[self.cache_key.0] = std::mem::take(&mut self.cache);
        }
        if self.scaled.get(self.cur).is_some_and(|v| !v.is_empty()) {
            self.cache = std::mem::take(&mut self.scaled[self.cur]);
            self.cache_key = (self.cur, tw, th);
            return true;
        }
        {
            let Some(fr) = self.frames.get(self.cur) else { return false };
            let src = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(fr.w, fr.h, fr.rgba.clone());
            self.cache = match src {
                Some(buf) => image::imageops::resize(&buf, tw, th, image::imageops::FilterType::Triangle).into_raw(),
                None => return false,
            };
            if self.remove_green {
                key_out_green(&mut self.cache);
            }
            self.cache_key = (self.cur, tw, th);
        }
        true
    }

    /// For video layers: take the decoder's newest frame (forcing a re-resize).
    fn pull_video(&mut self) {
        let Some(v) = &self.video else { return };
        if let Some((seq, rgba, w, h)) = v.latest() {
            if seq != self.video_seq {
                self.video_seq = seq;
                self.frames = vec![ovc_mcam::Frame { rgba: rgba.as_ref().clone(), w, h, delay_ms: 0 }];
                self.cur = 0;
                self.cache_key = (usize::MAX, 0, 0);
                self.scaled_size = (0, 0);
            }
        }
    }

    /// Draw a face-anchored sticker on the face described by 68 normalized landmarks:
    /// placed relative to the eyes, scaled with the face and rotated with head tilt.
    fn composite_face(&mut self, rgba: &mut [u8], w: u32, h: u32, lms: &[[f32; 2]]) {
        self.last_face = None;
        let Some((apos, asize)) = self.anchor else { return };
        if self.frames.is_empty() || lms.len() < 48 || w == 0 || h == 0 {
            return;
        }
        self.advance();
        let mean = |r: std::ops::Range<usize>| {
            let n = r.len() as f32;
            let (sx, sy) = lms[r].iter().fold((0.0, 0.0), |a, p| (a.0 + p[0], a.1 + p[1]));
            (sx / n * w as f32, sy / n * h as f32)
        };
        // Image-left eye (36..41) and image-right eye (42..47).
        let (l, r) = (mean(36..42), mean(42..48));
        let (dx, dy) = (r.0 - l.0, r.1 - l.1);
        let ipd = (dx * dx + dy * dy).sqrt();
        if ipd < 4.0 {
            return;
        }
        let now = [(l.0 + r.0) / 2.0, (l.1 + r.1) / 2.0, ipd * FACE_UNIT_PER_IPD, dy.atan2(dx)];
        // Smooth the pose (landmarks jitter by a pixel or two frame to frame).
        let pose = self.pose.get_or_insert(now);
        for i in 0..4 {
            pose[i] += (now[i] - pose[i]) * 0.5;
        }
        let [mx, my, unit, angle] = *pose;
        let (sn, cs) = angle.sin_cos();
        let (ox, oy) = ((apos[0] + self.nudge[0]) * unit, (apos[1] + self.nudge[1]) * unit);
        let (cx, cy) = (mx + ox * cs - oy * sn, my + ox * sn + oy * cs);
        // Quantize the size so slow zooming doesn't re-resize the image every frame.
        // ~3% steps: small zooms keep the resized animation frames.
        let q = |v: f32| {
            let step = (v * 0.03).max(2.0);
            ((v / step).round() * step).clamp(2.0, 4096.0) as u32
        };
        let (tw, th) = (q(asize[0] * unit * self.scale), q(asize[1] * unit * self.scale));
        if !self.ensure_cache(tw, th) {
            return;
        }
        self.last_face = Some(((cx, cy), (tw, th), angle));
        self.drawn = Some(self.blit_rotated(rgba, w, h, (cx, cy), (tw, th), angle));
    }

    /// Draw the face sticker again where `composite_face` put it this frame.
    fn redraw_face(&self, rgba: &mut [u8], w: u32, h: u32) {
        if let Some((c, (tw, th), angle)) = self.last_face {
            if self.cache.len() >= (tw * th * 4) as usize {
                self.blit_rotated(rgba, w, h, c, (tw, th), angle);
            }
        }
    }

    /// Mirrored preview: draw this placed layer where the mirror shows it, but not flipped,
    /// so text on it reads normally. Uses the frame `composite` prepared this frame.
    fn blit_mirrored(&self, rgba: &mut [u8], w: u32, h: u32) {
        let (_, tw, th) = self.cache_key;
        if tw == 0 || th == 0 || self.cache.len() < (tw * th * 4) as usize {
            return;
        }
        let [cx, cy] = self.center();
        self.blit_rotated(rgba, w, h, ((1.0 - cx) * w as f32, cy * h as f32), (tw, th), -self.angle);
    }

    /// Alpha-blend the cached frame (`tw`x`th`) centered at `c` (pixels), rotated by `angle`.
    /// Returns the normalized bounding box it covered.
    fn blit_rotated(&self, rgba: &mut [u8], w: u32, h: u32, c: (f32, f32), (tw, th): (u32, u32), angle: f32) -> [f32; 4] {
        let (cx, cy) = c;
        let (sn, cs) = angle.sin_cos();
        // Bounding box of the rotated rect, inverse-rotate each pixel.
        let (hw, hh) = (tw as f32 / 2.0, th as f32 / 2.0);
        let ex = hw * cs.abs() + hh * sn.abs();
        let ey = hw * sn.abs() + hh * cs.abs();
        let (x0, x1) = ((cx - ex).floor().max(0.0) as usize, ((cx + ex).ceil().max(0.0) as usize).min(w as usize));
        let (y0, y1) = ((cy - ey).floor().max(0.0) as usize, ((cy + ey).ceil().max(0.0) as usize).min(h as usize));
        let op = (self.opacity.clamp(0.0, 1.0) * 256.0) as u32;
        let (twu, thu) = (tw as usize, th as usize);
        for y in y0..y1 {
            let fy = y as f32 + 0.5 - cy;
            for x in x0..x1 {
                let fx = x as f32 + 0.5 - cx;
                let u = fx * cs + fy * sn + hw;
                let v = -fx * sn + fy * cs + hh;
                if u < 0.0 || v < 0.0 || u >= tw as f32 || v >= th as f32 {
                    continue;
                }
                let si = ((v as usize).min(thu - 1) * twu + (u as usize).min(twu - 1)) * 4;
                let a = self.cache[si + 3] as u32 * op >> 8;
                if a == 0 {
                    continue;
                }
                let di = (y * w as usize + x) * 4;
                for c in 0..3 {
                    rgba[di + c] = ((rgba[di + c] as u32 * (255 - a) + self.cache[si + c] as u32 * a) / 255) as u8;
                }
            }
        }
        [x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32]
    }

    /// Advance animation (if any) and alpha-blend the current frame onto `rgba`
    /// (packed RGBA8, `w*h*4`) at the placed, scaled rectangle.
    fn composite(&mut self, rgba: &mut [u8], w: u32, h: u32) {
        self.pull_video();
        if self.frames.is_empty() || w == 0 || h == 0 {
            return;
        }
        self.advance();
        let tw = ((self.size[0] * self.scale) * w as f32).round().clamp(1.0, 8192.0) as u32;
        let th = ((self.size[1] * self.scale) * h as f32).round().clamp(1.0, 8192.0) as u32;
        let x0 = (self.pos[0] * w as f32).round() as i32;
        let y0 = (self.pos[1] * h as f32).round() as i32;
        if !self.ensure_cache(tw, th) {
            return;
        }
        self.aspect = w as f32 / h as f32;
        if self.angle.abs() > 1e-3 {
            let [cx, cy] = self.center();
            self.blit_rotated(rgba, w, h, (cx * w as f32, cy * h as f32), (tw, th), self.angle);
            return;
        }
        blend_over(rgba, w, h, &self.cache, tw, th, (x0, y0), self.opacity);
    }
}

/// Alpha-blend a straight-alpha picture (`tw`x`th`) over the frame with its corner at `at`.
/// Whole numbers only: a card over the whole picture has to keep up with every frame.
#[allow(clippy::too_many_arguments)]
fn blend_over(frame: &mut [u8], w: u32, h: u32, top: &[u8], tw: u32, th: u32, at: (i32, i32), opacity: f32) {
    let op = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
    // The part of the picture that is on the frame.
    let (cx0, cx1) = ((-at.0).clamp(0, tw as i32) as usize, (w as i32 - at.0).clamp(0, tw as i32) as usize);
    let (cy0, cy1) = ((-at.1).clamp(0, th as i32) as usize, (h as i32 - at.1).clamp(0, th as i32) as usize);
    if op == 0 || cx0 >= cx1 {
        return;
    }
    for row in cy0..cy1 {
        let s = &top[(row * tw as usize + cx0) * 4..(row * tw as usize + cx1) * 4];
        let d0 = ((row as i32 + at.1) as usize * w as usize + (cx0 as i32 + at.0) as usize) * 4;
        let d = &mut frame[d0..d0 + s.len()];
        for (d, s) in d.chunks_exact_mut(4).zip(s.chunks_exact(4)) {
            let a = (s[3] as u32 * op) >> 8;
            if a == 255 {
                d[..3].copy_from_slice(&s[..3]);
            } else if a > 0 {
                for c in 0..3 {
                    d[c] = ((d[c] as u32 * (255 - a) + s[c] as u32 * a + 127) / 255) as u8;
                }
            }
        }
    }
}

/// Active mouse gesture on an overlay in the preview.
#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Move,
    Resize,
    /// Turning the layer with the handle above it.
    Rotate,
    /// Moving the center of a bulge/pinch/swirl distortion.
    WarpCenter,
    /// Moving a face sticker on the face (it keeps following the face).
    FaceNudge,
    /// Moving the reward.
    Reward,
}

/// The ONNX models the face tracker needs, with direct download URLs: UltraFace (MIT) finds
/// the face, Google MediaPipe Face Mesh V2 (Apache-2.0) places the points. (InsightFace's
/// 2d106det, used before, is licensed for non-commercial research only; it is still used if
/// an old install has only that.)
const MODEL_FILES: [(&str, &str); 2] = [
    ("version-RFB-320.onnx", "https://huggingface.co/onnxmodelzoo/version-RFB-320/resolve/main/version-RFB-320.onnx"),
    ("facemesh_v2.onnx", "https://huggingface.co/fernandotonon/QtMeshEditor-facemesh-onnx/resolve/main/face_landmarks.onnx"),
];
const OLD_LANDMARKS: &str = "2d106det.onnx";

fn model_search_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = std::env::var_os("OVC_MODELS_DIR") {
        v.push(PathBuf::from(d));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            v.push(p.join("models"));
        }
    }
    v.push(PathBuf::from("models"));
    if let Some(d) = std::env::var_os("APPDATA") {
        v.push(Path::new(&d).join("MarkCam").join("models"));
    }
    v
}

/// First directory that holds all required model files, if any.
fn find_models() -> Option<PathBuf> {
    let ok = |d: &PathBuf| d.join(MODEL_FILES[0].0).is_file() && (d.join(MODEL_FILES[1].0).is_file() || d.join(OLD_LANDMARKS).is_file());
    let dirs = model_search_dirs();
    // Prefer a folder with Face Mesh; else one with the old landmark model.
    dirs.iter().find(|d| MODEL_FILES.iter().all(|(n, _)| d.join(n).is_file())).or_else(|| dirs.iter().find(|d| ok(d))).cloned()
}

fn models_target_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|d| Path::new(&d).join("MarkCam").join("models"))
        .unwrap_or_else(|| PathBuf::from("models"))
}

/// Downloads the face models on a background thread.
struct Download {
    status: Arc<Mutex<String>>,
    active: Arc<AtomicBool>,
}

impl Download {
    fn start() -> Self {
        let status = Arc::new(Mutex::new("starting…".to_string()));
        let active = Arc::new(AtomicBool::new(true));
        thread::spawn({
            let (status, active) = (status.clone(), active.clone());
            move || {
                let dir = models_target_dir();
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    *status.lock().unwrap() = format!("cannot create {}: {e}", dir.display());
                    active.store(false, Ordering::SeqCst);
                    return;
                }
                for (name, url) in MODEL_FILES {
                    let dst = dir.join(name);
                    if dst.is_file() {
                        continue;
                    }
                    *status.lock().unwrap() = format!("downloading {name}…");
                    if let Err(e) = download_one(url, &dst) {
                        *status.lock().unwrap() = format!("failed {name}: {e}");
                        active.store(false, Ordering::SeqCst);
                        return;
                    }
                }
                *status.lock().unwrap() = "done".to_string();
                active.store(false, Ordering::SeqCst);
            }
        });
        Download { status, active }
    }
}

fn download_one(url: &str, dst: &Path) -> anyhow::Result<()> {
    let resp = ureq::get(url).call()?;
    let tmp = dst.with_extension("part");
    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&tmp)?;
    std::io::copy(&mut reader, &mut file)?;
    drop(file);
    std::fs::rename(&tmp, dst)?;
    Ok(())
}

/// Face-tracking worker: owns the ONNX tracker on its own thread, consumes the latest
/// captured frame, and publishes the newest 68 landmarks (normalized). Runs only while
/// `want` is set (a face mask is active), so the heavy model costs nothing otherwise.
struct FaceWorker {
    want: Arc<AtomicBool>,
    run: Arc<AtomicBool>,
    landmarks: Arc<Mutex<Option<Vec<[f32; 2]>>>>,
    err: Arc<Mutex<Option<String>>>,
    handle: Option<JoinHandle<()>>,
}

impl FaceWorker {
    fn start(dir: &Path, latest: Arc<Mutex<Option<(u64, u32, u32, Arc<[u8]>)>>>) -> Self {
        let want = Arc::new(AtomicBool::new(true));
        let run = Arc::new(AtomicBool::new(true));
        let landmarks = Arc::new(Mutex::new(None));
        let err = Arc::new(Mutex::new(None));
        let det = dir.join("version-RFB-320.onnx");
        let (lmk, kind) = if dir.join(MODEL_FILES[1].0).is_file() {
            (dir.join(MODEL_FILES[1].0), ovc_ml::face::Lmk::FaceMesh)
        } else {
            (dir.join(OLD_LANDMARKS), ovc_ml::face::Lmk::Insight106)
        };
        let handle = thread::Builder::new().name("markcam-face".into()).spawn({
            let (want, run, landmarks, err) = (want.clone(), run.clone(), landmarks.clone(), err.clone());
            move || {
                // ONNX Runtime runs Face Mesh ~5x faster than tract (tract is the fallback).
                if let Some(rt) = vbg::runtime_dir() {
                    let _ = ovc_ml::seg::init_runtime(&rt);
                }
                let tracker = match ovc_ml::face::FaceTracker::load(&det, &lmk, kind) {
                    Ok(t) => t,
                    Err(e) => {
                        *err.lock().unwrap() = Some(e.to_string());
                        return;
                    }
                };
                use std::time::{Duration, Instant};
                let mut last_seq = u64::MAX;
                let mut track: Option<ovc_ml::face::Track> = None;
                let mut since_check = 0u32;
                let mut last: Option<Vec<[f32; 2]>> = None;
                let mut last_run = Instant::now();
                let mut moving = true;
                // A tiny picture of the face at the last model run, and when that was: an
                // unchanged face reuses its points (a teacher sits still most of the time).
                let mut face_thumb: Option<Vec<u8>> = None;
                let mut model_at = Instant::now();
                while run.load(Ordering::SeqCst) {
                    if !want.load(Ordering::SeqCst) {
                        track = None;
                        thread::sleep(Duration::from_millis(60));
                        continue;
                    }
                    // While the head is still, ~12 updates/s look the same as 30 (masks are
                    // smoothed anyway) and cost less than half; when it moves, up to 25/s.
                    // No face in view: look for one 4 times a second.
                    // Moving: up to 15 updates/s (stickers are smoothed in between); still: 8/s,
                    // and most of those are skipped by the face check below.
                    let interval = Duration::from_millis(if track.is_none() { 250 } else if moving { 66 } else { 125 });
                    let wait = interval.saturating_sub(last_run.elapsed());
                    if !wait.is_zero() {
                        thread::sleep(wait);
                    }
                    let frame = latest.lock().unwrap().clone();
                    match frame {
                        Some((seq, w, h, data)) if seq != last_seq => {
                            last_seq = seq;
                            last_run = Instant::now();
                            // The detector only finds the face; after that the landmarks follow
                            // it, and the detector re-checks about once a second.
                            // Same face as last time (and not too long ago): keep the points.
                            if let (Some(t), false) = (track, since_check + 1 >= 24) {
                                let thumb = face_luma(&data, w, h, t.crop());
                                let same = face_thumb.as_ref().is_some_and(|p| {
                                    p.len() == thumb.len() && p.iter().zip(&thumb).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>() < thumb.len() as u32 * 3
                                });
                                if same && model_at.elapsed() < Duration::from_millis(1000) {
                                    moving = false;
                                    continue;
                                }
                            }
                            let check = track.is_none() || since_check >= 24;
                            since_check = if check { 0 } else { since_check + 1 };
                            model_at = Instant::now();
                            match tracker.track68(&data, w, h, track, check) {
                                Ok(Some((l, t))) => {
                                    track = Some(t);
                                    face_thumb = Some(face_luma(&data, w, h, t.crop()));
                                    // Largest point shift since the last update, normalized.
                                    moving = last.as_ref().map_or(true, |p| {
                                        p.iter().zip(&l).map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs())).fold(0.0, f32::max) > 0.01
                                    });
                                    last = Some(l.clone());
                                    *landmarks.lock().unwrap() = Some(l);
                                }
                                Ok(None) => {
                                    track = None;
                                    last = None;
                                    moving = false;
                                    *landmarks.lock().unwrap() = None;
                                }
                                Err(e) => *err.lock().unwrap() = Some(e.to_string()),
                            }
                        }
                        _ => thread::sleep(Duration::from_millis(10)),
                    }
                }
            }
        });
        FaceWorker { want, run, landmarks, err, handle: handle.ok() }
    }
}

/// A 16x16 gray picture of the face square (to tell whether the face changed).
fn face_luma(rgba: &[u8], w: u32, h: u32, (cx, cy, side): (f32, f32, f32)) -> Vec<u8> {
    const N: usize = 16;
    let mut out = Vec::with_capacity(N * N);
    let (wu, hu) = (w as usize, h as usize);
    if wu == 0 || hu == 0 || rgba.len() < wu * hu * 4 {
        return out;
    }
    let half = side * 0.35; // the inner face, not the hair / background around it
    for j in 0..N {
        let y = ((cy - half + (j as f32 + 0.5) / N as f32 * 2.0 * half) as isize).clamp(0, hu as isize - 1) as usize;
        for i in 0..N {
            let x = ((cx - half + (i as f32 + 0.5) / N as f32 * 2.0 * half) as isize).clamp(0, wu as isize - 1) as usize;
            let p = (y * wu + x) * 4;
            out.push(((rgba[p] as u32 * 77 + rgba[p + 1] as u32 * 150 + rgba[p + 2] as u32 * 29) >> 8) as u8);
        }
    }
    out
}

impl Drop for FaceWorker {
    fn drop(&mut self) {
        self.run.store(false, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// What is typed in the "IP camera or phone" dialog.
#[derive(Clone, Default)]
struct IpCamForm {
    addr: String,
    user: String,
    pass: String,
    focused: bool,
}

/// Source changes requested from the top bar (applied after the panels are drawn).
enum SourceAction {
    FullScreen,
    PickArea,
    LastArea,
    PickVideo,
    LinkDialog,
    IpCamDialog,
    BackToCamera,
}

/// A link shortened for the source menu ("youtube.com/watch?v=…").
fn short_link(u: &str) -> String {
    let s = u.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    if s.chars().count() > 28 {
        format!("{}…", s.chars().take(27).collect::<String>())
    } else {
        s.to_string()
    }
}

/// Library organization requested from the UI (applied after the panels are drawn).
enum CatAction {
    /// Move an effect to a category (`None` = back to its own).
    Move(library::Item, Option<String>),
    /// Open the "new category" dialog, optionally moving an effect into it.
    New(Option<library::Item>),
    Rename(String),
    Delete(String),
    /// Delete one effect (own file → Recycle Bin; built-in effect → hidden).
    DeleteItem(library::Item),
    /// Bring back deleted built-in effects / original category names.
    Restore,
}

/// The small name dialog for creating / renaming a category.
enum CatDialog {
    New { name: String, item: Option<library::Item> },
    Rename { old: String, name: String },
}

/// Whole-picture effects, opened as pages inside the Effects tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FxPage {
    Words,
    Rewards,
    Sounds,
    Card,
    Class,
    Opposites,
    Festive,
    Weather,
    Animated,
    Distortion,
    Look,
    Filter,
}


/// Timer / dice / stars, the opposite's word and the name banner, on top of everything.
fn draw_signs(tools: &mut classtools::Tools, word: &mut Option<banner::Live>, name: &mut Option<banner::Live>, frame: &mut [u8], w: u32, h: u32) {
    tools.draw(frame, w, h);
    for b in [word, name] {
        if b.as_mut().is_some_and(|b| !b.draw(frame, w, h)) {
            *b = None;
        }
    }
}

/// What one side of a pair of opposites puts on the picture.
#[derive(Clone, Copy)]
enum Side {
    Warp(WarpKind),
    Anim(AnimKind),
}

/// Pairs of opposites: (word, Chinese, effect) twice.
const OPPOSITES: [[(&str, &str, Side); 2]; 8] = [
    [("Big", "大", Side::Warp(WarpKind::Big)), ("Small", "小", Side::Warp(WarpKind::Small))],
    [("Big head", "大头", Side::Warp(WarpKind::BigHead)), ("Small head", "小头", Side::Warp(WarpKind::SmallHead))],
    [("Tall", "高", Side::Warp(WarpKind::Tall)), ("Short", "矮", Side::Warp(WarpKind::Wide))],
    [("Hot", "热", Side::Anim(AnimKind::HotDay)), ("Cold", "冷", Side::Anim(AnimKind::Frost))],
    [("Day", "白天", Side::Anim(AnimKind::Sunshine)), ("Night", "夜晚", Side::Anim(AnimKind::Night))],
    [("Light", "亮", Side::Anim(AnimKind::Bright)), ("Dark", "暗", Side::Anim(AnimKind::Flashlight))],
    [("Fast", "快", Side::Anim(AnimKind::Speed)), ("Slow", "慢", Side::Anim(AnimKind::SlowMotion))],
    [("One", "一个", Side::Warp(WarpKind::None)), ("Many", "很多", Side::Warp(WarpKind::Four))],
];

/// The Opposites page: two buttons a pair, one side on at a time.
fn opposites_ui(ui: &mut egui::Ui, fx: &mut Fx) {
    theme::card(ui, |ui| {
        for (i, pair) in OPPOSITES.iter().enumerate() {
            ui.columns(2, |c| {
                for (j, side) in pair.iter().enumerate() {
                    let on = fx.opposite == Some((i, j));
                    let b = egui::Button::new(egui::RichText::new(side.0).size(15.0)).selected(on).min_size(egui::vec2(0.0, 30.0));
                    if c[j].add_sized([c[j].available_width(), 30.0], b).clicked() {
                        fx.set_opposite(if on { None } else { Some((i, j)) });
                    }
                }
            });
        }
        ui.add_space(4.0);
        if ui.checkbox(&mut fx.opposite_words, "Show the word on the picture").changed() && fx.opposite.is_some() {
            fx.show_opposite_word();
        }
    });
    ui.label(egui::RichText::new("Click one side, then the other. Click it again to turn it off. Big and the heads follow your face.").small().color(theme::text_dim()));
}

/// The timer, dice and reward stars page.
fn class_tools_ui(ui: &mut egui::Ui, tools: &mut classtools::Tools) {
    theme::section(ui, "Timer");
    theme::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (label, secs) in [("10 s", 10), ("30 s", 30), ("1 min", 60), ("2 min", 120), ("3 min", 180), ("5 min", 300), ("10 min", 600)] {
                if ui.button(label).clicked() {
                    tools.timer = Some(classtools::Timer::start(secs));
                }
            }
            if ui.button("Stopwatch").clicked() {
                tools.timer = Some(classtools::Timer::start(0));
            }
        });
        if let Some(t) = &mut tools.timer {
            ui.add_space(4.0);
            let mut close = false;
            ui.horizontal(|ui| {
                if ui.button(if t.is_running() { "Pause" } else { "Continue" }).clicked() {
                    t.pause_or_go();
                }
                close = ui.button("Hide").clicked();
            });
            if close {
                tools.timer = None;
            }
        }
    });
    theme::section(ui, "Dice");
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(egui::RichText::new("🎲 Roll").strong().size(15.0)).fill(theme::accent_dim())).clicked() {
                tools.roll();
            }
            ui.selectable_value(&mut tools.dice_count, 1, "One");
            ui.selectable_value(&mut tools.dice_count, 2, "Two");
            if tools.dice.is_some() && ui.button("Hide").clicked() {
                tools.dice = None;
            }
        });
    });
    theme::section(ui, "Number wheel");
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            let spin = egui::Button::new(egui::RichText::new("Spin").strong().size(15.0)).fill(theme::accent_dim());
            if ui.add_enabled(!tools.wheel.spinning(), spin).clicked() {
                tools.spin();
            }
            for n in [6, 10, 12, 20] {
                if ui.selectable_label(tools.wheel.max == n, format!("1–{n}")).clicked() && tools.wheel.max != n {
                    tools.wheel.set_max(n);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut tools.wheel.on, "Show");
            ui.checkbox(&mut tools.wheel.right, "Right side");
            if ui.button("Start over").on_hover_text("All numbers are in again").clicked() {
                tools.wheel.start_over();
            }
        });
        ui.label(egui::RichText::new(format!("No number comes twice until all have come up. Left: {}", tools.wheel.left())).color(theme::text_dim()));
    });
    ui.label(egui::RichText::new("They read normally for the class with Mirror on too.").small().color(theme::text_dim()));
}

/// Stars, jar, rocket, hidden picture.
fn rewards_ui(ui: &mut egui::Ui, tools: &mut classtools::Tools) {
    theme::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for k in rewards::Kind::ALL {
                if ui.selectable_label(tools.reward == k, k.name()).clicked() {
                    tools.reward = k;
                    tools.stars_on = true;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(egui::RichText::new(tools.reward.give()).strong().size(15.0)).fill(theme::accent_dim())).clicked() {
                tools.give_star();
            }
            if ui.button("Take one back").clicked() {
                tools.take_star();
            }
            if ui.button("Start over").clicked() {
                tools.start_over();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut tools.stars_on, "Show");
            for n in [3, 5, 10] {
                if ui.selectable_label(tools.goal == n, n.to_string()).on_hover_text(format!("{n} to the end")).clicked() {
                    tools.set_goal(n);
                }
            }
            if tools.place().pos.is_some() || tools.place().scale != 1.0 {
                if ui.button("Back to its corner").on_hover_text("Where it was, in its own size").clicked() {
                    *tools.place() = Default::default();
                }
            } else if tools.reward != rewards::Kind::Stars {
                ui.checkbox(&mut tools.reward_right, "Right side");
            }
            ui.checkbox(&mut tools.sound, "Sound").on_hover_text("A sparkle for each one, a fanfare at the end");
        });
        if let Some(h) = tools.hidden.as_ref().filter(|h| tools.reward == rewards::Kind::Picture && !h.word.is_empty()) {
            ui.label(egui::RichText::new(format!("Behind it: {} (only you see this)", h.word)).color(theme::text_dim()));
        }
    });
    let keys = if hotkeys::ready() { " Ctrl+Alt+R gives one from any program, with Shift it takes one back." } else { "" };
    ui.label(egui::RichText::new(format!("On the picture: click the reward to give one, drag it anywhere, scroll over it to resize.{keys}")).small().color(theme::text_dim()));
}

/// The rewards under the preview, whatever tab is open.
fn reward_bar(ui: &mut egui::Ui, tools: &mut classtools::Tools) {
    let roomy = ui.available_width() > 640.0;
    ui.horizontal_centered(|ui| {
        let size = |w: f32| egui::vec2(w, 30.0);
        if tools.stars_on {
            let keys = |s: &str, k: &str| if hotkeys::ready() { format!("{s} ({k})") } else { s.to_string() };
            if ui.add_enabled(tools.stars > 0, egui::Button::new(egui::RichText::new("−").strong().size(16.0)).min_size(size(34.0))).on_hover_text(keys("Take one back", "Ctrl+Alt+Shift+R")).clicked() {
                tools.take_star();
            }
            ui.add_sized(size(52.0), egui::Label::new(egui::RichText::new(format!("{} / {}", tools.stars, tools.goal)).strong().size(15.0)));
            if tools.stars < tools.goal {
                let give = egui::Button::new(egui::RichText::new(tools.reward.give()).strong().size(15.0)).fill(theme::accent_dim()).min_size(size(130.0));
                if ui.add(give).on_hover_text(keys("Or click it on the picture", "Ctrl+Alt+R")).clicked() {
                    tools.give_star();
                }
            } else if ui.add(egui::Button::new(egui::RichText::new("Start over").strong().size(15.0)).fill(theme::accent_dim()).min_size(size(130.0))).clicked() {
                tools.start_over();
            }
        } else {
            ui.label(egui::RichText::new("Rewards").color(theme::text_dim()));
        }
        if roomy || !tools.stars_on {
            ui.separator();
            for k in rewards::Kind::ALL {
                let on = tools.stars_on && tools.reward == k;
                if ui.add(egui::SelectableLabel::new(on, k.name())).on_hover_text(if on { "Take it off the picture" } else { "Put it on the picture" }).clicked() {
                    tools.reward = k;
                    tools.stars_on = !on;
                }
            }
        }
    });
}

/// One whole-picture effects page (Effects tab).
fn picture_fx_ui(ui: &mut egui::Ui, fx: &mut Fx, page: FxPage, have_face_models: bool) {
    match page {
        FxPage::Words | FxPage::Sounds | FxPage::Card => {} // `Studio::…_ui`
        FxPage::Rewards => rewards_ui(ui, &mut fx.tools),
        FxPage::Class => class_tools_ui(ui, &mut fx.tools),
        FxPage::Opposites => opposites_ui(ui, fx),
        FxPage::Festive | FxPage::Weather | FxPage::Animated => {
            let here = |k: &AnimKind| match page {
                FxPage::Festive => k.is_festive(),
                FxPage::Weather => k.is_weather(),
                _ => !k.is_weather() && !k.is_festive(),
            };
            theme::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for k in AnimKind::ALL.into_iter().filter(here) {
                        let on = fx.anims.iter().any(|a| a.kind == k);
                        if ui.selectable_label(on, k.name()).on_hover_text("Click to turn on / off (several can run together)").clicked() {
                            if on {
                                fx.anims.retain(|a| a.kind != k);
                            } else {
                                fx.anims.push(ovc_effects::anim::Anim::new(k));
                            }
                        }
                    }
                });
                if !fx.anims.is_empty() {
                    ui.add_space(4.0);
                    ui.add(egui::Slider::new(&mut fx.anim_amount, 0.0..=1.0).text("Intensity"));
                }
            });
            ui.label(egui::RichText::new("Several can run together, weather and animations too.").small().color(theme::text_dim()));
        }
        FxPage::Distortion => {
            theme::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for k in WarpKind::ALL {
                        if ui.selectable_label(fx.warp.kind == k, k.name()).clicked() {
                            // Clicked again: off.
                            fx.warp.kind = if fx.warp.kind == k { WarpKind::None } else { k };
                        }
                    }
                });
                if fx.warp.kind != WarpKind::None {
                    ui.add_space(4.0);
                    if !fx.warp.kind.fixed() {
                        ui.add(egui::Slider::new(&mut fx.warp.strength, 0.0..=1.0).text("Strength"));
                    }
                    if fx.warp.kind.has_center() {
                        if fx.warp.kind.local() {
                            ui.add(egui::Slider::new(&mut fx.warp.radius, 0.08..=0.8).text("Size"));
                        }
                        if have_face_models {
                            ui.checkbox(&mut fx.warp_follow_face, "Follow my face");
                        } else {
                            fx.warp_follow_face = false;
                            ui.label(egui::RichText::new("Download the face models (Setup) to make it follow your face.").small().color(theme::text_dim()));
                        }
                        if !fx.warp_follow_face {
                            ui.label(egui::RichText::new("Drag on the preview to move the center.").small().color(theme::text_dim()));
                        }
                    }
                }
            });
        }
        FxPage::Look => {
            theme::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for l in Look::ALL {
                        if ui.selectable_label(fx.look == l, l.name()).clicked() {
                            // Clicked again: off.
                            fx.look = if fx.look == l { Look::None } else { l };
                        }
                    }
                });
                if fx.look != Look::None {
                    ui.add(egui::Slider::new(&mut fx.look_amount, 0.0..=1.0).text("Intensity"));
                }
            });
        }
        FxPage::Filter => {
            theme::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for f in Filter::ALL {
                        if ui.selectable_label(fx.filter == f, f.name()).clicked() {
                            // Clicked again: off.
                            fx.filter = if fx.filter == f { Filter::None } else { f };
                        }
                    }
                });
                if fx.filter != Filter::None {
                    ui.add(egui::Slider::new(&mut fx.filter_amount, 0.0..=1.0).text("Intensity"));
                }
                let mut vig = fx.vignette_amount > 0.0;
                if ui.checkbox(&mut vig, "Vignette (dark corners)").changed() {
                    fx.vignette_amount = if vig { 0.5 } else { 0.0 };
                }
                if vig {
                    ui.add(egui::Slider::new(&mut fx.vignette_amount, 0.05..=1.0).text("Amount"));
                }
                ui.checkbox(&mut fx.blur_on, "Blur the whole picture")
                    .on_hover_text("You and the room, e.g. for privacy while you step away. Background → Blur blurs only the room.");
                if fx.blur_on {
                    ui.add(egui::Slider::new(&mut fx.blur.params.radius, 0.0..=16.0).text("Strength"));
                }
            });
        }
    }
}

/// Right-panel tabs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Effects,
    Background,
    Layers,
    /// Videos, links and the screen: as the picture or over it.
    Media,
    Adjust,
    Audio,
    Setup,
    /// Name banners (opened from Effects / the top bar; not in the tab row).
    Banner,
}

impl Tab {
    fn id(self) -> &'static str {
        match self {
            Tab::Effects => "effects",
            Tab::Background => "background",
            Tab::Layers => "layers",
            Tab::Media => "media",
            Tab::Adjust => "adjust",
            Tab::Audio => "audio",
            Tab::Setup => "setup",
            Tab::Banner => "banner",
        }
    }
    fn from_id(s: &str) -> Tab {
        [Tab::Effects, Tab::Background, Tab::Layers, Tab::Media, Tab::Adjust, Tab::Audio, Tab::Setup, Tab::Banner].into_iter().find(|t| t.id() == s).unwrap_or(Tab::Effects)
    }
}

/// One effect in the browser grid: thumbnail, name, a GIF/FACE badge and a heart. Returns the
/// tile (a click: on / off the picture) and whether the heart was clicked.
fn effect_tile(ui: &mut egui::Ui, thumbs: &mut library::Thumbs, item: &library::Item, w: f32, supported: bool, on: bool, fav: bool) -> (egui::Response, bool) {
    let img_h = w * 0.72;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, img_h + 24.0), egui::Sense::click());
    let heart = theme::tile_heart(ui, rect, &resp);
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered() && supported;
        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, if hovered { theme::card_hover() } else { theme::card_fill() });
        if hovered {
            painter.rect_stroke(rect, 8.0, egui::Stroke::new(1.5_f32, theme::accent()));
        }
        if on {
            painter.rect_stroke(rect, 8.0, egui::Stroke::new(2.0_f32, theme::accent()));
        }
        let area = egui::Rect::from_min_size(rect.min + egui::vec2(6.0, 6.0), egui::vec2(w - 12.0, img_h - 6.0));
        match thumbs.get(item) {
            Some(t) => {
                let [tw, th] = t.size().map(|v| v as f32);
                let s = (area.width() / tw).min(area.height() / th);
                let fit = egui::Rect::from_center_size(area.center(), egui::vec2(tw * s, th * s));
                let tint = if supported { egui::Color32::WHITE } else { egui::Color32::from_gray(90) };
                painter.image(t.id(), fit, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
            }
            None => {
                painter.text(area.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(16.0), theme::text_dim());
            }
        }
        let mut job = egui::text::LayoutJob::simple_singleline(
            item.name().to_string(),
            egui::FontId::proportional(11.5),
            if supported { theme::text() } else { theme::text_dim() },
        );
        job.wrap = egui::text::TextWrapping { max_width: w - 10.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let galley = ui.fonts(|f| f.layout_job(job));
        let pos = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.max.y - 19.0);
        painter.galley(pos, galley, theme::text());
        let badge = match item.kind() {
            ovc_mcam::Kind::Animation => Some(("GIF", theme::accent())),
            ovc_mcam::Kind::FaceMask => Some(("FACE", theme::warn())),
            _ => None,
        };
        if let Some((txt, col)) = badge {
            let r = egui::Rect::from_min_size(rect.min + egui::vec2(4.0, 4.0), egui::vec2(34.0, 15.0));
            painter.rect_filled(r, 4.0, col.gamma_multiply(0.85));
            painter.text(r.center(), egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(9.5), egui::Color32::BLACK);
        }
        theme::draw_tile_heart(painter, &heart, resp.hovered(), fav);
    }
    let tip = match (supported, item.kind()) {
        (false, ovc_mcam::Kind::FaceMask) => format!("{} — download the face models in Setup first", item.name()),
        (false, _) => format!("{} — not supported yet", item.name()),
        (true, _) => format!("{} · {}\nClick to turn {}", item.name(), item.category, if on { "off" } else { "on" }),
    };
    (resp.on_hover_text(tip), heart.clicked())
}

const FALLBACK_RES: [(u32, u32); 3] = [(1920, 1080), (1280, 720), (640, 480)];

fn resolutions(modes: &[CamMode]) -> Vec<(u32, u32)> {
    let mut v: Vec<(u32, u32)> = modes.iter().map(|m| (m.width, m.height)).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    if v.is_empty() {
        v = FALLBACK_RES.to_vec();
    }
    v
}

fn fps_for(modes: &[CamMode], res: (u32, u32)) -> Vec<u32> {
    let mut v: Vec<u32> = modes.iter().filter(|m| (m.width, m.height) == res).map(|m| m.fps).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    if v.is_empty() {
        v = vec![60, 30];
    }
    v
}

/// The picture pipeline — effects, layers, virtual-camera output — shared (behind a mutex)
/// between the capture thread, which runs it for every frame, and the UI, which edits its
/// settings and shows the preview it hands over. Keeping it off the UI thread means the
/// window can repaint rarely while MarkCam is in the background (e.g. behind ClassIn)
/// without the virtual camera losing a single frame.
struct Fx {
    gpu: GpuContext,
    cg_on: bool,
    cg: ColorGrade,
    blur_on: bool,
    blur: BackgroundBlur,
    ck_on: bool,
    ck: ChromaKey,
    filter: Filter,
    filter_amount: f32,
    look: Look,
    look_amount: f32,
    look_r: ovc_effects::cpu::LookRenderer,
    vignette_amount: f32,
    vignette: ovc_effects::cpu::Vignette,
    /// Camera boost (weak webcams): automatic light/color + calmer grain + crisper edges.
    boost_on: bool,
    boost: boost::CameraBoost,
    warp: Warp,
    warp_r: ovc_effects::cpu::WarpRenderer,
    warp_follow_face: bool,
    anims: Vec<ovc_effects::anim::Anim>,
    anim_amount: f32,
    last_anim: std::time::Instant,
    smooth_lms: Option<Vec<[f32; 2]>>,
    work: Vec<u8>,
    work2: Vec<u8>,
    /// Mirror on: the picture without placed layers and the name banner, and the mirrored
    /// preview built from it (those drawn unflipped on top, so their text reads normally).
    under: Vec<u8>,
    mview: Vec<u8>,
    started: std::time::Instant,
    overlays: Vec<Overlay>,
    /// The Effect Maker's effect being built, shown on the face while the window is open.
    maker_preview: Option<Overlay>,
    /// The name banner on the picture (animating in / shown / animating out).
    banner: Option<banner::Live>,
    /// The word of the opposite that is on ("Big"), drawn like a name banner.
    word: Option<banner::Live>,
    opposite: Option<(usize, usize)>,
    /// Learn words: a word is on, its picture (or mask), the weather it turned on, and
    /// whether they are on the right.
    word_on: bool,
    card: Option<Overlay>,
    word_anim: Option<AnimKind>,
    card_right: bool,
    opposite_words: bool,
    /// Timer, dice, rewards.
    tools: classtools::Tools,
    /// Zooming in on the face: its center, following slowly so the picture stays calm.
    zoom_at: Option<[f32; 2]>,
    chain: Option<EffectChain>,
    chain_sig: (bool, bool, bool, u32, u32),
    vcam: vcam::Output,
    /// The current input picture (held while frozen) and its size.
    cur_rgba: Arc<[u8]>,
    w: u32,
    h: u32,

    // Set by the UI every update.
    mirror: bool,
    /// The picture is a video clip or link: sent as it is (no background, stickers, effects).
    clip: bool,
    frozen: bool,
    preview_px: (f32, f32),
    /// The face tracker's landmarks, while it runs.
    lms_src: Option<Arc<Mutex<Option<Vec<[f32; 2]>>>>>,
    /// Hand the UI a preview every Nth frame (0 = none: minimized).
    ui_every: u32,
    /// The UI needs a preview now (first frame, mirror toggled…).
    preview_needed: bool,
    /// Settings may have changed: re-run on the held picture when no new frames come.
    dirty: bool,
    /// Close the webcam while nobody sees the picture (Setup option).
    idle_camera: bool,
    /// Virtual background, and the buffer it composites into.
    vbg: vbg::Compositor,
    bgbuf: Vec<u8>,
    /// Sequence number of the frame being handed to `run`, and frames waiting for their
    /// matte `(seq, data, w, h)`.
    in_seq: u64,
    /// Sequence number of the frame in `cur_rgba`.
    cur_seq: u64,
    bg_queue: std::collections::VecDeque<(u64, Arc<[u8]>, u32, u32)>,

    // To the UI.
    /// The webcam is closed for now because nobody sees the picture.
    camera_idle: bool,
    preview: Option<egui::ColorImage>,
    processed: u64,
    last_run: std::time::Instant,
    /// Timing totals for OVC_PERF (seconds), taken by the UI.
    perf: (u32, f64, f64, f64),
}

impl Fx {
    fn new(gpu: GpuContext) -> Self {
        Fx {
            gpu,
            cg_on: true,
            cg: ColorGrade::default(),
            blur_on: false,
            blur: BackgroundBlur::default(),
            ck_on: false,
            ck: ChromaKey::default(),
            filter: Filter::None,
            filter_amount: 1.0,
            look: Look::None,
            look_amount: 1.0,
            look_r: Default::default(),
            vignette_amount: 0.0,
            vignette: Default::default(),
            boost_on: false,
            boost: boost::CameraBoost::default(),
            warp: Warp::default(),
            warp_r: Default::default(),
            warp_follow_face: true,
            anims: Vec::new(),
            anim_amount: 0.6,
            last_anim: std::time::Instant::now(),
            smooth_lms: None,
            work: Vec::new(),
            work2: Vec::new(),
            under: Vec::new(),
            mview: Vec::new(),
            started: std::time::Instant::now(),
            overlays: Vec::new(),
            maker_preview: None,
            banner: None,
            word: None,
            opposite: None,
            word_on: false,
            card: None,
            word_anim: None,
            card_right: false,
            opposite_words: true,
            tools: Default::default(),
            zoom_at: None,
            chain: None,
            chain_sig: (false, false, false, 0, 0),
            vcam: vcam::Output::new(),
            cur_rgba: Arc::from(Vec::new()),
            w: 0,
            h: 0,
            mirror: false,
            clip: false,
            frozen: false,
            preview_px: (0.0, 0.0),
            lms_src: None,
            ui_every: 1,
            preview_needed: true,
            dirty: false,
            idle_camera: true,
            vbg: vbg::Compositor::new(),
            bgbuf: Vec::new(),
            in_seq: 0,
            cur_seq: 0,
            bg_queue: std::collections::VecDeque::new(),
            camera_idle: false,
            preview: None,
            processed: 0,
            last_run: std::time::Instant::now(),
            perf: (0, 0.0, 0.0, 0.0),
        }
    }

    /// Virtual background: show each camera frame together with the matte made from that
    /// same frame, so the outline never trails behind a moving head or hand (the picture
    /// waits a frame or two for it, like in Zoom). `None` = nothing to show this time.
    fn sync_with_matte(&mut self, data: &Arc<[u8]>, w: u32, h: u32) -> Option<(u64, Arc<[u8]>)> {
        let ready = match (self.vbg.needs_matte() && self.vbg.wait_for_matte && !self.clip, self.vbg.matte_seq()) {
            (true, Some(s)) => s,
            _ => {
                self.bg_queue.clear();
                return Some((self.in_seq, data.clone()));
            }
        };
        if self.bg_queue.back().is_some_and(|f| (f.2, f.3) != (w, h)) {
            self.bg_queue.clear();
        }
        self.bg_queue.push_back((self.in_seq, data.clone(), w, h));
        // Its matte is there (or the model fell behind: don't wait more than ~4 frames).
        let due = self.bg_queue.front().is_some_and(|f| f.0 <= ready) || self.bg_queue.len() > 4;
        if due {
            self.bg_queue.pop_front().map(|f| (f.0, f.1))
        } else {
            None
        }
    }

    /// A video clip / link: the meeting gets it as it is — virtual background, stickers,
    /// effects and the name banner are for the webcam picture. Mirror still applies.
    fn run_clip(&mut self, ui: &egui::Context, t_process: std::time::Instant) {
        let (w, h) = (self.w, self.h);
        let flip = self.mirror;
        let preview_due = self.preview_needed || (self.ui_every != 0 && (self.processed + 1) % self.ui_every as u64 == 0);
        if flip {
            let row = w as usize * 4;
            self.mview.resize(self.cur_rgba.len(), 0);
            for (d, s) in self.mview.chunks_exact_mut(row).zip(self.cur_rgba.chunks_exact(row)) {
                for (dp, sp) in d.chunks_exact_mut(4).zip(s.chunks_exact(4).rev()) {
                    dp.copy_from_slice(sp);
                }
            }
        }
        let t_vcam = std::time::Instant::now();
        if flip {
            self.vcam.frame(&self.mview, w, h);
        } else {
            self.vcam.frame(&self.cur_rgba, w, h);
        }
        let t_preview = std::time::Instant::now();
        self.processed += 1;
        if preview_due {
            self.preview_needed = false;
            self.preview = Some(if flip {
                preview_image(&self.mview, w, h, self.preview_px, false)
            } else {
                preview_image(&self.cur_rgba, w, h, self.preview_px, self.mirror)
            });
            ui.request_repaint_after(std::time::Duration::from_nanos(1));
        }
        self.perf.0 += 1;
        self.perf.1 += (t_vcam - t_process).as_secs_f64();
        self.perf.2 += (t_preview - t_vcam).as_secs_f64();
        self.perf.3 += t_preview.elapsed().as_secs_f64();
    }

    /// Turn one side of a pair of opposites on (and the one before it off).
    fn set_opposite(&mut self, new: Option<(usize, usize)>) {
        if new.is_some() {
            self.clear_word();
        }
        if let Some((i, j)) = self.opposite.take() {
            match OPPOSITES[i][j].2 {
                Side::Warp(k) if self.warp.kind == k => self.warp.kind = WarpKind::None,
                Side::Anim(k) => self.anims.retain(|a| a.kind != k),
                _ => {}
            }
        }
        if let Some((i, j)) = new {
            match OPPOSITES[i][j].2 {
                Side::Warp(kind) => {
                    self.warp = Warp { kind, strength: 0.8, ..Warp::default() };
                    self.warp_follow_face = true;
                }
                Side::Anim(k) => {
                    self.anims.retain(|a| a.kind != k);
                    self.anims.push(ovc_effects::anim::Anim::new(k));
                }
            }
        }
        self.opposite = new;
        self.show_opposite_word();
    }

    /// Put the word of the current opposite on the picture, or take it off.
    fn show_opposite_word(&mut self) {
        match self.opposite.filter(|_| self.opposite_words) {
            Some((i, j)) => {
                let (word, zh, _) = OPPOSITES[i][j];
                let def = banner::BannerDef {
                    title: word.into(),
                    subtitle: zh.into(),
                    style: banner::Style::Candy,
                    color: if j == 0 { 3 } else { 0 },
                    icon: String::new(),
                    // Beside the tiny picture, not over it.
                    place: if word == "Small" { banner::Place::Left } else { banner::Place::Center },
                    stay: 0,
                    size: 0.24,
                };
                self.word = Some(banner::Live::new(def, None));
            }
            None => {
                if let Some(b) = &mut self.word {
                    b.hide();
                }
            }
        }
    }

    /// A narrower (4:3) app sees the picture with its sides trimmed (see the camera plugin's
    /// `fit`): the fraction of the width it loses on each side, to keep signs clear of it.
    fn trimmed(&self, w: u32, h: u32) -> f32 {
        match self.vcam.consumer() {
            Some((cw, ch)) if cw > 0 && ch > 0 && h > 0 => {
                let r = (w as f32 / h as f32) / (cw as f32 / ch as f32);
                if r > 1.005 && r <= 1.34 { (1.0 - 1.0 / r) / 2.0 } else { 0.0 }
            }
            _ => 0.0,
        }
    }

    /// Something with lettering or numbers is on: drawn after mirroring, never flipped.
    fn signs_on(&self) -> bool {
        self.banner.is_some() || self.word.is_some() || self.tools.active()
    }

    /// Color grade is on by default but a no-op at its neutral settings.
    fn cg_active(&self) -> bool {
        self.cg_on && !self.cg.is_identity()
    }

    /// Only blur / chroma key need the GPU. A GPU pass costs a full-frame upload, readback
    /// and CPU/GPU sync per frame — more than the color grade itself — so color grade alone
    /// runs on the CPU (`ColorGrade::apply_fast`) and joins the GPU chain only when that
    /// chain runs anyway.
    fn gpu_needed(&self) -> bool {
        self.blur_on || self.ck_on
    }

    /// Effects run in the GPU chain (empty when no GPU pass is needed).
    fn enabled(&self) -> Vec<&dyn Effect> {
        let mut v: Vec<&dyn Effect> = Vec::new();
        if !self.gpu_needed() {
            return v;
        }
        if self.cg_active() {
            v.push(&self.cg);
        }
        if self.blur_on {
            v.push(&self.blur);
        }
        if self.ck_on {
            v.push(&self.ck);
        }
        v
    }

    fn rebuild_chain_if_needed(&mut self) {
        let sig = (self.cg_active(), self.blur_on, self.ck_on, self.w, self.h);
        if self.chain.is_some() && sig == self.chain_sig {
            return;
        }
        self.chain_sig = sig;
        let fx = self.enabled();
        if fx.is_empty() || self.w == 0 {
            self.chain = None;
            return;
        }
        let shaders: Vec<&str> = fx.iter().map(|e| e.wgsl()).collect();
        let sizes: Vec<usize> = fx.iter().map(|e| e.uniform_bytes().len()).collect();
        self.chain = EffectChain::new(&self.gpu, self.w, self.h, &shaders, &sizes, OutputMode::Rgba).ok();
    }

    /// Run the pipeline on a new input frame (`None`: again on the held one), feed the
    /// virtual camera, and — when the UI wants one — build its preview and wake it.
    fn run(&mut self, ui: &egui::Context, input: Option<(&Arc<[u8]>, u32, u32)>) {
        if let Some((data, w, h)) = input {
            // Frozen: keep the held picture; effects still run on it every frame.
            if !self.frozen || self.cur_rgba.is_empty() {
                let Some((seq, data)) = self.sync_with_matte(data, w, h) else { return };
                self.cur_seq = seq;
                if (w, h) != (self.w, self.h) {
                    self.w = w;
                    self.h = h;
                    self.chain = None;
                }
                self.cur_rgba = data;
            }
        }
        if self.cur_rgba.is_empty() || self.w == 0 {
            return;
        }
        self.dirty = false;
        self.last_run = std::time::Instant::now();
        let t_process = std::time::Instant::now();
        if self.clip {
            self.run_clip(ui, t_process);
            return;
        }
        self.rebuild_chain_if_needed();
        let uniforms: Vec<Vec<u8>> = self.enabled().iter().map(|e| e.uniform_bytes()).collect();
        let (w, h) = (self.w, self.h);
        let overlays_on = self.overlays.iter().any(|o| o.on) || self.maker_preview.is_some() || self.signs_on();
        let raw = self.lms_src.as_ref().and_then(|l| l.lock().unwrap().clone());
        // Smooth landmark jitter (masks shimmer otherwise), but jump straight to big moves
        // so masks never lag behind a turning head.
        let landmarks = if self.frozen {
            // The face in the held picture doesn't move: keep masks where they were.
            self.smooth_lms.take()
        } else {
            match (raw, self.smooth_lms.take()) {
                (Some(new), Some(mut old)) if old.len() == new.len() => {
                    let jump = new.iter().zip(&old).map(|(a, b)| (a[0] - b[0]).abs() + (a[1] - b[1]).abs()).fold(0.0, f32::max);
                    let k = if jump > 0.04 { 1.0 } else { 0.55 };
                    for (o, n) in old.iter_mut().zip(&new) {
                        o[0] += (n[0] - o[0]) * k;
                        o[1] += (n[1] - o[1]) * k;
                    }
                    Some(old)
                }
                (new, _) => new,
            }
        };
        self.smooth_lms = landmarks.clone();

        // 1. Color: grade + filter fused into ONE matrix pass (when the GPU chain runs
        //    for blur/chroma key, the grade is already in it and only the filter is left).
        let filter_m = self.filter.matrix().mix(self.filter_amount.clamp(0.0, 1.0));
        let color = if self.chain.is_some() {
            filter_m
        } else if self.cg_active() {
            self.cg.matrix().then(&filter_m)
        } else {
            filter_m
        };
        // Camera boost: its light/color correction rides in the same color pass.
        let color = if self.boost_on {
            self.boost.observe(&self.cur_rgba, w, h);
            color.then(&self.boost.matrix())
        } else {
            color
        };
        let color_on = !color.is_identity();

        // 0. Virtual background: the person in front of the chosen background (everything
        //    below then works on that picture).
        self.vbg.release_unused();
        let mut bgbuf = std::mem::take(&mut self.bgbuf);
        let bg_on = self.vbg.active() && self.vbg.composite(&self.cur_rgba, self.cur_seq, w, h, &mut bgbuf);
        let inset = self.trimmed(w, h);
        self.place_card(w, h, inset);
        let base: &[u8] = if bg_on { &bgbuf } else { &self.cur_rgba };

        // Effects into the reused `work` buffer — or, with nothing to do, use the shared
        // camera frame as-is (no copy at all).
        let mut use_work = if let Some(chain) = self.chain.as_mut() {
            let refs: Vec<&[u8]> = uniforms.iter().map(|v| v.as_slice()).collect();
            let out = chain.process(&self.gpu, base, &refs);
            self.work.clear();
            self.work.extend_from_slice(out);
            if color_on {
                self.work2.resize(self.work.len(), 0);
                color.apply(&self.work, &mut self.work2);
                std::mem::swap(&mut self.work, &mut self.work2);
            }
            true
        } else if color_on {
            self.work.resize(base.len(), 0);
            color.apply(base, &mut self.work);
            true
        } else {
            false
        };

        // Camera boost: calmer grain (one extra pass).
        if self.boost_on {
            if !use_work {
                self.work.clear();
                self.work.extend_from_slice(base);
                use_work = true;
            }
            self.boost.detail(&mut self.work, &mut self.work2, w, h);
        }

        // 2. Distortion (reads one buffer, writes the other). Bulge/pinch/swirl can
        //    follow the face: centered on the nose tip, sized to the face width.
        if self.warp.kind != WarpKind::Big {
            self.zoom_at = None;
        }
        if self.warp.is_active() {
            let mut warp = self.warp;
            self.warp_r.eyes = None;
            if warp.kind.has_center() && self.warp_follow_face {
                if let Some(l) = landmarks.as_ref().filter(|l| l.len() >= 68) {
                    let aspect = w as f32 / h as f32;
                    let mean = |r: std::ops::Range<usize>| {
                        let n = r.len() as f32;
                        l[r].iter().fold([0.0f32; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n])
                    };
                    let face_w = ((l[16][0] - l[0][0]) * aspect).abs();
                    let (at, size) = match warp.kind {
                        // The whole head: a little above the nose, hair and chin included.
                        WarpKind::BigHead | WarpKind::SmallHead => ([l[30][0], l[30][1] - face_w * 0.12], face_w * 1.1),
                        WarpKind::BigMouth => (mean(48..68), ((l[54][0] - l[48][0]) * aspect).abs() * 1.25),
                        WarpKind::BigEyes => {
                            let (a, b) = (mean(36..42), mean(42..48));
                            self.warp_r.eyes = Some([a, b]);
                            // As big as fits without the two circles meeting.
                            (a, (((b[0] - a[0]) * aspect).powi(2) + (b[1] - a[1]).powi(2)).sqrt() * 0.49)
                        }
                        WarpKind::Big => {
                            let z = self.zoom_at.get_or_insert(l[30]);
                            z[0] += (l[30][0] - z[0]) * 0.12;
                            z[1] += (l[30][1] - z[1]) * 0.12;
                            (*z, warp.radius)
                        }
                        _ => (l[30], face_w * 0.55),
                    };
                    [warp.cx, warp.cy] = at;
                    warp.radius = (size * self.warp.radius / 0.35).clamp(0.05, 1.0);
                }
            }
            let src: &[u8] = if use_work { &self.work } else { base };
            self.work2.resize(src.len(), 0);
            self.warp_r.apply(&warp, src, &mut self.work2, w, h, self.started.elapsed().as_secs_f32());
            std::mem::swap(&mut self.work, &mut self.work2);
            use_work = true;
        }

        // 3. Look, vignette, animated overlays and effect layers draw in place.
        if (overlays_on || self.vignette_amount > 0.0 || !self.anims.is_empty() || self.look != Look::None) && !use_work {
            self.work.clear();
            self.work.extend_from_slice(base);
            use_work = true;
        }
        if self.look != Look::None {
            self.look_r.apply(self.look, &mut self.work, w, h, self.started.elapsed().as_secs_f32(), self.look_amount);
        }
        if self.vignette_amount > 0.0 {
            self.vignette.apply(&mut self.work, w, h, self.vignette_amount.clamp(0.0, 1.0));
        }
        let dt = self.last_anim.elapsed().as_secs_f32();
        self.last_anim = std::time::Instant::now();
        for a in &mut self.anims {
            a.render(&mut self.work, w, h, dt, self.anim_amount);
        }

        // Preview only as often as the UI shows it (every frame in front, every 3rd in the
        // background, never minimized).
        let preview_due = self.preview_needed || (self.ui_every != 0 && (self.processed + 1) % self.ui_every as u64 == 0);
        // Mirror on: the preview flips the camera, but placed layers (speech bubbles,
        // letters…) and the name banner must still read normally. Keep the picture without
        // them in `under` (face stickers drawn there too: they flip with the face).
        // Mirror on: the virtual camera gets that mirrored picture too, every frame.
        let mirror_out = self.mirror;
        let readable = (preview_due || mirror_out)
            && self.mirror
            && use_work
            && (self.signs_on() || self.overlays.iter().any(|o| o.on && !o.follows_face()));
        if readable {
            self.under.clear();
            self.under.extend_from_slice(&self.work);
        }

        for ov in self.overlays.iter_mut().filter(|o| o.on).chain(self.card.iter_mut()) {
            let rgba = &mut self.work[..];
            if ov.anchor.is_some() {
                // Face sticker (hat, glasses, beard…): placed relative to the eyes.
                match landmarks.as_deref() {
                    Some(lms) => {
                        ov.composite_face(rgba, w, h, lms);
                        if readable {
                            ov.redraw_face(&mut self.under, w, h);
                        }
                    }
                    None => ov.drawn = None, // no face in view: hidden
                }
                continue;
            }
            ov.composite(rgba, w, h);
        }
        // The Effect Maker's effect on the face, and the name banner on top of everything.
        if let Some(ov) = &mut self.maker_preview {
            match landmarks.as_deref() {
                Some(lms) => {
                    ov.composite_face(&mut self.work, w, h, lms);
                    if readable {
                        ov.redraw_face(&mut self.under, w, h);
                    }
                }
                None => ov.drawn = None,
            }
        }
        self.tools.inset_x = inset;
        for b in [&mut self.word, &mut self.banner].into_iter().flatten() {
            b.inset_x = inset;
        }
        draw_signs(&mut self.tools, &mut self.word, &mut self.banner, &mut self.work, w, h);
        let rgba: &[u8] = if use_work { &self.work } else { base };
        // Testing aid: OVC_DUMP=<dir> saves every 15th composited frame (virtual background
        // tuning on a recorded clip).
        if bg_on && self.cur_seq % 15 == 0 {
            if let Some(dir) = std::env::var_os("OVC_DUMP") {
                if let Some(img) = image::RgbaImage::from_raw(w, h, rgba.to_vec()) {
                    let _ = image::DynamicImage::ImageRgba8(img).to_rgb8().save(Path::new(&dir).join(format!("f{:05}.png", self.cur_seq)));
                }
            }
        }

        // The mirrored picture with placed layers and the name unflipped on top (preview
        // and what the meeting gets).
        let mut mview_ok = false;
        if readable || mirror_out {
            let src: &[u8] = if readable { &self.under } else { rgba };
            let row = w as usize * 4;
            self.mview.resize(src.len(), 0);
            for (d, s) in self.mview.chunks_exact_mut(row).zip(src.chunks_exact(row)) {
                for (dp, sp) in d.chunks_exact_mut(4).zip(s.chunks_exact(4).rev()) {
                    dp.copy_from_slice(sp);
                }
            }
            if readable {
                for ov in self.overlays.iter().filter(|o| o.on && !o.follows_face()) {
                    ov.blit_mirrored(&mut self.mview, w, h);
                }
                // The word's picture stays on its side, over its caption.
                if let Some(o) = self.card.as_ref().filter(|o| !o.follows_face()) {
                    let (_, tw, th) = o.cache_key;
                    if o.cache.len() == (tw * th * 4) as usize {
                        let at = ((o.pos[0] * w as f32).round() as i32, (o.pos[1] * h as f32).round() as i32);
                        blend_over(&mut self.mview, w, h, &o.cache, tw, th, at, 1.0);
                    }
                }
                draw_signs(&mut self.tools, &mut self.word, &mut self.banner, &mut self.mview, w, h);
            }
            mview_ok = true;
        }

        // Feed the final frame (effects + overlays, mirrored when Mirror is on).
        let t_vcam = std::time::Instant::now();
        if mirror_out && mview_ok {
            self.vcam.frame(&self.mview, w, h);
        } else {
            self.vcam.frame(rgba, w, h);
        }

        // Preview: only when due (see `preview_due`), and only as large as it is drawn.
        let t_preview = std::time::Instant::now();
        self.processed += 1;
        if preview_due {
            self.preview_needed = false;
            self.preview = Some(if mview_ok {
                preview_image(&self.mview, w, h, self.preview_px, false)
            } else {
                preview_image(rgba, w, h, self.preview_px, self.mirror)
            });
            // A non-zero delay: egui paints a zero-delay request twice.
            ui.request_repaint_after(std::time::Duration::from_nanos(1));
        }
        self.perf.0 += 1;
        self.perf.1 += (t_vcam - t_process).as_secs_f64();
        self.perf.2 += (t_preview - t_vcam).as_secs_f64();
        self.perf.3 += t_preview.elapsed().as_secs_f64();
        self.bgbuf = bgbuf;
    }
}

struct Studio {
    /// The picture pipeline, run by the capture thread.
    fx: Arc<Mutex<Fx>>,
    cap: Capture,
    cameras: Vec<CameraInfo>,
    current: Spec,
    sel_res: (u32, u32),
    sel_fps: u32,
    mirror: bool,
    /// Picture held still (effects keep animating on it); `freeze_tick` paces the redraws.
    frozen: bool,
    freeze_tick: std::time::Instant,
    /// OVC_PERF timing log.
    perf: Option<Perf>,
    /// Transport slider position while being dragged.
    scrub: Option<f64>,


    // Color filters / distortions (CPU, see ovc_effects::cpu).

    load_err: Option<String>,

    // Sources besides the camera.
    /// The camera to go back to from the screen / a video.
    last_camera: Option<u32>,
    screen_area: Option<screen::Area>,
    media_path: Option<PathBuf>,
    /// Area picking in progress: when to open the picker (after MarkCam minimizes), then
    /// the picker's answer.
    area_pick: Option<(std::time::Instant, Option<std::sync::mpsc::Receiver<Option<screen::Area>>>)>,
    /// Whether MarkCam's window is currently hidden from screen capture.
    capture_hidden: bool,

    // Audio: MarkCam Microphone + the sound of played videos / links.
    audio_ctl: Arc<audio::Controls>,
    audio_engine: Option<audio::Engine>,
    /// What the running engine was started for `(feed the cable, microphone)`.
    audio_key: Option<(bool, Option<String>)>,
    audio_route: bool,
    audio_mic: Option<String>,
    mics: Vec<audio::Device>,
    /// The virtual cable: `None` = not installed, `Some(named as MarkCam)`.
    cable: Option<bool>,
    audio_setup: Option<audio::Setup>,
    // Links.
    tools_fetch: Option<tools::Fetch>,
    link_dialog: Option<String>,
    /// A link waiting for yt-dlp / ffmpeg to finish downloading.
    pending_link: Option<String>,
    /// The "IP camera / phone" dialog while open.
    ipcam_dialog: Option<IpCamForm>,
    /// An IP camera waiting for ffmpeg to be fetched.
    pending_ipcam: Option<String>,
    /// IP cameras / phones used before (full stream addresses), newest first.
    ip_cameras: Vec<String>,
    /// Effects tab: a whole-picture effects page open (weather, looks…).
    fx_page: Option<FxPage>,
    /// Effects tab: the Favorites view is open.
    favorites: bool,
    /// The whole-picture effects in "Active effects", in order; true = hidden with the eye.
    pics: Vec<(active::PicFx, bool)>,
    /// The Learn words page.
    lesson: words::Lesson,
    /// The effect list: open tab, being edited, a row being dragged / renamed, the open
    /// tab's name as typed, and the tab a new category goes into.
    fx_group: String,
    edit_list: bool,
    row_dragged: bool,
    row_name: Option<(String, String)>,
    tab_name: Option<(String, String)>,
    new_in: Option<String>,
    /// OVC_TEST_DRAG=x1,y1>x2,y2: a drag after the test clicks.
    test_drag: Vec<f32>,
    /// What "Hide all" hid: how many placed effects there were, which were on, and the
    /// whole-picture ones.
    hid_all: Option<(usize, Vec<usize>, Vec<active::PicFx>)>,
    /// How effects taken off the picture were placed (by thumbnail key).
    placed: std::collections::HashMap<String, active::Placement>,
    /// The timer hidden there, and whether it was running.
    off_timer: Option<(classtools::Timer, bool)>,
    /// Adjust tab, camera settings: the camera last opened (key; `None` = none) and when.
    camctl_tried: Option<String>,
    camctl_opened: std::time::Instant,
    /// Adjust tab, camera settings: the camera it shows: (key, device, its settings).
    camctl_dev: Option<(String, camctl::Device, Vec<camctl::Info>)>,
    /// Remembered camera settings per camera (`camctl::key`), set again when it starts.
    camera_controls: std::collections::BTreeMap<String, Vec<camctl::Saved>>,
    /// The camera was streaming last frame (its settings are set again when it starts).
    camctl_streaming: bool,
    /// When the camera settings window last re-read the camera.
    camctl_read: std::time::Instant,
    last_link: String,
    /// Videos and links played lately (see `Settings::recent_media`).
    recent_media: Vec<String>,
    /// See `Settings::login_start_set`.
    login_start_set: bool,
    /// Max lines for links (360 / 480 / 720 / 1080).
    link_quality: u32,
    video_dl: Option<link::Download>,
    last_download: Option<PathBuf>,
    /// Folder picked for downloads (`None` = Videos\MarkCam).
    download_dir: Option<PathBuf>,
    /// Browser for YouTube's sign-in (`None` = never), see [`link::set_youtube_login`].
    youtube_login: Option<String>,

    // Performance options (Setup tab).
    /// Preview fps while MarkCam is behind another window (30 / 15 / 5 / 0).
    bg_preview_fps: u32,
    /// The chosen theme, and the one the widgets are styled with now.
    theme_id: String,
    theme_shown: String,
    /// "Start with Windows" as last read from the registry.
    autostart: bool,
    /// Launched by the Windows Run entry: minimize on the first frame.
    start_minimized: bool,

    // Virtual background.
    seg: Option<vbg::SegWorker>,
    seg_idle_since: Option<std::time::Instant>,
    /// Background files offered (re-read when the tab opens after a change).
    bg_files: Option<Vec<(&'static str, PathBuf)>>,
    bg_thumbs: std::collections::HashMap<usize, egui::TextureHandle>,
    /// Eyedropper armed: the next click on the picture picks the key color.
    picking_key: bool,

    // Effect browser.
    lib: library::Library,
    thumbs: library::Thumbs,
    query: String,
    category: Option<String>,
    tab: Tab,
    cat_dialog: Option<CatDialog>,

    // Persistence: what was last written to settings.json, and when we last checked.
    saved: settings::Settings,
    save_check: std::time::Instant,
    shot_requested: bool,
    /// OVC_TEST_CLICKS left to do (right button?, x, y), and frames since the last one.
    test_clicks: Vec<(bool, f32, f32)>,
    test_wait: u32,

    // Preview manipulation of overlays.
    selected: Option<usize>,
    drag_mode: Option<DragMode>,
    grab: (f32, f32),

    // Virtual camera output ("MarkCam" in ClassIn/Zoom).
    vcam_state: vcam::InstallState,
    vcam_installing: Option<Arc<AtomicBool>>,

    // Face tracking (for mask effects).
    face_models: Option<PathBuf>,
    tracker: Option<FaceWorker>,
    download: Option<Download>,

    /// Physical pixel size the preview is drawn at (from the last layout), so the preview
    /// texture is only as large as it is shown.
    preview_px: (f32, f32),
    /// When the last face mask was turned off; the tracker is shut down after a grace period.
    face_idle_since: Option<std::time::Instant>,


    // Effect Maker window and name banners.
    maker: Option<maker::Maker>,
    fetch: maker::Fetcher,
    banners: Vec<banner::BannerDef>,
    banner_sel: usize,
    /// The user's name for the effects "With your name", and when it was last typed in (they
    /// are drawn again once the typing stops).
    my_name: String,
    name_typed: Option<std::time::Instant>,
    banner_previews: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// Show the banner as soon as its icon has downloaded.
    banner_pending: bool,
    banner_wait: std::time::Instant,
    about_open: bool,
    /// The "new MarkCam" window.
    update_open: bool,
    /// An app (ClassIn…) shows the MarkCam camera right now (no installing then).
    vcam_live: bool,
    /// Why the last install attempt didn't start (the Windows prompt was declined…).
    update_err: Option<String>,

    tex: Option<egui::TextureHandle>,
    fps: f32,
    last: std::time::Instant,
    last_processed: u64,
}

impl Studio {
    fn new(ctx: egui::Context) -> anyhow::Result<Self> {
        #[cfg(target_os = "linux")]
        quit_on_signal(ctx.clone());
        theme::apply(&ctx);
        let cfg = settings::load();
        let fx = Arc::new(Mutex::new(Fx::new(GpuContext::new()?)));
        hotkeys::start(ctx.clone(), fx.clone());
        let mut s = Self {
            fx: fx.clone(),
            cap: Capture::start(ctx, fx),
            cameras: list_cameras().unwrap_or_default(),
            current: Spec::Test,
            sel_res: (1280, 720),
            sel_fps: 30,
            mirror: false,
            frozen: false,
            freeze_tick: std::time::Instant::now(),
            perf: Perf::from_env(),
            scrub: None,
            load_err: None,
            last_camera: None,
            screen_area: None,
            media_path: None,
            area_pick: None,
            capture_hidden: false,
            audio_ctl: audio::Controls::new(),
            audio_engine: None,
            audio_key: None,
            audio_route: true,
            audio_mic: None,
            mics: audio::microphones(),
            cable: audio::cable().map(|_| audio::cable_named()),
            audio_setup: None,
            tools_fetch: None,
            link_dialog: None,
            pending_link: None,
            ipcam_dialog: None,
            pending_ipcam: None,
            ip_cameras: Vec::new(),
            fx_page: None,
            favorites: std::env::var_os("OVC_TEST_FAVORITES").is_some(),
            pics: Vec::new(),
            hid_all: None,
            lesson: Default::default(),
            fx_group: String::new(),
            edit_list: false,
            row_dragged: false,
            row_name: None,
            tab_name: None,
            new_in: None,
            test_drag: std::env::var("OVC_TEST_DRAG").ok().map(|s| s.split([',', '>']).filter_map(|v| v.trim().parse().ok()).collect()).unwrap_or_default(),
            placed: Default::default(),
            off_timer: None,
            camctl_tried: None,
            camctl_opened: std::time::Instant::now(),
            camctl_dev: None,
            camera_controls: Default::default(),
            camctl_streaming: false,
            camctl_read: std::time::Instant::now(),
            last_link: String::new(),
            recent_media: Vec::new(),
            login_start_set: false,
            link_quality: 360,
            video_dl: None,
            last_download: None,
            download_dir: None,
            youtube_login: None,
            bg_preview_fps: 30,
            theme_id: "midnight".into(),
            theme_shown: "midnight".into(),
            autostart: autostart::enabled(),
            start_minimized: std::env::args().any(|a| a == autostart::MINIMIZED_FLAG),
            seg: None,
            seg_idle_since: None,
            bg_files: None,
            bg_thumbs: std::collections::HashMap::new(),
            picking_key: false,
            lib: library::Library::start(),
            thumbs: library::Thumbs::start(),
            query: String::new(),
            category: None,
            tab: Tab::Effects,
            cat_dialog: None,
            saved: cfg.clone(),
            save_check: std::time::Instant::now(),
            shot_requested: false,
            test_clicks: std::env::var("OVC_TEST_CLICKS").unwrap_or_default().split(';').filter_map(|c| {
                let (x, y) = c.trim().trim_start_matches('r').split_once(',')?;
                Some((c.trim().starts_with('r'), x.parse().ok()?, y.parse().ok()?))
            }).collect(),
            test_wait: 0,
            selected: None,
            drag_mode: None,
            grab: (0.0, 0.0),
            vcam_state: vcam::install_state(),
            vcam_installing: None,
            face_models: find_models(),
            tracker: None,
            download: None,
            preview_px: (0.0, 0.0),
            face_idle_since: None,
            maker: None,
            fetch: maker::Fetcher::default(),
            banners: vec![banner::BannerDef::default()],
            banner_sel: 0,
            my_name: String::new(),
            name_typed: None,
            banner_previews: std::collections::HashMap::new(),
            banner_pending: false,
            banner_wait: std::time::Instant::now(),
            about_open: false,
            update_open: false,
            vcam_live: false,
            update_err: None,
            tex: None,
            fps: 0.0,
            last: std::time::Instant::now(),
            last_processed: 0,
        };
        s.apply_settings(&cfg);
        if std::env::var_os("OVC_CAMCTL").is_some() {
            s.tab = Tab::Adjust;
        }
        // Testing aid: OVC_FX_PAGE=words|class|opposites|festive|weather|animated|distortion|look|filter opens that page.
        s.fx_page = std::env::var("OVC_FX_PAGE").ok().and_then(|p| {
            [FxPage::Words, FxPage::Rewards, FxPage::Sounds, FxPage::Card, FxPage::Class, FxPage::Opposites, FxPage::Festive, FxPage::Weather, FxPage::Animated, FxPage::Distortion, FxPage::Look, FxPage::Filter]
                .into_iter()
                .find(|f| format!("{f:?}").eq_ignore_ascii_case(&p))
        });
        // A virtual-cable install may have made itself Windows' default speakers /
        // microphone (then nothing is heard): put the real devices back.
        let fixed = audio::fix_defaults();
        if !fixed.is_empty() {
            s.load_err = Some(format!("restored Windows sound devices: {}", fixed.join(", ")));
        }
        // Test runs (OVC_TEST=1): never open the real webcam, never feed the virtual camera
        // — whatever the settings say — so a test can't disturb a call in progress.
        if std::env::var_os("OVC_TEST").is_some() {
            s.fx.lock().unwrap().vcam.on = false;
            // OVC_TEST_SCREEN=x,y,w,h tests the screen source (never the webcam).
            let area = std::env::var("OVC_TEST_SCREEN").ok().and_then(|v| {
                let n: Vec<i64> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                (n.len() == 4).then(|| screen::Area { x: n[0] as i32, y: n[1] as i32, w: n[2] as u32, h: n[3] as u32 })
            });
            s.current = area.map_or(Spec::Test, Spec::Screen);
            // OVC_TEST_MEDIA=<file> tests the video source / transport bar.
            if let Some(p) = std::env::var_os("OVC_TEST_MEDIA") {
                s.current = Spec::Media(PathBuf::from(p));
            }
            // OVC_TEST_BANNER=1 shows the name banner; OVC_TEST_MAKER=<project.maker.json>
            // opens the Effect Maker with that project (screenshot tests).
            if std::env::var_os("OVC_TEST_BANNER").is_some() {
                s.banner_pending = true;
            }
            s.about_open = std::env::var_os("OVC_TEST_ABOUT").is_some();
            // Testing aid: OVC_TEST_UPDATE=1 opens the update window (with MARKCAM_PRETEND_VERSION
            // in a public debug build); =ready also takes an installer already downloaded.
            if let Some(v) = std::env::var_os("OVC_TEST_UPDATE") {
                selfupdate::check();
                if v == "ready" {
                    selfupdate::start_download();
                }
                s.update_open = true;
            }
            s.picking_key = std::env::var_os("OVC_TEST_LOUPE").is_some();
            if let Some(p) = std::env::var_os("OVC_TEST_MAKER") {
                if let Ok(project) = maker::load_project(Path::new(&p)) {
                    s.maker = Some(maker::Maker::open(project));
                }
            }
            // OVC_TEST_LINK=<url> tests links with the installed tools.
            if let Ok(u) = std::env::var("OVC_TEST_LINK") {
                s.current = Spec::Link(u, 360);
            }
            // OVC_TEST_IPCAM=<url> tests an IP camera; OVC_TEST_IPCAM_DIALOG=1 opens its dialog.
            if let Ok(u) = std::env::var("OVC_TEST_IPCAM") {
                s.ip_cameras = vec![u.clone()];
                s.current = Spec::IpCam(u);
            }
            if std::env::var_os("OVC_TEST_IPCAM_DIALOG").is_some() {
                s.ipcam_dialog = Some(IpCamForm::default());
            }
            s.cap.set(s.current.clone());
        }
        // Explicit override for testing: OVC_CAMERA=<index>.
        if let Ok(idx) = std::env::var("OVC_CAMERA").unwrap_or_default().parse::<u32>() {
            let spec = Spec::Camera { idx, w: s.sel_res.0, h: s.sel_res.1, fps: s.sel_fps };
            s.current = spec.clone();
            s.cap.set(spec);
        }
        Ok(s)
    }

    /// Restore everything from saved settings: camera (matched by name, then index),
    /// format, effect parameters and the effect layers.
    fn apply_settings(&mut self, c: &settings::Settings) {
        let fx_arc = self.fx.clone();
        let mut fx_guard = fx_arc.lock().unwrap();
        let fx: &mut Fx = &mut fx_guard;
        self.sel_res = c.res;
        self.sel_fps = c.fps;
        self.mirror = c.mirror;
        fx.cg_on = c.cg_on;
        let [brightness, contrast, saturation, temperature] = c.cg;
        fx.cg.params = ovc_effects::builtin::ColorGradeParams { brightness, contrast, saturation, temperature };
        fx.blur_on = c.blur_on;
        fx.blur.params.radius = c.blur_radius;
        // The old "Green screen (chroma key to black)" in Adjust is gone (Background → Color
        // key does it with a picture): never left on where nobody can turn it off.
        fx.ck_on = false;
        fx.ck.params.key_rgb = c.ck_rgb;
        fx.ck.params.similarity = c.ck_similarity;
        fx.ck.params.smoothness = c.ck_smoothness;
        fx.filter = Filter::from_id(&c.filter);
        fx.filter_amount = c.filter_amount;
        fx.look = Look::from_id(&c.look);
        fx.look_amount = c.look_amount;
        fx.vignette_amount = c.vignette;
        fx.boost_on = c.camera_boost;
        fx.warp = Warp {
            kind: WarpKind::from_id(&c.warp),
            cx: c.warp_center[0],
            cy: c.warp_center[1],
            radius: c.warp_radius,
            strength: c.warp_strength,
        };
        fx.warp_follow_face = c.warp_follow_face;
        self.pics = c.hidden_fx.iter().filter_map(|s| active::PicFx::from_id(s)).map(|p| (p, true)).collect();
        fx.anims = c.anims.iter().filter_map(|s| AnimKind::from_id(s)).map(ovc_effects::anim::Anim::new).collect();
        fx.anim_amount = c.anim_amount;
        self.audio_route = c.audio_route;
        self.audio_mic = c.audio_mic.clone().filter(|id| self.mics.iter().any(|m| &m.id == id));
        audio::Controls::set(&self.audio_ctl.mic_gain, c.mic_gain);
        audio::Controls::set(&self.audio_ctl.media_gain, c.media_gain);
        self.audio_ctl.monitor.store(c.hear_media, Ordering::Relaxed);
        self.audio_ctl.voice.store(c.voice_mode.min(voice::BEST), Ordering::Relaxed);
        self.audio_ctl.voice_strength.store(c.voice_strength.clamp(1, 5), Ordering::Relaxed);
        self.last_link = c.last_link.clone();
        self.recent_media = c.recent_media.clone();
        self.ip_cameras = c.ip_cameras.clone();
        self.camera_controls = c.camera_controls.clone();
        // Linux: ClassIn (Chromium) lists the MarkCam camera only if MarkCam already runs when
        // ClassIn starts (v4l2loopback announces a camera once a picture is sent). Starting at
        // login, minimized, makes that the normal case. On once; the user can turn it off.
        self.login_start_set = c.login_start_set;
        if cfg!(not(windows)) && !self.login_start_set && std::env::var_os("OVC_TEST").is_none() {
            if autostart::set(true).is_ok() {
                self.autostart = autostart::enabled();
            }
            self.login_start_set = true;
        }
        self.link_quality = c.link_quality;
        // Never on in a test run, not even for a moment (see `Studio::new`).
        fx.vcam.on = c.vcam_on && std::env::var_os("OVC_TEST").is_none();
        self.tab = Tab::from_id(&c.tab);
        if !c.banners.is_empty() {
            self.banners = c.banners.clone();
            self.banner_sel = c.banner_sel.min(self.banners.len() - 1);
        }
        (self.lesson.hint, self.lesson.zh, self.lesson.right) = (c.word_hint, c.word_zh, c.word_right);
        (fx.tools.reward, fx.tools.reward_right, fx.tools.sound) = (c.reward, c.reward_right, c.reward_sound);
        fx.tools.places = c.reward_places;
        fx.tools.wheel.set_max(c.wheel_max);
        fx.tools.wheel.right = c.wheel_right;
        self.fx_group = c.fx_group.clone();
        audio::Controls::set(&self.audio_ctl.sfx_gain, c.sfx_gain);
        self.my_name = c.my_name.clone();
        // Someone who made their own name banner has already told us their name.
        if self.my_name.is_empty() && self.banners[self.banner_sel] != banner::BannerDef::default() {
            self.my_name = self.banners[self.banner_sel].title.trim().to_string();
        }
        nametag::set(&self.my_name);
        self.category = c.category.clone();
        self.bg_preview_fps = c.preview_fps_behind;
        self.theme_id = c.theme.clone();
        fx.idle_camera = c.idle_camera;
        fx.vbg.choice = vbg::Choice::from_id(&c.background);
        fx.vbg.blur = c.background_blur;
        fx.vbg.quality = c.background_quality;
        fx.vbg.key_mode = c.key_mode;
        fx.vbg.keys = c.key_colors.clone();
        fx.vbg.key_sim = c.key_similarity;
        fx.vbg.key_smooth = c.key_smoothness;
        fx.vbg.key_ai = c.key_ai;
        self.download_dir = c.download_dir.clone();
        link::set_downloads_dir(self.download_dir.clone());
        self.youtube_login = c.youtube_login.clone();
        link::set_youtube_login(self.youtube_login.clone());
        fx.overlays = c.layers.iter().filter_map(overlay_from_saved).collect();

        let cam = c
            .camera_name
            .as_ref()
            .and_then(|n| self.cameras.iter().find(|ci| &ci.name == n))
            .or_else(|| c.camera_index.and_then(|i| self.cameras.iter().find(|ci| ci.index == i)))
            .map(|ci| ci.index);
        // First run (nothing saved): use the first real camera rather than the test pattern.
        let cam = if c.camera_name.is_none() && c.camera_index.is_none() && *c == settings::Settings::default() {
            self.cameras.first().map(|ci| ci.index)
        } else {
            cam
        };
        self.last_camera = cam;
        self.screen_area = c.screen_area;
        self.media_path = c.media_path.clone();
        // Test runs (OVC_TEST) never open the real webcam (or the screen).
        if std::env::var_os("OVC_TEST").is_some() {
            return;
        }
        let spec = match (c.source.as_str(), c.screen_area, &c.media_path) {
            ("screen", Some(a), _) => Some(Spec::Screen(a)),
            ("media", _, Some(p)) if p.is_file() => Some(Spec::Media(p.clone())),
            ("ipcam", _, _) if !c.ip_cameras.is_empty() && tools::ffmpeg().is_file() => Some(Spec::IpCam(c.ip_cameras[0].clone())),
            _ => cam.map(|idx| self.open_camera(idx)),
        };
        if let Some(spec) = spec {
            self.current = spec.clone();
            self.cap.set(spec);
        }
    }

    fn set_frozen(&mut self, on: bool) {
        self.frozen = on;
        self.freeze_tick = std::time::Instant::now();
    }

    /// Switch the picture to `spec` (remembering the camera for "Back to camera").
    fn switch_to(&mut self, spec: Spec) {
        self.frozen = false;
        if let Spec::Camera { idx, .. } = spec {
            self.last_camera = Some(idx);
        }
        let recent = match &spec {
            Spec::Media(p) => Some(format!("file:{}", p.display())),
            Spec::Link(u, _) => Some(format!("link:{u}")),
            _ => None,
        };
        if let Spec::IpCam(u) = &spec {
            self.ip_cameras.retain(|x| !ipcam::same_camera(x, u));
            self.ip_cameras.insert(0, u.clone());
            self.ip_cameras.truncate(8);
        }
        if let Some(r) = recent {
            self.recent_media.retain(|x| *x != r);
            self.recent_media.insert(0, r);
            self.recent_media.truncate(8);
        }
        if spec != self.current {
            self.current = spec.clone();
            self.cap.set(spec);
        }
    }

    /// Testing aid: with `OVC_SCREENSHOT=<file.png>` the app captures its own window ~6 s
    /// after start, saves it and exits (`OVC_QUERY` pre-fills the effect search).
    fn test_screenshot(&mut self, ctx: &egui::Context, fx: &Fx) {
        let Some(path) = std::env::var_os("OVC_SCREENSHOT") else { return };
        // OVC_SELECT=<layer index> selects that effect once the layers are loaded (its
        // outline and handles show).
        if let Some(i) = std::env::var("OVC_SELECT").ok().and_then(|s| s.parse::<usize>().ok()) {
            if self.selected.is_none() && i < fx.overlays.len() {
                self.selected = Some(i);
            }
        }
        if fx.processed < 3 {
            if let Ok(q) = std::env::var("OVC_QUERY") {
                self.query = q;
            }
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            // The framebuffer's alpha is meaningless here; save it opaque.
            let raw: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, raw) {
                let _ = buf.save(&path);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.last.elapsed().as_secs_f32() < 0.6 && fx.processed > 150 && self.test_clicks.is_empty() && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
    }

    /// "Play from link": paste a YouTube / Twitch / … link. The first time, the helper
    /// programs are downloaded first (progress shown here).
    fn show_link_dialog(&mut self, ctx: &egui::Context) {
        let fetching = self.tools_fetch.as_ref().map(|f| f.status.lock().unwrap().clone());
        if self.link_dialog.is_none() && fetching.is_none() {
            return;
        }
        let (mut play, mut close, mut download) = (false, false, false);
        egui::Window::new("Play from link")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if let Some(s) = &fetching {
                    ui.horizontal(|ui| {
                        spinner(ui);
                        ui.label(format!("Getting the video tools (one time, ~130 MB): {s}"));
                    });
                    if ui.button("Cancel").clicked() {
                        self.pending_link = None;
                        close = true;
                    }
                    return;
                }
                let Some(url) = self.link_dialog.as_mut() else { return };
                ui.label("Paste a link — YouTube, Twitch, Facebook, Vimeo… (live streams too).");
                ui.label(egui::RichText::new("The picture goes to the MarkCam camera, the sound to MarkCam Microphone.").small().color(theme::text_dim()));
                let te = ui.add(egui::TextEdit::singleline(url).hint_text("https://www.youtube.com/watch?v=…").desired_width(420.0));
                te.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    play = true;
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Quality");
                    for q in link::QUALITIES {
                        ui.selectable_value(&mut self.link_quality, q, format!("{q}p"));
                    }
                });
                ui.label(
                    egui::RichText::new("360p starts fastest and is lightest on the laptop; 720p+ needs a good connection.")
                        .small()
                        .color(theme::text_dim()),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("▶  Play").color(egui::Color32::WHITE)).fill(theme::accent())).clicked() {
                        play = true;
                    }
                    if ui
                        .button("⬇  Download")
                        .on_hover_text(format!("Save as MP4 in {} — then play it any time, offline", link::downloads_dir().display()))
                        .clicked()
                    {
                        download = true;
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                });
            });
        if close {
            self.link_dialog = None;
            if fetching.is_some() {
                self.tools_fetch = None;
            }
            return;
        }
        if download {
            let url = self.link_dialog.clone().unwrap_or_default().trim().to_string();
            if !url.starts_with("http") {
                self.load_err = Some("that doesn't look like a link (it should start with https://)".into());
                return;
            }
            if !tools::ready() {
                // Get the tools first (the dialog shows progress), then the user hits Download again.
                self.tools_fetch = Some(tools::Fetch::start());
                return;
            }
            self.last_link = url.clone();
            self.link_dialog = None;
            self.video_dl = Some(link::Download::start(&url, self.link_quality));
            self.tab = Tab::Media; // where the download's progress is shown
            return;
        }
        if play {
            let url = self.link_dialog.take().unwrap_or_default().trim().to_string();
            if !url.starts_with("http") {
                self.load_err = Some("that doesn't look like a link (it should start with https://)".into());
                self.link_dialog = Some(url);
                return;
            }
            self.last_link = url.clone();
            if tools::ready() {
                self.switch_to(Spec::Link(url, self.link_quality));
            } else {
                self.pending_link = Some(url);
                self.tools_fetch = Some(tools::Fetch::start());
            }
        }
        if fetching.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// "IP camera or phone": type the stream address (and a user name / password when the
    /// camera asks), or pick one used before.
    fn show_ipcam_dialog(&mut self, ctx: &egui::Context) {
        let Some(form) = self.ipcam_dialog.as_mut() else { return };
        let (mut connect, mut close) = (false, false);
        let mut pick: Option<String> = None;
        let mut forget: Option<usize> = None;
        egui::Window::new("IP camera or phone")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if !self.ip_cameras.is_empty() {
                    ui.label(egui::RichText::new("USED BEFORE").small().color(theme::text_dim()));
                    for (i, u) in self.ip_cameras.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.button("▶  Connect").clicked() {
                                pick = Some(u.clone());
                            }
                            ui.label(ipcam::display(u));
                            if ui.small_button("🗑").on_hover_text("Remove from the list").clicked() {
                                forget = Some(i);
                            }
                        });
                    }
                    ui.separator();
                }
                ui.label("Camera address");
                let te = ui.add(
                    egui::TextEdit::singleline(&mut form.addr)
                        .hint_text("192.168.1.23:8080   or   rtsp://192.168.1.50:554/stream")
                        .desired_width(420.0),
                );
                if !form.focused {
                    te.request_focus();
                    form.focused = true;
                }
                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    connect = true;
                }
                ui.collapsing("User name and password (only if the camera asks)", |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut form.user).hint_text("User name").desired_width(200.0));
                        ui.add(egui::TextEdit::singleline(&mut form.pass).hint_text("Password").password(true).desired_width(200.0));
                    });
                });
                ui.add_space(4.0);
                let dim = |t: &str| egui::RichText::new(t.to_string()).small().color(theme::text_dim());
                ui.label(dim("Phone: install a free camera app (for example \"IP Webcam\" on Android), start it, and type the address it shows."));
                ui.label(dim("Network camera: its RTSP address is in the camera's manual or its own app."));
                ui.label(dim("The camera and this computer must be on the same Wi-Fi / network."));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("▶  Connect").color(egui::Color32::WHITE)).fill(theme::accent())).clicked() {
                        connect = true;
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                });
            });
        if let Some(i) = forget {
            self.ip_cameras.remove(i);
        }
        if connect {
            let f = self.ipcam_dialog.clone().unwrap_or_default();
            if f.addr.trim().is_empty() {
                self.load_err = Some("type the camera's address first".into());
                return;
            }
            pick = Some(ipcam::normalize(&f.addr, &f.user, &f.pass));
        }
        if let Some(url) = pick {
            self.ipcam_dialog = None;
            self.load_err = None;
            if tools::ffmpeg().is_file() {
                self.switch_to(Spec::IpCam(url));
            } else {
                self.pending_ipcam = Some(url);
                self.tools_fetch = Some(tools::Fetch::start());
            }
        } else if close {
            self.ipcam_dialog = None;
        }
    }

    /// Esc steps back, one step per press, ending on the Effects home: close About, deselect
    /// the selected effect, clear the search / leave a category, then any other tab →
    /// Effects. Dialogs (link, category name) and a focused text field handle Esc themselves.
    fn escape_ladder(&mut self, ctx: &egui::Context) {
        if self.link_dialog.is_some() || self.ipcam_dialog.is_some() || self.cat_dialog.is_some() || ctx.wants_keyboard_input() {
            return;
        }
        if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            return;
        }
        if self.about_open {
            self.about_open = false;
        } else if self.update_open {
            self.update_open = false;
        } else if self.selected.is_some() {
            self.selected = None;
            self.drag_mode = None;
        } else if self.tab != Tab::Effects {
            self.tab = Tab::Effects;
        } else if !self.query.is_empty() {
            self.query.clear();
        } else {
            self.category = None;
        }
    }

    /// The small modal for naming a new category or renaming one.
    fn show_cat_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = self.cat_dialog.as_mut() else { return };
        let (title, name) = match d {
            CatDialog::New { name, .. } => ("New category", name),
            CatDialog::Rename { name, .. } => ("Rename category", name),
        };
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let te = ui.add(egui::TextEdit::singleline(name).hint_text("Category name").desired_width(260.0));
                te.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    ok = true;
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("OK").color(egui::Color32::WHITE)).fill(theme::accent())).clicked() {
                        ok = true;
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.cat_dialog = None;
            return;
        }
        if !ok {
            return;
        }
        match self.cat_dialog.take() {
            Some(CatDialog::New { name, item }) => {
                if self.lib.create_category(&name) {
                    let name = name.trim().to_string();
                    if let Some(it) = item {
                        self.lib.move_item(&it, Some(&name));
                    }
                    self.category = Some(name);
                    self.query.clear();
                } else {
                    self.load_err = Some("that category name is empty or already exists".into());
                    self.cat_dialog = Some(CatDialog::New { name, item });
                }
            }
            Some(CatDialog::Rename { old, name }) => {
                if self.lib.rename_category(&old, &name) {
                    if self.category.as_deref() == Some(old.as_str()) {
                        self.category = Some(name.trim().to_string());
                    }
                } else {
                    self.load_err = Some("that category name is empty or already exists".into());
                    self.cat_dialog = Some(CatDialog::Rename { old, name });
                }
            }
            None => {}
        }
    }

    /// The current state as settings.
    fn snapshot(&self, fx: &Fx) -> settings::Settings {
        // The camera is remembered even while the screen / a video is on the picture, so
        // "Back to camera" (and the next start) knows which one.
        let (camera_index, camera_name) = match self.last_camera {
            Some(idx) => (Some(idx), self.cameras.iter().find(|c| c.index == idx).map(|c| c.name.clone())),
            None => (None, None),
        };
        let source = match self.current {
            Spec::Camera { .. } => "camera",
            Spec::Screen(_) => "screen",
            Spec::Media(_) => "media",
            Spec::Link(..) => "link",
            Spec::IpCam(_) => "ipcam",
            Spec::Test => "test",
        };
        let p = &fx.cg.params;
        settings::Settings {
            camera_name,
            camera_index,
            res: self.sel_res,
            fps: self.sel_fps,
            mirror: self.mirror,
            source: source.into(),
            screen_area: self.screen_area,
            media_path: self.media_path.clone(),
            cg_on: fx.cg_on,
            cg: [p.brightness, p.contrast, p.saturation, p.temperature],
            blur_on: fx.blur_on,
            blur_radius: fx.blur.params.radius,
            ck_on: fx.ck_on,
            ck_rgb: fx.ck.params.key_rgb,
            ck_similarity: fx.ck.params.similarity,
            ck_smoothness: fx.ck.params.smoothness,
            filter: fx.filter.id().into(),
            filter_amount: fx.filter_amount,
            look: fx.look.id().into(),
            look_amount: fx.look_amount,
            vignette: fx.vignette_amount,
            camera_boost: fx.boost_on,
            warp: fx.warp.kind.id().into(),
            warp_center: [fx.warp.cx, fx.warp.cy],
            warp_radius: fx.warp.radius,
            warp_strength: fx.warp.strength,
            warp_follow_face: fx.warp_follow_face,
            anims: fx.anims.iter().filter(|a| fx.word_anim != Some(a.kind)).map(|a| a.kind.id().to_string()).collect(),
            anim_amount: fx.anim_amount,
            hidden_fx: self.hidden_pics(),
            audio_route: self.audio_route,
            audio_mic: self.audio_mic.clone(),
            mic_gain: audio::Controls::get(&self.audio_ctl.mic_gain),
            media_gain: audio::Controls::get(&self.audio_ctl.media_gain),
            hear_media: self.audio_ctl.monitor.load(Ordering::Relaxed),
            voice_mode: self.audio_ctl.voice.load(Ordering::Relaxed),
            voice_strength: self.audio_ctl.voice_strength.load(Ordering::Relaxed),
            last_link: self.last_link.clone(),
            recent_media: self.recent_media.clone(),
            ip_cameras: self.ip_cameras.clone(),
            camera_controls: self.camera_controls.clone(),
            login_start_set: self.login_start_set,
            link_quality: self.link_quality,
            vcam_on: fx.vcam.on,
            layers: fx
                .overlays
                .iter()
                .filter_map(|o| {
                    Some(settings::SavedLayer {
                        source: o.source.clone()?,
                        pos: o.pos,
                        size: o.size,
                        scale: o.scale,
                        opacity: o.opacity,
                        on: o.on,
                        remove_green: o.remove_green,
                        angle: o.angle,
                        nudge: o.nudge,
                    })
                })
                .collect(),
            tab: self.tab.id().into(),
            category: self.category.clone(),
            preview_fps_behind: self.bg_preview_fps,
            theme: self.theme_id.clone(),
            idle_camera: fx.idle_camera,
            download_dir: self.download_dir.clone(),
            youtube_login: self.youtube_login.clone(),
            background: fx.vbg.choice.id(),
            background_blur: fx.vbg.blur,
            background_quality: fx.vbg.quality,
            key_mode: fx.vbg.key_mode,
            key_colors: fx.vbg.keys.clone(),
            key_similarity: fx.vbg.key_sim,
            key_smoothness: fx.vbg.key_smooth,
            key_ai: fx.vbg.key_ai,
            banners: self.banners.clone(),
            banner_sel: self.banner_sel,
            my_name: self.my_name.clone(),
            word_hint: self.lesson.hint,
            word_zh: self.lesson.zh,
            word_right: self.lesson.right,
            reward: fx.tools.reward,
            reward_right: fx.tools.reward_right,
            reward_places: fx.tools.places,
            reward_sound: fx.tools.sound,
            wheel_max: fx.tools.wheel.max,
            wheel_right: fx.tools.wheel.right,
            sfx_gain: audio::Controls::get(&self.audio_ctl.sfx_gain),
            fx_group: self.fx_group.clone(),
        }
    }

    /// Write settings when something changed (checked twice a second; slider drags settle
    /// into one write).
    fn autosave(&mut self, fx: &Fx, force: bool) {
        if !force && self.save_check.elapsed() < std::time::Duration::from_millis(500) {
            return;
        }
        self.save_check = std::time::Instant::now();
        let now = self.snapshot(fx);
        if now != self.saved {
            if let Err(e) = settings::save(&now) {
                self.load_err = Some(format!("could not save settings: {e}"));
            }
            self.saved = now;
        }
    }

    /// Switch to a camera at the currently selected resolution/fps.
    /// The capture resolutions, as menu items (top bar combo or the compact format menu).
    fn res_items(&mut self, ui: &mut egui::Ui, res_list: &[(u32, u32)], modes: &[CamMode], pending: &mut Option<Spec>) {
        for rc in res_list {
            if ui.selectable_label(self.sel_res == *rc, format!("{}×{}", rc.0, rc.1)).clicked() {
                self.sel_res = *rc;
                let fl = fps_for(modes, *rc);
                if !fl.contains(&self.sel_fps) {
                    // Prefer <=60 so we don't jump to an exotic rate.
                    self.sel_fps = *fl.iter().find(|f| **f <= 60).unwrap_or(&fl[0]);
                }
                if let Spec::Camera { idx, .. } = self.current {
                    *pending = Some(self.open_camera(idx));
                }
                ui.close_menu();
            }
        }
    }

    /// The frame rates for the chosen resolution, as menu items.
    fn fps_items(&mut self, ui: &mut egui::Ui, fps_list: &[u32], pending: &mut Option<Spec>) {
        for f in fps_list {
            if ui.selectable_label(self.sel_fps == *f, format!("{f} fps")).clicked() {
                self.sel_fps = *f;
                if let Spec::Camera { idx, .. } = self.current {
                    *pending = Some(self.open_camera(idx));
                }
                ui.close_menu();
            }
        }
    }

    /// Adjust tab: the webcam's own settings, changed live and remembered.
    fn camctl_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let cam = match self.current {
            Spec::Camera { idx, .. } => camctl::nth_of(&self.cameras, idx),
            _ => None,
        };
        let key = cam.as_ref().map(|(n, k)| camctl::key(n, *k));
        // (Re)open when the camera changed — once: a camera without settings isn't asked again
        // every frame.
        if self.camctl_tried != key {
            self.camctl_tried = key.clone();
            self.camctl_opened = std::time::Instant::now();
            self.camctl_dev = cam.as_ref().and_then(|(name, nth)| {
                let d = camctl::Device::open(name, *nth)?;
                let infos = d.all();
                Some((camctl::key(name, *nth), d, infos))
            });
        }
        let Some((name, _)) = &cam else { return };
        // Re-read sparingly (the camera is streaming at the same time): everything for the
        // first seconds (remembered settings land just after the camera starts), then only the
        // settings on Auto, whose values move. Not while a slider is held.
        if self.camctl_read.elapsed() >= std::time::Duration::from_secs(2) && !ctx.input(|i| i.pointer.any_down()) {
            self.camctl_read = std::time::Instant::now();
            let fresh = self.camctl_opened.elapsed() < std::time::Duration::from_secs(5);
            if let Some((_, d, infos)) = &mut self.camctl_dev {
                if fresh {
                    *infos = d.all();
                } else {
                    for i in infos.iter_mut().filter(|i| i.auto) {
                        if let Some(now) = d.query(i.ctl) {
                            *i = now;
                        }
                    }
                }
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        let mut factory = false;
        let mut changed: Vec<(camctl::Ctl, i32, bool)> = Vec::new();
        theme::section(ui, "Camera");
        theme::card(ui, |ui| {
            let Some((_, _, infos)) = &mut self.camctl_dev else {
                ui.label(egui::RichText::new(name).strong());
                ui.label(egui::RichText::new("This camera doesn't offer settings MarkCam can change.").small().color(theme::text_dim()));
                return;
            };
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Factory settings").on_hover_text("Back to the camera's own defaults (auto where it can) and forget what was set").clicked() {
                        factory = true;
                    }
                });
            });
            ui.label(
                egui::RichText::new("These change the camera itself, not a filter. MarkCam remembers them for this camera and sets them again every time it starts.")
                    .small()
                    .color(theme::text_dim()),
            );
            ui.add_space(4.0);
            ui.spacing_mut().slider_width = (ui.available_width() - 80.0).max(120.0);
            let row = |ui: &mut egui::Ui, i: &mut camctl::Info, changed: &mut Vec<(camctl::Ctl, i32, bool)>| {
                use camctl::Ctl;
                let hint = i.ctl.hint();
                ui.horizontal(|ui| {
                    let l = ui.label(i.ctl.label());
                    if !hint.is_empty() {
                        l.on_hover_text(hint);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if i.ctl == Ctl::PowerLine {
                            for (v, t) in [(2, "60 Hz"), (1, "50 Hz"), (0, "Off")] {
                                if ui.selectable_label(i.value == v, t).clicked() && i.value != v {
                                    i.value = v;
                                    changed.push((i.ctl, v, false));
                                }
                            }
                        } else if i.is_switch() {
                            let mut on = i.value != 0;
                            if ui.checkbox(&mut on, "").changed() {
                                i.value = on as i32;
                                changed.push((i.ctl, i.value, false));
                            }
                        } else if i.can_auto && ui.checkbox(&mut i.auto, "Auto").changed() {
                            changed.push((i.ctl, i.value, i.auto));
                        }
                    });
                });
                if i.ctl == Ctl::PowerLine && i.value == 2 {
                    ui.label(egui::RichText::new("Serbia and most of Europe use 50 Hz: pick 50 Hz if lights flicker or stripes roll.").small().color(theme::warn()));
                }
                if i.ctl != Ctl::PowerLine && !i.is_switch() {
                    let mut v = i.value;
                    let slider = egui::Slider::new(&mut v, i.min..=i.max).step_by(i.step as f64);
                    let slider = match i.ctl {
                        Ctl::WhiteBalance => slider.suffix(" K"),
                        Ctl::Zoom => slider.custom_formatter(|v, _| format!("{:.1}×", v / 100.0)),
                        Ctl::Exposure => slider.custom_formatter(|v, _| {
                            if v < 0.0 { format!("1/{} s", 2f64.powf(-v).round()) } else { format!("{} s", 2f64.powf(v).round()) }
                        }),
                        _ => slider,
                    };
                    let resp = ui.add_enabled(!i.auto, slider);
                    let resp = if hint.is_empty() { resp } else { resp.on_hover_text(hint) };
                    if resp.changed() {
                        i.value = v;
                        changed.push((i.ctl, v, false));
                    }
                }
                ui.add_space(2.0);
            };
            for i in infos.iter_mut().filter(|i| !i.ctl.advanced()) {
                row(ui, i, &mut changed);
            }
            if infos.iter().any(|i| i.ctl.advanced()) {
                egui::CollapsingHeader::new("More camera settings").show(ui, |ui| {
                    for i in infos.iter_mut().filter(|i| i.ctl.advanced()) {
                        row(ui, i, &mut changed);
                    }
                });
            }
        });
        ui.add_space(6.0);
        let Some((key, dev, infos)) = &mut self.camctl_dev else { return };
        if factory {
            dev.factory();
            self.camera_controls.remove(key.as_str());
            *infos = dev.all();
            return;
        }
        if changed.is_empty() {
            return;
        }
        let saved = self.camera_controls.entry(key.clone()).or_default();
        for (ctl, value, auto) in changed {
            dev.set(ctl, value, auto);
            saved.retain(|s| s.id != ctl.id());
            saved.push(camctl::Saved { id: ctl.id().into(), value, auto });
            // The camera may adjust (turning auto off keeps the value it had picked).
            if let (Some(now), Some(slot)) = (dev.query(ctl), infos.iter_mut().find(|i| i.ctl == ctl)) {
                *slot = now;
            }
        }
    }

    fn open_camera(&mut self, idx: u32) -> Spec {
        Spec::Camera { idx, w: self.sel_res.0, h: self.sel_res.1, fps: self.sel_fps }
    }
}

/// A loading spinner that redraws 20×/s; egui's own asks for a repaint every frame, which
/// without vsync means hundreds of repaints per second while anything is loading.
fn spinner(ui: &mut egui::Ui) {
    let size = ui.style().spacing.interact_size.y;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    let time = ui.input(|i| i.time);
    let (start, sweep) = (time * std::f64::consts::TAU, 240f64.to_radians() * time.sin());
    let radius = rect.height() / 2.0 - 2.0;
    let points: Vec<egui::Pos2> = (0..20)
        .map(|i| {
            let (s, c) = (start + sweep * i as f64 / 20.0).sin_cos();
            rect.center() + radius * egui::vec2(c as f32, s as f32)
        })
        .collect();
    ui.painter().add(egui::Shape::line(points, egui::Stroke::new(3.0f32, ui.visuals().strong_text_color())));
}

/// Capture-thread smoothness for the Perf log, worst since the last line (µs): frame gap,
/// wait for the Fx lock, pipeline run; plus the count of gaps over 40 ms.
static JITTER: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];

/// Where the UI thread's time goes (OVC_PERF=<file>: a line every 5 s) — for tuning on
/// slow machines.
struct Perf {
    path: PathBuf,
    since: std::time::Instant,
    calls: u32,
    frames: u32,
    update: f64,
    process: f64,
    vcam: f64,
    preview: f64,
}

impl Perf {
    fn from_env() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("OVC_PERF")?);
        Some(Perf { path, since: std::time::Instant::now(), calls: 0, frames: 0, update: 0.0, process: 0.0, vcam: 0.0, preview: 0.0 })
    }

    fn flush_if_due(&mut self, cam_fps: f32) {
        let dt = self.since.elapsed().as_secs_f64();
        if dt < 5.0 {
            return;
        }
        let ms = |t: f64| t * 1000.0 / dt; // ms per second
        let line = format!(
            "{:>8.1}s  repaints {:>5.1}/s  frames {:>5.1}/s  cam {:>4.1} fps | UI {:>5.1} ms/s | capture thread pipeline: processing {:>5.1}, vcam {:>4.1}, preview {:>4.1} ms/s{}\n",
            dt,
            self.calls as f64 / dt,
            self.frames as f64 / dt,
            cam_fps,
            ms(self.update),
            ms(self.process),
            ms(self.vcam),
            ms(self.preview),
            format!(
                " | worst: frame gap {:.0} ms ({} over 40 ms), waiting for the UI {:.1} ms, pipeline {:.1} ms",
                JITTER[0].swap(0, Ordering::Relaxed) as f64 / 1000.0,
                JITTER[3].swap(0, Ordering::Relaxed),
                JITTER[1].swap(0, Ordering::Relaxed) as f64 / 1000.0,
                JITTER[2].swap(0, Ordering::Relaxed) as f64 / 1000.0,
            ),
        );
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = std::io::Write::write_all(&mut f, line.as_bytes());
        }
        *self = Perf { path: std::mem::take(&mut self.path), ..Perf { path: PathBuf::new(), since: std::time::Instant::now(), calls: 0, frames: 0, update: 0.0, process: 0.0, vcam: 0.0, preview: 0.0 } };
    }
}

impl eframe::App for Studio {
    /// Testing aid: OVC_TEST_CLICKS="x,y;x,y" (points; "r" before one: right button) clicks
    /// there one after another, before OVC_SCREENSHOT takes its picture. OVC_TEST_TYPE is
    /// typed after the last click.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.last_processed < 60 {
            return;
        }
        if let (true, &[x1, y1, x2, y2]) = (self.test_clicks.is_empty(), &self.test_drag[..]) {
            self.test_wait += 1;
            let k = ((self.test_wait as f32 - 10.0) / 40.0).clamp(0.0, 1.0);
            let pos = egui::pos2(x1 + (x2 - x1) * k, y1 + (y2 - y1) * k);
            raw.events.retain(|e| !matches!(e, egui::Event::PointerGone | egui::Event::PointerMoved(_)));
            raw.events.push(egui::Event::PointerMoved(pos));
            if self.test_wait == 6 || self.test_wait == 60 {
                raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: self.test_wait == 6, modifiers: Default::default() });
            }
            if self.test_wait > 62 {
                self.test_drag.clear();
            }
            return;
        }
        if self.test_clicks.is_empty() {
            return;
        }
        self.test_wait += 1;
        let (right, x, y) = self.test_clicks[0];
        let pos = egui::pos2(x, y);
        // Point, press, release in separate frames, then a pause for the panels to settle.
        let button = |pressed| egui::Event::PointerButton { pos, button: if right { egui::PointerButton::Secondary } else { egui::PointerButton::Primary }, pressed, modifiers: Default::default() };
        raw.events.retain(|e| !matches!(e, egui::Event::PointerGone | egui::Event::PointerMoved(_)));
        match self.test_wait {
            1..=5 => raw.events.push(egui::Event::PointerMoved(pos)),
            6 => raw.events.push(button(true)),
            7 => raw.events.push(button(false)),
            12 if self.test_clicks.len() == 1 => raw.events.extend(std::env::var("OVC_TEST_TYPE").ok().map(egui::Event::Text)),
            20 if self.test_clicks.len() == 1 && std::env::var_os("OVC_TEST_ENTER").is_some() => {
                raw.events.push(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
            }
            60 => {
                self.test_wait = 0;
                self.test_clicks.remove(0);
            }
            _ => {}
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let t_update = std::time::Instant::now();
        if self.theme_shown != self.theme_id {
            theme::set(ctx, &self.theme_id);
            self.theme_shown = self.theme_id.clone();
        }
        self.escape_ladder(ctx);
        self.update_inner(ctx, frame);
        let cam_fps = *self.cap.cam_fps.lock().unwrap();
        if let Some(p) = self.perf.as_mut() {
            // Pipeline timings come from the capture thread.
            let (frames, process, vcam, preview) = std::mem::take(&mut self.fx.lock().unwrap().perf);
            p.frames += frames;
            p.process += process;
            p.vcam += vcam;
            p.preview += preview;
            p.calls += 1;
            p.update += t_update.elapsed().as_secs_f64();
            if std::env::var_os("OVC_PERF_CAUSES").is_some() && p.calls % 30 == 0 {
                let causes: Vec<String> = ctx.repaint_causes().iter().map(|c| c.to_string()).collect();
                let line = format!("discard={} causes={causes:?}\n", ctx.will_discard());
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p.path) {
                    let _ = std::io::Write::write_all(&mut f, line.as_bytes());
                }
            }
            p.flush_if_due(cam_fps);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let fx = self.fx.clone();
        let fx = fx.lock().unwrap();
        self.autosave(&fx, true);
    }
}

impl Studio {
    fn update_inner(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Started with Windows: go straight to the taskbar (once the window is up; a
        // minimize sent with the very first frame is lost).
        if self.start_minimized && ctx.cumulative_pass_nr() > 2 {
            self.start_minimized = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        // MarkCam was started again while running: come to the front.
        autostart::watch_show_requests(ctx);
        if autostart::take_show_request() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // F toggles freeze (unless typing in a text field).
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::F) && i.modifiers.is_none()) {
            self.set_frozen(!self.frozen);
        }
        // The pipeline (effects → virtual camera) runs on the capture thread; the UI edits
        // its settings and shows its preview under the same lock (released below before
        // anything slow, like file dialogs).
        let fx_arc = self.fx.clone();
        let mut fx_guard = fx_arc.lock().unwrap();
        let fx: &mut Fx = &mut fx_guard;
        self.vcam_live = fx.vcam.on && fx.vcam.consumer().is_some();
        // How often the capture thread hands over a preview: every frame while MarkCam is
        // in front, at the Setup choice behind another window (30 fps by default: 15 looked
        // like a bug to people; 15 / 5 save CPU on a laptop), never while minimized. The
        // virtual camera gets every frame regardless.
        let (minimized, focused) =
            ctx.input(|i| (i.viewport().minimized.unwrap_or(false), i.viewport().focused.unwrap_or(true)));
        fx.ui_every = if minimized {
            0
        } else if focused {
            1
        } else {
            match self.bg_preview_fps {
                0 => 0,
                fps => (30 / fps.clamp(1, 30)).max(1),
            }
        };
        if fx.mirror != self.mirror || fx.frozen != self.frozen || self.tex.is_none() {
            fx.preview_needed = true;
        }
        fx.mirror = self.mirror;
        fx.vbg.set_mirrored(self.mirror);
        self.name_tick(fx, ctx);
        let clip = matches!(self.current, Spec::Media(_) | Spec::Link(..));
        if fx.clip != clip {
            fx.clip = clip;
            fx.preview_needed = true;
        }
        fx.frozen = self.frozen;
        fx.preview_px = self.preview_px;
        fx.lms_src = self.tracker.as_ref().map(|t| t.landmarks.clone());
        // N shows / hides the name banner.
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::N) && i.modifiers.is_none()) {
            self.toggle_banner(fx, ctx);
        }
        self.banner_tick(fx, ctx);
        // Something may change the picture: re-run on the held frame if no new ones come
        // (paused video), so sliders still show their effect.
        if ctx.input(|i| !i.events.is_empty() || i.pointer.any_down()) {
            fx.dirty = true;
        }
        if let Some(image) = fx.preview.take() {
            match &mut self.tex {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("preview", image, egui::TextureOptions::LINEAR)),
            }
        }
        let dt = self.last.elapsed().as_secs_f32();
        if dt >= 0.5 {
            self.fps = (fx.processed - self.last_processed) as f32 / dt;
            self.last = std::time::Instant::now();
            self.last_processed = fx.processed;
        }
        let cams = self.cameras.clone();
        let err = self.cap.err.lock().unwrap().clone();
        let status = self.cap.status.lock().unwrap().clone();
        let cam_fps = *self.cap.cam_fps.lock().unwrap();
        let modes = status.as_ref().map(|s| s.modes.clone()).unwrap_or_default();
        let mut pending: Option<Spec> = None;
        let have_face_models = self.face_models.is_some();
        {
            let streaming = matches!(self.current, Spec::Camera { .. }) && status.is_some() && !fx.camera_idle;
            if streaming && !self.camctl_streaming {
                if let Spec::Camera { idx, .. } = self.current {
                    if let Some((name, nth)) = camctl::nth_of(&self.cameras, idx) {
                        let saved = self.camera_controls.get(&camctl::key(&name, nth)).cloned().unwrap_or_default();
                        camctl::apply_in_background(name, nth, saved);
                    }
                }
            }
            self.camctl_streaming = streaming;
        }
        let face_active = self.tracker.is_some();
        let dl_status = self.download.as_ref().map(|d| d.status.lock().unwrap().clone());
        let mut want_download = false;
        let mut vcam_action: Option<bool> = None; // Some(uninstall?)
        let mut add_items: Vec<library::Item> = Vec::new();
        let mut add_image = false;
        let mut do_import = false;
        let mut open_maker = false;
        let mut do_refresh = false;
        let mut pick_dl_dir = false;
        let mut add_backgrounds = false;
        let mut cat_action: Option<CatAction> = None;
        let mut source_action: Option<SourceAction> = None;
        self.thumbs.pump(ctx);

        // What the open device supports. Only correct the selection once the device has
        // reported its modes — otherwise a restored setting would be clobbered at startup.
        let res_list = resolutions(&modes);
        let is_cam = matches!(self.current, Spec::Camera { .. });
        if is_cam && !modes.is_empty() && !res_list.contains(&self.sel_res) {
            self.sel_res = res_list[0];
        }
        let fps_list = fps_for(&modes, self.sel_res);
        if is_cam && !modes.is_empty() && !fps_list.contains(&self.sel_fps) {
            self.sel_fps = fps_list[0];
        }

        // ── Top bar: source, format, mirror · virtual-camera status ─────────────────────
        // Narrower windows: the top bar gets more compact step by step instead of letting
        // buttons run into each other (capture format → one small menu, shorter labels).
        let win_w = ctx.screen_rect().width();
        let compact = win_w < 1240.0;
        let tight = win_w < 1100.0;
        egui::TopBottomPanel::top("topbar")
            .exact_height(50.0)
            .frame(egui::Frame::none().fill(theme::bg()).inner_margin(egui::Margin::symmetric(14.0, 0.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    theme::logo(ui);
                    ui.label(egui::RichText::new("MarkCam").strong().size(17.0));
                    ui.add_space(if compact { 8.0 } else { 18.0 });

                    let cur_name = match &self.current {
                        Spec::Test => "Test pattern".to_string(),
                        Spec::Camera { idx, .. } => cams
                            .iter()
                            .find(|c| c.index == *idx)
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| format!("Camera {idx}")),
                        Spec::Screen(a) if Some(*a) == Some(screen::primary_screen()) => "Screen: full screen".to_string(),
                        Spec::Screen(a) => format!("Screen: area {}×{}", a.w, a.h),
                        Spec::Media(p) => format!(
                            "Video: {}",
                            p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
                        ),
                        Spec::Link(u, q) => format!("Link {q}p: {}", short_link(u)),
                        Spec::IpCam(u) => format!("IP camera: {}", ipcam::display(u)),
                    };
                    egui::ComboBox::from_id_salt("source")
                        .width(if tight { 150.0 } else if compact { 190.0 } else { 230.0 })
                        // Tall enough to show every section without scrolling.
                        .height(640.0)
                        .selected_text(format!("📷  {cur_name}"))
                        .show_ui(ui, |ui| {
                            ui.label(egui::RichText::new("CAMERAS").small().color(theme::text_dim()));
                            for c in &cams {
                                let on = matches!(self.current, Spec::Camera { idx, .. } if idx == c.index);
                                if ui.selectable_label(on, &c.name).clicked() {
                                    pending = Some(self.open_camera(c.index));
                                }
                            }
                            // IP cameras / phones used before sit with the cameras.
                            for u in &self.ip_cameras {
                                let on = matches!(&self.current, Spec::IpCam(c) if c == u);
                                if ui.selectable_label(on, format!("IP camera: {}", ipcam::display(u))).clicked() {
                                    pending = Some(Spec::IpCam(u.clone()));
                                }
                            }
                            if ui
                                .selectable_label(false, "+ Add IP camera or phone…")
                                .on_hover_text("A network camera, or your phone's camera through a camera app, over Wi-Fi")
                                .clicked()
                            {
                                source_action = Some(SourceAction::IpCamDialog);
                            }
                            ui.separator();
                            ui.label(egui::RichText::new("SCREEN").small().color(theme::text_dim()));
                            if ui.selectable_label(false, "Full screen").clicked() {
                                source_action = Some(SourceAction::FullScreen);
                            }
                            if ui
                                .selectable_label(false, "Select area…")
                                .on_hover_text("Drag a rectangle anywhere on the screen — e.g. a student's video in ClassIn")
                                .clicked()
                            {
                                source_action = Some(SourceAction::PickArea);
                            }
                            if let Some(a) = self.screen_area {
                                if ui.selectable_label(false, format!("Last area ({}×{})", a.w, a.h)).clicked() {
                                    source_action = Some(SourceAction::LastArea);
                                }
                            }
                            ui.separator();
                            ui.label(egui::RichText::new("VIDEO").small().color(theme::text_dim()));
                            if ui.selectable_label(false, "Play a video file…").clicked() {
                                source_action = Some(SourceAction::PickVideo);
                            }
                            if ui
                                .selectable_label(false, "Play from link (YouTube…)…")
                                .on_hover_text("YouTube, Twitch, Facebook and many more — live streams too, with sound")
                                .clicked()
                            {
                                source_action = Some(SourceAction::LinkDialog);
                            }
                            ui.separator();
                            if ui.selectable_label(matches!(self.current, Spec::Test), "Test pattern").clicked() {
                                pending = Some(Spec::Test);
                            }
                        })
                        .response
                        .on_hover_text("What is on the picture: a camera, your screen, or a video");

                    // Not the camera: quick ways back / to re-pick, instead of format menus.
                    if !is_cam {
                        if matches!(self.current, Spec::Screen(_))
                            && ui.button("Change area").on_hover_text("Pick another part of the screen").clicked()
                        {
                            source_action = Some(SourceAction::PickArea);
                        }
                        if ui
                            .add(egui::Button::new(egui::RichText::new("Back to camera").color(egui::Color32::WHITE)).fill(theme::accent()))
                            .clicked()
                        {
                            source_action = Some(SourceAction::BackToCamera);
                        }
                    }

                    if is_cam && !tight {
                        egui::ComboBox::from_id_salt("res")
                            .width(104.0)
                            .selected_text(format!("{}×{}", self.sel_res.0, self.sel_res.1))
                            .show_ui(ui, |ui| self.res_items(ui, &res_list, &modes, &mut pending))
                            .response
                            .on_hover_text("Capture resolution — 1280×720 is all ClassIn uses and saves battery");
                        egui::ComboBox::from_id_salt("fps")
                            .width(78.0)
                            .selected_text(format!("{} fps", self.sel_fps))
                            .show_ui(ui, |ui| self.fps_items(ui, &fps_list, &mut pending));
                    }
                    if is_cam
                        && ui
                            .add(egui::Button::new(if win_w < 1400.0 { "⚙" } else { "⚙ Camera" }).selected(self.tab == Tab::Adjust))
                            .on_hover_text("Camera settings: brightness, focus, white balance, exposure, zoom, anti-flicker — in the camera itself, remembered for next time")
                            .clicked()
                    {
                        self.tab = Tab::Adjust;
                    }
                    if is_cam && tight {
                        ui.menu_button(format!("{}p · {}", self.sel_res.1, self.sel_fps), |ui| {
                            ui.menu_button(format!("Resolution: {}×{}", self.sel_res.0, self.sel_res.1), |ui| self.res_items(ui, &res_list, &modes, &mut pending));
                            ui.menu_button(format!("Frame rate: {} fps", self.sel_fps), |ui| self.fps_items(ui, &fps_list, &mut pending));
                        })
                        .response
                        .on_hover_text(format!("Camera format: {}×{} · {} fps", self.sel_res.0, self.sel_res.1, self.sel_fps));
                    }

                    if ui
                        .add(egui::Button::new("Mirror").selected(self.mirror))
                        .on_hover_text("Flip the picture like a mirror — the meeting / classroom sees it flipped too. Text and the name banner still read normally.")
                        .clicked()
                    {
                        self.mirror = !self.mirror;
                    }

                    let freeze_label = if self.frozen {
                        egui::RichText::new("❄ Frozen").color(egui::Color32::WHITE)
                    } else {
                        egui::RichText::new("❄ Freeze")
                    };
                    let mut freeze_btn = egui::Button::new(freeze_label).selected(self.frozen);
                    if self.frozen {
                        freeze_btn = freeze_btn.fill(theme::warn());
                    }
                    if ui
                        .add(freeze_btn)
                        .on_hover_text(
                            "Hold the picture still (key F) — effects, GIFs and masks keep moving on it. \
                             Handy for a quick stretch during a lesson. Click again to go live.",
                        )
                        .clicked()
                    {
                        self.set_frozen(!self.frozen);
                    }

                    // Name banner: click shows / hides it, right-click opens its editor.
                    let shown = fx.banner.as_ref().is_some_and(|b| !b.is_leaving()) || self.banner_pending;
                    let resp = ui
                        .add(egui::Button::new("🏷 Name").selected(shown))
                        .on_hover_text("Show / hide your name banner (key N). Right-click to edit it.");
                    if resp.clicked() {
                        self.toggle_banner(fx, ctx);
                    }
                    if resp.secondary_clicked() {
                        self.tab = Tab::Banner;
                    }

                    // Right side: virtual camera.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.vcam_installing.is_some() {
                            theme::pill(ui, &format!("Installing… confirm the {ADMIN_PROMPT}"), theme::warn());
                        } else if self.vcam_state == vcam::InstallState::Missing {
                            if ui
                                .add(egui::Button::new(egui::RichText::new("Install virtual camera").color(egui::Color32::WHITE)).fill(theme::accent()))
                                .on_hover_text("One-time, needs admin: makes \"MarkCam\" appear as a camera in ClassIn / Zoom")
                                .clicked()
                            {
                                vcam_action = Some(false);
                            }
                        } else {
                            let resp = match (fx.vcam.on, fx.vcam.consumer()) {
                                (false, _) => theme::pill(ui, if compact { "Off" } else { "MarkCam  off" }, theme::text_dim())
                                    .on_hover_text("Virtual camera is off — apps see a dark picture. Click to turn on."),
                                (true, Some((cw, ch))) => theme::pill(ui, &if compact { "●  LIVE".to_string() } else { format!("●  LIVE  {cw}×{ch}") }, theme::live())
                                    .on_hover_text("An app (ClassIn…) is showing the MarkCam camera. Click to turn off."),
                                (true, None) => theme::pill(ui, if compact { "Ready" } else { "MarkCam  ready" }, theme::accent())
                                    .on_hover_text("Pick \"MarkCam\" as the camera in ClassIn / Zoom. Click to turn off."),
                            };
                            if resp.clicked() {
                                fx.vcam.on = !fx.vcam.on;
                            }
                            // A newer MarkCam on GitHub: opens the update window (download and
                            // install with the user's consent).
                            if let Some(r) = selfupdate::latest() {
                                let v = &r.version;
                                let label = match selfupdate::stage() {
                                    selfupdate::Stage::Downloading { got, total } if total > 0 => format!("⬇ {}%", got * 100 / total),
                                    selfupdate::Stage::Downloading { .. } | selfupdate::Stage::Verifying => "⬇ …".to_string(),
                                    selfupdate::Stage::Ready(_) if compact => format!("⬆ {v}"),
                                    selfupdate::Stage::Ready(_) => format!("⬆ Install MarkCam {v}"),
                                    _ if compact => format!("⬆ {v}"),
                                    _ => format!("⬆ MarkCam {v} is out"),
                                };
                                if ui
                                    .add(egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE)).fill(theme::accent()))
                                    .on_hover_text("A new MarkCam: see what's new and update")
                                    .clicked()
                                {
                                    self.update_open = true;
                                }
                            }
                            // About / support, always in sight next to the camera status (rose,
                            // light or dark to suit the theme).
                            let (heart, heart_bg) = if theme::current().light {
                                (egui::Color32::from_rgb(196, 40, 92), egui::Color32::from_rgb(255, 224, 234))
                            } else {
                                (egui::Color32::from_rgb(255, 170, 190), egui::Color32::from_rgb(58, 34, 46))
                            };
                            if ui
                                .add(egui::Button::new(egui::RichText::new(if compact { "♥" } else { "♥ About MarkCam · Support" }).color(heart)).fill(heart_bg))
                                .on_hover_text("Who made MarkCam, credits — and buy the author a coffee")
                                .clicked()
                            {
                                self.about_open = true;
                            }
                            if vcam::needs_update(self.vcam_state, &fx.vcam)
                                && ui
                                    .add(egui::Button::new(egui::RichText::new(vcam::UPDATE_LABEL).color(egui::Color32::WHITE)).fill(theme::accent()))
                                    .on_hover_text(vcam::UPDATE_HINT)
                                    .clicked()
                            {
                                vcam_action = Some(false);
                            }
                            // The app takes a smaller picture than we capture: capturing at its
                            // size cuts decode + processing roughly in proportion.
                            if let (Some((cw, ch)), Spec::Camera { idx, .. }) = (fx.vcam.consumer(), &self.current) {
                                let idx = *idx;
                                // Only for the same shape: a 4:3 app gets a trimmed 16:9 picture,
                                // which is sharper than a 4:3 capture of the same size.
                                let same_shape = (cw as u64 * fx.h as u64).abs_diff(ch as u64 * fx.w as u64) * 100 <= ch as u64 * fx.w as u64;
                                if same_shape && (cw as u64 * ch as u64) < (fx.w as u64 * fx.h as u64) && res_list.contains(&(cw, ch)) {
                                    if ui
                                        .add(egui::Button::new(egui::RichText::new(format!("Use {cw}×{ch}")).color(theme::warn())))
                                        .on_hover_text(format!(
                                            "The app only uses {cw}×{ch}; capturing {}×{} wastes CPU and battery.",
                                            fx.w, fx.h
                                        ))
                                        .clicked()
                                    {
                                        self.sel_res = (cw, ch);
                                        pending = Some(self.open_camera(idx));
                                    }
                                }
                            }
                        }
                    });
                });
            });

        // ── Status bar ─────────────────────────────────────────────────────────────────
        egui::TopBottomPanel::bottom("status")
            .exact_height(26.0)
            .frame(egui::Frame::none().fill(theme::bg()).inner_margin(egui::Margin::symmetric(14.0, 0.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let neg = status
                        .as_ref()
                        .map(|s| format!("{}×{}", s.negotiated.width, s.negotiated.height))
                        .unwrap_or_else(|| "—".into());
                    let dim = |t: String| egui::RichText::new(t).small().color(theme::text_dim());
                    // The new source is still starting (a link takes a few seconds to resolve).
                    if status.is_none() && err.is_none() && !matches!(self.current, Spec::Test) {
                        spinner(ui);
                        let what = match self.current {
                            Spec::Link(..) => "Opening the link…",
                            Spec::IpCam(_) => "Connecting to the camera…",
                            _ => "Opening…",
                        };
                        ui.label(egui::RichText::new(what).small().color(theme::accent()));
                    }
                    if fx.camera_idle {
                        ui.label(dim("Camera resting — nothing is showing the picture".into()))
                            .on_hover_text("Turns back on by itself when an app (ClassIn…) uses MarkCam or this window is in front.");
                    } else {
                        ui.label(dim(format!("Camera {neg} · {cam_fps:.0} fps")));
                    }
                    ui.label(dim(format!("Preview {:.0} fps", self.fps)));
                    ui.label(dim(fx.gpu.adapter_info.to_string()));
                    if let (Spec::IpCam(_), Some(st), true) = (&self.current, ipcam::status(), status.is_some()) {
                        spinner(ui);
                        ui.label(egui::RichText::new(format!("IP camera: {st}")).small().color(theme::accent()));
                    }
                    let problem = err.clone().or_else(|| self.load_err.clone()).or_else(|| fx.vcam.err.clone());
                    if let Some(e) = problem {
                        ui.label(egui::RichText::new(format!("⚠ {e}")).small().color(theme::error()));
                    }
                });
            });

        // ── Right panel: Effects · Layers · Adjust · Setup ──────────────────────────────
        egui::SidePanel::right("side")
            .resizable(true)
            .default_width(392.0)
            .width_range(300.0..=(win_w * 0.45).clamp(300.0, 600.0))
            .frame(egui::Frame::none().fill(theme::panel()).inner_margin(egui::Margin::same(12.0)))
            .show(ctx, |ui| {
                // The tabs stay in one row; the ones that don't fit go into a menu at its
                // end, under "More" (the open tab always stays in the row).
                {
                    let n = fx.overlays.len();
                    let tabs = [
                        (Tab::Effects, "Effects".to_string()),
                        (Tab::Layers, if n > 0 { format!("Layers ({n})") } else { "Layers".into() }),
                        (Tab::Background, "Background".to_string()),
                        (Tab::Media, "Media".to_string()),
                        (Tab::Adjust, "Adjust".to_string()),
                        (Tab::Audio, "Audio".to_string()),
                        (Tab::Setup, "Setup".to_string()),
                    ];
                    let gap = 4.0;
                    let pad = ui.spacing().button_padding.x * 2.0;
                    let width_of = |t: &str| ui.fonts(|f| f.layout_no_wrap(t.to_owned(), egui::TextStyle::Button.resolve(ui.style()), theme::text()).size().x) + pad;
                    let avail = ui.available_width();
                    let total: f32 = tabs.iter().map(|(_, l)| width_of(l) + gap).sum();
                    let mut shown: Vec<usize> = (0..tabs.len()).collect();
                    let mut more: Vec<usize> = Vec::new();
                    if total > avail {
                        let room = avail - width_of("More") - gap;
                        let mut used = 0.0;
                        shown.clear();
                        for (i, (_, l)) in tabs.iter().enumerate() {
                            let w = width_of(l) + gap;
                            if more.is_empty() && used + w <= room {
                                shown.push(i);
                                used += w;
                            } else {
                                more.push(i);
                            }
                        }
                        // The open tab is in the menu: it takes the last place in the row.
                        if let Some(k) = more.iter().position(|&i| tabs[i].0 == self.tab) {
                            let open = more.remove(k);
                            while !shown.is_empty() && used + width_of(&tabs[open].1) + gap > room {
                                let last = shown.pop().unwrap();
                                used -= width_of(&tabs[last].1) + gap;
                                more.insert(0, last);
                            }
                            shown.push(open);
                            more.sort();
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &i in &shown {
                            ui.selectable_value(&mut self.tab, tabs[i].0, tabs[i].1.as_str());
                        }
                        if !more.is_empty() {
                            ui.menu_button("More", |ui| {
                                for &i in &more {
                                    if ui.selectable_label(self.tab == tabs[i].0, tabs[i].1.as_str()).clicked() {
                                        self.tab = tabs[i].0;
                                        ui.close_menu();
                                    }
                                }
                            })
                            .response
                            .on_hover_text(more.iter().map(|&i| tabs[i].1.as_str()).collect::<Vec<_>>().join(" · "));
                        }
                    });
                }
                ui.separator();

                match self.tab {
                    Tab::Banner => self.banner_panel(ui, ctx, fx),
                    Tab::Effects => {
                        // Below: what is on the picture; above it: what to choose from.
                        self.active_panel(ui, ctx, fx);
                        // The rest takes the space above that (it scrolls there instead of
                        // running under it).
                        egui::CentralPanel::default().frame(egui::Frame::none()).show_inside(ui, |ui| {
                            // Buttons first (right-aligned), the search box takes what is left —
                            // inside a one-row strip so the layout doesn't claim the whole panel.
                            let row = egui::vec2(ui.available_width(), 30.0);
                            ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Import").on_hover_text("Import a shared MarkCam effect (.markcam)").clicked() {
                                    do_import = true;
                                }
                                if ui.button("+").on_hover_text("Add your own images or animations (PNG, JPG, GIF, WebP, APNG) — or drag files onto the window").clicked() {
                                    add_image = true;
                                }
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.query)
                                        .hint_text("🔍  Search all effects…")
                                        .desired_width(ui.available_width()),
                                );
                                if resp.changed() && !self.query.is_empty() {
                                    self.category = None;
                                    self.fx_page = None;
                                }
                                // Esc: clear the search (like "× Clear"); without one, back from a
                                // category to all effects. The search box drops focus on Esc itself.
                                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                if esc && (resp.has_focus() || resp.lost_focus()) {
                                    if !self.query.is_empty() {
                                        self.query.clear();
                                    } else {
                                        self.category = None;
                                        self.fx_page = None;
                                    }
                                }
                            });
                            ui.add_space(4.0);

                            let query = self.query.trim().to_string();
                            if query.is_empty() {
                                ui.horizontal(|ui| {
                                    let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                                    if ui.add_sized([w, 30.0], egui::SelectableLabel::new(!self.favorites, "All effects")).clicked() {
                                        self.favorites = false;
                                    }
                                    let r = ui.add_sized([w, 30.0], egui::SelectableLabel::new(self.favorites, "      Favorites"));
                                    theme::heart_icon(ui.painter(), r.rect.center() - egui::vec2(38.0, 0.0), 6.5, theme::error(), true);
                                    if r.clicked() {
                                        self.favorites = true;
                                    }
                                });
                                ui.add_space(4.0);
                                if self.favorites {
                                    self.favorites_ui(ui, ctx, fx, have_face_models, &mut add_items);
                                    return;
                                }
                            }
                            // Weather, looks, pages… are found too.
                            let found = if query.is_empty() { Default::default() } else { self.search_pics(&query) };
                            let shown: Option<(String, Vec<library::Item>)> = if !query.is_empty() {
                                let r = self.lib.search(&query);
                                let n = r.len() + found.0.len() + found.1.len();
                                Some((format!("{n} results for “{query}”"), r))
                            } else {
                                self.category.clone().map(|c| (c.clone(), self.lib.in_category(&c)))
                            };

                            if let Some(page) = self.fx_page.filter(|_| query.is_empty()) {
                                ui.horizontal(|ui| {
                                    if ui.small_button("‹ All").clicked() {
                                        self.fx_page = None;
                                    }
                                    let title = groups::PAGES.iter().find(|p| p.page == page).map(|p| self.lib.layout().page_name(p));
                                    ui.label(egui::RichText::new(title.unwrap_or_default()).strong());
                                });
                                ui.add_space(4.0);
                                if page == FxPage::Words {
                                    self.words_ui(ui, fx);
                                    return;
                                }
                                if matches!(page, FxPage::Sounds | FxPage::Card) {
                                    egui::ScrollArea::vertical().id_salt("class-page").auto_shrink([false, false]).show(ui, |ui| match page {
                                        FxPage::Sounds => self.sounds_ui(ui),
                                        _ => self.card_ui(ui, fx),
                                    });
                                    return;
                                }
                                egui::ScrollArea::vertical().id_salt("fx-page").auto_shrink([false, false]).show(ui, |ui| {
                                    picture_fx_ui(ui, fx, page, have_face_models);
                                });
                                return;
                            }
                            match shown {
                                Some((title, items)) => {
                                    ui.horizontal(|ui| {
                                        if self.category.is_some() && query.is_empty() && ui.small_button("‹ All").clicked() {
                                            self.category = None;
                                        }
                                        if !query.is_empty() && ui.small_button("× Clear").clicked() {
                                            self.query.clear();
                                        }
                                        ui.label(egui::RichText::new(&title).strong());
                                        // Any category (except My effects) can be renamed / deleted here.
                                        if let Some(c) = self.category.clone().filter(|c| query.is_empty() && c != library::MY_EFFECTS) {
                                            let hint = if self.lib.is_user_category(&c) {
                                                "Delete this category — its effects go back to their own categories"
                                            } else {
                                                "Remove this category and its effects from MarkCam (restorable)"
                                            };
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.small_button("Delete").on_hover_text(hint).clicked() {
                                                    cat_action = Some(CatAction::Delete(c.clone()));
                                                }
                                                if ui.small_button("Rename").clicked() {
                                                    cat_action = Some(CatAction::Rename(c.clone()));
                                                }
                                            });
                                        }
                                    });
                                    if !items.is_empty() {
                                        ui.label(
                                            egui::RichText::new("Click: on / off. Right-click: add one more, move or delete.")
                                                .small()
                                                .color(theme::text_dim()),
                                        );
                                    }
                                    if items.iter().any(|i| nametag::has(&i.r.file)) && query.is_empty() {
                                        ui.add_space(4.0);
                                        self.name_field(ui);
                                    }
                                    // Where effects can be moved: your categories first, then the rest.
                                    let mut move_targets: Vec<String> = self.lib.user_categories().to_vec();
                                    let others: Vec<String> = self.lib.categories().iter().map(|(c, _)| c.clone()).collect();
                                    move_targets.extend(others.into_iter().filter(|c| !self.lib.is_user_category(c)));
                                    ui.add_space(4.0);
                                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                        let gap = 8.0;
                                        let avail = ui.available_width();
                                        let cols = ((avail + gap) / (104.0 + gap)).floor().max(2.0) as usize;
                                        let tile = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
                                        for (name, page) in &found.0 {
                                            let (count, on) = groups::page_counts(*page, fx);
                                            if theme::list_row(ui, name, count, on).clicked() {
                                                self.query.clear();
                                                self.category = None;
                                                self.fx_page = Some(*page);
                                            }
                                        }
                                        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                                        let on = active::on_picture(fx);
                                        for row in found.1.chunks(cols) {
                                            ui.horizontal(|ui| {
                                                for p in row {
                                                    let is_on = on.iter().any(|o| o.same(*p));
                                                    let id = p.id().unwrap_or_default();
                                                    let (resp, heart) = theme::icon_tile(ui, tile, p.icon(), &p.name(), is_on, self.lib.is_favorite(&id));
                                                    if heart {
                                                        self.lib.toggle_favorite(&id);
                                                    }
                                                    if resp.clicked() {
                                                        if is_on {
                                                            self.remove_pic(fx, *p, ctx);
                                                        } else {
                                                            self.pic_on(fx, *p, ctx);
                                                        }
                                                    }
                                                }
                                            });
                                        }
                                        for row in items.chunks(cols) {
                                            ui.horizontal(|ui| {
                                                for it in row {
                                                    let ok = match it.kind() {
                                                        ovc_mcam::Kind::Object | ovc_mcam::Kind::Animation => true,
                                                        ovc_mcam::Kind::FaceMask => have_face_models,
                                                    };
                                                    let moved = self.lib.is_moved(it);
                                                    let here = self.lib.category_of(it).to_string();
                                                    let (resp, heart) = effect_tile(ui, &mut self.thumbs, it, tile, ok, active::layer_on(fx, &it.key), self.lib.is_favorite(&it.org_key));
                                                    if heart {
                                                        self.lib.toggle_favorite(&it.org_key);
                                                    }
                                                    if resp.clicked() {
                                                        if ok {
                                                            // On the picture: off (hidden: shown). Else add it.
                                                            if !self.click_effect(fx, &it.key) {
                                                                add_items.push(it.clone());
                                                            }
                                                        } else if it.kind() == ovc_mcam::Kind::FaceMask {
                                                            self.load_err = Some("face masks need the face models — see Setup".into());
                                                        }
                                                    }
                                                    resp.context_menu(|ui| {
                                                        ui.label(egui::RichText::new(it.name()).strong());
                                                        if ok && fx.overlays.iter().any(|o| o.thumb_key.as_deref() == Some(it.key.as_str())) && ui.button("Add one more").clicked() {
                                                            add_items.push(it.clone());
                                                            ui.close_menu();
                                                        }
                                                        ui.menu_button("Move to category", |ui| {
                                                            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                                                for c in move_targets.iter().filter(|c| **c != here) {
                                                                    if ui.button(c).clicked() {
                                                                        cat_action = Some(CatAction::Move(it.clone(), Some(c.clone())));
                                                                        ui.close_menu();
                                                                    }
                                                                }
                                                            });
                                                        });
                                                        if ui.button("New category with this effect…").clicked() {
                                                            cat_action = Some(CatAction::New(Some(it.clone())));
                                                            ui.close_menu();
                                                        }
                                                        if moved && ui.button(format!("Back to “{}”", it.category)).clicked() {
                                                            cat_action = Some(CatAction::Move(it.clone(), None));
                                                            ui.close_menu();
                                                        }
                                                        ui.separator();
                                                        let own = it.category == library::MY_EFFECTS;
                                                        let del = ui.button(egui::RichText::new("🗑  Delete effect").color(theme::error())).on_hover_text(if own {
                                                            "Your file goes to the Recycle Bin"
                                                        } else {
                                                            "Removed from MarkCam (restore any time: “Restore deleted effects” at the bottom of the category list)"
                                                        });
                                                        if del.clicked() {
                                                            cat_action = Some(CatAction::DeleteItem(it.clone()));
                                                            ui.close_menu();
                                                        }
                                                    });
                                                }
                                            });
                                        }
                                        if items.is_empty() && found.0.is_empty() && found.1.is_empty() {
                                            ui.label(egui::RichText::new("Nothing found.").color(theme::text_dim()));
                                        }
                                    });
                                }
                                None => {
                                    if self.lib.scanning() {
                                        ui.horizontal(|ui| {
                                            spinner(ui);
                                            ui.label(egui::RichText::new("Indexing effects…").color(theme::text_dim()));
                                        });
                                    }
                                    ui.add_space(2.0);
                                    ui.columns(2, |c| {
                                        let big = |t: &str| egui::Button::new(egui::RichText::new(t).strong().size(14.5)).min_size(egui::vec2(0.0, 38.0)).fill(theme::accent_dim());
                                        if c[0].add_sized([c[0].available_width(), 38.0], big("🎨 Make your own effect")).on_hover_text("Effect Maker: build a face effect from emoji, pictures or photos, animate it, save it").clicked() {
                                            open_maker = true;
                                        }
                                        if c[1].add_sized([c[1].available_width(), 38.0], big("🏷 Name banner")).on_hover_text("Your name at the bottom of the picture, animated (key N)").clicked() {
                                            self.tab = Tab::Banner;
                                        }
                                    });
                                    ui.add_space(4.0);
                                    self.groups_ui(ui, fx, &mut cat_action);
                                }
                            }
                        });
                    }

                    Tab::Background => {
                        if self.bg_files.is_none() {
                            self.bg_files = Some(vbg::files());
                        }
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            theme::section(ui, "Virtual background");
                            theme::card(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "MarkCam finds you in the picture with an AI matting model and replaces \
                                         everything behind you. Hair, ears, headsets and the gaps between them keep \
                                         their real outline.",
                                    )
                                    .small()
                                    .color(theme::text_dim()),
                                );
                                ui.horizontal(|ui| {
                                    ui.label("Find me by");
                                    ui.selectable_value(&mut fx.vbg.key_mode, false, "AI")
                                        .on_hover_text("Works with any room behind you.");
                                    ui.selectable_value(&mut fx.vbg.key_mode, true, "Color key")
                                        .on_hover_text("For a green screen or a plain, evenly lit wall: everything that color is replaced. The sharpest edges, no delay, almost no CPU.");
                                });
                                if fx.vbg.key_mode {
                                    // The picked colors, newest last.
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        for &[r, g, b] in &fx.vbg.keys {
                                            let (sw, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                                            ui.painter().rect_filled(sw, 3.0, egui::Color32::from_rgb(r, g, b));
                                            ui.painter().rect_stroke(sw, 3.0, egui::Stroke::new(1.0f32, theme::text_dim()));
                                        }
                                        if fx.vbg.keys.is_empty() {
                                            ui.label(egui::RichText::new("No colors picked yet").small().color(theme::text_dim()));
                                        }
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        let pick = if self.picking_key { "✔ Done picking" } else { "💧 Pick colors" };
                                        if ui
                                            .selectable_label(self.picking_key, pick)
                                            .on_hover_text("Then click on the wall in the picture — as many times as you like: every click adds that shade (light, shadow, a fold of the screen…).")
                                            .clicked()
                                        {
                                            self.picking_key = !self.picking_key;
                                        }
                                        if ui.add_enabled(!fx.vbg.keys.is_empty(), egui::Button::new("⟲ Undo")).on_hover_text("Remove the last picked color.").clicked() {
                                            fx.vbg.keys.pop();
                                        }
                                        if ui.add_enabled(!fx.vbg.keys.is_empty(), egui::Button::new("Clear")).clicked() {
                                            fx.vbg.keys.clear();
                                        }
                                        if ui.button("Auto").on_hover_text("Start over with the most common color along the top and sides of the picture.").clicked() {
                                            if !fx.cur_rgba.is_empty() {
                                                fx.vbg.keys = vec![vbg::auto_key(&fx.cur_rgba, fx.w as usize, fx.h as usize)];
                                            }
                                        }
                                    });
                                    if self.picking_key {
                                        ui.label(egui::RichText::new("Click on the wall in the picture. Each click adds a shade.").small().strong().color(theme::accent()));
                                    }
                                    ui.add(egui::Slider::new(&mut fx.vbg.key_sim, 0.0..=0.45).text("Similarity").show_value(false))
                                        .on_hover_text("How close to the picked color still counts as background. Raise it until the wall is gone.");
                                    ui.add(egui::Slider::new(&mut fx.vbg.key_smooth, 0.0..=0.3).text("Edge softness").show_value(false))
                                        .on_hover_text("Width of the soft edge around you.");
                                    if !fx.vbg.keys.is_empty() && fx.vbg.keyed_share > 0.75 && !fx.vbg.key_ai {
                                        ui.label(egui::RichText::new("⚠ Almost the whole picture is removed: lower Similarity, Undo the last pick, or turn on AI helps.").small().color(theme::warn()));
                                    }
                                    ui.checkbox(&mut fx.vbg.key_ai, "AI helps")
                                        .on_hover_text("Keeps you solid even where your clothes match the wall, and removes everything outside you (past the edge of the screen). Uses the graphics chip.");
                                }
                                ui.horizontal(|ui| {
                                    if ui.selectable_label(fx.vbg.choice == vbg::Choice::Off, "None").clicked() {
                                        fx.vbg.choice = vbg::Choice::Off;
                                    }
                                    if ui.selectable_label(fx.vbg.choice == vbg::Choice::Blur, "Blur").clicked() {
                                        fx.vbg.choice = vbg::Choice::Blur;
                                    }
                                });
                                if fx.vbg.choice == vbg::Choice::Blur {
                                    ui.add(egui::Slider::new(&mut fx.vbg.blur, 0.0..=1.0).text("Strength").show_value(false));
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Edge quality");
                                    for (q, name, tip) in [
                                        (vbg::QUALITY_AUTO, "Auto", "Best on a strong graphics card; the fast model on laptops (built-in graphics)."),
                                        (vbg::QUALITY_BEST, "Best", "The strongest model: finest edges, hands and hair. For a strong graphics card (on a laptop it runs on the processor and uses more of it)."),
                                        (vbg::QUALITY_LIGHT, "Light", "The fast model (Google MediaPipe): smooth on any laptop, lowest CPU and battery use."),
                                    ] {
                                        ui.selectable_value(&mut fx.vbg.quality, q, name).on_hover_text(tip);
                                    }
                                });
                                if let (true, Some(sw)) = (fx.vbg.active(), &self.seg) {
                                    let st = sw.status.lock().unwrap().clone();
                                    ui.label(egui::RichText::new(format!("Person detection {st}")).small().color(theme::text_dim()));
                                    if vbg::vc_runtime_missing() {
                                        ui.label(egui::RichText::new("The virtual background needs Microsoft's free Visual C++ Runtime. Download it, run it, then restart MarkCam.").small().color(theme::warn()));
                                        if ui.button("⬇ Get the Visual C++ Runtime (Microsoft)").clicked() {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(vbg::VC_RUNTIME_URL));
                                        }
                                    }
                                }
                                if let Some(e) = fx.vbg.err.take() {
                                    self.load_err = Some(e);
                                }
                            });
                            ui.add_space(6.0);
                            let tile = egui::vec2(108.0, 61.0);
                            let selected_stroke = egui::Stroke::new(2.5f32, theme::accent());
                            theme::section(ui, "MarkCam");
                            ui.horizontal_wrapped(|ui| {
                                for (i, name) in vbg::BUILTIN.iter().enumerate() {
                                    let tex = self.bg_thumbs.entry(i).or_insert_with(|| {
                                        let img = vbg::builtin(i, 160, 90);
                                        ctx.load_texture(format!("bg:{i}"), egui::ColorImage::from_rgba_unmultiplied([160, 90], &img), egui::TextureOptions::LINEAR)
                                    });
                                    let sel = fx.vbg.choice == vbg::Choice::Builtin(i);
                                    let r = ui
                                        .add(egui::ImageButton::new(egui::Image::new(&*tex).fit_to_exact_size(tile).rounding(6.0)).selected(sel))
                                        .on_hover_text(*name);
                                    if sel {
                                        ui.painter().rect_stroke(r.rect, 6.0, selected_stroke);
                                    }
                                    if r.clicked() {
                                        fx.vbg.choice = vbg::Choice::Builtin(i);
                                    }
                                }
                            });
                            let files = self.bg_files.clone().unwrap_or_default();
                            let mut groups: Vec<&str> = vec!["My backgrounds"];
                            for (g, _) in &files {
                                if !groups.contains(g) {
                                    groups.push(g);
                                }
                            }
                            for g in groups {
                                ui.add_space(6.0);
                                theme::section(ui, g);
                                if g == "With your name" {
                                    self.name_field(ui);
                                }
                                ui.horizontal_wrapped(|ui| {
                                    for (_, p) in files.iter().filter(|(gg, _)| *gg == g) {
                                        let key = format!("bgfile:{}", p.display());
                                        let src = if video::is_video_file(p) {
                                            settings::LayerSource::Video(p.clone())
                                        } else {
                                            settings::LayerSource::Image(p.clone())
                                        };
                                        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                                        let sel = fx.vbg.choice == vbg::Choice::File(p.clone());
                                        let r = match self.thumbs.get_for(&key, || library::effect_ref_of(&src)) {
                                            Some(tex) => ui.add(
                                                egui::ImageButton::new(egui::Image::new(tex).fit_to_exact_size(tile).rounding(6.0)).selected(sel),
                                            ),
                                            None => ui.add_sized(tile + egui::vec2(8.0, 8.0), egui::Button::new(egui::RichText::new(&name).small())),
                                        };
                                        let hover = if video::is_video_file(p) { format!("{name} (video)") } else { name.clone() };
                                        let r = r.on_hover_text(hover);
                                        if sel {
                                            ui.painter().rect_stroke(r.rect, 6.0, selected_stroke);
                                        }
                                        if r.clicked() {
                                            fx.vbg.choice = vbg::Choice::File(p.clone());
                                        }
                                        if g == "My backgrounds" {
                                            r.context_menu(|ui| {
                                                if ui.button("🗑 Delete background").clicked() {
                                                    if sel {
                                                        fx.vbg.choice = vbg::Choice::Off;
                                                    }
                                                    let _ = library::to_recycle_bin(p);
                                                    self.bg_files = None;
                                                    ui.close_menu();
                                                }
                                            });
                                        }
                                    }
                                    if g == "My backgrounds"
                                        && ui
                                            .add_sized(tile + egui::vec2(8.0, 8.0), egui::Button::new("+ Add your own…"))
                                            .on_hover_text("Pictures (JPG, PNG) or videos (MP4…). They are copied into MarkCam.")
                                            .clicked()
                                    {
                                        add_backgrounds = true;
                                    }
                                });
                            }
                        });
                    }
                    Tab::Layers => {
                        if fx.overlays.is_empty() {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("No effects on the picture yet.").color(theme::text_dim()));
                            if ui.button("Browse effects").clicked() {
                                self.tab = Tab::Effects;
                            }
                        } else {
                            ui.label(
                                egui::RichText::new("On the preview: click to select, drag to move, scroll or corner handle to resize, × or Delete to remove")
                                    .small()
                                    .color(theme::text_dim()),
                            );
                            ui.add_space(4.0);
                        }
                        let sel = self.selected;
                        let mut select: Option<usize> = None;
                        let mut remove: Option<usize> = None;
                        let mut center: Option<usize> = None;
                        let mut clear_all = false;
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for (i, ov) in fx.overlays.iter_mut().enumerate() {
                                let is_sel = sel == Some(i);
                                // The same row as in Active effects: picture, name, eye, x.
                                let src = ov.source.as_ref();
                                let thumb = ov
                                    .thumb_key
                                    .as_deref()
                                    .and_then(|k| self.thumbs.get_for(k, || src.and_then(library::effect_ref_of)))
                                    .map(|t| (t.id(), t.size_vec2()));
                                let c = theme::effect_row(ui, egui::Id::new(("layer-row", i)), thumb, theme::ChipIcon::Picture, &ov.name, ov.on, is_sel, None);
                                if c.remove {
                                    remove = Some(i);
                                } else if c.eye {
                                    ov.on = !ov.on;
                                } else if c.resp.clicked() {
                                    select = Some(i);
                                }
                                if !is_sel {
                                    continue;
                                }
                                // Its settings, lined up with the name.
                                egui::Frame::none().inner_margin(egui::Margin { left: 46.0, right: 12.0, top: 6.0, bottom: 10.0 }).show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    ui.add(egui::Slider::new(&mut ov.scale, 0.05..=4.0).max_decimals(2).text("Size"));
                                    if !ov.follows_face() {
                                        let mut deg = ov.angle.to_degrees();
                                        if ui.add(egui::Slider::new(&mut deg, -180.0..=180.0).max_decimals(0).suffix("°").text("Rotation")).on_hover_text("Or drag the ↻ knob above it on the preview (double-click it: straight)").changed() {
                                            ov.angle = deg.to_radians();
                                        }
                                    }
                                    ui.add(egui::Slider::new(&mut ov.opacity, 0.0..=1.0).max_decimals(2).text("Opacity"));
                                    if ui
                                        .checkbox(&mut ov.remove_green, "Remove green background")
                                        .on_hover_text("For green-screen videos and images")
                                        .changed()
                                    {
                                        ov.cache_key = (usize::MAX, 0, 0);
                                        ov.scaled_size = (0, 0);
                                    }
                                    if ov.follows_face() {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new("Drag it on the preview to move it on your face (a hat higher, glasses lower).")
                                                    .small()
                                                    .color(theme::text_dim()),
                                            )
                                            .wrap(),
                                        );
                                        if ov.nudge != [0.0, 0.0] && ui.button("Back to its usual place").clicked() {
                                            ov.nudge = [0.0, 0.0];
                                        }
                                    } else if ui.button("Center").clicked() {
                                        center = Some(i);
                                    }
                                });
                            }
                            if !fx.overlays.is_empty() {
                                ui.add_space(6.0);
                                if ui.button("Remove all").clicked() {
                                    clear_all = true;
                                }
                            }
                        });
                        if let Some(i) = select {
                            self.selected = Some(i);
                        }
                        if let Some(i) = center {
                            if let Some(ov) = fx.overlays.get_mut(i) {
                                ov.pos = [0.5 - ov.size[0] * ov.scale / 2.0, 0.5 - ov.size[1] * ov.scale / 2.0];
                            }
                        }
                        if let Some(i) = remove {
                            fx.overlays.remove(i);
                            self.selected = None;
                        }
                        if clear_all {
                            fx.overlays.clear();
                            self.selected = None;
                        }
                    }

                    Tab::Adjust => {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            // The webcam's own settings (Windows), then MarkCam's corrections.
                            self.camctl_ui(ui, ctx);
                            let cam_settings = self.camctl_dev.is_some();
                            theme::card(ui, |ui| {
                                let mut on = fx.boost_on;
                                if ui
                                    .checkbox(&mut on, egui::RichText::new("✨ Camera boost").strong())
                                    .on_hover_text("For weak (laptop) webcams: automatic brightness, contrast and color, and calmer grain.")
                                    .changed()
                                {
                                    fx.boost_on = on;
                                    fx.boost.reset();
                                }
                                ui.label(egui::RichText::new("Makes a weak or laptop webcam look better: light and color are corrected automatically and the grain is calmed.").small().color(theme::text_dim()));
                            });
                            ui.add_space(6.0);
                            // Color in MarkCam: for videos, the screen, phones and cameras without
                            // their own settings. With a webcam that has them, folded away.
                            let color = |ui: &mut egui::Ui, fx: &mut Fx| {
                                theme::card(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut fx.cg_on, "Color adjustments");
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("Reset").clicked() {
                                                fx.cg = ColorGrade::default();
                                            }
                                        });
                                    });
                                    ui.add_enabled_ui(fx.cg_on, |ui| {
                                        ui.add(egui::Slider::new(&mut fx.cg.params.brightness, -0.5..=0.5).text("Brightness"));
                                        ui.add(egui::Slider::new(&mut fx.cg.params.contrast, 0.0..=2.0).text("Contrast"));
                                        ui.add(egui::Slider::new(&mut fx.cg.params.saturation, 0.0..=2.0).text("Saturation"));
                                        ui.add(egui::Slider::new(&mut fx.cg.params.temperature, -1.0..=1.0).text("Warmth"));
                                    });
                                });
                            };
                            if cam_settings {
                                egui::CollapsingHeader::new("Color in MarkCam")
                                    .default_open(fx.cg_on && !fx.cg.is_identity())
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("Usually not needed: the camera settings above change the picture at the source, which looks better.")
                                                .small()
                                                .color(theme::text_dim()),
                                        );
                                        color(ui, fx);
                                    });
                            } else {
                                theme::section(ui, "Color");
                                color(ui, fx);
                            }
                            ui.add_space(10.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new("Weather, animations, distortions, looks and filters are in").small().color(theme::text_dim()));
                                if ui.small_button("Effects").clicked() {
                                    self.tab = Tab::Effects;
                                    self.category = None;
                                }
                            });
                        });
                    }

                    Tab::Media => {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            let pb = link::playback();
                            let not_camera = matches!(self.current, Spec::Link(..) | Spec::Media(_) | Spec::Screen(_) | Spec::IpCam(_));
                            theme::section(ui, "Play as the picture");
                            theme::card(ui, |ui| {
                                ui.label(egui::RichText::new("Instead of your camera, the students see:").small().color(theme::text_dim()));
                                let w = (ui.available_width() - 6.0) / 2.0;
                                ui.horizontal(|ui| {
                                    if ui.add_sized([w, 34.0], egui::Button::new("🎞  Video file…")).on_hover_text("A video from this computer, with sound").clicked() {
                                        source_action = Some(SourceAction::PickVideo);
                                    }
                                    if ui
                                        .add_sized([w, 34.0], egui::Button::new("▶  YouTube / link…"))
                                        .on_hover_text("YouTube, Twitch, Facebook and many more — live streams too, with sound. Or download it.")
                                        .clicked()
                                    {
                                        source_action = Some(SourceAction::LinkDialog);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if ui.add_sized([w, 34.0], egui::Button::new("🖥  Full screen")).clicked() {
                                        source_action = Some(SourceAction::FullScreen);
                                    }
                                    if ui
                                        .add_sized([w, 34.0], egui::Button::new("▭  Part of the screen…"))
                                        .on_hover_text("Drag a rectangle anywhere on the screen — e.g. a student's video in ClassIn")
                                        .clicked()
                                    {
                                        source_action = Some(SourceAction::PickArea);
                                    }
                                });
                                if let Some(a) = self.screen_area {
                                    if ui.small_button(format!("Last area again ({}×{})", a.w, a.h)).clicked() {
                                        source_action = Some(SourceAction::LastArea);
                                    }
                                }
                                if ui
                                    .add_sized([ui.available_width(), 34.0], egui::Button::new("📷  IP camera / phone…"))
                                    .on_hover_text("A network camera, or your phone's camera through a camera app, over Wi-Fi")
                                    .clicked()
                                {
                                    source_action = Some(SourceAction::IpCamDialog);
                                }
                                if not_camera {
                                    ui.add_space(4.0);
                                    if ui
                                        .add_sized(
                                            [ui.available_width(), 32.0],
                                            egui::Button::new(egui::RichText::new("📷  Back to camera").color(egui::Color32::WHITE)).fill(theme::accent()),
                                        )
                                        .clicked()
                                    {
                                        source_action = Some(SourceAction::BackToCamera);
                                    }
                                }
                            });
                            // Now playing: the same controls as under the preview, plus its sound.
                            if pb.active && matches!(self.current, Spec::Link(..) | Spec::Media(_)) {
                                ui.add_space(6.0);
                                theme::section(ui, "Now playing");
                                theme::card(ui, |ui| {
                                    let name = match &self.current {
                                        Spec::Link(u, _) => short_link(u),
                                        Spec::Media(p) => p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                                        _ => String::new(),
                                    };
                                    ui.label(egui::RichText::new(name).strong());
                                    ui.allocate_ui(egui::vec2(ui.available_width(), 30.0), |ui| transport_bar(ui, &pb, &mut self.scrub));
                                    let ctl = self.audio_ctl.clone();
                                    let mut media_g = audio::Controls::get(&ctl.media_gain);
                                    ui.add(egui::Slider::new(&mut media_g, 0.0..=2.0).text("Video sound"));
                                    audio::Controls::set(&ctl.media_gain, media_g);
                                });
                            }
                            // A link being downloaded (its progress) / the download that finished.
                            if let Some(d) = &self.video_dl {
                                let st = d.status.lock().unwrap().clone();
                                if d.active.load(Ordering::SeqCst) {
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        spinner(ui);
                                        ui.label(st);
                                    });
                                } else {
                                    let file = d.file.lock().unwrap().clone();
                                    if file.is_some() {
                                        self.last_download = file;
                                    } else {
                                        self.load_err = Some(st);
                                    }
                                    self.video_dl = None;
                                }
                            }
                            ui.add_space(6.0);
                            theme::section(ui, "Play over the picture");
                            theme::card(ui, |ui| {
                                ui.label("A video, GIF or picture on top of your camera — move and resize it on the preview.");
                                if ui.button("➕  Add a video, GIF or picture…").on_hover_text("It is also kept in Effects → My effects").clicked() {
                                    add_image = true;
                                }
                                ui.label(
                                    egui::RichText::new("Green-screen video? Select it, then Layers → Remove green background.")
                                        .small()
                                        .color(theme::text_dim()),
                                );
                            });
                            ui.add_space(6.0);
                            theme::section(ui, "Recent");
                            theme::card(ui, |ui| {
                                let mut play: Option<Spec> = None;
                                if self.recent_media.is_empty() {
                                    ui.label(egui::RichText::new("Videos and links you play show up here.").small().color(theme::text_dim()));
                                }
                                for r in &self.recent_media {
                                    let (icon, label, spec) = if let Some(u) = r.strip_prefix("link:") {
                                        ("▶", short_link(u), Spec::Link(u.to_string(), self.link_quality))
                                    } else {
                                        let p = PathBuf::from(r.strip_prefix("file:").unwrap_or(r));
                                        let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                                        ("🎞", name, Spec::Media(p))
                                    };
                                    let missing = matches!(&spec, Spec::Media(p) if !p.is_file());
                                    let full = r.split_once(':').map(|x| x.1).unwrap_or(r);
                                    if ui.add_enabled(!missing, egui::Button::new(format!("{icon}  {label}")).frame(false)).on_hover_text(full).clicked() {
                                        play = Some(spec);
                                    }
                                }
                                let dir = link::downloads_dir();
                                let mut downloaded: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&dir)
                                    .map(|it| {
                                        it.filter_map(|e| e.ok())
                                            .map(|e| e.path())
                                            .filter(|p| video::is_video_file(p))
                                            .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                downloaded.sort_by(|a, b| b.0.cmp(&a.0));
                                if !downloaded.is_empty() {
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new("Downloaded").small().strong());
                                    for (_, p) in downloaded.iter().take(6) {
                                        let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                                        if ui.add(egui::Button::new(format!("⬇  {name}")).frame(false)).clicked() {
                                            play = Some(Spec::Media(p.clone()));
                                        }
                                    }
                                }
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new(format!("Downloads go to {}", dir.display())).small().color(theme::text_dim()));
                                ui.horizontal(|ui| {
                                    if ui.small_button("Open folder").clicked() {
                                        let _ = std::fs::create_dir_all(&dir);
                                        open_folder(&dir);
                                    }
                                    if ui.small_button("Change folder…").clicked() {
                                        pick_dl_dir = true;
                                    }
                                    if self.download_dir.is_some() && ui.small_button("Reset to default").clicked() {
                                        self.download_dir = None;
                                        link::set_downloads_dir(None);
                                    }
                                });
                                ui.add_space(6.0);
                                let mut login = self.youtube_login.is_some();
                                if ui.checkbox(&mut login, "Full YouTube quality: use my YouTube sign-in from Firefox").changed() {
                                    self.youtube_login = login.then(|| "firefox".to_string());
                                    link::set_youtube_login(self.youtube_login.clone());
                                }
                                ui.label(
                                    egui::RichText::new(
                                        "Sometimes YouTube asks to confirm you're not a bot (more often on Linux). \
                                         MarkCam then plays the video without signing in, often in lower quality. \
                                         For full quality, sign in to YouTube in Firefox and turn this on.\n\
                                         How it works: yt-dlp reads the cookies Firefox saved on this computer and \
                                         sends YouTube's cookies only to YouTube, the same way Firefox does. \
                                         Your password is never read or saved, and nothing is sent to MarkCam or \
                                         anyone else. Firefox doesn't have to be open. (Chrome and Edge lock their cookies, so only Firefox.)",
                                    )
                                    .small()
                                    .color(theme::text_dim()),
                                );
                                if let Some(s) = play {
                                    if let Spec::Media(p) = &s {
                                        self.media_path = Some(p.clone());
                                    }
                                    pending = Some(s);
                                }
                            });
                        });
                        // Download progress and the playback position move without input.
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    }

                    Tab::Audio => {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            theme::section(ui, "MarkCam Microphone");
                            theme::card(ui, |ui| {
                                if let Some(s) = &self.audio_setup {
                                    ui.horizontal(|ui| {
                                        spinner(ui);
                                        ui.label(s.status.lock().unwrap().clone());
                                    });
                                } else {
                                    match self.cable {
                                        None => {
                                            ui.label("A microphone named \"MarkCam Microphone\" for ClassIn: it carries your voice plus the sound of videos you play.");
                                            ui.label(
                                                egui::RichText::new(
                                                    audio::SETUP_NOTE,
                                                )
                                                .small()
                                                .color(theme::text_dim()),
                                            );
                                            if ui
                                                .add(egui::Button::new(egui::RichText::new(audio::SETUP_BUTTON).color(egui::Color32::WHITE)).fill(theme::accent()))
                                                .clicked()
                                            {
                                                self.audio_setup = Some(audio::Setup::start(false));
                                            }
                                        }
                                        Some(false) => {
                                            ui.label("The virtual cable is installed but not named yet.");
                                            if ui.button("Name it \"MarkCam Microphone\" (admin)").clicked() {
                                                self.audio_setup = Some(audio::Setup::start(true));
                                            }
                                        }
                                        Some(true) => {
                                            ui.label(egui::RichText::new("✔ Installed").color(theme::live()));
                                            ui.label(
                                                egui::RichText::new("In ClassIn: microphone → \"MarkCam Microphone\". Switch back to your own microphone when MarkCam is closed.")
                                                    .small()
                                                    .color(theme::text_dim()),
                                            );
                                        }
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            theme::section(ui, "Mixer");
                            theme::card(ui, |ui| {
                                ui.add_enabled_ui(self.cable.is_some(), |ui| {
                                    ui.checkbox(&mut self.audio_route, "Send to MarkCam Microphone");
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Microphone");
                                    let cur = self
                                        .audio_mic
                                        .as_ref()
                                        .and_then(|id| self.mics.iter().find(|m| &m.id == id))
                                        .map(|m| m.name.clone())
                                        .unwrap_or_else(|| audio::DEFAULT_MIC.into());
                                    egui::ComboBox::from_id_salt("mic").width(200.0).selected_text(cur).show_ui(ui, |ui| {
                                        if ui.selectable_label(self.audio_mic.is_none(), audio::DEFAULT_MIC).clicked() {
                                            self.audio_mic = None;
                                        }
                                        for m in &self.mics {
                                            if ui.selectable_label(self.audio_mic.as_ref() == Some(&m.id), &m.name).clicked() {
                                                self.audio_mic = Some(m.id.clone());
                                            }
                                        }
                                    });
                                });
                                let ctl = self.audio_ctl.clone();
                                let mut mic_on = ctl.mic_on.load(Ordering::Relaxed);
                                let mut mic_g = audio::Controls::get(&ctl.mic_gain);
                                let mut media_g = audio::Controls::get(&ctl.media_gain);
                                let mut hear = ctl.monitor.load(Ordering::Relaxed);
                                let meter = |ui: &mut egui::Ui, level: f32| {
                                    let l = level.clamp(0.0, 1.0);
                                    let color = if l > 0.95 { theme::error() } else if l > 0.7 { theme::warn() } else { theme::live() };
                                    ui.add(egui::ProgressBar::new(l).desired_width(ui.available_width()).desired_height(6.0).fill(color));
                                };
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut mic_on, "");
                                    ui.add(egui::Slider::new(&mut mic_g, 0.0..=2.0).text("My voice"));
                                });
                                meter(ui, audio::Controls::get(&ctl.mic_level));
                                ui.add(egui::Slider::new(&mut media_g, 0.0..=2.0).text("Video sound"));
                                meter(ui, audio::Controls::get(&ctl.media_level));
                                ui.checkbox(&mut hear, "Hear the video sound on my headphones");
                                ctl.mic_on.store(mic_on, Ordering::Relaxed);
                                audio::Controls::set(&ctl.mic_gain, mic_g);
                                audio::Controls::set(&ctl.media_gain, media_g);
                                ctl.monitor.store(hear, Ordering::Relaxed);
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label("Studio voice");
                                    let mut v = ctl.voice.load(Ordering::Relaxed);
                                    for (m, name, tip) in [
                                        (voice::OFF, "Off", "Your microphone exactly as it is."),
                                        (voice::LIGHT, "Light (recommended)", "Natural and steady: removes fan, air conditioning, hum and street noise — RNNoise, almost no CPU."),
                                        (voice::BEST, "Best", "Removes more (also keyboard and clicks in pauses) — DeepFilterNet, a little more CPU. On a strong setting the room can come back audibly when you start talking."),
                                    ] {
                                        ui.selectable_value(&mut v, m, name).on_hover_text(tip);
                                    }
                                    ctl.voice.store(v, Ordering::Relaxed);
                                });
                                if ctl.voice.load(Ordering::Relaxed) != voice::OFF {
                                    ui.horizontal(|ui| {
                                        ui.label("Strength");
                                        let mut s = ctl.voice_strength.load(Ordering::Relaxed);
                                        let name = ["Gentle", "Soft", "Normal", "Firm", "Strong"][(s.clamp(1, 5) - 1) as usize];
                                        ui.add(egui::Slider::new(&mut s, 1..=5).show_value(false).text(name)).on_hover_text(
                                            "Stronger takes out louder noise (typing while you talk) but can color your voice when the noise is loud. \
                                             Gentler keeps your voice most natural.",
                                        );
                                        ctl.voice_strength.store(s, Ordering::Relaxed);
                                    });
                                }
                                ui.label(
                                    egui::RichText::new(
                                        "Only your voice is cleaned (rumble, room noise, even loudness, no clipping) — videos and music are never touched. \
                                         Noise is lowered, never muted, and quiet sound is never pumped up.",
                                    )
                                    .small()
                                    .color(theme::text_dim()),
                                );
                                let test_status = audio::voice_test().lock().unwrap().status.clone();
                                let mic_running = self.audio_engine.as_ref().is_some_and(|e| e.status.lock().unwrap().contains("your voice"));
                                ui.horizontal(|ui| {
                                    let busy = test_status.starts_with("recording") || test_status.starts_with("preparing") || test_status.starts_with("playing");
                                    if ui
                                        .add_enabled(mic_running && !busy, egui::Button::new("🎙 Test: record 8 s, hear before / after"))
                                        .on_disabled_hover_text("Needs \"Send to MarkCam Microphone\" on and a microphone")
                                        .clicked()
                                    {
                                        audio::start_voice_test();
                                    }
                                });
                                if !test_status.is_empty() {
                                    ui.label(egui::RichText::new(test_status).small().color(theme::accent()));
                                }
                                if let Some(e) = &self.audio_engine {
                                    ui.label(egui::RichText::new(e.status.lock().unwrap().clone()).small().color(theme::text_dim()));
                                }
                                if ui.small_button("Refresh devices").clicked() {
                                    self.mics = audio::microphones();
                                    self.cable = audio::cable().map(|_| audio::cable_named());
                                    self.audio_key = None;
                                }
                            });
                        });
                        ctx.request_repaint_after(std::time::Duration::from_millis(60)); // meters
                    }

                    Tab::Setup => {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            if ui
                                .add_sized([ui.available_width(), 34.0], egui::Button::new(egui::RichText::new("♥  About MarkCam · Support the project").strong()).fill(theme::accent_dim()))
                                .clicked()
                            {
                                self.about_open = true;
                            }
                            theme::section(ui, "Look of MarkCam");
                            theme::card(ui, |ui| {
                                theme::picker(ui, &mut self.theme_id);
                                ui.label(egui::RichText::new("Only this window changes. Your picture in ClassIn stays the same.").small().color(theme::text_dim()));
                            });
                            ui.add_space(6.0);
                            theme::section(ui, "Virtual camera");
                            theme::card(ui, |ui| {
                                if self.vcam_state != vcam::InstallState::Missing {
                                    ui.checkbox(&mut fx.vcam.on, "Send picture to \"MarkCam\"");
                                    let line = match (fx.vcam.on, fx.vcam.consumer()) {
                                        (false, _) => "Off — apps see a dark picture.".to_string(),
                                        (true, Some((cw, ch))) => format!("Live in an app at {cw}×{ch}."),
                                        (true, None) if fx.vcam.plugin_reports() => {
                                            "Ready. No app is using it right now (costs nothing).".to_string()
                                        }
                                        (true, None) => "Ready — pick \"MarkCam\" as the camera in ClassIn.".to_string(),
                                    };
                                    ui.label(egui::RichText::new(line).color(theme::text_dim()));
                                    ui.horizontal(|ui| {
                                        if vcam::needs_update(self.vcam_state, &fx.vcam)
                                            && ui.button(format!("{} (admin)", vcam::UPDATE_LABEL)).on_hover_text(vcam::UPDATE_HINT).clicked()
                                        {
                                            vcam_action = Some(false);
                                        }
                                        if ui.small_button("Uninstall").clicked() {
                                            vcam_action = Some(true);
                                        }
                                    });
                                } else if self.vcam_installing.is_some() {
                                    ui.label(format!("Installing… confirm the {ADMIN_PROMPT}."));
                                } else {
                                    ui.label("Makes \"MarkCam\" appear as a camera in ClassIn, Zoom, OBS…");
                                    if ui.button("Install (admin)").clicked() {
                                        vcam_action = Some(false);
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            theme::section(ui, "Performance & battery");
                            theme::card(ui, |ui| {
                                let note = |ui: &mut egui::Ui, t: &str| {
                                    ui.label(egui::RichText::new(t).small().color(theme::text_dim()));
                                };
                                ui.label("Preview while MarkCam is behind another window");
                                ui.horizontal_wrapped(|ui| {
                                    for (fps, name) in [(30, "Smooth · 30 fps"), (15, "Balanced · 15 fps"), (5, "Saver · 5 fps"), (0, "Off")] {
                                        ui.selectable_value(&mut self.bg_preview_fps, fps, name);
                                    }
                                });
                                note(
                                    ui,
                                    "Only changes how the picture moves inside this window. ClassIn, Zoom and other \
                                     apps always get the full 30 fps. Lower = less CPU and longer battery life. \
                                     Minimized, the preview always stops.",
                                );
                                ui.add_space(6.0);
                                ui.checkbox(&mut fx.idle_camera, "Rest the webcam when nothing shows the picture");
                                note(
                                    ui,
                                    "While MarkCam is minimized and no app is using the MarkCam camera, the webcam is \
                                     turned off and MarkCam uses almost no CPU. It turns back on by itself (in about a \
                                     second) when ClassIn opens the camera or you bring this window back.",
                                );
                                ui.add_space(6.0);
                                let mut auto = self.autostart;
                                if ui.checkbox(&mut auto, autostart::LABEL).changed() {
                                    match autostart::set(auto) {
                                        Ok(()) => self.autostart = autostart::enabled(),
                                        Err(e) => self.load_err = Some(format!("{}: {e}", autostart::LABEL)),
                                    }
                                }
                                if cfg!(not(windows)) {
                                    note(
                                        ui,
                                        "On Linux, ClassIn only sees the MarkCam camera if MarkCam is already running when \
                                         ClassIn starts. Keep this on, or start MarkCam first and then ClassIn.",
                                    );
                                }
                                note(
                                    ui,
                                    "MarkCam is then always ready in ClassIn without opening it first, and with the \
                                     webcam resting it costs next to nothing until a lesson starts.",
                                );
                            });
                            ui.add_space(6.0);
                            theme::section(ui, "Face tracking");
                            theme::card(ui, |ui| {
                                if have_face_models && face_active {
                                    ui.label(egui::RichText::new("● Active (a face mask is on)").color(theme::live()));
                                } else if have_face_models {
                                    ui.label("Ready — starts only while a face mask is on.");
                                } else if let Some(s) = &dl_status {
                                    ui.label(format!("Face models: {s}"));
                                } else {
                                    ui.label("Face masks need the face models (~6 MB).");
                                    if ui.button("Download face models").clicked() {
                                        want_download = true;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            theme::section(ui, "Effect library");
                            theme::card(ui, |ui| {
                                ui.label(egui::RichText::new(format!("{} effects in the library", self.lib.total())).small().color(theme::text_dim()));
                                ui.horizontal(|ui| {
                                    if ui.button("Rescan").clicked() {
                                        do_refresh = true;
                                        self.bg_files = None;
                                    }
                                    if ui.button("Import file…").clicked() {
                                        do_import = true;
                                    }
                                });
                            });
                        });
                    }
                }
            });

        // ── Preview ────────────────────────────────────────────────────────────────────
        let tex_id = self.tex.as_ref().map(|t| t.id());
        let mirror = self.mirror;
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::bg()).inner_margin(egui::Margin::same(12.0)))
            .show(ctx, |ui| {
            let Some(tex_id) = tex_id else {
                ui.centered_and_justified(|ui| {
                    ui.label(egui::RichText::new("Waiting for the camera…").color(theme::text_dim()).size(16.0))
                });
                return;
            };
            let (fw, fh) = (fx.w.max(1) as f32, fx.h.max(1) as f32);
            let mut full = ui.available_rect_before_wrap();
            // Playing a link / video: a transport bar (play/pause, scrub) under the picture.
            let pb = link::playback();
            if pb.active && matches!(self.current, Spec::Link(..) | Spec::Media(_)) {
                let bar = egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - 34.0), full.max);
                full.max.y -= 42.0;
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bar), |ui| transport_bar(ui, &pb, &mut self.scrub));
            }
            // The rewards, always at hand under the picture (a clip goes out without them).
            if !fx.clip {
                let bar = egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - 34.0), full.max);
                full.max.y -= 42.0;
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bar), |ui| reward_bar(ui, &mut fx.tools));
            }
            let scale = (full.width() / fw).min(full.height() / fh).max(0.05);
            let img_size = egui::vec2(fw * scale, fh * scale);
            let ppp = ui.ctx().pixels_per_point();
            self.preview_px = (img_size.x * ppp, img_size.y * ppp);
            let rect = egui::Rect::from_center_size(full.center(), img_size);
            let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());

            // (The texture itself is already mirrored when `mirror` is on.)
            egui::Image::new(egui::load::SizedTexture::new(tex_id, img_size)).rounding(10.0).paint_at(ui, rect);

            // Screen<->image-normalized mapping (accounts for the mirror flip).
            let s2n = |p: egui::Pos2| -> (f32, f32) {
                let mut u = (p.x - rect.min.x) / img_size.x;
                let v = (p.y - rect.min.y) / img_size.y;
                if mirror {
                    u = 1.0 - u;
                }
                (u, v)
            };
            let n2s = |u: f32, v: f32| -> egui::Pos2 {
                let uu = if mirror { 1.0 - u } else { u };
                egui::pos2(rect.min.x + uu * img_size.x, rect.min.y + v * img_size.y)
            };

            // Eyedropper: the next click picks the color key from the camera picture.
            if self.picking_key {
                let response = response.clone().on_hover_cursor(egui::CursorIcon::Crosshair);
                // Magnifier: the pixels around the pointer, enlarged, the one that will be
                // picked marked, and its color — so you see exactly what you click.
                // OVC_TEST_LOUPE=u,v (0..1): show the loupe there (screenshot tests).
                let test_pos = std::env::var("OVC_TEST_LOUPE").ok().and_then(|v| {
                    let (a, b) = v.split_once(',')?;
                    Some(egui::pos2(rect.min.x + a.trim().parse::<f32>().ok()? * rect.width(), rect.min.y + b.trim().parse::<f32>().ok()? * rect.height()))
                });
                if let (Some(p), true) = (response.hover_pos().or(test_pos), fx.w > 0 && !fx.cur_rgba.is_empty()) {
                    let (u, v) = s2n(p);
                    let (w, h) = (fx.w as i64, fx.h as i64);
                    let (cx, cy) = ((u.clamp(0.0, 1.0) * w as f32) as i64, (v.clamp(0.0, 1.0) * h as f32) as i64);
                    const N: i64 = 11;
                    let cell = 10.0f32;
                    let size = cell * N as f32;
                    let mut org = p + egui::vec2(24.0, 24.0);
                    if org.x + size > rect.max.x {
                        org.x = p.x - 24.0 - size;
                    }
                    if org.y + size + 30.0 > rect.max.y {
                        org.y = p.y - 24.0 - size - 30.0;
                    }
                    let painter = ui.painter_at(rect);
                    let frame = egui::Rect::from_min_size(org, egui::vec2(size, size));
                    painter.rect_filled(frame.expand(3.0), 6.0, egui::Color32::from_rgb(20, 22, 28));
                    let px = |x: i64, y: i64| -> egui::Color32 {
                        let (x, y) = (x.clamp(0, w - 1), y.clamp(0, h - 1));
                        let i = ((y * w + x) * 4) as usize;
                        egui::Color32::from_rgb(fx.cur_rgba[i], fx.cur_rgba[i + 1], fx.cur_rgba[i + 2])
                    };
                    for j in 0..N {
                        for i in 0..N {
                            // Shown as on screen (mirrored preview → mirrored loupe).
                            let dx = if mirror { N / 2 - i } else { i - N / 2 };
                            let r = egui::Rect::from_min_size(org + egui::vec2(i as f32 * cell, j as f32 * cell), egui::vec2(cell, cell));
                            painter.rect_filled(r, 0.0, px(cx + dx, cy + j - N / 2));
                        }
                    }
                    let mid = egui::Rect::from_min_size(org + egui::vec2((N / 2) as f32 * cell, (N / 2) as f32 * cell), egui::vec2(cell, cell));
                    painter.rect_stroke(mid.expand(1.0), 0.0, egui::Stroke::new(2.0_f32, egui::Color32::BLACK));
                    painter.rect_stroke(mid, 0.0, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
                    painter.rect_stroke(frame.expand(3.0), 6.0, egui::Stroke::new(1.5_f32, theme::accent()));
                    let c = vbg::pick_color(&fx.cur_rgba, w as usize, h as usize, cx.clamp(0, w - 1) as usize, cy.clamp(0, h - 1) as usize);
                    let sw = egui::Rect::from_min_size(egui::pos2(frame.min.x - 3.0, frame.max.y + 6.0), egui::vec2(size + 6.0, 24.0));
                    painter.rect_filled(sw, 5.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                    let txt = if (c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32) / 10 > 140 { egui::Color32::BLACK } else { egui::Color32::WHITE };
                    painter.text(sw.center(), egui::Align2::CENTER_CENTER, format!("#{:02X}{:02X}{:02X} · click", c[0], c[1], c[2]), egui::FontId::proportional(12.0), txt);
                    ui.ctx().request_repaint();
                }
                if response.clicked() {
                    if let Some(p) = response.interact_pointer_pos() {
                        let (u, v) = s2n(p);
                        let (w, h) = (fx.w as usize, fx.h as usize);
                        if w > 0 && !fx.cur_rgba.is_empty() {
                            let x = ((u.clamp(0.0, 1.0) * w as f32) as usize).min(w - 1);
                            let y = ((v.clamp(0.0, 1.0) * h as f32) as usize).min(h - 1);
                            // Each click adds one more background color (until "Done").
                            let c = vbg::pick_color(&fx.cur_rgba, w, h, x, y);
                            if !fx.vbg.keys.contains(&c) && fx.vbg.keys.len() < 32 {
                                fx.vbg.keys.push(c);
                            }
                        }
                    }
                }
            }
            // Effect Maker open with a piece selected: dragging moves that piece on the face
            // (in face units, so it stays put relative to the face), scrolling resizes it.
            let maker_drag = self.maker.as_ref().is_some_and(|m| m.selected.is_some());
            if let Some(m) = self.maker.as_mut().filter(|_| maker_drag) {
                if response.hovered() {
                    let sy = ui.input(|i| i.raw_scroll_delta.y);
                    if sy != 0.0 {
                        m.grow(1.0 + sy * 0.0015);
                    }
                }
                if response.dragged() {
                    let d = response.drag_delta();
                    let (mut dx, dy) = (d.x / img_size.x * fw, d.y / img_size.y * fh);
                    if mirror {
                        dx = -dx;
                    }
                    if let Some([_, _, unit, ang]) = fx.maker_preview.as_ref().and_then(|o| o.pose) {
                        let (sn, cs) = ang.sin_cos();
                        m.nudge((dx * cs + dy * sn) / unit.max(1.0), (-dx * sn + dy * cs) / unit.max(1.0));
                    }
                    m.dragging = true;
                }
                if response.drag_stopped() {
                    m.dragging = false;
                    m.touch();
                }
                let hint = if fx.maker_preview.as_ref().is_some_and(|o| o.drawn.is_some()) { "Drag to place the selected piece · scroll to resize" } else { "Look at the camera — the effect shows on your face" };
                ui.painter_at(rect).text(rect.center_top() + egui::vec2(0.0, 18.0), egui::Align2::CENTER_CENTER, hint, egui::FontId::proportional(14.0), egui::Color32::WHITE);
            }
            // The reward on the picture: click gives one, right-click takes one back, dragging
            // moves it, scrolling resizes it. (Drawn on top and never mirrored: plain
            // screen coordinates.)
            let on_picture = |p: egui::Pos2| ((p.x - rect.min.x) / img_size.x, (p.y - rect.min.y) / img_size.y);
            let free = !maker_drag && !self.picking_key && !fx.clip;
            let over_reward = free && response.hover_pos().is_some_and(|p| {
                let (u, v) = on_picture(p);
                fx.tools.reward_at(u, v)
            });
            if over_reward {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if let Some(r) = fx.tools.reward_rect {
                    let r = egui::Rect::from_min_max(rect.min + egui::vec2(r[0] * img_size.x, r[1] * img_size.y), rect.min + egui::vec2(r[2] * img_size.x, r[3] * img_size.y));
                    ui.painter_at(rect).rect_stroke(r, 8.0, egui::Stroke::new(2.0_f32, theme::accent()));
                }
                let sy = ui.input(|i| i.raw_scroll_delta.y);
                if sy != 0.0 {
                    fx.tools.size_reward(1.0 + sy * 0.0015);
                }
                if response.secondary_clicked() {
                    fx.tools.take_star();
                }
            }
            if free && response.drag_started() {
                // Where the button went down, not where the drag was noticed.
                if let Some((u, v)) = ui.input(|i| i.pointer.press_origin()).map(on_picture).filter(|p| fx.tools.reward_at(p.0, p.1)) {
                    let r = fx.tools.reward_rect.unwrap_or_default();
                    self.grab = (u - (r[0] + r[2]) * 0.5, v - (r[1] + r[3]) * 0.5);
                    self.drag_mode = Some(DragMode::Reward);
                }
            }
            let reward_drag = self.drag_mode == Some(DragMode::Reward);
            if let (true, Some(p)) = (reward_drag && response.dragged(), response.interact_pointer_pos()) {
                let (u, v) = on_picture(p);
                fx.tools.move_reward(u - self.grab.0, v - self.grab.1);
            }
            let reward_click = over_reward && response.clicked();
            if reward_click {
                fx.tools.give_star();
            }
            // Scroll wheel over the preview resizes the selected overlay.
            if response.hovered() && !maker_drag && !over_reward {
                let sy = ui.input(|i| i.raw_scroll_delta.y);
                if sy != 0.0 {
                    if let Some(ov) = self.selected.and_then(|i| fx.overlays.get_mut(i)) {
                        ov.scale = (ov.scale * (1.0 + sy * 0.0015)).clamp(0.05, 6.0);
                    }
                }
            }

            // The selected effect's remove button (top-right corner of its outline, on screen).
            // The selected effect's outline and handles on screen: × (top right), resize (bottom
            // right) and, for freely placed layers, the rotate knob above the top edge. Face
            // effects follow the face: outline and × only.
            struct Handles {
                outline: [egui::Pos2; 4],
                close: egui::Pos2,
                resize: Option<egui::Pos2>,
                /// (middle of the top edge, the knob).
                rotate: Option<(egui::Pos2, egui::Pos2)>,
                center: egui::Pos2,
            }
            let handles = |ov: &Overlay| -> Option<Handles> {
                if ov.follows_face() {
                    let r = ov.hit_rect()?;
                    let b = egui::Rect::from_two_pos(n2s(r[0], r[1]), n2s(r[2], r[3]));
                    return Some(Handles { outline: [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom()], close: b.right_top(), resize: None, rotate: None, center: b.center() });
                }
                let pts = ov.corners().map(|q| n2s(q[0], q[1]));
                // By where they are on screen (the preview may be mirrored).
                let pick = |f: fn(egui::Pos2) -> f32| pts.into_iter().max_by(|a, b| f(*a).total_cmp(&f(*b))).unwrap_or(pts[0]);
                let c = ov.center();
                let center = n2s(c[0], c[1]);
                let mid = pts[0] + (pts[1] - pts[0]) * 0.5;
                let knob = mid + (mid - center).normalized() * 26.0;
                Some(Handles { outline: pts, close: pick(|q| q.x - q.y), resize: Some(pick(|q| q.x + q.y)), rotate: Some((mid, knob)), center })
            };
            let sel_handles = self.selected.and_then(|i| fx.overlays.get(i)).and_then(|ov| handles(ov));
            let remove_btn = sel_handles.as_ref().map(|h| h.close);
            // Double-click the rotate knob: back to straight.
            if response.double_clicked() {
                if let (Some(p), Some((_, knob)), Some(ov)) = (response.interact_pointer_pos(), sel_handles.as_ref().and_then(|h| h.rotate), self.selected.and_then(|i| fx.overlays.get_mut(i))) {
                    if p.distance(knob) <= 12.0 {
                        ov.angle = 0.0;
                    }
                }
            }
            let on_remove_btn = |p: egui::Pos2| remove_btn.is_some_and(|c| c.distance(p) <= 12.0);
            let mut removed_now = false;
            if (response.clicked() || response.drag_started()) && !maker_drag && !reward_click && !reward_drag {
                if let (Some(p), Some(i)) = (response.interact_pointer_pos(), self.selected) {
                    if on_remove_btn(p) && i < fx.overlays.len() {
                        fx.overlays.remove(i);
                        self.selected = None;
                        self.drag_mode = None;
                        removed_now = true;
                    }
                }
            }

            // Begin a drag: a corner handle on the selected overlay resizes; a body hit moves.
            if response.drag_started() && !maker_drag && !removed_now && !reward_drag {
                if let Some(p) = response.interact_pointer_pos() {
                    let (u, v) = s2n(p);
                    self.drag_mode = None;
                    // Face-following layers are placed by the face: no move / corner resize
                    // (scroll still scales them).
                    if let (Some(ov), Some(h)) = (self.selected.and_then(|i| fx.overlays.get(i)).filter(|o| !o.follows_face()), sel_handles.as_ref()) {
                        if h.rotate.is_some_and(|(_, knob)| p.distance(knob) <= 12.0) {
                            self.drag_mode = Some(DragMode::Rotate);
                        } else if h.resize.is_some_and(|r| p.distance(r) <= 14.0) {
                            // Resize by the pointer's distance from the center (works rotated).
                            self.grab = (p.distance(h.center).max(1.0), ov.scale);
                            self.drag_mode = Some(DragMode::Resize);
                        }
                    }
                    if self.drag_mode.is_none() {
                        let hit = fx.overlays.iter().enumerate().rev().find(|(_, ov)| {
                            ov.on && ov.hit_rect().is_some_and(|r| u >= r[0] && u <= r[2] && v >= r[1] && v <= r[3])
                        });
                        if let Some((i, ov)) = hit {
                            self.selected = Some(i);
                            if !ov.follows_face() {
                                self.grab = (u - ov.pos[0], v - ov.pos[1]);
                                self.drag_mode = Some(DragMode::Move);
                            } else if ov.pose.is_some() {
                                self.grab = (u, v);
                                self.drag_mode = Some(DragMode::FaceNudge);
                            }
                        } else if fx.warp.is_active() && fx.warp.kind.has_center() && !fx.warp_follow_face {
                            self.drag_mode = Some(DragMode::WarpCenter);
                            fx.warp.cx = u.clamp(0.0, 1.0);
                            fx.warp.cy = v.clamp(0.0, 1.0);
                        }
                    }
                }
            }
            if response.dragged() && !maker_drag && !reward_drag {
                if let (Some(mode), Some(p)) = (self.drag_mode, response.interact_pointer_pos()) {
                    let (u, v) = s2n(p);
                    if mode == DragMode::WarpCenter {
                        fx.warp.cx = u.clamp(0.0, 1.0);
                        fx.warp.cy = v.clamp(0.0, 1.0);
                    } else if mode == DragMode::FaceNudge {
                        if let Some(ov) = self.selected.and_then(|i| fx.overlays.get_mut(i)) {
                            if let Some([_, _, unit, angle]) = ov.pose.filter(|p| p[2] > 1.0) {
                                // Pointer movement in picture pixels → face units (undo the
                                // head tilt), then from the grab point onwards.
                                let (dx, dy) = ((u - self.grab.0) * fw, (v - self.grab.1) * fh);
                                let (sn, cs) = angle.sin_cos();
                                let (fx_, fy_) = ((dx * cs + dy * sn) / unit, (-dx * sn + dy * cs) / unit);
                                ov.nudge = [(ov.nudge[0] + fx_).clamp(-3.0, 3.0), (ov.nudge[1] + fy_).clamp(-3.0, 3.0)];
                                self.grab = (u, v);
                            }
                        }
                    } else if let Some(ov) = self.selected.and_then(|i| fx.overlays.get_mut(i)) {
                        let c = ov.center();
                        match mode {
                            DragMode::Move => ov.pos = [u - self.grab.0, v - self.grab.1],
                            DragMode::Resize => {
                                let d = p.distance(n2s(c[0], c[1]));
                                let want = (self.grab.1 * d / self.grab.0).clamp(0.05, 6.0);
                                // Keep the center where it is.
                                ov.pos = [c[0] - ov.size[0] * want / 2.0, c[1] - ov.size[1] * want / 2.0];
                                ov.scale = want;
                            }
                            DragMode::Rotate => {
                                // In picture pixels (the preview may be mirrored; s2n undoes it).
                                let (dx, dy) = ((u - c[0]) * fw, (v - c[1]) * fh);
                                let mut a = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
                                // Snap to straight / sideways / upside down within 5°.
                                let quarter = std::f32::consts::FRAC_PI_2;
                                let near = (a / quarter).round() * quarter;
                                if (a - near).abs() < 5f32.to_radians() {
                                    a = near;
                                }
                                ov.angle = (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                            }
                            DragMode::WarpCenter | DragMode::FaceNudge | DragMode::Reward => {}
                        }
                    }
                }
            }
            if response.drag_stopped() {
                self.drag_mode = None;
            }
            // A plain click selects the effect under the pointer (topmost), or clears the
            // selection on empty picture.
            if response.clicked() && !removed_now && !reward_click {
                if let Some(p) = response.interact_pointer_pos() {
                    let (u, v) = s2n(p);
                    self.selected = fx.overlays.iter().enumerate().rev().find_map(|(i, ov)| {
                        let hit = ov.on && ov.hit_rect().is_some_and(|r| u >= r[0] && u <= r[2] && v >= r[1] && v <= r[3]);
                        hit.then_some(i)
                    });
                }
            }
            // Delete / Backspace removes the selected effect, Esc deselects — unless a text
            // field (the effect search) has the keyboard.
            if !ui.ctx().wants_keyboard_input() {
                let (del, esc) = ui.input(|i| {
                    (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace), i.key_pressed(egui::Key::Escape))
                });
                if let (true, Some(i)) = (del, self.selected) {
                    if i < fx.overlays.len() {
                        fx.overlays.remove(i);
                    }
                    self.selected = None;
                    self.drag_mode = None;
                }
                if esc {
                    self.selected = None;
                }
            }

            // Selection outline + handles (only in this window, never on the camera picture).
            let sel_handles = self.selected.and_then(|i| fx.overlays.get(i)).and_then(|ov| handles(ov));
            if let Some(h) = sel_handles {
                {
                    let painter = ui.painter_at(rect);
                    let hover = ui.input(|i| i.pointer.hover_pos());
                    painter.add(egui::Shape::closed_line(h.outline.to_vec(), egui::Stroke::new(2.0_f32, theme::accent())));
                    if let Some(b) = h.resize {
                        painter.circle_filled(b, 7.0, theme::accent());
                        painter.circle_stroke(b, 7.0, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
                    }
                    if let Some((mid, knob)) = h.rotate {
                        let hot = hover.is_some_and(|p| p.distance(knob) <= 12.0) || self.drag_mode == Some(DragMode::Rotate);
                        if hot {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        painter.line_segment([mid, knob], egui::Stroke::new(1.5_f32, theme::accent()));
                        painter.circle_filled(knob, 9.0, if hot { theme::accent() } else { egui::Color32::from_rgb(40, 44, 52) });
                        painter.circle_stroke(knob, 9.0, egui::Stroke::new(1.5_f32, theme::accent()));
                        painter.text(knob, egui::Align2::CENTER_CENTER, "↻", egui::FontId::proportional(13.0), egui::Color32::WHITE);
                    }
                    // Remove button, top right (Delete does the same).
                    let c = h.close;
                    let hot = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.distance(c) <= 12.0);
                    painter.circle_filled(c, 10.0, if hot { egui::Color32::from_rgb(230, 70, 70) } else { egui::Color32::from_rgb(190, 50, 50) });
                    painter.circle_stroke(c, 10.0, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
                    let (d, w) = (4.0, egui::Stroke::new(2.0_f32, egui::Color32::WHITE));
                    painter.line_segment([c + egui::vec2(-d, -d), c + egui::vec2(d, d)], w);
                    painter.line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], w);
                }
            }
        });

        // Everything below may block (file dialogs, loading effects): let the capture thread
        // keep feeding the virtual camera meanwhile; re-lock only briefly where needed.
        drop(fx_guard);
        if let Some(s) = pending {
            self.switch_to(s);
        }
        match source_action {
            Some(SourceAction::FullScreen) => self.switch_to(Spec::Screen(screen::primary_screen())),
            Some(SourceAction::LastArea) => {
                if let Some(a) = self.screen_area {
                    self.switch_to(Spec::Screen(a));
                }
            }
            Some(SourceAction::PickArea) if self.area_pick.is_none() => {
                // Get MarkCam out of the way first, so the area under it can be picked.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                self.area_pick = Some((std::time::Instant::now(), None));
            }
            Some(SourceAction::PickVideo) => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Videos", &video::VIDEO_EXTENSIONS)
                    .set_title("Play a video as the picture")
                    .pick_file()
                {
                    self.media_path = Some(p.clone());
                    self.switch_to(Spec::Media(p));
                }
            }
            Some(SourceAction::LinkDialog) => self.link_dialog = Some(self.last_link.clone()),
            Some(SourceAction::IpCamDialog) => self.ipcam_dialog = Some(IpCamForm::default()),
            Some(SourceAction::BackToCamera) => {
                if let Some(idx) = self.last_camera.or(self.cameras.first().map(|c| c.index)) {
                    let spec = self.open_camera(idx);
                    self.switch_to(spec);
                }
            }
            _ => {}
        }
        self.show_link_dialog(ctx);
        self.show_ipcam_dialog(ctx);
        // Helper programs finished downloading: play the waiting link.
        if self.tools_fetch.as_ref().is_some_and(|f| !f.active.load(Ordering::SeqCst)) {
            let f = self.tools_fetch.take();
            if tools::ready() && !f.as_ref().is_some_and(|f| f.failed.load(Ordering::SeqCst)) {
                if let Some(url) = self.pending_link.take() {
                    self.switch_to(Spec::Link(url, self.link_quality));
                }
                if let Some(url) = self.pending_ipcam.take() {
                    self.switch_to(Spec::IpCam(url));
                }
            } else if let Some(f) = f {
                self.load_err = Some(f.status.lock().unwrap().clone());
                self.pending_link = None;
                self.pending_ipcam = None;
            }
        }
        // MarkCam Microphone setup finished: look at the devices again.
        if self.audio_setup.as_ref().is_some_and(|s| !s.active.load(Ordering::SeqCst)) {
            self.audio_setup = None;
            self.cable = audio::cable().map(|_| audio::cable_named());
            self.mics = audio::microphones();
            self.audio_key = None; // restart the engine with the cable
        }
        // The audio engine runs while it has something to do: feeding MarkCam Microphone,
        // or playing a video / link's sound or a class sound. (Never in test runs: it opens the microphone.)
        if std::env::var_os("OVC_TEST").is_none() {
            let media_playing = matches!(self.current, Spec::Link(..) | Spec::Media(_));
            let feed = self.audio_route && self.cable.is_some();
            let key = (feed || media_playing || sounds::busy()).then(|| (feed, self.audio_mic.clone()));
            if key != self.audio_key {
                self.audio_engine = None;
                if let Some((feed, mic)) = &key {
                    self.audio_engine = Some(audio::Engine::start(self.audio_ctl.clone(), mic.clone(), *feed));
                }
                self.audio_key = key;
            }
        }

        // Area picking: open the picker once MarkCam has minimized, then take its answer.
        if let Some((since, rx)) = &mut self.area_pick {
            if rx.is_none() && since.elapsed() >= std::time::Duration::from_millis(400) {
                let (tx, r) = std::sync::mpsc::channel();
                thread::spawn(move || {
                    let _ = tx.send(screen::pick_area());
                });
                *rx = Some(r);
            }
            let answer = rx.as_ref().and_then(|r| r.try_recv().ok());
            if let Some(res) = answer {
                self.area_pick = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                if let Some(a) = res {
                    self.screen_area = Some(a);
                    self.switch_to(Spec::Screen(a));
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        // While the screen is the source, hide MarkCam itself from capture (no endless
        // mirror when the area overlaps this window).
        let want_hidden = matches!(self.current, Spec::Screen(_));
        if want_hidden != self.capture_hidden {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = frame.window_handle() {
                if let RawWindowHandle::Win32(wh) = h.as_raw() {
                    screen::exclude_from_capture(wh.hwnd.get(), want_hidden);
                    self.capture_hidden = want_hidden;
                }
            }
        }
        match cat_action {
            Some(CatAction::Move(item, cat)) => self.lib.move_item(&item, cat.as_deref()),
            Some(CatAction::New(item)) => self.cat_dialog = Some(CatDialog::New { name: String::new(), item }),
            Some(CatAction::Rename(old)) => self.cat_dialog = Some(CatDialog::Rename { name: old.clone(), old }),
            Some(CatAction::Delete(name)) => {
                self.lib.delete_category(&name);
                if self.category.as_deref() == Some(name.as_str()) {
                    self.category = None;
                }
            }
            Some(CatAction::DeleteItem(item)) => {
                // Take it off the picture first (a playing video keeps its file open).
                {
                    let p = item.r.file.clone();
                    use settings::LayerSource as L;
                    let removed = {
                        let mut fx = fx_arc.lock().unwrap();
                        let n = fx.overlays.len();
                        fx.overlays.retain(|o| !matches!(&o.source, Some(L::Image(x) | L::Video(x)) if *x == p));
                        fx.overlays.len() != n
                    };
                    if removed {
                        self.selected = None;
                        // Give a video decoder a moment to let go of the file.
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                }
                if let Err(e) = self.lib.delete_item(&item) {
                    self.load_err = Some(format!("could not delete “{}”: {e} (is it in use as a layer?)", item.name()));
                }
            }
            Some(CatAction::Restore) => self.lib.restore_deleted(),
            None => {}
        }
        self.show_cat_dialog(ctx);
        self.show_about(ctx);
        self.show_update(ctx);
        if add_backgrounds {
            if let Some(picked) = rfd::FileDialog::new()
                .set_title("Add backgrounds (pictures or videos)")
                .add_filter("Pictures and videos", &["jpg", "jpeg", "png", "bmp", "webp", "mp4", "mov", "m4v", "wmv", "avi", "mkv", "webm"])
                .pick_files()
            {
                let dir = vbg::my_backgrounds_dir();
                let _ = std::fs::create_dir_all(&dir);
                let mut last = None;
                for p in picked {
                    if let Some(name) = p.file_name() {
                        let dst = dir.join(name);
                        match std::fs::copy(&p, &dst) {
                            Ok(_) => last = Some(dst),
                            Err(e) => self.load_err = Some(format!("couldn't add {}: {e}", p.display())),
                        }
                    }
                }
                self.bg_files = None;
                // Use the (last) one just added.
                if let Some(p) = last {
                    self.fx.lock().unwrap().vbg.choice = vbg::Choice::File(p);
                }
            }
        }
        if pick_dl_dir {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("Where should downloaded videos be saved?")
                .set_directory(link::downloads_dir())
                .pick_folder()
            {
                link::set_downloads_dir(Some(dir.clone()));
                self.download_dir = Some(dir);
            }
        }
        if do_refresh {
            self.lib = library::Library::start();
            self.category = None;
        }
        // Own images / GIFs: from "+", or files dragged onto the window. They are copied
        // into "My effects" so they stay in the browser, and added to the picture.
        let mut incoming: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if add_image {
            incoming.extend(
                rfd::FileDialog::new()
                    .add_filter("Images, animations and videos", &[&ovc_mcam::IMAGE_EXTENSIONS[..], &video::VIDEO_EXTENSIONS[..]].concat())
                    .set_title("Add your own effects")
                    .pick_files()
                    .unwrap_or_default(),
            );
        }
        for path in incoming {
            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if ovc_mcam::is_image_file(&path) || video::is_video_file(&path) {
                match self.lib.add_my_effect(&path) {
                    Ok(item) => add_items.push(item),
                    Err(e) => self.load_err = Some(format!("could not add {}: {e}", path.display())),
                }
            } else if ext == "markcam" {
                match maker::import(&path).and_then(|img| self.lib.add_my_effect(&img).map_err(Into::into)) {
                    Ok(item) => add_items.push(item),
                    Err(e) => self.load_err = Some(format!("could not import {}: {e}", path.display())),
                }
            } else {
                self.load_err = Some(format!("unsupported file: {}", path.display()));
            }
        }
        if do_import {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("MarkCam effect", &["markcam"])
                .set_title("Import a shared MarkCam effect (.markcam)")
                .pick_file()
            {
                match maker::import(&path).and_then(|img| self.lib.add_my_effect(&img).map_err(Into::into)) {
                    Ok(item) => add_items.push(item),
                    Err(e) => self.load_err = Some(format!("could not import {}: {e}", path.display())),
                }
            }
        }
        // Decode new layers without holding the pipeline, then add them.
        let mut new_layers: Vec<Overlay> = Vec::new();
        for item in add_items {
            // Videos play through Media Foundation, not the image loader.
            if let Some(p) = Some(item.r.file.as_path()).filter(|p| video::is_video_file(p)) {
                match overlay_from_video(p) {
                    Ok(ov) => {
                        self.load_err = None;
                        new_layers.push(ov);
                    }
                    Err(e) => self.load_err = Some(format!("{}: {e}", p.display())),
                }
                continue;
            }
            match ovc_mcam::load_effect_ref(&item.r) {
                Ok(e) if matches!(e.kind, ovc_mcam::Kind::FaceMask) && self.face_models.is_none() => {
                    self.load_err = Some("face masks need the face models — see Setup".into());
                }
                Ok(mut e) => {
                    self.load_err = None;
                    nametag::write(&item.r.file, &mut e.frames);
                    let mut ov = overlay_from_effect(e);
                    ov.source = Some(layer_source(&item.r));
                    ov.thumb_key = Some(item.key.clone());
                    new_layers.push(ov);
                }
                Err(e) => self.load_err = Some(format!("load failed: {e}")),
            }
        }
        let word = self.load_word();
        self.load_hidden();
        let mut fx_guard = fx_arc.lock().unwrap();
        let fx: &mut Fx = &mut fx_guard;
        if let Some(card) = word {
            self.show_word(fx, card);
        }
        for mut ov in new_layers {
            // Taken off before: back where it was. (One more of the same starts in the middle.)
            if let Some(k) = ov.thumb_key.as_deref().filter(|k| !fx.overlays.iter().any(|o| o.thumb_key.as_deref() == Some(k))) {
                if let Some(p) = self.placed.remove(k) {
                    p.put(&mut ov);
                }
            }
            fx.overlays.push(ov);
            self.selected = Some(fx.overlays.len() - 1);
        }
        // Effect Maker window.
        if open_maker && self.maker.is_none() {
            self.maker = Some(maker::Maker::new());
            self.selected = None;
        }
        let mut close_maker = false;
        if let Some(m) = &mut self.maker {
            for ev in m.ui(ctx) {
                match ev {
                    maker::MakerEvent::Preview(r) => {
                        let pose = fx.maker_preview.as_ref().and_then(|o| o.pose);
                        fx.maker_preview = r.map(|r| {
                            let mut ov = Overlay::new("Effect Maker".into(), r.frames, true, [0.0, 0.0], [1.0, 1.0]);
                            ov.anchor = Some((r.center, r.size));
                            ov.pose = pose;
                            ov
                        });
                    }
                    maker::MakerEvent::Saved(img) => {
                        self.thumbs.forget(&img.to_string_lossy());
                        if let Err(e) = self.lib.add_my_effect(&img) {
                            self.load_err = Some(format!("saved, but couldn't list it: {e}"));
                        }
                    }
                    maker::MakerEvent::Closed => close_maker = true,
                }
            }
        }
        if close_maker {
            self.maker = None;
            fx.maker_preview = None;
        }
        if let Some(uninstall) = vcam_action {
            // Let go of the device so the driver can be reloaded; output restarts afterwards.
            fx.vcam.paused = true;
            fx.vcam.stop();
            fx.vcam.err = None;
            match vcam::install(uninstall) {
                Ok(busy) => self.vcam_installing = Some(busy),
                Err(e) => fx.vcam.err = Some(e),
            }
        }
        if self.vcam_installing.as_ref().is_some_and(|b| !b.load(Ordering::SeqCst)) {
            self.vcam_installing = None;
            fx.vcam.paused = false;
            self.vcam_state = vcam::install_state();
        }
        if want_download && self.download.is_none() {
            self.download = Some(Download::start());
        }
        // When a download finishes, pick up the freshly available models.
        if let Some(d) = &self.download {
            if !d.active.load(Ordering::SeqCst) {
                self.face_models = find_models();
                if self.face_models.is_some() {
                    self.download = None;
                }
            }
        }
        // Spin up / signal the face tracker based on whether any face mask is active.
        let want_face = fx.overlays.iter().filter(|o| o.on).chain(&fx.card).any(|o| o.follows_face())
            || fx.maker_preview.is_some()
            || (fx.warp.is_active() && fx.warp.kind.has_center() && fx.warp_follow_face && self.face_models.is_some());
        if want_face && self.tracker.is_none() {
            if self.face_models.is_none() {
                self.face_models = find_models();
            }
            if let Some(dir) = self.face_models.clone() {
                self.tracker = Some(FaceWorker::start(&dir, self.cap.latest.clone()));
            }
        }
        if let Some(t) = &self.tracker {
            // A frozen picture keeps its masks where they were: no tracking needed.
            // A clip goes out without stickers: no tracking either.
            t.want.store(want_face && !self.frozen && !fx.clip, Ordering::SeqCst);
        }
        // Person segmentation, while a virtual background is chosen (shut down 3 s after).
        let want_bg = fx.vbg.needs_matte();
        if want_bg && self.seg.is_none() {
            // (Linux: no DirectML — the models run on the CPU; a desktop one gets the bigger plan.)
            let integrated = fx.gpu.adapter_info.to_string().contains("IntegratedGpu");
            let w = vbg::SegWorker::start(self.cap.latest.clone(), fx.vbg.quality, integrated);
            fx.vbg.matte_src = Some(w.matte.clone());
            self.seg = Some(w);
        }
        if let Some(sw) = &self.seg {
            sw.want.store(want_bg && !self.frozen && !fx.clip, Ordering::SeqCst);
            sw.quality.store(fx.vbg.quality, Ordering::SeqCst);
            fx.vbg.wait_for_matte = sw.fast.load(Ordering::SeqCst);
        }
        if want_bg {
            self.seg_idle_since = None;
        } else if self.seg.is_some() {
            let since = *self.seg_idle_since.get_or_insert_with(std::time::Instant::now);
            if since.elapsed() >= std::time::Duration::from_secs(3) {
                self.seg = None;
                fx.vbg.matte_src = None;
                self.seg_idle_since = None;
            }
        }
        if let Some(t) = &self.tracker {
            if let Some(e) = t.err.lock().unwrap().clone() {
                self.load_err = Some(format!("face tracking: {e}"));
            }
        }
        // Fully shut the tracker down (thread + ONNX models freed) once no face mask has
        // been active for a few seconds; it is restarted on demand when one is enabled.
        if want_face {
            self.face_idle_since = None;
        } else if self.tracker.is_some() {
            let since = *self.face_idle_since.get_or_insert_with(std::time::Instant::now);
            // Kept a while (idle it costs nothing but memory): switching between face effects
            // must not reload the models each time.
            if since.elapsed() >= std::time::Duration::from_secs(120) {
                self.tracker = None;
                self.face_idle_since = None;
            }
        }
        self.autosave(fx, false);
        self.test_screenshot(ctx, fx);

        // New frames wake the UI from the capture thread; this is only a slow fallback for
        // status changes (download progress, camera errors) while no frames are flowing.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// The preview texture at roughly the size it is shown (`shown`, physical px): an integer
/// k×k box-filter downscale when the frame is at least twice as large. Saves both the
/// per-frame image copy and the texture upload (1080p shown at ~550 px wide → k = 3).
/// "1:05:09" / "3:07".
/// Where donations go (PayPal) and who made MarkCam.
const AUTHOR: &str = "Marko Stevanović";
const DONATE_EMAIL: &str = "alertpay91@gmail.com";
/// Where the source code is published (GPL-3.0). Empty: the copy installed with MarkCam.
const SOURCE_URL: &str = "https://github.com/alertpay91/MarkCam";
const RELEASES_URL: &str = "https://github.com/alertpay91/MarkCam/releases/latest";

/// PayPal's "Donate" button doesn't work for Serbia ("Donations aren't supported in this
/// organization's country"); a plain payment ("Buy Now") link does.
fn coffee_url(eur: u32) -> String {
    format!("https://www.paypal.com/cgi-bin/webscr?cmd=_xclick&business=alertpay91%40gmail.com&item_name=Coffee%20for%20MarkCam&amount={eur}.00&currency_code=EUR&no_shipping=1")
}

impl Studio {
    /// About / support window: author, the AI credit, a PayPal "buy me a coffee" button and
    /// the third-party credits that their licenses ask for.
    fn show_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        egui::Window::new("About MarkCam")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme::logo(ui);
                    ui.label(egui::RichText::new(format!("MarkCam {}", env!("CARGO_PKG_VERSION"))).strong().size(20.0));
                });
                ui.add_space(4.0);
                ui.label(format!("Made by {AUTHOR}, a teacher, for teachers who teach online — free to use."));
                ui.label(
                    egui::RichText::new("Built together with Claude, an AI assistant made by Anthropic.")
                        .color(theme::text_dim()),
                );
                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    ui.label(egui::RichText::new("☕  Buy me a coffee").strong().size(16.0));
                    ui.label("If MarkCam makes your lessons more fun, a small donation helps me keep improving it. Thank you!");
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for (eur, cups) in [(3u32, "☕"), (5, "☕☕"), (10, "☕☕☕")] {
                            let b = egui::Button::new(egui::RichText::new(format!("{cups}  {eur} €")).strong().color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(0, 112, 186)).min_size(egui::vec2(0.0, 34.0));
                            if ui.add(b).on_hover_text("Opens PayPal in your browser").clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(coffee_url(eur)));
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("PayPal: {DONATE_EMAIL}")).color(theme::text_dim()));
                        if ui.small_button("Copy").on_hover_text("Copy the PayPal address").clicked() {
                            ui.ctx().copy_text(DONATE_EMAIL.into());
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Free software (GNU GPL v3): you may use, share and change it.").small());
                    if ui.small_button("Source code").clicked() {
                        if SOURCE_URL.is_empty() {
                            let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("source"))).filter(|d| d.is_dir());
                            match dir {
                                Some(d) => {
                                    open_folder(&d);
                                }
                                None => self.load_err = Some("the source code is not installed with this copy".into()),
                            }
                        } else {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(SOURCE_URL));
                        }
                    }
                });
                egui::CollapsingHeader::new("Credits and licenses").show(ui, |ui| {
                    let line = |ui: &mut egui::Ui, t: &str| {
                        ui.label(egui::RichText::new(t).small());
                    };
                    line(ui, "Emoji art: Noto Animated Emoji © Google (CC BY 4.0, resized and re-encoded); Fluent Emoji 3D © Microsoft (MIT).");
                    line(ui, "Fonts: Lilita One and Poppins (SIL Open Font License), Luckiest Guy (Apache 2.0).");
                    line(ui, "MarkCam Microphone uses VB-CABLE by VB-Audio Software — donationware; if you find it useful, support it at www.vb-cable.com.");
                    line(ui, "Virtual background: Robust Video Matting (GPL-3.0), MediaPipe Selfie Segmentation © Google (Apache 2.0), MODNet (Apache 2.0), ONNX Runtime (MIT), DirectML (Microsoft).");
                    line(ui, "Face tracking: MediaPipe Face Mesh © Google (Apache 2.0), Ultra-Light face detector (MIT).");
                    line(ui, "Studio voice: RNNoise © Xiph.Org / Mozilla (BSD 3-Clause, via the nnnoiseless Rust port); DeepFilterNet © Hendrik Schröter (MIT / Apache 2.0).");
                    line(ui, "Video links and downloads: yt-dlp (Unlicense) and FFmpeg (GPL). Only download videos you are allowed to use.");
                    line(ui, "Full license texts are in the \"licenses\" folder next to MarkCam.exe.");
                    ui.add_space(4.0);
                    line(ui, "MarkCam is an independent project, not affiliated with or endorsed by Anthropic, VB-Audio, Microsoft or Google. Their names belong to their owners.");
                });
            });
        if !open {
            self.about_open = false;
        }
    }
}
impl Studio {
    /// The "new MarkCam" window: what's new, then download and install — only when the
    /// user clicks, and never while ClassIn shows the camera (installing restarts it).
    fn show_update(&mut self, ctx: &egui::Context) {
        if !self.update_open {
            return;
        }
        let Some(r) = selfupdate::latest() else {
            self.update_open = false;
            return;
        };
        let stage = selfupdate::stage();
        if matches!(stage, selfupdate::Stage::Downloading { .. } | selfupdate::Stage::Verifying) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let mut open = true;
        let mut install: Option<PathBuf> = None;
        egui::Window::new("New MarkCam")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme::logo(ui);
                    ui.label(egui::RichText::new(format!("MarkCam {} is out", r.version)).strong().size(20.0));
                });
                ui.label(egui::RichText::new(format!("You have {}.", selfupdate::current_version())).color(theme::text_dim()));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (line, heading) in selfupdate::note_lines(&r.notes) {
                        if heading {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(line).strong());
                        } else {
                            ui.label(line);
                        }
                    }
                });
                ui.add_space(8.0);
                if !selfupdate::can_install(&r) {
                    if ui.add(egui::Button::new(egui::RichText::new("Open the download page").color(egui::Color32::WHITE)).fill(theme::accent())).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(RELEASES_URL));
                    }
                    ui.label(egui::RichText::new("Install it after your class: installing restarts the camera.").color(theme::text_dim()));
                    return;
                }
                let size_mb = r.asset.as_ref().map_or(0, |a| a.size / 1_000_000);
                match &stage {
                    selfupdate::Stage::Idle => {
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::Button::new(egui::RichText::new("Download and install").strong().color(egui::Color32::WHITE)).fill(theme::accent()).min_size(egui::vec2(0.0, 32.0)))
                                .on_hover_text(format!("Downloads {size_mb} MB in the background; you can keep using MarkCam"))
                                .clicked()
                            {
                                self.update_err = None;
                                selfupdate::start_download();
                            }
                            if ui.button("Later").clicked() {
                                self.update_open = false;
                            }
                        });
                        ui.label(egui::RichText::new(format!("{size_mb} MB. MarkCam asks again before it installs.")).color(theme::text_dim()));
                    }
                    selfupdate::Stage::Downloading { got, total } => {
                        let f = if *total > 0 { *got as f32 / *total as f32 } else { 0.0 };
                        ui.add(egui::ProgressBar::new(f).text(format!("Downloading… {} / {} MB", got / 1_000_000, total / 1_000_000)));
                        ui.label(egui::RichText::new("You can close this window and keep working.").color(theme::text_dim()));
                    }
                    selfupdate::Stage::Verifying => {
                        ui.add(egui::ProgressBar::new(1.0).text("Checking the download…"));
                    }
                    selfupdate::Stage::Ready(path) => {
                        if self.vcam_live {
                            ui.label(egui::RichText::new("● ClassIn (or another app) is showing the MarkCam camera now.").color(theme::warn()));
                            ui.label("Install after your class: installing closes MarkCam for about a minute.");
                            ui.add_enabled(false, egui::Button::new("Install now"));
                        } else {
                            ui.label("Downloaded and checked. Windows asks for permission, then MarkCam closes while it installs (about a minute) and opens again by itself.");
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(egui::Button::new(egui::RichText::new("Install now").strong().color(egui::Color32::WHITE)).fill(theme::accent()).min_size(egui::vec2(0.0, 32.0)))
                                    .clicked()
                                {
                                    install = Some(path.clone());
                                }
                                if ui.button("Later").clicked() {
                                    self.update_open = false;
                                }
                            });
                        }
                    }
                    selfupdate::Stage::Failed(e) => {
                        ui.label(egui::RichText::new(format!("The download did not finish: {e}")).color(theme::warn()));
                        ui.horizontal(|ui| {
                            if ui.button("Try again").clicked() {
                                selfupdate::reset();
                                selfupdate::start_download();
                            }
                            if ui.button("Open the download page").clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(RELEASES_URL));
                            }
                        });
                    }
                }
                if let Some(e) = &self.update_err {
                    ui.label(egui::RichText::new(e).color(theme::warn()));
                }
            });
        if !open {
            self.update_open = false;
        }
        if let Some(path) = install {
            match selfupdate::run_installer(&path) {
                // The installer opens MarkCam again when it is done.
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.update_err = Some(e),
            }
        }
    }
}
// ── Name banners ───────────────────────────────────────────────────────────────────────
impl Studio {
    /// Where the user writes their name for the effects "With your name".
    fn name_field(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Your name");
            let r = ui.add(egui::TextEdit::singleline(&mut self.my_name).hint_text("Teacher Anna").desired_width(ui.available_width()).char_limit(40));
            if r.changed() {
                self.name_typed = Some(std::time::Instant::now());
            }
        });
        ui.label(egui::RichText::new("It is written on all of these. Type it the way your students call you.").small().color(theme::text_dim()));
    }

    /// Half a second after the last key: write the new name on what shows it.
    fn name_tick(&mut self, fx: &mut Fx, ctx: &egui::Context) {
        let Some(t) = self.name_typed else { return };
        let wait = std::time::Duration::from_millis(500);
        if t.elapsed() < wait {
            ctx.request_repaint_after(wait - t.elapsed());
            return;
        }
        self.name_typed = None;
        nametag::set(&self.my_name);
        self.thumbs.forget_named();
        fx.vbg.reload_named();
        for ov in &mut fx.overlays {
            let Some(settings::LayerSource::Image(p)) = &ov.source else { continue };
            if !nametag::has(p) {
                continue;
            }
            if let Ok(new) = overlay_from_file(p) {
                ov.frames = new.frames;
                ov.cur = 0;
                ov.cache_key = (usize::MAX, 0, 0);
                ov.scaled_size = (0, 0);
            }
        }
        fx.dirty = true;
    }

    /// Show the selected banner, or hide the one on the picture.
    fn toggle_banner(&mut self, fx: &mut Fx, ctx: &egui::Context) {
        if self.banner_pending {
            self.banner_pending = false;
            return;
        }
        match &mut fx.banner {
            Some(b) if !b.is_leaving() => b.hide(),
            _ => {
                self.banner_pending = true;
                self.banner_wait = std::time::Instant::now();
                self.banner_tick(fx, ctx);
            }
        }
    }

    /// A banner waiting for its icon to download: show it once ready (or without the icon
    /// after a few seconds).
    fn banner_tick(&mut self, fx: &mut Fx, ctx: &egui::Context) {
        if !self.banner_pending {
            return;
        }
        let Some(def) = self.banners.get(self.banner_sel).cloned() else {
            self.banner_pending = false;
            return;
        };
        let icon = if def.icon.is_empty() { None } else { banner::icon_image(&def.icon, &self.fetch, ctx) };
        if icon.is_some() || def.icon.is_empty() || self.banner_wait.elapsed() > std::time::Duration::from_secs(5) {
            fx.banner = Some(banner::Live::new(def, icon));
            self.banner_pending = false;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// Small rendering of a banner (style picker / list), cached by its look.
    fn banner_thumb(&mut self, ctx: &egui::Context, def: &banner::BannerDef) -> Option<egui::TextureHandle> {
        let icon = if def.icon.is_empty() { None } else { banner::icon_image(&def.icon, &self.fetch, ctx) };
        let key = format!("{}|{}|{:?}|{}|{}|{}", def.title, def.subtitle, def.style, def.color, def.icon, icon.is_some());
        if let Some(t) = self.banner_previews.get(&key) {
            return t.clone();
        }
        let mut d = def.clone();
        d.size = 0.3;
        let tex = banner::preview(&d, 140, icon.as_ref()).map(|(rgba, w, h)| {
            ctx.load_texture(format!("banner:{key}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba), egui::TextureOptions::LINEAR)
        });
        if self.banner_previews.len() > 64 {
            self.banner_previews.clear();
        }
        self.banner_previews.insert(key, tex.clone());
        tex
    }

    fn banner_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, fx: &mut Fx) {
        ui.horizontal(|ui| {
            if ui.small_button("‹ Effects").clicked() {
                self.tab = Tab::Effects;
            }
            ui.label(egui::RichText::new("Name banner").strong().size(16.0));
        });
        ui.label(egui::RichText::new("Your name (or anything) at the bottom of the picture — slides in, shines, slides out. Key N or the 🏷 Name button shows / hides it.").small().color(theme::text_dim()));
        ui.add_space(4.0);
        let shown = fx.banner.as_ref().is_some_and(|b| !b.is_leaving()) || self.banner_pending;
        let label = if shown { "⏹  Hide banner" } else { "▶  Show banner" };
        if ui
            .add_sized([ui.available_width(), 40.0], egui::Button::new(egui::RichText::new(label).strong().size(16.0)).fill(if shown { theme::warn().gamma_multiply(0.6) } else { theme::accent_dim() }))
            .clicked()
        {
            self.toggle_banner(fx, ctx);
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Saved banners.
            theme::section(ui, "My banners");
            let mut pick = None;
            let mut remove = None;
            theme::card(ui, |ui| {
                for i in 0..self.banners.len() {
                    let def = self.banners[i].clone();
                    ui.horizontal(|ui| {
                        let sel = i == self.banner_sel;
                        let r = ui.selectable_label(sel, if def.title.trim().is_empty() { "(no text)".to_string() } else { def.title.clone() });
                        if r.clicked() {
                            pick = Some(i);
                        }
                        if !def.subtitle.is_empty() {
                            ui.label(egui::RichText::new(&def.subtitle).small().color(theme::text_dim()));
                        }
                        if self.banners.len() > 1 {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("🗑").on_hover_text("Delete this banner").clicked() {
                                    remove = Some(i);
                                }
                            });
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if ui.button("➕ New banner").clicked() {
                        let mut d = self.banners.get(self.banner_sel).cloned().unwrap_or_default();
                        d.title = "Welcome to class!".into();
                        d.subtitle = "欢迎来上课！".into();
                        self.banners.push(d);
                        pick = Some(self.banners.len() - 1);
                    }
                    if ui.button("📋 Copy").clicked() {
                        let d = self.banners[self.banner_sel].clone();
                        self.banners.push(d);
                        pick = Some(self.banners.len() - 1);
                    }
                });
            });
            if let Some(i) = remove {
                self.banners.remove(i);
                self.banner_sel = self.banner_sel.min(self.banners.len() - 1);
            }
            if let Some(i) = pick {
                self.banner_sel = i;
                // Switching while one is shown: show the new one.
                if let Some(b) = &mut fx.banner {
                    if !b.is_leaving() {
                        fx.banner = None;
                        self.banner_pending = true;
                        self.banner_wait = std::time::Instant::now();
                    }
                }
            }

            // The selected banner.
            let i = self.banner_sel.min(self.banners.len().saturating_sub(1));
            let mut d = self.banners[i].clone();
            theme::section(ui, "Text");
            theme::card(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut d.title).hint_text("Your name, e.g. Teacher Mark").desired_width(f32::INFINITY).font(egui::FontId::proportional(17.0)));
                ui.add(egui::TextEdit::singleline(&mut d.subtitle).hint_text("Second line (optional), e.g. English teacher · 英语老师").desired_width(f32::INFINITY));
                ui.label(egui::RichText::new("Any text works, also Chinese. Leave the second line empty for a one-line banner.").small().color(theme::text_dim()));
            });
            theme::section(ui, "Style");
            theme::card(ui, |ui| {
                let w = (ui.available_width() - 8.0) / 2.0;
                for row in banner::Style::ALL.chunks(2) {
                    ui.horizontal(|ui| {
                        for &st in row {
                            let mut look = d.clone();
                            look.style = st;
                            let tex = self.banner_thumb(ctx, &look);
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, w * 0.42), egui::Sense::click());
                            let p = ui.painter();
                            p.rect_filled(rect, 8.0, egui::Color32::from_rgb(70, 82, 100));
                            if let Some(t) = tex {
                                let s = t.size_vec2();
                                let k = ((rect.width() - 8.0) / s.x).min((rect.height() - 18.0) / s.y);
                                let r = egui::Rect::from_center_size(rect.center() - egui::vec2(0.0, 6.0), s * k);
                                p.image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                            }
                            p.text(rect.center_bottom() - egui::vec2(0.0, 8.0), egui::Align2::CENTER_CENTER, st.name(), egui::FontId::proportional(11.5), theme::text());
                            if d.style == st {
                                p.rect_stroke(rect, 8.0, egui::Stroke::new(2.5_f32, theme::accent()));
                            }
                            if resp.clicked() {
                                d.style = st;
                            }
                        }
                    });
                }
            });
            theme::section(ui, "Color, icon, place");
            theme::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (k, (name, light, dark)) in banner::COLORS.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
                        let p = ui.painter();
                        p.circle_filled(rect.center(), 13.0, egui::Color32::from_rgb(dark[0], dark[1], dark[2]));
                        p.circle_filled(rect.center() - egui::vec2(3.0, 3.0), 8.0, egui::Color32::from_rgb(light[0], light[1], light[2]));
                        if d.color == k {
                            p.circle_stroke(rect.center(), 15.0, egui::Stroke::new(2.0_f32, egui::Color32::WHITE));
                        }
                        if resp.on_hover_text(*name).clicked() {
                            d.color = k;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                    if ui.add(egui::Button::new("none").selected(d.icon.is_empty()).min_size(egui::vec2(36.0, 36.0))).clicked() {
                        d.icon.clear();
                    }
                    for key in banner::ICONS {
                        let Some(e) = maker::find_emoji(key) else { continue };
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::click());
                        if d.icon == key {
                            ui.painter().rect_filled(rect, 6.0, theme::accent_dim());
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 6.0, theme::card_hover());
                        }
                        if let Some(img) = banner::icon_image(key, &self.fetch, ctx) {
                            let tex = self.banner_previews.entry(format!("icon:{key}")).or_insert_with(|| {
                                let im = image::RgbaImage::from_raw(img.1, img.2, img.0).map(|i| image::DynamicImage::ImageRgba8(i).thumbnail(48, 48).to_rgba8());
                                im.map(|i| ctx.load_texture(format!("bicon:{key}"), egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR))
                            });
                            if let Some(t) = tex {
                                egui::Image::new(egui::load::SizedTexture::new(t.id(), egui::vec2(28.0, 28.0))).paint_at(ui, rect.shrink(4.0));
                            }
                        }
                        if resp.on_hover_text(&e.name).clicked() {
                            d.icon = key.to_string();
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Place");
                    ui.selectable_value(&mut d.place, banner::Place::Left, "Left");
                    ui.selectable_value(&mut d.place, banner::Place::Center, "Center");
                    ui.selectable_value(&mut d.place, banner::Place::Right, "Right");
                });
                ui.add(egui::Slider::new(&mut d.size, 0.1..=0.3).text("Size").show_value(false));
                ui.horizontal(|ui| {
                    ui.label("Stays");
                    for (v, l) in [(0u32, "until hidden"), (5, "5 s"), (10, "10 s"), (20, "20 s")] {
                        ui.selectable_value(&mut d.stay, v, l);
                    }
                });
            });
            ui.label(egui::RichText::new("Fonts: Lilita One, Poppins (SIL OFL), Luckiest Guy (Apache 2.0).").small().color(theme::text_dim()));
            // Edited while on the picture: redraw it with the change (no new slide-in).
            if d != self.banners[i] {
                self.banners[i] = d.clone();
                if let Some(b) = &mut fx.banner {
                    if !b.is_leaving() {
                        let icon = if d.icon.is_empty() { None } else { banner::icon_image(&d.icon, &self.fetch, ctx) };
                        b.update(d, icon);
                    }
                }
            }
        });
    }
}
fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Play/pause, −10 s / +10 s and a scrub slider for the playing link / video. `scrub` holds
/// the slider position while it is being dragged (the jump happens on release).
fn transport_bar(ui: &mut egui::Ui, pb: &link::Playback, scrub: &mut Option<f64>) {
    ui.horizontal_centered(|ui| {
        let at_end = pb.duration.is_some_and(|d| pb.pos >= d - 1.0);
        let label = if pb.paused { "▶" } else { "⏸" };
        let play = ui
            .add(egui::Button::new(egui::RichText::new(label).size(16.0).color(egui::Color32::WHITE)).fill(theme::accent()).min_size(egui::vec2(38.0, 28.0)))
            .on_hover_text(if pb.paused { "Play (Space)" } else { "Pause (Space)" });
        let space = !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Space));
        if play.clicked() || space {
            if pb.paused && at_end {
                link::seek(0.0); // finished: play again from the start
            }
            link::set_paused(!pb.paused);
        }
        let Some(dur) = pb.duration.filter(|d| *d > 0.5) else {
            ui.label(egui::RichText::new("● LIVE").color(theme::live()).strong());
            if pb.buffering {
                spinner(ui);
            }
            return;
        };
        if ui.button("⟲ 10").on_hover_text("Back 10 seconds").clicked() {
            link::seek((pb.pos - 10.0).max(0.0));
        }
        if ui.button("10 ⟳").on_hover_text("Forward 10 seconds").clicked() {
            link::seek((pb.pos + 10.0).min(dur - 1.0));
        }
        let shown = scrub.unwrap_or(pb.pos);
        ui.label(egui::RichText::new(clock(shown)).monospace());
        let right = 60.0;
        let mut v = shown;
        ui.spacing_mut().slider_width = (ui.available_width() - right).max(60.0);
        let r = ui.add(egui::Slider::new(&mut v, 0.0..=dur).show_value(false).trailing_fill(true));
        if r.dragged() || r.changed() {
            *scrub = Some(v);
        }
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            link::seek(v);
            *scrub = None;
        }
        ui.label(egui::RichText::new(clock(dur)).monospace().color(theme::text_dim()));
        if pb.buffering && !pb.paused {
            spinner(ui);
        }
    });
}

/// With `mirror`, the image is flipped left↔right here (flipping the UVs instead paints a
/// white box with egui's rounded images).
fn preview_image(rgba: &[u8], w: u32, h: u32, shown: (f32, f32), mirror: bool) -> egui::ColorImage {
    let mut img = preview_image_unflipped(rgba, w, h, shown);
    if mirror {
        let ow = img.size[0];
        for row in img.pixels.chunks_exact_mut(ow.max(1)) {
            row.reverse();
        }
    }
    img
}

fn preview_image_unflipped(rgba: &[u8], w: u32, h: u32, shown: (f32, f32)) -> egui::ColorImage {
    let (w, h) = (w as usize, h as usize);
    let k = if shown.0 >= 1.0 && shown.1 >= 1.0 {
        ((w as f32 / shown.0).min(h as f32 / shown.1).floor() as usize).clamp(1, 4)
    } else {
        1
    };
    if k == 1 || rgba.len() < w * h * 4 {
        // Camera frames are opaque, so premultiplied == unmultiplied: a plain copy.
        return egui::ColorImage::from_rgba_premultiplied([w, h], rgba);
    }
    // Average a 2x2 block at each k-th pixel: 4 reads per output pixel instead of k², which
    // keeps this well under a millisecond; plenty for an on-screen preview.
    let (ow, oh) = (w / k, h / k);
    let mut pixels = Vec::with_capacity(ow * oh);
    for oy in 0..oh {
        let r0 = &rgba[oy * k * w * 4..(oy * k + 1) * w * 4];
        let r1 = &rgba[(oy * k + 1) * w * 4..(oy * k + 2) * w * 4];
        pixels.extend((0..ow).map(|ox| {
            let i = ox * k * 4;
            let avg = |c: usize| ((r0[i + c] as u16 + r0[i + 4 + c] as u16 + r1[i + c] as u16 + r1[i + 4 + c] as u16) / 4) as u8;
            egui::Color32::from_rgb(avg(0), avg(1), avg(2))
        }));
    }
    egui::ColorImage { size: [ow, oh], pixels }
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt().with_max_level(tracing::Level::WARN).init();
    crashlog::install();
    // Linux: the data folder the code finds through %APPDATA% (~/.config/MarkCam).
    #[cfg(not(windows))]
    if std::env::var_os("APPDATA").is_none() {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
        if let Some(c) = config {
            std::env::set_var("APPDATA", c);
        }
    }
    // Formerly "OpenVCam": carry its settings / My Effects / models over (once).
    settings::migrate_old_dir();
    // The elevated half of the MarkCam Microphone setup (no window).
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--setup-audio" || a == "--rename-audio") {
        let dir = args.get(i + 1).map(PathBuf::from).unwrap_or_default();
        audio::elevated_setup(&dir, args[i] == "--setup-audio");
        return Ok(());
    }
    // One MarkCam at a time (a second launch, e.g. the shortcut while the autostarted one
    // runs, brings the running one to the front). Test runs are separate instances.
    if std::env::var_os("OVC_TEST").is_none() && std::env::var_os("OVC_SETTINGS").is_none() && !autostart::first_instance() {
        return Ok(());
    }
    // Installed with bundled effects: give a fresh user their "My effects" and categories.
    library::seed_from_bundle();
    // Upkeep in the background, also while MarkCam runs for days: yt-dlp weekly and deno
    // monthly (links keep working when YouTube changes), and a daily look for a newer MarkCam.
    if std::env::var_os("OVC_TEST").is_none() {
        let _ = thread::Builder::new().name("markcam-upkeep".into()).spawn(|| loop {
            tools::update_ytdlp(false);
            tools::update_deno();
            selfupdate::check();
            thread::sleep(std::time::Duration::from_secs(6 * 3600));
        });
    }
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([1240.0, 760.0]).with_min_inner_size([900.0, 560.0]);
    // Linux: the window's icon and the id that ties it to markcam.desktop (taskbar, dock).
    #[cfg(not(windows))]
    {
        viewport = viewport.with_app_id("markcam");
        if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/markcam.png")) {
            viewport = viewport.with_icon(icon);
        }
    }
    // Testing aid: OVC_WINDOW_POS=x,y places the window (e.g. off-screen for screenshots).
    if let Some((x, y)) = std::env::var("OVC_WINDOW_POS").ok().and_then(|s| {
        let (x, y) = s.split_once(',')?;
        Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
    }) {
        viewport = viewport.with_position([x, y]);
    }
    // Testing aid: OVC_WINDOW_SIZE=w,h (e.g. a short window for layout checks).
    if let Some((w, h)) = std::env::var("OVC_WINDOW_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once(',')?;
        Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?))
    }) {
        viewport = viewport.with_inner_size([w, h]);
    }
    crashlog::picture_thread();
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "MarkCam",
        options,
        Box::new(|cc| Ok(Box::new(Studio::new(cc.egui_ctx.clone()).expect("init MarkCam")))),
    )
}

/// Linux: log out / shut down sends SIGTERM (SIGINT from a terminal, SIGHUP when it
/// closes). Close the window the normal way; if the UI thread doesn't get to it (it can
/// wait in the Wayland / EGL present while the window isn't shown) leave anyway after a
/// moment, instead of being killed (SIGABRT) by the session. Settings are already on disk
/// (saved twice a second).
#[cfg(target_os = "linux")]
fn quit_on_signal(ctx: egui::Context) {
    use std::sync::atomic::{AtomicI32, Ordering};
    static PIPE_W: AtomicI32 = AtomicI32::new(-1);
    extern "C" fn on_signal(_: libc::c_int) {
        // Async-signal-safe: one byte into the pipe.
        let fd = PIPE_W.load(Ordering::Relaxed);
        if fd >= 0 {
            unsafe { libc::write(fd, b"q".as_ptr() as *const libc::c_void, 1) };
        }
    }
    let mut fds = [0 as libc::c_int; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return;
    }
    PIPE_W.store(fds[1], Ordering::Relaxed);
    let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(sig, handler);
        }
    }
    let read_fd = fds[0];
    let _ = thread::Builder::new().name("markcam-quit".into()).spawn(move || {
        let mut b = [0u8; 1];
        if unsafe { libc::read(read_fd, b.as_mut_ptr() as *mut libc::c_void, 1) } == 1 {
            tracing::info!("asked to quit by the system");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint();
            thread::sleep(std::time::Duration::from_millis(1500));
            std::process::exit(0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fast blend gives the same picture as the plain formula, also hanging over the edges.
    #[test]
    fn blend_over_matches_the_formula() {
        let (w, h, tw, th) = (40i32, 30i32, 32i32, 24i32);
        let mut seed = 7u32;
        let mut noise = |n: i32| -> Vec<u8> {
            (0..n * 4)
                .map(|i| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let v = (seed >> 24) as u8;
                    // Plenty of fully clear and fully solid pixels.
                    if i % 4 == 3 && v % 3 == 0 { 0 } else if i % 4 == 3 && v % 3 == 1 { 255 } else { v }
                })
                .collect()
        };
        let (frame, top) = (noise(w * h), noise(tw * th));
        for at in [(0, 0), (4, 3), (-10, -8), (25, 20), (-32, 0), (40, 0), (0, -50), (60, 60)] {
            for op in [1.0f32, 0.5, 0.0] {
                let mut got = frame.clone();
                blend_over(&mut got, w as u32, h as u32, &top, tw as u32, th as u32, at, op);
                for y in 0..h {
                    for x in 0..w {
                        let (sx, sy) = (x - at.0, y - at.1);
                        let on = (0..tw).contains(&sx) && (0..th).contains(&sy);
                        for c in 0..4 {
                            let i = ((y * w + x) * 4 + c) as usize;
                            let s = |c: i32| top[((sy * tw + sx) * 4 + c) as usize] as f32;
                            let want = if on && c < 3 { frame[i] as f32 + (s(c) - frame[i] as f32) * s(3) / 255.0 * op } else { frame[i] as f32 };
                            assert!((got[i] as f32 - want).abs() <= 2.0, "at {at:?} opacity {op}: {} instead of {want}", got[i]);
                        }
                    }
                }
            }
        }
    }

    /// Adds and removes the real "start with Windows" entry (restores the previous state).
    #[test]
    #[ignore]
    fn autostart_roundtrip() {
        let before = autostart::enabled();
        autostart::set(true).unwrap();
        assert!(autostart::enabled());
        autostart::set(false).unwrap();
        assert!(!autostart::enabled());
        if before {
            autostart::set(true).unwrap();
        }
    }

    /// Prints the Windows default speakers / microphone and the virtual cable (diagnostics).
    #[test]
    #[ignore]
    fn audio_devices() {
        #[cfg(windows)]
        println!("defaults (speakers, mic): {:?}", audio::imp_defaults());
        #[cfg(windows)]
        for l in audio::probe_all() {
            println!("probe: {l}");
        }
        println!("fix_defaults: {:?}", audio::fix_defaults());
        #[cfg(windows)]
        println!("defaults now (speakers, mic): {:?}", audio::imp_defaults());
        println!("cable: {:?}, named: {}", audio::cable().map(|c| (c.0.name, c.1.name)), audio::cable_named());
        println!("mics: {:?}", audio::microphones().iter().map(|m| m.name.clone()).collect::<Vec<_>>());
    }

    /// Media sound really reaches the MarkCam Microphone: a near-inaudible 19.5 kHz tone
    /// goes through the engine into the cable and is heard back on the cable's mic end.
    /// Mic mixing and headphone monitoring are off (nothing reaches the user's ears).
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn audio_loopback() {
        let ctl = audio::Controls::new();
        ctl.mic_on.store(false, Ordering::SeqCst);
        ctl.monitor.store(false, Ordering::SeqCst);
        audio::Controls::set(&ctl.media_gain, 1.0);
        let engine = audio::Engine::start(ctl.clone(), None, true);
        std::thread::sleep(std::time::Duration::from_millis(400));
        println!("engine: {}", engine.status.lock().unwrap());
        let feeder = std::thread::spawn(|| {
            let mut t = 0usize;
            for _ in 0..30 {
                let block: Vec<f32> = (0..960)
                    .flat_map(|i| {
                        let s = 0.2 * ((t + i) as f32 * 19_500.0 * std::f32::consts::TAU / 48_000.0).sin();
                        [s, s]
                    })
                    .collect();
                t += 960;
                audio::push_media(&block);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        });
        let heard = audio::listen_peak(500).unwrap();
        feeder.join().unwrap();
        println!("peak heard on MarkCam Microphone: {heard:.3} (sent 0.200)");
        drop(engine);
        assert!(heard > 0.05, "nothing came through the virtual cable");
    }

    /// End-to-end link playback: fetches yt-dlp + ffmpeg if missing, plays a short public
    /// YouTube video, checks frames and audio arrive (network; ignored by default).
    #[test]
    #[ignore]
    fn link_plays() {
        if !tools::ready() {
            let f = tools::Fetch::start();
            while f.active.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            assert!(tools::ready(), "{}", f.status.lock().unwrap());
        }
        audio::clear_media();
        let t_open = std::time::Instant::now();
        let mut src = link::LinkSource::open_url("https://www.youtube.com/watch?v=jNQXAC9IVRw", 360).expect("open link");
        let mut frames = 0;
        let mut nonblack = false;
        let mut first: Option<std::time::Instant> = None;
        let mut last = std::time::Instant::now();
        let mut worst_gap = 0f32;
        while frames < 120 {
            let Some(f) = src.next_frame().expect("frame") else { continue }; // buffering
            let now = std::time::Instant::now();
            if first.is_none() {
                first = Some(now);
            } else {
                worst_gap = worst_gap.max((now - last).as_secs_f32() * 1000.0);
            }
            last = now;
            assert_eq!((f.format.width, f.format.height), (1280, 720));
            nonblack |= f.data.chunks_exact(4).step_by(997).any(|p| p[0] > 40 || p[1] > 40);
            frames += 1;
        }
        let startup = (first.unwrap() - t_open).as_secs_f32();
        let fps = 119.0 / (last - first.unwrap()).as_secs_f32();
        let audio = audio::media_ring().lock().unwrap().len();
        println!("first frame after {startup:.1}s, then {fps:.1} fps, worst gap {worst_gap:.0} ms, {audio} audio samples queued, non-black: {nonblack}");
        assert!(nonblack, "picture is black");
        assert!(audio > 0, "no audio arrived");
        assert!(worst_gap < 60.0, "stutter: a {worst_gap:.0} ms gap");

        // Download the same clip (into a temp USERPROFILE so nothing lands in the user's Videos).
        let tmp = std::env::temp_dir().join("markcam-dl-test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::env::set_var("USERPROFILE", &tmp);
        let d = link::Download::start("https://www.youtube.com/watch?v=jNQXAC9IVRw", 360);
        while d.active.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        let file = d.file.lock().unwrap().clone();
        println!("download: {} → {:?} ({} bytes)", d.status.lock().unwrap(), file, file.as_ref().and_then(|f| std::fs::metadata(f).ok()).map_or(0, |m| m.len()));
        assert!(file.is_some_and(|f| f.is_file()), "download failed");
    }

    /// Higher quality + the transport: plays a long YouTube video (OVC_LINK_URL, default Big
    /// Buck Bunny) at OVC_LINK_Q (default 720), measures smoothness, then seeks, pauses and
    /// resumes (network; ignored by default).
    #[test]
    #[ignore]
    fn link_transport() {
        assert!(tools::ready(), "video tools missing");
        let url = std::env::var("OVC_LINK_URL").unwrap_or_else(|_| "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into());
        let q: u32 = std::env::var("OVC_LINK_Q").ok().and_then(|s| s.parse().ok()).unwrap_or(720);
        let t_open = std::time::Instant::now();
        let mut src = link::LinkSource::open_url(&url, q).expect("open link");
        // Frames until `n` arrived (or `limit` passed): (startup s, fps, worst gap ms).
        let run = |src: &mut link::LinkSource, n: usize| {
            let t0 = std::time::Instant::now();
            let (mut first, mut last, mut worst, mut got) = (None::<std::time::Instant>, t0, 0f32, 0usize);
            while got < n && t0.elapsed().as_secs() < 40 {
                let Some(_f) = src.next_frame().expect("frame") else { continue };
                let now = std::time::Instant::now();
                if first.is_some() {
                    worst = worst.max((now - last).as_secs_f32() * 1000.0);
                } else {
                    first = Some(now);
                }
                last = now;
                got += 1;
            }
            let first = first.expect("no frames");
            ((first - t0).as_secs_f32(), (got - 1) as f32 / (last - first).as_secs_f32().max(0.001), worst)
        };
        let (_, fps, worst) = run(&mut src, 300);
        let pb = link::playback();
        println!(
            "{q}p: first frame after {:.1}s, 10 s at {fps:.1} fps, worst gap {worst:.0} ms, pos {:.1}/{:?}",
            t_open.elapsed().as_secs_f32() - 10.0,
            pb.pos,
            pb.duration
        );
        assert!(pb.duration.is_some_and(|d| d > 60.0), "no duration");
        assert!(worst < 80.0, "stutter at {q}p: a {worst:.0} ms gap");

        link::seek(120.0);
        let (wait, _, _) = run(&mut src, 30);
        let pos = link::playback().pos;
        println!("seek to 120 s: picture after {wait:.1}s, now at {pos:.1}");
        assert!((120.0..124.0).contains(&pos), "seek landed at {pos}");

        link::set_paused(true);
        let t0 = std::time::Instant::now();
        let mut while_paused = 0;
        while t0.elapsed().as_millis() < 1500 {
            if src.next_frame().expect("frame").is_some() {
                while_paused += 1;
            }
        }
        let held = link::playback().pos;
        println!("paused: {while_paused} frames in 1.5 s, holding at {held:.1}");
        assert_eq!(while_paused, 0);

        link::set_paused(false);
        let (wait, fps, worst) = run(&mut src, 90);
        let pos = link::playback().pos;
        println!("resumed: picture after {wait:.1}s, {fps:.1} fps, worst gap {worst:.0} ms, at {pos:.1}");
        assert!(pos >= held && pos < held + 5.0, "resume jumped to {pos}");
    }

    /// A local video file (OVC_VIDEO_FILE): plays, knows its length, seeks, pauses.
    #[test]
    #[ignore]
    fn file_transport() {
        let path = std::path::PathBuf::from(std::env::var("OVC_VIDEO_FILE").expect("OVC_VIDEO_FILE"));
        let mut src = link::LinkSource::open_file(&path).expect("open file");
        let mut next = |src: &mut link::LinkSource, n: usize| {
            let t0 = std::time::Instant::now();
            let mut got = 0;
            while got < n && t0.elapsed().as_secs() < 20 {
                if src.next_frame().expect("frame").is_some() {
                    got += 1;
                }
            }
            got
        };
        assert_eq!(next(&mut src, 45), 45);
        let pb = link::playback();
        println!("file: at {:.1} of {:?}", pb.pos, pb.duration);
        let d = pb.duration.expect("duration");
        let target = d * 0.5;
        link::seek(target);
        assert_eq!(next(&mut src, 10), 10);
        let pos = link::playback().pos;
        println!("seek to {target:.1}: now at {pos:.1}");
        assert!((pos - target).abs() < 1.5);
        link::set_paused(true);
        std::thread::sleep(std::time::Duration::from_millis(50));
        let t0 = std::time::Instant::now();
        let mut frames = 0;
        while t0.elapsed().as_millis() < 800 {
            frames += src.next_frame().expect("frame").is_some() as u32;
        }
        assert_eq!(frames, 0, "frames while paused");
        link::set_paused(false);
        assert_eq!(next(&mut src, 10), 10);
        println!("resumed at {:.1}", link::playback().pos);
    }

    /// Per-frame cost of the CPU stages at 1080p (run with `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn bench_1080p_stages() {
        let (w, h) = (1920u32, 1080u32);
        let src: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        let mut dst = vec![0u8; src.len()];
        let cg = ColorGrade { params: ovc_effects::builtin::ColorGradeParams { brightness: 0.05, contrast: 1.1, saturation: 1.2, temperature: 0.1 } };
        let t = |name: &str, f: &mut dyn FnMut()| {
            f();
            let n = 60;
            let s = std::time::Instant::now();
            for _ in 0..n {
                f();
            }
            println!("{name:32} {:6.2} ms/frame", s.elapsed().as_secs_f64() * 1000.0 / n as f64);
        };
        t("color grade (fast, CPU)", &mut || cg.apply_fast(&src, &mut dst));
        t("preview full-size (old)", &mut || drop(preview_image(&src, w, h, (0.0, 0.0), false)));
        t("preview downscaled k=3 (new)", &mut || drop(preview_image(&src, w, h, (545.0, 306.0), false)));
        t("8 MB copy (vcam publish)", &mut || dst.copy_from_slice(&src));
        let look = cg.matrix().then(&Filter::Vintage.matrix());
        t("grade + filter (one matrix)", &mut || look.apply(&src, &mut dst));
        for kind in [WarpKind::Bulge, WarpKind::Swirl, WarpKind::Fisheye, WarpKind::Wave, WarpKind::MirrorLeft, WarpKind::Pixelate] {
            // The center moves every frame, like when following a face.
            let mut r = ovc_effects::cpu::WarpRenderer::default();
            let mut n = 0.0f32;
            t(&format!("distortion {}", kind.name()), &mut || {
                n += 1.0;
                let warp = Warp { kind, cx: 0.45 + (n * 0.37).sin() * 0.05, cy: 0.45, radius: 0.35, strength: 0.7 };
                r.apply(&warp, &src, &mut dst, w, h, 1.0)
            });
        }
        for kind in AnimKind::ALL {
            let mut a = ovc_effects::anim::Anim::new(kind);
            t(&format!("animated {}", kind.name()), &mut || a.render(&mut dst, w, h, 1.0 / 30.0, 0.7));
        }
        let mut vig = ovc_effects::cpu::Vignette::default();
        t("vignette", &mut || vig.apply(&mut dst, w, h, 0.5));
    }
}
