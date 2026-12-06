//! Private vault (roadmap wave 3): password-encrypted folder for sensitive
//! files (ID photos, bank statements, contracts), plus a finder that spots such
//! files lying around by name.
//!
//! Crypto (RustCrypto, audited crates — nothing home-made):
//! - Key: Argon2id(password, random 16-byte salt; 64 MiB, 3 passes) → 256-bit.
//! - Each file: random 24-byte nonce → metadata (name, size, mtime) sealed with
//!   XChaCha20-Poly1305 (AAD = magic); contents sealed as a STREAM
//!   (XChaCha20-Poly1305, BE32 counter, 64 KiB chunks, last-chunk flag) with
//!   AAD = the metadata nonce, so contents can't be swapped between entries.
//! - vault.json stores the salt, KDF parameters and a sealed check value to
//!   verify the password. Nothing else about the files is in the clear: on
//!   disk they are `<random id>.bzv`.
//!
//! There is NO password recovery. Originals are only removed by the caller
//! after `add` has decrypted the new entry back and compared it byte-for-byte.

use chacha20poly1305::aead::stream::{DecryptorBE32, EncryptorBE32};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::tools::{commit, stem_of, temp_for, unique_path};

const MAGIC: &[u8; 4] = b"BZV1";
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
const CHECK_PLAIN: &[u8] = b"BIZZTALK-VAULT-OK";
pub const VAULT_FILE: &str = "vault.json";
pub const MIN_PASSWORD: usize = 8;

#[derive(Serialize, Deserialize, Debug, Clone)]
struct VaultHeader {
    v: u32,
    kdf: String,
    m: u32,
    t: u32,
    p: u32,
    salt: String,
    check: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct EntryMeta {
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub added: i64,
}

#[derive(Serialize, Debug, Clone)]
pub struct Entry {
    pub id: String,
    #[serde(flatten)]
    pub meta: EntryMeta,
}

#[derive(Serialize, Debug, Clone)]
pub struct VaultStatus {
    pub dir: String,
    pub exists: bool,
    pub unlocked: bool,
}

struct Unlocked {
    dir: PathBuf,
    key: [u8; 32],
    last_used: std::time::Instant,
}

impl Drop for Unlocked {
    /// The key is wiped from memory whenever the vault locks or is replaced.
    fn drop(&mut self) {
        for b in self.key.iter_mut() {
            // volatile so the compiler cannot skip the wipe
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// Lock by itself after this long without use.
pub const IDLE_LOCK: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Wrong passwords before the vault makes you wait (on top of Argon2id's cost).
const FREE_TRIES: u32 = 5;

struct Tries {
    wrong: u32,
    until: Option<std::time::Instant>,
}

fn tries() -> &'static Mutex<Tries> {
    static T: OnceLock<Mutex<Tries>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(Tries { wrong: 0, until: None }))
}

/// Seconds to wait after `wrong` failed tries: 0 for the first five, then 30 s, 60 s, … up to 15 min.
pub fn wait_after(wrong: u32) -> u64 {
    if wrong < FREE_TRIES {
        0
    } else {
        (30u64 << (wrong - FREE_TRIES).min(5)).min(900)
    }
}

/// Common / guessable passwords (Vietnamese habits included), compared without accents, spaces, case.
const COMMON: &[&str] = &[
    "password", "matkhau", "matkhau123", "123456789", "1234567890", "12345678", "87654321", "abc12345", "abcd1234", "qwerty123",
    "qwertyuiop", "asdfghjkl", "iloveyou", "anhyeuem", "emyeuanh", "yeuemnhieu", "admin123", "administrator", "welcome1", "letmein1",
    "11223344", "12341234", "123123123", "66668888", "68686868", "88888888", "99999999", "00000000", "vietnam1", "vietnam123", "hanoi123",
    "saigon123", "bizztalk", "bizztalk123", "ketsat123", "passw0rd", "p@ssw0rd", "1q2w3e4r", "zaq12wsx", "superman", "baby1234",
];

fn fold(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    crate::store::strip_accents(&s).to_lowercase()
}

/// Why a password is too weak, or None when it is acceptable.
pub fn weak_password(password: &str) -> Option<String> {
    let n = password.chars().count();
    if n < MIN_PASSWORD {
        return Some(format!("Mật khẩu cần ít nhất {MIN_PASSWORD} ký tự"));
    }
    let f = fold(password);
    let chars: Vec<char> = f.chars().collect();
    if chars.iter().all(|c| *c == chars[0]) {
        return Some("Mật khẩu toàn một ký tự lặp lại — rất dễ đoán".into());
    }
    let step = |d: i32| chars.windows(2).all(|w| w[1] as i32 - w[0] as i32 == d);
    if step(1) || step(-1) {
        return Some("Mật khẩu là dãy liên tiếp (1234…, abcd…) — rất dễ đoán".into());
    }
    if COMMON.iter().any(|c| f == *c || (f.len() <= c.len() + 2 && f.starts_with(c))) {
        return Some("Mật khẩu này quá phổ biến — kẻ gian thử nó đầu tiên".into());
    }
    if chars.iter().all(|c| c.is_ascii_digit()) && (n == 10 || n == 11) && (f.starts_with('0') || f.starts_with("84")) {
        return Some("Mật khẩu trông như số điện thoại — người quen dễ đoán ra".into());
    }
    if chars.iter().all(|c| c.is_ascii_digit()) && n < 10 {
        return Some("Mật khẩu chỉ có số thì cần ít nhất 10 chữ số (dễ đoán ngày sinh, số điện thoại)".into());
    }
    None
}

fn slot() -> &'static Mutex<Option<Unlocked>> {
    static S: OnceLock<Mutex<Option<Unlocked>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("hỏng dữ liệu két".into());
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "hỏng dữ liệu két".to_string())).collect()
}
fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}
fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn derive(password: &str, salt: &[u8], m: u32, t: u32, p: u32) -> Result<[u8; 32], String> {
    let params = argon2::Params::new(m, t, p, Some(32)).map_err(|e| e.to_string())?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = [0u8; 32];
    a.hash_password_into(password.as_bytes(), salt, &mut key).map_err(|e| e.to_string())?;
    Ok(key)
}

