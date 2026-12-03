//! Office tools (Group 1) — all offline, pure Rust, available in Lite and Full.
//!
//! - Compress files/folders to .zip; extract .zip / .tar.gz / .tgz / .7z
//! - Images → one PDF (A4, auto orientation)
//! - PDF: merge, extract pages, split into single pages, rotate
//! - Shrink images (resize + re-encode), optionally PNG/BMP/TIFF/WebP → JPG
//!
//! Safety rules shared by every tool:
//! - NEVER overwrite or modify an input. Every output is a NEW file/folder
//!   next to the input with a unique name ("name (2).zip").
//! - Outputs are written to a hidden temp name first and renamed only when
//!   complete, so a crash never leaves a half-written file under a real name.
//! - Archives are extracted into a fresh folder; entries that would escape it
//!   (zip-slip, `..`, absolute paths, symlinks) are skipped, and total size /
//!   entry count are capped against zip bombs.
//! - Trashing originals (zip "and remove originals", shrink "replace") is done
//!   by the caller only after this module reports success.

use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};

/// Extraction caps (zip-bomb protection).
pub const MAX_EXTRACT_BYTES: u64 = 50 * 1024 * 1024 * 1024; // 50 GB
pub const MAX_EXTRACT_ENTRIES: usize = 200_000;
/// PDF page size A4 in points.
const A4: (f32, f32) = (595.0, 842.0);
const PAGE_MARGIN: f32 = 24.0;

pub type Progress<'a> = &'a (dyn Fn(usize, usize) + Sync);

#[derive(Serialize, Debug, Default)]
pub struct ToolResult {
    /// Created files/folders (absolute paths).
    pub outputs: Vec<String>,
    /// Inputs that were skipped, with a short reason.
    pub skipped: Vec<Skipped>,
    /// Bytes of the inputs processed.
    pub bytes_in: u64,
    /// Bytes of the outputs created.
    pub bytes_out: u64,
    /// Number of items handled (files zipped/extracted, pages written, images…).
    pub count: usize,
}

#[derive(Serialize, Debug, Clone)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

fn skip(res: &mut ToolResult, path: &Path, reason: impl Into<String>) {
    res.skipped.push(Skipped { path: path.to_string_lossy().to_string(), reason: reason.into() });
}

// ---------------------------------------------------------------------------
// Output naming + atomic write
// ---------------------------------------------------------------------------

/// `dir/stem.ext`, or `dir/stem (2).ext`, `(3)`… — never an existing path.
pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let name = |i: usize| {
        let s = if i == 1 { stem.to_string() } else { format!("{stem} ({i})") };
        if ext.is_empty() { s } else { format!("{s}.{ext}") }
    };
    let mut i = 1;
    loop {
        let p = dir.join(name(i));
        if !p.exists() {
            return p;
        }
        i += 1;
    }
}

pub(crate) fn stem_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into())
}

