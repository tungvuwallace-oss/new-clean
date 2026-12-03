use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// A normalized unit of extracted text with a position reference (locator)
/// so results can be cited back to the source (grounded).
#[derive(Serialize, Clone)]
pub struct TextBlock {
    pub index: u32,
    pub text: String,
    pub locator: String,   // "Trang 2", "Đoạn 5", "Dòng 12", "Quy3 · Hàng 3"
    pub page: Option<u32>, // page number when meaningful (PDF)
}

/// Full extraction result for one file.
#[derive(Serialize)]
pub struct Extraction {
    pub path: String,
    pub ext: String,
    pub blocks: Vec<TextBlock>,
    pub char_count: usize,
    pub ok: bool,
    pub error: Option<String>,
}

fn ext_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Extract normalized text blocks from a supported file. Never panics:
/// unreadable/corrupt files come back as ok=false with an error message.
pub fn extract_text(path: &str) -> Extraction {
    extract_text_impl(path, true)
}

/// Fast extraction for the background worker: NO OCR. Images and scanned PDFs
/// (which need slow Tesseract/rasterization) are refused here so one heavy file
/// can't stall the whole background queue. They stay indexable via sessions.
pub fn extract_text_fast(path: &str) -> Extraction {
    extract_text_impl(path, false)
}

fn extract_text_impl(path: &str, allow_ocr: bool) -> Extraction {
    let ext = ext_of(path);
    let result = match ext.as_str() {
        "txt" | "md" | "markdown" => extract_plain(path),
        "csv" => extract_csv(path),
        "pdf" => extract_pdf(path, allow_ocr),
        "docx" => extract_docx(path),
        "xlsx" | "xls" => extract_xlsx(path),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" => {
            if allow_ocr {
                crate::enrich::image_enricher().enrich(path)
            } else {
                Err("Ảnh cần OCR — bỏ qua ở chế độ nhanh".to_string())
            }
        }
        other => Err(format!("Định dạng .{} chưa hỗ trợ trích xuất", other)),
    };

    match result {
        Ok(blocks) => {
            let char_count = blocks.iter().map(|b| b.text.chars().count()).sum();
            Extraction { path: path.to_string(), ext, blocks, char_count, ok: true, error: None }
        }
        Err(e) => Extraction {
            path: path.to_string(),
            ext,
            blocks: Vec::new(),
            char_count: 0,
            ok: false,
            error: Some(e),
        },
    }
}

/// Map a Word paragraph style id to a Markdown heading prefix ("" = not a heading).
fn md_heading_prefix(style: &str) -> &'static str {
    let s = style.to_lowercase().replace(' ', "");
    if s == "title" || s == "heading1" {
        "# "
    } else if s == "heading2" {
        "## "
    } else if s.starts_with("heading") {
        "### "
    } else {
        ""
    }
}

