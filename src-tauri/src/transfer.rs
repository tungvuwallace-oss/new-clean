//! Phone ↔ computer transfer over the local Wi-Fi, by QR code (roadmap wave 3).
//!
//! The app starts a tiny HTTP server on this computer's LAN address. The QR
//! code holds `http://<lan-ip>:<port>/<token>/`; the phone opens it in any
//! browser — no app to install — and can send files to the computer and
//! download the files the user chose to share.
//!
//! Safety:
//! - Every URL needs the 128-bit random token; anything else gets a bare 404.
//! - Listens on all interfaces (so every LAN address of this computer works —
//!   Wi-Fi, Ethernet, a second adapter) but answers only devices whose own
//!   address is private/local (192.168.x, 10.x, 172.16–31.x, link-local);
//!   anything from a public address is dropped.
//! - Uploads land only in the chosen folder, under sanitised unique names,
//!   written to a temp file first; per-file size cap.
//! - Only the files the user explicitly shared can be downloaded (by index).
//! - Stops on request, or by itself after 15 minutes without activity.
//! - Programs and scripts (.exe, .app, .bat, .sh, .apk, macros…) are refused:
//!   nothing that can run lands on the computer from the network.
//! - The token is compared in constant time; an address that guesses wrong
//!   too often is ignored for the rest of the session.
//! - Every answer carries strict security headers (CSP with a per-page nonce,
//!   nosniff, no-referrer, no-store, no framing).

use serde::Serialize;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::tools::{commit, stem_of, temp_for, unique_path};

pub const MAX_UPLOAD: u64 = 4 * 1024 * 1024 * 1024;
pub const IDLE_STOP: Duration = Duration::from_secs(15 * 60);
/// Wrong-token requests one address may make before it is ignored.
const MAX_BAD_TRIES: u32 = 20;

/// Files that can run code when opened (or macros that can). Refused on upload.
const RUNNABLE: &[&str] = &[
    "exe", "com", "scr", "pif", "cpl", "msi", "msp", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta",
    "reg", "lnk", "url", "inf", "dll", "jar", "app", "command", "sh", "bash", "zsh", "csh", "pkg", "mpkg", "dmg", "workflow", "scpt",
    "applescript", "terminal", "webloc", "dylib", "so", "run", "appimage", "deb", "rpm", "apk", "xapk", "ipa", "docm", "xlsm", "pptm",
    "dotm", "xltm", "potm", "ppam", "xlam", "iso", "img", "vhd", "vhdx",
];

/// True when `name` is a program, script, installer or macro document.
pub fn is_runnable(name: &str) -> bool {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    RUNNABLE.contains(&ext.as_str())
}

/// Same-length byte comparison that does not stop at the first difference.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Headers sent with every answer. `nonce` allows the page's own script only.
fn secure(resp: tiny_http::Response<impl Read>, nonce: Option<&str>) -> tiny_http::Response<impl Read> {
    let csp = match nonce {
        Some(n) => format!(
            "default-src 'none'; script-src 'nonce-{n}'; style-src 'nonce-{n}'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
        ),
        None => "default-src 'none'; sandbox; frame-ancestors 'none'".into(),
    };
    let mut r = resp;
    for h in [
        format!("Content-Security-Policy: {csp}"),
        "X-Content-Type-Options: nosniff".into(),
        "Referrer-Policy: no-referrer".into(),
        "X-Frame-Options: DENY".into(),
        "Cache-Control: no-store".into(),
        "Cross-Origin-Resource-Policy: same-origin".into(),
        "Permissions-Policy: camera=(), microphone=(), geolocation=()".into(),
    ] {
        r = r.with_header(h.parse::<tiny_http::Header>().unwrap());
    }
    r
}

#[derive(Serialize, Clone, Debug)]
pub struct TransferInfo {
    pub url: String,
    pub qr_svg: String,
    pub dest: String,
    pub shared: Vec<String>,
    /// Other addresses of this computer the phone can try when the first one
    /// does not open (second adapter, Ethernet + Wi-Fi, VPN active…).
    pub alternates: Vec<AltAddress>,
}

