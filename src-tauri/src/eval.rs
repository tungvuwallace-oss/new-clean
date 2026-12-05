//! Bộ đo chất lượng (eval): tài liệu mẫu + câu hỏi tiếng Việt trong `../eval/`.
//!
//! - `eval_search` (chạy cùng `cargo test`): đo phần TÌM KIẾM — đoạn đúng có lọt
//!   vào top 1 / 3 / 5 không, theo từng loại câu hỏi (đúng từ, gõ không dấu, diễn
//!   đạt khác, con số, viết tắt, hỏi tiếng Việt về tài liệu tiếng Anh). Bản Lite
//!   đo từ khoá; bản Full đặt `BZ_EVAL_VECTOR=1` để đo cả vector. Ghi báo cáo vào
//!   `eval/ket-qua/` và báo lỗi nếu điểm tụt dưới mức chuẩn.
//! - `eval_answers` (#[ignore], cần Ollama): đo phần TRẢ LỜI — đúng ý, biết nói
//!   "không có thông tin", và không bịa con số.

use crate::{chunk, llm, retrieve_scored, store};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Deserialize, Clone)]
pub struct Question {
    pub id: u32,
    pub hoi: String,
    pub loai: String,
    pub tai_lieu: Option<String>,
    pub chua: Vec<String>,
    /// Each group: the answer must contain at least one of its strings.
    pub dap_an: Vec<Vec<String>>,
}

pub fn eval_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../eval")
}

/// Accent-free, number-joined, single-spaced text for "contains" checks.
pub fn norm(s: &str) -> String {
    let mut joined = String::new();
    let c: Vec<char> = s.chars().collect();
    for (i, ch) in c.iter().enumerate() {
        if (*ch == '.' || *ch == ',') && i > 0 && i + 1 < c.len() && c[i - 1].is_ascii_digit() && c[i + 1].is_ascii_digit() {
            continue;
        }
        joined.push(*ch);
    }
    crate::vault::plain(&joined).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn questions() -> Vec<Question> {
    serde_json::from_str(&std::fs::read_to_string(eval_dir().join("cau-hoi.json")).unwrap()).unwrap()
}

/// Split a sample file on "=== Trang N ===" lines into page blocks.
fn blocks(text: &str) -> Vec<chunk::InBlock> {
    let mut out = Vec::new();
    let mut page = 1u32;
    let mut cur = String::new();
    let flush = |cur: &mut String, page: u32, out: &mut Vec<chunk::InBlock>| {
        if !cur.trim().is_empty() {
            out.push(chunk::InBlock { text: cur.trim().to_string(), locator: format!("Trang {page}"), page: Some(page) });
        }
        cur.clear();
    };
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("=== Trang ").and_then(|r| r.strip_suffix(" ===")) {
            flush(&mut cur, page, &mut out);
            page = n.trim().parse().unwrap_or(page);
        } else {
            cur.push_str(line);
            cur.push('\n');
        }
    }
    flush(&mut cur, page, &mut out);
    out
}