fn read_header(dir: &Path) -> Result<VaultHeader, String> {
    let s = fs::read_to_string(dir.join(VAULT_FILE)).map_err(|_| "Chưa có két sắt ở thư mục này".to_string())?;
    serde_json::from_str(&s).map_err(|_| "Tệp két sắt bị hỏng".into())
}

pub fn status(dir: &Path) -> VaultStatus {
    let unlocked = slot().lock().unwrap().as_ref().map(|u| u.dir == dir).unwrap_or(false);
    VaultStatus { dir: dir.to_string_lossy().to_string(), exists: dir.join(VAULT_FILE).is_file(), unlocked }
}

/// Create a new vault (fails if one exists). `m` KiB / `t` passes for Argon2id.
pub fn create_with(dir: &Path, password: &str, m: u32, t: u32) -> Result<(), String> {
    if let Some(why) = weak_password(password) {
        return Err(why);
    }
    if dir.join(VAULT_FILE).exists() {
        return Err("Thư mục này đã có két sắt".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let salt: [u8; 16] = random()?;
    let key = derive(password, &salt, m, t, 1)?;
    let nonce: [u8; 24] = random()?;
    let ct = XChaCha20Poly1305::new((&key).into())
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: CHECK_PLAIN, aad: MAGIC })
        .map_err(|_| "Không tạo được két".to_string())?;
    let h = VaultHeader { v: 1, kdf: "argon2id".into(), m, t, p: 1, salt: hex(&salt), check: hex(&[nonce.as_slice(), &ct].concat()) };
    let json = serde_json::to_string_pretty(&h).map_err(|e| e.to_string())?;
    fs::write(dir.join(VAULT_FILE), json).map_err(|e| e.to_string())?;
    *slot().lock().unwrap() = Some(Unlocked { dir: dir.to_path_buf(), key, last_used: std::time::Instant::now() });
    Ok(())
}

pub fn create(dir: &Path, password: &str) -> Result<(), String> {
    create_with(dir, password, 64 * 1024, 3)
}

pub fn unlock(dir: &Path, password: &str) -> Result<(), String> {
    {
        let t = tries().lock().unwrap();
        if let Some(until) = t.until {
            let left = until.saturating_duration_since(std::time::Instant::now()).as_secs();
            if left > 0 {
                return Err(format!("Sai mật khẩu nhiều lần — hãy đợi {left} giây rồi thử lại"));
            }
        }
    }
    let h = read_header(dir)?;
    let mut key = derive(password, &unhex(&h.salt)?, h.m, h.t, h.p)?;
    let check = unhex(&h.check)?;
    if check.len() < 24 {
        return Err("Tệp két sắt bị hỏng".into());
    }
    let ok = XChaCha20Poly1305::new((&key).into())
        .decrypt(XNonce::from_slice(&check[..24]), Payload { msg: &check[24..], aad: MAGIC })
        .is_ok();
    let mut t = tries().lock().unwrap();
    if !ok {
        key.iter_mut().for_each(|b| *b = 0);
        t.wrong += 1;
        let wait = wait_after(t.wrong);
        t.until = (wait > 0).then(|| std::time::Instant::now() + std::time::Duration::from_secs(wait));
        return Err(if wait > 0 { format!("Sai mật khẩu — hãy đợi {wait} giây rồi thử lại") } else { "Sai mật khẩu".to_string() });
    }
    *t = Tries { wrong: 0, until: None };
    *slot().lock().unwrap() = Some(Unlocked { dir: dir.to_path_buf(), key, last_used: std::time::Instant::now() });
    Ok(())
}

