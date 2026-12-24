//! Playing a link (YouTube, Twitch, Facebook… — live streams too) or a local video, with
//! sound, as the picture: **yt-dlp** turns a page link into stream URLs, **ffmpeg** decodes
//! them in real time into 1280x720 RGBA frames (stdout) and 48 kHz stereo audio (a local
//! TCP socket → [`crate::audio::push_media`], i.e. MarkCam Microphone + your headphones).

use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ovc_capture::{CamMode, CaptureSource};
use ovc_core::{CpuFrame, PixelFormat, Timestamp, VideoFormat};

const W: u32 = 1280;
const H: u32 = 720;
const FPS: u32 = 30;

#[cfg(windows)]
fn hidden(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
fn hidden(cmd: &mut Command) -> &mut Command {
    cmd
}

/// How yt-dlp asks YouTube for a video. YouTube sometimes answers "Sign in to confirm
/// you're not a bot" (often on Linux / shared IPs); then MarkCam tries, in order:
/// the user's YouTube sign-in from their browser (only if turned on in Setup), and the
/// mobile-site client, which works without signing in but often offers lower quality.
#[derive(Clone, Debug, PartialEq)]
enum Access {
    Plain,
    /// `--cookies-from-browser <browser>`: yt-dlp reads the browser's saved YouTube
    /// cookies on this computer and sends them only to YouTube.
    Login(String),
    /// `player_client=mweb`: YouTube's mobile site, no sign-in.
    Mobile,
}

impl Access {
    fn args(&self) -> Vec<String> {
        match self {
            Access::Plain => Vec::new(),
            Access::Login(b) => vec!["--cookies-from-browser".into(), b.clone()],
            Access::Mobile => vec!["--extractor-args".into(), "youtube:player_client=mweb".into()],
        }
    }
}

/// Browser to take the YouTube sign-in from (`None` = never), set from Setup.
static YT_LOGIN: Mutex<Option<String>> = Mutex::new(None);
/// The access that last opened a link (the yt-dlp fallback player reuses it).
static LAST_ACCESS: Mutex<Option<Access>> = Mutex::new(None);

pub fn set_youtube_login(browser: Option<String>) {
    *YT_LOGIN.lock().unwrap() = browser;
}

/// The ways to try, in order.
fn accesses() -> Vec<Access> {
    let mut v = vec![Access::Plain];
    if let Some(b) = YT_LOGIN.lock().unwrap().clone() {
        v.push(Access::Login(b));
    }
    v.push(Access::Mobile);
    v
}

/// YouTube's "Sign in to confirm you're not a bot" (worth trying another way).
fn is_bot_check(err: &str) -> bool {
    err.contains("not a bot") || err.contains("Sign in to confirm")
}

/// Qualities offered for links (max picture height).
pub const QUALITIES: [u32; 4] = [360, 480, 720, 1080];

/// yt-dlp format choice for at most `max_h` lines: the largest picture up to that, in H.264
/// (VP9 / AV1 at 720p+ are heavy to decode on a laptop — that made higher qualities
/// stutter), and among equal ones ≤30 fps (MarkCam shows 30 fps anyway). A sort rather
/// than a filter, so a video without such a format still plays.
fn format_args(max_h: u32) -> [String; 4] {
    ["-f".into(), "bv*+ba/b".into(), "-S".into(), format!("res:{max_h},vcodec:h264,fps:30")]
}

/// Stream URLs for a page link: one (video+audio) or two (video, audio), and the HTTP
/// headers yt-dlp used to get them (YouTube can refuse a request that looks different).
fn resolve(url: &str, max_h: u32) -> anyhow::Result<Input> {
    match resolve_any(url, max_h) {
        // YouTube changed something: update yt-dlp and try once more, then its nightly build.
        Err(_) if crate::tools::update_ytdlp(true) => match resolve_any(url, max_h) {
            Err(_) if crate::tools::update_ytdlp_nightly() => resolve_any(url, max_h),
            r => r,
        },
        r => r,
    }
}

/// Each [`Access`] in turn while YouTube answers with its bot check.
fn resolve_any(url: &str, max_h: u32) -> anyhow::Result<Input> {
    let mut last = None;
    for a in accesses() {
        match resolve_once(url, max_h, &a) {
            Ok(i) => {
                if a != Access::Plain {
                    tracing::info!("link opened with {a:?} after YouTube's bot check");
                }
                *LAST_ACCESS.lock().unwrap() = Some(a);
                return Ok(i);
            }
            Err(e) => {
                let bot = is_bot_check(&e.to_string());
                last = Some(e);
                if !bot {
                    break;
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("can't open this link")))
}

fn resolve_once(url: &str, max_h: u32, access: &Access) -> anyhow::Result<Input> {
    let out = hidden(crate::tools::ytdlp_command().args([
        "-J",
        "--no-playlist",
        "--no-warnings",
    ])
    .args(access.args())
    .args(format_args(max_h))
    .arg(url))
    .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error");
        anyhow::bail!("can't open this link: {}", line.trim_start_matches("ERROR: "));
    }
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| anyhow::anyhow!("can't open this link: {e}"))?;
    let formats = match info.get("requested_formats").and_then(|f| f.as_array()) {
        Some(f) if !f.is_empty() => f.clone(),
        _ => vec![info.clone()],
    };
    let urls: Vec<String> =
        formats.iter().filter_map(|f| f.get("url")?.as_str()).filter(|u| u.starts_with("http")).map(String::from).collect();
    if urls.is_empty() {
        anyhow::bail!("no playable stream found for this link");
    }
    let headers = formats
        .first()
        .and_then(|f| f.get("http_headers")?.as_object().cloned())
        .map(|h| h.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect())
        .unwrap_or_default();
    Ok(Input::Urls { urls, headers })
}

/// What ffmpeg reads.
#[derive(Clone)]
enum Input {
    /// Files or stream URLs (with the headers to send for URLs).
    Urls { urls: Vec<String>, headers: Vec<(String, String)> },
    /// yt-dlp downloads the page's video itself and pipes it into ffmpeg — for when the
    /// site refuses ffmpeg (YouTube "403 Forbidden" on some networks).
    ViaYtdlp { page: String, max_h: u32 },
}

/// The folder picked in Setup, if any.
static DOWNLOADS: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Where downloaded videos go: the folder picked in Setup, else `Videos\MarkCam`.
pub fn downloads_dir() -> std::path::PathBuf {
    if let Some(d) = DOWNLOADS.lock().unwrap().clone() {
        return d;
    }
    default_downloads_dir()
}

pub fn default_downloads_dir() -> std::path::PathBuf {
    // Linux: the desktop's Videos folder (its name is translated, so ask for it).
    #[cfg(not(windows))]
    {
        let videos = Command::new("xdg-user-dir")
            .arg("VIDEOS")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Videos")));
        if let Some(v) = videos {
            return v.join("MarkCam");
        }
    }
    std::env::var_os("USERPROFILE")
        .map(|h| std::path::PathBuf::from(h).join("Videos").join("MarkCam"))
        .unwrap_or_else(|| crate::settings::app_dir().join("Downloads"))
}

pub fn set_downloads_dir(dir: Option<std::path::PathBuf>) {
    *DOWNLOADS.lock().unwrap() = dir;
}

/// The most recently written .mp4/.mkv/.webm in `dir`, if written after `since`.
fn newest_since(dir: &std::path::Path, since: std::time::SystemTime) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            let p = e.path();
            matches!(p.extension().and_then(|x| x.to_str()), Some("mp4" | "mkv" | "webm"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, _)| *t >= since)
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// Saving a link as an MP4 (yt-dlp, merged by ffmpeg) in the background.
pub struct Download {
    pub status: Arc<Mutex<String>>,
    pub active: Arc<AtomicBool>,
    /// The saved file, once done.
    pub file: Arc<Mutex<Option<std::path::PathBuf>>>,
}

impl Download {
    pub fn start(url: &str, max_h: u32) -> Self {
        let status = Arc::new(Mutex::new("starting download…".to_string()));
        let active = Arc::new(AtomicBool::new(true));
        let file = Arc::new(Mutex::new(None));
        let (url, st, act, fl) = (url.to_string(), status.clone(), active.clone(), file.clone());
        std::thread::spawn(move || {
            let r = (|| -> anyhow::Result<()> {
                let dir = downloads_dir();
                std::fs::create_dir_all(&dir)?;
                let mut last = None;
                for access in accesses() {
                    *fl.lock().unwrap() = None;
                    match download_once(&url, max_h, &dir, &access, &st, &fl) {
                        Ok(()) => return Ok(()),
                        Err(e) => {
                            let bot = is_bot_check(&e.to_string());
                            last = Some(e);
                            if !bot {
                                break;
                            }
                            *st.lock().unwrap() = "YouTube asked to confirm you're not a bot, trying another way…".into();
                        }
                    }
                }
                Err(last.unwrap_or_else(|| anyhow::anyhow!("yt-dlp stopped without saving a file")))
            })();
            *st.lock().unwrap() = match r {
                Ok(()) => "downloaded".into(),
                Err(e) => format!("download failed: {e}"),
            };
            act.store(false, Ordering::SeqCst);
        });
        Download { status, active, file }
    }
}

/// One download try with one [`Access`]; progress goes to `st`, the saved file to `fl`.
fn download_once(
    url: &str,
    max_h: u32,
    dir: &std::path::Path,
    access: &Access,
    st: &Arc<Mutex<String>>,
    fl: &Arc<Mutex<Option<std::path::PathBuf>>>,
) -> anyhow::Result<()> {
    let started = std::time::SystemTime::now();
    let mut child = hidden(
        crate::tools::ytdlp_command()
            // Titles with emoji / non-Latin letters must come back intact on the pipe.
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1"),
    )
    .args([
        "--encoding",
        "utf-8",
        "--no-playlist",
        "--no-mtime",
        "--newline",
        "--no-simulate",
        "--progress",
        "--merge-output-format",
        "mp4",
        "--ffmpeg-location",
        &crate::tools::ffmpeg_dir().to_string_lossy(),
        "-o",
        &dir.join("%(title).80s [%(height)sp].%(ext)s").to_string_lossy(),
        "--print",
        "after_move:filepath",
    ])
    .args(access.args())
    .args(format_args(max_h))
    .arg(url)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()?;
    // Drain stderr on its own thread so a chatty yt-dlp can't block on a full pipe.
    let mut errpipe = child.stderr.take();
    let errs = std::thread::spawn(move || {
        let mut err = String::new();
        if let Some(e) = errpipe.as_mut() {
            let mut b = Vec::new();
            let _ = e.read_to_end(&mut b);
            err = String::from_utf8_lossy(&b).into_owned();
        }
        err
    });
    let out = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no output"))?;
    for line in std::io::BufRead::split(std::io::BufReader::new(out), b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line);
        let l = line.trim();
        if let Some(pct) = l.split_whitespace().find(|w| w.ends_with('%')) {
            *st.lock().unwrap() = format!("downloading… {pct}");
        } else if std::path::Path::new(l).is_file() {
            *fl.lock().unwrap() = Some(std::path::PathBuf::from(l));
        }
    }
    let ok = child.wait()?.success();
    let err = errs.join().unwrap_or_default();
    if ok && fl.lock().unwrap().is_none() {
        // The path didn't come back readable: take the newest video saved since we started.
        *fl.lock().unwrap() = newest_since(&dir, started);
    }
    if !ok || fl.lock().unwrap().is_none() {
        let line = err
            .lines()
            .rev()
            .find(|l| l.contains("ERROR"))
            .or_else(|| err.lines().rev().find(|l| !l.trim().is_empty()))
            .unwrap_or("yt-dlp stopped without saving a file")
            .to_string();
        anyhow::bail!("{}", line.trim_start_matches("ERROR: "));
    }
    Ok(())
}

