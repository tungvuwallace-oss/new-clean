//! Local AI step 5: research pack — reading a paper's bibliographic details
//! (title, authors, year, journal, volume/issue/pages, DOI) WITHOUT AI, so the
//! Lite flavor can build reference lists too. The Full flavor lets the model
//! fill gaps (llm::paper_meta), and every field the model gives is checked
//! against the paper's own text.
//!
//! Tuned for Vietnamese papers as much as English ones: "Tạp chí …", "Tập 12,
//! Số 3", "tr. 15-27", "Ngày nhận bài", honorifics like "PGS.TS." / "ThS.",
//! ALL-CAPS titles.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PaperMeta {
    pub title: String,
    pub authors: Vec<String>,
    /// "2021" or "" when unknown.
    pub year: String,
    /// Journal / proceedings / (for books) series.
    pub journal: String,
    pub volume: String,
    pub issue: String,
    /// "15-27"
    pub pages: String,
    pub publisher: String,
    /// City of publication (books, theses): "Hà Nội".
    pub place: String,
    pub doi: String,
    pub url: String,
    /// "bai_bao" | "sach" | "luan_van" | "bao_cao" | "web" | "khac"
    pub kind: String,
    /// "vi" | "en" | "khac"
    pub lang: String,
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("valid regex"))
}

/// First DOI in the text, without trailing punctuation.
pub fn doi_in(text: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r"(?i)\b(10\.\d{4,9}/[^\s<>\x22]+)");
    r.captures(text)
        .map(|c| c[1].trim_end_matches(|ch: char| matches!(ch, '.' | ',' | ';' | ')' | ']' | '}')).to_string())
        .unwrap_or_default()
}

fn is_vi_char(c: char) -> bool {
    "ăâđêôơưàáảãạằắẳẵặầấẩẫậèéẻẽẹềếểễệìíỉĩịòóỏõọồốổỗộờớởỡợùúủũụừứửữựỳýỷỹỵ".contains(c.to_lowercase().next().unwrap_or(c))
}

/// "vi" when Vietnamese letters are common, else "en" for Latin text.
pub fn detect_lang(text: &str) -> String {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).take(4000).collect();
    if letters.is_empty() {
        return "khac".into();
    }
    let vi = letters.iter().filter(|c| is_vi_char(**c)).count() as f32 / letters.len() as f32;
    if vi > 0.04 {
        "vi".into()
    } else if letters.iter().filter(|c| c.is_ascii_alphabetic()).count() as f32 / letters.len() as f32 > 0.9 {
        "en".into()
    } else {
        "khac".into()
    }
}

/// Common Vietnamese family names, accent-folded.
const VN_SURNAMES: &[&str] = &[
    "nguyen", "tran", "le", "pham", "hoang", "huynh", "phan", "vu", "vo", "dang", "bui", "do", "ho", "ngo", "duong", "ly",
    "dao", "dinh", "truong", "lam", "mai", "ha", "ta", "luong", "trinh", "doan", "cao", "chu", "kieu", "thai", "to", "quach",
    "luu", "tang", "trieu", "chau", "giang", "la", "au", "hua", "ton", "khuc", "lai", "nghiem", "phung", "mac", "tong",
    "than", "tu", "kim", "hau", "diep", "vuong", "ong", "luc", "nong", "ninh", "khong", "quan", "van", "thach", "lo",
];

/// Academic titles printed before names ("PGS.TS. Nguyễn Văn A", "Dr. John Smith").
fn strip_honorifics(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(
        &R,
        r"(?i)^(?:(?:gs|pgs|ts|ths|tskh|cn|ks|bs|ncs|sv|gv|prof|dr|mr|ms|mrs|assoc)(?:\.\s*|\s+))+",
    );
    let mut t = s.trim().to_string();
    // "PGS.TS." may repeat ("PGS. TS."): strip until nothing changes.
    loop {
        let n = r.replace(&t, "").trim().to_string();
        if n == t {
            break;
        }
        t = n;
    }
    // Footnote marks after names: "Nguyễn Văn An1,2*", "John Smith†".
    t.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '*' | '†' | '‡' | ',' | ' ' | '¹' | '²' | '³' | 'ª'))
        .trim()
        .to_string()
}