pub(crate) fn parent_of(p: &Path) -> PathBuf {
    p.parent().map(|d| d.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
}

/// Temp sibling for an atomic write: ".name.part".
pub(crate) fn temp_for(final_path: &Path) -> PathBuf {
    let name = final_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    parent_of(final_path).join(format!(".{name}.part"))
}

/// Move a finished temp file into place, picking a new unique name if the
/// target appeared meanwhile (never overwrites).
pub(crate) fn commit(tmp: &Path, wanted: &Path) -> io::Result<PathBuf> {
    let target = if wanted.exists() {
        let ext = wanted.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        unique_path(&parent_of(wanted), &stem_of(wanted), &ext)
    } else {
        wanted.to_path_buf()
    };
    fs::rename(tmp, &target)?;
    Ok(target)
}

pub(crate) fn file_len(p: &Path) -> u64 {
    fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn dir_size(p: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = fs::read_dir(&d) {
            for e in rd.flatten() {
                if let Ok(ft) = e.file_type() {
                    if ft.is_dir() {
                        stack.push(e.path());
                    } else if ft.is_file() {
                        total += e.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                }
            }
        }
    }
    total
}

// ---------------------------------------------------------------------------
// ZIP: compress
// ---------------------------------------------------------------------------

/// Already-compressed formats: storing them avoids wasting CPU for ~0% gain.
const STORE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "heic", "mp4", "mov", "mkv", "avi", "webm", "m4v", "mp3",
    "m4a", "aac", "ogg", "flac", "zip", "rar", "7z", "gz", "tgz", "bz2", "xz", "zst", "dmg", "pkg",
    "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub", "jar", "apk",
];

pub(crate) fn ext_lower(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_os_junk(name: &str) -> bool {
    matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini" | ".localized")
}

/// Collect (absolute path, name inside the archive) for every regular file
/// under `inputs`. Folders keep their own name as the top-level entry.
/// Symlinks and OS junk files are left out.
fn collect_zip_entries(inputs: &[PathBuf]) -> Vec<(PathBuf, String, bool)> {
    let mut out = Vec::new(); // (path, archive name, is_dir)
    for input in inputs {
        let base = parent_of(input);
        let meta = match fs::symlink_metadata(input) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel = |p: &Path| -> String {
            p.strip_prefix(&base)
                .unwrap_or(p)
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => Some(s.to_string_lossy().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/")
        };
        if meta.is_file() {
            out.push((input.clone(), rel(input), false));
            continue;
        }
        let mut stack = vec![input.clone()];
        while let Some(dir) = stack.pop() {
            out.push((dir.clone(), format!("{}/", rel(&dir)), true));
            let mut entries: Vec<_> = match fs::read_dir(&dir) {
                Ok(rd) => rd.flatten().collect(),
                Err(_) => continue,
            };
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let ft = match e.file_type() {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                let name = e.file_name().to_string_lossy().to_string();
                if ft.is_symlink() || is_os_junk(&name) {
                    continue;
                }
                if ft.is_dir() {
                    stack.push(e.path());
                } else if ft.is_file() {
                    out.push((e.path(), rel(&e.path()), false));
                }
            }
        }
    }
    out
}

/// Zip `inputs` (files and/or folders) into one archive next to the first
/// input: "<name>.zip" for a single input, "Nen <n> muc.zip" for several.
pub fn zip_paths(inputs: &[PathBuf], on_progress: Progress) -> Result<ToolResult, String> {
    if inputs.is_empty() {
        return Err("Chưa chọn file hay thư mục nào".into());
    }
    let entries = collect_zip_entries(inputs);
    let files: Vec<&(PathBuf, String, bool)> = entries.iter().filter(|e| !e.2).collect();
    if files.is_empty() {
        return Err("Không có file nào để nén".into());
    }
    let dir = parent_of(&inputs[0]);
    let stem = if inputs.len() == 1 { stem_of(&inputs[0]) } else { format!("Nen {} muc", inputs.len()) };
    let wanted = unique_path(&dir, &stem, "zip");
    let tmp = temp_for(&wanted);

    let total = files.len();
    let mut res = ToolResult::default();
    let write = || -> Result<(), String> {
        let f = File::create(&tmp).map_err(|e| e.to_string())?;
        let mut zw = zip::ZipWriter::new(BufWriter::new(f));
        let mut done = 0;
        for (path, name, is_dir) in &entries {
            let opts = zip::write::FileOptions::default().unix_permissions(0o644);
            if *is_dir {
                zw.add_directory(name.trim_end_matches('/'), opts.unix_permissions(0o755)).map_err(|e| e.to_string())?;
                continue;
            }
            let size = file_len(path);
            let method = if STORE_EXTS.contains(&ext_lower(path).as_str()) {
                zip::CompressionMethod::Stored
            } else {
                zip::CompressionMethod::Deflated
            };
            let opts = opts.compression_method(method).large_file(size >= u32::MAX as u64);
            zw.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
            let mut src = BufReader::new(File::open(path).map_err(|e| format!("{}: {e}", path.display()))?);
            io::copy(&mut src, &mut zw).map_err(|e| e.to_string())?;
            done += 1;
            if done % 20 == 0 || done == total {
                on_progress(done, total);
            }
        }
        zw.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let out = commit(&tmp, &wanted).map_err(|e| e.to_string())?;
    res.bytes_in = files.iter().map(|f| file_len(&f.0)).sum();
    res.bytes_out = file_len(&out);
    res.count = total;
    res.outputs.push(out.to_string_lossy().to_string());
    Ok(res)
}

/// Re-open a zip and check it holds `expected_files` readable entries whose
/// sizes add up to `expected_bytes`. Used before trashing the originals.
pub fn verify_zip(zip_path: &Path, expected_files: usize, expected_bytes: u64) -> bool {
    let f = match File::open(zip_path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut ar = match zip::ZipArchive::new(BufReader::new(f)) {
        Ok(a) => a,
        Err(_) => return false,
    };
    let (mut n, mut bytes) = (0usize, 0u64);
    for i in 0..ar.len() {
        let mut e = match ar.by_index(i) {
            Ok(e) => e,
            Err(_) => return false,
        };
        if e.is_dir() {
            continue;
        }
        // Reading the whole entry also checks its CRC.
        match io::copy(&mut e, &mut io::sink()) {
            Ok(c) => bytes += c,
            Err(_) => return false,
        }
        n += 1;
    }
    n == expected_files && bytes == expected_bytes
}

// ---------------------------------------------------------------------------
// Extract: zip / tar.gz / 7z
// ---------------------------------------------------------------------------

/// Archive name → (folder stem, kind). None = unsupported.
pub fn archive_kind(p: &Path) -> Option<(String, &'static str)> {
    let name = p.file_name()?.to_string_lossy().to_string();
    let lname = name.to_lowercase();
    for (suffix, kind) in [(".tar.gz", "targz"), (".tgz", "targz"), (".zip", "zip"), (".7z", "7z")] {
        if lname.ends_with(suffix) && name.len() > suffix.len() {
            return Some((name[..name.len() - suffix.len()].to_string(), kind));
        }
    }
    None
}

/// Only plain relative names stay inside the destination.
fn safe_rel(name: &str) -> Option<PathBuf> {
    let norm = name.replace('\\', "/");
    let mut out = PathBuf::new();
    for c in Path::new(&norm).components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}

/// Extract each archive into a NEW folder next to it ("<name>" or "<name> (2)").
pub fn extract_archives(inputs: &[PathBuf], on_progress: Progress) -> Result<ToolResult, String> {
    let mut res = ToolResult::default();
    let total = inputs.len();
    for (i, input) in inputs.iter().enumerate() {
        let (stem, kind) = match archive_kind(input) {
            Some(k) => k,
            None => {
                skip(&mut res, input, "Không phải file nén hỗ trợ (.zip, .tar.gz, .tgz, .7z)");
                continue;
            }
        };
        let dest = unique_path(&parent_of(input), &stem, "");
        let tmp = temp_for(&dest);
        let _ = fs::remove_dir_all(&tmp);
        let r = fs::create_dir_all(&tmp).map_err(|e| e.to_string()).and_then(|_| match kind {
            "zip" => extract_zip(input, &tmp),
            "targz" => extract_targz(input, &tmp),
            _ => extract_7z(input, &tmp),
        });
        match r {
            Ok(n) => match commit(&tmp, &dest) {
                Ok(out) => {
                    res.bytes_in += file_len(input);
                    res.bytes_out += dir_size(&out);
                    res.count += n;
                    res.outputs.push(out.to_string_lossy().to_string());
                }
                Err(e) => {
                    let _ = fs::remove_dir_all(&tmp);
                    skip(&mut res, input, e.to_string());
                }
            },
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp);
                skip(&mut res, input, e);
            }
        }
        on_progress(i + 1, total);
    }
    Ok(res)
}

fn extract_zip(src: &Path, dest: &Path) -> Result<usize, String> {
    let f = File::open(src).map_err(|e| e.to_string())?;
    let mut ar = zip::ZipArchive::new(BufReader::new(f)).map_err(|e| format!("File zip hỏng hoặc không đọc được: {e}"))?;
    if ar.len() > MAX_EXTRACT_ENTRIES {
        return Err(format!("Quá nhiều file trong file nén ({})", ar.len()));
    }
    let mut budget = MAX_EXTRACT_BYTES;
    let mut n = 0;
    for i in 0..ar.len() {
        let mut e = ar.by_index(i).map_err(|e| {
            let s = e.to_string();
            if s.to_lowercase().contains("password") {
                "File zip có mật khẩu — chưa hỗ trợ".to_string()
            } else {
                format!("File zip hỏng: {s}")
            }
        })?;
        let rel = match e.enclosed_name().and_then(|p| safe_rel(&p.to_string_lossy())) {
            Some(r) => r,
            None => continue, // unsafe name: skipped
        };
        // Symlink entries (unix mode 0o120000) are not recreated.
        if e.unix_mode().map(|m| m & 0o170000 == 0o120000).unwrap_or(false) {
            continue;
        }
        let out = dest.join(&rel);
        if e.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut w = BufWriter::new(File::create(&out).map_err(|e| e.to_string())?);
        let copied = io::copy(&mut (&mut e).take(budget + 1), &mut w).map_err(|e| e.to_string())?;
        if copied > budget {
            return Err("File nén giải ra quá lớn (giới hạn 50 GB)".into());
        }
        budget -= copied;
        n += 1;
    }
    Ok(n)
}

fn extract_targz(src: &Path, dest: &Path) -> Result<usize, String> {
    let f = File::open(src).map_err(|e| e.to_string())?;
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(f)));
    ar.set_preserve_permissions(false);
    let mut budget = MAX_EXTRACT_BYTES;
    let mut n = 0;
    for entry in ar.entries().map_err(|e| format!("File tar.gz hỏng: {e}"))? {
        let mut e = entry.map_err(|e| format!("File tar.gz hỏng: {e}"))?;
        let t = e.header().entry_type();
        if !(t.is_file() || t.is_dir()) {
            continue; // symlinks, hard links, devices: never recreated
        }
        let rel = match e.path().ok().and_then(|p| safe_rel(&p.to_string_lossy())) {
            Some(r) => r,
            None => continue,
        };
        let size = e.header().size().unwrap_or(0);
        if size > budget {
            return Err("File nén giải ra quá lớn (giới hạn 50 GB)".into());
        }
        budget -= size;
        n += 1;
        if n > MAX_EXTRACT_ENTRIES {
            return Err("Quá nhiều file trong file nén".into());
        }
        let out = dest.join(&rel);
        if t.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            n -= 1;
            continue;
        }
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut w = BufWriter::new(File::create(&out).map_err(|e| e.to_string())?);
        io::copy(&mut e, &mut w).map_err(|e| e.to_string())?;
    }
    Ok(n)
}

