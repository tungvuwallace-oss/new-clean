//! Vietnamese e-invoices (roadmap wave 4, Lite): read the XML files issued
//! under the GDT standard (Decree 123 / Circular 78 — root `HDon`), rename and
//! file them by month and seller, and write an Excel summary.
//!
//! Parsing is namespace-agnostic and tolerant: it looks for the standard tag
//! names (TTChung/KHMSHDon, KHHDon, SHDon, NLap; NBan/Ten, MST; NMua/Ten, MST;
//! TToan/TgTCThue, TgTThue, TgTTTBSo; MCCQT) wherever they appear. Files that
//! are not invoices are skipped with a reason.
//!
//! Originals are COPIED (never moved) into a new output folder:
//! `<out>/<YYYY-MM>/<Seller>/<YYYY-MM-DD> - <Seller> - <No> - <amount>.xml`
//! plus the matching PDF (same name next to the XML) when present.
//! Duplicates (same seller tax code + series + number) are copied once.
//!
//! Full flavor: invoices that only exist as PDF or photo are read through an
//! injected reader (OCR + rules + local AI, see `papers.rs`), filed the same
//! way and marked "OCR — nên kiểm tra" in the Excel summary.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::tools::{ext_lower, parent_of, stem_of, unique_path, Progress, Skipped};

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
pub struct Invoice {
    pub form: String,     // KHMSHDon
    pub series: String,   // KHHDon
    pub number: String,   // SHDon
    pub date: String,     // NLap (YYYY-MM-DD)
    pub seller: String,
    pub seller_tax: String,
    pub buyer: String,
    pub buyer_tax: String,
    pub before_tax: f64,  // TgTCThue
    pub tax: f64,         // TgTThue
    pub total: f64,       // TgTTTBSo
    pub currency: String, // DVTTe
    pub cqt_code: String, // MCCQT
    pub source: String,
    /// "xml" = read from the e-invoice XML; "ocr" = read from a PDF/photo.
    pub origin: String,
}

/// Reads one PDF/photo into an invoice (Full: OCR + rules + local AI).
pub type OcrReader<'a> = &'a (dyn Fn(&Path) -> Result<Invoice, String> + Sync);

/// Parse one invoice XML. Err = not a recognisable e-invoice.
pub fn parse_invoice(xml: &str) -> Result<Invoice, String> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    r.trim_text(true);
    let mut stack: Vec<String> = Vec::new();
    let mut inv = Invoice::default();
    let mut seen_root = false;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if name == "HDon" {
                    seen_root = true;
                }
                stack.push(name);
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Text(t)) => {
                let v = t.unescape().map(|c| c.trim().to_string()).unwrap_or_default();
                if v.is_empty() {
                    continue;
                }
                let tag = stack.last().map(String::as_str).unwrap_or("");
                let parent = if stack.len() >= 2 { stack[stack.len() - 2].as_str() } else { "" };
                let in_party = |p: &str| stack.iter().any(|s| s == p);
                // Only the first occurrence counts (line items reuse some names).
                let set = |f: &mut String, v: &str| {
                    if f.is_empty() {
                        *f = v.to_string();
                    }
                };
                match tag {
                    "KHMSHDon" => set(&mut inv.form, &v),
                    "KHHDon" => set(&mut inv.series, &v),
                    "SHDon" => set(&mut inv.number, &v),
                    "NLap" => set(&mut inv.date, &v),
                    "DVTTe" => set(&mut inv.currency, &v),
                    "MCCQT" => set(&mut inv.cqt_code, &v),
                    "Ten" if parent == "NBan" => set(&mut inv.seller, &v),
                    "MST" if parent == "NBan" => set(&mut inv.seller_tax, &v),
                    "Ten" if parent == "NMua" || (in_party("NMua") && parent != "HHDVu") => set(&mut inv.buyer, &v),
                    "MST" if parent == "NMua" => set(&mut inv.buyer_tax, &v),
                    "TgTCThue" if in_party("TToan") => inv.before_tax = num(&v),
                    "TgTThue" if in_party("TToan") => inv.tax = num(&v),
                    "TgTTTBSo" if in_party("TToan") => inv.total = num(&v),
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML hỏng: {e}")),
            _ => {}
        }
    }
    if !seen_root || inv.number.is_empty() || inv.seller.is_empty() {
        return Err("Không phải file hoá đơn điện tử (thiếu số hoá đơn hoặc người bán)".into());
    }
    if inv.currency.is_empty() {
        inv.currency = "VND".into();
    }
    inv.origin = "xml".into();
    if inv.date.len() >= 10 {
        inv.date.truncate(10);
    }
    Ok(inv)
}

