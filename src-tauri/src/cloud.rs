//! Local AI step 6: optional "advanced mode" — the user's OWN API key for an
//! OpenAI-compatible service (OpenAI, Google Gemini, Anthropic, a local LM
//! Studio…). Off by default; the app asks for consent before EVERY request
//! (done in the UI), and uses the same grounded prompts as the local model.
//!
//! The key is kept in the operating system's own password store (macOS
//! Keychain, Windows Credential Manager), encrypted with the user's login.
//! Only when that store is unavailable does it fall back to a file only this
//! user can read (0600) in the app's config folder; an older file-stored key
//! is moved into the store on first use. It is never sent back to the web
//! view: the UI only learns whether a key is saved and for which host.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CloudConfig {
    pub base_url: String,
    pub model: String,
    pub key: String,
    /// The key lives in the OS password store (the file's `key` is then empty).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_keychain: bool,
}

/// The OS password store: macOS Keychain / Windows Credential Manager.
mod keychain {
    #[cfg(all(any(target_os = "macos", windows), not(test)))]
    mod imp {
        const SERVICE: &str = "BIZZTALK";
        const USER: &str = "cloud-api-key";
        fn entry() -> Result<keyring::Entry, String> {
            keyring::Entry::new(SERVICE, USER).map_err(|e| e.to_string())
        }
        pub fn set(key: &str) -> Result<(), String> {
            entry()?.set_password(key).map_err(|e| e.to_string())
        }
        pub fn get() -> Result<String, String> {
            entry()?.get_password().map_err(|e| e.to_string())
        }
        pub fn delete() {
            if let Ok(e) = entry() {
                let _ = e.delete_credential();
            }
        }
    }

    /// Other systems (and tests): no store — callers fall back to the private file.
    #[cfg(all(not(any(target_os = "macos", windows)), not(test)))]
    mod imp {
        pub fn set(_: &str) -> Result<(), String> {
            Err("không có kho mật khẩu".into())
        }
        pub fn get() -> Result<String, String> {
            Err("không có kho mật khẩu".into())
        }
        pub fn delete() {}
    }

    /// Tests: an in-memory store that can be switched off.
    #[cfg(test)]
    pub mod imp {
        use std::sync::Mutex;
        pub static STORE: Mutex<(bool, Option<String>)> = Mutex::new((true, None));
        pub fn set(key: &str) -> Result<(), String> {
            let mut s = STORE.lock().unwrap();
            if !s.0 {
                return Err("off".into());
            }
            s.1 = Some(key.into());
            Ok(())
        }
        pub fn get() -> Result<String, String> {
            let s = STORE.lock().unwrap();
            if !s.0 {
                return Err("off".into());
            }
            s.1.clone().ok_or_else(|| "none".into())
        }
        pub fn delete() {
            STORE.lock().unwrap().1 = None;
        }
    }

    pub use imp::*;
}

/// What the UI may see.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CloudPublic {
    pub configured: bool,
    pub base_url: String,
    pub host: String,
    pub model: String,
}

pub fn config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("cloud.json")
}

pub fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '?', '#']).next().unwrap_or("").split('@').next_back().unwrap_or("").to_lowercase()
}

/// The host without its port: "localhost:1234" → "localhost", "[::1]:8080" → "[::1]".
fn bare_host(host: &str) -> &str {
    if host.starts_with('[') {
        return host.split(']').next().map(|h| &host[..h.len() + 1]).unwrap_or(host);
    }
    host.split(':').next().unwrap_or(host)
}

/// A service on this very computer — exact names only, so "localhost.evil.com" is not local.
pub fn is_local(url: &str) -> bool {
    matches!(bare_host(&host_of(url)), "localhost" | "127.0.0.1" | "[::1]")
}

/// https only — except a service on this computer (LM Studio, llama.cpp server).
pub fn check_url(url: &str) -> Result<String, String> {
    let u = url.trim().trim_end_matches('/').to_string();
    let host = host_of(&u);
    let local = is_local(&u);
    if host.is_empty() || !(u.starts_with("https://") || (local && u.starts_with("http://"))) {
        return Err("Địa chỉ API phải bắt đầu bằng https:// (hoặc http://localhost cho máy chủ trên chính máy này).".into());
    }
    Ok(u)
}