/// Decoded frames waiting to be shown (filled by the reader thread, ~2.5 s max).
struct FrameQueue {
    q: Mutex<VecDeque<Arc<[u8]>>>,
    cv: Condvar,
    eof: AtomicBool,
}

const QUEUE_MAX: usize = 75; // 2.5 s at 30 fps
const PREBUFFER: usize = 15; // start / resume once 0.5 s is ready

/// Playback state shared with the UI: where the playing video is, how long it is, and the
/// pause / seek requests from the transport bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    /// A link / video source is on the picture.
    pub active: bool,
    /// Position in seconds.
    pub pos: f64,
    /// Length in seconds (`None` = live stream / unknown).
    pub duration: Option<f64>,
    pub paused: bool,
    /// Requested jump (seconds), consumed by the source.
    pub seek: Option<f64>,
    /// Waiting for frames after a start / seek / resume.
    pub buffering: bool,
    owner: u64,
}

pub static PLAYBACK: Mutex<Playback> =
    Mutex::new(Playback { active: false, pos: 0.0, duration: None, paused: false, seek: None, buffering: false, owner: 0 });

static NEXT_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Current playback state (for the UI).
pub fn playback() -> Playback {
    *PLAYBACK.lock().unwrap()
}

pub fn set_paused(paused: bool) {
    PLAYBACK.lock().unwrap().paused = paused;
}

