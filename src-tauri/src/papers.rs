//! Full flavor: understand papers by their CONTENT (OCR text), not their name.
//!
//! One shared core for three roadmap items:
//! - wave 1 Full: name the online-application PDF after the papers inside it;
//! - wave 3 Full: find sensitive papers (ID cards, statements…) by content;
//! - wave 4 Full: read e-invoices that only exist as PDF / photo.
//!
//! Text comes from the existing C3 gate (`extract` / `enrich`, Tesseract).
//! Understanding is rules first (fast, predictable, offline). The local model
//! (Ollama, `llm.rs`) is only asked when the rules found nothing, and every
//! value it returns is checked against the OCR text before it is used, so the
//! model can pick and copy but never invent.

use std::path::{Path, PathBuf};

use crate::invoice::Invoice;
use crate::vault::plain;

// ---------------------------------------------------------------------------
// Reading text
// ---------------------------------------------------------------------------

/// All text of a PDF / photo / document (OCR when needed). Err = unreadable.
pub fn read_text(path: &Path) -> Result<String, String> {
    let ex = crate::extract::extract_text(&path.to_string_lossy());
    if !ex.ok {
        return Err(ex.error.unwrap_or_else(|| "Không đọc được chữ".into()));
    }
    let text = ex.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n");
    if text.trim().is_empty() {
        return Err("Không đọc được chữ (ảnh mờ, nghiêng hoặc không có chữ)".into());
    }
    Ok(text)
}

/// Cheaper read for scanning many files: a PDF's text layer, else OCR of its
/// first `max_pages` pages; photos are OCR'd as is.
pub fn read_text_quick(path: &Path, max_pages: u32) -> Result<String, String> {
    let p = path.to_string_lossy().to_string();
    let is_pdf = crate::tools::ext_lower(path) == "pdf";
    let ex = crate::extract::extract_text_fast(&p);
    let blocks = if ex.ok {
        ex.blocks
    } else if is_pdf {
        crate::enrich::pdf_ocr_pages(&p, max_pages)?
    } else {
        crate::enrich::image_enricher().enrich(&p)?
    };
    let text = blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n");
    if text.trim().is_empty() {
        return Err("Không có chữ".into());
    }
    Ok(text)
}

// ---------------------------------------------------------------------------
// What kind of paper is this?
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperKind {
    pub id: &'static str,
    /// Shown in the app.
    pub label: &'static str,
    /// Used in file names (ASCII: online portals often reject accents).
    pub file_label: &'static str,
    /// Belongs in the vault.
    pub sensitive: bool,
}

