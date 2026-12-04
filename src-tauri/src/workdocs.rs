//! Local AI step 3: work-document helpers (Lite + Full).
//!
//! The code does the structure, the model does the language:
//! - `diff_versions`: clause-level comparison of two versions of a document
//!   (contracts, regulations) — exact, no AI; the model only explains it.
//! - `write_docx`: turns the model's draft (light Markdown) into a Word file
//!   laid out the Vietnamese administrative way (Nghị định 30/2020: Times New
//!   Roman 13, A4, margins 20/20/30/15 mm, centred Quốc hiệu – Tiêu ngữ).
//! - `write_table_xlsx`: a table to Excel with Vietnamese numbers
//!   ("8.000.000 đồng", "1.234,5") stored as real numbers.

use crate::invoice::{col, xml_esc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Vietnamese numbers
// ---------------------------------------------------------------------------

/// Parse an amount written the Vietnamese way. Returns None for anything that
/// must stay text: dates, phone / ID / tax numbers (leading 0), codes, mixed words.
pub fn parse_vn_number(raw: &str) -> Option<f64> {
    let mut s = raw.trim().to_lowercase();
    for unit in ["vnđ", "vnd", "đồng", "đ", "usd", "$", "%"] {
        if let Some(x) = s.strip_suffix(unit) {
            s = x.trim().to_string();
        }
    }
    let s = s.trim_start_matches('+');
    let (neg, s) = match s.strip_prefix('-') {
        Some(x) => (true, x.trim()),
        None => (false, s),
    };
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') || !s.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    // 0901234567, 012345678912 (CCCD), 0101234567 (MST): identifiers, not numbers.
    if digits.len() >= 4 && s.starts_with('0') && !s.starts_with("0,") && !s.starts_with("0.") {
        return None;
    }
    let dots = s.matches('.').count();
    let commas = s.matches(',').count();
    let grouped = |sep: char| {
        let parts: Vec<&str> = s.split(sep).collect();
        parts.len() > 1 && parts[0].len() <= 3 && parts[1..].iter().all(|p| p.len() == 3)
    };
    let v: f64 = if dots > 0 && commas > 0 {
        // Whichever comes last is the decimal mark: 1.234,5 (VN) or 1,234.5 (EN).
        if s.rfind(',') > s.rfind('.') {
            s.replace('.', "").replace(',', ".").parse().ok()?
        } else {
            s.replace(',', "").parse().ok()?
        }
    } else if dots > 0 {
        if grouped('.') { s.replace('.', "").parse().ok()? } else if dots == 1 { s.parse().ok()? } else { return None }
    } else if commas > 0 {
        if commas > 1 && grouped(',') { s.replace(',', "").parse().ok()? } else if commas == 1 { s.replace(',', ".").parse().ok()? } else { return None }
    } else {
        s.parse().ok()?
    };
    Some(if neg { -v } else { v })
}

// ---------------------------------------------------------------------------
// Excel
// ---------------------------------------------------------------------------

/// One-sheet workbook: first row is the header (bold, frozen, filter);
/// Vietnamese amounts become numbers shown as 8.000.000 in a Vietnamese Excel.
pub fn write_table_xlsx(path: &Path, sheet_name: &str, rows: &[Vec<String>]) -> Result<PathBuf, String> {
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0).max(1);
    let mut widths = vec![8usize; ncols];
    for r in rows {
        for (i, c) in r.iter().enumerate() {
            widths[i] = widths[i].max(c.chars().count().min(60) + 2);
        }
    }
    let mut sheet = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>"#);
    for (i, w) in widths.iter().enumerate() {
        sheet.push_str(&format!("<col min=\"{n}\" max=\"{n}\" width=\"{w}\" customWidth=\"1\"/>", n = i + 1));
    }
    sheet.push_str("</cols><sheetData>");
    for (ri, r) in rows.iter().enumerate() {
        let rn = ri + 1;
        sheet.push_str(&format!("<row r=\"{rn}\">"));
        for ci in 0..ncols {
            let a = format!("{}{rn}", col(ci));
            let v = r.get(ci).map(String::as_str).unwrap_or("");
            match (ri > 0).then(|| parse_vn_number(v)).flatten() {
                Some(n) => {
                    let style = if n.fract() == 0.0 { 2 } else { 3 };
                    sheet.push_str(&format!("<c r=\"{a}\" s=\"{style}\"><v>{n}</v></c>"));
                }
                None => sheet.push_str(&format!(
                    "<c r=\"{a}\" t=\"inlineStr\" s=\"{}\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                    if ri == 0 { 1 } else { 0 },
                    xml_esc(v)
                )),
            }
        }
        sheet.push_str("</row>");
    }
    let last = rows.len().max(1);
    sheet.push_str(&format!("</sheetData><autoFilter ref=\"A1:{}{last}\"/></worksheet>", col(ncols - 1)));
    let name: String = sheet_name.chars().filter(|c| !"[]:*?/\\'".contains(*c)).take(31).collect();
    let name = if name.trim().is_empty() { "Bang".to_string() } else { name };
    let styles = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="2"><numFmt numFmtId="164" formatCode="#,##0"/><numFmt numFmtId="165" formatCode="#,##0.##"/></numFmts><fonts count="2"><font><sz val="12"/><name val="Times New Roman"/></font><font><b/><sz val="12"/><name val="Times New Roman"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFE8EEFB"/></patternFill></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="4"><xf/><xf fontId="1" fillId="2" applyFont="1" applyFill="1"/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="165" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"##;
    let parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into()),
        ("xl/workbook.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{}" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">'{}'!$A$1:${}${last}</definedName></definedNames></workbook>"#, xml_esc(&name), xml_esc(&name), col(ncols - 1))),
        ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
        ("xl/styles.xml", styles.into()),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    write_zip(path, &parts)
}