fn extract_7z(src: &Path, dest: &Path) -> Result<usize, String> {
    let limits = sevenz_rust2::ExtractLimits::new()
        .max_total_size(MAX_EXTRACT_BYTES)
        .max_entries(MAX_EXTRACT_ENTRIES)
        .max_memory_kb(1024 * 1024);
    sevenz_rust2::decompress_file_with_limits(src, dest, limits).map_err(|e| {
        let s = e.to_string();
        if s.to_lowercase().contains("password") {
            "File 7z có mật khẩu — chưa hỗ trợ".to_string()
        } else {
            format!("Không giải nén được file 7z: {s}")
        }
    })?;
    let mut n = 0;
    let mut stack = vec![dest.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| e.to_string())?.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => n += 1,
                _ => {}
            }
        }
    }
    Ok(n)
}

// ---------------------------------------------------------------------------
// Images: shared decode helpers
// ---------------------------------------------------------------------------

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "heic", "heif"];

pub fn is_image(p: &Path) -> bool {
    IMAGE_EXTS.contains(&ext_lower(p).as_str())
}

/// HEIC/HEIF (iPhone photos) → a temporary JPEG using the OS's own codec:
/// `sips` on macOS, the Windows Imaging Component (HEIF extension) on Windows.
/// The caller deletes the returned file.
pub(crate) fn heic_to_temp_jpeg(path: &Path) -> Result<PathBuf, String> {
    let tmp = std::env::temp_dir().join(format!(
        "bizztalk-heic-{}-{}.jpg",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("/usr/bin/sips");
        cmd.args(["-s", "format", "jpeg", "-s", "formatOptions", "92"]).arg(path).arg("--out").arg(&tmp);
        let ok = crate::office::run_with_timeout(cmd, std::time::Duration::from_secs(60)).map(|r| r.0).unwrap_or(false);
        if ok && file_len(&tmp) > 0 {
            return Ok(tmp);
        }
        let _ = fs::remove_file(&tmp);
        return Err("Không đọc được ảnh HEIC".into());
    }
    #[cfg(windows)]
    {
        const PS: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationCore
$s = [IO.File]::OpenRead($env:BZ_IN)
try {
  $d = [Windows.Media.Imaging.BitmapDecoder]::Create($s, 'PreservePixelFormat', 'OnLoad')
  $e = New-Object Windows.Media.Imaging.JpegBitmapEncoder
  $e.QualityLevel = 92
  $e.Frames.Add($d.Frames[0])
  $o = [IO.File]::Create($env:BZ_OUT)
  try { $e.Save($o) } finally { $o.Close() }
} finally { $s.Close() }
"#;
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", PS])
            .env("BZ_IN", path)
            .env("BZ_OUT", &tmp);
        let ok = crate::office::run_with_timeout(cmd, std::time::Duration::from_secs(60)).map(|r| r.0).unwrap_or(false);
        if ok && file_len(&tmp) > 0 {
            return Ok(tmp);
        }
        let _ = fs::remove_file(&tmp);
        return Err("Không đọc được ảnh HEIC — hãy cài \"HEIF Image Extensions\" từ Microsoft Store".into());
    }
    #[allow(unreachable_code)]
    {
        let _ = (tmp, path);
        Err("Ảnh HEIC chưa đọc được trên hệ điều hành này".into())
    }
}

fn is_heic(path: &Path) -> bool {
    matches!(ext_lower(path).as_str(), "heic" | "heif")
}

/// Decode an image with EXIF orientation applied (phone photos stand upright).
/// HEIC goes through the OS converter first.
pub(crate) fn decode_oriented(path: &Path) -> Result<image::DynamicImage, String> {
    if is_heic(path) {
        let tmp = heic_to_temp_jpeg(path)?;
        let r = decode_oriented_raw(&tmp);
        let _ = fs::remove_file(&tmp);
        return r;
    }
    decode_oriented_raw(path)
}

fn decode_oriented_raw(path: &Path) -> Result<image::DynamicImage, String> {
    use image::ImageDecoder;
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| format!("Không đọc được ảnh: {e}"))?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|e| format!("Không đọc được ảnh: {e}"))?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// Flatten any alpha onto white and return 8-bit RGB.
pub(crate) fn to_rgb_on_white(img: &image::DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let mut out = image::RgbImage::new(rgba.width(), rgba.height());
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = p[3] as u32;
        for c in 0..3 {
            o[c] = ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    out
}

pub(crate) fn encode_jpeg(rgb: &image::RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(30, 95))
        .encode_image(rgb)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

// ---------------------------------------------------------------------------
// Images → PDF
// ---------------------------------------------------------------------------

/// JPEG bytes + size + PDF colour space for one image. Plain RGB/grey JPEGs
/// with no rotation are embedded byte-for-byte (no quality loss, small file);
/// everything else is decoded, rotated upright and re-encoded at quality 90.
pub(crate) fn image_for_pdf(path: &Path) -> Result<(Vec<u8>, u32, u32, &'static str), String> {
    use image::ImageDecoder;
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let is_jpeg = bytes.starts_with(&[0xFF, 0xD8]);
    if is_jpeg {
        if let Ok(mut dec) = image::codecs::jpeg::JpegDecoder::new(Cursor::new(&bytes)) {
            let (w, h) = dec.dimensions();
            let orient = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
            let cs = match dec.color_type() {
                image::ColorType::Rgb8 => Some("DeviceRGB"),
                image::ColorType::L8 => Some("DeviceGray"),
                _ => None, // CMYK etc. → re-encode
            };
            if let (Some(cs), image::metadata::Orientation::NoTransforms) = (cs, orient) {
                return Ok((bytes, w, h, cs));
            }
        }
    }
    let img = decode_oriented(path)?;
    let rgb = to_rgb_on_white(&img);
    let (w, h) = rgb.dimensions();
    Ok((encode_jpeg(&rgb, 90)?, w, h, "DeviceRGB"))
}

/// One JPEG page image: bytes, width, height, PDF colour space.
pub(crate) type PageJpeg = (Vec<u8>, u32, u32, &'static str);

/// Build a PDF with every image on its own A4 page (portrait or landscape to
/// match the image), scaled to fit inside a small margin, centred.
pub(crate) fn image_pages_doc(pages: Vec<PageJpeg>) -> Result<lopdf::Document, String> {
    use lopdf::content::{Content, Operation};
    use lopdf::{dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for (jpeg, w, h, cs) in pages {
        let (pw, ph) = if w > h { (A4.1, A4.0) } else { A4 };
        let scale = ((pw - 2.0 * PAGE_MARGIN) / w as f32).min((ph - 2.0 * PAGE_MARGIN) / h as f32);
        let (dw, dh) = (w as f32 * scale, h as f32 * scale);
        let (x, y) = ((pw - dw) / 2.0, (ph - dh) / 2.0);
        let mut img_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w as i64,
                "Height" => h as i64,
                "ColorSpace" => cs,
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg,
        );
        img_stream.allows_compression = false;
        let img_id = doc.add_object(img_stream);
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new("cm", vec![dw.into(), 0.into(), 0.into(), dh.into(), x.into(), y.into()]),
                Operation::new("Do", vec![Object::Name(b"Im0".to_vec())]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().map_err(|e| e.to_string())?));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), pw.into(), ph.into()],
            "Contents" => content_id,
            "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => img_id } },
        });
        kids.push(page_id.into());
    }
    if kids.is_empty() {
        return Err("Không ảnh nào đọc được".into());
    }
    let n = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n }));
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    Ok(doc)
}

