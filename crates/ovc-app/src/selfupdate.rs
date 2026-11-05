//! A newer MarkCam on GitHub: found once a day, then — only when the user agrees — downloaded,
//! checked against the SHA-256 that GitHub publishes for the file, and installed.
//!
//! Nothing happens on its own: the user clicks "Download and install", and later "Install
//! now", which Windows confirms with its admin prompt. Installing is refused while an app
//! (ClassIn…) shows the MarkCam camera, since installing restarts the camera.
//!
//! The installer runs with `/SILENT /RELAUNCH=1`: it shows only its progress bar, keeps the
//! choices made at the first install, and opens MarkCam again when it is done.

use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const LATEST_API: &str = "https://api.github.com/repos/alertpay91/MarkCam/releases/latest";

/// The newest release on GitHub, when it is newer than this MarkCam.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// The release notes (GitHub markdown).
    pub notes: String,
    /// This platform's installer, when the release has one with a published SHA-256.
    pub asset: Option<Asset>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lower-case hex.
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Idle,
    Downloading { got: u64, total: u64 },
    Verifying,
    /// Downloaded and checked: ready to run.
    Ready(PathBuf),
    Failed(String),
}

static LATEST: Mutex<Option<Release>> = Mutex::new(None);
static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);

pub fn latest() -> Option<Release> {
    LATEST.lock().unwrap().clone()
}

pub fn stage() -> Stage {
    STAGE.lock().unwrap().clone()
}

/// Whether this copy can install updates by itself (else: the download page).
pub fn can_install(r: &Release) -> bool {
    cfg!(windows) && r.asset.is_some()
}

/// Look whether GitHub has a newer MarkCam (at most every 20 hours; the answer is kept in
/// %APPDATA%\MarkCam\update-check.json in between). Public builds only.
pub fn check() {
    if !crate::PUBLIC {
        return;
    }
    let dir = crate::settings::app_dir();
    let _ = std::fs::remove_file(dir.join("version-check")); // before 1.4.6: only the version
    let stamp = dir.join("update-check.json");
    let fresh = std::fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < std::time::Duration::from_secs(20 * 3600));
    let cached = || std::fs::read_to_string(&stamp).ok().and_then(|s| serde_json::from_str::<Option<Release>>(&s).ok());
    let release = match if fresh { cached() } else { None } {
        Some(r) => r,
        None => match fetch_latest() {
            Some(r) => {
                if let Ok(s) = serde_json::to_string(&r) {
                    let _ = std::fs::write(&stamp, s);
                }
                r
            }
            // Offline: whatever was found last time.
            None => cached().flatten(),
        },
    };
    let release = release.filter(|r| version_newer(&r.version, &current_version()));
    clean_old_downloads(release.as_ref());
    *LATEST.lock().unwrap() = release;
}

fn fetch_latest() -> Option<Option<Release>> {
    let body = ureq::get(LATEST_API)
        .timeout(std::time::Duration::from_secs(20))
        .call()
        .ok()?
        .into_string()
        .ok()?;
    let j: serde_json::Value = serde_json::from_str(&body).ok()?;
    let version = j["tag_name"].as_str()?.trim().trim_start_matches('v').to_string();
    let notes = j["body"].as_str().unwrap_or("").to_string();
    let asset = j["assets"].as_array().and_then(|list| {
        list.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            if !is_our_installer(name) {
                return None;
            }
            let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
            if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            Some(Asset {
                name: name.to_string(),
                url: a["browser_download_url"].as_str()?.to_string(),
                size: a["size"].as_u64().unwrap_or(0),
                sha256,
            })
        })
    });
    Some(Some(Release { version, notes, asset }))
}

fn is_our_installer(name: &str) -> bool {
    if cfg!(windows) {
        name.starts_with("MarkCam-Setup-") && name.ends_with("-public.exe")
    } else {
        name.starts_with("markcam_") && name.ends_with("_amd64.deb")
    }
}