fn write_zip(path: &Path, parts: &[(&str, String)]) -> Result<PathBuf, String> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = crate::tools::temp_for(path);
    let r = (|| -> Result<(), String> {
        let mut z = zip::ZipWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        let o = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in parts {
            z.start_file(*name, o).map_err(|e| e.to_string())?;
            z.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = r {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    crate::tools::commit(&tmp, path).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Word
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum Line {
    /// Quốc hiệu / tiêu ngữ / document title: centred, bold.
    Center { text: String, size: u32 },
    Heading(String),
    Bullet(String),
    /// "[1] Tác giả (năm)…" — reference list entry, hanging indent.
    Ref(String),
    Para(String),
    Table(Vec<Vec<String>>),
    Blank,
}

fn is_upper_title(s: &str) -> bool {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 4 && s.chars().count() <= 90 && letters.iter().all(|c| !c.is_lowercase())
}

fn table_cells(l: &str) -> Vec<String> {
    l.trim().trim_matches('|').split('|').map(|c| c.trim().replace("**", "")).collect()
}

/// Light Markdown (what the model writes) → Word layout lines.
fn classify(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i].trim();
        if l.starts_with('|') && l.ends_with('|') && l.len() > 2 {
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('|') {
                let row = lines[i].trim();
                // skip the |---|---| separator
                if !row.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                    rows.push(table_cells(row));
                }
                i += 1;
            }
            out.push(Line::Table(rows));
            continue;
        }
        let plain = l.replace("**", "");
        let low = crate::vault::plain(&plain);
        out.push(if l.is_empty() {
            Line::Blank
        } else if low.starts_with("cong hoa xa hoi chu nghia viet nam") {
            Line::Center { text: plain.to_uppercase(), size: 26 }
        } else if low.starts_with("doc lap") && low.contains("tu do") && low.contains("hanh phuc") {
            Line::Center { text: "Độc lập - Tự do - Hạnh phúc".into(), size: 28 }
        } else if let Some(t) = l.strip_prefix("# ") {
            Line::Center { text: t.replace("**", "").to_uppercase(), size: 28 }
        } else if let Some(t) = l.strip_prefix("## ").or_else(|| l.strip_prefix("### ")) {
            Line::Heading(t.replace("**", ""))
        } else if let Some(t) = l.strip_prefix("- ").or_else(|| l.strip_prefix("• ")).or_else(|| l.strip_prefix("* ")) {
            Line::Bullet(t.to_string())
        } else if l.starts_with('[') && l[1..].split(']').next().is_some_and(|n| !n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit())) {
            Line::Ref(l.to_string())
        } else if is_upper_title(&plain) && out.len() < 14 {
            Line::Center { text: plain, size: 28 }
        } else {
            Line::Para(l.to_string())
        });
        i += 1;
    }
    out
}

