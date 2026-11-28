//! "Camera settings": the webcam's own hardware settings (brightness, focus, white
//! balance, exposure, zoom…) — the same ones the maker's software changes, set in the
//! camera itself, not a filter on the picture. Windows forgets them when the camera is
//! plugged in again or the PC restarts, so MarkCam remembers them per camera (by name) and
//! sets them again each time the camera starts.
//!
//! Windows: DirectShow's `IAMVideoProcAmp` / `IAMCameraControl` on the camera's capture
//! filter (UVC processing-unit / camera-terminal controls through the kernel driver). These
//! work while the camera streams in MarkCam (and in other apps). Other systems: none yet.

use serde::{Deserialize, Serialize};

/// One camera setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ctl {
    Brightness,
    Contrast,
    Saturation,
    Sharpness,
    WhiteBalance,
    Exposure,
    Gain,
    Focus,
    Zoom,
    Backlight,
    PowerLine,
    Hue,
    Gamma,
    Pan,
    Tilt,
}

impl Ctl {
    /// In the order shown.
    pub const ALL: [Ctl; 15] = [
        Ctl::Brightness,
        Ctl::Contrast,
        Ctl::Saturation,
        Ctl::Sharpness,
        Ctl::WhiteBalance,
        Ctl::Focus,
        Ctl::Exposure,
        Ctl::Gain,
        Ctl::Backlight,
        Ctl::PowerLine,
        Ctl::Zoom,
        Ctl::Pan,
        Ctl::Tilt,
        Ctl::Hue,
        Ctl::Gamma,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Ctl::Brightness => "brightness",
            Ctl::Contrast => "contrast",
            Ctl::Saturation => "saturation",
            Ctl::Sharpness => "sharpness",
            Ctl::WhiteBalance => "white_balance",
            Ctl::Exposure => "exposure",
            Ctl::Gain => "gain",
            Ctl::Focus => "focus",
            Ctl::Zoom => "zoom",
            Ctl::Backlight => "backlight",
            Ctl::PowerLine => "powerline",
            Ctl::Hue => "hue",
            Ctl::Gamma => "gamma",
            Ctl::Pan => "pan",
            Ctl::Tilt => "tilt",
        }
    }

    pub fn from_id(s: &str) -> Option<Ctl> {
        Ctl::ALL.into_iter().find(|c| c.id() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Ctl::Brightness => "Brightness",
            Ctl::Contrast => "Contrast",
            Ctl::Saturation => "Color (saturation)",
            Ctl::Sharpness => "Sharpness",
            Ctl::WhiteBalance => "White balance",
            Ctl::Exposure => "Exposure",
            Ctl::Gain => "Gain (light boost)",
            Ctl::Focus => "Focus",
            Ctl::Zoom => "Zoom",
            Ctl::Backlight => "Backlight compensation",
            Ctl::PowerLine => "Anti-flicker",
            Ctl::Hue => "Hue",
            Ctl::Gamma => "Gamma",
            Ctl::Pan => "Pan (left / right)",
            Ctl::Tilt => "Tilt (up / down)",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Ctl::WhiteBalance => "Auto: the camera judges the light. Off: fix it — lower is warmer/orange light, higher is daylight/blue.",
            Ctl::Exposure => "Auto: the camera picks how long each picture is lit. Off: fix it — lower is darker but sharper in motion.",
            Ctl::Gain => "Brightens a dark room electronically (more grain). Used when exposure is set by hand.",
            Ctl::Focus => "Auto: the camera keeps refocusing. Off: fix the focus — stops the 'breathing' when you move your hands.",
            Ctl::Zoom => "The camera's own zoom (crops in the camera, keeps full resolution where it can).",
            Ctl::Backlight => "For a bright window behind you: lifts your face.",
            Ctl::PowerLine => "Stops flickering/stripes under room lights. Serbia and Europe: 50 Hz; Americas: 60 Hz.",
            Ctl::Sharpness => "Edge sharpening inside the camera; too much looks harsh.",
            _ => "",
        }
    }

    /// Shown under "More".
    pub fn advanced(self) -> bool {
        matches!(self, Ctl::Hue | Ctl::Gamma | Ctl::Pan | Ctl::Tilt)
    }

    /// `(camera control (vs video proc amp), property id)`.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn prop(self) -> (bool, i32) {
        match self {
            Ctl::Brightness => (false, 0),
            Ctl::Contrast => (false, 1),
            Ctl::Hue => (false, 2),
            Ctl::Saturation => (false, 3),
            Ctl::Sharpness => (false, 4),
            Ctl::Gamma => (false, 5),
            Ctl::WhiteBalance => (false, 7),
            Ctl::Backlight => (false, 8),
            Ctl::Gain => (false, 9),
            // KSPROPERTY_VIDEOPROCAMP_POWERLINE_FREQUENCY (passed through by the driver).
            Ctl::PowerLine => (false, 13),
            Ctl::Pan => (true, 0),
            Ctl::Tilt => (true, 1),
            Ctl::Zoom => (true, 3),
            Ctl::Exposure => (true, 4),
            Ctl::Focus => (true, 6),
        }
    }
}