pub fn lock() {
    // Dropping `Unlocked` wipes the key.
    drop(slot().lock().unwrap().take());
}

pub fn is_unlocked() -> bool {
    slot().lock().unwrap().is_some()
}

/// Lock when unused for `max`. Returns true when it just locked.
pub fn lock_if_idle(max: std::time::Duration) -> bool {
    let mut g = slot().lock().unwrap();
    if g.as_ref().is_some_and(|u| u.last_used.elapsed() >= max) {
        drop(g.take());
        return true;
    }
    false
}

fn with_key<T>(f: impl FnOnce(&Path, &[u8; 32]) -> Result<T, String>) -> Result<T, String> {
    let mut g = slot().lock().unwrap();
    let u = g.as_mut().ok_or("Két sắt đang khoá")?;
    u.last_used = std::time::Instant::now();
    f(&u.dir, &u.key)
}

fn read_full(r: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let k = r.read(&mut buf[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    Ok(n)
}

/// Encrypt one file into `<dir>/<id>.bzv`; returns the id.
fn seal_file(dir: &Path, key: &[u8; 32], src: &Path) -> Result<String, String> {
    let md = fs::metadata(src).map_err(|e| e.to_string())?;
    if !md.is_file() {
        return Err("Chỉ cất được file (không cất cả thư mục)".into());
    }
    let meta = EntryMeta {
        name: src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into()),
        size: md.len(),
        mtime: md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0),
        added: now(),
    };
    let id = hex(&random::<12>()?);
    let out = dir.join(format!("{id}.bzv"));
    let tmp = temp_for(&out);
    let r = (|| -> Result<(), String> {
        let aead = XChaCha20Poly1305::new(key.into());
        let meta_nonce: [u8; 24] = random()?;
        let meta_json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
        let meta_ct = aead
            .encrypt(XNonce::from_slice(&meta_nonce), Payload { msg: &meta_json, aad: MAGIC })
            .map_err(|_| "Lỗi mã hoá".to_string())?;
        let stream_nonce: [u8; 19] = random()?;
        let mut w = std::io::BufWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        w.write_all(MAGIC).map_err(|e| e.to_string())?;
        w.write_all(&meta_nonce).map_err(|e| e.to_string())?;
        w.write_all(&(meta_ct.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&meta_ct).map_err(|e| e.to_string())?;
        w.write_all(&stream_nonce).map_err(|e| e.to_string())?;
        let mut enc = EncryptorBE32::from_aead(XChaCha20Poly1305::new(key.into()), stream_nonce.as_ref().into());
        let mut input = fs::File::open(src).map_err(|e| e.to_string())?;
        let mut cur = vec![0u8; CHUNK];
        let mut n = read_full(&mut input, &mut cur).map_err(|e| e.to_string())?;
        loop {
            let mut next = vec![0u8; CHUNK];
            let m = if n == CHUNK { read_full(&mut input, &mut next).map_err(|e| e.to_string())? } else { 0 };
            if m == 0 {
                let ct = enc.encrypt_last(Payload { msg: &cur[..n], aad: &meta_nonce }).map_err(|_| "Lỗi mã hoá".to_string())?;
                w.write_all(&ct).map_err(|e| e.to_string())?;
                break;
            }
            let ct = enc.encrypt_next(Payload { msg: &cur[..n], aad: &meta_nonce }).map_err(|_| "Lỗi mã hoá".to_string())?;
            w.write_all(&ct).map_err(|e| e.to_string())?;
            cur = next;
            n = m;
        }
        w.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())
    })();
    if let Err(e) = r {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(id)
}

/// Read an entry's metadata and stream its plaintext to `sink`.
// ---- Password-locked single files (used for locked backups) ----------------
// "BZP1" | m u32 | t u32 | salt[16] | stream nonce[19] | STREAM chunks.
// The whole 47-byte header is the AAD of every chunk, so the KDF parameters
// cannot be tampered with.

const PW_MAGIC: &[u8; 4] = b"BZP1";
const PW_HEADER: usize = 4 + 4 + 4 + 16 + 19;

/// True when `path` starts like a password-locked BIZZTALK file.
pub fn is_password_file(path: &Path) -> bool {
    let mut m = [0u8; 4];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut m)).is_ok() && &m == PW_MAGIC
}