/// Runs with **bold** and *italic* spans (italic: journal/book titles in citations).
fn runs(text: &str, bold_all: bool, size: u32) -> String {
    let mut out = String::new();
    let (mut b, mut it) = (false, false);
    let mut seg = String::new();
    let flush = |seg: &mut String, out: &mut String, b: bool, it: bool| {
        if seg.is_empty() {
            return;
        }
        out.push_str(&format!(
            "<w:r><w:rPr>{}{}<w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
            if bold_all || b { "<w:b/>" } else { "" },
            if it { "<w:i/>" } else { "" },
            xml_esc(seg)
        ));
        seg.clear();
    };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '*' && chars.get(i + 1) == Some(&'*') {
            flush(&mut seg, &mut out, b, it);
            b = !b;
            i += 2;
            continue;
        }
        // A lone '*' toggles italic only when it can open/close a span
        // ("*Tên sách*"), never in "5 * 3".
        if chars[i] == '*' {
            let next_ok = chars.get(i + 1).is_some_and(|c| !c.is_whitespace());
            let prev_ok = i > 0 && !chars[i - 1].is_whitespace();
            if (!it && next_ok && chars[i + 1..].contains(&'*')) || (it && prev_ok) {
                flush(&mut seg, &mut out, b, it);
                it = !it;
                i += 1;
                continue;
            }
        }
        seg.push(chars[i]);
        i += 1;
    }
    flush(&mut seg, &mut out, b, it);
    out
}

fn para(inner: &str, jc: &str, ind_first: bool, after: u32) -> String {
    format!(
        "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"{after}\" w:line=\"300\" w:lineRule=\"auto\"/>{}<w:jc w:val=\"{jc}\"/></w:pPr>{inner}</w:p>",
        if ind_first { "<w:ind w:firstLine=\"567\"/>" } else { "" }
    )
}

/// Word document from the model's draft, laid out per Nghị định 30/2020.
pub fn write_docx(path: &Path, text: &str) -> Result<PathBuf, String> {
    let mut body = String::new();
    for l in classify(text) {
        match l {
            // Tiêu ngữ: underlined, with space before the document name (NĐ 30/2020).
            Line::Center { text, size } if text == "Độc lập - Tự do - Hạnh phúc" => body.push_str(&para(
                &runs(&text, true, size).replace("<w:b/>", "<w:b/><w:u w:val=\"single\"/>"),
                "center",
                false,
                360,
            )),
            Line::Center { text, size } => body.push_str(&para(&runs(&text, true, size), "center", false, 60)),
            Line::Heading(t) => body.push_str(&para(&runs(&t, true, 26), "left", false, 60)),
            Line::Bullet(t) => body.push_str(&format!(
                "<w:p><w:pPr><w:spacing w:after=\"60\" w:line=\"300\" w:lineRule=\"auto\"/><w:ind w:left=\"567\" w:hanging=\"283\"/><w:jc w:val=\"both\"/></w:pPr>{}{}</w:p>",
                runs("- ", false, 26),
                runs(&t, false, 26)
            )),
            Line::Para(t) => body.push_str(&para(&runs(&t, false, 26), "both", true, 120)),
            Line::Ref(t) => body.push_str(&format!(
                "<w:p><w:pPr><w:spacing w:after=\"120\" w:line=\"300\" w:lineRule=\"auto\"/><w:ind w:left=\"567\" w:hanging=\"567\"/><w:jc w:val=\"both\"/></w:pPr>{}</w:p>",
                runs(&t, false, 26)
            )),
            Line::Blank => {}
            Line::Table(rows) => {
                let n = rows.iter().map(|r| r.len()).max().unwrap_or(1);
                body.push_str("<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>");
                for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
                    body.push_str(&format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"000000\"/>"));
                }
                body.push_str("</w:tblBorders></w:tblPr><w:tblGrid>");
                for _ in 0..n {
                    body.push_str(&format!("<w:gridCol w:w=\"{}\"/>", 9300 / n));
                }
                body.push_str("</w:tblGrid>");
                for (ri, r) in rows.iter().enumerate() {
                    body.push_str("<w:tr>");
                    for ci in 0..n {
                        let c = r.get(ci).map(String::as_str).unwrap_or("");
                        body.push_str(&format!(
                            "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>",
                            9300 / n,
                            para(&runs(c, ri == 0, 24), if ri == 0 { "center" } else { "left" }, false, 0)
                        ));
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
                body.push_str(&para("", "left", false, 120));
            }
        }
    }
    // A4, margins: top/bottom 20 mm, left 30 mm, right 15 mm (1 mm = 56.7 twips).
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="850" w:bottom="1134" w:left="1701" w:header="567" w:footer="567" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="Times New Roman" w:cs="Times New Roman"/><w:sz w:val="26"/><w:szCs w:val="26"/><w:lang w:val="vi-VN"/></w:rPr></w:rPrDefault></w:docDefaults></w:styles>"#;
    let parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.into()),
        ("word/_rels/document.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
        ("word/styles.xml", styles.into()),
        ("word/document.xml", doc),
    ];
    write_zip(path, &parts)
}