/// Build a fresh index of the sample documents. With `embed`, vectors too.
pub fn build_index(tag: &str, embed: Option<&dyn Fn(&[String]) -> Vec<Vec<f32>>>) -> rusqlite::Connection {
    let dir = std::env::temp_dir().join(format!("bz_eval_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = store::open_index(dir.join("i.db").to_str().unwrap()).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(eval_dir().join("tai-lieu")).unwrap().flatten().map(|e| e.path()).collect();
    files.sort();
    for p in files {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let chunks = chunk::chunk_parent_child(&blocks(&std::fs::read_to_string(&p).unwrap()));
        let meta = store::DocMeta { path: p.to_string_lossy().into(), name, ext: "md".into(), size: 1, mtime: 1 };
        match embed {
            Some(f) => {
                let vecs = f(&chunks.iter().map(|c| c.text.clone()).collect::<Vec<_>>());
                store::index_document(&mut c, &meta, &chunks, &vecs, 1).unwrap();
            }
            None => {
                store::index_document_text(&mut c, &meta, &chunks, 1).unwrap();
            }
        }
    }
    c
}

#[derive(Default, Clone, Copy)]
struct Tally {
    n: u32,
    top1: u32,
    top3: u32,
    top5: u32,
    doc5: u32,
    rr: f64,
}

impl Tally {
    fn add(&mut self, rank: Option<usize>, doc_rank: Option<usize>) {
        self.n += 1;
        if let Some(r) = rank {
            self.top1 += (r == 0) as u32;
            self.top3 += (r < 3) as u32;
            self.top5 += (r < 5) as u32;
            self.rr += 1.0 / (r as f64 + 1.0);
        }
        self.doc5 += doc_rank.is_some_and(|r| r < 5) as u32;
    }
    fn pct(x: u32, n: u32) -> f64 {
        if n == 0 { 0.0 } else { 100.0 * x as f64 / n as f64 }
    }
}

const LOAI: &[(&str, &str)] = &[
    ("dung-tu", "Hỏi đúng từ trong tài liệu"),
    ("khong-dau", "Gõ không dấu"),
    ("dien-dat-khac", "Diễn đạt khác tài liệu"),
    ("con-so", "Hỏi con số, ngày, tiền"),
    ("viet-tat", "Viết tắt (HĐ, VAT, quý 3…)"),
    ("tieng-anh", "Hỏi tiếng Việt, tài liệu tiếng Anh"),
];

pub struct SearchReport {
    pub top1: f64,
    pub top5: f64,
    pub doc5: f64,
    pub mrr: f64,
}

/// Run every answerable question against `db`; write a Markdown report.
pub fn run_search(db: &rusqlite::Connection, qemb: &dyn Fn(&str) -> Option<Vec<f32>>, mode: &str) -> SearchReport {
    let qs = questions();
    let mut all = Tally::default();
    let mut by: BTreeMap<String, Tally> = BTreeMap::new();
    let mut misses = Vec::new();
    for q in qs.iter().filter(|q| q.tai_lieu.is_some()) {
        let want_doc = q.tai_lieu.as_deref().unwrap();
        let e = qemb(&q.hoi);
        let hits = retrieve_scored(db, e.as_deref(), &q.hoi, 10, None);
        let rank = hits.iter().position(|(_, h)| {
            let t = norm(&format!("{} {}", h.text, h.parent_text));
            h.doc_name == want_doc && q.chua.iter().all(|c| t.contains(&norm(c)))
        });
        let doc_rank = hits.iter().position(|(_, h)| h.doc_name == want_doc);
        all.add(rank, doc_rank);
        by.entry(q.loai.clone()).or_default().add(rank, doc_rank);
        if rank.is_none_or(|r| r >= 3) {
            let got = hits.first().map(|(_, h)| format!("{} · {}", h.doc_name, h.locator)).unwrap_or_else(|| "(không ra gì)".into());
            misses.push(format!(
                "| {} | {} | {} | {} | {} |",
                q.id,
                q.hoi,
                q.loai,
                rank.map(|r| format!("hạng {}", r + 1)).unwrap_or_else(|| "ngoài top 10".into()),
                got
            ));
        }
    }
    let p = Tally::pct;
    let mut md = format!(
        "# Kết quả đo tìm kiếm — {mode}\n\n\
         Tự sinh bởi `cargo test eval_search` trên {} tài liệu mẫu trong `eval/tai-lieu/`. \
         “Đúng đoạn” = đoạn trả về thuộc đúng tài liệu và chứa câu trả lời.\n\n\
         | Loại câu hỏi | Số câu | Đúng đoạn ở hạng 1 | Trong top 3 | Trong top 5 | Đúng tài liệu (top 5) |\n|---|---|---|---|---|---|\n",
        std::fs::read_dir(eval_dir().join("tai-lieu")).map(|d| d.count()).unwrap_or(0)
    );
    for (k, label) in LOAI {
        if let Some(t) = by.get(*k) {
            md.push_str(&format!("| {label} | {} | {:.0}% | {:.0}% | {:.0}% | {:.0}% |\n", t.n, p(t.top1, t.n), p(t.top3, t.n), p(t.top5, t.n), p(t.doc5, t.n)));
        }
    }
    let mrr = all.rr / all.n.max(1) as f64;
    md.push_str(&format!(
        "| **Tất cả** | **{}** | **{:.0}%** | **{:.0}%** | **{:.0}%** | **{:.0}%** |\n\nMRR (điểm thứ hạng trung bình, 1 = luôn đúng hạng 1): **{:.2}**\n\n",
        all.n, p(all.top1, all.n), p(all.top3, all.n), p(all.top5, all.n), p(all.doc5, all.n), mrr
    ));
    if !misses.is_empty() {
        md.push_str("## Câu chưa tốt (đoạn đúng không nằm trong top 3)\n\n| # | Câu hỏi | Loại | Đoạn đúng | Kết quả đầu tiên |\n|---|---|---|---|---|\n");
        md.push_str(&misses.join("\n"));
        md.push('\n');
    }
    let out = eval_dir().join("ket-qua");
    std::fs::create_dir_all(&out).ok();
    std::fs::write(out.join(format!("tim-kiem-{mode}.md")), &md).unwrap();
    println!("{md}");
    SearchReport { top1: p(all.top1, all.n), top5: p(all.top5, all.n), doc5: p(all.doc5, all.n), mrr }
}

/// Numbers (2+ digits) in `answer` that appear nowhere in `contexts`.
pub fn invented_numbers(answer: &str, contexts: &str) -> Vec<String> {
    let ctx = norm(contexts).replace(' ', "");
    let a = norm(answer);
    a.split(|c: char| !c.is_ascii_digit())
        .filter(|n| n.len() >= 2)
        .filter(|n| !ctx.contains(*n))
        .map(String::from)
        .collect()
}

/// Does `answer` satisfy every any-of group?
pub fn answer_ok(answer: &str, q: &Question) -> bool {
    let a = norm(answer);
    if q.tai_lieu.is_none() {
        return a.contains("khong co thong tin") || a.contains("khong de cap") || a.contains("khong tim thay");
    }
    q.dap_an.iter().all(|g| g.iter().any(|s| a.contains(&norm(s))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_set_is_consistent() {
        let qs = questions();
        assert!(qs.len() >= 50, "at least 50 questions");
        for q in &qs {
            if let Some(d) = &q.tai_lieu {
                let t = norm(&std::fs::read_to_string(eval_dir().join("tai-lieu").join(d)).unwrap());
                for c in &q.chua {
                    assert!(t.contains(&norm(c)), "câu {}: “{c}” không có trong {d}", q.id);
                }
                assert!(!q.dap_an.is_empty(), "câu {} thiếu đáp án", q.id);
            }
        }
        assert_eq!(invented_numbers("Giá 8.000.000 đồng, cọc 3 tháng, phí 250.000", "giá thuê 8.000.000 đồng/tháng, cọc 3 tháng"), vec!["250000"]);
        let q = Question { id: 0, hoi: String::new(), loai: String::new(), tai_lieu: Some("x".into()), chua: vec![], dap_an: vec![vec!["8.000.000".into(), "8 triệu".into()]] };
        assert!(answer_ok("Giá thuê là 8 triệu đồng mỗi tháng.", &q));
        assert!(answer_ok("Giá thuê là 8.000.000 đồng.", &q));
        assert!(!answer_ok("Giá thuê là 9 triệu.", &q));
    }

    /// Keyword-only search (Lite, and Full before vectors are ready).
    #[test]
    fn eval_search() {
        let db = build_index("kw", None);
        let r = run_search(&db, &|_| None, "tu-khoa");
        // Regression guard: measured baseline minus a small margin.
        assert!(r.top5 >= MIN_TOP5_KEYWORD, "top 5 tụt còn {:.0}%", r.top5);
        assert!(r.doc5 >= MIN_DOC5_KEYWORD, "đúng tài liệu top 5 tụt còn {:.0}%", r.doc5);
        let _ = (r.top1, r.mrr);
    }

    /// Session scope is applied before the caps: a session holding one document still
    /// finds it for a generic query that matches many other documents better.
    #[test]
    fn session_scope_filters_before_cutting() {
        let db = build_index("scope", None);
        let docs: Vec<(i64, String)> = {
            let mut st = db.prepare("SELECT id, name FROM documents ORDER BY id").unwrap();
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().flatten().collect()
        };
        assert!(docs.len() >= 5);
        for (id, name) in &docs {
            let allow: std::collections::HashSet<i64> = [*id].into();
            let hits = retrieve_scored(&db, None, "số tiền ngày tháng năm filter", 5, Some(&allow));
            assert!(hits.iter().all(|(_, h)| h.doc_id == *id), "{name}: leaked another document");
            assert!(!hits.is_empty(), "{name}: its own chunks were cut by other documents");
        }
    }

    /// Full flavor: keyword + vector. Run on a machine with the embedding model:
    /// BZ_EVAL_VECTOR=1 cargo test --lib eval_search_vector -- --ignored --nocapture
    #[cfg(feature = "ai")]
    #[test]
    #[ignore]
    fn eval_search_vector() {
        let dir = std::env::var("BZ_MODEL_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("bz_eval_models"));
        let em = crate::embed::Embedder::new(dir).expect("tải mô hình vector");
        let db = build_index("vec", Some(&|t: &[String]| em.embed_passages(t).unwrap()));
        let r = run_search(&db, &|q| em.embed_query(q).ok(), "tu-khoa-va-vector");
        assert!(r.top5 >= MIN_TOP5_KEYWORD, "vector không được kém hơn từ khoá: {:.0}%", r.top5);
    }

    /// Answers from a local model. Needs Ollama running:
    /// BZ_EVAL_MODEL=qwen3:4b cargo test --lib eval_answers -- --ignored --nocapture
    #[test]
    #[ignore]
    fn eval_answers() {
        let model = std::env::var("BZ_EVAL_MODEL").unwrap_or_else(|_| "qwen3:4b".into());
        let base = std::env::var("BZ_OLLAMA").unwrap_or_else(|_| "http://127.0.0.1:11434".into());
        let db = build_index("ans", None);
        let mut rows = Vec::new();
        let (mut ok, mut ok_no, mut n_no, mut invented, mut n) = (0, 0, 0, 0, 0);
        for q in questions() {
            let hits = retrieve_scored(&db, None, &q.hoi, 5, None);
            let ctx: Vec<llm::ContextItem> = hits
                .iter()
                .map(|(_, h)| llm::ContextItem { text: if h.parent_text.is_empty() { h.text.clone() } else { h.parent_text.clone() }, source: h.doc_name.clone() })
                .collect();
            let all_ctx: String = ctx.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");
            let ans = llm::generate_at(&base, &model, &llm::answer_prompt(&q.hoi, &ctx, "", ""), false, 0.1)
                .map(|a| llm::clean_answer(&a))
                .unwrap_or_else(|e| panic!("Ollama: {e}"));
            let good = answer_ok(&ans, &q);
            let bad_nums = invented_numbers(&ans, &all_ctx);
            n += 1;
            if q.tai_lieu.is_none() {
                n_no += 1;
                ok_no += good as u32;
            } else {
                ok += good as u32;
            }
            invented += (!bad_nums.is_empty()) as u32;
            if !good || !bad_nums.is_empty() {
                rows.push(format!(
                    "| {} | {} | {} | {} |",
                    q.id,
                    q.hoi,
                    ans.replace('\n', " ").chars().take(220).collect::<String>(),
                    if bad_nums.is_empty() { "sai / thiếu ý".to_string() } else { format!("số không có trong tài liệu: {}", bad_nums.join(", ")) }
                ));
            }
        }
        let n_yes = n - n_no;
        let md = format!(
            "# Kết quả đo câu trả lời — {model}\n\nTìm bằng từ khoá (5 đoạn), trả lời bằng prompt của app.\n\n\
             | Chỉ số | Kết quả |\n|---|---|\n\
             | Trả lời đúng ý (câu có đáp án) | {ok}/{n_yes} ({:.0}%) |\n\
             | Biết nói “không có thông tin” (câu không có trong tài liệu) | {ok_no}/{n_no} |\n\
             | Câu trả lời có con số không có trong tài liệu | {invented}/{n} |\n\n\
             ## Câu cần xem lại\n\n| # | Câu hỏi | Trả lời | Vấn đề |\n|---|---|---|---|\n{}\n",
            100.0 * ok as f64 / n_yes.max(1) as f64,
            rows.join("\n")
        );
        let out = eval_dir().join("ket-qua");
        std::fs::create_dir_all(&out).ok();
        std::fs::write(out.join(format!("tra-loi-{}.md", model.replace([':', '/'], "-"))), &md).unwrap();
        println!("{md}");
    }
}

/// Baselines measured on the sample set (keyword-only), minus ~5 points.
const MIN_TOP5_KEYWORD: f64 = 92.0; // đo được 97%
const MIN_DOC5_KEYWORD: f64 = 92.0; // đo được 97%
