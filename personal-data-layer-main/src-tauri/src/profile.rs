//! Profile Service.
//!
//! Architecture (per design): a single service with two providers —
//!   - Local cache  : works offline, always available (SQLite `meta`).
//!   - Server source: the eventual source of truth (User Memory backend).
//!
//! Phase 1 has NO server yet, so `ServerProvider` is a stub that returns None
//! and never writes. When the backend exists, only `ServerProvider` gets a real
//! implementation — Chat / Topic / UI keep calling `ProfileService` unchanged.
//!
//! Profile ≠ Memory. This file is Profile + Preferences only. Long-term memory
//! is a later layer that composes on top.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const PROFILE_KEY: &str = "user_profile";

/// User profile + answer preferences. All fields optional (empty = unset).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserProfile {
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub occupation: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub language: String, // "vi" | "en" | "ja" | ""
    #[serde(default)]
    pub answer_style: String, // "concise" | "detailed" | "steps" | "tables" | ""
}

impl UserProfile {
    pub fn is_empty(&self) -> bool {
        self.display_name.is_empty()
            && self.occupation.is_empty()
            && self.purpose.is_empty()
            && self.answer_style.is_empty()
    }

    /// A short, grounded instruction block to prepend to the LLM system prompt so
    /// answers fit the user's role and preferred style. Kept compact for small
    /// local models (Qwen 3–4B on 8GB).
    pub fn to_prompt_context(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut lines = Vec::new();
        if !self.occupation.is_empty() {
            lines.push(format!("- Nghề/lĩnh vực của người dùng: {}", self.occupation));
        }
        if !self.purpose.is_empty() {
            lines.push(format!("- Mục đích dùng app: {}", self.purpose));
        }
        let style = match self.answer_style.as_str() {
            "concise" => Some("Trả lời NGẮN GỌN, đi thẳng ý chính."),
            "detailed" => Some("Trả lời CHI TIẾT, giải thích đầy đủ."),
            "steps" => Some("Trả lời THEO TỪNG BƯỚC, đánh số rõ ràng."),
            "tables" => Some("Ưu tiên trình bày dạng BẢNG khi phù hợp."),
            _ => None,
        };
        if let Some(s) = style {
            lines.push(format!("- Cách trả lời mong muốn: {s}"));
        }
        if lines.is_empty() {
            return String::new();
        }
        format!("Bối cảnh người dùng (để cá nhân hoá, KHÔNG bịa thêm):\n{}\n", lines.join("\n"))
    }
}

// --- Providers -------------------------------------------------------------

/// Try to fetch the profile from the server (source of truth). STUB: no server
/// in Phase 1, so this always returns None. Real impl slots in here later.
fn fetch_server_profile() -> Option<UserProfile> {
    None
}

/// Try to push the profile to the server. STUB: no-op until the backend exists.
fn push_server_profile(_p: &UserProfile) -> bool {
    false
}

/// Load the profile. Prefers the server source of truth when available, else the
/// local cache. Today: local cache (server stub returns None).
pub fn load_profile(conn: &Connection) -> UserProfile {
    if let Some(p) = fetch_server_profile() {
        // Refresh the local cache from the server, then use it.
        let _ = save_local(conn, &p);
        return p;
    }
    load_local(conn)
}

/// Save the profile: write local cache always; best-effort push to server (no-op
/// today). Local cache guarantees the app works offline.
pub fn save_profile(conn: &Connection, p: &UserProfile) -> rusqlite::Result<()> {
    save_local(conn, p)?;
    let _ = push_server_profile(p);
    Ok(())
}

fn load_local(conn: &Connection) -> UserProfile {
    match crate::store::meta_get(conn, PROFILE_KEY) {
        Some(json) => serde_json::from_str(&json).unwrap_or_default(),
        None => UserProfile::default(),
    }
}

fn save_local(conn: &Connection, p: &UserProfile) -> rusqlite::Result<()> {
    let json = serde_json::to_string(p).unwrap_or_else(|_| "{}".to_string());
    crate::store::meta_set(conn, PROFILE_KEY, &json)
}
