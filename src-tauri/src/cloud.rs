//! Local AI step 6: optional "advanced mode" — the user's OWN API key for an
//! OpenAI-compatible service (OpenAI, Google Gemini, Anthropic, a local LM
//! Studio…). Off by default; the app asks for consent before EVERY request
//! (done in the UI), and uses the same grounded prompts as the local model.
//!
//! The key is kept in a file only this user can read (0600 on macOS/Linux) in
//! the app's config folder. It is never sent back to the web view: the UI only
//! learns whether a key is saved and for which host.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CloudConfig {
    pub base_url: String,
    pub model: String,
    pub key: String,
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

pub fn load(config_dir: &Path) -> Option<CloudConfig> {
    let raw = std::fs::read_to_string(config_path(config_dir)).ok()?;
    serde_json::from_str(&raw).ok()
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
    let cfg = CloudConfig { base_url, model: model.trim().to_string(), key };
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let p = config_path(config_dir);
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string(&cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
    Ok(public(Some(&cfg)))
}

pub fn clear(config_dir: &Path) {
    let _ = std::fs::remove_file(config_path(config_dir));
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
        let cfg = CloudConfig { base_url: base, model: "gpt-x".into(), key: "sk-1".into() };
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