/// Encrypt `src` into `dst` with a password (Argon2id `m` KiB / `t` passes).
pub fn encrypt_file_with_password(src: &Path, dst: &Path, password: &str, m: u32, t: u32) -> Result<(), String> {
    if let Some(why) = weak_password(password) {
        return Err(why);
    }
    let salt: [u8; 16] = random()?;
    let stream_nonce: [u8; 19] = random()?;
    let mut key = derive(password, &salt, m, t, 1)?;
    let mut header = Vec::with_capacity(PW_HEADER);
    header.extend_from_slice(PW_MAGIC);
    header.extend_from_slice(&m.to_le_bytes());
    header.extend_from_slice(&t.to_le_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&stream_nonce);
    let tmp = temp_for(dst);
    let r = (|| -> Result<(), String> {
        let mut w = std::io::BufWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        w.write_all(&header).map_err(|e| e.to_string())?;
        let mut enc = EncryptorBE32::from_aead(XChaCha20Poly1305::new((&key).into()), stream_nonce.as_ref().into());
        let mut input = fs::File::open(src).map_err(|e| e.to_string())?;
        let mut cur = vec![0u8; CHUNK];
        let mut n = read_full(&mut input, &mut cur).map_err(|e| e.to_string())?;
        loop {
            let mut next = vec![0u8; CHUNK];
            let k = if n == CHUNK { read_full(&mut input, &mut next).map_err(|e| e.to_string())? } else { 0 };
            if k == 0 {
                let ct = enc.encrypt_last(Payload { msg: &cur[..n], aad: &header }).map_err(|_| "Lỗi mã hoá".to_string())?;
                w.write_all(&ct).map_err(|e| e.to_string())?;
                break;
            }
            let ct = enc.encrypt_next(Payload { msg: &cur[..n], aad: &header }).map_err(|_| "Lỗi mã hoá".to_string())?;
            w.write_all(&ct).map_err(|e| e.to_string())?;
            cur = next;
            n = k;
        }
        w.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())
    })();
    key.iter_mut().for_each(|b| *b = 0);
    match r {
        Ok(()) => fs::rename(&tmp, dst).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Decrypt a password-locked file into `dst`. Wrong password / tampering → error, `dst` not left behind.
pub fn decrypt_file_with_password(src: &Path, dst: &Path, password: &str) -> Result<(), String> {
    let bad = || "Sai mật khẩu, hoặc file sao lưu bị hỏng".to_string();
    let mut f = std::io::BufReader::new(fs::File::open(src).map_err(|e| e.to_string())?);
    let mut header = [0u8; PW_HEADER];
    f.read_exact(&mut header).map_err(|_| bad())?;
    if &header[..4] != PW_MAGIC {
        return Err(bad());
    }
    let m = u32::from_le_bytes(header[4..8].try_into().unwrap());
    let t = u32::from_le_bytes(header[8..12].try_into().unwrap());
    // Refuse absurd parameters (a crafted file must not make the app use GBs of RAM or hang).
    if !(8..=1024 * 1024).contains(&m) || !(1..=10).contains(&t) {
        return Err(bad());
    }
    let mut key = derive(password, &header[12..28], m, t, 1)?;
    let mut dec = DecryptorBE32::from_aead(XChaCha20Poly1305::new((&key).into()), header[28..47].into());
    key.iter_mut().for_each(|b| *b = 0);
    let tmp = temp_for(dst);
    let r = (|| -> Result<(), String> {
        let mut w = std::io::BufWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        let mut cur = vec![0u8; CHUNK + TAG];
        let mut n = read_full(&mut f, &mut cur).map_err(|e| e.to_string())?;
        loop {
            let mut next = vec![0u8; CHUNK + TAG];
            let k = if n == CHUNK + TAG { read_full(&mut f, &mut next).map_err(|e| e.to_string())? } else { 0 };
            if k == 0 {
                let pt = dec.decrypt_last(Payload { msg: &cur[..n], aad: &header }).map_err(|_| bad())?;
                w.write_all(&pt).map_err(|e| e.to_string())?;
                break;
            }
            let pt = dec.decrypt_next(Payload { msg: &cur[..n], aad: &header }).map_err(|_| bad())?;
            w.write_all(&pt).map_err(|e| e.to_string())?;
            cur = next;
            n = k;
        }
        w.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())
    })();
    match r {
        Ok(()) => fs::rename(&tmp, dst).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn open_entry(path: &Path, key: &[u8; 32], sink: Option<&mut dyn Write>) -> Result<EntryMeta, String> {
    let bad = || "File trong két bị hỏng hoặc sai khoá".to_string();
    let mut f = std::io::BufReader::new(fs::File::open(path).map_err(|e| e.to_string())?);
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).map_err(|_| bad())?;
    if &magic != MAGIC {
        return Err(bad());
    }
    let mut meta_nonce = [0u8; 24];
    f.read_exact(&mut meta_nonce).map_err(|_| bad())?;
    let mut len = [0u8; 4];
    f.read_exact(&mut len).map_err(|_| bad())?;
    let len = u32::from_le_bytes(len) as usize;
    if len > 1 << 20 {
        return Err(bad());
    }
    let mut meta_ct = vec![0u8; len];
    f.read_exact(&mut meta_ct).map_err(|_| bad())?;
    let meta_json = XChaCha20Poly1305::new(key.into())
        .decrypt(XNonce::from_slice(&meta_nonce), Payload { msg: &meta_ct, aad: MAGIC })
        .map_err(|_| bad())?;
    let meta: EntryMeta = serde_json::from_slice(&meta_json).map_err(|_| bad())?;
    let sink = match sink {
        Some(s) => s,
        None => return Ok(meta),
    };
    let mut stream_nonce = [0u8; 19];
    f.read_exact(&mut stream_nonce).map_err(|_| bad())?;
    let mut dec = DecryptorBE32::from_aead(XChaCha20Poly1305::new(key.into()), stream_nonce.as_ref().into());
    let mut cur = vec![0u8; CHUNK + TAG];
    let mut n = read_full(&mut f, &mut cur).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    loop {
        let mut next = vec![0u8; CHUNK + TAG];
        let m = if n == CHUNK + TAG { read_full(&mut f, &mut next).map_err(|e| e.to_string())? } else { 0 };
        if m == 0 {
            let pt = dec.decrypt_last(Payload { msg: &cur[..n], aad: &meta_nonce }).map_err(|_| bad())?;
            total += pt.len() as u64;
            sink.write_all(&pt).map_err(|e| e.to_string())?;
            break;
        }
        let pt = dec.decrypt_next(Payload { msg: &cur[..n], aad: &meta_nonce }).map_err(|_| bad())?;
        total += pt.len() as u64;
        sink.write_all(&pt).map_err(|e| e.to_string())?;
        cur = next;
        n = m;
    }
    if total != meta.size {
        return Err(bad());
    }
    Ok(meta)
}

/// Compares a decrypted stream with the original file, byte for byte.
struct CompareSink {
    file: fs::File,
    ok: bool,
}
impl Write for CompareSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut orig = vec![0u8; buf.len()];
        let n = read_full(&mut self.file, &mut orig)?;
        if n != buf.len() || orig != buf {
            self.ok = false;
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Serialize, Debug, Default)]
pub struct AddResult {
    /// Originals that were sealed AND verified (safe to remove).
    pub verified: Vec<String>,
    pub skipped: Vec<crate::tools::Skipped>,
}