fn num(s: &str) -> f64 {
    s.replace(',', "").trim().parse().unwrap_or(0.0)
}

/// 1234567.0 → "1.234.567" (Vietnamese grouping, no decimals for VND).
pub fn vn_money(v: f64) -> String {
    let neg = v < 0.0;
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

/// Folder/file-safe short name: no reserved chars, max 60 chars.
fn safe_part(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c)).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = t.chars().take(60).collect();
    let t = t.trim().trim_matches('.').trim().to_string();
    if t.is_empty() {
        "Khong ro".into()
    } else {
        t
    }
}

#[derive(Serialize, Debug, Default)]
pub struct InvoiceReport {
    pub invoices: Vec<Invoice>,
    pub out_dir: String,
    pub excel: String,
    pub duplicates: usize,
    pub skipped: Vec<Skipped>,
    /// How many came from PDFs/photos (OCR) rather than XML.
    pub ocr_count: usize,
}

const OCR_EXTS: &[&str] = &["pdf", "jpg", "jpeg", "png", "webp", "heic", "heif", "tif", "tiff", "bmp"];

/// `.xml` files under the inputs (files or folders, recursive, capped) and —
/// when `with_ocr` — PDFs/photos, except a PDF that sits next to an XML of
/// the same name (that is the XML invoice's own printout).
fn collect(inputs: &[PathBuf], with_ocr: bool) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut all = Vec::new();
    for p in inputs {
        if p.is_dir() {
            all.extend(crate::cleaner::scan(&p.to_string_lossy(), 20_000).files.into_iter().map(|f| PathBuf::from(f.path)));
        } else {
            all.push(p.clone());
        }
    }
    let xml: Vec<PathBuf> = all.iter().filter(|p| ext_lower(p) == "xml").cloned().collect();
    let xml_stems: HashSet<(PathBuf, String)> = xml.iter().map(|p| (parent_of(p), stem_of(p).to_lowercase())).collect();
    let other = if with_ocr {
        all.into_iter()
            .filter(|p| OCR_EXTS.contains(&ext_lower(p).as_str()))
            .filter(|p| !(ext_lower(p) == "pdf" && xml_stems.contains(&(parent_of(p), stem_of(p).to_lowercase()))))
            .collect()
    } else {
        Vec::new()
    };
    (xml, other)
}

/// Same invoice = same seller (tax code, else name) + series + number
/// (leading zeros ignored: OCR and XML may differ there).
fn dedupe_key(inv: &Invoice) -> (String, String, String) {
    let seller = if inv.seller_tax.is_empty() { crate::vault::plain(&inv.seller) } else { inv.seller_tax.replace('-', "") };
    let no = inv.number.trim_start_matches('0');
    (seller, inv.series.to_uppercase(), no.to_string())
}

