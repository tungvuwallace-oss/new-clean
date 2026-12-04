//! Local AI step 6: re-ranking search results for Vietnamese (both flavors).
//!
//! Vietnamese words are made of several syllables ("hợp đồng", "thuê nhà"),
//! so matching single syllables over-rewards passages that merely share common
//! syllables. The re-ranker scores each candidate passage by:
//!  - how many of the query's meaningful syllables it contains,
//!  - how many of the query's adjacent syllable PAIRS it contains (≈ words),
//!  - the whole query appearing as a phrase,
//!  - numbers / codes in the query appearing exactly ("Điều 5", "8.000.000"),
//!  - exact accented matches when the user typed accents ("bán" ≠ "bàn"),
//! all accent-insensitive, and blends that with the fused retrieval score.

use std::collections::HashSet;

/// Folded function words (accent-free), never counted as evidence.
const STOP: &[&str] = &[
    "tim", "toi", "minh", "ban", "file", "tep", "tai", "lieu", "ve", "cua", "cho", "la", "va", "cac", "nhung", "mot", "nay", "do",
    "co", "duoc", "trong", "voi", "hay", "hoac", "nao", "gi", "o", "tren", "duoi", "ra", "cai", "su", "thi", "ma", "de", "khi", "tu",
    "theo", "giup", "hoi", "bao", "nhieu", "the", "a", "an", "of", "for", "to", "in", "on", "and", "or", "is", "are", "my", "me",
    "find", "about", "with", "this", "that", "please", "show", "what", "how",
];

/// "8.000.000" / "12,5" → "8000000" / "125": one token per number.
/// The same function words as typed with accents.
const STOP_ACCENTED: &[&str] = &[
    "tìm", "tôi", "mình", "bạn", "tệp", "tài", "liệu", "về", "của", "cho", "là", "và", "các", "những", "một", "này", "đó", "có",
    "được", "trong", "với", "hay", "hoặc", "nào", "gì", "ở", "trên", "dưới", "ra", "cái", "sự", "thì", "mà", "để", "khi", "từ",
    "theo", "giúp", "hỏi", "bao", "nhiêu", "hãy",
];

fn join_numbers(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, ch) in c.iter().enumerate() {
        if (*ch == '.' || *ch == ',') && i > 0 && i + 1 < c.len() && c[i - 1].is_ascii_digit() && c[i + 1].is_ascii_digit() {
            continue;
        }
        out.push(*ch);
    }
    out
}

fn fold(s: &str) -> String {
    crate::vault::plain(&join_numbers(s))
}