/// This MarkCam's version. Debug builds can pretend to be older (MARKCAM_PRETEND_VERSION) to
/// try the update window against the real latest release.
pub fn current_version() -> String {
    match std::env::var("MARKCAM_PRETEND_VERSION") {
        Ok(v) if cfg!(debug_assertions) => v,
        _ => env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// "1.4.10" > "1.4.9".
pub fn version_newer(a: &str, b: &str) -> bool {
    let parse = |s: &str| s.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    parse(a) > parse(b)
}

/// Where downloaded installers wait (%TEMP%\MarkCam-update).
fn download_dir() -> PathBuf {
    std::env::temp_dir().join("MarkCam-update")
}

/// Remove installers that are not the newest release (already installed or replaced).
fn clean_old_downloads(keep: Option<&Release>) {
    let keep = keep.and_then(|r| r.asset.as_ref()).map(|a| a.name.clone());
    let Ok(dir) = std::fs::read_dir(download_dir()) else { return };
    for e in dir.flatten() {
        if Some(e.file_name().to_string_lossy().into_owned()) != keep {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Start downloading the newest installer in the background (the user agreed).
pub fn start_download() {
    let Some(asset) = latest().and_then(|r| r.asset) else { return };
    {
        let mut st = STAGE.lock().unwrap();
        if matches!(*st, Stage::Downloading { .. } | Stage::Verifying | Stage::Ready(_)) {
            return;
        }
        *st = Stage::Downloading { got: 0, total: asset.size };
    }
    let _ = std::thread::Builder::new().name("markcam-update".into()).spawn(move || {
        let result = download(&asset);
        *STAGE.lock().unwrap() = match result {
            Ok(p) => Stage::Ready(p),
            Err(e) => {
                tracing::warn!("update download failed: {e:#}");
                Stage::Failed(format!("{e}"))
            }
        };
    });
}

fn download(asset: &Asset) -> anyhow::Result<PathBuf> {
    let dir = download_dir();
    std::fs::create_dir_all(&dir)?;
    let dst = dir.join(&asset.name);
    // Downloaded earlier (e.g. "Later", then MarkCam was closed): reuse it if it's intact.
    if dst.is_file() {
        *STAGE.lock().unwrap() = Stage::Verifying;
        if sha256_file(&dst)? == asset.sha256 {
            return Ok(dst);
        }
        let _ = std::fs::remove_file(&dst);
    }
    let agent = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(20)).build();
    let resp = agent.get(&asset.url).call()?;
    let total = resp.header("Content-Length").and_then(|s| s.parse().ok()).unwrap_or(asset.size);
    let tmp = dst.with_extension("part");
    let mut file = std::fs::File::create(&tmp)?;
    let mut reader = resp.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut got = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        std::io::Write::write_all(&mut file, &buf[..n])?;
        got += n as u64;
        *STAGE.lock().unwrap() = Stage::Downloading { got, total };
    }
    drop(file);
    *STAGE.lock().unwrap() = Stage::Verifying;
    let digest = hex(&hasher.finalize());
    if digest != asset.sha256 {
        let _ = std::fs::remove_file(&tmp);
        anyhow::bail!("the downloaded file is damaged (its checksum does not match), try again");
    }
    std::fs::rename(&tmp, &dst)?;
    Ok(dst)
}

fn sha256_file(path: &std::path::Path) -> anyhow::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut f, &mut hasher)?;
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Back to the start after a failure ("Try again").
pub fn reset() {
    let mut st = STAGE.lock().unwrap();
    if matches!(*st, Stage::Failed(_)) {
        *st = Stage::Idle;
    }
}

/// Run the downloaded installer (Windows asks for admin). `Ok` means it started: MarkCam
/// should close now, the installer opens it again when done. `Err`: the user said no to the
/// Windows prompt, or it could not start.
pub fn run_installer(path: &std::path::Path) -> Result<(), String> {
    imp::run_elevated(path, "/SILENT /SUPPRESSMSGBOXES /NORESTART /RELAUNCH=1")
}

#[cfg(windows)]
mod imp {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    pub fn run_elevated(path: &std::path::Path, args: &str) -> Result<(), String> {
        let file = HSTRING::from(path.as_os_str());
        let params = HSTRING::from(args);
        let r = unsafe { ShellExecuteW(None, w!("runas"), &file, &params, None, SW_SHOWNORMAL) };
        match r.0 as isize {
            n if n > 32 => Ok(()),
            // SE_ERR_ACCESSDENIED: "No" on the Windows prompt.
            5 => Err("the update was not installed (the Windows prompt was declined)".into()),
            n => Err(format!("could not start the installer (error {n})")),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn run_elevated(_path: &std::path::Path, _args: &str) -> Result<(), String> {
        Err("installing updates from MarkCam is not available here yet".into())
    }
}

/// Release notes as short lines for the update window: (text, is_heading).
pub fn note_lines(notes: &str) -> Vec<(String, bool)> {
    notes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        // The download / source lines are for the GitHub page, not here.
        .filter(|l| !l.starts_with("Download:") && !l.starts_with("Update over"))
        .map(|l| {
            let heading = l.starts_with('#');
            let l = l.trim_start_matches('#').trim();
            let l = if let Some(rest) = l.strip_prefix("- ") { format!("•  {rest}") } else { l.to_string() };
            (l.replace("**", "").replace('`', ""), heading)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(version_newer("1.4.10", "1.4.9"));
        assert!(version_newer("1.5.0", "1.4.6"));
        assert!(!version_newer("1.4.6", "1.4.6"));
        assert!(!version_newer("1.4.5", "1.4.6"));
    }

    #[test]
    fn notes() {
        let n = note_lines("## MarkCam 1.4.5: x\n\n### New\n- **Themes:** five looks\n\nDownload: `a.exe`");
        assert_eq!(n, vec![("MarkCam 1.4.5: x".into(), true), ("New".into(), true), ("•  Themes: five looks".into(), false)]);
    }

    /// Finds the real latest release, downloads its installer and checks it (network, about
    /// 370 MB; run with MARKCAM_PUBLIC=1 MARKCAM_PRETEND_VERSION=1.0.0 -- --ignored).
    #[test]
    #[ignore]
    fn download_latest() {
        check();
        let r = latest().expect("no newer release (set MARKCAM_PRETEND_VERSION=1.0.0)");
        assert!(r.asset.is_some(), "no installer with a checksum in {}", r.version);
        start_download();
        loop {
            match stage() {
                Stage::Ready(p) => {
                    assert_eq!(sha256_file(&p).unwrap(), r.asset.unwrap().sha256);
                    break;
                }
                Stage::Failed(e) => panic!("{e}"),
                _ => std::thread::sleep(std::time::Duration::from_millis(500)),
            }
        }
    }

    #[test]
    fn hashes() {
        assert_eq!(hex(&Sha256::digest(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