/// (kind, any-of phrases, all-of phrases). Phrases are matched on `plain()` text
/// (lowercase, no accents). Order matters: specific papers before generic ones.
const KINDS: &[(PaperKind, &[&str], &[&str])] = &[
    (PaperKind { id: "passport", label: "Hộ chiếu", file_label: "Ho chieu", sensitive: true }, &["ho chieu", "passport"], &[]),
    (PaperKind { id: "cccd", label: "Căn cước công dân", file_label: "CCCD", sensitive: true }, &["can cuoc cong dan", "citizen identity card", "identity card", "can cuoc"], &[]),
    (PaperKind { id: "cmnd", label: "Chứng minh nhân dân", file_label: "CMND", sensitive: true }, &["chung minh nhan dan", "giay chung minh"], &[]),
    (PaperKind { id: "birth", label: "Giấy khai sinh", file_label: "Giay khai sinh", sensitive: true }, &["giay khai sinh", "trich luc khai sinh", "birth certificate"], &[]),
    (PaperKind { id: "marriage", label: "Giấy đăng ký kết hôn", file_label: "Giay ket hon", sensitive: true }, &["dang ky ket hon", "chung nhan ket hon", "marriage certificate"], &[]),
    (PaperKind { id: "residence", label: "Xác nhận cư trú / hộ khẩu", file_label: "Xac nhan cu tru", sensitive: true }, &["thong tin ve cu tru", "xac nhan cu tru", "so ho khau"], &[]),
    (PaperKind { id: "driving", label: "Bằng lái xe", file_label: "Bang lai xe", sensitive: true }, &["giay phep lai xe", "driver s license", "driving licence", "driver license"], &[]),
    (PaperKind { id: "vehicle", label: "Đăng ký xe", file_label: "Dang ky xe", sensitive: true }, &["chung nhan dang ky xe", "dang ky xe o to", "dang ky xe mo to"], &[]),
    (PaperKind { id: "land", label: "Sổ đỏ / sổ hồng", file_label: "So do", sensitive: true }, &["quyen su dung dat", "quyen so huu nha"], &[]),
    (PaperKind { id: "health_ins", label: "Thẻ bảo hiểm y tế", file_label: "The BHYT", sensitive: true }, &["bao hiem y te"], &["the"]),
    (PaperKind { id: "invoice", label: "Hoá đơn", file_label: "Hoa don", sensitive: false }, &["hoa don gia tri gia tang", "hoa don ban hang", "hoa don dien tu", "vat invoice"], &[]),
    (PaperKind { id: "statement", label: "Sao kê ngân hàng", file_label: "Sao ke ngan hang", sensitive: true }, &["sao ke tai khoan", "sao ke giao dich", "account statement", "so du dau ky", "so du cuoi ky"], &[]),
    (PaperKind { id: "payslip", label: "Bảng lương", file_label: "Phieu luong", sensitive: true }, &["phieu luong", "bang luong", "payslip"], &[]),
    (PaperKind { id: "contract", label: "Hợp đồng", file_label: "Hop dong", sensitive: true }, &["hop dong"], &["ben a", "ben b"]),
    (PaperKind { id: "degree", label: "Bằng tốt nghiệp", file_label: "Bang tot nghiep", sensitive: false }, &["bang tot nghiep", "bang cu nhan", "bang ky su", "bang thac si", "bang tien si", "bachelor of", "master of"], &[]),
    (PaperKind { id: "transcript", label: "Bảng điểm / học bạ", file_label: "Bang diem", sensitive: false }, &["bang diem", "ket qua hoc tap", "hoc ba"], &[]),
    (PaperKind { id: "cv", label: "Sơ yếu lý lịch", file_label: "So yeu ly lich", sensitive: true }, &["so yeu ly lich"], &[]),
    (PaperKind { id: "health_check", label: "Giấy khám sức khoẻ", file_label: "Giay kham suc khoe", sensitive: false }, &["giay kham suc khoe", "kham suc khoe"], &[]),
];

/// The kind with this id (also used to validate the model's answer).
pub fn kind_by_id(id: &str) -> Option<PaperKind> {
    KINDS.iter().map(|(k, _, _)| *k).find(|k| k.id == id)
}

/// Ids the model may choose from.
pub fn kind_ids() -> Vec<&'static str> {
    KINDS.iter().map(|(k, _, _)| k.id).collect()
}

/// Whole-word containment on `plain()` text (both padded with spaces).
fn has(hay: &str, needle: &str) -> bool {
    hay.contains(&format!(" {needle} "))
}