/// Normalize common bullet glyphs at line starts to Markdown "- ", so lists come
/// out consistent regardless of source formatting. Conservative: only rewrites
/// lines that clearly begin with a bullet glyph.
fn normalize_bullets(text: &str) -> String {
    text.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            let indent_len = line.len() - trimmed.len();
            for b in ["• ", "· ", "‣ ", "◦ ", "▪ ", "●  ", "● ", "* ", "– ", "— "] {
                if let Some(rest) = trimmed.strip_prefix(b) {
                    return format!("{}- {}", &line[..indent_len], rest);
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Group consecutive non-empty lines into paragraph blocks, keeping the
/// starting line number as the locator.
pub(crate) fn blocks_from_plaintext(content: &str) -> Vec<TextBlock> {
    let mut blocks = Vec::new();
    let mut cur = String::new();
    let mut start_line = 0u32;
    let mut idx = 0u32;

    let flush = |blocks: &mut Vec<TextBlock>, cur: &mut String, start: u32, idx: &mut u32| {
        let t = cur.trim();
        if !t.is_empty() {
            blocks.push(TextBlock {
                index: *idx,
                text: t.to_string(),
                locator: format!("Dòng {}", start),
                page: None,
            });
            *idx += 1;
        }
        cur.clear();
    };

    for (i, line) in content.lines().enumerate() {
        let lineno = (i + 1) as u32;
        if line.trim().is_empty() {
            flush(&mut blocks, &mut cur, start_line, &mut idx);
            start_line = 0;
        } else {
            if cur.is_empty() {
                start_line = lineno;
            } else {
                cur.push('\n');
            }
            cur.push_str(line);
        }
    }
    flush(&mut blocks, &mut cur, start_line, &mut idx);
    blocks
}

fn extract_plain(path: &str) -> Result<Vec<TextBlock>, String> {
    let mut s = String::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .read_to_string(&mut s)
        .map_err(|e| format!("Không đọc được văn bản (UTF-8?): {}", e))?;
    // Markdown files are already Markdown; only .txt gets bullet normalization.
    let ext = ext_of(path);
    if ext == "md" || ext == "markdown" {
        Ok(blocks_from_plaintext(&s))
    } else {
        Ok(blocks_from_plaintext(&normalize_bullets(&s)))
    }
}

fn extract_csv(path: &str) -> Result<Vec<TextBlock>, String> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_path(path)
        .map_err(|e| e.to_string())?;
    let mut blocks = Vec::new();
    let mut n = 0u32;
    for result in rdr.records() {
        let rec = result.map_err(|e| e.to_string())?;
        n += 1;
        let fields: Vec<String> = rec
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if fields.is_empty() {
            continue;
        }
        blocks.push(TextBlock {
            index: (blocks.len()) as u32,
            text: format!("| {} |", fields.join(" | ")),
            locator: format!("Hàng {}", n),
            page: None,
        });
    }
    Ok(blocks)
}

fn extract_pdf(path: &str, allow_ocr: bool) -> Result<Vec<TextBlock>, String> {
    // pdf-extract can PANIC on some PDFs (unusual color spaces, or non-UTF-8
    // CMaps like Japanese/Shift-JIS fonts). Run it on a separate thread so a
    // panic is contained (join returns Err) instead of crashing the app. On
    // panic OR error, we fall back to OCR rather than silently dropping the file.
    let owned = path.to_string();
    let handle = std::thread::spawn(move || {
        pdf_extract::extract_text_by_pages(&owned).map_err(|e| e.to_string())
    });
    let pages = match handle.join() {
        Ok(Ok(pages)) => pages,
        // pdf-extract failed or panicked → try OCR (rasterize + read text). This
        // rescues PDFs with fonts pdf-extract can't decode (e.g. Japanese CMaps).
        Ok(Err(_)) | Err(_) => {
            if allow_ocr {
                return crate::enrich::pdf_ocr(path);
            }
            return Err("PDF cần OCR — bỏ qua ở chế độ nhanh".to_string());
        }
    };
    let mut blocks = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        let t = page.trim();
        if t.is_empty() {
            continue; // scanned/imaged page with no text layer
        }
        blocks.push(TextBlock {
            index: blocks.len() as u32,
            text: normalize_bullets(t),
            locator: format!("Trang {}", i + 1),
            page: Some((i + 1) as u32),
        });
    }
    // Scanned PDF (no text layer at all) → OCR its pages via the C3 gate.
    if blocks.is_empty() {
        if allow_ocr {
            return crate::enrich::pdf_ocr(path);
        }
        return Err("PDF scan cần OCR — bỏ qua ở chế độ nhanh".to_string());
    }
    Ok(blocks)
}

fn extract_docx(path: &str) -> Result<Vec<TextBlock>, String> {
    use quick_xml::events::Event;
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|_| "Không tìm thấy word/document.xml (DOCX hỏng?)".to_string())?
        .read_to_string(&mut xml)
        .map_err(|e| e.to_string())?;

    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut buf = Vec::new();
    let mut blocks = Vec::new();
    let mut cur = String::new();
    let mut in_text = false;
    let mut para_no = 0u32;
    let mut para_style = String::new(); // from <w:pStyle w:val="...">
    let mut is_list = false; // saw <w:numPr> in this paragraph

    // Read the w:val attribute off a <w:pStyle .../> element.
    let read_val = |e: &quick_xml::events::BytesStart| -> String {
        for attr in e.attributes().flatten() {
            if attr.key.as_ref() == b"w:val" {
                return String::from_utf8_lossy(&attr.value).to_string();
            }
        }
        String::new()
    };

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"w:p" => {
                    cur.clear();
                    para_style.clear();
                    is_list = false;
                }
                b"w:pStyle" => para_style = read_val(&e),
                b"w:numPr" => is_list = true,
                b"w:t" => in_text = true,
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if in_text {
                    cur.push_str(&e.unescape().unwrap_or_default());
                }
            }
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:pStyle" => para_style = read_val(&e),
                b"w:numPr" => is_list = true,
                b"w:tab" => cur.push('\t'),
                b"w:br" | b"w:cr" => cur.push('\n'),
                _ => {}
            },
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:t" => in_text = false,
                b"w:p" => {
                    para_no += 1;
                    let t = cur.trim();
                    if !t.is_empty() {
                        let prefix = md_heading_prefix(&para_style);
                        let md = if !prefix.is_empty() {
                            format!("{}{}", prefix, t)
                        } else if is_list {
                            format!("- {}", t)
                        } else {
                            t.to_string()
                        };
                        blocks.push(TextBlock {
                            index: blocks.len() as u32,
                            text: md,
                            locator: format!("Đoạn {}", para_no),
                            page: None,
                        });
                    }
                    cur.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("Lỗi đọc XML: {}", e)),
            _ => {}
        }
        buf.clear();
    }
    Ok(blocks)
}

fn extract_xlsx(path: &str) -> Result<Vec<TextBlock>, String> {
    use calamine::{open_workbook_auto, Reader};
    let mut wb = open_workbook_auto(path).map_err(|e| e.to_string())?;
    let mut blocks = Vec::new();
    let sheet_names = wb.sheet_names().to_owned();
    for sheet in sheet_names {
        if let Some(Ok(range)) = wb.worksheet_range(&sheet) {
            for (r, row) in range.rows().enumerate() {
                let cells: Vec<String> = row
                    .iter()
                    .map(|c| c.to_string())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if cells.is_empty() {
                    continue;
                }
                blocks.push(TextBlock {
                    index: blocks.len() as u32,
                    text: format!("| {} |", cells.join(" | ")),
                    locator: format!("{} · Hàng {}", sheet, r + 1),
                    page: None,
                });
            }
        }
    }
    Ok(blocks)
}