/// Parse, file and summarise invoices into a new folder next to the first input.
/// With `ocr`, PDFs/photos without an XML are read too (Full).
pub fn organize(inputs: &[PathBuf], ocr: Option<OcrReader>, on_progress: Progress) -> Result<InvoiceReport, String> {
    let (xml_files, ocr_files) = collect(inputs, ocr.is_some());
    if xml_files.is_empty() && ocr_files.is_empty() {
        return Err(if ocr.is_some() { "Không thấy hoá đơn nào (.xml, .pdf hay ảnh)".into() } else { "Không thấy file .xml hoá đơn nào".into() });
    }
    // XML first: when the same invoice also exists as a scan, the XML wins.
    let files: Vec<(PathBuf, bool)> = xml_files.into_iter().map(|p| (p, false)).chain(ocr_files.into_iter().map(|p| (p, true))).collect();
    let base = if inputs[0].is_dir() { inputs[0].clone() } else { parent_of(&inputs[0]) };
    let out_dir = unique_path(&base, "Hoa don (da sap xep)", "");
    let mut rep = InvoiceReport { out_dir: out_dir.to_string_lossy().to_string(), ..Default::default() };
    let mut seen: HashSet<(String, String, String)> = HashSet::new();
    let total = files.len();
    for (i, (f, by_ocr)) in files.iter().enumerate() {
        on_progress(i, total);
        let parsed = if *by_ocr {
            ocr.expect("ocr files only when a reader is given")(f)
        } else {
            fs::read(f)
                .map_err(|e| e.to_string())
                .and_then(|b| String::from_utf8(b).map_err(|_| "Không đọc được (mã hoá ký tự lạ)".to_string()))
                .and_then(|s| parse_invoice(s.trim_start_matches('\u{feff}')))
        };
        let mut inv = match parsed {
            Ok(v) => v,
            Err(e) => {
                rep.skipped.push(Skipped { path: f.to_string_lossy().to_string(), reason: e });
                continue;
            }
        };
        inv.source = f.to_string_lossy().to_string();
        if !seen.insert(dedupe_key(&inv)) {
            rep.duplicates += 1;
            continue;
        }
        let month = if inv.date.len() >= 7 { inv.date[..7].to_string() } else { "Khong ro ngay".into() };
        let seller = safe_part(&inv.seller);
        let dir = out_dir.join(&month).join(&seller);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stem = format!(
            "{} - {} - {} - {}{}",
            if inv.date.is_empty() { "khong-ngay" } else { &inv.date },
            seller,
            safe_part(&format!("{}{}", inv.series, if inv.series.is_empty() { inv.number.clone() } else { format!(" {}", inv.number) })),
            vn_money(inv.total),
            if inv.currency == "VND" { "d".to_string() } else { format!(" {}", inv.currency) }
        );
        if *by_ocr {
            let out = unique_path(&dir, &stem, &ext_lower(f));
            fs::copy(f, &out).map_err(|e| e.to_string())?;
            rep.ocr_count += 1;
            rep.invoices.push(inv);
            continue;
        }
        let xml_out = unique_path(&dir, &stem, "xml");
        fs::copy(f, &xml_out).map_err(|e| e.to_string())?;
        // The PDF copy usually sits next to the XML with the same name.
        for ext in ["pdf", "PDF"] {
            let pdf = parent_of(f).join(format!("{}.{ext}", stem_of(f)));
            if pdf.is_file() {
                let pdf_out = unique_path(&dir, &stem, "pdf");
                let _ = fs::copy(&pdf, pdf_out);
                break;
            }
        }
        rep.invoices.push(inv);
    }
    on_progress(total, total);
    if rep.invoices.is_empty() {
        let _ = fs::remove_dir_all(&out_dir);
        return Err("Không file nào là hoá đơn điện tử hợp lệ".into());
    }
    rep.invoices.sort_by(|a, b| a.date.cmp(&b.date).then(a.seller.cmp(&b.seller)));
    let xlsx = out_dir.join("Tong hop hoa don.xlsx");
    write_xlsx(&xlsx, &rep.invoices)?;
    rep.excel = xlsx.to_string_lossy().to_string();
    Ok(rep)
}

// ---------------------------------------------------------------------------
// Minimal XLSX writer (one sheet, inline strings, number format, totals row)
// ---------------------------------------------------------------------------

