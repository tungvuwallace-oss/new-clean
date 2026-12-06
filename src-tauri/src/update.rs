//! "Cập nhật ngay": in-app update without an Apple or Microsoft account.
//!
//! Each release carries `latest-full.json` / `latest-lite.json` (made by the release
//! workflow), so Lite stays Lite and Full stays Full. The package is signed with the
//! project's own minisign key; the PUBLIC key is built into the app
//! (BIZZTALK_UPDATER_PUBKEY), and the updater refuses any file whose signature does
//! not match — a swapped download cannot be installed. A build without the key or
//! the releases repository simply reports "not configured" and the UI falls back to
//! "Tải bản mới" (open the releases page).
//!
//! Only the Rust side talks to the updater: the web view gets no updater permission,
//! just these commands.

use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const NOT_CONFIGURED: &str = "CHUA_CAU_HINH";
/// The app runs from the DMG or a translocated copy: macOS will not let it replace itself.
pub const MOVE_TO_APPLICATIONS: &str = "CHUYEN_VAO_APPLICATIONS";

#[derive(Default)]
pub struct Pending(pub Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    /// dd/mm/yyyy
    pub date: Option<String>,
}

#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: Option<u64>,
}

pub fn flavor() -> &'static str {
    if cfg!(feature = "ai") {
        "full"
    } else {
        "lite"
    }
}

/// The public key built into this app (empty = updates not set up for this build).
pub fn pubkey() -> &'static str {
    option_env!("BIZZTALK_UPDATER_PUBKEY").unwrap_or("").trim()
}

/// `https://github.com/<owner>/<repo>/releases/latest/download/latest-<flavor>.json`.
pub fn endpoint(repo: &str, flavor: &str) -> Option<String> {
    let repo = repo.trim();
    let ok = repo.split('/').count() == 2
        && repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
        && !repo.contains("..");
    ok.then(|| format!("https://github.com/{repo}/releases/latest/download/latest-{flavor}.json"))
}

fn configured_endpoint() -> Option<String> {
    if pubkey().is_empty() {
        return None;
    }
    endpoint(option_env!("VITE_RELEASES_REPO").unwrap_or(""), flavor())
}

pub fn is_configured() -> bool {
    configured_endpoint().is_some()
}

/// macOS cannot update an app that runs from a disk image or App Translocation.
pub fn blocked_location(exe: &str) -> bool {
    cfg!(target_os = "macos") && (exe.starts_with("/Volumes/") || exe.contains("/AppTranslocation/"))
}

#[tauri::command]
pub fn update_supported() -> bool {
    is_configured()
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let url = configured_endpoint().ok_or_else(|| NOT_CONFIGURED.to_string())?;
    let updater = app
        .updater_builder()
        .pubkey(pubkey())
        .endpoints(vec![url.parse().map_err(|e| format!("{e}"))?])
        .map_err(|e| e.to_string())?
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    let info = found.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        notes: u.body.clone().map(|b| b.chars().take(2000).collect()),
        date: u.date.as_ref().map(|d| format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())),
    });
    *app.state::<Pending>().0.lock().unwrap() = found;
    Ok(info)
}

/// Download, verify the signature, install. On Windows the installer takes over and
/// the app closes by itself; on macOS call `update_restart` afterwards.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    if let Ok(exe) = std::env::current_exe() {
        if blocked_location(&exe.to_string_lossy()) {
            return Err(MOVE_TO_APPLICATIONS.into());
        }
    }
    let update = app
        .state::<Pending>()
        .0
        .lock()
        .unwrap()
        .take()
        .ok_or_else(|| "Chưa kiểm tra bản mới — bấm “Kiểm tra bản mới” trước.".to_string())?;
    let mut done: u64 = 0;
    let em = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                let _ = em.emit("update-progress", Progress { done, total });
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_restart(app: AppHandle) {
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_per_flavor() {
        assert_eq!(
            endpoint("ban/bizztalk", "lite").as_deref(),
            Some("https://github.com/ban/bizztalk/releases/latest/download/latest-lite.json")
        );
        assert!(endpoint("ban/bizztalk", "full").unwrap().ends_with("latest-full.json"));
    }

    #[test]
    fn endpoint_rejects_odd_repos() {
        for bad in ["", "ban", "a/b/c", "ban/../x", "ban/biz talk", "ban/x?y=1", "https://evil/x"] {
            assert!(endpoint(bad, "full").is_none(), "{bad}");
        }
    }

    #[test]
    fn not_configured_without_key() {
        // Test builds carry no key → the UI falls back to the releases page.
        if pubkey().is_empty() {
            assert!(!is_configured());
        }
    }

    #[test]
    fn mac_blocked_locations() {
        let dmg = blocked_location("/Volumes/BIZZTALK/BIZZTALK.app/Contents/MacOS/bizztalk");
        let tr = blocked_location("/private/var/folders/x/AppTranslocation/ABC/d/BIZZTALK.app/Contents/MacOS/b");
        let ok = blocked_location("/Applications/BIZZTALK.app/Contents/MacOS/bizztalk");
        assert_eq!(dmg, cfg!(target_os = "macos"));
        assert_eq!(tr, cfg!(target_os = "macos"));
        assert!(!ok);
    }
}