#[derive(Serialize, Clone, Debug)]
pub struct AltAddress {
    pub url: String,
    pub qr_svg: String,
    /// Interface name as the OS reports it (e.g. "en0", "Wi-Fi").
    pub label: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TransferEvent {
    Received { name: String, path: String, size: u64 },
    Sent { name: String },
    Stopped { reason: String },
}

struct Running {
    stop: Arc<AtomicBool>,
    info: TransferInfo,
}

fn slot() -> &'static Mutex<Option<Running>> {
    static S: OnceLock<Mutex<Option<Running>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// Private / local addresses a phone on the same network can have.
pub fn is_local_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // link-local
                || v6.to_ipv4_mapped().map(|v4| v4.is_private() || v4.is_link_local() || v4.is_loopback()).unwrap_or(false)
        }
    }
}

/// Interface names that are almost never the shared home/office Wi-Fi:
/// VPNs, virtual machines, containers, Apple peer-to-peer links.
fn virtual_iface(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "utun", "tun", "tap", "ppp", "ipsec", "wg", "zt", "tailscale", "vpn", "vethernet", "hyper-v",
        "vmnet", "vmware", "vbox", "virtualbox", "parallels", "docker", "br-", "bridge", "veth", "awdl",
        "llw", "anpi", "gif", "stf", "loopback", "npcap", "wsl", "nordlynx", "proton", "cisco", "fortinet",
        "openvpn", "wireguard", "radmin", "hamachi",
    ]
    .iter()
    .any(|k| n.contains(k))
}

/// Score one IPv4 address of this computer: higher = more likely the LAN the phone is on.
pub fn score_candidate(name: &str, ip: std::net::Ipv4Addr, is_default_route: bool) -> Option<i32> {
    let o = ip.octets();
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() {
        return None;
    }
    // 100.64/10 = carrier-grade NAT / Tailscale; 198.18/15 = benchmarking & some VPN/proxy tools.
    if (o[0] == 100 && (64..128).contains(&o[1])) || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) {
        return None;
    }
    if !ip.is_private() {
        return None; // public address: phones on the LAN cannot use it, and we never advertise it
    }
    let mut s = match o[0] {
        192 => 300,
        10 => 200,
        _ => 150, // 172.16–31
    };
    let n = name.to_ascii_lowercase();
    if virtual_iface(&n) {
        s -= 400;
    }
    if n.starts_with("en") || n.starts_with("wl") || n.starts_with("eth") || n.contains("wi-fi") || n.contains("wifi") || n.contains("wlan") || n.contains("ethernet") || n.contains("wireless") {
        s += 100;
    }
    if is_default_route {
        s += 150;
    }
    Some(s)
}

/// The address the OS would use to reach the Internet (no packet is sent).
fn default_route_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").or_else(|_| s.connect("192.168.1.1:9")).ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

/// This computer's LAN addresses, best first, with their interface names.
pub fn lan_candidates() -> Vec<(String, IpAddr)> {
    let route = default_route_ip();
    let mut c: Vec<(i32, String, IpAddr)> = Vec::new();
    if let Ok(list) = if_addrs::get_if_addrs() {
        for i in list {
            if let IpAddr::V4(v4) = i.ip() {
                if let Some(sc) = score_candidate(&i.name, v4, route == Some(IpAddr::V4(v4))) {
                    if !c.iter().any(|(_, _, ip)| *ip == IpAddr::V4(v4)) {
                        c.push((sc, i.name.clone(), IpAddr::V4(v4)));
                    }
                }
            }
        }
    }
    // Interface listing failed or found nothing: fall back to the routing trick.
    if c.is_empty() {
        if let Some(IpAddr::V4(v4)) = route {
            if v4.is_private() {
                c.push((0, String::new(), IpAddr::V4(v4)));
            }
        }
    }
    c.sort_by(|a, b| b.0.cmp(&a.0));
    c.into_iter().map(|(_, n, ip)| (n, ip)).collect()
}

