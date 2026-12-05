//! Nhận diện file nhạy cảm theo NỘI DUNG (chữ trong PDF/Word, chữ OCR từ ảnh):
//! căn cước, hộ chiếu, sao kê, thẻ ngân hàng, sổ đỏ, khai sinh, bằng lái, bảng
//! lương, sổ BHXH, kết quả khám bệnh, mật khẩu. Chạy bằng luật, không cần AI.
//!
//! Mỗi loại cần HAI dấu hiệu (một cụm chữ đặc trưng + một con số đúng dạng, hoặc
//! hai cụm chữ) để tránh báo nhầm một bài báo chỉ nhắc tới "căn cước". Lý do hiện
//! cho người dùng không bao giờ in đầy đủ số giấy tờ (chỉ 3 số cuối).

use crate::vault::plain;

pub struct Hit {
    pub kind: &'static str,
    pub why: String,
}

/// Runs of digits. A number written in groups ("0792 0300 1234", "4111-1111-1111-1111",
/// "024 567 891") is joined, but only when every group has 3–5 digits and one space or dash
/// separates them. Dots are never joined: "15.230.000" is money, not an account number, and
/// two numbers that merely sit next to each other ("năm 2024, 30 người") stay apart.
fn digit_runs(raw: &str) -> Vec<String> {
    // (digits, separator that followed them)
    let mut groups: Vec<(String, Option<char>)> = Vec::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let mut g = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            g.push(chars[i]);
            i += 1;
        }
        let sep = match (chars.get(i), chars.get(i + 1)) {
            (Some(&c), Some(n)) if (c == ' ' || c == '-') && n.is_ascii_digit() => Some(c),
            _ => None,
        };
        groups.push((g, sep));
    }
    let grouped = |g: &str| (3..=5).contains(&g.len());
    let mut out = Vec::new();
    let mut k = 0;
    while k < groups.len() {
        // Extend a chain while the separator stays the same and every group looks like a block.
        let mut end = k;
        while groups[end].1.is_some()
            && end + 1 < groups.len()
            && grouped(&groups[end].0)
            && grouped(&groups[end + 1].0)
            && (end == k || groups[end].1 == groups[k].1)
        {
            end += 1;
        }
        out.push(groups[k..=end].iter().map(|g| g.0.as_str()).collect::<String>());
        k = end + 1;
    }
    out
}

/// The first number of `a..=b` digits written right after one of the `labels` (folded text).
fn number_after(t: &str, labels: &[&str], a: usize, b: usize) -> Option<String> {
    labels.iter().find_map(|l| {
        t.match_indices(l).find_map(|(i, _)| {
            let near: String = t[i + l.len()..].chars().take(40).collect();
            digit_runs(&near).into_iter().find(|r| r.len() >= a && r.len() <= b)
        })
    })
}

fn mask(n: &str) -> String {
    let tail: String = n.chars().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{} chữ số, đuôi …{tail}", n.len())
}

fn luhn(n: &str) -> bool {
    let mut sum = 0;
    for (i, c) in n.chars().rev().enumerate() {
        let mut d = c.to_digit(10).unwrap_or(0);
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    sum % 10 == 0
}

/// The matched (folded) key → how it is written in Vietnamese, for the reason line.
fn vn(k: &str) -> &str {
    match k.trim() {
        "can cuoc cong dan" => "căn cước công dân",
        "can cuoc" => "căn cước",
        "chung minh nhan dan" => "chứng minh nhân dân",
        "so dinh danh ca nhan" => "số định danh cá nhân",
        "ho chieu" => "hộ chiếu",
        "the" => "thẻ",
        "sao ke tai khoan" => "sao kê tài khoản",
        "sao ke giao dich" => "sao kê giao dịch",
        "sao ke" => "sao kê",
        "so du" => "số dư",
        "quyen su dung dat" => "quyền sử dụng đất",
        "quyen so huu nha o" => "quyền sở hữu nhà ở",
        "giay chung nhan" => "giấy chứng nhận",
        "thua dat" => "thửa đất",
        "to ban do" => "tờ bản đồ",
        "giay khai sinh" => "giấy khai sinh",
        "trich luc khai sinh" => "trích lục khai sinh",
        "giay phep lai xe" => "giấy phép lái xe",
        "phieu luong" => "phiếu lương",
        "bang luong" => "bảng lương",
        "thuc linh" => "thực lĩnh",
        "thuc nhan" => "thực nhận",
        "luong co ban" => "lương cơ bản",
        "khau tru" => "khấu trừ",
        "so bao hiem xa hoi" => "sổ bảo hiểm xã hội",
        "ma so bhxh" => "mã số BHXH",
        "ma so bao hiem xa hoi" => "mã số bảo hiểm xã hội",
        "the bao hiem y te" => "thẻ bảo hiểm y tế",
        "ma the bhyt" => "mã thẻ BHYT",
        "ket qua xet nghiem" => "kết quả xét nghiệm",
        "phieu ket qua" => "phiếu kết quả",
        "benh an" => "bệnh án",
        "don thuoc" => "đơn thuốc",
        "chan doan" => "chẩn đoán",
        "benh vien" => "bệnh viện",
        "phong kham" => "phòng khám",
        "bac si" => "bác sĩ",
        "benh nhan" => "bệnh nhân",
        "nguoi benh" => "người bệnh",
        "mat khau" => "mật khẩu",
        other => other,
    }
}

fn any<'a>(t: &str, keys: &[&'a str]) -> Option<&'a str> {
    keys.iter().find(|k| t.contains(*k)).copied().map(|k| k.trim())
}

