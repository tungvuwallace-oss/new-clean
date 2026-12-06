//! "Giúp cải thiện BIZZTALK" — opt-in usage statistics, sent only when the user
//! agreed (the screen decides and shows exactly what is queued).
//!
//! Safety here, on top of the screen's own filtering:
//! - The address is fixed when the app is built (`BIZZTALK_TELEMETRY_URL`); the
//!   web view cannot send anywhere else. No address = nothing is ever sent.
//! - https only, small bodies only, short timeout, no cookies, no redirects.
//! - The body is re-checked: it must be JSON with the expected shape, and it is
//!   refused when it looks like it carries a file path, an e-mail address or a
//!   long number (CCCD, phone, account).

use std::time::Duration;

pub const MAX_BODY: usize = 256 * 1024;

/// The collector address compiled into this build, if any.
pub fn endpoint() -> Option<&'static str> {
    option_env!("BIZZTALK_TELEMETRY_URL").map(str::trim).filter(|u| u.starts_with("https://") && u.len() > 12)
}

fn looks_personal(s: &str) -> bool {
    let path = s.contains(":\\\\") || s.contains("/Users/") || s.contains("/home/") || s.contains("\\\\Users\\\\");
    let email = s.split(|c: char| c.is_whitespace() || c == '"').any(|w| {
        let parts: Vec<&str> = w.split('@').collect();
        parts.len() == 2 && !parts[0].is_empty() && parts[1].contains('.')
    });
    let mut run = 0;
    let mut long_number = false;
    for c in s.chars() {
        run = if c.is_ascii_digit() { run + 1 } else { 0 };
        // Timestamps are 10 digits: allow up to 10, refuse 11+ (CCCD = 12, phone = 10-11 with a 0/84 prefix).
        if run > 10 {
            long_number = true;
        }
    }
    path || email || long_number
}

/// Check a batch before it leaves the computer.
/// `kind` = "events" (statistics) or "feedback" (text the user wrote and chose to send).
pub fn check_body(body: &str, kind: &str) -> Result<(), String> {
    if body.len() > MAX_BODY {
        return Err("Gói dữ liệu quá lớn".into());
    }
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "Gói dữ liệu không hợp lệ".to_string())?;
    if v["v"] != 1 || v["kind"] != kind || !v["id"].is_string() {
        return Err("Gói dữ liệu không đúng mẫu".into());
    }
    match kind {
        "events" => {
            if !v["events"].is_array() {
                return Err("Gói dữ liệu không đúng mẫu".into());
            }
            if looks_personal(body) {
                return Err("Gói dữ liệu có vẻ chứa thông tin cá nhân — không gửi".into());
            }
        }
        "feedback" => {
            if !v["text"].is_string() {
                return Err("Góp ý trống".into());
            }
        }
        _ => return Err("Loại dữ liệu lạ".into()),
    }
    Ok(())
}

pub fn send(url: &str, body: &str, kind: &str) -> Result<(), String> {
    check_body(body, kind)?;
    let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(20)).build();
    match agent.post(url).set("Content-Type", "text/plain;charset=utf-8").send_string(body) {
        // Google Apps Script answers a POST with a redirect after storing it.
        Ok(r) if r.status() < 400 => Ok(()),
        Ok(r) => Err(format!("Máy chủ trả lỗi {}", r.status())),
        Err(ureq::Error::Status(code, _)) if (300..400).contains(&code) => Ok(()),
        Err(ureq::Error::Status(code, _)) => Err(format!("Máy chủ trả lỗi {code}")),
        Err(e) => Err(format!("Chưa gửi được (không có mạng?): {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const OK: &str = r#"{"v":1,"kind":"events","id":"a1b2","events":[{"e":"tool_open","t":1796500000,"p":{"tool":"pdfsmall"}}]}"#;

    #[test]
    fn only_clean_batches_pass() {
        assert!(check_body(OK, "events").is_ok());
        assert!(check_body(OK, "feedback").is_err(), "kind must match");
        assert!(check_body("not json", "events").is_err());
        assert!(check_body(r#"{"v":2,"kind":"events","id":"x","events":[]}"#, "events").is_err());
        for bad in ["/Users/lan/Desktop/CCCD.jpg", "C:\\\\Users\\\\lan", "lan@gmail.com", "079203001234", "84912345678"] {
            let b = OK.replace("pdfsmall", bad);
            assert!(check_body(&b, "events").is_err(), "{bad}");
        }
        let fb = r#"{"v":1,"kind":"feedback","id":"a1","text":"Nút nén PDF khó tìm"}"#;
        assert!(check_body(fb, "feedback").is_ok());
        assert!(check_body(&"x".repeat(MAX_BODY + 1), "events").is_err());
        assert!(endpoint().is_none() || endpoint().unwrap().starts_with("https://"));
    }

    #[test]
    fn posts_and_accepts_a_redirect() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/exec", server.server_addr());
        let h = std::thread::spawn(move || {
            let mut rq = server.recv().unwrap();
            let mut body = String::new();
            rq.as_reader().read_to_string(&mut body).unwrap();
            let loc = "Location: /echo".parse::<tiny_http::Header>().unwrap();
            rq.respond(tiny_http::Response::empty(302).with_header(loc)).unwrap();
            body
        });
        send(&url, OK, "events").unwrap();
        assert_eq!(h.join().unwrap(), OK);
        assert!(send(&url, "{}", "events").is_err(), "checked before sending");
    }
}