fn tokens(folded: &str) -> Vec<String> {
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// Everyday words and short forms → how documents write them (folded).
/// Kept general (office, money, papers, school) — not tuned to one file.
const SYNONYMS: &[(&str, &[&str])] = &[
    ("duoi viec", &["sa thai", "cham dut hop dong"]),
    ("nghi khong phep", &["tu y bo viec", "tu y nghi", "nghi khong ly do"]),
    ("cho nghi viec", &["sa thai", "cham dut hop dong"]),
    ("bi duoi", &["sa thai"]),
    ("cuoi vo", &["ket hon"]),
    ("cuoi chong", &["ket hon"]),
    ("lay vo", &["ket hon"]),
    ("lay chong", &["ket hon"]),
    ("dam cuoi", &["ket hon"]),
    ("laptop", &["may tinh xach tay"]),
    ("vat", &["gtgt", "gia tri gia tang"]),
    ("gtgt", &["vat"]),
    ("luong thang 13", &["luong thu 13"]),
    ("tien com", &["tien an"]),
    ("com trua", &["an trua"]),
    ("tien coc", &["dat coc"]),
    ("doi no", &["thu hoi cong no", "cong no"]),
    ("no qua han", &["cong no qua han"]),
    ("gen z", &["the he z"]),
    ("so dien", &["kwh", "dien nang tieu thu"]),
    ("cccd", &["can cuoc cong dan", "can cuoc"]),
    ("cmnd", &["chung minh nhan dan"]),
    ("bhxh", &["bao hiem xa hoi"]),
    ("bhyt", &["bao hiem y te"]),
    ("mst", &["ma so thue"]),
    ("stk", &["so tai khoan"]),
    ("sdt", &["so dien thoai"]),
    ("hd", &["hop dong", "hoa don"]),
    ("hdld", &["hop dong lao dong"]),
    ("tphcm", &["ho chi minh", "tp hcm"]),
    ("sai gon", &["ho chi minh", "tp hcm"]),
    ("ha noi", &["hn"]),
    ("lam ngoai gio", &["lam them gio"]),
    ("tang ca", &["lam them gio"]),
    ("nghi le", &["ngay le"]),
    ("het han", &["thoi han", "hieu luc"]),
    ("di tre", &["di muon"]),
    ("quy 1", &["quy i"]),
    ("quy 2", &["quy ii"]),
    ("quy 3", &["quy iii"]),
    ("quy 4", &["quy iv"]),
    ("chu nha", &["ben cho thue", "ben a"]),
    ("nguoi thue", &["ben thue", "ben b"]),
    ("bac si", &["bs"]),
    ("dien thoai", &["dt"]),
];

/// The query asks for a percentage ("bao nhiêu phần trăm", "%").
fn wants_percent(folded_q: &str) -> bool {
    folded_q.contains("phan tram") || folded_q.contains('%')
}

pub struct Query {
    terms: Vec<String>,
    pairs: Vec<(String, String)>,
    numbers: Vec<String>,
    phrase: String,
    /// Accented, lower-case syllables the user typed (for the exact-accent bonus).
    accented: Vec<String>,
    /// (query terms a synonym stands for, how documents may write it).
    syn: Vec<(Vec<String>, Vec<String>)>,
    percent: bool,
}

impl Query {
    pub fn new(q: &str) -> Query {
        // Judge each syllable as the user typed it: "bạn" (you) is noise, but
        // "bàn" (table) and "bán" (sell) are meaningful although all fold to "ban".
        let lower: Vec<String> = join_numbers(&q.to_lowercase())
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect();
        let is_stop = |w: &str| {
            let f = crate::vault::plain(w);
            if w.is_ascii() { STOP.contains(&f.as_str()) } else { STOP_ACCENTED.contains(&w) }
        };
        let keep = |w: &&String| !is_stop(w) && (w.chars().count() >= 2 || w.chars().all(|c| c.is_ascii_digit()));
        let chosen: Vec<&String> = if lower.iter().any(|w| keep(&w)) { lower.iter().filter(keep).collect() } else { lower.iter().collect() };
        let terms: Vec<String> = chosen.iter().map(|w| crate::vault::plain(w)).collect();
        let accented = chosen.iter().filter(|w| !w.is_ascii()).map(|w| w.to_string()).collect();
        let pairs = terms.windows(2).map(|w| (w[0].clone(), w[1].clone())).collect();
        let numbers = terms.iter().filter(|t| t.chars().any(|c| c.is_ascii_digit())).cloned().collect();
        let all = format!(" {} ", tokens(&fold(q)).join(" "));
        let syn = SYNONYMS
            .iter()
            .filter(|(k, _)| all.contains(&format!(" {k} ")))
            .map(|(k, alts)| {
                let ks: Vec<String> = k.split(' ').map(String::from).filter(|w| terms.contains(w)).collect();
                (ks, alts.iter().map(|a| a.to_string()).collect())
            })
            .collect();
        Query { phrase: terms.join(" "), terms, pairs, numbers, accented, syn, percent: wants_percent(&fold(q)) }
    }

    /// Extra FTS phrases for synonyms ("sa thai" for "đuổi việc").
    pub fn synonym_phrases(&self) -> Vec<String> {
        self.syn.iter().flat_map(|(_, a)| a.iter().cloned()).collect()
    }

    /// 0..=1 — how well a passage answers the query by its words alone.
    pub fn score(&self, text: &str) -> f64 {
        if self.terms.is_empty() {
            return 0.0;
        }
        let folded = fold(text);
        let toks = tokens(&folded);
        let set: HashSet<&str> = toks.iter().map(String::as_str).collect();
        let adj: HashSet<(&str, &str)> = toks.windows(2).map(|w| (w[0].as_str(), w[1].as_str())).collect();
        let joined = format!(" {} ", toks.join(" "));
        // A synonym found in the passage counts for the query words it stands for.
        let mut covered: HashSet<&str> = HashSet::new();
        // "phần trăm" is written "%" in documents.
        if self.percent && text.contains('%') {
            covered.extend(["phan", "tram"]);
        }
        for (ks, alts) in &self.syn {
            if alts.iter().any(|a| joined.contains(&format!(" {a} "))) {
                covered.extend(ks.iter().map(String::as_str));
            }
        }
        let uni = self.terms.iter().filter(|t| set.contains(t.as_str()) || covered.contains(t.as_str())).count() as f64 / self.terms.len() as f64;
        // A covered synonym also stands in for the word pairs it replaces.
        let bi = if self.pairs.is_empty() {
            uni
        } else {
            self.pairs
                .iter()
                .filter(|(a, b)| adj.contains(&(a.as_str(), b.as_str())) || (covered.contains(a.as_str()) && covered.contains(b.as_str())))
                .count() as f64
                / self.pairs.len() as f64
        };
        let phrase = if self.terms.len() >= 2 && joined.contains(&format!(" {} ", self.phrase)) { 1.0 } else { 0.0 };
        let nums = if self.numbers.is_empty() {
            1.0
        } else {
            self.numbers.iter().filter(|n| set.contains(n.as_str())).count() as f64 / self.numbers.len() as f64
        };
        let accent = if self.accented.is_empty() {
            0.0
        } else {
            let low = text.to_lowercase();
            let words: HashSet<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
            self.accented.iter().filter(|w| words.contains(w.as_str())).count() as f64 / self.accented.len() as f64
        };
        let s = 0.35 * uni + 0.30 * bi + 0.15 * phrase + 0.12 * nums + 0.08 * accent;

        // A passage missing a number the user asked for is rarely the answer.
        if !self.numbers.is_empty() && nums == 0.0 { s * 0.6 } else { s }
    }
}

/// New order for `items` = (fused retrieval score, passage text): half the
/// normalised fused score, half the lexical score. Returns (index, final score).
pub fn rerank(query: &str, items: &[(f64, &str)]) -> Vec<(usize, f64)> {
    let q = Query::new(query);
    let top = items.iter().map(|x| x.0).fold(0.0f64, f64::max);
    let mut out: Vec<(usize, f64)> = items
        .iter()
        .enumerate()
        .map(|(i, (fused, text))| {
            let f = if top > 0.0 { fused / top } else { 0.0 };
            (i, 0.5 * f + 0.5 * q.score(text))
        })
        .collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    out
}

/// FTS5 MATCH query over the folded keyword index. Number groups become
/// phrases ("8.000.000" → "8 000 000"); other syllables get a prefix wildcard.
pub fn fts_query(q: &str) -> String {
    let query = Query::new(q);
    let mut parts: Vec<String> = Vec::new();
    for w in q.split_whitespace() {
        // The index stores plain() text, where "8.000.000" became "8 000 000".
        let ts = tokens(&crate::vault::plain(w));
        if ts.is_empty() {
            continue;
        }
        let p = if ts.len() > 1 && ts.iter().all(|t| t.chars().all(|c| c.is_ascii_digit())) {
            format!("\"{}\"", ts.join(" "))
        } else {
            let keep: Vec<&String> = ts.iter().filter(|t| query.terms.contains(t) || query.terms.contains(&join_numbers(w).to_lowercase())).collect();
            if keep.is_empty() {
                continue;
            }
            keep.iter().map(|t| format!("\"{t}\"*")).collect::<Vec<_>>().join(" OR ")
        };
        if !parts.contains(&p) {
            parts.push(p);
        }
    }
    for a in query.synonym_phrases() {
        let p = format!("\"{a}\"");
        if !parts.contains(&p) {
            parts.push(p);
        }
    }
    parts.join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_words_and_percent_find_formal_wording() {
        let q = "Nghỉ không phép bao nhiêu ngày thì bị đuổi việc?";
        let formal = "Tự ý bỏ việc 5 ngày cộng dồn trong 30 ngày thì bị xử lý kỷ luật sa thải.";
        let other = "Nghỉ phép năm 12 ngày; xin nghỉ phép trước 3 ngày.";
        assert_eq!(rerank(q, &[(1.0, other), (0.9, formal)])[0].0, 1);
        assert!(fts_query(q).contains("\"sa thai\""), "{}", fts_query(q));
        let q = "Từ năm thứ hai giá thuê được tăng tối đa bao nhiêu phần trăm?";
        let pct = "Giá thuê giữ nguyên 12 tháng đầu; từ tháng thứ 13 có thể tăng nhưng không quá 5%.";
        let no = "Giá thuê là 8.000.000 đồng/tháng, thanh toán 3 tháng một lần.";
        assert_eq!(rerank(q, &[(1.0, no), (0.9, pct)])[0].0, 1);
        // Short forms: CCCD, MST.
        assert!(Query::new("số cccd").score("Số căn cước công dân: 0792…") > Query::new("số cccd").score("Số điện thoại: 0903…"));
        assert!(fts_query("mst cong ty").contains("\"ma so thue\""));
        // Keys match whole words only: "hdld" is not "hd".
        assert_eq!(Query::new("mẫu hdld").synonym_phrases(), vec!["hop dong lao dong".to_string()]);
        assert!(Query::new("cây tre xanh").synonym_phrases().is_empty());
    }

    #[test]
    fn whole_words_beat_shared_syllables() {
        let q = "hop dong thue nha";
        let good = "Điều 1. Hợp đồng thuê nhà ở tại số 5 Lê Lợi, giá thuê 8.000.000 đồng.";
        let noisy = "Nhà máy ký hợp tác; đồng thời công ty thuê thêm nhân sự.";
        let r = rerank(q, &[(1.0, noisy), (0.9, good)]);
        assert_eq!(r[0].0, 1, "{r:?}");
        let qq = Query::new(q);
        assert!(qq.score(good) > 0.9 && qq.score(noisy) < 0.5, "{} {}", qq.score(good), qq.score(noisy));
    }

    #[test]
    fn numbers_and_accents_matter() {
        let r = rerank("giá thuê 9.500.000", &[(1.0, "Giá thuê 8.000.000 đồng/tháng"), (0.8, "Giá thuê mới là 9.500.000 đồng/tháng")]);
        assert_eq!(r[0].0, 1, "the passage with the asked number wins: {r:?}");
        // Typed with accents: "bàn" (table) beats "bán" (sell) — both fold to "ban".
        let r = rerank("mua bàn làm việc", &[(1.0, "Hợp đồng mua bán nhà"), (1.0, "Báo giá mua bàn làm việc gỗ")]);
        assert_eq!(r[0].0, 1, "{r:?}");
    }

    #[test]
    fn fts_query_is_folded() {
        assert_eq!(fts_query("Tìm hợp đồng thuê nhà"), "\"hop\"* OR \"dong\"* OR \"thue\"* OR \"nha\"*");
        assert_eq!(fts_query("giá 8.000.000"), "\"gia\"* OR \"8 000 000\"");
        assert_eq!(fts_query("của và"), "\"cua\"* OR \"va\"*", "all stopwords → keep them");
    }
}
