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

/// How to install Tesseract with Vietnamese on this OS (shown in errors).
pub fn ocr_install_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cài bằng Terminal: brew install tesseract tesseract-lang"
    } else if cfg!(windows) {
        "Cài “Tesseract OCR for Windows” (bản UB Mannheim, github.com/UB-Mannheim/tesseract/wiki); khi cài, ở mục Additional language data hãy tick Vietnamese. Cài xong mở lại BIZZTALK."
    } else {
        "Cài bằng: sudo apt install tesseract-ocr tesseract-ocr-vie"
    }
}

/// How to install the PDF page splitter (poppler `pdftoppm`) on this OS.
pub fn pdf_tools_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cài bằng Terminal: brew install poppler"
    } else if cfg!(windows) {
        "Tải Poppler for Windows (github.com/oschwartz10612/poppler-windows), giải nén rồi thêm thư mục Library\\bin vào PATH."
    } else {
        "Cài bằng: sudo apt install poppler-utils"
    }
}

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
                return Err(format!("Chưa cài Tesseract OCR. {}", ocr_install_hint()))
            }
        };
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("Failed loading language") || stderr.contains("Error opening data file")
        {
            return Err(format!("Thiếu gói ngôn ngữ cho Tesseract (vie/eng). {}", ocr_install_hint()));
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
    Box::new(TesseractOcr)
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
    pdf_ocr_pages(path, 20)
}

/// Like `pdf_ocr`, reading at most the first `max_pages` pages (quick scans).
pub fn pdf_ocr_pages(path: &str, max_pages: u32) -> Result<Vec<TextBlock>, String> {
    let max_pages = max_pages.max(1);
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
        .arg(max_pages.to_string())
        .arg(path)
        .arg(&prefix)
        .output();
    let ok = match run {
        Ok(o) => o.status.success(),
        Err(_) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("PDF scan — cần công cụ tách trang (poppler). {}", pdf_tools_hint()));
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