/// Best LAN address (kept for callers that need just one).
pub fn lan_ip() -> Result<IpAddr, String> {
    lan_candidates()
        .into_iter()
        .next()
        .map(|(_, ip)| ip)
        .ok_or_else(|| "Máy chưa kết nối Wi-Fi hoặc mạng nội bộ (không thấy địa chỉ mạng nội bộ nào).".into())
}

fn random_token() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Safe file name from what the phone sent: last path component, no control
/// or reserved characters, not hidden, not empty, length-capped.
pub fn sanitize_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let mut s: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    s = s.trim().trim_start_matches('.').trim().to_string();
    if s.chars().count() > 150 {
        let ext = Path::new(&s).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        let stem: String = s.chars().take(140).collect();
        s = if ext.is_empty() { stem } else { format!("{stem}.{ext}") };
    }
    if s.is_empty() {
        "file".into()
    } else {
        s
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn query_param(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| percent_decode(v))
    })
}

fn qr_svg(url: &str) -> String {
    match qrcode::QrCode::new(url.as_bytes()) {
        Ok(code) => code
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(240, 240)
            .quiet_zone(true)
            .dark_color(qrcode::render::svg::Color("#000000"))
            .light_color(qrcode::render::svg::Color("#ffffff"))
            .build(),
        Err(_) => String::new(),
    }
}

/// Start (or restart) the transfer server.
pub fn start(dest: PathBuf, shared: Vec<PathBuf>, on_event: Arc<dyn Fn(TransferEvent) + Send + Sync>) -> Result<TransferInfo, String> {
    stop("restart");
    fs::create_dir_all(&dest).map_err(|e| format!("Không tạo được thư mục nhận: {e}"))?;
    start_on(lan_candidates(), dest, shared, on_event)
}

fn start_on(
    cands: Vec<(String, IpAddr)>,
    dest: PathBuf,
    shared: Vec<PathBuf>,
    on_event: Arc<dyn Fn(TransferEvent) + Send + Sync>,
) -> Result<TransferInfo, String> {
    if cands.is_empty() {
        return Err("Máy chưa kết nối Wi-Fi hoặc mạng nội bộ (không thấy địa chỉ mạng nội bộ nào).".into());
    }
    // All interfaces: whichever address the phone can reach works (peers are filtered in serve()).
    let server = tiny_http::Server::http(SocketAddr::from(([0, 0, 0, 0], 0))).map_err(|e| format!("Không mở được cổng mạng: {e}"))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("Không lấy được cổng")?;
    let token = random_token()?;
    let url_for = |ip: &IpAddr| match ip {
        IpAddr::V6(v6) => format!("http://[{v6}]:{port}/{token}/"),
        IpAddr::V4(v4) => format!("http://{v4}:{port}/{token}/"),
    };
    let url = url_for(&cands[0].1);
    let alternates = cands[1..]
        .iter()
        .take(4)
        .map(|(name, ip)| {
            let u = url_for(ip);
            AltAddress { qr_svg: qr_svg(&u), url: u, label: name.clone() }
        })
        .collect();
    let info = TransferInfo {
        qr_svg: qr_svg(&url),
        url,
        dest: dest.to_string_lossy().to_string(),
        shared: shared.iter().map(|p| p.to_string_lossy().to_string()).collect(),
        alternates,
    };
    let stop_flag = Arc::new(AtomicBool::new(false));
    *slot().lock().unwrap() = Some(Running { stop: stop_flag.clone(), info: info.clone() });
    std::thread::spawn(move || serve(server, token, dest, shared, stop_flag, on_event));
    Ok(info)
}

/// Stop the server if running.
pub fn stop(_reason: &str) {
    if let Some(r) = slot().lock().unwrap().take() {
        r.stop.store(true, Ordering::SeqCst);
    }
}

pub fn current() -> Option<TransferInfo> {
    slot().lock().unwrap().as_ref().map(|r| r.info.clone())
}