pub fn seek(to: f64) {
    let mut p = PLAYBACK.lock().unwrap();
    p.seek = Some(to.max(0.0));
    p.pos = to.max(0.0);
}

/// One running ffmpeg: frames into a queue, sound to the mixer.
struct Running {
    child: Child,
    /// yt-dlp feeding ffmpeg (the fallback).
    helper: Option<Child>,
    frames: Arc<FrameQueue>,
    stop: Arc<AtomicBool>,
    /// Parsed from ffmpeg's input info.
    duration: Arc<Mutex<Option<f64>>>,
    /// ffmpeg's last message (shown if it stops).
    last_msg: Arc<Mutex<String>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.frames.cv.notify_all();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(h) = self.helper.as_mut() {
            let _ = h.kill();
            let _ = h.wait();
        }
    }
}

pub struct LinkSource {
    inputs: Input,
    /// The page link and quality, if this is one (for the yt-dlp fallback).
    page: Option<(String, u32)>,
    looped: bool,
    run: Option<Running>,
    format: VideoFormat,
    start: Instant,
    /// When the next frame is due (steady 30 fps from the buffer).
    next_due: Option<Instant>,
    buffering: bool,
    /// Frames to wait for before (re)starting: half a second at the very start; after a
    /// network hiccup just one, so the picture never falls behind the sound.
    prebuffer: usize,
    /// Where the current ffmpeg run started (seconds) and how many frames it has shown.
    offset: f64,
    shown: u64,
    duration: Option<f64>,
    owner: u64,
}

