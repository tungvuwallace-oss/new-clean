//! C3 — Media Enrichment gate.
//!
//! Contract: `enrich(media_file) -> text blocks`. This is the single seam where
//! images (and later audio/video) are turned into indexable, grounded text.
//!
//! Adding a new engine (PaddleOCR as a local Python sidecar, or a server-side
//! provider like Surya/Marker for high-quality layout→Markdown) means adding
//! ONE `MediaEnricher` implementation here and selecting it — nothing in the
//! extraction, chunking, indexing, search, or UI layers needs to change.
//!
//! Phase 1 ships exactly one implementation: `TesseractOcr` (light, offline,
//! packages cleanly into the .dmg). Heavier/better engines are intentionally
//! left as plug-in points per the "light on device, heavy on server" design.

use crate::extract::TextBlock;

/// A provider that converts a media file into grounded text blocks.
pub trait MediaEnricher: Send + Sync {
    /// Stable id used in settings (e.g. "tesseract", "paddle", "server").
    fn id(&self) -> &'static str;
    /// Human label for the UI.
    fn label(&self) -> &'static str;
    /// Whether this provider can run right now (binary/env present).
    fn available(&self) -> bool;
    /// Extract text from the media file. Empty result = no readable text
    /// (kept as a source but nothing to index). Err = actionable failure.
    fn enrich(&self, path: &str) -> Result<Vec<TextBlock>, String>;
}

/// Default local OCR: Tesseract CLI with Vietnamese + English.
pub struct TesseractOcr;

impl MediaEnricher for TesseractOcr {
    fn id(&self) -> &'static str {
        "tesseract"
    }
    fn label(&self) -> &'static str {
        "Tesseract OCR (vie+eng)"
    }
    fn available(&self) -> bool {
        crate::tool_command("tesseract")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    fn enrich(&self, path: &str) -> Result<Vec<TextBlock>, String> {
        // Prefer including Japanese (many scanned forms/certs are Japanese). If
        // the jpn pack isn't installed, Tesseract fails to load it — fall back to
        // vie+eng so OCR still runs.
        let run = |lang: &str| {
            crate::tool_command("tesseract")
                .arg(path)
                .arg("stdout")
                .arg("-l")
                .arg(lang)
                .output()
        };
        let mut output = run("vie+eng+jpn");
        if let Ok(o) = &output {
            let se = String::from_utf8_lossy(&o.stderr);
            if se.contains("Failed loading language") || se.contains("Error opening data file") {
                output = run("vie+eng"); // jpn pack not installed → degrade
            }
        }
        let out = match output {
            Ok(o) => o,
            Err(_) => {
                return Err(
                    "Chưa cài Tesseract OCR. Cài bằng: brew install tesseract tesseract-lang"
                        .to_string(),
                )
            }
        };
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("Failed loading language") || stderr.contains("Error opening data file")
        {
            return Err(
                "Thiếu gói ngôn ngữ cho Tesseract (vie/eng). Cài bằng: brew install tesseract-lang"
                    .to_string(),
            );
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let mut blocks = crate::extract::blocks_from_plaintext(trimmed);
        for b in &mut blocks {
            b.locator = format!("Ảnh · OCR (đoạn {})", b.index + 1);
        }
        Ok(blocks)
    }
}

// ---- Built-in OCR (Local AI step 2): nothing for the user to install -------
//
// macOS ships Apple Vision (Vietnamese on macOS 14+), Windows 10/11 ships
// Windows.Media.Ocr. Both are reached through the system script hosts
// (osascript / Windows PowerShell) so no extra native crates are needed.

const VISION_JS: &str = include_str!("ocr/vision.js");
const WIN_OCR_PS1: &str = include_str!("ocr/winocr.ps1");

#[derive(serde::Deserialize, Debug, Default)]
pub struct NativeOut {
    #[serde(default)]
    pub vi: bool,
    #[serde(default)]
    pub pages: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

pub fn native_supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Write the platform script once per app version into the temp folder.
fn native_script() -> Result<std::path::PathBuf, String> {
    let (name, body) = if cfg!(target_os = "windows") {
        ("bizztalk_ocr_v1.ps1", WIN_OCR_PS1)
    } else {
        ("bizztalk_ocr_v1.js", VISION_JS)
    };
    let p = std::env::temp_dir().join(name);
    if std::fs::read_to_string(&p).map(|c| c != body).unwrap_or(true) {
        std::fs::write(&p, body).map_err(|e| format!("Không chuẩn bị được OCR: {e}"))?;
    }
    Ok(p)
}

/// Parse the script's JSON output (last non-empty line; hosts may print noise first).
pub fn parse_native(stdout: &str) -> Result<NativeOut, String> {
    let line = stdout.lines().rev().map(str::trim).find(|l| l.starts_with('{')).unwrap_or("");
    let line = line.replace("\"pages\":null", "\"pages\":[]");
    serde_json::from_str(&line).map_err(|_| "OCR có sẵn của hệ điều hành không trả kết quả.".to_string())
}

/// Run the OS's own OCR on an image (`pdf = false`) or a scanned PDF.
pub fn native_run(path: &str, pdf: bool) -> Result<NativeOut, String> {
    if !native_supported() {
        return Err("Hệ điều hành này không có OCR dựng sẵn.".into());
    }
    let script = native_script()?;
    let mode = if pdf { "pdf" } else { "image" };
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script).arg(path).arg(mode);
        c
    } else {
        let mut c = crate::tool_command("osascript");
        c.args(["-l", "JavaScript"]).arg(&script).arg(path).arg(mode);
        c
    };
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().map_err(|e| format!("Không chạy được OCR của hệ điều hành: {e}"))?;
    let r = parse_native(&String::from_utf8_lossy(&out.stdout))?;
    if r.pages.iter().all(|p| p.trim().is_empty()) {
        if let Some(e) = &r.error {
            return Err(format!("OCR của hệ điều hành lỗi: {e}"));
        }
    }
    Ok(r)
}