/// Images → one PDF next to the first image.
pub fn images_to_pdf(inputs: &[PathBuf], on_progress: Progress) -> Result<ToolResult, String> {
    if inputs.is_empty() {
        return Err("Chưa chọn ảnh nào".into());
    }
    let mut res = ToolResult::default();
    let mut pages = Vec::new();
    let total = inputs.len();
    for (i, path) in inputs.iter().enumerate() {
        on_progress(i, total);
        match image_for_pdf(path) {
            Ok(p) => {
                res.bytes_in += file_len(path);
                res.count += 1;
                pages.push(p);
            }
            Err(e) => skip(&mut res, path, e),
        }
    }
    let mut doc = image_pages_doc(pages)?;
    let stem = if inputs.len() == 1 { stem_of(&inputs[0]) } else { format!("{} anh", res.count) };
    let out = save_pdf(&mut doc, &parent_of(&inputs[0]), &stem)?;
    res.bytes_out = file_len(&out);
    res.outputs.push(out.to_string_lossy().to_string());
    on_progress(total, total);
    Ok(res)
}

pub(crate) fn save_pdf(doc: &mut lopdf::Document, dir: &Path, stem: &str) -> Result<PathBuf, String> {
    let wanted = unique_path(dir, stem, "pdf");
    let tmp = temp_for(&wanted);
    if let Err(e) = doc.save(&tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Không ghi được PDF: {e}"));
    }
    commit(&tmp, &wanted).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// PDF: merge / extract / split / rotate
// ---------------------------------------------------------------------------

pub(crate) fn load_pdf(path: &Path) -> Result<lopdf::Document, String> {
    let doc = lopdf::Document::load(path).map_err(|e| format!("Không đọc được PDF: {e}"))?;
    if doc.is_encrypted() {
        return Err("PDF có mật khẩu/bảo vệ — chưa hỗ trợ".into());
    }
    Ok(doc)
}

/// Copy attributes a page inherits from its parent Pages nodes (MediaBox,
/// CropBox, Resources, Rotate) onto the page itself, so the page keeps its look
/// when it is moved under a new parent (merge) or its old parents are pruned.
pub(crate) fn flatten_inherited(doc: &mut lopdf::Document) {
    const KEYS: [&[u8]; 4] = [b"MediaBox", b"CropBox", b"Resources", b"Rotate"];
    let pages: Vec<lopdf::ObjectId> = doc.get_pages().into_values().collect();
    for pid in pages {
        let mut found: Vec<(&[u8], lopdf::Object)> = Vec::new();
        let mut cur = doc.get_dictionary(pid).ok().and_then(|d| d.get(b"Parent").ok()).and_then(|p| p.as_reference().ok());
        let mut guard = 0;
        while let Some(parent) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            let pd = match doc.get_dictionary(parent) {
                Ok(d) => d,
                Err(_) => break,
            };
            for k in KEYS {
                if !found.iter().any(|(fk, _)| *fk == k) {
                    if let Ok(v) = pd.get(k) {
                        found.push((k, v.clone()));
                    }
                }
            }
            cur = pd.get(b"Parent").ok().and_then(|p| p.as_reference().ok());
        }
        if let Ok(page) = doc.get_dictionary_mut(pid) {
            for (k, v) in found {
                if !page.has(k) {
                    page.set(k, v);
                }
            }
        }
    }
}

