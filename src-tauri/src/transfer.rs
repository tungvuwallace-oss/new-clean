//! Phone ↔ computer transfer over the local Wi-Fi, by QR code (roadmap wave 3).
//!
//! The app starts a tiny HTTP server on this computer's LAN address. The QR
//! code holds `http://<lan-ip>:<port>/<token>/`; the phone opens it in any
//! browser — no app to install — and can send files to the computer and
//! download the files the user chose to share.
//!
//! Safety:
//! - Every URL needs the 128-bit random token; anything else gets a bare 404.
//! - Bound to the LAN address only, never a public interface.
//! - Uploads land only in the chosen folder, under sanitised unique names,
//!   written to a temp file first; per-file size cap.
//! - Only the files the user explicitly shared can be downloaded (by index).
//! - Stops on request, or by itself after 15 minutes without activity.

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

#[derive(Serialize, Clone, Debug)]
pub struct TransferInfo {
    pub url: String,
    pub qr_svg: String,
    pub dest: String,
    pub shared: Vec<String>,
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

/// The address this computer uses on the local network (no packet is sent:
/// connecting a UDP socket only selects the outgoing interface).
pub fn lan_ip() -> Result<IpAddr, String> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    s.connect("192.168.1.1:9").or_else(|_| s.connect("8.8.8.8:80")).map_err(|e| e.to_string())?;
    let ip = s.local_addr().map_err(|e| e.to_string())?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        return Err("Máy chưa kết nối Wi-Fi hoặc mạng nội bộ".into());
    }
    Ok(ip)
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
    let ip = lan_ip()?;
    let server = tiny_http::Server::http(SocketAddr::new(ip, 0)).map_err(|e| format!("Không mở được cổng mạng: {e}"))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("Không lấy được cổng")?;
    let token = random_token()?;
    let host = match ip {
        IpAddr::V6(v6) => format!("[{v6}]"),
        IpAddr::V4(v4) => v4.to_string(),
    };
    let url = format!("http://{host}:{port}/{token}/");
    let info = TransferInfo {
        qr_svg: qr_svg(&url),
        url,
        dest: dest.to_string_lossy().to_string(),
        shared: shared.iter().map(|p| p.to_string_lossy().to_string()).collect(),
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
        let url = req.url().to_string();
        let path = url.split('?').next().unwrap_or("").to_string();
        if !path.starts_with(&prefix) {
            let _ = req.respond(tiny_http::Response::empty(404));
            continue;
        }
        last.store(started.elapsed().as_secs(), Ordering::Relaxed);
        let rest = &path[prefix.len()..];
        match (req.method(), rest) {
            (tiny_http::Method::Get, "") => {
                let page = page_html(&shared);
                let resp = tiny_http::Response::from_string(page)
                    .with_header("Content-Type: text/html; charset=utf-8".parse::<tiny_http::Header>().unwrap())
                    .with_header("Cache-Control: no-store".parse::<tiny_http::Header>().unwrap());
                let _ = req.respond(resp);
            }
            (tiny_http::Method::Put, "up") => {
                let name = sanitize_name(&query_param(&url, "name").unwrap_or_default());
                let declared = req.body_length().map(|n| n as u64);
                if declared.map(|n| n > MAX_UPLOAD).unwrap_or(false) {
                    let _ = req.respond(tiny_http::Response::from_string("too large").with_status_code(413));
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
                        let _ = req.respond(tiny_http::Response::from_string("ok"));
                    }
                    Err(e) => {
                        let _ = req.respond(tiny_http::Response::from_string(e).with_status_code(400));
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
                        let cd = format!("Content-Disposition: attachment; filename=\"download\"; filename*=UTF-8''{enc}");
                        let resp = tiny_http::Response::from_file(f)
                            .with_header(cd.parse::<tiny_http::Header>().unwrap())
                            .with_header("Content-Type: application/octet-stream".parse::<tiny_http::Header>().unwrap());
                        let _ = req.respond(resp);
                        on_event(TransferEvent::Sent { name });
                    }
                    None => {
                        let _ = req.respond(tiny_http::Response::empty(404));
                    }
                }
            }
            _ => {
                let _ = req.respond(tiny_http::Response::empty(404));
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
fn page_html(shared: &[PathBuf]) -> String {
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
    PAGE.replace("{{SHARED}}", &shared_block)
}

const PAGE: &str = r#"<!doctype html><html lang="vi"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>BIZZTALK — Gửi file</title>
<style>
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
</main><script>
const f=document.getElementById('f'),go=document.getElementById('go'),log=document.getElementById('log'),bar=document.getElementById('bar');
f.onchange=()=>{go.disabled=!f.files.length;go.textContent=f.files.length?('Gửi '+f.files.length+' file'):'Gửi'};
function row(t,c){const d=document.createElement('div');d.className='row';d.innerHTML='<span></span><span class="'+c+'"></span>';d.children[0].textContent=t;log.prepend(d);return d.children[1]}
function up(file){return new Promise(res=>{const st=row(file.name,'');st.textContent='Đang gửi…';
const x=new XMLHttpRequest();x.open('PUT','up?name='+encodeURIComponent(file.name));
x.upload.onprogress=e=>{if(e.lengthComputable)bar.style.width=(e.loaded/e.total*100)+'%'};
x.onload=()=>{const ok=x.status==200;st.textContent=ok?'Đã gửi ✓':'Lỗi';st.className=ok?'ok':'err';res()};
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
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let got: Arc<Mutex<Vec<TransferEvent>>> = Arc::new(Mutex::new(vec![]));
        let g2 = got.clone();
        let dest = d.join("in");
        fs::create_dir_all(&dest).unwrap();
        let s2 = stop.clone();
        let (dest2, share2) = (dest.clone(), vec![share.clone()]);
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
        assert!(http("GET /tok123/dl/5 HTTP/1.0\r\n\r\n", b"").starts_with("HTTP/1.0 404"));
        stop.store(true, Ordering::SeqCst);
        h.join().unwrap();
        let ev = got.lock().unwrap();
        assert!(ev.iter().any(|e| matches!(e, TransferEvent::Received { size: 5, .. })));
        assert!(ev.iter().any(|e| matches!(e, TransferEvent::Stopped { .. })));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn qr_is_svg() {
        let svg = qr_svg("http://192.168.1.20:51234/0123456789abcdef0123456789abcdef/");
        assert!(svg.contains("<svg") && svg.len() > 1000);
    }
}