/// What the camera reports for one setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub ctl: Ctl,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub default: i32,
    pub value: i32,
    /// The camera can set it by itself.
    pub can_auto: bool,
    pub auto: bool,
}

impl Info {
    /// An on/off setting (backlight on most webcams).
    pub fn is_switch(&self) -> bool {
        self.min == 0 && self.max == 1
    }
}

/// A remembered setting.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Saved {
    pub id: String,
    pub value: i32,
    #[serde(default)]
    pub auto: bool,
}

/// Where a camera's settings are remembered: its name (and which one, for two of a kind).
pub fn key(name: &str, nth: usize) -> String {
    if nth == 0 { name.trim().to_string() } else { format!("{} #{}", name.trim(), nth + 1) }
}

/// The `n`-th camera called `name` among `cams` (two identical webcams have one name).
pub fn nth_of(cams: &[ovc_capture::CameraInfo], idx: u32) -> Option<(String, usize)> {
    let pos = cams.iter().position(|c| c.index == idx)?;
    let name = cams[pos].name.clone();
    let nth = cams[..pos].iter().filter(|c| c.name == name).count();
    Some((name, nth))
}

#[cfg(windows)]
mod imp {
    use super::{Ctl, Info};
    use windows::core::{w, Interface, BSTR, GUID, VARIANT};
    use windows::Win32::Media::DirectShow::{IAMCameraControl, IAMVideoProcAmp, IBaseFilter, ICreateDevEnum};
    use windows::Win32::Media::KernelStreaming::{
        IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_TYPE_GET, KSPROPERTY_TYPE_SET,
        KSPROPERTY_VIDEOPROCAMP_S, PROPSETID_VIDCAP_VIDEOPROCAMP,
    };
    use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IBindCtx, IEnumMoniker, IMoniker, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };

    const CLSID_SYSTEM_DEVICE_ENUM: GUID = GUID::from_u128(0x62be5d10_60eb_11d0_bd3b_00a0c911ce86);
    const CLSID_VIDEO_INPUT_DEVICE_CATEGORY: GUID = GUID::from_u128(0x860bb310_5d01_11d0_bd3b_00a0c911ce86);
    const FLAG_AUTO: i32 = 1;
    const FLAG_MANUAL: i32 = 2;

    /// The camera's control interfaces. Use on the thread that opened it.
    pub struct Device {
        cc: Option<IAMCameraControl>,
        pa: Option<IAMVideoProcAmp>,
        /// For anti-flicker, which `IAMVideoProcAmp` doesn't pass through.
        ks: Option<IKsControl>,
    }

    fn norm(s: &str) -> String {
        s.trim().to_lowercase()
    }

    impl Device {
        /// The `nth` capture device named `name` (DirectShow lists the same friendly names
        /// as Media Foundation).
        pub fn open(name: &str, nth: usize) -> Option<Device> {
            unsafe {
                // Fine if COM is already set up on this thread (in either mode).
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let devenum: ICreateDevEnum = CoCreateInstance(&CLSID_SYSTEM_DEVICE_ENUM, None, CLSCTX_INPROC_SERVER).ok()?;
                let mut em: Option<IEnumMoniker> = None;
                devenum.CreateClassEnumerator(&CLSID_VIDEO_INPUT_DEVICE_CATEGORY, &mut em, 0).ok()?;
                let em = em?;
                let want = norm(name);
                let mut seen = 0;
                loop {
                    let mut m: [Option<IMoniker>; 1] = [None];
                    if em.Next(&mut m, None).is_err() {
                        break;
                    }
                    let Some(m) = m[0].take() else { break };
                    let Ok(bag) = m.BindToStorage::<_, _, IPropertyBag>(None::<&IBindCtx>, None::<&IMoniker>) else { continue };
                    let mut v = VARIANT::default();
                    if bag.Read(w!("FriendlyName"), &mut v, None).is_err() {
                        continue;
                    }
                    let Ok(fname) = BSTR::try_from(&v) else { continue };
                    if norm(&fname.to_string()) != want {
                        continue;
                    }
                    if seen < nth {
                        seen += 1;
                        continue;
                    }
                    let f: IBaseFilter = m.BindToObject(None::<&IBindCtx>, None::<&IMoniker>).ok()?;
                    let d = Device { cc: f.cast().ok(), pa: f.cast().ok(), ks: f.cast().ok() };
                    return (d.cc.is_some() || d.pa.is_some()).then_some(d);
                }
                None
            }
        }

        /// Anti-flicker through the kernel-streaming property: get (`set` = None) or set.
        fn powerline(&self, set: Option<i32>) -> Option<i32> {
            let ks = self.ks.as_ref()?;
            let mut prop = KSPROPERTY_VIDEOPROCAMP_S {
                Property: KSIDENTIFIER {
                    Anonymous: KSIDENTIFIER_0 {
                        Anonymous: KSIDENTIFIER_0_0 {
                            Set: PROPSETID_VIDCAP_VIDEOPROCAMP,
                            Id: 13, // KSPROPERTY_VIDEOPROCAMP_POWERLINE_FREQUENCY
                            Flags: if set.is_some() { KSPROPERTY_TYPE_SET } else { KSPROPERTY_TYPE_GET },
                        },
                    },
                },
                Value: set.unwrap_or(0),
                Flags: 2, // manual
                Capabilities: 0,
            };
            let mut data = prop;
            let mut got = 0u32;
            let size = std::mem::size_of::<KSPROPERTY_VIDEOPROCAMP_S>() as u32;
            unsafe {
                ks.KsProperty(
                    &mut prop.Property,
                    size,
                    &mut data as *mut _ as *mut core::ffi::c_void,
                    size,
                    &mut got,
                )
                .ok()?;
            }
            Some(if set.is_some() { set.unwrap_or(0) } else { data.Value })
        }

        pub fn query(&self, ctl: Ctl) -> Option<Info> {
            if ctl == Ctl::PowerLine {
                let v = self.powerline(None)?;
                // 0 off, 1 = 50 Hz, 2 = 60 Hz (3 = auto on a few cameras).
                return Some(Info { ctl, min: 0, max: 2, step: 1, default: v.clamp(0, 2), value: v.clamp(0, 2), can_auto: false, auto: false });
            }
            let (cam, p) = ctl.prop();
            let (mut min, mut max, mut step, mut def, mut caps, mut val, mut flags) = (0, 0, 0, 0, 0, 0, 0);
            unsafe {
                if cam {
                    let cc = self.cc.as_ref()?;
                    cc.GetRange(p, &mut min, &mut max, &mut step, &mut def, &mut caps).ok()?;
                    cc.Get(p, &mut val, &mut flags).ok()?;
                } else {
                    let pa = self.pa.as_ref()?;
                    pa.GetRange(p, &mut min, &mut max, &mut step, &mut def, &mut caps).ok()?;
                    pa.Get(p, &mut val, &mut flags).ok()?;
                }
            }
            // Nothing to choose from (a driver listing an unused control).
            if max <= min || caps & FLAG_MANUAL == 0 && caps & FLAG_AUTO == 0 {
                return None;
            }
            Some(Info {
                ctl,
                min,
                max,
                step: step.max(1),
                default: def.clamp(min, max),
                value: val.clamp(min, max),
                can_auto: caps & FLAG_AUTO != 0,
                auto: flags & FLAG_AUTO != 0,
            })
        }

        pub fn set(&self, ctl: Ctl, value: i32, auto: bool) -> bool {
            if ctl == Ctl::PowerLine {
                return self.powerline(Some(value.clamp(0, 2))).is_some();
            }
            let (cam, p) = ctl.prop();
            let flags = if auto { FLAG_AUTO } else { FLAG_MANUAL };
            unsafe {
                if cam {
                    self.cc.as_ref().is_some_and(|c| c.Set(p, value, flags).is_ok())
                } else {
                    self.pa.as_ref().is_some_and(|c| c.Set(p, value, flags).is_ok())
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Ctl, Info};

    pub struct Device;

    impl Device {
        pub fn open(_name: &str, _nth: usize) -> Option<Device> {
            None
        }
        pub fn query(&self, _ctl: Ctl) -> Option<Info> {
            None
        }
        pub fn set(&self, _ctl: Ctl, _value: i32, _auto: bool) -> bool {
            false
        }
    }
}

pub use imp::Device;

impl Device {
    /// Every setting this camera has.
    pub fn all(&self) -> Vec<Info> {
        Ctl::ALL.into_iter().filter_map(|c| self.query(c)).collect()
    }

    /// Set remembered settings; manual values after the auto switches (a fixed value is
    /// only taken once auto is off). Returns how many took.
    pub fn apply(&self, saved: &[Saved]) -> usize {
        let mut n = 0;
        let mut items: Vec<(Ctl, &Saved)> = saved.iter().filter_map(|s| Ctl::from_id(&s.id).map(|c| (c, s))).collect();
        items.sort_by_key(|(_, s)| !s.auto);
        for (c, s) in items {
            if let Some(i) = self.query(c) {
                let v = s.value.clamp(i.min, i.max);
                if self.set(c, v, s.auto && i.can_auto) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Back to the camera's own defaults (auto where it can).
    pub fn factory(&self) {
        for i in self.all().into_iter().filter(|i| i.ctl != Ctl::PowerLine) {
            self.set(i.ctl, i.default, i.can_auto);
        }
    }
}

/// Set the remembered settings of camera `name` (the `nth` of that name) in the
/// background, once it is streaming. Tries a few times: right after the stream starts
/// some drivers still reset their controls.
pub fn apply_in_background(name: String, nth: usize, saved: Vec<Saved>) {
    if saved.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("camera settings".into()).spawn(move || {
        for wait in [300u64, 1500] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            match Device::open(&name, nth) {
                Some(d) => {
                    let n = d.apply(&saved);
                    tracing::info!("camera settings: {n}/{} set on {name}", saved.len());
                }
                None => tracing::warn!("camera settings: {name} has no controls we can reach"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a webcam plugged in: `cargo test -p ovc-app --release probe_camera -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn probe_camera() {
        let cams = ovc_capture::list_cameras().unwrap();
        for c in &cams {
            let (name, nth) = nth_of(&cams, c.index).unwrap();
            println!("{} (#{nth})", name);
            match Device::open(&name, nth) {
                Some(d) => {
                    for i in d.all() {
                        println!("  {:24} {:>6}..{:<6} step {:<3} default {:<6} now {:<6} auto {} ({})", i.ctl.label(), i.min, i.max, i.step, i.default, i.value, i.auto, i.can_auto);
                    }
                }
                None => println!("  no controls"),
            }
        }
        // Set and read back (works while another app streams the camera).
        if let Some(c) = cams.iter().find(|c| c.name.contains("C920")) {
            let (name, nth) = nth_of(&cams, c.index).unwrap();
            let d = Device::open(&name, nth).unwrap();
            let before = d.query(Ctl::Sharpness).unwrap();
            assert!(d.set(Ctl::Sharpness, 150, false));
            let after = d.query(Ctl::Sharpness).unwrap();
            println!("sharpness {} -> {}", before.value, after.value);
            d.set(Ctl::Sharpness, before.value, false);
            let fb = d.query(Ctl::Focus).unwrap();
            d.set(Ctl::Focus, 30, false);
            println!("focus auto {} -> {:?}", fb.auto, d.query(Ctl::Focus).map(|i| (i.auto, i.value)));
            d.set(Ctl::Focus, fb.value, fb.auto);
            println!("focus back: {:?}", d.query(Ctl::Focus).map(|i| (i.auto, i.value)));
            assert_eq!(after.value, 150);
        }
    }
}