/// Where exports go: Documents/BIZZTALK (created on demand), file name made
/// safe for Windows; existing files are never overwritten.
pub fn export_path(docs_dir: Option<PathBuf>, name: &str, ext: &str) -> PathBuf {
    let base = docs_dir.unwrap_or_else(std::env::temp_dir).join("BIZZTALK");
    base.join(format!("{}.{ext}", safe_file_name(name)))
}

/// A file name that is valid on Windows and macOS (no \\ / : * ? " < > |).
pub fn safe_file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.chars().take(80).collect();
    if clean.is_empty() { "Tai lieu".to_string() } else { clean }
}

// ---------------------------------------------------------------------------
// Comparing two versions
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Change {
    /// "them" (added), "bo" (removed), "sua" (changed)
    pub kind: String,
    /// "Điều 5" / "Khoản 2" … — where in the document, when it can be told.
    pub clause: String,
    pub old: String,
    pub new: String,
}

fn starts_unit(l: &str) -> bool {
    let low = crate::vault::plain(l);
    low.starts_with("dieu ")
        || low.starts_with("khoan ")
        || low.starts_with("chuong ")
        || low.starts_with("muc ")
        || l.starts_with(['-', '•', '+', '*'])
        || {
            // "1.", "2.3.", "a)", "b."
            let head: String = l.chars().take(6).collect();
            let t = head.trim_start();
            let n = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.').count();
            (n > 0 && t[n..].starts_with([')', ' ', '.'])) || (t.len() > 1 && t.chars().next().map_or(false, |c| c.is_lowercase()) && t[t.chars().next().unwrap().len_utf8()..].starts_with(')'))
        }
}

