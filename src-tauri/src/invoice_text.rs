//! Hoá đơn dạng PDF / ảnh (bản thể hiện của hoá đơn điện tử, hoá đơn giấy chụp
//! lại): đọc các trường từ CHỮ (lớp chữ của PDF hoặc chữ OCR) bằng luật — chạy ở
//! cả bản Lite. Nhãn song ngữ kiểu “Ký hiệu (Serial):”, “Số (No.):”, “Ngày 05
//! tháng 11 năm 2024”, “Đơn vị bán hàng”, “Mã số thuế”, “Cộng tiền hàng”, “Tiền
//! thuế GTGT”, “Tổng tiền thanh toán”. Bản Full có thể nhờ AI điền chỗ còn trống
//! (mọi giá trị AI đưa ra phải có trong văn bản).

use crate::invoice::Invoice;
use crate::vault::plain;

use std::sync::LazyLock;
use regex::Regex;

static RE_MONEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{1,3}(?:[.,\s]\d{3})+(?:[.,]\d{1,2})?|\d{4,}").unwrap());
static RE_TAX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{10}(?:-\d{3})?|\d{12}|\d{13})\b").unwrap());
static RE_SERIES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b([0-9]?[A-Z][0-9]{2}[A-Z]{3}|[0-9]?[A-Z0-9]{2}/[0-9]{2}[A-Z])\b").unwrap());
static RE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{1,8})\b").unwrap());
static RE_DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
static RE_DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{1,2})[/.-](\d{1,2})[/.-](\d{4})\b").unwrap());

