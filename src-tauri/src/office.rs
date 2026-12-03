//! Office tools (Group 2): Word/Excel/PowerPoint → PDF and PDF compression.
//!
//! These need a renderer the app cannot ship itself, so they use programs the
//! user may already have (same pattern as Ollama/Tesseract):
//! - LibreOffice (`soffice`, free, any OS) for documents → PDF. On Windows,
//!   Microsoft Office (Word/Excel/PowerPoint via COM) is used when LibreOffice
//!   is not installed.
//! - Ghostscript (`gs` / `gswin64c`) for strong PDF compression. Without it a
//!   basic, lossless compression (lopdf) still works.
//!
//! Same safety rules as tools.rs: inputs are never modified, outputs are new
//! uniquely named files next to the input, written to a temp name first.
//! Every external process runs with a timeout and is killed if it hangs;
//! LibreOffice runs with its OWN profile so it never touches (or is blocked
//! by) a LibreOffice window the user has open. File paths reach PowerShell
//! through environment variables, never by pasting them into the script.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::tools::{commit, file_len, parent_of, stem_of, temp_for, unique_path, Progress, Skipped, ToolResult};

/// Per-file time limit for an external converter.
pub const CONVERT_TIMEOUT: Duration = Duration::from_secs(180);

pub const DOC_EXTS: &[&str] = &["doc", "docx", "odt", "rtf", "txt"];
pub const SHEET_EXTS: &[&str] = &["xls", "xlsx", "ods", "csv"];
pub const SLIDE_EXTS: &[&str] = &["ppt", "pptx", "odp"];

pub fn is_office_file(p: &Path) -> bool {
    let e = crate::tools::ext_lower(p);
    DOC_EXTS.contains(&e.as_str()) || SHEET_EXTS.contains(&e.as_str()) || SLIDE_EXTS.contains(&e.as_str())
}

// ---------------------------------------------------------------------------
// Finding the external programs
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Default, Clone)]
pub struct OfficeStatus {
    /// LibreOffice `soffice` binary, if found.
    pub soffice: Option<String>,
    /// Microsoft Office apps usable through COM (Windows only): "word", "excel", "powerpoint".
    pub ms_office: Vec<String>,
    /// Ghostscript binary, if found.
    pub gs: Option<String>,
}

/// Directories searched besides PATH (GUI apps on macOS get a minimal PATH).
fn extra_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into(), "/usr/bin".into(), "/snap/bin".into()];
    if let Some(home) = std::env::var_os("HOME") {
        v.push(PathBuf::from(home).join(".local/bin"));
    }
    v
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(extra_dirs());
    for d in dirs {
        for n in names {
            let p = d.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn find_soffice() -> Option<PathBuf> {
    let mut fixed: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        fixed.push("/Applications/LibreOffice.app/Contents/MacOS/soffice".into());
        if let Some(home) = std::env::var_os("HOME") {
            fixed.push(PathBuf::from(home).join("Applications/LibreOffice.app/Contents/MacOS/soffice"));
        }
    }
    #[cfg(windows)]
    {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                fixed.push(PathBuf::from(&base).join("LibreOffice/program/soffice.exe"));
                fixed.push(PathBuf::from(&base).join("Programs/LibreOffice/program/soffice.exe"));
            }
        }
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        fixed.push("/usr/lib/libreoffice/program/soffice".into());
        fixed.push("/opt/libreoffice/program/soffice".into());
    }
    fixed
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| find_in_path(&["soffice", "libreoffice", "soffice.exe"]))
}