/// Lines → logical units: a unit starts at a clause marker or after a line that
/// ends a sentence, so line-wrapping differences between versions don't count.
pub fn units(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for raw in text.lines() {
        let l = raw.trim();
        if l.is_empty() || (l.starts_with("[Trang ") && l.ends_with(']')) {
            if !cur.is_empty() && l.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if !cur.is_empty() && (starts_unit(l) || cur.ends_with(['.', ':', ';', '!', '?'])) {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(l);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.into_iter().map(|u| u.split_whitespace().collect::<Vec<_>>().join(" ")).collect()
}

fn clause_of(u: &str) -> Option<String> {
    let low = crate::vault::plain(u);
    for (k, label) in [("dieu ", "Điều"), ("chuong ", "Chương"), ("muc ", "Mục")] {
        if let Some(rest) = low.strip_prefix(k) {
            let n: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if !n.is_empty() {
                return Some(format!("{label} {}", n.to_uppercase()));
            }
        }
    }
    None
}

/// Clause-level differences between version A (old) and B (new).
pub fn diff_versions(a: &str, b: &str) -> Vec<Change> {
    let ua = units(a);
    let ub = units(b);
    let key = |s: &String| crate::vault::plain(s);
    let ka: Vec<String> = ua.iter().map(key).collect();
    let kb: Vec<String> = ub.iter().map(key).collect();
    let (n, m) = (ka.len(), kb.len());
    if n * m > 9_000_000 {
        return vec![Change { kind: "sua".into(), clause: String::new(), old: "Tài liệu quá dài để so từng điều.".into(), new: String::new() }];
    }
    // LCS table (suffix form).
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if ka[i] == kb[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let mut changes: Vec<Change> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut clause_a = String::new();
    let mut clause_b = String::new();
    let mut del: Vec<String> = Vec::new();
    let mut ins: Vec<String> = Vec::new();
    let mut del_clause = String::new();
    let mut ins_clause = String::new();
    let flush = |changes: &mut Vec<Change>, del: &mut Vec<String>, ins: &mut Vec<String>, dc: &str, ic: &str| {
        if del.is_empty() && ins.is_empty() {
            return;
        }
        let kind = if del.is_empty() { "them" } else if ins.is_empty() { "bo" } else { "sua" };
        let clause = if ins.is_empty() { dc } else { ic };
        changes.push(Change { kind: kind.into(), clause: clause.to_string(), old: del.join("\n"), new: ins.join("\n") });
        del.clear();
        ins.clear();
    };
    while i < n || j < m {
        if i < n && j < m && ka[i] == kb[j] {
            flush(&mut changes, &mut del, &mut ins, &del_clause, &ins_clause);
            if let Some(c) = clause_of(&ua[i]) {
                clause_a = c.clone();
                clause_b = c;
            }
            i += 1;
            j += 1;
        } else if j < m && (i == n || dp[i][j + 1] >= dp[i + 1][j]) {
            if let Some(c) = clause_of(&ub[j]) {
                clause_b = c;
            }
            if ins.is_empty() {
                ins_clause = clause_b.clone();
            }
            ins.push(ub[j].clone());
            j += 1;
        } else {
            if let Some(c) = clause_of(&ua[i]) {
                clause_a = c;
            }
            if del.is_empty() {
                del_clause = clause_a.clone();
            }
            del.push(ua[i].clone());
            i += 1;
        }
    }
    flush(&mut changes, &mut del, &mut ins, &del_clause, &ins_clause);
    changes
}

/// Changes as numbered plain text for the model to explain.
pub fn changes_text(ch: &[Change], clip: usize) -> String {
    let c = |s: &str| s.chars().take(clip).collect::<String>();
    ch.iter()
        .enumerate()
        .map(|(i, x)| {
            let at = if x.clause.is_empty() { String::new() } else { format!(" ({})", x.clause) };
            match x.kind.as_str() {
                "them" => format!("{}. THÊM{at}: {}", i + 1, c(&x.new)),
                "bo" => format!("{}. BỎ{at}: {}", i + 1, c(&x.old)),
                _ => format!("{}. SỬA{at}:\n   Bản cũ: {}\n   Bản mới: {}", i + 1, c(&x.old), c(&x.new)),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_numbers() {
        assert_eq!(parse_vn_number("8.000.000"), Some(8_000_000.0));
        assert_eq!(parse_vn_number("8.000.000 đồng"), Some(8_000_000.0));
        assert_eq!(parse_vn_number("1.234,5"), Some(1234.5));
        assert_eq!(parse_vn_number("1,234,567"), Some(1_234_567.0));
        assert_eq!(parse_vn_number("2,5"), Some(2.5));
        assert_eq!(parse_vn_number("12,5%"), Some(12.5));
        assert_eq!(parse_vn_number("-500.000 VNĐ"), Some(-500_000.0));
        assert_eq!(parse_vn_number("42"), Some(42.0));
        for text in ["0901234567", "012345678912", "0101234567", "05/03/2025", "C24TSM", "Điều 5", "", "1.2.3"] {
            assert_eq!(parse_vn_number(text), None, "{text}");
        }
    }

    #[test]
    fn diff_finds_clause_changes_and_ignores_wrapping() {
        let a = "HỢP ĐỒNG THUÊ NHÀ\nĐiều 1. Giá thuê\nGiá thuê là 8.000.000 đồng/tháng.\nĐiều 2. Thời hạn\nThời hạn thuê là 12 tháng kể từ ngày ký.\nĐiều 3. Đặt cọc\nBên B đặt cọc 2 tháng tiền nhà.\nĐiều 4. Điều khoản chung\nHai bên cam kết thực hiện đúng hợp đồng.";
        // Same text re-wrapped, Điều 1 changed, Điều 3 removed, a new clause added.
        let b = "HỢP ĐỒNG THUÊ NHÀ\nĐiều 1. Giá thuê\nGiá thuê là 9.500.000\nđồng/tháng.\nĐiều 2. Thời hạn\nThời hạn thuê là 12 tháng\nkể từ ngày ký.\nĐiều 4. Điều khoản chung\nHai bên cam kết thực hiện đúng hợp đồng.\nĐiều 5. Phạt vi phạm\nBên vi phạm chịu phạt 8% giá trị hợp đồng.";
        let ch = diff_versions(a, b);
        let kinds: Vec<(&str, &str)> = ch.iter().map(|c| (c.kind.as_str(), c.clause.as_str())).collect();
        assert_eq!(kinds, vec![("sua", "Điều 1"), ("bo", "Điều 3"), ("them", "Điều 5")], "{ch:#?}");
        assert!(ch[0].old.contains("8.000.000") && ch[0].new.contains("9.500.000"));
        assert!(ch[1].old.contains("Điều 3") && ch[1].old.contains("đặt cọc"));
        assert!(changes_text(&ch, 200).contains("SỬA (Điều 1)"));
        assert!(diff_versions(a, a).is_empty());
    }

    #[test]
    fn docx_layout_and_files() {
        let draft = "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\n**Độc lập - Tự do - Hạnh phúc**\n\n# Biên bản họp\n\n## 1. Thành phần\n- Ông **Nguyễn Văn An** – Trưởng phòng\nCuộc họp bắt đầu lúc 9 giờ.\n\n| Việc | Người làm | Hạn |\n|---|---|---|\n| Gửi báo giá | Chị Lan | 10/12/2026 |";
        let ls = classify(draft);
        assert_eq!(ls[0], Line::Center { text: "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM".into(), size: 26 });
        assert_eq!(ls[1], Line::Center { text: "Độc lập - Tự do - Hạnh phúc".into(), size: 28 });
        assert!(ls.contains(&Line::Center { text: "BIÊN BẢN HỌP".into(), size: 28 }));
        assert!(ls.contains(&Line::Heading("1. Thành phần".into())));
        assert!(ls.iter().any(|l| matches!(l, Line::Table(r) if r.len() == 2 && r[1][1] == "Chị Lan")));

        let dir = std::env::temp_dir().join(format!("bz_workdocs_{}", std::process::id()));
        let p = write_docx(&dir.join("Bien ban.docx"), draft).unwrap();
        let mut z = zip::ZipArchive::new(fs::File::open(&p).unwrap()).unwrap();
        let mut doc = String::new();
        std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut doc).unwrap();
        assert!(doc.contains("<w:u w:val=\"single\"/>"), "tiêu ngữ underlined");
        assert!(doc.contains("w:left=\"1701\"") && doc.contains("<w:tbl>") && doc.contains("Nguyễn Văn An"));
        // Never overwrites: a second export gets a new name.
        let p2 = write_docx(&dir.join("Bien ban.docx"), draft).unwrap();
        assert_ne!(p, p2);

        let rows = vec![
            vec!["Khoản".to_string(), "Số tiền".into(), "SĐT".into()],
            vec!["Tiền nhà".into(), "8.000.000 đồng".into(), "0901234567".into()],
        ];
        let x = write_table_xlsx(&dir.join("Bang.xlsx"), "Bảng: số liệu", &rows).unwrap();
        let mut z = zip::ZipArchive::new(fs::File::open(&x).unwrap()).unwrap();
        let mut sh = String::new();
        std::io::Read::read_to_string(&mut z.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut sh).unwrap();
        assert!(sh.contains("<v>8000000</v>"), "amount stored as a number");
        assert!(sh.contains(">0901234567<"), "phone kept as text");
        let mut wb = String::new();
        std::io::Read::read_to_string(&mut z.by_name("xl/workbook.xml").unwrap(), &mut wb).unwrap();
        assert!(wb.contains("name=\"Bảng số liệu\""));
        assert!(export_path(Some(dir.clone()), "Đơn: xin/nghỉ?", "docx").ends_with("BIZZTALK/Đơn xin nghỉ.docx"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reference_list_docx_has_italics_and_hanging_indent() {
        let r = runs("Nguyễn (2022), “Bài”, *Tạp chí Kinh tế*, 5 * 3 = 15.", false, 26);
        assert_eq!(r.matches("<w:i/>").count(), 1, "{r}");
        assert!(r.contains("<w:i/><w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/></w:rPr><w:t xml:space=\"preserve\">Tạp chí Kinh tế</w:t>"));
        assert!(r.contains("5 * 3 = 15."), "a lone star is kept");
        let lines = classify("# TÀI LIỆU THAM KHẢO\n\n## Tài liệu tiếng Việt\n[1] Lê Thị Hà (2019), *Giáo trình*, NXB Giáo dục.\n[12] Smith, J. (2020).");
        assert!(matches!(lines[3], Line::Ref(_)) && matches!(lines[4], Line::Ref(_)), "{lines:?}");
        let dir = std::env::temp_dir().join(format!("bz_refs_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = write_docx(&dir.join("refs.docx"), "# TÀI LIỆU THAM KHẢO\n[1] Lê Thị Hà (2019), *Giáo trình Kinh tế vi mô*, NXB Giáo dục Việt Nam, Hà Nội.").unwrap();
        if let Ok(keep) = std::env::var("BZ_KEEP_DOCX") {
            std::fs::copy(&p, keep).unwrap();
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