/// Seal files into the unlocked vault, verifying each by decrypting it back.
pub fn add(paths: &[PathBuf]) -> Result<AddResult, String> {
    with_key(|dir, key| {
        let mut res = AddResult::default();
        for p in paths {
            let r = seal_file(dir, key, p).and_then(|id| {
                let entry = dir.join(format!("{id}.bzv"));
                let mut cmp = CompareSink { file: fs::File::open(p).map_err(|e| e.to_string())?, ok: true };
                let meta = open_entry(&entry, key, Some(&mut cmp))?;
                let mut rest = [0u8; 1];
                let extra = cmp.file.read(&mut rest).map(|n| n > 0).unwrap_or(true);
                if !cmp.ok || extra || meta.size != fs::metadata(p).map(|m| m.len()).unwrap_or(u64::MAX) {
                    let _ = fs::remove_file(&entry);
                    return Err("Kiểm tra lại sau khi mã hoá không khớp — chưa cất".into());
                }
                Ok(())
            });
            match r {
                Ok(()) => res.verified.push(p.to_string_lossy().to_string()),
                Err(e) => res.skipped.push(crate::tools::Skipped { path: p.to_string_lossy().to_string(), reason: e }),
            }
        }
        Ok(res)
    })
}

pub fn list() -> Result<Vec<Entry>, String> {
    with_key(|dir, key| {
        let mut out = Vec::new();
        for e in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "bzv").unwrap_or(false) {
                if let Ok(meta) = open_entry(&p, key, None) {
                    out.push(Entry { id: stem_of(&p), meta });
                }
            }
        }
        out.sort_by(|a, b| b.meta.added.cmp(&a.meta.added));
        Ok(out)
    })
}