/// Turn OCR'd pages into text blocks with page locators.
pub fn pages_to_blocks(pages: &[String], pdf: bool) -> Vec<TextBlock> {
    let mut blocks: Vec<TextBlock> = Vec::new();
    for (i, text) in pages.iter().enumerate() {
        let t = text.trim();
        if t.is_empty() {
            continue;
        }
        for mut b in crate::extract::blocks_from_plaintext(t) {
            b.index = blocks.len() as u32;
            if pdf {
                b.locator = format!("Trang {} · OCR", i + 1);
                b.page = Some((i + 1) as u32);
            } else {
                b.locator = format!("Ảnh · OCR (đoạn {})", b.index + 1);
            }
            blocks.push(b);
        }
    }
    blocks
}

/// The OS's own OCR (Vision / Windows.Media.Ocr).
pub struct NativeOcr;

impl MediaEnricher for NativeOcr {
    fn id(&self) -> &'static str {
        "native"
    }
    fn label(&self) -> &'static str {
        if cfg!(target_os = "windows") {
            "OCR có sẵn của Windows"
        } else {
            "OCR có sẵn của macOS (Vision)"
        }
    }
    fn available(&self) -> bool {
        native_supported()
    }
    fn enrich(&self, path: &str) -> Result<Vec<TextBlock>, String> {
        native_run(path, false).map(|r| pages_to_blocks(&r.pages, false))
    }
}

/// Default: the built-in OCR; Tesseract only when the built-in one can't read
/// Vietnamese (older macOS, Windows without the Vietnamese OCR pack) and
/// Tesseract happens to be installed, or when the built-in one fails.
pub struct AutoOcr;

impl MediaEnricher for AutoOcr {
    fn id(&self) -> &'static str {
        if native_supported() {
            "native"
        } else {
            "tesseract"
        }
    }
    fn label(&self) -> &'static str {
        if native_supported() {
            NativeOcr.label()
        } else {
            TesseractOcr.label()
        }
    }
    fn available(&self) -> bool {
        native_supported() || TesseractOcr.available()
    }
    fn enrich(&self, path: &str) -> Result<Vec<TextBlock>, String> {
        if native_supported() {
            match native_run(path, false) {
                Ok(r) if r.vi || !TesseractOcr.available() => return Ok(pages_to_blocks(&r.pages, false)),
                Ok(_) => {}
                Err(e) if !TesseractOcr.available() => return Err(e),
                Err(_) => {}
            }
        }
        TesseractOcr.enrich(path)
    }
}

// Future plug-in points (kept as documentation of the seam):
//   pub struct PaddleOcr;   // local Python sidecar — better VN + tables
//   pub struct ServerEnricher; // Surya/Marker on server — layout → Markdown

// ---- C3 for audio/video (T8): transcription plug-in point --------------
//
// Phase 1 leaves this EMPTY on purpose: audio/video are stored & managed like
// files, but no heavy content-understanding step runs on-device automatically.
// Later a local Whisper sidecar or a server provider plugs in here with the
// same contract — nothing else changes.

/// A provider that transcribes audio/video into grounded text blocks.
pub trait MediaTranscriber: Send + Sync {
    fn id(&self) -> &'static str;
    fn available(&self) -> bool;
    fn transcribe(&self, path: &str) -> Result<Vec<TextBlock>, String>;
}

/// Active transcriber. Phase 1 = None (the C3 audio/video point exists but is
/// intentionally empty). Return `Some(Box::new(...))` here to wire one in.
pub fn av_transcriber() -> Option<Box<dyn MediaTranscriber>> {
    None
}

