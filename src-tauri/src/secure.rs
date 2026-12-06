//! "Kiểm tra bảo mật": a quick look at what protects the user's papers —
//! disk encryption (FileVault / BitLocker), where the API key is kept, the vault,
//! when the last backup was made. Read-only: nothing here changes the system.

use std::path::Path;

#[derive(serde::Serialize, Debug, Clone, Default, PartialEq)]
pub struct SecurityReport {
    /// "on" | "off" | "unknown"
    pub disk_encryption: String,
    /// "keychain" | "file" | "none"
    pub api_key: String,
    pub vault_exists: bool,
    pub vault_unlocked: bool,
    /// Days since the newest "BIZZTALK sao luu …" in the backup folder (None = never).
    pub backup_days: Option<u64>,
    /// The newest backup is password-locked (.bizztalk).
    pub backup_locked: bool,
    /// Sensitive-looking files (by name) outside the vault.
    pub loose_sensitive: usize,
    pub transfer_running: bool,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
/// `fdesetup status` → "FileVault is On." / "FileVault is Off."
pub fn parse_fdesetup(out: &str) -> Option<bool> {
    let o = out.to_lowercase();
    if o.contains("filevault is on") {
        Some(true)
    } else if o.contains("filevault is off") {
        Some(false)
    } else {
        None
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
/// Shell property System.Volume.BitLockerProtection: 1 on, 3 on (unlocked), 5 on (paused…),
/// 2 off, 0/empty = no BitLocker on this edition → unknown.
pub fn parse_bitlocker(out: &str) -> Option<bool> {
    match out.trim() {
        "1" | "3" | "5" => Some(true),
        "2" => Some(false),
        _ => None,
    }
}

/// Newest backup in `dir`: (age in days, is it locked).
pub fn newest_backup(dir: &Path, now: std::time::SystemTime) -> Option<(u64, bool)> {
    let mut best: Option<(std::time::SystemTime, bool)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let locked = name.ends_with(".bizztalk");
        if !name.starts_with("BIZZTALK sao luu") || !(locked || name.ends_with(".zip")) {
            continue;
        }
        let Ok(t) = e.metadata().and_then(|m| m.modified()) else { continue };
        if best.map(|(b, _)| t > b).unwrap_or(true) {
            best = Some((t, locked));
        }
    }
    best.map(|(t, locked)| (now.duration_since(t).map(|d| d.as_secs() / 86_400).unwrap_or(0), locked))
}

/// Is the system drive encrypted? Read-only, no admin rights needed.
pub fn disk_encryption() -> String {
    let r: Option<bool> = {
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("fdesetup").arg("status").output().ok().and_then(|o| parse_fdesetup(&String::from_utf8_lossy(&o.stdout)))
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const PS: &str = "$d = $env:SystemDrive; (New-Object -ComObject Shell.Application).NameSpace($d + '\\').Self.ExtendedProperty('System.Volume.BitLockerProtection')";
            std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", PS])
                .creation_flags(0x0800_0000)
                .output()
                .ok()
                .and_then(|o| parse_bitlocker(&String::from_utf8_lossy(&o.stdout)))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            None
        }
    };
    match r {
        Some(true) => "on",
        Some(false) => "off",
        None => "unknown",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_os_answers_and_finds_the_newest_backup() {
        assert_eq!(parse_fdesetup("FileVault is On.\n"), Some(true));
        assert_eq!(parse_fdesetup("FileVault is Off.\n"), Some(false));
        assert_eq!(parse_fdesetup(""), None);
        assert_eq!(parse_bitlocker("1\r\n"), Some(true));
        assert_eq!(parse_bitlocker("2"), Some(false));
        assert_eq!(parse_bitlocker(""), None);

        let d = std::env::temp_dir().join(format!("bz_secure_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let now = std::time::SystemTime::now();
        assert_eq!(newest_backup(&d, now), None);
        std::fs::write(d.join("BIZZTALK sao luu 2026-11-01.zip"), b"x").unwrap();
        std::fs::write(d.join("khac.zip"), b"x").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(40 * 86_400);
        assert_eq!(newest_backup(&d, later), Some((40, false)));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(d.join("BIZZTALK sao luu 2026-12-06.bizztalk"), b"x").unwrap();
        assert_eq!(newest_backup(&d, std::time::SystemTime::now()), Some((0, true)));
        std::fs::remove_dir_all(&d).ok();
    }
}