fn xml_esc(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn col(i: usize) -> String {
    let mut n = i + 1;
    let mut s = String::new();
    while n > 0 {
        let r = (n - 1) % 26;
        s.insert(0, (b'A' + r as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

enum Cell {
    S(String),
    N(f64),
    F(String), // formula
}

pub fn write_xlsx(path: &Path, rows: &[Invoice]) -> Result<(), String> {
    let headers = [
        "Ngày lập", "Ký hiệu mẫu", "Ký hiệu HĐ", "Số HĐ", "Người bán", "MST người bán", "Người mua", "MST người mua",
        "Tiền trước thuế", "Tiền thuế", "Tổng thanh toán", "Tiền tệ", "Mã CQT", "File gốc", "Đọc từ",
    ];
    let mut sheet = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols><col min="1" max="1" width="12" customWidth="1"/><col min="2" max="4" width="11" customWidth="1"/><col min="5" max="5" width="36" customWidth="1"/><col min="6" max="6" width="15" customWidth="1"/><col min="7" max="7" width="30" customWidth="1"/><col min="8" max="8" width="15" customWidth="1"/><col min="9" max="11" width="17" customWidth="1"/><col min="12" max="13" width="10" customWidth="1"/><col min="14" max="14" width="60" customWidth="1"/><col min="15" max="15" width="28" customWidth="1"/></cols><sheetData>"#,
    );
    let mut push_row = |r: usize, cells: Vec<Cell>, style_text: u8, style_num: u8| {
        sheet.push_str(&format!("<row r=\"{r}\">"));
        for (i, c) in cells.into_iter().enumerate() {
            let a = format!("{}{r}", col(i));
            match c {
                Cell::S(s) => sheet.push_str(&format!("<c r=\"{a}\" t=\"inlineStr\" s=\"{style_text}\"><is><t xml:space=\"preserve\">{}</t></is></c>", xml_esc(&s))),
                Cell::N(v) => sheet.push_str(&format!("<c r=\"{a}\" s=\"{style_num}\"><v>{v}</v></c>")),
                Cell::F(f) => sheet.push_str(&format!("<c r=\"{a}\" s=\"{style_num}\"><f>{}</f></c>", xml_esc(&f))),
            }
        }
        sheet.push_str("</row>");
    };
    push_row(1, headers.iter().map(|h| Cell::S(h.to_string())).collect(), 1, 1);
    for (i, v) in rows.iter().enumerate() {
        push_row(
            i + 2,
            vec![
                Cell::S(v.date.clone()), Cell::S(v.form.clone()), Cell::S(v.series.clone()), Cell::S(v.number.clone()),
                Cell::S(v.seller.clone()), Cell::S(v.seller_tax.clone()), Cell::S(v.buyer.clone()), Cell::S(v.buyer_tax.clone()),
                Cell::N(v.before_tax), Cell::N(v.tax), Cell::N(v.total), Cell::S(v.currency.clone()), Cell::S(v.cqt_code.clone()),
                Cell::S(v.source.clone()),
                Cell::S(if v.origin == "ocr" { "Ảnh/PDF (OCR) — nên kiểm tra".into() } else { "XML".into() }),
            ],
            0,
            2,
        );
    }
    let last = rows.len() + 1;
    let tr = rows.len() + 2;
    let mut totals: Vec<Cell> = vec![Cell::S("TỔNG CỘNG".into())];
    totals.extend((1..8).map(|_| Cell::S(String::new())));
    for c in ["I", "J", "K"] {
        totals.push(Cell::F(format!("SUM({c}2:{c}{last})")));
    }
    push_row(tr, totals, 1, 3);
    sheet.push_str(&format!("</sheetData><autoFilter ref=\"A1:O{last}\"/></worksheet>"));

    let styles = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Arial"/></font><font><b/><sz val="11"/><name val="Arial"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFE8EEFB"/></patternFill></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="4"><xf/><xf fontId="1" fillId="2" applyFont="1" applyFill="1"/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="164" fontId="1" fillId="2" applyNumberFormat="1" applyFont="1" applyFill="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"##;
    let parts: [(&str, String); 6] = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into()),
        ("xl/workbook.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Hoa don" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">'Hoa don'!$A$1:$O$1</definedName></definedNames></workbook>"#.into()),
        ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
        ("xl/styles.xml", styles.into()),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let tmp = crate::tools::temp_for(path);
    let r = (|| -> Result<(), String> {
        let mut z = zip::ZipWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        let o = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in parts.iter() {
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
    crate::tools::commit(&tmp, path).map(|_| ()).map_err(|e| e.to_string())
}

/// Totals per month, for the UI summary.
pub fn month_totals(invoices: &[Invoice]) -> Vec<(String, f64, usize)> {
    let mut m: HashMap<String, (f64, usize)> = HashMap::new();
    for i in invoices {
        let k = if i.date.len() >= 7 { i.date[..7].to_string() } else { "?".into() };
        let e = m.entry(k).or_default();
        e.0 += i.total;
        e.1 += 1;
    }
    let mut v: Vec<(String, f64, usize)> = m.into_iter().map(|(k, (t, n))| (k, t, n)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sample(seller: &str, mst: &str, series: &str, no: &str, date: &str, total: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<HDon><DLHDon Id="data"><TTChung><PBan>2.0.0</PBan><THDon>Hóa đơn giá trị gia tăng</THDon><KHMSHDon>1</KHMSHDon><KHHDon>{series}</KHHDon><SHDon>{no}</SHDon><NLap>{date}</NLap><DVTTe>VND</DVTTe></TTChung>
<NDHDon><NBan><Ten>{seller}</Ten><MST>{mst}</MST><DChi>Hà Nội</DChi></NBan><NMua><Ten>Hộ kinh doanh Minh An</Ten><MST>8012345678</MST></NMua>
<DSHHDVu><HHDVu><STT>1</STT><THHDVu>Giấy A4 &amp; bút</THHDVu><ThTien>1000000</ThTien></HHDVu></DSHHDVu>
<TToan><TgTCThue>1000000</TgTCThue><TgTThue>80000</TgTThue><TgTTTBSo>{total}</TgTTTBSo><TgTTTBChu>Một triệu tám mươi nghìn đồng</TgTTTBChu></TToan></NDHDon></DLHDon>
<MCCQT>00A1B2C3D4E5F6</MCCQT></HDon>"#
        )
    }

    #[test]
    fn parses_standard_invoice() {
        let inv = parse_invoice(&sample("Công ty TNHH Văn phòng phẩm Sao Mai", "0101234567", "C24TSM", "0000123", "2024-11-05", "1080000")).unwrap();
        assert_eq!(inv.seller, "Công ty TNHH Văn phòng phẩm Sao Mai");
        assert_eq!(inv.seller_tax, "0101234567");
        assert_eq!(inv.buyer, "Hộ kinh doanh Minh An");
        assert_eq!(inv.number, "0000123");
        assert_eq!(inv.series, "C24TSM");
        assert_eq!(inv.date, "2024-11-05");
        assert_eq!(inv.total, 1080000.0);
        assert_eq!(inv.tax, 80000.0);
        assert_eq!(inv.cqt_code, "00A1B2C3D4E5F6");
        assert!(parse_invoice("<root><a>1</a></root>").is_err());
        assert!(parse_invoice("<HDon><oops").is_err());
        assert_eq!(vn_money(1080000.0), "1.080.000");
        assert_eq!(vn_money(999.0), "999");
    }

    #[test]
    fn organizes_copies_dedupes_and_writes_xlsx() {
        let d = std::env::temp_dir().join(format!("bz-inv-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let src = d.join("hoa don thang 11");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("hd1.xml"), sample("Công ty A/B", "0101", "C24TAA", "1", "2024-11-05", "1080000")).unwrap();
        fs::write(src.join("hd1.pdf"), b"%PDF-1.4").unwrap();
        fs::write(src.join("hd1-copy.xml"), sample("Công ty A/B", "0101", "C24TAA", "1", "2024-11-05", "1080000")).unwrap();
        fs::write(src.join("hd2.xml"), sample("Điện lực Hà Nội", "0202", "K24TDL", "77", "2024-12-01", "523000")).unwrap();
        fs::write(src.join("note.xml"), "<config/>").unwrap();
        let rep = organize(&[src.clone()], None, &|_, _| {}).unwrap();
        assert_eq!(rep.invoices.len(), 2);
        assert_eq!(rep.duplicates, 1);
        assert_eq!(rep.skipped.len(), 1);
        let out = PathBuf::from(&rep.out_dir);
        let a = out.join("2024-11").join("Công ty AB");
        assert!(a.join("2024-11-05 - Công ty AB - C24TAA 1 - 1.080.000d.xml").is_file(), "{:?}", fs::read_dir(&a).map(|r| r.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
        assert!(a.join("2024-11-05 - Công ty AB - C24TAA 1 - 1.080.000d.pdf").is_file());
        assert!(out.join("2024-12").join("Điện lực Hà Nội").is_dir());
        assert!(src.join("hd1.xml").is_file()); // originals untouched
        assert!(Path::new(&rep.excel).is_file());
        let mt = month_totals(&rep.invoices);
        assert_eq!(mt, vec![("2024-11".into(), 1080000.0, 1), ("2024-12".into(), 523000.0, 1)]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ocr_reader_files_scans_and_skips_xml_printouts() {
        let d = std::env::temp_dir().join(format!("bz-inv-ocr-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("hd1.xml"), sample("Công ty A", "0101", "C24TAA", "0000001", "2024-11-05", "1080000")).unwrap();
        fs::write(d.join("hd1.pdf"), b"%PDF-1.4").unwrap(); // printout of hd1.xml → not OCR'd
        fs::write(d.join("scan-hd1.jpg"), b"jpg").unwrap(); // same invoice as hd1.xml, scanned
        fs::write(d.join("tiem-hoa.jpg"), b"jpg").unwrap();
        fs::write(d.join("meo.png"), b"png").unwrap();
        let reader = |p: &Path| -> Result<Invoice, String> {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            assert_ne!(name, "hd1.pdf", "XML printout must not be OCR'd");
            match name.as_str() {
                "scan-hd1.jpg" => Ok(Invoice { seller: "Cong ty A".into(), seller_tax: "0101".into(), series: "c24taa".into(), number: "1".into(), date: "2024-11-05".into(), total: 1080000.0, currency: "VND".into(), origin: "ocr".into(), ..Default::default() }),
                "tiem-hoa.jpg" => Ok(Invoice { seller: "Tiệm hoa Mai".into(), number: "45".into(), date: "2025-03-07".into(), total: 350000.0, currency: "VND".into(), origin: "ocr".into(), ..Default::default() }),
                _ => Err("Không phải hoá đơn".into()),
            }
        };
        let rep = organize(&[d.clone()], Some(&reader), &|_, _| {}).unwrap();
        assert_eq!(rep.invoices.len(), 2, "{:?}", rep.skipped);
        assert_eq!(rep.duplicates, 1, "the scan of hd1 is a duplicate of its XML");
        assert_eq!(rep.ocr_count, 1);
        assert_eq!(rep.skipped.len(), 1);
        let out = PathBuf::from(&rep.out_dir);
        assert!(out.join("2025-03").join("Tiệm hoa Mai").join("2025-03-07 - Tiệm hoa Mai - 45 - 350.000d.jpg").is_file());
        let ocr = rep.invoices.iter().find(|i| i.origin == "ocr").unwrap();
        assert_eq!(ocr.seller, "Tiệm hoa Mai");
        // Without a reader, only XML is looked at.
        let rep2 = organize(&[d.clone()], None, &|_, _| {}).unwrap();
        assert_eq!((rep2.invoices.len(), rep2.ocr_count), (1, 0));
        fs::remove_dir_all(&d).unwrap();
    }
}