pub fn find_gs() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // Ghostscript installs into %ProgramFiles%\gs\gs<version>\bin.
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(base) = std::env::var_os(var) {
                if let Ok(rd) = fs::read_dir(PathBuf::from(base).join("gs")) {
                    let mut vers: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                    vers.sort();
                    for v in vers.into_iter().rev() {
                        for exe in ["gswin64c.exe", "gswin32c.exe"] {
                            let p = v.join("bin").join(exe);
                            if p.is_file() {
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
    }
    find_in_path(&["gs", "gswin64c.exe", "gswin32c.exe"])
}

/// Microsoft Office apps registered for automation (Windows only).
pub fn find_ms_office() -> Vec<String> {
    #[cfg(windows)]
    {
        let mut v = Vec::new();
        for (prog, name) in [("Word.Application", "word"), ("Excel.Application", "excel"), ("PowerPoint.Application", "powerpoint")] {
            let ok = hidden(Command::new("reg"))
                .args(["query", &format!("HKCR\\{prog}\\CurVer")])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                v.push(name.to_string());
            }
        }
        v
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn status() -> OfficeStatus {
    OfficeStatus {
        soffice: find_soffice().map(|p| p.to_string_lossy().to_string()),
        ms_office: find_ms_office(),
        gs: find_gs().map(|p| p.to_string_lossy().to_string()),
    }
}

// ---------------------------------------------------------------------------
// Running external programs safely
// ---------------------------------------------------------------------------

/// No console window flashing on Windows.
#[allow(unused_mut)]
fn hidden(mut cmd: Command) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Run to completion or kill after `timeout`. Returns (success, stderr+stdout tail).
pub(crate) fn run_with_timeout(cmd: Command, timeout: Duration) -> Result<(bool, String), String> {
    let mut cmd = hidden(cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Không chạy được chương trình chuyển đổi: {e}"))?;
    // Drain pipes on threads so a chatty process can never block on a full pipe.
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_string(o, &mut s);
        }
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err.as_mut() {
            let _ = std::io::Read::read_to_string(e, &mut s);
        }
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Quá {} giây không xong — đã dừng", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let text = format!("{}{}", t_err.join().unwrap_or_default(), t_out.join().unwrap_or_default());
    let tail: String = text.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ");
    Ok((status.success(), tail))
}

/// `file:///…` URL for LibreOffice's -env:UserInstallation.
pub fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = if s.starts_with('/') { s } else { format!("/{s}") };
    let mut out = String::from("file://");
    for b in s.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || "/-_.~:".contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Documents → PDF
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Converter {
    LibreOffice { soffice: PathBuf, profile: PathBuf },
    /// Windows only: Microsoft Office through COM.
    MsOffice { apps: Vec<String> },
}

/// Convert each document to "<name>.pdf" next to it (unique name).
pub fn convert_to_pdf(conv: &Converter, inputs: &[PathBuf], on_progress: Progress) -> ToolResult {
    let mut res = ToolResult::default();
    let total = inputs.len();
    for (i, input) in inputs.iter().enumerate() {
        on_progress(i, total);
        if !is_office_file(input) {
            res.skipped.push(Skipped { path: input.to_string_lossy().to_string(), reason: "Không phải file Word/Excel/PowerPoint".into() });
            continue;
        }
        if let Err(e) = looks_valid(input) {
            res.skipped.push(Skipped { path: input.to_string_lossy().to_string(), reason: e });
            continue;
        }
        let r = match conv {
            Converter::LibreOffice { soffice, profile } => convert_lo(soffice, profile, input),
            Converter::MsOffice { apps } => convert_ms(apps, input),
        };
        match r {
            Ok(out) => {
                res.bytes_in += file_len(input);
                res.bytes_out += file_len(&out);
                res.count += 1;
                res.outputs.push(out.to_string_lossy().to_string());
            }
            Err(e) => res.skipped.push(Skipped { path: input.to_string_lossy().to_string(), reason: e }),
        }
    }
    on_progress(total, total);
    res
}

/// Check the file really is what its extension says. LibreOffice happily
/// imports a corrupt .docx as plain text and "succeeds" with a garbage PDF.
fn looks_valid(p: &Path) -> Result<(), String> {
    let mut head = [0u8; 8];
    let n = fs::File::open(p)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .map_err(|e| format!("Không mở được file: {e}"))?;
    let head = &head[..n];
    let ok = match crate::tools::ext_lower(p).as_str() {
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" => head.starts_with(b"PK\x03\x04"),
        "doc" | "xls" | "ppt" => head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) || head.starts_with(b"PK\x03\x04") || head.starts_with(b"{\\rtf") || head.starts_with(b"<"),
        "rtf" => head.starts_with(b"{\\rtf"),
        _ => true, // txt / csv: any text
    };
    if n == 0 {
        return Err("File rỗng".into());
    }
    if ok { Ok(()) } else { Err("File hỏng hoặc không đúng định dạng như tên đuôi".into()) }
}

fn convert_lo(soffice: &Path, profile: &Path, input: &Path) -> Result<PathBuf, String> {
    let dir = parent_of(input);
    let stem = stem_of(input);
    // Private work folder: LibreOffice names its output after the input.
    let work = temp_for(&dir.join(format!("{stem}.convert")));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let _ = fs::create_dir_all(profile);
    let mut cmd = Command::new(soffice);
    cmd.arg(format!("-env:UserInstallation={}", file_url(profile)))
        .args(["--headless", "--invisible", "--norestore", "--nolockcheck", "--nodefault", "--nologo"])
        .args(["--convert-to", "pdf", "--outdir"])
        .arg(&work)
        .arg(input);
    let outcome = run_with_timeout(cmd, CONVERT_TIMEOUT);
    // LibreOffice may exit 0 without output (password-protected, corrupt file).
    let produced = fs::read_dir(&work)
        .ok()
        .and_then(|rd| rd.flatten().map(|e| e.path()).find(|p| crate::tools::ext_lower(p) == "pdf"));
    let result = match (outcome, produced) {
        (Ok(_), Some(pdf)) if file_len(&pdf) > 0 => commit(&pdf, &unique_path(&dir, &stem, "pdf")).map_err(|e| e.to_string()),
        (Err(e), _) => Err(e),
        (Ok((_, msg)), _) => Err(if msg.is_empty() {
            "LibreOffice không mở được file (có mật khẩu hoặc file hỏng?)".to_string()
        } else {
            format!("LibreOffice không chuyển được: {msg}")
        }),
    };
    let _ = fs::remove_dir_all(&work);
    result
}

/// PowerShell automation script. Paths come from ASOKA_IN / ASOKA_OUT only.
const MS_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$in = $env:ASOKA_IN; $out = $env:ASOKA_OUT; $kind = $env:ASOKA_KIND
if ($kind -eq 'word') {
  $a = New-Object -ComObject Word.Application; $a.Visible = $false; $a.DisplayAlerts = 0
  try { $d = $a.Documents.Open($in, $false, $true); $d.ExportAsFixedFormat($out, 17); $d.Close($false) } finally { $a.Quit() }
} elseif ($kind -eq 'excel') {
  $a = New-Object -ComObject Excel.Application; $a.Visible = $false; $a.DisplayAlerts = $false
  try { $w = $a.Workbooks.Open($in, 0, $true); $w.ExportAsFixedFormat(0, $out); $w.Close($false) } finally { $a.Quit() }
} elseif ($kind -eq 'powerpoint') {
  $a = New-Object -ComObject PowerPoint.Application
  try { $p = $a.Presentations.Open($in, -1, 0, 0); $p.SaveAs($out, 32); $p.Close() } finally { $a.Quit() }
} else { exit 3 }
"#;

fn convert_ms(apps: &[String], input: &Path) -> Result<PathBuf, String> {
    let e = crate::tools::ext_lower(input);
    let kind = if DOC_EXTS.contains(&e.as_str()) {
        "word"
    } else if SHEET_EXTS.contains(&e.as_str()) {
        "excel"
    } else {
        "powerpoint"
    };
    if !apps.iter().any(|a| a == kind) {
        return Err(format!("Máy chưa có {} — hãy cài LibreOffice (miễn phí)", match kind {
            "word" => "Microsoft Word",
            "excel" => "Microsoft Excel",
            _ => "Microsoft PowerPoint",
        }));
    }
    let dir = parent_of(input);
    let wanted = unique_path(&dir, &stem_of(input), "pdf");
    // Office insists on a .pdf extension, so the temp keeps one.
    let tmp = dir.join(format!(".{}.asoka-part.pdf", stem_of(input)));
    let _ = fs::remove_file(&tmp);
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", MS_SCRIPT])
        .env("ASOKA_IN", input)
        .env("ASOKA_OUT", &tmp)
        .env("ASOKA_KIND", kind);
    let r = run_with_timeout(cmd, CONVERT_TIMEOUT);
    match r {
        Ok(_) if file_len(&tmp) > 0 => commit(&tmp, &wanted).map_err(|e| e.to_string()),
        Ok((_, msg)) => {
            let _ = fs::remove_file(&tmp);
            Err(format!("Office không chuyển được file{}", if msg.is_empty() { String::new() } else { format!(": {msg}") }))
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

// ---------------------------------------------------------------------------
// PDF compression
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Default)]
pub struct CompressResult {
    #[serde(flatten)]
    pub result: ToolResult,
    /// "ghostscript" or "basic".
    pub method: String,
}

/// Compress each PDF into "<name> (nho).pdf". `level`: "strong" (72 dpi
/// images), "medium" (150 dpi), "light" (300 dpi). Without Ghostscript a basic
/// lossless pass is used (smaller gains). Kept only when actually smaller.
pub fn compress_pdfs(gs: Option<&Path>, inputs: &[PathBuf], level: &str, on_progress: Progress) -> CompressResult {
    let mut res = ToolResult::default();
    let preset = match level {
        "strong" => "/screen",
        "light" => "/printer",
        _ => "/ebook",
    };
    let total = inputs.len();
    for (i, input) in inputs.iter().enumerate() {
        on_progress(i, total);
        let before = file_len(input);
        let wanted = unique_path(&parent_of(input), &format!("{} (nho)", stem_of(input)), "pdf");
        let tmp = temp_for(&wanted);
        let _ = fs::remove_file(&tmp);
        let made = match gs {
            Some(gs) => compress_gs(gs, input, &tmp, preset),
            None => compress_basic(input, &tmp),
        };
        let skip = |res: &mut ToolResult, why: String| {
            res.skipped.push(Skipped { path: input.to_string_lossy().to_string(), reason: why });
        };
        match made {
            Ok(()) => {
                let after = file_len(&tmp);
                if after == 0 || after >= before {
                    let _ = fs::remove_file(&tmp);
                    skip(&mut res, "Đã gọn sẵn — bản nén không nhỏ hơn".into());
                    continue;
                }
                match commit(&tmp, &wanted) {
                    Ok(out) => {
                        res.bytes_in += before;
                        res.bytes_out += after;
                        res.count += 1;
                        res.outputs.push(out.to_string_lossy().to_string());
                    }
                    Err(e) => {
                        let _ = fs::remove_file(&tmp);
                        skip(&mut res, e.to_string());
                    }
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                skip(&mut res, e);
            }
        }
    }
    on_progress(total, total);
    CompressResult { result: res, method: if gs.is_some() { "ghostscript" } else { "basic" }.into() }
}

fn compress_gs(gs: &Path, input: &Path, out: &Path, preset: &str) -> Result<(), String> {
    let mut cmd = Command::new(gs);
    cmd.args([
        "-sDEVICE=pdfwrite",
        "-dCompatibilityLevel=1.5",
        &format!("-dPDFSETTINGS={preset}"),
        "-dDetectDuplicateImages=true",
        "-dNOPAUSE",
        "-dBATCH",
        "-dQUIET",
        "-dSAFER",
    ])
    .arg(format!("-sOutputFile={}", out.to_string_lossy()))
    .arg(input);
    match run_with_timeout(cmd, CONVERT_TIMEOUT)? {
        (true, _) => Ok(()),
        (false, msg) => Err(if msg.to_lowercase().contains("password") {
            "PDF có mật khẩu — chưa hỗ trợ".to_string()
        } else {
            format!("Ghostscript không nén được: {msg}")
        }),
    }
}

/// Lossless fallback: compress uncompressed streams and drop unused objects.
fn compress_basic(input: &Path, out: &Path) -> Result<(), String> {
    let mut doc = lopdf::Document::load(input).map_err(|e| format!("Không đọc được PDF: {e}"))?;
    if doc.is_encrypted() {
        return Err("PDF có mật khẩu — chưa hỗ trợ".into());
    }
    doc.prune_objects();
    doc.delete_zero_length_streams();
    doc.compress();
    doc.save(out).map(|_| ()).map_err(|e| format!("Không ghi được PDF: {e}"))
}

// ---------------------------------------------------------------------------
// Tests (the LibreOffice/Ghostscript ones skip when the program is missing)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "asoka-office-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn noprog() -> impl Fn(usize, usize) + Sync {
        |_, _| {}
    }

    /// Minimal valid .docx (one paragraph) built by hand.
    fn write_docx(p: &Path, text: &str) {
        let mut z = zip::ZipWriter::new(fs::File::create(p).unwrap());
        let o = zip::write::FileOptions::default();
        z.start_file("[Content_Types].xml", o).unwrap();
        z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#).unwrap();
        z.start_file("_rels/.rels", o).unwrap();
        z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#).unwrap();
        z.start_file("word/document.xml", o).unwrap();
        z.write_all(format!(r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#).as_bytes()).unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn file_url_escapes_spaces_and_unicode() {
        assert_eq!(file_url(Path::new("/tmp/a b")), "file:///tmp/a%20b");
        assert_eq!(file_url(Path::new("/t/ả")), "file:///t/%E1%BA%A3");
        assert_eq!(file_url(Path::new(r"C:\Users\x")), "file:///C:/Users/x");
    }

    #[test]
    fn timeout_kills_hung_process() {
        let mut cmd = Command::new("sleep");
        cmd.arg("5");
        let t = Instant::now();
        let r = run_with_timeout(cmd, Duration::from_millis(300));
        assert!(r.is_err());
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn office_extensions() {
        assert!(is_office_file(Path::new("a.DOCX")) && is_office_file(Path::new("b.xls")) && is_office_file(Path::new("c.pptx")));
        assert!(!is_office_file(Path::new("d.pdf")));
    }

    #[test]
    fn libreoffice_converts_docx_and_csv_and_skips_bad_files() {
        let soffice = match find_soffice() {
            Some(p) => p,
            None => {
                eprintln!("LibreOffice not installed — skipping");
                return;
            }
        };
        let d = tmpdir("lo");
        write_docx(&d.join("Thư mời họp.docx"), "Xin chào — kiểm tra chuyển đổi PDF");
        fs::write(d.join("bang.csv"), "Ten,So\nA,1\nB,2\n").unwrap();
        fs::write(d.join("hong.docx"), b"not a docx").unwrap();
        fs::write(d.join("anh.png"), b"x").unwrap();
        fs::write(d.join("bang.pdf"), b"existing").unwrap();
        let conv = Converter::LibreOffice { soffice, profile: d.join(".lo-profile") };
        let inputs = vec![d.join("Thư mời họp.docx"), d.join("bang.csv"), d.join("hong.docx"), d.join("anh.png")];
        let r = convert_to_pdf(&conv, &inputs, &noprog());
        assert_eq!(r.count, 2, "{:?}", r.skipped);
        assert_eq!(r.skipped.len(), 2);
        assert!(d.join("Thư mời họp.pdf").exists());
        assert!(d.join("bang (2).pdf").exists());
        assert_eq!(fs::read(d.join("bang.pdf")).unwrap(), b"existing");
        let doc = lopdf::Document::load(d.join("Thư mời họp.pdf")).unwrap();
        assert_eq!(doc.get_pages().len(), 1);
        assert!(fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains(".part")));
        fs::remove_dir_all(&d).unwrap();
    }

    /// A PDF with one big uncompressed noisy RGB image (so compression has room).
    fn write_heavy_pdf(p: &Path) {
        use lopdf::{dictionary, Document, Object, Stream};
        let (w, h) = (1200i64, 900i64);
        let mut px = Vec::with_capacity((w * h * 3) as usize);
        let mut seed: u32 = 7;
        for y in 0..h {
            for x in 0..w {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                let n = (seed >> 24) as i64 % 24;
                px.push(((x * 255 / w) + n).min(255) as u8);
                px.push(((y * 255 / h) + n).min(255) as u8);
                px.push((128 + n) as u8);
            }
        }
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut img = Stream::new(dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>w,"Height"=>h,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8}, px);
        img.allows_compression = false;
        let img_id = doc.add_object(img);
        let content = Stream::new(dictionary! {}, b"q 595 0 0 446 0 200 cm /Im0 Do Q".to_vec());
        let cid = doc.add_object(content);
        let page = doc.add_object(dictionary! {"Type"=>"Page","Parent"=>pages_id,"MediaBox"=>vec![0.into(),0.into(),595.into(),842.into()],"Contents"=>cid,"Resources"=>dictionary!{"XObject"=>dictionary!{"Im0"=>img_id}}});
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! {"Type"=>"Pages","Kids"=>vec![page.into()],"Count"=>1}));
        let cat = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages_id});
        doc.trailer.set("Root", cat);
        doc.save(p).unwrap();
    }

    #[test]
    fn basic_compression_shrinks_uncompressed_pdf() {
        let d = tmpdir("basic");
        write_heavy_pdf(&d.join("scan.pdf"));
        let before = file_len(&d.join("scan.pdf"));
        let r = compress_pdfs(None, &[d.join("scan.pdf")], "medium", &noprog());
        assert_eq!(r.method, "basic");
        assert_eq!(r.result.count, 1, "{:?}", r.result.skipped);
        let out = PathBuf::from(&r.result.outputs[0]);
        assert!(out.ends_with("scan (nho).pdf"));
        assert!(file_len(&out) < before);
        assert_eq!(file_len(&d.join("scan.pdf")), before);
        assert_eq!(lopdf::Document::load(&out).unwrap().get_pages().len(), 1);
        // Already compact → skipped, nothing written.
        let again = compress_pdfs(None, &[out.clone()], "medium", &noprog());
        assert_eq!(again.result.count, 0);
        assert_eq!(again.result.skipped.len(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ghostscript_compression_levels() {
        let gs = match find_gs() {
            Some(p) => p,
            None => {
                eprintln!("Ghostscript not installed — skipping");
                return;
            }
        };
        let d = tmpdir("gs");
        write_heavy_pdf(&d.join("scan.pdf"));
        let before = file_len(&d.join("scan.pdf"));
        let strong = compress_pdfs(Some(&gs), &[d.join("scan.pdf")], "strong", &noprog());
        assert_eq!(strong.method, "ghostscript");
        assert_eq!(strong.result.count, 1, "{:?}", strong.result.skipped);
        let s = file_len(Path::new(&strong.result.outputs[0]));
        let light = compress_pdfs(Some(&gs), &[d.join("scan.pdf")], "light", &noprog());
        let l = file_len(Path::new(&light.result.outputs[0]));
        assert!(s < l && l < before, "strong {s} light {l} before {before}");
        fs::write(d.join("bad.pdf"), b"%PDF-1.4 broken").unwrap();
        let bad = compress_pdfs(Some(&gs), &[d.join("bad.pdf")], "medium", &noprog());
        assert_eq!(bad.result.count, 0);
        assert!(fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains(".part")));
        fs::remove_dir_all(&d).unwrap();
    }
}