fn serve(
    server: tiny_http::Server,
    token: String,
    dest: PathBuf,
    shared: Vec<PathBuf>,
    stop_flag: Arc<AtomicBool>,
    on_event: Arc<dyn Fn(TransferEvent) + Send + Sync>,
) {
    let last = AtomicU64::new(0);
    let started = Instant::now();
    let prefix = format!("/{token}/");
    let mut bad: std::collections::HashMap<IpAddr, u32> = std::collections::HashMap::new();
    loop {
        if stop_flag.load(Ordering::SeqCst) {
            on_event(TransferEvent::Stopped { reason: "stopped".into() });
            return;
        }
        let idle = started.elapsed().as_secs().saturating_sub(last.load(Ordering::Relaxed));
        if idle > IDLE_STOP.as_secs() {
            stop_flag.store(true, Ordering::SeqCst);
            let mut s = slot().lock().unwrap();
            if s.as_ref().map(|r| Arc::ptr_eq(&r.stop, &stop_flag)).unwrap_or(false) {
                *s = None;
            }
            on_event(TransferEvent::Stopped { reason: "idle".into() });
            return;
        }
        let req = match server.recv_timeout(Duration::from_millis(500)) {
            Ok(Some(r)) => r,
            Ok(None) => continue,
            Err(_) => continue,
        };
        // Only devices on the local network (private / link-local addresses).
        let Some(peer) = req.remote_addr().map(|a| a.ip()).filter(|ip| is_local_peer(*ip)) else {
            continue; // dropping the request closes the connection without an answer
        };
        if bad.get(&peer).copied().unwrap_or(0) >= MAX_BAD_TRIES {
            continue; // too many wrong guesses: unanswered (tiny_http closes it with a bare 500)
        }
        let url = req.url().to_string();
        let path = url.split('?').next().unwrap_or("").to_string();
        // "/<token>" or "/<token>/<rest>", token compared in constant time.
        let after = path.strip_prefix('/').unwrap_or("");
        let (given, tail) = match after.split_once('/') {
            Some((g, t)) => (g, Some(t)),
            None => (after, None),
        };
        if !ct_eq(given.as_bytes(), token.as_bytes()) {
            *bad.entry(peer).or_insert(0) += 1;
            let _ = req.respond(secure(tiny_http::Response::empty(404), None));
            continue;
        }
        last.store(started.elapsed().as_secs(), Ordering::Relaxed);
        // Some scanners / browsers drop the trailing slash: send them to the page.
        let Some(rest) = tail else {
            let loc = format!("Location: {prefix}").parse::<tiny_http::Header>().unwrap();
            let _ = req.respond(secure(tiny_http::Response::empty(302).with_header(loc), None));
            continue;
        };
        match (req.method(), rest) {
            // Link checkers (some QR apps, chat previews) ask with HEAD first.
            (tiny_http::Method::Head, "") => {
                let resp = tiny_http::Response::empty(200)
                    .with_header("Content-Type: text/html; charset=utf-8".parse::<tiny_http::Header>().unwrap());
                let _ = req.respond(secure(resp, None));
            }
            (tiny_http::Method::Get, "") => {
                let nonce = random_token().unwrap_or_else(|_| "x".into());
                let page = page_html(&shared, &nonce);
                let resp = tiny_http::Response::from_string(page)
                    .with_header("Content-Type: text/html; charset=utf-8".parse::<tiny_http::Header>().unwrap());
                let _ = req.respond(secure(resp, Some(&nonce)));
            }
            (tiny_http::Method::Put, "up") => {
                let name = sanitize_name(&query_param(&url, "name").unwrap_or_default());
                if is_runnable(&name) {
                    let msg = "Không nhận chương trình / file cài đặt / file có macro (vì an toàn cho máy tính)";
                    let _ = req.respond(secure(tiny_http::Response::from_string(msg).with_status_code(415), None));
                    continue;
                }
                let declared = req.body_length().map(|n| n as u64);
                if declared.map(|n| n > MAX_UPLOAD).unwrap_or(false) {
                    let _ = req.respond(secure(tiny_http::Response::from_string("File quá lớn (tối đa 4 GB)").with_status_code(413), None));
                    continue;
                }
                let mut req = req;
                match receive(req.as_reader(), &dest, &name) {
                    Ok((p, size)) => {
                        on_event(TransferEvent::Received {
                            name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                            path: p.to_string_lossy().to_string(),
                            size,
                        });
                        let _ = req.respond(secure(tiny_http::Response::from_string("ok"), None));
                    }
                    Err(e) => {
                        let _ = req.respond(secure(tiny_http::Response::from_string(e).with_status_code(400), None));
                    }
                }
            }
            (tiny_http::Method::Get, r) if r.starts_with("dl/") => {
                let idx: Option<usize> = r[3..].parse().ok();
                match idx.and_then(|i| shared.get(i)).and_then(|p| fs::File::open(p).ok().map(|f| (p, f))) {
                    Some((p, f)) => {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
                        let enc: String = name
                            .bytes()
                            .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
                            .collect();
                        // A calendar opens straight in the phone's Calendar ("Thêm tất cả"); anything
                        // else is a plain download.
                        let ics = name.to_ascii_lowercase().ends_with(".ics");
                        let (disp, ctype) = if ics { ("inline", "text/calendar; charset=utf-8") } else { ("attachment", "application/octet-stream") };
                        let cd = format!("Content-Disposition: {disp}; filename=\"download\"; filename*=UTF-8''{enc}");
                        let resp = tiny_http::Response::from_file(f)
                            .with_header(cd.parse::<tiny_http::Header>().unwrap())
                            .with_header(format!("Content-Type: {ctype}").parse::<tiny_http::Header>().unwrap());
                        let _ = req.respond(secure(resp, None));
                        on_event(TransferEvent::Sent { name });
                    }
                    None => {
                        let _ = req.respond(secure(tiny_http::Response::empty(404), None));
                    }
                }
            }
            _ => {
                let _ = req.respond(secure(tiny_http::Response::empty(404), None));
            }
        }
    }
}