fn looks_like_name(n: &str) -> bool {
    let words: Vec<&str> = n.split_whitespace().collect();
    if !(2..=5).contains(&words.len()) || n.chars().count() > 50 {
        return false;
    }
    let particles = ["van", "de", "von", "der", "da", "di", "del", "la", "le", "bin", "al"];
    words.iter().all(|w| {
        let first = w.chars().next().unwrap_or(' ');
        (first.is_uppercase() && w.chars().filter(|c| c.is_alphabetic()).count() >= 1
            && w.chars().all(|c| c.is_alphabetic() || matches!(c, '.' | '-' | '\'')))
            || particles.contains(w)
    }) && !words.iter().all(|w| w.chars().all(|c| !c.is_lowercase()) && w.len() > 3) // ALL CAPS words = heading, not a name
}

/// Split an author line into names when every piece looks like a person's name.
pub fn names_in_line(line: &str) -> Vec<String> {
    static SEP: OnceLock<Regex> = OnceLock::new();
    let sep = re(&SEP, r"(?i)\s*(?:,|;|&|\band\b|\bvà\b|\s{3,})\s*");
    let parts: Vec<String> = sep
        .split(line)
        .map(strip_honorifics)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() || parts.len() > 12 {
        return vec![];
    }
    let low = crate::vault::plain(line);
    let bad = ["tap chi", "journal", "university", "dai hoc", "truong", "khoa ", "vien ", "department", "faculty", "institute", "email", "@", "http", "tom tat", "abstract"];
    if bad.iter().any(|b| low.contains(b)) {
        return vec![];
    }
    if parts.iter().all(|p| looks_like_name(p)) {
        parts
    } else {
        vec![]
    }
}

fn is_noise_line(l: &str) -> bool {
    let low = crate::vault::plain(l);
    let raw = l.to_lowercase();
    let starts = ["tap chi", "journal", "proceedings", "ky yeu", "issn", "doi", "vol ", "volume", "tap ", "so ", "received", "accepted", "published",
        "ngay nhan", "ngay duyet", "ngay dang", "ngay chap nhan", "tom tat", "abstract", "keywords", "tu khoa", "copyright", "©", "http", "www", "trang ", "page ", "original article", "research article", "contents lists", "sciencedirect", "available online", "journal homepage", "elsevier", "springer", "creative commons", "open access", "bai bao khoa hoc", "nghien cuu khoa hoc"];
    starts.iter().any(|s| low.starts_with(s) || raw.starts_with(s))
        || raw.contains('@')
        || raw.contains("doi.org")
        || l.chars().filter(|c| c.is_alphabetic()).count() < 8
}

/// Proper names that must keep their capitals after sentence-casing a title.
const VN_PLACES: &[&str] = &[
    "việt nam", "hà nội", "hồ chí minh", "đà nẵng", "hải phòng", "cần thơ", "huế", "đồng bằng sông cửu long", "đồng bằng sông hồng",
    "tây nguyên", "đông nam á", "nam bộ", "bắc bộ", "trung bộ", "tây bắc", "asean", "covid-19", "fdi", "gdp", "esg",
];

