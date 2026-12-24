//! If MarkCam goes down, write why to `<data dir>/crash.log` (newest at the end), so a
//! crash the user reports can be found: Rust panics with their place and a backtrace, and
//! on Windows native crashes (e.g. inside a camera driver) with the code and the module.

use std::io::Write;

fn write(text: &str) {
    write_to("crash.log", text);
}

fn write_to(file: &str, text: &str) {
    let dir = crate::settings::app_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(file);
    // Keep it small: start over past 256 KB.
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "==== MarkCam {} · unix time {now}\n{text}\n", env!("CARGO_PKG_VERSION"));
    }
}

/// The webcam picture stood still for a moment: note where the time went, in
/// `<data dir>/stall.log` (at most one note every 5 s; written on its own thread, the disk
/// may be what is slow).
pub fn stall(gap: f32, camera: f32, waiting: f32, effects_before: f32) {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|l| l.elapsed().as_secs() < 5) {
        return;
    }
    *last = Some(std::time::Instant::now());
    let text = format!(
        "picture stood still {:.0} ms: waiting for the camera {:.0} ms, for MarkCam's window {:.0} ms, effects {:.0} ms",
        gap * 1000.0,
        camera * 1000.0,
        waiting * 1000.0,
        effects_before * 1000.0
    );
    let _ = std::thread::Builder::new().name("markcam-stall-log".into()).spawn(move || write_to("stall.log", &text));
}

/// Let this thread go first when the computer is busy (an installer starting, an "allow
/// this app" question): the class must not see the picture stop. For the threads that make
/// and send the picture, and the window's own (they wait for each other).
pub fn picture_thread() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

pub fn install() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let bt = std::backtrace::Backtrace::force_capture();
        write(&format!("panic in thread '{thread}': {info}\n{bt}"));
        default(info);
    }));
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
        unsafe extern "system" fn filter(p: *const EXCEPTION_POINTERS) -> i32 {
            let mut text = String::from("native crash");
            if let Some(rec) = p.as_ref().and_then(|p| p.ExceptionRecord.as_ref()) {
                let addr = rec.ExceptionAddress as usize;
                text = format!("native crash: code {:#010x} at {addr:#x} in {}", rec.ExceptionCode.0 as u32, module_of(addr));
            }
            text.push_str(&format!("\nthread '{}'", std::thread::current().name().unwrap_or("?")));
            write(&text);
            0 // EXCEPTION_CONTINUE_SEARCH: let Windows end the process as before
        }
        SetUnhandledExceptionFilter(Some(filter));
    }
}

/// The DLL / EXE an address is in, with the offset into it.
#[cfg(windows)]
fn module_of(addr: usize) -> String {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    unsafe {
        let mut m = HMODULE::default();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        if GetModuleHandleExW(flags, windows::core::PCWSTR(addr as *const u16), &mut m).is_err() {
            return "?".into();
        }
        let mut buf = [0u16; 260];
        let n = GetModuleFileNameW(m, &mut buf) as usize;
        format!("{} +{:#x}", String::from_utf16_lossy(&buf[..n]), addr - m.0 as usize)
    }
}
