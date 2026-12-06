//! Sao lưu & khôi phục dữ liệu của BIZZTALK vào MỘT file .zip (để chép sang máy
//! mới, hoặc giữ phòng khi cài lại máy): các cuộc hỏi đáp, ghi chú, quy tắc sắp xếp,
//! thẻ học, cài đặt; tuỳ chọn kèm dữ liệu đã đọc (tóm tắt, chỉ mục tìm kiếm).
//!
//! KHÔNG bao giờ đưa vào: API key của chế độ nâng cao (cloud.json), bộ nhớ đệm, mô
//! hình AI. Két an toàn đã nằm trong thư mục Tài liệu và tự mã hoá — không cần ở đây.
//!
//! Tuỳ chọn ĐẶT MẬT KHẨU: file `.bizztalk` mã hoá toàn bộ bản sao lưu (Argon2id +
//! XChaCha20-Poly1305, giống két sắt) — mất file/USB cũng không ai đọc được.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "bizztalk-sao-luu.json";
pub const INDEX_DB: &str = "global.db";
/// Extension of a password-locked backup.
pub const LOCKED_EXT: &str = "bizztalk";
/// Error the screen recognises: "this backup needs its password".
pub const NEED_PASSWORD: &str = "CAN_MAT_KHAU";

/// A decrypted copy of a locked backup, deleted as soon as it goes out of scope.
pub struct Opened {
    pub path: PathBuf,
    temp: bool,
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.temp {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Plain backups open as they are; locked ones are decrypted to a private temp file.
pub fn open_backup(path: &Path, password: Option<&str>) -> Result<Opened, String> {
    if !crate::vault::is_password_file(path) {
        return Ok(Opened { path: path.to_path_buf(), temp: false });
    }
    let pw = password.filter(|p| !p.is_empty()).ok_or(NEED_PASSWORD)?;
    let mut rnd = [0u8; 8];
    getrandom::getrandom(&mut rnd).map_err(|e| e.to_string())?;
    let name: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let tmp = std::env::temp_dir().join(format!("bizztalk-restore-{name}.zip"));
    crate::vault::decrypt_file_with_password(path, &tmp, pw)?;
    Ok(Opened { path: tmp, temp: true })
}

/// Same as [`create`], then the zip is encrypted with `password` into `dest` (.bizztalk).
pub fn create_locked(dest: &Path, dirs: &[PathBuf], index: Option<&rusqlite::Connection>, version: &str, today: &str, password: &str) -> Result<BackupInfo, String> {
    if let Some(why) = crate::vault::weak_password(password) {
        return Err(why);
    }
    let plain = dest.with_extension("zip.part");
    let mut info = create(&plain, dirs, index, version, today)?;
    let r = crate::vault::encrypt_file_with_password(&plain, dest, password, 64 * 1024, 3);
    let _ = fs::remove_file(&plain);
    r?;
    info.path = dest.to_string_lossy().to_string();
    info.size = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    Ok(info)
}
/// Settings files that are never copied (secrets, caches).
const NEVER: &[&str] = &["cloud.json", "phash-cache.json", MANIFEST];

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Manifest {
    pub app: String,
    pub version: String,
    pub created: String,
    pub with_index: bool,
    pub files: Vec<String>,
}

#[derive(serde::Serialize, Debug, Clone, Default)]
pub struct BackupInfo {
    pub path: String,
    pub files: usize,
    pub size: u64,
    pub with_index: bool,
}

/// Today as YYYY-MM-DD (Vietnam time, UTC+7) for the backup's file name.
pub fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) + 7 * 3600;
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn json_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        let Ok(rd) = fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_file() && name.ends_with(".json") && !NEVER.contains(&name.as_str()) && !out.iter().any(|o| o.file_name() == p.file_name()) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Write the backup zip. `index` = a consistent copy of the search database
/// (made with `VACUUM INTO`, so it is safe while the app runs).
pub fn create(dest: &Path, dirs: &[PathBuf], index: Option<&rusqlite::Connection>, version: &str, today: &str) -> Result<BackupInfo, String> {
    let tmp_db = dest.with_extension("db.tmp");
    let _ = fs::remove_file(&tmp_db);
    if let Some(db) = index {
        db.execute("VACUUM INTO ?1", [tmp_db.to_string_lossy().as_ref()]).map_err(|e| format!("Không chép được dữ liệu tìm kiếm: {e}"))?;
    }
    let result = (|| {
        let f = fs::File::create(dest).map_err(|e| format!("Không tạo được file sao lưu: {e}"))?;
        let mut z = zip::ZipWriter::new(f);
        let opt = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut names = Vec::new();
        for p in json_files(dirs) {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            z.start_file(&name, opt).map_err(|e| e.to_string())?;
            z.write_all(&fs::read(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            names.push(name);
        }
        if index.is_some() {
            z.start_file(INDEX_DB, opt).map_err(|e| e.to_string())?;
            let mut src = fs::File::open(&tmp_db).map_err(|e| e.to_string())?;
            std::io::copy(&mut src, &mut z).map_err(|e| e.to_string())?;
            names.push(INDEX_DB.into());
        }
        let m = Manifest { app: "BIZZTALK".into(), version: version.into(), created: today.into(), with_index: index.is_some(), files: names.clone() };
        z.start_file(MANIFEST, opt).map_err(|e| e.to_string())?;
        z.write_all(serde_json::to_string_pretty(&m).unwrap().as_bytes()).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())?;
        Ok(BackupInfo {
            path: dest.to_string_lossy().to_string(),
            files: names.len(),
            size: fs::metadata(dest).map(|m| m.len()).unwrap_or(0),
            with_index: index.is_some(),
        })
    })();
    let _ = fs::remove_file(&tmp_db);
    if result.is_err() {
        let _ = fs::remove_file(dest);
    }
    result
}

/// Read a backup's manifest (also checks it really is a BIZZTALK backup).
pub fn inspect(zip_path: &Path) -> Result<Manifest, String> {
    let f = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "File này không phải bản sao lưu của BIZZTALK".to_string())?;
    let mut s = String::new();
    z.by_name(MANIFEST)
        .map_err(|_| "File này không phải bản sao lưu của BIZZTALK".to_string())?
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    let m: Manifest = serde_json::from_str(&s).map_err(|_| "Bản sao lưu bị hỏng".to_string())?;
    if m.app != "BIZZTALK" {
        return Err("File này không phải bản sao lưu của BIZZTALK".into());
    }
    Ok(m)
}

/// A safe file name from the archive: plain `name.json` / `global.db`, no folders.
fn safe_name(n: &str) -> Option<&str> {
    let ok = !n.contains(['/', '\\']) && !n.starts_with('.') && (n.ends_with(".json") || n == INDEX_DB) && !NEVER.contains(&n);
    ok.then_some(n)
}

/// Unpack settings into `data_dir`. The search database is written to `db_dest`
/// (the caller swaps it in while the database is closed). Returns the restored names.
pub fn restore(zip_path: &Path, data_dir: &Path, db_dest: Option<&Path>) -> Result<Vec<String>, String> {
    inspect(zip_path)?;
    let f = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let mut done = Vec::new();
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = safe_name(entry.name()).map(str::to_string) else { continue };
        let target = if name == INDEX_DB {
            match db_dest {
                Some(p) => p.to_path_buf(),
                None => continue,
            }
        } else {
            data_dir.join(&name)
        };
        let tmp = target.with_extension("restore.tmp");
        let mut out = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        drop(out);
        fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
        done.push(name);
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_round_trip_never_includes_the_api_key() {
        let base = std::env::temp_dir().join(format!("bz_backup_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data = base.join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("sessions.json"), r#"{"sessions":[{"name":"Hồ sơ vay"}]}"#).unwrap();
        fs::write(data.join("notes.json"), r#"{"s1":[{"id":1,"text":"Gọi ngân hàng thứ 2"}]}"#).unwrap();
        fs::write(data.join("cloud.json"), r#"{"key":"sk-secret"}"#).unwrap();
        fs::write(data.join("phash-cache.json"), "{}").unwrap();
        let db = rusqlite::Connection::open(data.join(INDEX_DB)).unwrap();
        db.execute_batch("CREATE TABLE t(x TEXT); INSERT INTO t VALUES ('tóm tắt hợp đồng');").unwrap();

        let zip = base.join("BIZZTALK sao luu.zip");
        let info = create(&zip, &[data.clone(), data.clone()], Some(&db), "1.0.0", "2026-12-05").unwrap();
        assert_eq!(info.files, 3, "2 settings files + database, no duplicates");
        let m = inspect(&zip).unwrap();
        assert_eq!(m.files, vec!["notes.json", "sessions.json", INDEX_DB]);
        let raw = fs::read(&zip).unwrap();
        assert!(!raw.windows(9).any(|w| w == b"sk-secret"), "API key never leaves the computer");

        // Restore on a "new computer".
        let fresh = base.join("fresh");
        let newdb = fresh.join(INDEX_DB);
        fs::create_dir_all(&fresh).unwrap();
        let names = restore(&zip, &fresh, Some(&newdb)).unwrap();
        assert_eq!(names.len(), 3);
        assert!(fs::read_to_string(fresh.join("notes.json")).unwrap().contains("Gọi ngân hàng"));
        let v: String = rusqlite::Connection::open(&newdb).unwrap().query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(v, "tóm tắt hợp đồng");
        assert!(!fresh.join("cloud.json").exists());

        // Password-locked backup: unreadable without the password, restores with it.
        let locked = base.join("BIZZTALK sao luu.bizztalk");
        assert!(create_locked(&locked, &[data.clone()], None, "1.0.0", "2026-12-05", "12345678").is_err(), "weak password refused");
        create_locked(&locked, &[data.clone()], Some(&db), "1.0.0", "2026-12-05", "hoa-sen-tren-ho").unwrap();
        let raw = fs::read(&locked).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"notes.") && !raw.windows(4).any(|w| w == b"PK\x03\x04"), "nothing readable inside");
        assert_eq!(open_backup(&locked, None).err().as_deref(), Some(NEED_PASSWORD));
        assert!(open_backup(&locked, Some("sai-mat-khau-nhe")).is_err());
        let tmp_path;
        {
            let o = open_backup(&locked, Some("hoa-sen-tren-ho")).unwrap();
            tmp_path = o.path.clone();
            assert_eq!(inspect(&o.path).unwrap().files, vec!["notes.json", "sessions.json", INDEX_DB]);
        }
        assert!(!tmp_path.exists(), "decrypted copy deleted right after use");
        assert!(!open_backup(&zip, None).unwrap().temp, "plain backups open as they are");

        // Settings-only backup, and a random zip is refused.
        let small = base.join("nho.zip");
        assert!(!create(&small, &[data.clone()], None, "1.0.0", "2026-12-05").unwrap().with_index);
        let other = base.join("khac.zip");
        {
            let mut z = zip::ZipWriter::new(fs::File::create(&other).unwrap());
            z.start_file("../../evil.json", zip::write::FileOptions::default()).unwrap();
            z.write_all(b"{}").unwrap();
            z.finish().unwrap();
        }
        assert!(inspect(&other).unwrap_err().contains("không phải bản sao lưu"));
        assert!(safe_name("../x.json").is_none() && safe_name("a/b.json").is_none() && safe_name("cloud.json").is_none());
        fs::remove_dir_all(&base).ok();
    }
}