/// Merge already-loaded documents, in order, into one new document.
pub(crate) fn merge_docs(docs: Vec<lopdf::Document>) -> lopdf::Document {
    use lopdf::{dictionary, Document, Object};
    let mut next_id = 1u32;
    let mut page_ids: Vec<lopdf::ObjectId> = Vec::new();
    let mut objects = std::collections::BTreeMap::new();
    for mut doc in docs {
        flatten_inherited(&mut doc);
        doc.renumber_objects_with(next_id);
        next_id = doc.max_id + 1;
        page_ids.extend(doc.get_pages().into_values());
        objects.extend(doc.objects);
    }
    let mut out = Document::with_version("1.5");
    let pages_id = (next_id, 0);
    for (id, obj) in objects {
        // Old document roots and page trees are replaced by the new ones.
        let t = match &obj {
            Object::Dictionary(d) => d.get(b"Type").ok().and_then(|t| t.as_name().ok()).map(|n| n.to_vec()),
            _ => None,
        };
        if matches!(t.as_deref(), Some(b"Catalog") | Some(b"Pages")) {
            continue;
        }
        out.objects.insert(id, obj);
    }
    for pid in &page_ids {
        if let Ok(d) = out.get_dictionary_mut(*pid) {
            d.set("Parent", Object::Reference(pages_id));
        }
    }
    let kids: Vec<Object> = page_ids.iter().map(|id| Object::Reference(*id)).collect();
    out.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => page_ids.len() as i64 }),
    );
    out.max_id = next_id;
    let catalog_id = out.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    out.trailer.set("Root", catalog_id);
    out.prune_objects();
    out
}

/// Merge PDFs in the given order into one new PDF next to the first one.
pub fn merge_pdfs(inputs: &[PathBuf], on_progress: Progress) -> Result<ToolResult, String> {
    if inputs.len() < 2 {
        return Err("Chọn ít nhất 2 file PDF để gộp".into());
    }
    let mut res = ToolResult::default();
    let mut docs = Vec::new();
    let total = inputs.len();
    for (i, path) in inputs.iter().enumerate() {
        docs.push(load_pdf(path).map_err(|e| format!("{}: {e}", path.display()))?);
        res.bytes_in += file_len(path);
        on_progress(i + 1, total);
    }
    let mut out = merge_docs(docs);
    res.count = out.get_pages().len();
    let o = save_pdf(&mut out, &parent_of(&inputs[0]), &format!("{} (gop)", stem_of(&inputs[0])))?;
    res.bytes_out = file_len(&o);
    res.outputs.push(o.to_string_lossy().to_string());
    Ok(res)
}

