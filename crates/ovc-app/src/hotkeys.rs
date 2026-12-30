//! Rewards from the keyboard, whatever program is in front (the class app, usually):
//! Ctrl+Alt+R gives one, Ctrl+Alt+Shift+R takes one back. Windows only.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::Fx;

static READY: AtomicBool = AtomicBool::new(false);

/// The shortcut works (another program may have taken it).
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub fn start(ctx: eframe::egui::Context, fx: Arc<Mutex<Fx>>) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT};
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    // A test run must not take the keys from the MarkCam in use.
    if std::env::var_os("OVC_TEST").is_some() {
        return;
    }
    let _ = std::thread::Builder::new().name("hotkeys".into()).spawn(move || unsafe {
        let keys: HOT_KEY_MODIFIERS = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        // The keys belong to this thread: its message loop gets them.
        let give = RegisterHotKey(None, 1, keys, b'R' as u32).is_ok();
        let take = RegisterHotKey(None, 2, keys | MOD_SHIFT, b'R' as u32).is_ok();
        READY.store(give, Ordering::Relaxed);
        if !give && !take {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_HOTKEY {
                let mut fx = fx.lock().unwrap();
                if msg.wParam.0 == 1 {
                    fx.tools.give_star();
                } else {
                    fx.tools.take_star();
                }
                drop(fx);
                ctx.request_repaint();
            }
        }
    });
}

#[cfg(not(windows))]
pub fn start(_: eframe::egui::Context, _: Arc<Mutex<Fx>>) {}