fn cap_word(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Re-capitalize places in a lower-cased title: known names, plus the two words
/// after "tỉnh / thành phố / huyện / quận / xã / phường".
fn restore_names(s: &str) -> String {
    let mut out = s.to_string();
    for p in VN_PLACES {
        let cap = if p.len() <= 6 && p.is_ascii() { p.to_uppercase() } else { p.split(' ').map(cap_word).collect::<Vec<_>>().join(" ") };
        let cap = if *p == "covid-19" { "COVID-19".to_string() } else { cap };
        out = out.replace(p, &cap);
    }
    let words: Vec<String> = out.split(' ').map(String::from).collect();
    let mut res: Vec<String> = Vec::with_capacity(words.len());
    let mut caps_left = 0;
    for (i, w) in words.iter().enumerate() {
        let lw = w.to_lowercase();
        if caps_left > 0 && !["và", "của", "đến", "tại", "trong", "giai", "đoạn", "năm"].contains(&lw.as_str()) {
            res.push(cap_word(w));
            caps_left -= 1;
            continue;
        }
        caps_left = 0;
        res.push(w.clone());
        let two = if i > 0 { format!("{} {}", words[i - 1].to_lowercase(), lw) } else { String::new() };
        if ["tỉnh", "huyện", "quận", "xã", "phường", "tp."].contains(&lw.as_str()) || two == "thành phố" {
            caps_left = 2;
        }
    }
    res.join(" ")
}

/// "KINH TẾ SỐ VÀ TĂNG TRƯỞNG" → "Kinh tế số và tăng trưởng" (Vietnamese sentence case).
fn sentence_case(s: &str) -> String {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() < 6 || letters.iter().any(|c| c.is_lowercase()) {
        return s.to_string();
    }
    cap_word(&restore_names(&s.to_lowercase()))
}

/// ALL-CAPS journal names → "Tạp chí Khoa Học Đại Học Mở TP.HCM"; mixed case kept.
fn title_case_vi(s: &str) -> String {
    if s.chars().any(|c| c.is_lowercase()) {
        return s.to_string();
    }
    let small = ["of", "and", "the", "in", "for", "on", "và", "của"];
    let words: Vec<String> = s
        .split_whitespace()
        .enumerate()
        .map(|(i, w)| {
            let low = w.to_lowercase();
            if w.contains('.') || w.chars().filter(|c| c.is_alphabetic()).count() <= 1 {
                w.to_string() // TP.HCM, abbreviations
            } else if i > 0 && small.contains(&low.as_str()) {
                low
            } else {
                let mut c = low.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        })
        .collect();
    words.join(" ").replacen("Tạp Chí", "Tạp chí", 1).replacen("Kỷ Yếu", "Kỷ yếu", 1)
}

fn years_in(s: &str) -> Vec<u32> {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"\b(19[5-9]\d|20[0-4]\d)\b").captures_iter(s).filter_map(|c| c[1].parse().ok()).collect()
}

/// Guess the publication year: publication dates first, then "(2021)" /
/// "© 2021", then the most frequent year on the first page.
fn guess_year(head: &str) -> String {
    // 1) Journal header "(2021)" in the first lines.
    static HDR: OnceLock<Regex> = OnceLock::new();
    let top: String = head.lines().take(8).collect::<Vec<_>>().join("\n");
    if let Some(c) = re(&HDR, r"\((19[5-9]\d|20[0-4]\d)\)").captures(&top) {
        return c[1].to_string();
    }
    // 2) Publication date, then 3) acceptance/receipt date.
    let tiers: [&[&str]; 2] = [
        &["published", "available online", "ngay dang", "ngay duyet dang", "ngay xuat ban"],
        &["accepted", "received", "revised", "ngay duyet", "ngay chap nhan", "ngay nhan", "ngay sua"],
    ];
    for words in tiers {
        let mut dated: Vec<u32> = Vec::new();
        for l in head.lines().take(120) {
            let low = crate::vault::plain(l);
            if words.iter().any(|w| low.contains(w)) {
                dated.extend(years_in(l));
            }
        }
        if let Some(y) = dated.iter().max() {
            return y.to_string();
        }
    }
    static R: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = re(&R, r"(?:©\s*|\(|\bnăm\s+)(19[5-9]\d|20[0-4]\d)\)?").captures(head) {
        return c[1].to_string();
    }
    let mut ys = years_in(&head.chars().take(3000).collect::<String>());
    ys.sort_unstable();
    let mut best = (0u32, 0usize);
    let mut i = 0;
    while i < ys.len() {
        let j = ys[i..].iter().take_while(|y| **y == ys[i]).count();
        if j > best.1 || (j == best.1 && ys[i] > best.0) {
            best = (ys[i], j);
        }
        i += j;
    }
    if best.0 > 0 { best.0.to_string() } else { String::new() }
}

fn journal_bits(head: &str, m: &mut PaperMeta) {
    static VOL: OnceLock<Regex> = OnceLock::new();
    static ISS: OnceLock<Regex> = OnceLock::new();
    static PP: OnceLock<Regex> = OnceLock::new();
    let vol = re(&VOL, r"(?i)\b(?:vol(?:ume)?\.?|tập)\s*(\d{1,4})");
    let iss = re(&ISS, r"(?i)\b(?:no\.|issue|số)\s*(\d{1,4}[A-Za-z]?)");
    let pp = re(&PP, r"(?i)\b(?:pp?\.|tr(?:ang)?\.?)\s*(\d{1,5})\s*[-–—]\s*(\d{1,5})");
    let top: String = head.lines().take(60).collect::<Vec<_>>().join("\n");
    if let Some(c) = vol.captures(&top) {
        m.volume = c[1].to_string();
    }
    if let Some(c) = iss.captures(&top) {
        m.issue = c[1].to_string();
    }
    if let Some(c) = pp.captures(&top) {
        m.pages = format!("{}-{}", &c[1], &c[2]);
    }
    for l in head.lines().take(40) {
        let t = l.trim();
        let low = crate::vault::plain(t);
        if t.chars().count() > 140 {
            continue;
        }
        if low.starts_with("tap chi") || low.starts_with("journal") || low.contains(" journal of ") || low.starts_with("proceedings") || low.starts_with("ky yeu") || low.starts_with("the journal") {
            // Cut "…, Tập 12, Số 3 (2021), tr. 1-10" off the name.
            static CUT: OnceLock<Regex> = OnceLock::new();
            let cut = re(&CUT, r"(?i)[,;\-–—]?\s*(?:\bvol(?:ume)?\.?|\btập|\bsố|\bno\.|\bissue|\bissn|\(\d{4}\)|\b\d{4}\b|\bpp?\.|\btr\.).*$");
            let name = cut.replace(t, "").trim().trim_end_matches([',', ';', '-', '–']).trim().to_string();
            // Elsevier style "Journal of X 78 (2021)": the trailing number is the volume.
            static VOLEND: OnceLock<Regex> = OnceLock::new();
            let ve = re(&VOLEND, r"\s+(\d{1,4})$");
            let name = match ve.captures(&name) {
                Some(c) => {
                    if m.volume.is_empty() {
                        m.volume = c[1].to_string();
                    }
                    ve.replace(&name, "").to_string()
                }
                None => name,
            };
            if name.chars().count() >= 6 {
                m.journal = title_case_vi(&name);
                break;
            }
        }
    }
}

fn guess_kind(head: &str, m: &PaperMeta) -> String {
    let low = crate::vault::plain(&head.chars().take(4000).collect::<String>());
    if ["luan van", "luan an", "khoa luan", "thesis", "dissertation"].iter().any(|k| low.contains(k)) {
        "luan_van".into()
    } else if !m.journal.is_empty() || !m.doi.is_empty() || low.contains("abstract") || low.contains("tom tat") {
        "bai_bao".into()
    } else if low.contains("isbn") || low.contains("nha xuat ban") || low.contains("nxb") || low.contains("publisher") {
        "sach".into()
    } else if low.contains("bao cao") || low.contains("report") {
        "bao_cao".into()
    } else {
        "khac".into()
    }
}

/// Title + authors from the first lines: the first long, non-boilerplate line
/// (joined with the next one when an ALL-CAPS title wraps), then names below it.
fn title_and_authors(head: &str) -> (String, Vec<String>) {
    let lines: Vec<&str> = head.lines().map(str::trim).filter(|l| !l.is_empty()).take(45).collect();
    let mut title = String::new();
    let mut at = 0;
    for (i, l) in lines.iter().enumerate() {
        let n = l.chars().count();
        if !(12..=260).contains(&n) || is_noise_line(l) || !names_in_line(l).is_empty() {
            continue;
        }
        if l.chars().filter(|c| c.is_ascii_digit()).count() * 4 > n {
            continue;
        }
        title = l.to_string();
        at = i;
        // Wrapped title: next line in the same style (ALL CAPS, or no final dot and short).
        let caps = |s: &str| s.chars().filter(|c| c.is_alphabetic()).all(|c| !c.is_lowercase());
        while let Some(next) = lines.get(at + 1) {
            let same = (caps(&title) && caps(next) && next.chars().filter(|c| c.is_alphabetic()).count() >= 2)
                || (!title.ends_with('.') && next.chars().next().is_some_and(|c| c.is_lowercase()));
            let short_caps = caps(next) && next.chars().filter(|c| c.is_alphabetic()).count() < 8 && !next.contains('@');
            if same && (short_caps || !is_noise_line(next)) && names_in_line(next).is_empty() && title.chars().count() < 260 {
                title = format!("{title} {next}");
                at += 1;
            } else {
                break;
            }
        }
        break;
    }
    let mut authors: Vec<String> = Vec::new();
    if !title.is_empty() {
        for l in lines.iter().skip(at + 1).take(6) {
            let ns = names_in_line(l);
            if !ns.is_empty() {
                for n in ns {
                    if !authors.contains(&n) {
                        authors.push(n);
                    }
                }
            } else if !authors.is_empty() {
                break;
            }
        }
    }
    (sentence_case(title.trim()), authors)
}

/// PDF document info (Title, Author) — often right for published papers,
/// junk like "Microsoft Word - bai bao.docx" is dropped.
pub fn pdf_info(path: &Path) -> (String, Vec<String>) {
    let ok_ext = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if !ok_ext {
        return (String::new(), vec![]);
    }
    let Ok(doc) = lopdf::Document::load(path) else { return (String::new(), vec![]) };
    let info = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| match o {
            lopdf::Object::Reference(id) => doc.get_object(*id).ok(),
            other => Some(other),
        })
        .and_then(|o| o.as_dict().ok());
    let Some(info) = info else { return (String::new(), vec![]) };
    let text = |k: &[u8]| -> String {
        match info.get(k) {
            Ok(lopdf::Object::String(b, _)) => decode_pdf_string(b),
            _ => String::new(),
        }
    };
    let mut title = text(b"Title").trim().to_string();
    let tl = title.to_lowercase();
    if tl.starts_with("microsoft") || tl.ends_with(".doc") || tl.ends_with(".docx") || tl.ends_with(".pdf") || tl == "untitled" || title.chars().count() < 8 || tl.contains("paper title") {
        title.clear();
    }
    let author = text(b"Author");
    let al = author.to_lowercase();
    let authors = if al.is_empty() || al.contains("admin") || al.contains("user") || al.contains("dell") || al.contains("hp") || al.contains("microsoft") {
        vec![]
    } else {
        names_in_line(&author)
    };
    (title, authors)
}