/// Parse "1-3, 5, 8-" (1-based, inclusive; open end = last page) against
/// `n` pages. Returns sorted unique page numbers, or an error message.
pub fn parse_pages(spec: &str, n: u32) -> Result<Vec<u32>, String> {
    let mut out = std::collections::BTreeSet::new();
    let bad = || format!("Danh sách trang không hợp lệ: \"{spec}\" (ví dụ: 1-3, 5)");
    for part in spec.split(|c| c == ',' || c == ';').map(str::trim).filter(|s| !s.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => {
                let a: u32 = a.trim().parse().map_err(|_| bad())?;
                let b: u32 = if b.trim().is_empty() { n } else { b.trim().parse().map_err(|_| bad())? };
                (a, b)
            }
            None => {
                let a: u32 = part.parse().map_err(|_| bad())?;
                (a, a)
            }
        };
        if a == 0 || b < a {
            return Err(bad());
        }
        if a > n {
            return Err(format!("File chỉ có {n} trang"));
        }
        for p in a..=b.min(n) {
            out.insert(p);
        }
    }
    if out.is_empty() {
        return Err(bad());
    }
    Ok(out.into_iter().collect())
}

/// A copy of `doc` keeping only `keep` (1-based page numbers).
fn keep_pages(path: &Path, keep: &[u32]) -> Result<lopdf::Document, String> {
    let mut doc = load_pdf(path)?;
    flatten_inherited(&mut doc);
    let all: Vec<u32> = doc.get_pages().into_keys().collect();
    let drop: Vec<u32> = all.into_iter().filter(|p| !keep.contains(p)).collect();
    if !drop.is_empty() {
        doc.delete_pages(&drop);
    }
    doc.prune_objects();
    Ok(doc)
}

/// Extract the pages in `spec` into one new PDF.
pub fn extract_pages(input: &Path, spec: &str) -> Result<ToolResult, String> {
    let n = load_pdf(input)?.get_pages().len() as u32;
    let pages = parse_pages(spec, n)?;
    let mut doc = keep_pages(input, &pages)?;
    let label = spec.replace([' ', ','], "_").replace("__", "_");
    let out = save_pdf(&mut doc, &parent_of(input), &format!("{} (trang {})", stem_of(input), label.trim_matches('_')))?;
    Ok(ToolResult {
        bytes_in: file_len(input),
        bytes_out: file_len(&out),
        count: pages.len(),
        outputs: vec![out.to_string_lossy().to_string()],
        skipped: vec![],
    })
}

/// One PDF per page, in a new folder "<name> (tung trang)".
pub fn split_pages(input: &Path, on_progress: Progress) -> Result<ToolResult, String> {
    const MAX_SPLIT: u32 = 500;
    let n = load_pdf(input)?.get_pages().len() as u32;
    if n > MAX_SPLIT {
        return Err(format!("File có {n} trang — tách từng trang tối đa {MAX_SPLIT}; hãy dùng \"Lấy trang\""));
    }
    let stem = stem_of(input);
    let folder = unique_path(&parent_of(input), &format!("{stem} (tung trang)"), "");
    let tmp = temp_for(&folder);
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let width = n.to_string().len();
    let run = || -> Result<(), String> {
        for p in 1..=n {
            let mut doc = keep_pages(input, &[p])?;
            doc.save(tmp.join(format!("{stem} - trang {:0width$}.pdf", p, width = width)))
                .map_err(|e| e.to_string())?;
            on_progress(p as usize, n as usize);
        }
        Ok(())
    };
    if let Err(e) = run() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let out = commit(&tmp, &folder).map_err(|e| e.to_string())?;
    Ok(ToolResult {
        bytes_in: file_len(input),
        bytes_out: dir_size(&out),
        count: n as usize,
        outputs: vec![out.to_string_lossy().to_string()],
        skipped: vec![],
    })
}

/// Rotate pages (all when `spec` is empty) by `degrees` (90/180/270) into a new PDF.
pub fn rotate_pdf(input: &Path, degrees: i64, spec: &str) -> Result<ToolResult, String> {
    if ![90, 180, 270].contains(&degrees.rem_euclid(360)) {
        return Err("Góc xoay phải là 90, 180 hoặc 270".into());
    }
    let mut doc = load_pdf(input)?;
    flatten_inherited(&mut doc);
    let pages = doc.get_pages();
    let n = pages.len() as u32;
    let targets = if spec.trim().is_empty() { (1..=n).collect() } else { parse_pages(spec, n)? };
    for p in &targets {
        if let Some(id) = pages.get(p) {
            if let Ok(d) = doc.get_dictionary_mut(*id) {
                let cur = d.get(b"Rotate").ok().and_then(|r| r.as_i64().ok()).unwrap_or(0);
                d.set("Rotate", (cur + degrees).rem_euclid(360));
            }
        }
    }
    let out = save_pdf(&mut doc, &parent_of(input), &format!("{} (xoay)", stem_of(input)))?;
    Ok(ToolResult {
        bytes_in: file_len(input),
        bytes_out: file_len(&out),
        count: targets.len(),
        outputs: vec![out.to_string_lossy().to_string()],
        skipped: vec![],
    })
}

// ---------------------------------------------------------------------------
// Shrink images
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize, Debug, Clone, Copy)]
pub struct ShrinkOptions {
    /// Longest side in px after resizing (0 = keep size).
    pub max_side: u32,
    /// JPEG quality 30–95.
    pub quality: u8,
    /// Convert PNG/WebP/BMP/TIFF to JPG (loses transparency → white).
    pub to_jpeg: bool,
}

#[derive(Serialize, Debug, Clone)]
pub struct ShrunkFile {
    pub input: String,
    pub output: String,
    pub before: u64,
    pub after: u64,
}

#[derive(Serialize, Debug, Default)]
pub struct ShrinkResult {
    pub files: Vec<ShrunkFile>,
    pub skipped: Vec<Skipped>,
}