/// Whether audio/video content processing (transcription) is available.
pub fn av_available() -> bool {
    av_transcriber().is_some()
}

/// The active enricher for image media. Phase 1 = Tesseract; later this can be
/// chosen from settings without touching callers.
pub fn image_enricher() -> Box<dyn MediaEnricher> {
    Box::new(AutoOcr)
}

/// (id, label, available) — for surfacing OCR status in the UI/settings.
pub fn status() -> (String, String, bool) {
    let e = image_enricher();
    (e.id().to_string(), e.label().to_string(), e.available())
}

/// OCR a scanned PDF (no text layer) by rasterizing its pages to images
/// (poppler `pdftoppm`) and running the image enricher on each. Capped to the
/// first pages to bound time. Requires poppler + tesseract.
pub fn pdf_ocr(path: &str) -> Result<Vec<TextBlock>, String> {
    // Built-in OCR renders the PDF itself (PDFKit / Windows.Data.Pdf): no poppler needed.
    if native_supported() {
        let tess = || TesseractOcr.available() && crate::tool_command("pdftoppm").arg("-v").output().is_ok();
        match native_run(path, true) {
            Ok(r) if r.vi || !tess() => {
                let blocks = pages_to_blocks(&r.pages, true);
                if blocks.is_empty() {
                    return Err("PDF scan nhưng OCR không đọc được chữ (ảnh mờ/nghiêng?).".to_string());
                }
                return Ok(blocks);
            }
            Ok(_) => {}
            Err(e) if !tess() => return Err(e),
            Err(_) => {}
        }
    }
    const MAX_PAGES: u32 = 20;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("pdl_ocr_{}_{}", std::process::id(), nanos));
    if std::fs::create_dir_all(&dir).is_err() {
        return Err("Không tạo được thư mục tạm để OCR.".to_string());
    }
    let prefix = dir.join("page");
    let run = crate::tool_command("pdftoppm")
        .arg("-png")
        .arg("-r")
        .arg("150")
        .arg("-l")
        .arg(MAX_PAGES.to_string())
        .arg(path)
        .arg(&prefix)
        .output();
    let ok = match run {
        Ok(o) => o.status.success(),
        Err(_) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(
                "PDF scan — cần công cụ tách trang. Cài: brew install poppler tesseract tesseract-lang"
                    .to_string(),
            );
        }
    };
    if !ok {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("Không tách được trang PDF (pdftoppm lỗi).".to_string());
    }
    // Collect + sort the page PNGs.
    let mut pages: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
                .collect()
        })
        .unwrap_or_default();
    pages.sort();

    let ocr = TesseractOcr;
    let mut blocks: Vec<TextBlock> = Vec::new();
    for (i, pg) in pages.iter().enumerate() {
        match ocr.enrich(&pg.to_string_lossy()) {
            Ok(mut bs) => {
                for b in &mut bs {
                    b.index = blocks.len() as u32 + b.index;
                    b.locator = format!("Trang {} · OCR", i + 1);
                    b.page = Some((i + 1) as u32);
                }
                blocks.extend(bs);
            }
            Err(e) => {
                // Tesseract missing/lang error: report it (cleanup first).
                if e.contains("Tesseract") {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err(e);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    if blocks.is_empty() {
        return Err("PDF scan nhưng OCR không đọc được chữ (ảnh mờ/nghiêng?).".to_string());
    }
    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_output_and_blocks() {
        let out = "warning: something\n{\"vi\":true,\"pages\":[\"CỘNG HOÀ XÃ HỘI\\n\\nĐiều 1. Phạm vi\",\"\",\"Trang ba\"],\"error\":null}\n";
        let r = parse_native(out).unwrap();
        assert!(r.vi);
        assert_eq!(r.pages.len(), 3);
        let b = pages_to_blocks(&r.pages, true);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0].page, Some(1));
        assert_eq!(b[2].locator, "Trang 3 · OCR");
        assert_eq!(b.iter().map(|x| x.index).collect::<Vec<_>>(), vec![0, 1, 2]);
        let img = pages_to_blocks(&["Hoá đơn".to_string()], false);
        assert_eq!(img[0].locator, "Ảnh · OCR (đoạn 1)");
        assert!(parse_native("garbage").is_err());
        // PowerShell turns an empty list into null.
        let r = parse_native(r#"{"vi":false,"pages":null,"error":"noengine"}"#).unwrap();
        assert!(r.pages.is_empty() && r.error.as_deref() == Some("noengine"));
        // Scripts are embedded and look like the right language.
        assert!(VISION_JS.contains("VNRecognizeTextRequest") && WIN_OCR_PS1.contains("Windows.Media.Ocr"));
    }
}