impl LinkSource {
    /// A page link (YouTube…), resolved with yt-dlp, at most `max_h` lines.
    pub fn open_url(url: &str, max_h: u32) -> anyhow::Result<Self> {
        // Test hook: OVC_TEST_VIA_YTDLP=1 starts with the yt-dlp fallback.
        let input = if std::env::var_os("OVC_TEST_VIA_YTDLP").is_some() {
            Input::ViaYtdlp { page: url.to_string(), max_h }
        } else {
            resolve(url, max_h)?
        };
        let mut s = Self::new(input, false)?;
        s.page = Some((url.to_string(), max_h));
        Ok(s)
    }

    /// A local video file, looping.
    pub fn open_file(path: &Path) -> anyhow::Result<Self> {
        Self::new(Input::Urls { urls: vec![path.to_string_lossy().into_owned()], headers: Vec::new() }, true)
    }

    fn new(inputs: Input, looped: bool) -> anyhow::Result<Self> {
        let run = spawn(&inputs, looped, 0.0)?;
        let owner = NEXT_OWNER.fetch_add(1, Ordering::SeqCst);
        *PLAYBACK.lock().unwrap() =
            Playback { active: true, pos: 0.0, duration: None, paused: false, seek: None, buffering: true, owner };
        let format = VideoFormat { format: PixelFormat::Rgba8, width: W, height: H, fps_num: FPS, fps_den: 1 };
        Ok(LinkSource {
            inputs,
            page: None,
            looped,
            run: Some(run),
            format,
            start: Instant::now(),
            next_due: None,
            buffering: true,
            prebuffer: PREBUFFER,
            offset: 0.0,
            shown: 0,
            duration: None,
            owner,
        })
    }

