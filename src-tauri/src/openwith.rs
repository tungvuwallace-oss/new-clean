//! BIZZTALK như một app mặc định trên máy:
//! - "Mở bằng BIZZTALK" từ Finder / File Explorer (file đến qua dòng lệnh khi mở app,
//!   qua phiên bản đang chạy khi app đã mở sẵn, hoặc qua sự kiện Opened của macOS);
//! - chỉ một cửa sổ: mở app lần hai thì cửa sổ cũ hiện lên;
//! - "Luôn sẵn sàng": khởi động cùng máy (ẩn dưới khay), đóng cửa sổ thì ẩn xuống khay
//!   để phím tắt tìm file vẫn dùng được.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Argument the autostart entry passes: start hidden in the tray.
pub const START_HIDDEN: &str = "--nen";

/// Files that arrived before the screen was ready, plus the "always ready" switch.
#[derive(Default)]
pub struct OpenState {
    pub pending: Mutex<Vec<String>>,
    pub keep_in_tray: AtomicBool,
}

/// file:///Users/a/H%C3%B3a%20%C4%91%C6%A1n.pdf → /Users/a/Hóa đơn.pdf (Windows: C:\…).
pub fn path_from_url(u: &str) -> Option<String> {
    let rest = u.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let mut p = String::from_utf8(out).ok()?;
    // "/C:/Users/…" on Windows
    if p.len() > 2 && p.as_bytes()[0] == b'/' && p.as_bytes()[2] == b':' {
        p.remove(0);
    }
    Some(p)
}

/// The files in a command line (program name, switches and missing paths dropped).
pub fn files_from_args(args: &[String], cwd: Option<&Path>) -> Vec<String> {
    let mut out = Vec::new();
    for a in args.iter().skip(1) {
        if a.starts_with('-') {
            continue;
        }
        let raw = path_from_url(a).unwrap_or_else(|| a.clone());
        let mut p = PathBuf::from(&raw);
        if p.is_relative() {
            if let Some(c) = cwd {
                p = c.join(p);
            }
        }
        if p.is_file() {
            let s = p.to_string_lossy().to_string();
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

pub fn started_hidden(args: &[String]) -> bool {
    args.iter().any(|a| a == START_HIDDEN)
}

/// Settings file for the "always ready" switch (read before the screen loads).
fn behavior_path(config_dir: &Path) -> PathBuf {
    config_dir.join("behavior.json")
}

pub fn load_keep_in_tray(config_dir: &Path) -> bool {
    std::fs::read_to_string(behavior_path(config_dir))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["keep_in_tray"].as_bool())
        .unwrap_or(false)
}

pub fn save_keep_in_tray(config_dir: &Path, on: bool) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    std::fs::write(behavior_path(config_dir), serde_json::json!({ "keep_in_tray": on }).to_string()).map_err(|e| e.to_string())
}

impl OpenState {
    pub fn keep(&self) -> bool {
        self.keep_in_tray.load(Ordering::Relaxed)
    }
    pub fn set_keep(&self, on: bool) {
        self.keep_in_tray.store(on, Ordering::Relaxed);
    }
    pub fn push(&self, files: Vec<String>) {
        let mut p = self.pending.lock().unwrap();
        for f in files {
            if !p.contains(&f) {
                p.push(f);
            }
        }
    }
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.pending.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_files_from_command_line_and_urls() {
        let dir = std::env::temp_dir().join(format!("bz_ow_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Hóa đơn tháng 11.pdf");
        std::fs::write(&f, b"%PDF").unwrap();
        let fs = f.to_string_lossy().to_string();
        let args = vec!["bizztalk".to_string(), START_HIDDEN.into(), fs.clone(), fs.clone(), dir.join("khong-co.pdf").to_string_lossy().into()];
        assert_eq!(files_from_args(&args, None), vec![fs.clone()], "switches, duplicates and missing files dropped");
        assert!(started_hidden(&args));
        // Relative path from the folder the user was in.
        let rel = vec!["bizztalk".to_string(), "Hóa đơn tháng 11.pdf".into()];
        assert_eq!(files_from_args(&rel, Some(&dir)), vec![fs.clone()]);
        assert_eq!(path_from_url("file:///Users/a/H%C3%B3a%20%C4%91%C6%A1n.pdf").unwrap(), "/Users/a/Hóa đơn.pdf");
        assert_eq!(path_from_url("file:///C:/Users/a/x.pdf").unwrap(), "C:/Users/a/x.pdf");
        assert!(path_from_url("https://x").is_none());
        // Always-ready switch survives a restart.
        assert!(!load_keep_in_tray(&dir));
        save_keep_in_tray(&dir, true).unwrap();
        assert!(load_keep_in_tray(&dir));
        let st = OpenState::default();
        st.push(vec![fs.clone(), fs.clone()]);
        assert_eq!(st.take(), vec![fs]);
        assert!(st.take().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