fn decode_pdf_string(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFE && b[1] == 0xFF {
        let u: Vec<u16> = b[2..].chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else if let Ok(s) = std::str::from_utf8(b) {
        s.to_string()
    } else {
        b.iter().map(|&c| c as char).collect()
    }
}

/// Everything we can tell without AI. `head` = text of the first pages.
pub fn meta_from_text(head: &str, info: (String, Vec<String>)) -> PaperMeta {
    let mut m = PaperMeta { doi: doi_in(head), lang: detect_lang(head), ..Default::default() };
    if !m.doi.is_empty() {
        m.url = format!("https://doi.org/{}", m.doi);
    }
    let (t, a) = title_and_authors(head);
    // The PDF's own Title wins only when it really appears in the text.
    let folded = crate::vault::plain(head);
    m.title = if !info.0.is_empty() && folded.contains(&crate::vault::plain(&info.0)) { info.0 } else { t };
    m.authors = if !info.1.is_empty() { info.1 } else { a };
    m.year = guess_year(head);
    journal_bits(head, &mut m);
    m.kind = guess_kind(head, &m);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const VI: &str = "TẠP CHÍ KHOA HỌC ĐẠI HỌC MỞ TP.HCM, Tập 17, Số 3 (2022), tr. 45-58
DOI: 10.46223/HCMCOUJS.econ.vi.17.3.2050.2022.
ẢNH HƯỞNG CỦA CHUYỂN ĐỔI SỐ ĐẾN HIỆU QUẢ
HOẠT ĐỘNG CỦA DOANH NGHIỆP NHỎ VÀ VỪA
PGS.TS. Nguyễn Văn An1, ThS. Trần Thị Bích Ngọc2*
1Trường Đại học Kinh tế Quốc dân, Việt Nam
Email: ngoc.ttb@example.edu.vn
Ngày nhận bài: 12/01/2022; Ngày duyệt đăng: 20/05/2022
Tóm tắt: Nghiên cứu này đánh giá tác động của chuyển đổi số đến hiệu quả hoạt động của 312 doanh nghiệp nhỏ và vừa.";

    const EN: &str = "Journal of Asian Economics 78 (2021) 101-120
Contents lists available at ScienceDirect
Digital finance and household consumption in Vietnam
John A. Smith, Mai Lan Pham and Thomas Müller
Department of Economics, University of Somewhere
Received 3 March 2020; accepted 9 December 2020
Available online 2 January 2021
https://doi.org/10.1016/j.asieco.2021.101234.
Abstract: We study...";

    #[test]
    fn reads_vietnamese_paper_details() {
        let m = meta_from_text(VI, (String::new(), vec![]));
        assert_eq!(m.title, "Ảnh hưởng của chuyển đổi số đến hiệu quả hoạt động của doanh nghiệp nhỏ và vừa");
        assert_eq!(m.authors, vec!["Nguyễn Văn An", "Trần Thị Bích Ngọc"]);
        assert_eq!(m.year, "2022");
        assert_eq!(m.journal, "Tạp chí Khoa Học Đại Học Mở TP.HCM");
        assert_eq!((m.volume.as_str(), m.issue.as_str(), m.pages.as_str()), ("17", "3", "45-58"));
        assert_eq!(m.doi, "10.46223/HCMCOUJS.econ.vi.17.3.2050.2022");
        assert_eq!(m.lang, "vi");
        assert_eq!(m.kind, "bai_bao");
    }

    #[test]
    fn reads_english_paper_details() {
        let m = meta_from_text(EN, (String::new(), vec![]));
        assert_eq!(m.title, "Digital finance and household consumption in Vietnam");
        assert_eq!(m.authors, vec!["John A. Smith", "Mai Lan Pham", "Thomas Müller"]);
        assert_eq!(m.year, "2021");
        assert_eq!(m.doi, "10.1016/j.asieco.2021.101234");
        assert_eq!((m.journal.as_str(), m.volume.as_str()), ("Journal of Asian Economics", "78"));
        assert_eq!(m.lang, "en");
        // PDF info title is used only when it appears in the text.
        let m2 = meta_from_text(EN, ("Some other title entirely".into(), vec![]));
        assert_eq!(m2.title, "Digital finance and household consumption in Vietnam");
    }

    #[test]
    fn helpers() {
        assert_eq!(strip_honorifics("PGS. TS. Lê Thị Hà*"), "Lê Thị Hà");
        assert_eq!(strip_honorifics("Dr. Jane Doe2,3"), "Jane Doe");
        assert!(names_in_line("Khoa Kinh tế, Trường Đại học Cần Thơ").is_empty());
        assert!(names_in_line("TÓM TẮT NGHIÊN CỨU").is_empty());
        assert_eq!(decode_pdf_string(&[0xFE, 0xFF, 0x00, 0x4E, 0x1E, 0xA1]), "Nạ");
        assert_eq!(detect_lang("hello world this is english"), "en");
        assert_eq!(guess_year("Bài viết năm 2019. Số liệu 2015, 2016, 2016."), "2019");
        assert_eq!(sentence_case("NĂNG SUẤT LAO ĐỘNG TẠI TỈNH NGHỆ AN VÀ THÀNH PHỐ HỒ CHÍ MINH GIAI ĐOẠN 2015-2020"), "Năng suất lao động tại tỉnh Nghệ An và thành phố Hồ Chí Minh giai đoạn 2015-2020");
        assert_eq!(sentence_case("FDI VÀ TĂNG TRƯỞNG Ở VIỆT NAM SAU COVID-19"), "FDI và tăng trưởng ở Việt Nam sau COVID-19");
        assert_eq!(guess_year("Journal X 78 (2021) 1-9\nReceived 3 March 2020; accepted 9 December 2020"), "2021");
        assert_eq!(doi_in("xem https://doi.org/10.1000/xyz123)."), "10.1000/xyz123");
    }
}

/// Manual check on real PDFs: BZ_PAPERS="a.pdf:b.pdf" cargo test --lib real_pdfs -- --ignored --nocapture
#[cfg(test)]
#[test]
#[ignore]
fn real_pdfs() {
    for p in std::env::var("BZ_PAPERS").unwrap_or_default().split(':').filter(|s| !s.is_empty()) {
        let ex = crate::extract::extract_text(p);
        let head: String = ex.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n").chars().take(6000).collect();
        let m = meta_from_text(&head, pdf_info(Path::new(p)));
        println!("{p}\n{m:#?}");
    }
}