    /// Seconds into the video of the last frame shown.
    fn position(&self) -> f64 {
        let p = self.offset + self.shown as f64 / FPS as f64;
        match self.duration {
            Some(d) if self.looped && d > 0.5 => p % d,
            Some(d) => p.min(d),
            None => p,
        }
    }

    /// (Re)start decoding at `at` seconds.
    fn restart(&mut self, at: f64) -> anyhow::Result<()> {
        self.run = None; // stop the old ffmpeg first
        crate::audio::clear_media();
        let at = match self.duration {
            Some(d) if d > 1.0 => at.clamp(0.0, d - 0.5),
            _ => at.max(0.0),
        };
        self.run = Some(spawn(&self.inputs, self.looped, at)?);
        self.offset = at;
        self.shown = 0;
        self.buffering = true;
        // After a seek a short buffer is enough (the stream is already open and close).
        self.prebuffer = 8;
        Ok(())
    }

    fn publish(&self, buffering: bool) {
        let mut p = PLAYBACK.lock().unwrap();
        if p.owner == self.owner {
            p.pos = self.position();
            p.duration = self.duration;
            p.buffering = buffering;
        }
    }
}

fn spawn(input: &Input, looped: bool, at: f64) -> anyhow::Result<Running> {
    // Audio arrives on a local socket ffmpeg connects to.
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();

    // yt-dlp as the downloader: its output is ffmpeg's input.
    let mut helper: Option<Child> = None;
    let (pipe_in, piped): (Vec<String>, bool) = match input {
        Input::Urls { urls, .. } => (urls.clone(), false),
        Input::ViaYtdlp { page, max_h } => {
            let mut y = crate::tools::ytdlp_command();
            y.args(LAST_ACCESS.lock().unwrap().clone().unwrap_or(Access::Plain).args());
            y.args(["-q", "--no-warnings", "--no-playlist", "--no-part", "-f", &format!("b[height<={max_h}]/b"), "-o", "-"])
                .arg(page)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            helper = Some(hidden(&mut y).spawn()?);
            (vec!["pipe:0".to_string()], true)
        }
    };
    let headers: &[(String, String)] = match input {
        Input::Urls { headers, .. } => headers,
        Input::ViaYtdlp { .. } => &[],
    };
    let inputs = &pipe_in;

    let mut cmd = Command::new(crate::tools::ffmpeg());
    // "info" only for the input description (the duration); -nostats keeps it quiet after.
    cmd.args(["-hide_banner", "-loglevel", "info", "-nostats"]);
    if !piped {
        cmd.arg("-nostdin");
    }
    for i in inputs {
        if looped && !piped {
            cmd.args(["-stream_loop", "-1"]);
        }
        if i.starts_with("http") {
            // The same identity yt-dlp used to get the URL.
            let ua = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("user-agent")).map_or("Mozilla/5.0", |(_, v)| v.as_str());
            cmd.args(["-user_agent", ua, "-reconnect", "1", "-reconnect_streamed", "1"]);
            let extra: String = headers
                .iter()
                .filter(|(k, _)| !k.eq_ignore_ascii_case("user-agent"))
                .map(|(k, v)| format!("{k}: {v}\r\n"))
                .collect();
            if !extra.is_empty() {
                cmd.args(["-headers", &extra]);
            }
        }
        if at > 0.05 {
            cmd.args(["-ss", &format!("{at:.2}")]);
        }
        // Decode on the graphics chip when there is one (Intel Quick Sync on the laptop):
        // 720p/1080p then barely touch the CPU. ffmpeg falls back to software by itself.
        cmd.args(["-hwaccel", "auto"]);
        // Real-time pace, but grab 2 s ahead at the start and catch up after a network
        // hiccup — the buffer that keeps playback smooth.
        cmd.args(["-readrate", "1", "-readrate_initial_burst", "2"]);
        if crate::tools::ffmpeg_has_catchup() {
            cmd.args(["-readrate_catchup", "1.5"]);
        }
        cmd.args(["-i", i]);
    }
    let audio_input = if inputs.len() > 1 { "1:a:0?" } else { "0:a:0?" };
    // ffmpeg refuses to start when an output gets no stream, so a file without sound
    // (many clips and effect videos) needs the audio output left out.
    let with_audio = piped || inputs.len() > 1 || inputs.first().is_some_and(|i| i.starts_with("http") || has_audio(i));
    cmd.args([
        "-map",
        "0:v:0",
        "-vf",
        &format!("scale={W}:{H}:force_original_aspect_ratio=decrease,pad={W}:{H}:(ow-iw)/2:(oh-ih)/2,fps={FPS}"),
        "-pix_fmt",
        "rgba",
        "-f",
        "rawvideo",
        "pipe:1",
    ]);
    if with_audio {
        cmd.args([
            "-map",
            audio_input,
            "-ac",
            "2",
            "-ar",
            &crate::audio::RATE.to_string(),
            "-f",
            "f32le",
            &format!("tcp://127.0.0.1:{port}"),
        ]);
    }
    let stdin = match helper.as_mut().and_then(|h| h.stdout.take()) {
        Some(out) => Stdio::from(out),
        None => Stdio::null(),
    };
    cmd.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = hidden(&mut cmd).spawn()?;
    let video = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no video pipe"))?;
    let stop = Arc::new(AtomicBool::new(false));

    // ffmpeg's messages: pick out the first input's duration, drain the rest.
    let duration = Arc::new(Mutex::new(None));
    let last_msg = Arc::new(Mutex::new(String::new()));
    if let Some(err) = child.stderr.take() {
        let (duration, last_msg) = (duration.clone(), last_msg.clone());
        std::thread::spawn(move || {
            let mut found = false;
            for line in std::io::BufRead::split(std::io::BufReader::new(err), b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line);
                if !found {
                    if let Some(d) = parse_duration(&line) {
                        *duration.lock().unwrap() = Some(d);
                        found = true;
                    }
                }
                let l = line.trim();
                if !l.is_empty() && !l.starts_with("Stream") && !l.starts_with("Metadata") && !line.starts_with("    ") {
                    *last_msg.lock().unwrap() = l.to_string();
                }
            }
        });
    }

    // Video reader: whole frames into the queue; blocks (and so throttles ffmpeg)
    // while the queue is full.
    let frames = Arc::new(FrameQueue { q: Mutex::new(VecDeque::new()), cv: Condvar::new(), eof: AtomicBool::new(false) });
    std::thread::spawn({
        let (frames, stop) = (frames.clone(), stop.clone());
        move || read_frames(video, &frames, &stop)
    });

    // Audio reader: accept ffmpeg's connection, forward samples to the mixer.
    listener.set_nonblocking(true)?;
    std::thread::spawn({
        let stop = stop.clone();
        move || {
            let t0 = Instant::now();
            let mut sock = loop {
                if stop.load(Ordering::SeqCst) || t0.elapsed().as_secs() > 30 {
                    return;
                }
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(20)),
                }
            };
            let _ = sock.set_nonblocking(false);
            let _ = sock.set_read_timeout(Some(std::time::Duration::from_millis(500)));
            let mut buf = vec![0u8; 4096 * 8];
            let mut carry: Vec<u8> = Vec::new();
            crate::audio::clear_media();
            while !stop.load(Ordering::SeqCst) {
                match sock.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        carry.extend_from_slice(&buf[..n]);
                        let whole = carry.len() / 4 * 4;
                        let samples: Vec<f32> =
                            carry[..whole].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                        carry.drain(..whole);
                        crate::audio::push_media(&samples);
                    }
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(_) => break,
                }
            }
            crate::audio::clear_media();
        }
    });

    Ok(Running { child, helper, frames, stop, duration, last_msg })
}