/// Normalised text for matching: `plain()` + punctuation → spaces, single spaced.
fn norm(text: &str) -> String {
    let p: String = plain(text).chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    format!(" {} ", p.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Rules only. Looks at the first ~4000 characters (the heading is near the
/// top). When several kinds match, the one named EARLIEST wins: a contract
/// that lists the parties' ID numbers is still a contract, because its title
/// comes before "căn cước".
pub fn classify(text: &str) -> Option<PaperKind> {
    let head: String = text.chars().take(4000).collect();
    let n = norm(&head);
    KINDS
        .iter()
        .filter(|(_, _, all)| all.iter().all(|p| has(&n, p)))
        .filter_map(|(k, any, _)| any.iter().filter_map(|p| n.find(&format!(" {p} "))).min().map(|pos| (pos, *k)))
        .min_by_key(|(pos, _)| *pos)
        .map(|(_, k)| k)
}

/// Extra content signals that make a file sensitive even when its kind is
/// unknown: a 12-digit personal ID number next to an ID label, or a bank
/// account number together with a balance.
pub fn sensitive_signal(text: &str) -> Option<&'static str> {
    let n = norm(text);
    let id_label = has(&n, "so dinh danh") || has(&n, "so cccd") || has(&n, "so can cuoc") || has(&n, "personal identification");
    let has_12 = regex::Regex::new(r"(^|\D)\d{12}(\D|$)").unwrap().is_match(&text.replace([' ', '.'], ""));
    if id_label && has_12 {
        return Some("Số định danh cá nhân");
    }
    if has(&n, "so tai khoan") && (has(&n, "so du") || has(&n, "balance")) {
        return Some("Thông tin tài khoản ngân hàng");
    }
    None
}

// ---------------------------------------------------------------------------
// Owner's name ("Họ và tên: NGUYỄN VĂN AN")
// ---------------------------------------------------------------------------

const NAME_LABELS: &[&str] = &["ho chu dem va ten", "ho va ten", "ho ten", "full name", "ten nguoi lao dong", "chu tai khoan"];

/// Clean a candidate person's name; None when it does not look like one.
fn clean_name(raw: &str) -> Option<String> {
    let s: String = raw.chars().map(|c| if c.is_alphabetic() || c == ' ' { c } else { ' ' }).collect();
    let words: Vec<&str> = s.split_whitespace().collect();
    if !(2..=6).contains(&words.len()) || words.iter().any(|w| w.chars().count() > 8) {
        return None;
    }
    // Stop words that mean we grabbed a label, not a name.
    let n = norm(&words.join(" "));
    for bad in ["ngay", "sinh", "date", "name", "ten", "gioi", "tinh", "quoc", "noi", "dia", "chi", "so"] {
        if has(&n, bad) {
            return None;
        }
    }
    let title: Vec<String> = words
        .iter()
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &cs.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect();
    Some(title.join(" "))
}

/// The person a paper belongs to, read after a "Họ và tên" label (same line
/// after ':' or '/', else the next non-empty line).
pub fn owner_name(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    for (i, line) in lines.iter().enumerate() {
        let n = norm(line);
        if !NAME_LABELS.iter().any(|l| has(&n, l)) {
            continue;
        }
        // Text after the last ':' on the line; labels like "Họ và tên / Full name:" are common.
        if let Some(pos) = line.rfind(':') {
            if let Some(v) = clean_name(&line[pos + 1..]) {
                return Some(v);
            }
        }
        if let Some(next) = lines.get(i + 1) {
            if let Some(v) = clean_name(next) {
                return Some(v);
            }
        }
    }
    None
}

/// "Nguyễn Văn An" → "Nguyen Van An" (file names for online portals).
pub fn ascii_fold(s: &str) -> String {
    s.chars()
        .map(|c| {
            let lower = c.to_lowercase().next().unwrap_or(c);
            let base = plain(&lower.to_string()).chars().next().unwrap_or(lower);
            if c.is_uppercase() {
                base.to_uppercase().next().unwrap_or(base)
            } else {
                base
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Understanding one paper: rules, then (optionally) the local model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Understood {
    pub kind: Option<PaperKind>,
    pub owner: Option<String>,
}

/// Rules first; the model only fills what the rules left empty, and only with
/// values that really occur in the text.
pub fn understand(text: &str, model: Option<&str>) -> Understood {
    let mut u = Understood { kind: classify(text), owner: owner_name(text) };
    if let Some(m) = model.filter(|m| !m.trim().is_empty()) {
        if u.kind.is_none() || u.owner.is_none() {
            if let Ok((kind, owner)) = crate::llm::classify_paper(text, &kind_ids(), m) {
                if u.kind.is_none() {
                    u.kind = kind.as_deref().and_then(kind_by_id);
                }
                if u.owner.is_none() {
                    u.owner = owner.filter(|o| norm(text).contains(&norm(o))).and_then(|o| clean_name(&o));
                }
            }
        }
    }
    u
}

/// Name for a dossier PDF from what is inside it, e.g.
/// "CCCD, Giay khai sinh - Nguyen Van An". None = nothing recognised.
pub fn dossier_name(inputs: &[PathBuf], model: Option<&str>, on_progress: crate::tools::Progress) -> Option<String> {
    let mut labels: Vec<&'static str> = Vec::new();
    let mut owner: Option<String> = None;
    for (i, p) in inputs.iter().enumerate() {
        on_progress(i, inputs.len());
        let Ok(text) = read_text(p) else { continue };
        let u = understand(&text, model);
        if let Some(k) = u.kind {
            if !labels.contains(&k.file_label) {
                labels.push(k.file_label);
            }
        }
        if owner.is_none() {
            owner = u.owner;
        }
    }
    on_progress(inputs.len(), inputs.len());
    name_from(&labels, owner.as_deref())
}

pub(crate) fn name_from(labels: &[&str], owner: Option<&str>) -> Option<String> {
    if labels.is_empty() {
        return None;
    }
    let mut kinds = String::new();
    for l in labels {
        let next = if kinds.is_empty() { l.to_string() } else { format!("{kinds}, {l}") };
        if next.chars().count() > 60 {
            kinds.push_str(", ...");
            break;
        }
        kinds = next;
    }
    Some(match owner {
        Some(o) => format!("{kinds} - {}", ascii_fold(o)),
        None => kinds,
    })
}

// ---------------------------------------------------------------------------
// Invoices from OCR text (PDF without XML, photos of paper invoices)
// ---------------------------------------------------------------------------

/// "1.080.000" / "1,080,000" / "1080000" / "1.080.000,50" → number.
pub fn parse_amount(s: &str) -> Option<f64> {
    let t: String = s.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    let t = t.trim_matches(|c| c == '.' || c == ',');
    if t.is_empty() {
        return None;
    }
    // A final separator followed by 1–2 digits is a decimal mark.
    let (int_part, dec) = match t.rfind(['.', ',']) {
        Some(i) if t.len() - i - 1 <= 2 => (&t[..i], &t[i + 1..]),
        _ => (t, ""),
    };
    let digits: String = int_part.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let v: f64 = format!("{digits}.{}", if dec.is_empty() { "0" } else { dec }).parse().ok()?;
    Some(v)
}

/// The last money-looking number on a line (≥ 3 digits).
fn last_amount(line: &str) -> Option<f64> {
    let re = regex::Regex::new(r"\d[\d.,]*\d").unwrap();
    re.find_iter(line)
        .filter(|m| m.as_str().chars().filter(char::is_ascii_digit).count() >= 3)
        .last()
        .and_then(|m| parse_amount(m.as_str()))
}

/// Text after the last ':' of `line`, else the next non-empty line (without
/// its own "Label:" part).
fn value_after(lines: &[&str], i: usize) -> String {
    let after_colon = |l: &str| l.rfind(':').map(|p| l[p + 1..].trim().to_string());
    if let Some(v) = after_colon(lines[i]).filter(|v| !v.is_empty()) {
        return v;
    }
    match lines.get(i + 1) {
        Some(next) => after_colon(next).filter(|v| !v.is_empty()).unwrap_or_else(|| next.trim().to_string()),
        None => String::new(),
    }
}

/// Tax code digits after a "Mã số thuế" label (OCR may space the boxes out).
fn tax_code_after(s: &str) -> Option<String> {
    let re = regex::Regex::new(r"\d[\d \-]{8,20}\d").unwrap();
    let m = re.find(s)?;
    let d: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
    match d.len() {
        10 => Some(d),
        13 => Some(format!("{}-{}", &d[..10], &d[10..])),
        12 if d.starts_with('0') => Some(d), // some OCR drops one digit — keep what was read
        _ => None,
    }
}

/// Best-effort invoice fields from OCR text. Err = not an invoice. Fields the
/// rules could not find stay empty / 0.
pub fn invoice_from_text(text: &str) -> Result<Invoice, String> {
    let all = norm(text);
    if !has(&all, "hoa don") && !has(&all, "invoice") {
        return Err("Không phải hoá đơn (không thấy chữ “hoá đơn”)".into());
    }
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut inv = Invoice { currency: "VND".into(), ..Default::default() };

    // Date: "Ngày 05 tháng 11 năm 2024".
    let re_date = regex::Regex::new(r"ngay\s*(\d{1,2})\s*thang\s*(\d{1,2})\s*nam\s*(\d{4})").unwrap();
    if let Some(c) = re_date.captures(&all) {
        let (d, m, y): (u32, u32, u32) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0));
        if (1..=31).contains(&d) && (1..=12).contains(&m) && (2000..=2100).contains(&y) {
            inv.date = format!("{y:04}-{m:02}-{d:02}");
        }
    }

    let mut tax_codes: Vec<String> = Vec::new();
    let mut seen_buyer = false;
    for (i, line) in lines.iter().enumerate() {
        let n = norm(line);
        // "Ký hiệu (Serial): 1C24TAA" — but not "Ký hiệu mẫu số".
        if inv.series.is_empty() && has(&n, "ky hieu") && !has(&n, "mau so") {
            let v = value_after(&lines, i);
            let cand: String = v.split_whitespace().next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '/').collect();
            if (4..=12).contains(&cand.len()) && cand.chars().any(|c| c.is_ascii_alphabetic()) {
                inv.series = cand.to_uppercase();
            }
        }
        // "Số (No.): 0000123".
        if inv.number.is_empty() {
            let re_no = regex::Regex::new(r"^ so(?: hoa don)?(?: no)?(?: invoice no)? (\d{1,8}) ").unwrap();
            if let Some(c) = re_no.captures(&n) {
                inv.number = c[1].to_string();
            }
        }
        if has(&n, "nguoi mua") || has(&n, "don vi mua") || has(&n, "buyer") || has(&n, "khach hang") {
            seen_buyer = true;
        }
        // Seller / buyer names.
        if inv.seller.is_empty() && !seen_buyer && (has(&n, "don vi ban") || has(&n, "nguoi ban") || has(&n, "seller")) {
            let v = value_after(&lines, i);
            if v.chars().filter(|c| c.is_alphabetic()).count() >= 4 {
                inv.seller = v;
            }
        }
        if inv.buyer.is_empty() && seen_buyer && (has(&n, "ten don vi") || has(&n, "nguoi mua hang") || has(&n, "company") || has(&n, "ten khach hang")) {
            let v = value_after(&lines, i);
            if v.chars().filter(|c| c.is_alphabetic()).count() >= 4 && !has(&norm(&v), "ma so thue") {
                inv.buyer = v;
            }
        }
        if has(&n, "ma so thue") || has(&n, "tax code") || has(&n, "mst") {
            let after = line.rfind(':').map(|p| &line[p + 1..]).unwrap_or(line);
            if let Some(code) = tax_code_after(after).or_else(|| lines.get(i + 1).and_then(|l| tax_code_after(l))) {
                if seen_buyer && !tax_codes.is_empty() {
                    if inv.buyer_tax.is_empty() {
                        inv.buyer_tax = code.clone();
                    }
                } else if tax_codes.is_empty() {
                    inv.seller_tax = code.clone();
                }
                tax_codes.push(code);
            }
        }
        // Money lines.
        let amount = || last_amount(line).or_else(|| lines.get(i + 1).and_then(|l| last_amount(l)));
        if has(&n, "tong tien thanh toan") || has(&n, "tong cong tien thanh toan") || has(&n, "total payment") || has(&n, "tong thanh toan") {
            if let Some(v) = amount() {
                inv.total = v;
            }
        } else if has(&n, "tien thue gtgt") || has(&n, "tien thue") || has(&n, "vat amount") {
            if inv.tax == 0.0 {
                if let Some(v) = amount() {
                    inv.tax = v;
                }
            }
        } else if has(&n, "cong tien hang") || has(&n, "tien truoc thue") || has(&n, "total amount before") {
            if inv.before_tax == 0.0 {
                if let Some(v) = amount() {
                    inv.before_tax = v;
                }
            }
        }
    }
    // Seller name fallback: the first company line near the top.
    if inv.seller.is_empty() {
        if let Some(l) = lines.iter().take(15).find(|l| has(&norm(l), "cong ty") || has(&norm(l), "chi nhanh")) {
            inv.seller = l.trim_end_matches(':').trim().to_string();
        }
    }
    if inv.total == 0.0 && inv.before_tax > 0.0 {
        inv.total = inv.before_tax + inv.tax;
    }
    inv.origin = "ocr".into();
    Ok(inv)
}

/// Whether an OCR invoice has enough to be filed (number + seller + something
/// to sort or sum by).
pub fn invoice_usable(inv: &Invoice) -> bool {
    !inv.number.is_empty() && !inv.seller.is_empty() && (!inv.date.is_empty() || inv.total > 0.0)
}

/// Rules, then the model for fields the rules missed — each model value must
/// occur in the OCR text (names/codes) or as digits in it (amounts).
pub fn invoice_from_text_ai(text: &str, model: Option<&str>) -> Result<Invoice, String> {
    let mut inv = invoice_from_text(text)?;
    let Some(m) = model.filter(|m| !m.trim().is_empty()) else { return Ok(inv) };
    let missing = inv.number.is_empty() || inv.seller.is_empty() || inv.date.is_empty() || inv.total == 0.0 || inv.seller_tax.is_empty();
    if !missing {
        return Ok(inv);
    }
    let Ok(v) = crate::llm::invoice_fields(text, m) else { return Ok(inv) };
    merge_model_invoice(&mut inv, &v, text);
    Ok(inv)
}

/// Copy model values into empty fields, only when they are grounded in `text`.
pub(crate) fn merge_model_invoice(inv: &mut Invoice, v: &serde_json::Value, text: &str) {
    let n = norm(text);
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let s = |k: &str| v[k].as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    let in_text = |x: &str| n.contains(&norm(x));
    let fill = |f: &mut String, val: Option<String>, ok: &dyn Fn(&str) -> bool| {
        if f.is_empty() {
            if let Some(x) = val.filter(|x| ok(x)) {
                *f = x;
            }
        }
    };
    fill(&mut inv.seller, s("seller"), &in_text);
    fill(&mut inv.buyer, s("buyer"), &in_text);
    fill(&mut inv.series, s("series").map(|x| x.to_uppercase()), &in_text);
    let digits_ok = |x: &str| {
        let d: String = x.chars().filter(char::is_ascii_digit).collect();
        !d.is_empty() && digits.contains(&d)
    };
    fill(&mut inv.number, s("number").map(|x| x.chars().filter(char::is_ascii_digit).collect()), &digits_ok);
    fill(&mut inv.seller_tax, s("seller_tax"), &digits_ok);
    fill(&mut inv.buyer_tax, s("buyer_tax"), &digits_ok);
    if inv.date.is_empty() {
        if let Some(d) = s("date") {
            let ok = regex::Regex::new(r"^(\d{4})-(\d{2})-(\d{2})$").unwrap().captures(&d).is_some_and(|c| {
                let (y, m, dd) = (&c[1], &c[2], &c[3]);
                // The day, month and year must all be written somewhere in the text.
                [y, m.trim_start_matches('0'), dd.trim_start_matches('0')].iter().all(|p| digits.contains(*p))
            });
            if ok {
                inv.date = d;
            }
        }
    }
    let money = |k: &str| v[k].as_f64().or_else(|| v[k].as_str().and_then(parse_amount)).filter(|x| *x > 0.0 && digits.contains(&format!("{x:.0}")));
    if inv.total == 0.0 {
        if let Some(x) = money("total") {
            inv.total = x;
        }
    }
    if inv.tax == 0.0 {
        if let Some(x) = money("tax") {
            inv.tax = x;
        }
    }
    if inv.before_tax == 0.0 {
        if let Some(x) = money("before_tax") {
            inv.before_tax = x;
        }
    }
}

// ---------------------------------------------------------------------------
// Sensitive files by content
// ---------------------------------------------------------------------------

/// Kind label of a sensitive paper read from its content, or None.
pub fn sensitive_kind(text: &str) -> Option<String> {
    if let Some(k) = classify(text).filter(|k| k.sensitive) {
        return Some(k.label.to_string());
    }
    sensitive_signal(text).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CCCD: &str = "CỘNG HOÀ XÃ HỘI CHỦ NGHĨA VIỆT NAM\nĐộc lập - Tự do - Hạnh phúc\nCĂN CƯỚC CÔNG DÂN\nCitizen Identity Card\nSố / No.: 001090012345\nHọ và tên / Full name:\nNGUYỄN VĂN AN\nNgày sinh / Date of birth: 01/02/1990";
    const BIRTH: &str = "GIẤY KHAI SINH\nHọ, chữ đệm và tên: Trần Thị Bình\nNgày, tháng, năm sinh: 03/04/2015";
    const INVOICE: &str = "CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI\nMã số thuế: 0 1 0 1 2 3 4 5 6 7\nHÓA ĐƠN GIÁ TRỊ GIA TĂNG\nNgày 05 tháng 11 năm 2024\nKý hiệu mẫu số: 1\nKý hiệu (Serial): C24TSM\nSố (No.): 0000123\nĐơn vị bán hàng (Seller): CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI\nHọ tên người mua hàng:\nTên đơn vị (Company name): Hộ kinh doanh Minh An\nMã số thuế (Tax code): 8012345678\nCộng tiền hàng: 1.000.000\nThuế suất GTGT: 8%   Tiền thuế GTGT: 80.000\nTổng tiền thanh toán (Total payment): 1.080.000";

    #[test]
    fn classifies_common_papers() {
        assert_eq!(classify(CCCD).unwrap().id, "cccd");
        assert_eq!(classify(BIRTH).unwrap().id, "birth");
        assert_eq!(classify(INVOICE).unwrap().id, "invoice");
        assert_eq!(classify("HỢP ĐỒNG THUÊ NHÀ\nBÊN A (bên cho thuê): ...\nBÊN B (bên thuê): ...").unwrap().id, "contract");
        // "hợp đồng" alone (e.g. on an invoice line) is not a contract.
        assert!(classify("Theo hợp đồng số 12, giao hàng ngày mai").is_none());
        assert_eq!(classify("SAO KÊ TÀI KHOẢN\nSố dư đầu kỳ: 5.000.000").unwrap().id, "statement");
        assert!(classify("Biên bản họp tổ dân phố tháng 3").is_none());
        // Accents mangled by OCR still match after plain().
        assert_eq!(classify("CAN CUOC CONG DAN").unwrap().id, "cccd");
        // A contract that quotes the parties' ID cards is still a contract.
        let contract = "HỢP ĐỒNG MUA BÁN XE\nBÊN A: Ông Lê Văn C, căn cước công dân số 001090012345\nBÊN B: Bà Phạm Thị D";
        assert_eq!(classify(contract).unwrap().id, "contract");
    }

    #[test]
    fn reads_owner_name() {
        assert_eq!(owner_name(CCCD).as_deref(), Some("Nguyễn Văn An"));
        assert_eq!(owner_name(BIRTH).as_deref(), Some("Trần Thị Bình"));
        assert_eq!(owner_name("Họ và tên: Ngày sinh 01/01/1990").as_deref(), None);
        assert_eq!(ascii_fold("Nguyễn Văn Đạt"), "Nguyen Van Dat");
        assert_eq!(name_from(&["CCCD", "Giay khai sinh"], Some("Nguyễn Văn An")).as_deref(), Some("CCCD, Giay khai sinh - Nguyen Van An"));
        assert_eq!(name_from(&[], Some("A B")), None);
    }

    #[test]
    fn sensitive_by_content() {
        assert_eq!(sensitive_kind(CCCD).as_deref(), Some("Căn cước công dân"));
        assert_eq!(sensitive_kind("Số định danh cá nhân: 001 090 012 345").as_deref(), Some("Số định danh cá nhân"));
        assert_eq!(sensitive_kind("Chủ tài khoản: A\nSố tài khoản: 0123456789\nSố dư: 12.000.000").as_deref(), Some("Thông tin tài khoản ngân hàng"));
        assert!(sensitive_kind(INVOICE).is_none(), "an invoice is not sensitive");
        assert!(sensitive_kind("Thực đơn tuần này: phở, bún chả").is_none());
    }

    #[test]
    fn invoice_fields_from_ocr_text() {
        let inv = invoice_from_text(INVOICE).unwrap();
        assert_eq!(inv.date, "2024-11-05");
        assert_eq!(inv.series, "C24TSM");
        assert_eq!(inv.number, "0000123");
        assert_eq!(inv.seller, "CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI");
        assert_eq!(inv.seller_tax, "0101234567");
        assert_eq!(inv.buyer, "Hộ kinh doanh Minh An");
        assert_eq!(inv.buyer_tax, "8012345678");
        assert_eq!(inv.before_tax, 1_000_000.0);
        assert_eq!(inv.tax, 80_000.0);
        assert_eq!(inv.total, 1_080_000.0);
        assert_eq!(inv.origin, "ocr");
        assert!(invoice_usable(&inv));
        assert!(invoice_from_text("Giấy mời họp phụ huynh").is_err());
        assert_eq!(parse_amount("1.080.000"), Some(1_080_000.0));
        assert_eq!(parse_amount("1,080,000"), Some(1_080_000.0));
        assert_eq!(parse_amount("12.500,50"), Some(12_500.5));
    }

    #[test]
    fn model_values_must_be_grounded() {
        let text = "HÓA ĐƠN BÁN HÀNG\nCửa hàng Hoa Mai\nSố: 45\nNgày 7/3/2025\nTổng cộng 350.000";
        let mut inv = invoice_from_text(text).unwrap();
        assert!(inv.seller.is_empty() && inv.total == 0.0);
        let v = serde_json::json!({
            "seller": "Cửa hàng Hoa Mai", "buyer": "Công ty Bịa Đặt", "number": "45",
            "date": "2025-03-07", "total": 350000, "tax": 99999, "seller_tax": "0101010101"
        });
        merge_model_invoice(&mut inv, &v, text);
        assert_eq!(inv.seller, "Cửa hàng Hoa Mai");
        assert_eq!(inv.buyer, "", "invented buyer must be dropped");
        assert_eq!(inv.date, "2025-03-07");
        assert_eq!(inv.total, 350_000.0);
        assert_eq!(inv.tax, 0.0, "amount not in the text must be dropped");
        assert_eq!(inv.seller_tax, "", "tax code not in the text must be dropped");
    }
}