/// Fold for label matching: lower-case, no accents, single spaces.
fn fold(s: &str) -> String {
    plain(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text after the label on a line: after the last ':' (bilingual labels put the
/// English in brackets before it). Empty when the line ends at the label.
fn value_of(line: &str) -> String {
    let v = match line.rfind(':') {
        Some(i) => &line[i + 1..],
        None => "",
    };
    v.trim().trim_matches(|c: char| c == '.' || c == '-' || c == '*').trim().to_string()
}

/// Money on a line: the LAST number with ≥ 4 digits ("1.080.000", "1,080,000", "1.080.000,50").
pub fn money(line: &str) -> Option<f64> {
    let re = &*RE_MONEY;
    let m = re.find_iter(line).last()?.as_str().to_string();
    // Decimal part: a final separator followed by 1–2 digits.
    let (int, dec) = match m.rfind([',', '.']) {
        Some(i) if m.len() - i - 1 <= 2 => (&m[..i], &m[i + 1..]),
        _ => (m.as_str(), ""),
    };
    let digits: String = int.chars().filter(|c| c.is_ascii_digit()).collect();
    let v: f64 = digits.parse().ok()?;
    let d: f64 = if dec.is_empty() { 0.0 } else { format!("0.{dec}").parse().unwrap_or(0.0) };
    Some(v + d)
}

fn tax_code(line: &str) -> Option<String> {
    let re = &*RE_TAX;
    // OCR often spaces the digits of a tax code: "0 1 0 1 2 3 4 5 6 7".
    let squeezed: String = value_of(line).chars().filter(|c| !c.is_whitespace()).collect();
    re.find(&squeezed).or_else(|| re.find(line)).map(|m| m.as_str().to_string())
}

/// Parse invoice fields from extracted text. Err = does not look like an invoice.
pub fn parse_invoice_text(text: &str) -> Result<Invoice, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let folded: Vec<String> = lines.iter().map(|l| fold(l)).collect();
    let all = folded.join(" ");
    if !(all.contains("hoa don") || all.contains("invoice")) {
        return Err("Không thấy chữ “hoá đơn” trong file".into());
    }
    let mut inv = Invoice { currency: "VND".into(), ..Default::default() };
    let next_value = |i: usize| -> String {
        let v = value_of(lines[i]);
        if !v.is_empty() {
            return v;
        }
        lines.get(i + 1).map(|l| l.to_string()).unwrap_or_default()
    };
    let mut seller_at = None;
    let mut buyer_at = None;
    let mut total_explicit = false;
    for (i, f) in folded.iter().enumerate() {
        // Series “Ký hiệu (Serial): 1C24TAA” (not “Ký hiệu mẫu số”).
        if inv.series.is_empty() && f.starts_with("ky hieu") && !f.starts_with("ky hieu mau") {
            let re = &*RE_SERIES;
            if let Some(m) = re.find(&next_value(i)).or_else(|| re.find(lines[i])) {
                let s = m.as_str();
                // Circular 78: the leading digit is the form number (1 = VAT invoice).
                if s.len() == 7 && s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    inv.form = s[..1].to_string();
                    inv.series = s[1..].to_string();
                } else {
                    inv.series = s.to_string();
                }
            }
        }
        if inv.form.is_empty() && f.starts_with("mau so") {
            inv.form = value_of(lines[i]);
        }
        // Number “Số (No.): 00000123” — not “Số tài khoản”, “Số tiền”, “Số lượng”.
        if inv.number.is_empty() && (f.starts_with("so (no") || f.starts_with("so hoa don") || f == "so:" || f.starts_with("so:") || f.starts_with("so hd")) {
            let re = &*RE_NUMBER;
            if let Some(m) = re.find(&value_of(lines[i])) {
                inv.number = m.as_str().to_string();
            }
        }
        if inv.date.is_empty() && f.contains("ngay") && f.contains("thang") && f.contains("nam") {
            let re = &*RE_DIGITS;
            let after = &f[f.find("ngay").unwrap()..];
            let nums: Vec<u32> = re.find_iter(after).filter_map(|m| m.as_str().parse().ok()).collect();
            if nums.len() >= 3 && (1..=31).contains(&nums[0]) && (1..=12).contains(&nums[1]) && nums[2] >= 2000 {
                inv.date = format!("{:04}-{:02}-{:02}", nums[2], nums[1], nums[0]);
            }
        }
        if inv.date.is_empty() && (f.starts_with("ngay") || f.contains("ngay lap") || f.contains("date")) {
            let re = &*RE_DATE;
            if let Some(c) = re.captures(lines[i]) {
                inv.date = format!("{}-{:0>2}-{:0>2}", &c[3], &c[2], &c[1]);
            }
        }
        if inv.cqt_code.is_empty() && (f.contains("ma cua co quan thue") || f.contains("ma cua cqt") || f.starts_with("ma cqt")) {
            let v: String = value_of(lines[i]).chars().filter(|c| !c.is_whitespace()).collect();
            if v.len() >= 10 {
                inv.cqt_code = v;
            }
        }
        // “Người bán hàng (Ký, ghi rõ họ tên)” is the signature box, not the seller.
        let signature = f.contains("(ky") || f.contains("ky,") || f.contains("ky ghi ro") || f.contains("signature");
        if seller_at.is_none() && !signature && (f.starts_with("don vi ban hang") || f.starts_with("ten nguoi ban") || f.starts_with("nguoi ban") || f.starts_with("ten don vi ban") || f.starts_with("dvbh")) {
            let v = next_value(i);
            if !v.is_empty() {
                inv.seller = v;
                seller_at = Some(i);
            }
        }
        if buyer_at.is_none()
            && seller_at.is_some_and(|s| i > s)
            && (f.starts_with("ten don vi") || f.starts_with("ho ten nguoi mua") || f.starts_with("ten nguoi mua") || f.starts_with("don vi mua") || f.starts_with("khach hang"))
        {
            let v = value_of(lines[i]);
            if !v.is_empty() {
                inv.buyer = v;
                buyer_at = Some(i);
            }
        }
        if f.starts_with("ma so thue") || f.starts_with("mst") {
            if let Some(code) = tax_code(lines[i]) {
                if buyer_at.is_some_and(|b| i > b) {
                    if inv.buyer_tax.is_empty() {
                        inv.buyer_tax = code;
                    }
                } else if seller_at.is_some_and(|s| i > s) && inv.seller_tax.is_empty() {
                    inv.seller_tax = code;
                }
            }
        }
        let amount = || money(lines[i]).or_else(|| lines.get(i + 1).and_then(|l| money(l)));
        if inv.before_tax == 0.0 && (f.starts_with("cong tien hang") || f.contains("tien truoc thue") || f.starts_with("cong tien dien") || f.contains("thanh tien truoc thue")) {
            inv.before_tax = amount().unwrap_or(0.0);
        }
        if inv.tax == 0.0 && (f.contains("tien thue gtgt") || f.starts_with("tien thue") || f.starts_with("thue gtgt")) && !f.contains("thue suat gtgt:") {
            inv.tax = amount().unwrap_or(0.0);
        }
        // “Tổng tiền thanh toán” wins; a bare “Tổng cộng” is only a fallback, and
        // “Tổng cộng tiền hàng” is the subtotal.
        let explicit_total = f.contains("tong tien thanh toan") || f.contains("tong cong tien thanh toan") || f.contains("tong thanh toan");
        let loose_total = f.starts_with("tong cong") && !f.contains("tien hang") && !f.contains("truoc thue");
        if !total_explicit && (explicit_total || (loose_total && inv.total == 0.0)) {
            if let Some(v) = amount() {
                inv.total = v;
                total_explicit = explicit_total;
            }
        }
        if inv.before_tax == 0.0 && f.starts_with("tong cong tien hang") {
            inv.before_tax = amount().unwrap_or(0.0);
        }
    }
    if inv.seller.is_empty() || inv.total <= 0.0 {
        return Err("Không đọc ra người bán hoặc tổng tiền".into());
    }
    let mut notes = vec!["Đọc từ PDF/ảnh — nên đối chiếu với hoá đơn".to_string()];
    if inv.before_tax > 0.0 && inv.tax > 0.0 && (inv.before_tax + inv.tax - inv.total).abs() > 1.0 {
        notes.push("tiền hàng + thuế ≠ tổng, cần xem lại".into());
    }
    if inv.number.is_empty() || inv.date.is_empty() {
        notes.push("thiếu số hoặc ngày hoá đơn".into());
    }
    inv.note = notes.join("; ");
    Ok(inv)
}

/// Keep only what the model said that is really in the text, and only for
/// fields the rules left empty.
pub fn fill_from_ai(inv: &mut Invoice, ai: &Invoice, text: &str) {
    let t = fold(text);
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    let has = |s: &str| !s.trim().is_empty() && t.contains(&fold(s));
    let has_num = |v: f64| v > 0.0 && digits.contains(&format!("{v:.0}"));
    let mut filled = false;
    for (mine, theirs) in [
        (&mut inv.seller, &ai.seller),
        (&mut inv.buyer, &ai.buyer),
        (&mut inv.series, &ai.series),
        (&mut inv.number, &ai.number),
        (&mut inv.seller_tax, &ai.seller_tax),
        (&mut inv.buyer_tax, &ai.buyer_tax),
    ] {
        if mine.is_empty() && has(theirs) {
            *mine = theirs.clone();
            filled = true;
        }
    }
    if inv.date.is_empty() && ai.date.len() == 10 {
        let (y, m, d) = (&ai.date[..4], &ai.date[5..7], &ai.date[8..10]);
        let d1 = d.trim_start_matches('0');
        let m1 = m.trim_start_matches('0');
        if t.contains(y) && (t.contains(&format!("{d}/{m}/{y}")) || t.contains(&format!("{d1}/{m1}/{y}")) || (t.contains(&format!("ngay {d}")) || t.contains(&format!("ngay {d1}")))) {
            inv.date = ai.date.clone();
            filled = true;
        }
    }
    for (mine, theirs) in [(&mut inv.before_tax, ai.before_tax), (&mut inv.tax, ai.tax), (&mut inv.total, ai.total)] {
        if *mine == 0.0 && has_num(theirs) {
            *mine = theirs;
            filled = true;
        }
    }
    if filled {
        inv.note.push_str("; AI điền thêm chỗ trống");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const VAT: &str = "HÓA ĐƠN GIÁ TRỊ GIA TĂNG
(VAT INVOICE)
Ký hiệu (Serial): 1C24TAA
Số (No.): 00000123
Ngày (Date) 05 tháng (month) 11 năm (year) 2024
Mã của cơ quan thuế: 00A1B2C3D4E5F6
Đơn vị bán hàng (Seller): CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI
Mã số thuế (Tax code): 0101234567
Địa chỉ (Address): 12 Láng Hạ, Hà Nội
Số tài khoản (Account No.): 0071001234567
Họ tên người mua hàng (Buyer):
Tên đơn vị (Company name): CÔNG TY TNHH THƯƠNG MẠI MINH AN
Mã số thuế (Tax code): 0312 345 678
STT Tên hàng hoá, dịch vụ Đơn vị tính Số lượng Đơn giá Thành tiền
1 Giấy A4 Ram 50 70.000 3.500.000
Cộng tiền hàng (Total amount): 3.500.000
Thuế suất GTGT (VAT rate): 8% Tiền thuế GTGT (VAT amount): 280.000
Tổng tiền thanh toán (Total payment): 3.780.000
Số tiền viết bằng chữ: Ba triệu bảy trăm tám mươi nghìn đồng";

    #[test]
    fn reads_vat_invoice_text() {
        let i = parse_invoice_text(VAT).unwrap();
        assert_eq!((i.form.as_str(), i.series.as_str(), i.number.as_str()), ("1", "C24TAA", "00000123"));
        assert_eq!(i.date, "2024-11-05");
        assert_eq!(i.seller, "CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI");
        assert_eq!(i.seller_tax, "0101234567");
        assert_eq!(i.buyer, "CÔNG TY TNHH THƯƠNG MẠI MINH AN");
        assert_eq!(i.buyer_tax, "0312345678");
        assert_eq!((i.before_tax, i.tax, i.total), (3_500_000.0, 280_000.0, 3_780_000.0));
        assert_eq!(i.cqt_code, "00A1B2C3D4E5F6");
        assert_eq!(i.note, "Đọc từ PDF/ảnh — nên đối chiếu với hoá đơn");
    }

    #[test]
    fn reads_utility_bill_and_flags_problems() {
        let bill = std::fs::read_to_string(crate::eval::eval_dir().join("tai-lieu/hoa-don-tien-dien.md")).unwrap();
        // Not a VAT layout: no "Đơn vị bán hàng" → refuse rather than guess.
        assert!(parse_invoice_text(&bill).is_err());
        let bill = format!("Đơn vị bán hàng: Công ty Điện lực Quận 3\nMã số thuế: 0300951119-003\n{bill}");
        let i = parse_invoice_text(&bill).unwrap();
        assert_eq!(i.seller_tax, "0300951119-003");
        assert_eq!(i.total, 1_153_630.0);
        assert_eq!(i.tax, 85_454.0);
        assert_eq!(i.before_tax, 1_068_176.0);
        assert!(i.note.contains("thiếu số"), "{}", i.note);
        let wrong = VAT.replace("3.780.000", "3.980.000");
        assert!(parse_invoice_text(&wrong).unwrap().note.contains("≠ tổng"));
        assert!(parse_invoice_text("Biên bản họp quý 3").is_err());
        assert_eq!(money("Tổng: 1,080,000"), Some(1_080_000.0));
        assert_eq!(money("Total 12.500,50"), Some(12_500.5));
    }

    #[test]
    fn subtotal_and_signature_box_are_not_mistaken() {
        let t = "HOÁ ĐƠN BÁN HÀNG\nNgười bán hàng (Ký, ghi rõ họ tên)\nNguyễn Văn Ký\nĐơn vị bán hàng: CỬA HÀNG AN PHÚ\nTổng cộng tiền hàng: 1.000.000\nTiền thuế GTGT: 80.000\nTổng cộng: 1.080.000\nTổng tiền thanh toán: 1.080.000";
        let i = parse_invoice_text(t).unwrap();
        assert_eq!(i.seller, "CỬA HÀNG AN PHÚ");
        assert_eq!((i.before_tax, i.total), (1_000_000.0, 1_080_000.0));
        // A bare "Tổng cộng" still works when nothing better is written.
        let i = parse_invoice_text("Hoá đơn\nĐơn vị bán hàng: A\nTổng cộng: 250.000").unwrap();
        assert_eq!(i.total, 250_000.0);
    }

    #[test]
    fn ai_fills_only_grounded_gaps() {
        let text = VAT.replace("Số (No.): 00000123", "Số: (mờ)");
        let mut i = parse_invoice_text(&text).unwrap();
        assert!(i.number.is_empty());
        let ai = Invoice { number: "00000123".into(), buyer_tax: "9999999999".into(), seller: "Công ty khác".into(), total: 9_999_000.0, ..Default::default() };
        fill_from_ai(&mut i, &ai, &format!("{text}\nSố hoá đơn 00000123"));
        assert_eq!(i.number, "00000123", "found in text");
        assert_eq!(i.buyer_tax, "0312345678", "rules win; invented code ignored");
        assert_eq!(i.seller, "CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI");
        assert_eq!(i.total, 3_780_000.0);
        assert!(i.note.contains("AI điền"));
    }

    /// A real PDF (made with LibreOffice when present) goes through organize():
    /// text layer read, filed by month/seller, noted in Excel.
    #[test]
    fn organizes_a_real_pdf_invoice() {
        let Some(soffice) = crate::office::find_soffice() else { return };
        let d = std::env::temp_dir().join(format!("bz-invpdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let src = d.join("hoa don");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(d.join("hd-sao-mai.txt"), VAT).unwrap();
        let ok = std::process::Command::new(soffice)
            .args(["--headless", "--convert-to", "pdf", "--outdir"])
            .arg(&src)
            .arg(d.join("hd-sao-mai.txt"))
            .arg(format!("-env:UserInstallation=file://{}", d.join("lo").display()))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok || !src.join("hd-sao-mai.pdf").is_file() {
            eprintln!("bỏ qua: LibreOffice không tạo được PDF");
            return;
        }
        eprintln!("PDF thật: {}", src.join("hd-sao-mai.pdf").display());
        std::fs::write(src.join("ghi-chu.pdf"), b"%PDF-1.4 not an invoice").unwrap();
        let rep = crate::invoice::organize(&[src.clone()], &|_, _| {}).unwrap();
        assert_eq!(rep.invoices.len(), 1, "{:?}", rep.skipped);
        assert_eq!(rep.skipped.len(), 1);
        let i = &rep.invoices[0];
        assert_eq!((i.number.as_str(), i.total), ("00000123", 3_780_000.0));
        let out = std::path::PathBuf::from(&rep.out_dir).join("2024-11").join("CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI");
        assert!(out.join("2024-11-05 - CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI - C24TAA 00000123 - 3.780.000d.pdf").is_file());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn asks_local_model_for_invoice_fields() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        let h = std::thread::spawn(move || {
            let mut rq = server.incoming_requests().next().unwrap();
            let mut body = String::new();
            rq.as_reader().read_to_string(&mut body).unwrap();
            let reply = serde_json::json!({ "response": r#"{"number":"00000123","date":"2024-11-05","seller":"CÔNG TY TNHH VĂN PHÒNG PHẨM SAO MAI","total":"3.780.000","tax":280000}"# });
            rq.respond(tiny_http::Response::from_string(reply.to_string())).unwrap();
            body
        });
        let a = crate::llm::invoice_fields_at(&base, VAT, "qwen3:4b").unwrap();
        let body = h.join().unwrap();
        assert!(body.contains("\"format\":\"json\""));
        assert_eq!((a.number.as_str(), a.date.as_str(), a.total, a.tax), ("00000123", "2024-11-05", 3_780_000.0, 280_000.0));
    }
}