/// Shrink each image into a NEW file "<name>-nho.<ext>" next to it. Only kept
/// when it is actually smaller; the original's modified date is copied over.
/// (Replacing originals is the caller's job, using `files`.)
pub fn shrink_images(inputs: &[PathBuf], opt: ShrinkOptions, on_progress: Progress) -> ShrinkResult {
    let mut res = ShrinkResult::default();
    let total = inputs.len();
    for (i, path) in inputs.iter().enumerate() {
        on_progress(i, total);
        let mut r = ToolResult::default();
        match shrink_one(path, opt) {
            Ok(Some(f)) => res.files.push(f),
            Ok(None) => skip(&mut r, path, "Đã gọn sẵn — bản nén không nhỏ hơn"),
            Err(e) => skip(&mut r, path, e),
        }
        res.skipped.extend(r.skipped);
    }
    on_progress(total, total);
    res
}

fn shrink_one(path: &Path, opt: ShrinkOptions) -> Result<Option<ShrunkFile>, String> {
    use image::ImageEncoder;
    let ext = ext_lower(path);
    if !is_image(path) {
        return Err("Không phải ảnh hỗ trợ (JPG, PNG, WebP, BMP, TIFF)".into());
    }
    let before = file_len(path);
    let mut img = decode_oriented(path)?;
    if opt.max_side > 0 && img.width().max(img.height()) > opt.max_side {
        img = img.resize(opt.max_side, opt.max_side, image::imageops::FilterType::CatmullRom);
    }
    let as_jpeg = matches!(ext.as_str(), "jpg" | "jpeg") || opt.to_jpeg || matches!(ext.as_str(), "bmp" | "tif" | "tiff");
    let (bytes, out_ext) = if as_jpeg {
        (encode_jpeg(&to_rgb_on_white(&img), opt.quality)?, "jpg")
    } else if ext == "png" {
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new_with_quality(
            &mut buf,
            image::codecs::png::CompressionType::Best,
            image::codecs::png::FilterType::Adaptive,
        )
        .write_image(img.as_bytes(), img.width(), img.height(), img.color().into())
        .map_err(|e| e.to_string())?;
        (buf, "png")
    } else {
        // WebP without JPG conversion: the encoder here is lossless only, which
        // rarely beats the original — convert instead.
        (encode_jpeg(&to_rgb_on_white(&img), opt.quality)?, "jpg")
    };
    if bytes.len() as u64 >= before {
        return Ok(None);
    }
    let wanted = unique_path(&parent_of(path), &format!("{}-nho", stem_of(path)), out_ext);
    let tmp = temp_for(&wanted);
    let write = || -> io::Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(&bytes)?;
        if let Ok(m) = fs::metadata(path).and_then(|m| m.modified()) {
            let _ = f.set_modified(m);
        }
        f.sync_all()
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    let out = commit(&tmp, &wanted).map_err(|e| e.to_string())?;
    Ok(Some(ShrunkFile {
        input: path.to_string_lossy().to_string(),
        output: out.to_string_lossy().to_string(),
        before,
        after: bytes.len() as u64,
    }))
}