/// Write the settings file (never the key when it is in the password store).
fn write_file(config_dir: &Path, cfg: &CloudConfig) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let p = config_path(config_dir);
    let tmp = p.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    #[cfg(unix)]
    {
        // Created private from the first byte (no moment where others could read it).
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(serde_json::to_string(cfg).map_err(|e| e.to_string())?.as_bytes()).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    std::fs::write(&tmp, serde_json::to_string(cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Store `key` in the OS password store when possible; returns what goes in the file.
fn place_key(base_url: String, model: String, key: String) -> CloudConfig {
    if key.is_empty() {
        keychain::delete();
        return CloudConfig { base_url, model, key, in_keychain: false };
    }
    match keychain::set(&key) {
        Ok(()) => CloudConfig { base_url, model, key: String::new(), in_keychain: true },
        Err(_) => CloudConfig { base_url, model, key, in_keychain: false },
    }
}

/// Where the key is kept, without touching it: "keychain" | "file" | "none".
pub fn key_location(config_dir: &Path) -> &'static str {
    let Some(cfg) = std::fs::read_to_string(config_path(config_dir)).ok().and_then(|r| serde_json::from_str::<CloudConfig>(&r).ok()) else {
        return "none";
    };
    if cfg.in_keychain {
        "keychain"
    } else if cfg.key.is_empty() {
        "none"
    } else {
        "file"
    }
}

pub fn load(config_dir: &Path) -> Option<CloudConfig> {
    let raw = std::fs::read_to_string(config_path(config_dir)).ok()?;
    let mut cfg: CloudConfig = serde_json::from_str(&raw).ok()?;
    if cfg.in_keychain {
        cfg.key = keychain::get().unwrap_or_default();
    } else if !cfg.key.is_empty() {
        // Older versions kept the key in the file: move it into the password store.
        let disk = place_key(cfg.base_url.clone(), cfg.model.clone(), cfg.key.clone());
        if disk.in_keychain && write_file(config_dir, &disk).is_err() {
            keychain::delete();
        }
    }
    cfg.in_keychain = false;
    Some(cfg)
}

pub fn public(cfg: Option<&CloudConfig>) -> CloudPublic {
    match cfg {
        Some(c) if !c.key.is_empty() || is_local(&c.base_url) => CloudPublic {
            configured: true,
            base_url: c.base_url.clone(),
            host: host_of(&c.base_url),
            model: c.model.clone(),
        },
        Some(c) => CloudPublic { configured: false, base_url: c.base_url.clone(), host: host_of(&c.base_url), model: c.model.clone() },
        None => CloudPublic { configured: false, base_url: String::new(), host: String::new(), model: String::new() },
    }
}

/// Save settings; an empty `key` keeps the key already saved.
pub fn save(config_dir: &Path, base_url: &str, model: &str, key: &str) -> Result<CloudPublic, String> {
    let base_url = check_url(base_url)?;
    if model.trim().is_empty() {
        return Err("Hãy nhập tên mô hình (VD: gpt-4o-mini).".into());
    }
    let old = load(config_dir).unwrap_or_default();
    // Keep the old key only for the same service: a key must never travel to another host.
    let same_host = !old.base_url.is_empty() && host_of(&old.base_url) == host_of(&base_url);
    let key = if !key.trim().is_empty() {
        key.trim().to_string()
    } else if same_host {
        old.key
    } else {
        String::new()
    };
    let model = model.trim().to_string();
    let disk = place_key(base_url.clone(), model.clone(), key.clone());
    write_file(config_dir, &disk)?;
    Ok(public(Some(&CloudConfig { base_url, model, key, in_keychain: false })))
}

pub fn clear(config_dir: &Path) {
    let _ = std::fs::remove_file(config_path(config_dir));
    keychain::delete();
}

/// One chat completion (OpenAI-compatible `/chat/completions`).
pub fn complete(cfg: &CloudConfig, prompt: &str) -> Result<String, String> {
    let mut req = ureq::post(&format!("{}/chat/completions", cfg.base_url.trim_end_matches('/')))
        .timeout(Duration::from_secs(180))
        .set("Content-Type", "application/json");
    if !cfg.key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.key));
    }
    let resp = req.send_json(serde_json::json!({
        "model": cfg.model,
        "messages": [{ "role": "user", "content": prompt }],
        "temperature": 0.1
    }));
    let body: serde_json::Value = match resp {
        Ok(r) => r.into_json().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, r)) => {
            let detail: String = r.into_string().unwrap_or_default().chars().take(200).collect();
            return Err(match code {
                401 | 403 => "API key không đúng, đã hết hạn hoặc không có quyền dùng mô hình này.".to_string(),
                404 => format!("Không tìm thấy mô hình “{}” hoặc địa chỉ API sai.", cfg.model),
                429 => "Dịch vụ báo hết lượt dùng / quá tải — thử lại sau hoặc kiểm tra gói cước.".to_string(),
                _ => format!("Dịch vụ AI trả lỗi {code}: {detail}"),
            });
        }
        Err(e) => return Err(format!("Không kết nối được dịch vụ AI ({}): {e}", host_of(&cfg.base_url))),
    };
    let text = body["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return Err("Dịch vụ AI không trả lời nội dung.".into());
    }
    Ok(crate::llm::clean_answer(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_is_private_and_key_never_exposed() {
        let dir = std::env::temp_dir().join(format!("bz_cloud_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(save(&dir, "http://api.example.com/v1", "m", "k").is_err(), "plain http refused");
        assert!(save(&dir, "https://api.example.com/v1", " ", "k").is_err(), "model required");
        let p = save(&dir, "https://api.openai.com/v1/", "gpt-4o-mini", "sk-test-123").unwrap();
        assert_eq!(p, CloudPublic { configured: true, base_url: "https://api.openai.com/v1".into(), host: "api.openai.com".into(), model: "gpt-4o-mini".into() });
        assert!(!serde_json::to_string(&p).unwrap().contains("sk-test"), "UI never sees the key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(config_path(&dir)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Empty key on re-save keeps the old one.
        save(&dir, "https://api.openai.com/v1", "gpt-4.1-mini", "").unwrap();
        assert_eq!(load(&dir).unwrap().key, "sk-test-123");
        // Changing the service with an empty key box must not carry the old key along.
        save(&dir, "https://api.other-ai.example/v1", "m", "").unwrap();
        assert_eq!(load(&dir).unwrap().key, "", "old key never sent to a new host");
        assert!(save(&dir, "http://localhost:1234/v1", "local", "").is_ok(), "local server over http is fine");
        assert!(save(&dir, "http://[::1]:8080/v1", "local", "").is_ok());
        for bad in ["http://localhost.evil.com/v1", "http://127.0.0.1.nip.io/v1", "http://localhostx:80/v1"] {
            assert!(check_url(bad).is_err(), "{bad} is not this computer");
        }
        clear(&dir);
        assert!(!public(load(&dir).as_ref()).configured);

        // The key goes to the OS password store, never into the file.
        save(&dir, "https://api.openai.com/v1", "gpt-4o-mini", "sk-store-1").unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(!raw.contains("sk-store") && raw.contains("in_keychain"), "{raw}");
        assert_eq!(load(&dir).unwrap().key, "sk-store-1");
        // An older file-stored key moves into the store on first read.
        std::fs::write(config_path(&dir), r#"{"base_url":"https://api.openai.com/v1","model":"m","key":"sk-old-file"}"#).unwrap();
        assert_eq!(load(&dir).unwrap().key, "sk-old-file");
        assert!(!std::fs::read_to_string(config_path(&dir)).unwrap().contains("sk-old"), "migrated out of the file");
        assert_eq!(load(&dir).unwrap().key, "sk-old-file");
        clear(&dir);
        assert!(keychain::get().is_err(), "clearing also empties the store");
        // No password store available: falls back to the private file.
        keychain::imp::STORE.lock().unwrap().0 = false;
        save(&dir, "https://api.openai.com/v1", "m", "sk-fallback").unwrap();
        assert_eq!(load(&dir).unwrap().key, "sk-fallback");
        keychain::imp::STORE.lock().unwrap().0 = true;
        clear(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(host_of("https://user@generativelanguage.googleapis.com/v1beta/openai"), "generativelanguage.googleapis.com");
    }

    #[test]
    fn calls_openai_compatible_endpoint() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", server.server_addr());
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (i, mut rq) in server.incoming_requests().take(2).enumerate() {
                let mut body = String::new();
                rq.as_reader().read_to_string(&mut body).unwrap();
                let auth = rq.headers().iter().find(|h| h.field.equiv("Authorization")).map(|h| h.value.to_string()).unwrap_or_default();
                seen.push((rq.url().to_string(), auth, body));
                let resp = if i == 0 {
                    tiny_http::Response::from_string(r#"{"choices":[{"message":{"content":"TRẢ LỜI: Giá thuê là 8.000.000 đồng/tháng."}}]}"#)
                } else {
                    tiny_http::Response::from_string("{}").with_status_code(401)
                };
                rq.respond(resp).unwrap();
            }
            seen
        });
        let cfg = CloudConfig { base_url: base, model: "gpt-x".into(), key: "sk-1".into(), in_keychain: false };
        assert_eq!(complete(&cfg, "hỏi").unwrap(), "Giá thuê là 8.000.000 đồng/tháng.");
        assert!(complete(&cfg, "hỏi").unwrap_err().contains("API key"));
        let seen = h.join().unwrap();
        assert_eq!(seen[0].0, "/v1/chat/completions");
        assert_eq!(seen[0].1, "Bearer sk-1");
        let v: serde_json::Value = serde_json::from_str(&seen[0].2).unwrap();
        assert_eq!(v["model"], "gpt-x");
        assert_eq!(v["messages"][0]["content"], "hỏi");
    }
}