fn entry_path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Mã file không hợp lệ".into());
    }
    Ok(dir.join(format!("{id}.bzv")))
}

/// Decrypt entries into `dest` (unique names, temp file first). Returns paths.
pub fn extract(ids: &[String], dest: &Path) -> Result<Vec<String>, String> {
    with_key(|dir, key| {
        fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for id in ids {
            let src = entry_path(dir, id)?;
            let meta = open_entry(&src, key, None)?;
            let name = crate::transfer::sanitize_name(&meta.name);
            let np = Path::new(&name);
            let ext = np.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
            let wanted = unique_path(dest, &stem_of(np), &ext);
            let tmp = temp_for(&wanted);
            let r = (|| -> Result<(), String> {
                let mut f = std::io::BufWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
                open_entry(&src, key, Some(&mut f))?;
                f.flush().map_err(|e| e.to_string())
            })();
            if let Err(e) = r {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            out.push(commit(&tmp, &wanted).map_err(|e| e.to_string())?.to_string_lossy().to_string());
        }
        Ok(out)
    })
}

/// Paths of entries (for the caller to move to the Trash).
pub fn entry_paths(ids: &[String]) -> Result<Vec<PathBuf>, String> {
    with_key(|dir, _| ids.iter().map(|id| entry_path(dir, id)).collect())
}

// ---------------------------------------------------------------------------
// Sensitive-file finder (by name — Lite; content/OCR detection is Full)
// ---------------------------------------------------------------------------

const SENSITIVE: &[(&str, &str)] = &[
    ("cccd", "Căn cước"), ("can cuoc", "Căn cước"), ("cancuoc", "Căn cước"), ("cmnd", "CMND"), ("chung minh", "CMND"),
    ("ho chieu", "Hộ chiếu"), ("hochieu", "Hộ chiếu"), ("passport", "Hộ chiếu"), ("visa", "Visa"),
    ("sao ke", "Sao kê ngân hàng"), ("saoke", "Sao kê ngân hàng"), ("statement", "Sao kê ngân hàng"),
    ("sodo", "Sổ đỏ / sổ hồng"), ("so hong", "Sổ đỏ / sổ hồng"), ("giay chung nhan quyen su dung", "Sổ đỏ / sổ hồng"),
    ("khai sinh", "Giấy khai sinh"), ("ho khau", "Hộ khẩu"), ("bang lai", "Bằng lái"), ("giay phep lai xe", "Bằng lái"),
    ("hop dong", "Hợp đồng"), ("contract", "Hợp đồng"), ("the atm", "Thẻ ngân hàng"), ("the tin dung", "Thẻ ngân hàng"),
    ("credit card", "Thẻ ngân hàng"), ("mat khau", "Mật khẩu"), ("password", "Mật khẩu"), ("bao hiem", "Bảo hiểm"),
    ("bang luong", "Bảng lương"), ("payslip", "Bảng lương"), ("ma so thue", "Mã số thuế"),
];

#[derive(Serialize, Debug, Clone)]
pub struct SensitiveFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub kind: String,
    /// Why it was flagged (never the full ID number).
    #[serde(default)]
    pub why: String,
}

pub(crate) fn plain(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let base = match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            '\u{300}'..='\u{36f}' => continue, // combining marks (macOS NFD names)
            '_' | '-' | '.' => ' ',
            x => x,
        };
        out.push(base);
    }
    out
}