/// After the original went to the Trash: give the shrunk file the original's
/// name (extension may change, e.g. .png → .jpg). Never overwrites.
pub fn take_original_name(shrunk: &Path, original: &Path) -> Result<PathBuf, String> {
    let ext = ext_lower(shrunk);
    let wanted = parent_of(original).join(format!("{}.{}", stem_of(original), ext));
    commit(shrunk, &wanted).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "asoka-tools-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn write(p: &Path, data: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }
    fn noprog() -> impl Fn(usize, usize) + Sync {
        |_, _| {}
    }
    fn photo(w: u32, h: u32) -> image::DynamicImage {
        image::DynamicImage::ImageRgb8(image::ImageBuffer::from_fn(w, h, |x, y| {
            image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, ((x + y) % 256) as u8])
        }))
    }

    #[test]
    fn zip_roundtrip_skips_junk_and_never_overwrites() {
        let d = tmpdir("zip");
        write(&d.join("Hoso/a.txt"), b"hello hello hello");
        write(&d.join("Hoso/sub/b.pdf"), &[7u8; 5000]);
        write(&d.join("Hoso/.DS_Store"), b"junk");
        write(&d.join("Hoso.zip"), b"existing");
        let r = zip_paths(&[d.join("Hoso")], &noprog()).unwrap();
        assert_eq!(r.count, 2);
        assert!(r.outputs[0].ends_with("Hoso (2).zip"));
        assert_eq!(fs::read(d.join("Hoso.zip")).unwrap(), b"existing");
        assert!(verify_zip(Path::new(&r.outputs[0]), 2, 17 + 5000));
        assert!(!verify_zip(Path::new(&r.outputs[0]), 3, 17 + 5000));

        let x = extract_archives(&[PathBuf::from(&r.outputs[0])], &noprog()).unwrap();
        assert!(x.skipped.is_empty(), "{:?}", x.skipped);
        let out = PathBuf::from(&x.outputs[0]);
        assert!(out.ends_with("Hoso (2)"));
        assert_eq!(fs::read(out.join("Hoso/sub/b.pdf")).unwrap(), vec![7u8; 5000]);
        assert!(!out.join("Hoso/.DS_Store").exists());
        assert!(fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn zip_slip_entries_are_skipped() {
        let d = tmpdir("slip");
        let p = d.join("evil.zip");
        {
            let mut zw = zip::ZipWriter::new(File::create(&p).unwrap());
            let o = zip::write::FileOptions::default();
            zw.start_file("../escaped.txt", o).unwrap();
            zw.write_all(b"x").unwrap();
            zw.start_file("/abs.txt", o).unwrap();
            zw.write_all(b"x").unwrap();
            zw.start_file("ok/fine.txt", o).unwrap();
            zw.write_all(b"fine").unwrap();
            zw.finish().unwrap();
        }
        let x = extract_archives(&[p], &noprog()).unwrap();
        assert_eq!(x.count, 1);
        assert!(!d.join("escaped.txt").exists() && !d.parent().unwrap().join("escaped.txt").exists());
        assert!(d.join("evil/ok/fine.txt").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn targz_and_7z_extract() {
        let d = tmpdir("tgz");
        let src = d.join("src");
        write(&src.join("x.txt"), b"tar content");
        {
            let f = File::create(d.join("pack.tar.gz")).unwrap();
            let gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut b = tar::Builder::new(gz);
            b.append_path_with_name(src.join("x.txt"), "inner/x.txt").unwrap();
            b.into_inner().unwrap().finish().unwrap();
        }
        sevenz_rust2::compress_to_path(&src, d.join("pack.7z")).unwrap();
        let x = extract_archives(&[d.join("pack.tar.gz"), d.join("pack.7z"), d.join("src/x.txt")], &noprog()).unwrap();
        assert_eq!(x.outputs.len(), 2);
        assert_eq!(x.skipped.len(), 1);
        assert_eq!(fs::read(d.join("pack/inner/x.txt")).unwrap(), b"tar content");
        let seven = PathBuf::from(&x.outputs[1]);
        assert!(seven.ends_with("pack (2)"));
        let found = fs::read_dir(&seven).unwrap().flatten().count();
        assert!(found >= 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn images_to_pdf_then_merge_extract_split_rotate() {
        let d = tmpdir("pdf");
        photo(1200, 800).save(d.join("a.jpg")).unwrap();
        photo(600, 900).save(d.join("b.png")).unwrap();
        write(&d.join("bad.jpg"), b"nope");
        let r = images_to_pdf(&[d.join("a.jpg"), d.join("b.png"), d.join("bad.jpg")], &noprog()).unwrap();
        assert_eq!(r.count, 2);
        assert_eq!(r.skipped.len(), 1);
        let pdf1 = PathBuf::from(&r.outputs[0]);
        let doc = lopdf::Document::load(&pdf1).unwrap();
        assert_eq!(doc.get_pages().len(), 2);
        // landscape page for the wide image
        let first = doc.get_pages()[&1];
        let mb = doc.get_dictionary(first).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().clone();
        assert!(mb[2].as_float().unwrap() > mb[3].as_float().unwrap());

        let single = images_to_pdf(&[d.join("a.jpg")], &noprog()).unwrap();
        let pdf2 = PathBuf::from(&single.outputs[0]);
        let m = merge_pdfs(&[pdf1.clone(), pdf2.clone()], &noprog()).unwrap();
        let merged = lopdf::Document::load(&m.outputs[0]).unwrap();
        assert_eq!(merged.get_pages().len(), 3);
        for (_, id) in merged.get_pages() {
            let page = merged.get_dictionary(id).unwrap();
            assert!(page.has(b"MediaBox") && page.has(b"Resources"));
        }

        let e = extract_pages(Path::new(&m.outputs[0]), "2-3").unwrap();
        assert_eq!(lopdf::Document::load(&e.outputs[0]).unwrap().get_pages().len(), 2);
        assert!(extract_pages(Path::new(&m.outputs[0]), "5").is_err());

        let s = split_pages(Path::new(&m.outputs[0]), &noprog()).unwrap();
        assert_eq!(fs::read_dir(&s.outputs[0]).unwrap().count(), 3);

        let rot = rotate_pdf(&pdf1, 90, "2").unwrap();
        let rd = lopdf::Document::load(&rot.outputs[0]).unwrap();
        let p2 = rd.get_pages()[&2];
        assert_eq!(rd.get_dictionary(p2).unwrap().get(b"Rotate").unwrap().as_i64().unwrap(), 90);
        assert!(rotate_pdf(&pdf1, 45, "").is_err());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn page_spec_parsing() {
        assert_eq!(parse_pages("1-3, 5", 10).unwrap(), vec![1, 2, 3, 5]);
        assert_eq!(parse_pages("8-", 10).unwrap(), vec![8, 9, 10]);
        assert_eq!(parse_pages("3;3,2", 10).unwrap(), vec![2, 3]);
        assert!(parse_pages("0", 10).is_err());
        assert!(parse_pages("5-2", 10).is_err());
        assert!(parse_pages("abc", 10).is_err());
        assert!(parse_pages("11", 10).is_err());
    }

    #[test]
    fn shrink_keeps_original_and_only_writes_smaller_files() {
        let d = tmpdir("shrink");
        let big = photo(3000, 2000);
        big.save_with_format(d.join("big.png"), image::ImageFormat::Png).unwrap();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(64, 64, image::Rgb([9, 9, 9])))
            .save(d.join("tiny.jpg"))
            .unwrap();
        let before_big = file_len(&d.join("big.png"));
        let r = shrink_images(
            &[d.join("big.png"), d.join("tiny.jpg")],
            ShrinkOptions { max_side: 1600, quality: 80, to_jpeg: true },
            &noprog(),
        );
        assert_eq!(r.files.len(), 1, "{:?}", r.skipped);
        assert_eq!(r.skipped.len(), 1);
        let f = &r.files[0];
        assert!(f.output.ends_with("big-nho.jpg"));
        assert!(f.after < f.before);
        assert_eq!(file_len(&d.join("big.png")), before_big); // original untouched
        let out = image::open(&f.output).unwrap();
        assert_eq!(out.width().max(out.height()), 1600);

        // Replace flow: original gone (trashed by caller) → shrunk takes its name.
        fs::remove_file(d.join("big.png")).unwrap();
        let renamed = take_original_name(Path::new(&f.output), &d.join("big.png")).unwrap();
        assert!(renamed.ends_with("big.jpg"));
        fs::remove_dir_all(&d).unwrap();
    }
}