/// Detect a sensitive document from its text (first pages are enough).
pub fn detect(text: &str) -> Option<Hit> {
    let head: String = text.chars().take(8000).collect();
    let t = format!(" {} ", plain(&head).split_whitespace().collect::<Vec<_>>().join(" "));
    let runs = digit_runs(&head);
    let with_len = |a: usize, b: usize| runs.iter().find(|r| r.len() >= a && r.len() <= b).cloned();
    let hit = |kind, why: String| Some(Hit { kind, why });

    // Passport machine-readable line (MRZ) is unmistakable.
    if head.contains("P<VNM") || head.contains("P<") && head.contains("<<<<") {
        return hit("Hộ chiếu", "Có dòng mã máy đọc của hộ chiếu (P<…)".into());
    }
    if let Some(k) = any(&t, &["can cuoc cong dan", "can cuoc", "chung minh nhan dan", "so dinh danh ca nhan", "citizen identity card"]) {
        if let Some(n) = with_len(12, 12).or_else(|| if k == "chung minh nhan dan" { with_len(9, 9) } else { None }) {
            return hit("Căn cước", format!("Có chữ “{}” và số giấy tờ ({})", vn(k), mask(&n)));
        }
    }
    if let Some(k) = any(&t, &[" ho chieu ", "passport"]) {
        let pno = head.split(|c: char| !c.is_ascii_alphanumeric()).find(|w| {
            w.len() == 8 && w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && w[1..].chars().all(|c| c.is_ascii_digit())
        });
        if let Some(p) = pno {
            return hit("Hộ chiếu", format!("Có chữ “{}” và số hộ chiếu ({})", vn(k), mask(p)));
        }
    }
    // Card number: 16 digits passing the Luhn check, near a card word.
    if let Some(k) = any(&t, &[" the ", "card", "visa", "mastercard", "napas", "jcb"]) {
        if let Some(n) = runs.iter().find(|r| r.len() == 16 && luhn(r) && !r.chars().all(|c| c == r.chars().next().unwrap())) {
            return hit("Thẻ ngân hàng", format!("Có số thẻ hợp lệ ({}) gần chữ “{}”", mask(n), vn(k)));
        }
    }
    if let Some(k) = any(&t, &["sao ke tai khoan", "sao ke giao dich", "sao ke", "account statement", "bank statement"]) {
        let acct = number_after(&t, &["so tai khoan", "so tk", " stk", "account no", "account number"], 8, 16);
        if let (Some(b), Some(n)) = (any(&t, &["so du", "balance"]), acct) {
            return hit("Sao kê ngân hàng", format!("Có chữ “{}”, “{}” và số tài khoản ({})", vn(k), vn(b), mask(&n)));
        }
    }
    if let Some(k) = any(&t, &["quyen su dung dat", "quyen so huu nha o"]) {
        if let Some(k2) = any(&t, &["giay chung nhan", "thua dat", "to ban do"]) {
            return hit("Sổ đỏ / sổ hồng", format!("Có chữ “{}” và “{}”", vn(k2), vn(k)));
        }
    }
    if let Some(k) = any(&t, &["giay khai sinh", "trich luc khai sinh", "birth certificate"]) {
        return hit("Giấy khai sinh", format!("Có chữ “{}”", vn(k)));
    }
    if let Some(k) = any(&t, &["giay phep lai xe", "driver's license", "driving licence", "driver license"]) {
        if with_len(10, 12).is_some() || t.contains("hang") || t.contains("class") {
            return hit("Bằng lái", format!("Có chữ “{}”", vn(k)));
        }
    }
    if let Some(k) = any(&t, &["phieu luong", "bang luong", "payslip", "pay slip"]) {
        if let Some(k2) = any(&t, &["thuc linh", "thuc nhan", "luong co ban", "net pay", "khau tru"]) {
            return hit("Bảng lương", format!("Có chữ “{}” và “{}”", vn(k), vn(k2)));
        }
    }
    if let Some(k) = any(&t, &["so bao hiem xa hoi", "ma so bhxh", "ma so bao hiem xa hoi", "the bao hiem y te", "ma the bhyt"]) {
        if with_len(10, 15).is_some() {
            return hit("Bảo hiểm (BHXH/BHYT)", format!("Có chữ “{}” và mã số", vn(k)));
        }
    }
    if let Some(k) = any(&t, &["ket qua xet nghiem", "phieu ket qua", "benh an", "don thuoc", "chan doan"]) {
        if let Some(k2) = any(&t, &["benh vien", "phong kham", "bac si", "benh nhan", "nguoi benh"]) {
            return hit("Hồ sơ sức khoẻ", format!("Có chữ “{}” và “{}”", vn(k), vn(k2)));
        }
    }
    // A saved password: "mật khẩu: xxxx" / "password: xxxx".
    for k in ["mat khau", "password", "pass"] {
        for (i, _) in t.match_indices(k) {
            let rest = t[i + k.len()..].trim_start();
            if let Some(v) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('=')) {
                if v.trim_start().chars().take_while(|c| !c.is_whitespace()).count() >= 4 {
                    return hit("Mật khẩu", format!("Có dòng “{}: …” ghi mật khẩu", vn(k)));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(t: &str) -> Option<&'static str> {
        detect(t).map(|h| h.kind)
    }

    #[test]
    fn finds_sensitive_documents_by_content() {
        let cccd = "CỘNG HOÀ XÃ HỘI CHỦ NGHĨA VIỆT NAM\nCĂN CƯỚC CÔNG DÂN\nCitizen Identity Card\nSố / No.: 079203001234\nHọ và tên: NGUYỄN VĂN A";
        let h = detect(cccd).unwrap();
        assert_eq!(h.kind, "Căn cước");
        assert!(!h.why.contains("079203001234") && h.why.contains("…234"), "never show the full number: {}", h.why);
        assert!(h.why.starts_with("Có chữ “căn cước công dân”"), "{}", h.why);
        assert_eq!(kind("CHỨNG MINH NHÂN DÂN\nSố 024 567 891\nHọ tên: Trần B"), Some("Căn cước"));
        assert_eq!(kind("P<VNMNGUYEN<<VAN<A<<<<<<<<<<<<<<<<<<<<<<<<<\nC1234567<8VNM9001014M3001014<<<<<<<<<<<<<<04"), Some("Hộ chiếu"));
        assert_eq!(kind("HỘ CHIẾU / PASSPORT\nSố hộ chiếu: C1234567"), Some("Hộ chiếu"));
        assert_eq!(kind("SAO KÊ TÀI KHOẢN\nSố tài khoản: 0071 0012 34567\nSố dư cuối kỳ: 15.230.000"), Some("Sao kê ngân hàng"));
        assert_eq!(kind("Thẻ Visa của tôi: 4111 1111 1111 1111 hết hạn 09/28"), Some("Thẻ ngân hàng"));
        assert_eq!(kind("Thẻ thành viên số 1234 5678 9012 3456"), None, "fails Luhn");
        assert_eq!(kind("GIẤY CHỨNG NHẬN QUYỀN SỬ DỤNG ĐẤT, QUYỀN SỞ HỮU NHÀ Ở\nThửa đất số 125, tờ bản đồ số 7"), Some("Sổ đỏ / sổ hồng"));
        assert_eq!(kind("TRÍCH LỤC KHAI SINH (BẢN SAO)\nHọ tên: Nguyễn Minh Khang"), Some("Giấy khai sinh"));
        assert_eq!(kind("PHIẾU LƯƠNG THÁNG 10/2025\nLương cơ bản: 12.000.000\nThực lĩnh: 10.850.000"), Some("Bảng lương"));
        assert_eq!(kind("PHIẾU KẾT QUẢ XÉT NGHIỆM\nBệnh viện Chợ Rẫy\nNgười bệnh: Lê C"), Some("Hồ sơ sức khoẻ"));
        assert_eq!(kind("wifi nhà: abc\nMật khẩu: matkhau123"), Some("Mật khẩu"));
        assert_eq!(kind("Mã số BHXH: 7912345678\nSổ bảo hiểm xã hội"), Some("Bảo hiểm (BHXH/BHYT)"));
        // Ordinary documents that only MENTION these words are not flagged.
        assert_eq!(kind("Bài báo: người dân có thể làm căn cước trực tuyến từ năm 2024, lệ phí 30.000 đồng."), None);
        assert_eq!(kind("Hướng dẫn làm hộ chiếu: lệ phí 200.000 đồng, 8 ngày làm việc."), None);
        assert_eq!(kind("Biên bản họp: doanh thu quý 3 đạt 18,6 tỷ; số dư công nợ 2,1 tỷ."), None);
        assert_eq!(kind("Đặt mật khẩu dài ít nhất 8 ký tự."), None);
        // A balance or two separate numbers must not pass for an account number.
        assert_eq!(kind("Sao kê chi tiêu tháng 10\nSố dư: 15.230.000 đồng, 12 345 giao dịch"), None);
        assert_eq!(kind("Sao kê: số dư 25000000"), None, "no account label");
        assert_eq!(digit_runs("15.230.000"), vec!["15", "230", "000"]);
        assert_eq!(digit_runs("năm 2024 30 người"), vec!["2024", "30"]);
        assert_eq!(digit_runs("4111 1111 1111 1111"), vec!["4111111111111111"]);
        assert_eq!(digit_runs("1234 5678-9012"), vec!["12345678", "9012"], "mixed separators stay apart");
    }
}
