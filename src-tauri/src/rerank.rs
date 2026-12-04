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

pub struct Query {
    terms: Vec<String>,
    pairs: Vec<(String, String)>,
    numbers: Vec<String>,
    phrase: String,
    /// Accented, lower-case syllables the user typed (for the exact-accent bonus).
    accented: Vec<String>,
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
        Query { phrase: terms.join(" "), terms, pairs, numbers, accented }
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
        let uni = self.terms.iter().filter(|t| set.contains(t.as_str())).count() as f64 / self.terms.len() as f64;
        let bi = if self.pairs.is_empty() {
            uni
        } else {
            self.pairs.iter().filter(|(a, b)| adj.contains(&(a.as_str(), b.as_str()))).count() as f64 / self.pairs.len() as f64
        };
        let joined = format!(" {} ", toks.join(" "));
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
    parts.join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;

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