/// Files under `roots` whose names suggest ID papers, statements, contracts…
pub fn find_sensitive(roots: &[PathBuf]) -> Vec<SensitiveFile> {
    let exts = ["jpg", "jpeg", "png", "heic", "heif", "pdf", "doc", "docx", "xls", "xlsx", "webp", "txt"];
    let mut out = Vec::new();
    for r in roots {
        for f in crate::cleaner::scan(&r.to_string_lossy(), 20_000).files {
            let e = Path::new(&f.name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !exts.contains(&e.as_str()) {
                continue;
            }
            let n = format!(" {} ", plain(&f.name));
            // Short keys must be whole words; longer ones may start a word.
            if let Some((k, kind)) = SENSITIVE.iter().find(|(k, _)| n.contains(&format!(" {k} ")) || (k.len() > 4 && n.contains(&format!(" {k}")))) {
                out.push(SensitiveFile { path: f.path, name: f.name, size: f.size, kind: kind.to_string(), why: format!("Tên file có chữ “{k}”") });
            }
        }
    }
    out
}

/// Content scan: read the text of files (PDF, Word, Excel, text; images and
/// scanned PDFs too when `ocr`) and flag ID papers, statements… by what they
/// SAY. Skips `skip` (already found by name). Stops at `deadline`; the bool is
/// false when it ran out of time.
pub fn find_sensitive_content(
    roots: &[PathBuf],
    skip: &std::collections::HashSet<String>,
    ocr: bool,
    deadline: std::time::Instant,
    on_progress: &dyn Fn(usize, usize),
) -> (Vec<SensitiveFile>, bool) {
    let text_exts = ["pdf", "doc", "docx", "xls", "xlsx", "txt", "md", "csv"];
    let img_exts = ["jpg", "jpeg", "png", "heic", "heif", "webp"];
    let mut files = Vec::new();
    for r in roots {
        for f in crate::cleaner::scan(&r.to_string_lossy(), 20_000).files {
            let e = Path::new(&f.name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let ok = text_exts.contains(&e.as_str()) || (ocr && img_exts.contains(&e.as_str()));
            if ok && f.size > 0 && f.size <= 25 * 1024 * 1024 && !skip.contains(&f.path) {
                files.push(f);
            }
        }
    }
    files.truncate(3000);
    let total = files.len();
    let mut out = Vec::new();
    for (i, f) in files.into_iter().enumerate() {
        if std::time::Instant::now() > deadline {
            return (out, false);
        }
        on_progress(i, total);
        let ex = if ocr { crate::extract::extract_text(&f.path) } else { crate::extract::extract_text_fast(&f.path) };
        let mut text = String::new();
        for b in &ex.blocks {
            text.push_str(&b.text);
            text.push('\n');
            if text.len() > 12_000 {
                break;
            }
        }
        if let Some(h) = crate::sensitive::detect(&text) {
            out.push(SensitiveFile { path: f.path, name: f.name, size: f.size, kind: h.kind.to_string(), why: h.why });
        }
    }
    on_progress(total, total);
    (out, true)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // The vault keeps one global unlocked slot → run these sequentially.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "bz-vault-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn password_locked_file_round_trip() {
        let d = tmpdir("pwf");
        for size in [0usize, 10, CHUNK, CHUNK * 2 + 5] {
            let src = d.join(format!("in{size}"));
            let data: Vec<u8> = (0..size).map(|i| (i % 253) as u8).collect();
            fs::write(&src, &data).unwrap();
            let enc = d.join(format!("in{size}.bizztalk"));
            encrypt_file_with_password(&src, &enc, "hoa-sen-tren-ho", 1024, 1).unwrap();
            assert!(is_password_file(&enc) && !is_password_file(&src));
            let out = d.join(format!("out{size}"));
            assert!(decrypt_file_with_password(&enc, &out, "sai-mat-khau-roi").is_err());
            assert!(!out.exists(), "nothing left behind on a wrong password");
            decrypt_file_with_password(&enc, &out, "hoa-sen-tren-ho").unwrap();
            assert_eq!(fs::read(&out).unwrap(), data);
            // Tampering with the header (KDF parameters) or the contents is detected.
            let mut b = fs::read(&enc).unwrap();
            b[8] ^= 1;
            fs::write(d.join("t1"), &b).unwrap();
            assert!(decrypt_file_with_password(&d.join("t1"), &d.join("o1"), "hoa-sen-tren-ho").is_err());
            let mut b = fs::read(&enc).unwrap();
            let last = b.len() - 1;
            b[last] ^= 1;
            fs::write(d.join("t2"), &b).unwrap();
            assert!(decrypt_file_with_password(&d.join("t2"), &d.join("o2"), "hoa-sen-tren-ho").is_err());
        }
        assert!(encrypt_file_with_password(&d.join("in10"), &d.join("x"), "12345678", 1024, 1).is_err(), "weak password refused");
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn weak_passwords_are_refused() {
        for p in ["1234567", "12345678", "aaaaaaaaa", "abcdefgh", "87654321", "Mật khẩu 123", "matkhau", "Anh yêu em", "iloveyou!", "0912345678", "84912345678", "123456789"] {
            assert!(weak_password(p).is_some(), "{p}");
        }
        for p in ["mat-khau-dai", "Con mèo nhà tôi 2019", "hoa-sen-tren-ho", "8375019264"] {
            assert!(weak_password(p).is_none(), "{p}: {:?}", weak_password(p));
        }
        assert_eq!((wait_after(4), wait_after(5), wait_after(6), wait_after(30)), (0, 30, 60, 900));
    }

    #[test]
    fn roundtrip_wrong_password_and_tamper() {
        let _g = SERIAL.lock().unwrap();
        let d = tmpdir("rt");
        let v = d.join("vault");
        let src = d.join("CCCD mặt trước.jpg");
        let big: Vec<u8> = (0..(CHUNK * 3 + 123)).map(|i| (i * 7 % 251) as u8).collect();
        fs::write(&src, &big).unwrap();
        fs::write(d.join("empty.txt"), b"").unwrap();
        fs::write(d.join("exact.bin"), vec![9u8; CHUNK]).unwrap();
        assert!(create_with(&v, "short", 1024, 1).is_err());
        create_with(&v, "mat-khau-dai", 1024, 1).unwrap();
        assert!(create_with(&v, "mat-khau-dai", 1024, 1).is_err());
        let r = add(&[src.clone(), d.join("empty.txt"), d.join("exact.bin"), d.join("missing.pdf")]).unwrap();
        assert_eq!(r.verified.len(), 3, "{:?}", r.skipped);
        assert_eq!(r.skipped.len(), 1);
        let entries = list().unwrap();
        assert_eq!(entries.len(), 3);
        // Nothing readable on disk: names are random, contents encrypted.
        for e in fs::read_dir(&v).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            assert!(n == VAULT_FILE || n.ends_with(".bzv"));
            let bytes = fs::read(e.path()).unwrap();
            assert!(!bytes.windows(4).any(|w| w == b"CCCD"));
        }
        let id = entries.iter().find(|e| e.meta.name == "CCCD mặt trước.jpg").unwrap().id.clone();
        let outdir = d.join("out");
        let outs = extract(&[id.clone(), entries.iter().find(|e| e.meta.name == "empty.txt").unwrap().id.clone()], &outdir).unwrap();
        assert_eq!(fs::read(&outs[0]).unwrap(), big);
        assert_eq!(fs::read(&outs[1]).unwrap(), b"");
        // Lock → nothing works; wrong password refused; right one works.
        lock();
        assert!(list().is_err());
        assert_eq!(unlock(&v, "sai-mat-khau").unwrap_err(), "Sai mật khẩu");
        unlock(&v, "mat-khau-dai").unwrap();
        assert_eq!(list().unwrap().len(), 3);
        // Tampering with one byte of content is detected.
        let p = v.join(format!("{id}.bzv"));
        let mut bytes = fs::read(&p).unwrap();
        let last = bytes.len() - 40;
        bytes[last] ^= 1;
        fs::write(&p, &bytes).unwrap();
        assert!(extract(&[id.clone()], &d.join("out2")).is_err());
        assert!(!d.join("out2").read_dir().map(|mut r| r.next().is_some()).unwrap_or(false));
        // Path tricks in ids are refused.
        assert!(extract(&["../vault".into()], &outdir).is_err());
        // Idle auto-lock: recent use keeps it open; past the limit it locks and wipes the key.
        assert!(!lock_if_idle(IDLE_LOCK) && is_unlocked());
        assert!(lock_if_idle(std::time::Duration::ZERO) && !is_unlocked());
        assert!(list().is_err());
        lock();
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sensitive_names_are_found() {
        let _g = SERIAL.lock().unwrap();
        let d = tmpdir("sens");
        for n in ["CCCD_Nguyen_Van_A.jpg", "Sao kê VCB tháng 10.pdf", "hop-dong-thue-nha.docx", "Passport scan.png", "anh di bien.jpg", "cccd.mp4"] {
            fs::write(d.join(n), b"x").unwrap();
        }
        // macOS-style decomposed name
        fs::write(d.join("Ho\u{302}\u{300} so\u{31b} ho\u{323} chie\u{302}\u{301}u.pdf"), b"x").unwrap();
        let found = find_sensitive(&[d.clone()]);
        let mut kinds: Vec<String> = found.iter().map(|f| f.kind.clone()).collect();
        kinds.sort();
        assert_eq!(kinds, vec!["Căn cước", "Hộ chiếu", "Hộ chiếu", "Hợp đồng", "Sao kê ngân hàng"], "{found:?}");
        // Content scan finds a statement saved under a harmless name.
        fs::write(d.join("tai lieu thang 10.txt"), "SAO KÊ TÀI KHOẢN\nSố tài khoản: 0071001234567\nSố dư: 15.230.000 đ").unwrap();
        fs::write(d.join("ghi chu.txt"), "Mua sữa, trứng, rau").unwrap();
        let skip: std::collections::HashSet<String> = found.iter().map(|f| f.path.clone()).collect();
        let far = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let (c, done) = find_sensitive_content(&[d.clone()], &skip, false, far, &|_, _| {});
        assert!(done);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].kind, "Sao kê ngân hàng");
        assert!(c[0].why.contains("…567"));
        fs::remove_dir_all(&d).unwrap();
    }
}