/// Whether a local media file has a sound track (ffmpeg lists its streams, then stops
/// because no output is given).
fn has_audio(path: &str) -> bool {
    let mut cmd = Command::new(crate::tools::ffmpeg());
    cmd.args(["-hide_banner", "-nostdin", "-i", path]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    match hidden(&mut cmd).output() {
        Ok(out) => String::from_utf8_lossy(&out.stderr).lines().any(|l| l.trim_start().starts_with("Stream #") && l.contains("Audio:")),
        Err(_) => true,
    }
}

/// "  Duration: 00:03:21.05, start: …" → 201.05 s (`N/A` for live streams → None).
fn parse_duration(line: &str) -> Option<f64> {
    let rest = line.trim_start().strip_prefix("Duration:")?.trim_start();
    let hms = rest.split(',').next()?.trim();
    let mut it = hms.split(':');
    let (h, m, s) = (it.next()?.parse::<f64>().ok()?, it.next()?.parse::<f64>().ok()?, it.next()?.parse::<f64>().ok()?);
    Some(h * 3600.0 + m * 60.0 + s)
}

fn read_frames(mut video: ChildStdout, frames: &FrameQueue, stop: &AtomicBool) {
    let n = (W * H * 4) as usize;
    loop {
        let mut buf = vec![0u8; n];
        if video.read_exact(&mut buf).is_err() || stop.load(Ordering::SeqCst) {
            break;
        }
        let mut q = frames.q.lock().unwrap();
        while q.len() >= QUEUE_MAX && !stop.load(Ordering::SeqCst) {
            q = frames.cv.wait_timeout(q, std::time::Duration::from_millis(100)).unwrap().0;
        }
        q.push_back(Arc::from(buf.into_boxed_slice()));
        frames.cv.notify_all();
    }
    frames.eof.store(true, Ordering::SeqCst);
    frames.cv.notify_all();
}

impl CaptureSource for LinkSource {
    fn format(&self) -> VideoFormat {
        self.format
    }

    fn modes(&self) -> Vec<CamMode> {
        vec![CamMode { width: W, height: H, fps: FPS }]
    }

    fn next_frame(&mut self) -> anyhow::Result<Option<CpuFrame>> {
        // Transport requests from the UI.
        let (paused, seek) = {
            let mut p = PLAYBACK.lock().unwrap();
            if p.owner == self.owner {
                (p.paused, p.seek.take())
            } else {
                (false, None)
            }
        };
        if let Some(d) = self.run.as_ref().and_then(|r| *r.duration.lock().unwrap()) {
            self.duration = Some(d);
        }
        if let Some(t) = seek {
            if paused {
                // Jump while paused: remember it, start there on Play.
                self.run = None;
                crate::audio::clear_media();
                self.offset = t;
                self.shown = 0;
            } else {
                self.restart(t)?;
            }
        }
        if paused {
            // Stop decoding (and the sound) while paused; the last frame stays on the picture.
            if self.run.is_some() {
                self.offset = self.position();
                self.shown = 0;
                self.run = None;
                crate::audio::clear_media();
            }
            self.publish(false);
            std::thread::sleep(Duration::from_millis(30));
            return Ok(None);
        }
        if self.run.is_none() {
            self.restart(self.offset)?;
        }
        let period = Duration::from_secs(1) / FPS;
        let frames = self.run.as_ref().map(|r| r.frames.clone()).ok_or_else(|| anyhow::anyhow!("not running"))?;
        let mut q = frames.q.lock().unwrap();
        // (Re)buffer: wait until half a second is ready (or the stream ended).
        if self.buffering {
            let t0 = Instant::now();
            while q.len() < self.prebuffer && !frames.eof.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_millis(200) {
                q = frames.cv.wait_timeout(q, Duration::from_millis(50)).unwrap().0;
            }
            if q.len() < self.prebuffer && !frames.eof.load(Ordering::SeqCst) {
                drop(q);
                self.publish(true);
                return Ok(None); // still filling; the capture loop calls again shortly
            }
            self.buffering = false;
            self.prebuffer = 1;
            self.next_due = Some(Instant::now());
        }
        let Some(frame) = q.pop_front() else {
            if frames.eof.load(Ordering::SeqCst) {
                drop(q);
                // A finished (non-live) video: hold the last picture, paused at the end,
                // so it can be replayed / scrubbed back instead of erroring out.
                if self.duration.is_some() && self.shown > 0 {
                    self.offset = self.position();
                    self.shown = 0;
                    self.run = None;
                    let mut p = PLAYBACK.lock().unwrap();
                    if p.owner == self.owner {
                        p.paused = true;
                        p.pos = self.duration.unwrap_or(self.offset);
                    }
                    return Ok(None);
                }
                let msg = self.run.as_ref().map(|r| r.last_msg.lock().unwrap().clone()).unwrap_or_default();
                // The site refused ffmpeg (YouTube "403 Forbidden"): let yt-dlp fetch it.
                if self.shown == 0 && msg.contains("403") && !matches!(self.inputs, Input::ViaYtdlp { .. }) {
                    if let Some((page, max_h)) = self.page.clone() {
                        tracing::warn!("stream refused ({msg}): yt-dlp downloads it instead");
                        self.inputs = Input::ViaYtdlp { page, max_h };
                        self.run = None;
                        self.restart(self.offset)?;
                        return Ok(None);
                    }
                }
                if self.shown == 0 && !msg.is_empty() {
                    anyhow::bail!("the video could not be played: {msg}");
                }
                anyhow::bail!("the video has ended");
            }
            self.buffering = true; // underrun: rebuffer instead of stuttering frame by frame
            return Ok(None);
        };
        frames.cv.notify_all();
        drop(q);
        self.shown += 1;
        self.publish(false);
        // Steady 30 fps from the buffer.
        let due = self.next_due.unwrap_or_else(Instant::now);
        let now = Instant::now();
        if due > now {
            std::thread::sleep(due - now);
        }
        self.next_due = Some(due.max(now - period) + period);
        Ok(Some(CpuFrame { format: self.format, pts: Timestamp(self.start.elapsed().as_nanos() as i64), data: frame }))
    }

    fn stop(&mut self) {
        self.run = None;
    }
}

impl Drop for LinkSource {
    fn drop(&mut self) {
        self.run = None;
        let mut p = PLAYBACK.lock().unwrap();
        if p.owner == self.owner {
            p.active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn durations() {
        assert_eq!(super::parse_duration("  Duration: 00:03:21.50, start: 0.000000, bitrate: 1 kb/s"), Some(201.5));
        assert_eq!(super::parse_duration("  Duration: N/A, start: 0.000000"), None);
        assert_eq!(super::parse_duration("Stream #0:0"), None);
    }

    /// A video YouTube serves only after its JavaScript challenge (network; ignored by
    /// default). Fetches the tools (deno included) first when missing.
    #[test]
    #[ignore]
    fn link_needing_javascript_resolves() {
        use std::sync::atomic::Ordering;
        if !crate::tools::ready() {
            let f = crate::tools::Fetch::start();
            while f.active.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
        assert!(crate::tools::deno().is_file(), "deno was not fetched");
        let r = super::resolve_once("https://www.youtube.com/watch?v=79nLO3-tuoY", 720, &super::Access::Plain);
        assert!(r.is_ok(), "{:?}", r.err());
    }
}