/// Stream one upload into `dest` under a unique, sanitised name.
pub fn receive(body: &mut dyn Read, dest: &Path, name: &str) -> Result<(PathBuf, u64), String> {
    let p = Path::new(name);
    let ext = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let wanted = unique_path(dest, &stem_of(p), &ext);
    let tmp = temp_for(&wanted);
    let r = (|| -> Result<u64, String> {
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        loop {
            let n = body.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > MAX_UPLOAD {
                return Err("File quá lớn (tối đa 4 GB)".into());
            }
            f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
        Ok(total)
    })();
    match r {
        Ok(size) => Ok((commit(&tmp, &wanted).map_err(|e| e.to_string())?, size)),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The page the phone sees (Vietnamese, large touch targets, no external assets).
fn page_html(shared: &[PathBuf], nonce: &str) -> String {
    let mut list = String::new();
    for (i, p) in shared.iter().enumerate() {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        list.push_str(&format!("<a class=\"dl\" href=\"dl/{i}\">⬇ {}</a>", html_escape(&name)));
    }
    let shared_block = if shared.is_empty() {
        String::new()
    } else {
        format!("<h2>Tải từ máy tính về điện thoại</h2>{list}")
    };
    PAGE.replace("{{SHARED}}", &shared_block).replace("{{NONCE}}", nonce)
}

const PAGE: &str = r#"<!doctype html><html lang="vi"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>BIZZTALK — Gửi file</title>
<style nonce="{{NONCE}}">
body{margin:0;font-family:-apple-system,Segoe UI,Roboto,sans-serif;background:#0d1424;color:#eef2fb}
main{max-width:520px;margin:0 auto;padding:24px 18px 40px}
h1{font-size:26px;margin:4px 0 6px}h2{font-size:19px;margin:28px 0 10px}
p{color:#b4bfda;font-size:16px;line-height:1.5;margin:0 0 16px}
label.pick{display:block;padding:22px;border:2px dashed #5865f2;border-radius:16px;text-align:center;font-size:19px;font-weight:700;background:#161f36}
input[type=file]{display:none}
button{width:100%;margin-top:14px;min-height:56px;border:0;border-radius:14px;background:#5865f2;color:#fff;font-size:19px;font-weight:700}
button:disabled{opacity:.5}
.row{display:flex;justify-content:space-between;gap:10px;padding:10px 4px;border-bottom:1px solid #26335a;font-size:15px}
.ok{color:#6ee7a0}.err{color:#ff8a8a}
.bar{height:8px;border-radius:4px;background:#26335a;overflow:hidden;margin-top:12px}.bar>i{display:block;height:100%;width:0;background:#5865f2}
a.dl{display:block;padding:16px;margin:8px 0;border-radius:12px;background:#161f36;color:#eef2fb;text-decoration:none;font-size:17px;border:1px solid #26335a}
</style></head><body><main>
<h1>Gửi file vào máy tính</h1>
<p>Chọn ảnh, video hoặc tài liệu trên điện thoại. File được gửi thẳng qua Wi-Fi nhà bạn, không qua Internet.</p>
<label class="pick">📎 Chọn file<input id="f" type="file" multiple></label>
<button id="go" disabled>Gửi</button>
<div class="bar"><i id="bar"></i></div>
<div id="log"></div>
{{SHARED}}
</main><script nonce="{{NONCE}}">
const f=document.getElementById('f'),go=document.getElementById('go'),log=document.getElementById('log'),bar=document.getElementById('bar');
f.onchange=()=>{go.disabled=!f.files.length;go.textContent=f.files.length?('Gửi '+f.files.length+' file'):'Gửi'};
function row(t,c){const d=document.createElement('div');d.className='row';d.innerHTML='<span></span><span class="'+c+'"></span>';d.children[0].textContent=t;log.prepend(d);return d.children[1]}
function up(file){return new Promise(res=>{const st=row(file.name,'');st.textContent='Đang gửi…';
const x=new XMLHttpRequest();x.open('PUT','up?name='+encodeURIComponent(file.name));
x.upload.onprogress=e=>{if(e.lengthComputable)bar.style.width=(e.loaded/e.total*100)+'%'};
x.onload=()=>{const ok=x.status==200;st.textContent=ok?'Đã gửi ✓':(x.responseText||'Lỗi');st.className=ok?'ok':'err';res()};
x.onerror=()=>{st.textContent='Mất kết nối';st.className='err';res()};x.send(file)})}
go.onclick=async()=>{go.disabled=true;for(const file of f.files){bar.style.width='0';await up(file)}f.value='';go.textContent='Gửi'};
</script></body></html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sanitised() {
        assert_eq!(sanitize_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_name("C:\\Users\\a\\ảnh 1.jpg"), "ảnh 1.jpg");
        assert_eq!(sanitize_name(".hidden"), "hidden");
        assert_eq!(sanitize_name("a<b>:c?.txt"), "abc.txt");
        assert_eq!(sanitize_name(""), "file");
        assert_eq!(sanitize_name("..."), "file");
        assert!(sanitize_name(&"x".repeat(400)).chars().count() <= 150);
    }

    #[test]
    fn query_and_percent_decoding() {
        assert_eq!(query_param("/t/up?name=%E1%BA%A3nh%201.jpg", "name").as_deref(), Some("ảnh 1.jpg"));
        assert_eq!(query_param("/t/up?a=1&name=x", "name").as_deref(), Some("x"));
        assert!(query_param("/t/up", "name").is_none());
    }

    #[test]
    fn receive_writes_unique_files() {
        let d = std::env::temp_dir().join(format!("bz-transfer-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.jpg"), b"old").unwrap();
        let (p, n) = receive(&mut &b"new data"[..], &d, "a.jpg").unwrap();
        assert_eq!(n, 8);
        assert!(p.ends_with("a (2).jpg"));
        assert_eq!(fs::read(d.join("a.jpg")).unwrap(), b"old");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn end_to_end_upload_download_and_token() {
        // Loopback server exercising the same request handling.
        let d = std::env::temp_dir().join(format!("bz-transfer-e2e-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let share = d.join("share.txt");
        fs::write(&share, b"from computer").unwrap();
        let ics = d.join("Lich.ics");
        fs::write(&ics, b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").unwrap();
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let got: Arc<Mutex<Vec<TransferEvent>>> = Arc::new(Mutex::new(vec![]));
        let g2 = got.clone();
        let dest = d.join("in");
        fs::create_dir_all(&dest).unwrap();
        let s2 = stop.clone();
        let (dest2, share2) = (dest.clone(), vec![share.clone(), ics.clone()]);
        let h = std::thread::spawn(move || serve(server, "tok123".into(), dest2, share2, s2, Arc::new(move |e| g2.lock().unwrap().push(e))));
        let http = |req: &str, body: &[u8]| -> String {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(req.as_bytes()).unwrap();
            s.write_all(body).unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            out
        };
        let page = http("GET /tok123/ HTTP/1.0\r\n\r\n", b"");
        assert!(page.contains("200") && page.contains("Gửi file vào máy tính") && page.contains("share.txt"));
        assert!(http("GET /wrong/ HTTP/1.0\r\n\r\n", b"").starts_with("HTTP/1.0 404"));
        let up = http("PUT /tok123/up?name=..%2F%E1%BA%A3nh.jpg HTTP/1.0\r\nContent-Length: 5\r\n\r\n", b"hello");
        assert!(up.contains("200"), "{up}");
        assert_eq!(fs::read(dest.join("ảnh.jpg")).unwrap(), b"hello");
        let dl = http("GET /tok123/dl/0 HTTP/1.0\r\n\r\n", b"");
        assert!(dl.contains("from computer") && dl.contains("filename*=UTF-8''share.txt"));
        assert!(dl.contains("Content-Type: application/octet-stream") && dl.contains("attachment;"));
        // A calendar opens in the phone's Calendar app instead of downloading.
        let cal = http("GET /tok123/dl/1 HTTP/1.0\r\n\r\n", b"");
        assert!(cal.contains("Content-Type: text/calendar") && cal.contains("Content-Disposition: inline;"), "{cal}");
        assert!(http("GET /tok123/dl/5 HTTP/1.0\r\n\r\n", b"").starts_with("HTTP/1.0 404"));
        let redir = http("GET /tok123 HTTP/1.0\r\n\r\n", b"");
        assert!(redir.starts_with("HTTP/1.0 302") && redir.contains("Location: /tok123/"), "{redir}");
        assert!(http("HEAD /tok123/ HTTP/1.0\r\n\r\n", b"").starts_with("HTTP/1.0 200"));
        // Security headers, a nonce'd script, and no programs from the network.
        assert!(page.contains("X-Content-Type-Options: nosniff") && page.contains("Referrer-Policy: no-referrer"));
        let nonce = page.split("script-src 'nonce-").nth(1).unwrap().split('\'').next().unwrap().to_string();
        assert!(page.contains(&format!("<script nonce=\"{nonce}\">")), "page script carries the header's nonce");
        let exe = http("PUT /tok123/up?name=hoa-don.pdf.exe HTTP/1.0\r\nContent-Length: 2\r\n\r\n", b"MZ");
        assert!(exe.starts_with("HTTP/1.0 415"), "{exe}");
        assert!(!dest.join("hoa-don.pdf.exe").exists());
        // Prefix of the token is not the token; "/tok1234" neither.
        assert!(http("GET /tok12/ HTTP/1.0\r\n\r\n", b"").starts_with("HTTP/1.0 404"));
        assert!(http("GET /tok1234/ HTTP/1.0\r\n\r\n", b"").starts_with("HTTP/1.0 404"));
        // Guessing: after too many wrong tokens this address is ignored, even with the right one.
        for _ in 0..MAX_BAD_TRIES {
            http("GET /guess/ HTTP/1.0\r\n\r\n", b"");
        }
        let blocked = http("GET /tok123/ HTTP/1.0\r\n\r\n", b"");
        assert!(!blocked.contains(" 200") && !blocked.contains("Gửi file"), "blocked address gets nothing: {blocked}");
        stop.store(true, Ordering::SeqCst);
        h.join().unwrap();
        let ev = got.lock().unwrap();
        assert!(ev.iter().any(|e| matches!(e, TransferEvent::Received { size: 5, .. })));
        assert!(ev.iter().any(|e| matches!(e, TransferEvent::Stopped { .. })));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn programs_and_macros_are_runnable() {
        for n in ["setup.exe", "Hoa don.PDF.EXE", "a.bat", "x.app", "s.sh", "m.docm", "q.apk", "z.lnk", "d.dmg"] {
            assert!(is_runnable(n), "{n}");
        }
        for n in ["ảnh.jpg", "hop-dong.pdf", "bang.xlsx", "video.mp4", "ghi-am.m4a", "exe", "file"] {
            assert!(!is_runnable(n), "{n}");
        }
        assert!(ct_eq(b"abc", b"abc") && !ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab"));
    }

    #[test]
    fn qr_is_svg() {
        let svg = qr_svg("http://192.168.1.20:51234/0123456789abcdef0123456789abcdef/");
        assert!(svg.contains("<svg") && svg.len() > 1000);
    }

    #[test]
    fn picks_the_wifi_address_not_vpn_or_vm() {
        use std::net::Ipv4Addr;
        let sc = |n: &str, ip: [u8; 4], r: bool| score_candidate(n, Ipv4Addr::from(ip), r);
        // Excluded outright.
        assert!(sc("en0", [127, 0, 0, 1], false).is_none());
        assert!(sc("en0", [169, 254, 3, 4], false).is_none());
        assert!(sc("utun3", [100, 101, 2, 3], true).is_none()); // Tailscale / CGNAT
        assert!(sc("en0", [198, 18, 0, 1], true).is_none()); // proxy/VPN tools
        assert!(sc("en0", [203, 0, 113, 9], true).is_none()); // public
        // Wi-Fi beats a VPN tunnel even when the VPN holds the default route.
        assert!(sc("en0", [192, 168, 1, 23], false) > sc("utun4", [10, 8, 0, 2], true));
        // Windows names.
        assert!(sc("Wi-Fi", [192, 168, 0, 5], false) > sc("vEthernet (WSL)", [172, 25, 160, 1], false));
        assert!(sc("Ethernet", [10, 0, 0, 7], true) > sc("VirtualBox Host-Only Network", [192, 168, 56, 1], false));
        assert!(sc("Wi-Fi", [192, 168, 0, 5], true) > sc("Wi-Fi", [192, 168, 0, 5], false));
    }

    #[test]
    fn only_local_peers_are_served() {
        for ok in ["192.168.1.9", "10.0.0.2", "172.20.1.1", "169.254.1.1", "127.0.0.1", "fe80::1", "fd00::5", "::ffff:192.168.1.9"] {
            assert!(is_local_peer(ok.parse().unwrap()), "{ok}");
        }
        for bad in ["8.8.8.8", "203.0.113.4", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!is_local_peer(bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn real_server_answers_on_its_lan_address() {
        // The real start path, on loopback (CI machines may have no LAN), with a second "adapter".
        let d = std::env::temp_dir().join(format!("bz-transfer-lan-{}", std::process::id()));
        let cands = vec![("en0".to_string(), "127.0.0.1".parse().unwrap()), ("en7".to_string(), "127.0.0.2".parse().unwrap())];
        let info = start_on(cands, d.clone(), vec![], Arc::new(|_| {})).unwrap();
        assert_eq!(info.alternates.len(), 1);
        assert!(info.alternates[0].url.starts_with("http://127.0.0.2:") && info.alternates[0].label == "en7");
        let rest = info.url.strip_prefix("http://").unwrap();
        let (hostport, path) = rest.split_once('/').unwrap();
        let mut c = std::net::TcpStream::connect(hostport).unwrap();
        c.write_all(format!("GET /{path} HTTP/1.0\r\n\r\n").as_bytes()).unwrap();
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        assert!(out.starts_with("HTTP/1.0 200") && out.contains("Gửi file vào máy tính"), "{}", &out[..out.len().min(200)]);
        assert!(info.qr_svg.contains("<svg"));
        stop("test");
        fs::remove_dir_all(&d).ok();
    }
}
