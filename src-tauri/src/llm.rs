use serde::{Deserialize, Serialize};
use std::time::Duration;

const BASE: &str = "http://localhost:11434";

#[derive(Serialize)]
pub struct OllamaStatus {
    pub running: bool,
    pub models: Vec<String>,
}

/// Check whether the whether Ollama is running locally and list its downloaded models.
pub fn status() -> OllamaStatus {
    match ureq::get(&format!("{BASE}/api/tags"))
        .timeout(Duration::from_secs(3))
        .call()
    {
        Ok(resp) => {
            let v: serde_json::Value = resp.into_json().unwrap_or(serde_json::json!({}));
            let models = v["models"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m["name"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            OllamaStatus { running: true, models }
        }
        Err(_) => OllamaStatus {
            running: false,
            models: Vec::new(),
        },
    }
}

/// Whether the `ollama` binary itself is installed (even if the server isn't
/// running yet — e.g. right after install, before the user has opened it).
pub fn binary_installed() -> bool {
    crate::tool_command("ollama")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[derive(Clone, Serialize)]
pub struct PullProgress {
    pub status: String,
    pub completed: u64,
    pub total: u64,
    pub done: bool,
    pub error: Option<String>,
}

/// Pull a model via Ollama's streaming HTTP API, emitting `ollama-pull-progress`
/// events as it downloads so the UI can show a real progress bar instead of a
/// frozen screen for a multi-GB download.
pub fn pull_model(model: &str, app: &tauri::AppHandle) -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    use tauri::Emitter;

    let emit = |p: PullProgress| {
        let _ = app.emit("ollama-pull-progress", p);
    };

    let resp = ureq::post(&format!("{BASE}/api/pull"))
        .timeout(Duration::from_secs(3600))
        .send_json(serde_json::json!({ "name": model, "stream": true }));

    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            let msg = format!("Không gọi được Ollama: {e}");
            emit(PullProgress {
                status: "error".into(),
                completed: 0,
                total: 0,
                done: true,
                error: Some(msg.clone()),
            });
            return Err(msg);
        }
    };

    let reader = BufReader::new(resp.into_reader());
    let mut last_err: Option<String> = None;
    for line in reader.lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let v: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
            last_err = Some(err.to_string());
            emit(PullProgress {
                status: "error".into(),
                completed: 0,
                total: 0,
                done: true,
                error: Some(err.to_string()),
            });
            break;
        }
        let status = v["status"].as_str().unwrap_or("").to_string();
        let completed = v["completed"].as_u64().unwrap_or(0);
        let total = v["total"].as_u64().unwrap_or(0);
        let done = status == "success";
        emit(PullProgress { status, completed, total, done, error: None });
        if done {
            break;
        }
    }

    match last_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[derive(Deserialize)]
pub struct ContextItem {
    pub text: String,
    pub source: String,
}

/// Compare 2–4 documents (grounded): common points + per-file differences.
pub fn compare(docs: &[(String, String)], model: &str) -> Result<String, String> {
    let mut body = String::new();
    for (i, (name, text)) in docs.iter().enumerate() {
        let clip: String = text.chars().take(2500).collect();
        body.push_str(&format!("### TÀI LIỆU {}: {}\n{}\n\n", i + 1, name, clip));
    }
    let prompt = format!(
        "Bạn được cung cấp nội dung của {} tài liệu dưới đây. Hãy so sánh chúng bằng tiếng Việt, CHỈ dựa trên nội dung được cung cấp (không thêm thông tin ngoài). Nêu rõ:
1. ĐIỂM CHUNG giữa các tài liệu.
2. ĐIỂM KHÁC BIỆT của từng tài liệu.
Khi nói về ý của tài liệu nào, ghi kèm tên tài liệu đó trong ngoặc vuông [tên file].

{}
SO SÁNH:",
        docs.len(),
        body
    );
    let resp = ureq::post(&format!("{BASE}/api/generate"))
        .timeout(Duration::from_secs(180))
        .send_json(serde_json::json!({
            "model": model, "prompt": prompt, "stream": false, "options": { "temperature": 0.1, "seed": 7, "num_ctx": ctx_window(&prompt) }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    Ok(body["response"].as_str().unwrap_or("").trim().to_string())
}

/// Actions the command box can carry out; the model must pick one of these.
pub const COMMAND_ACTIONS: &[&str] = &[
    "pdf_compress", "pdf_merge", "pdf_split", "pdf_rotate", "pdf_extract", "images_to_pdf",
    "office_to_pdf", "shrink_images", "zip", "unzip", "dossier", "watermark", "transfer",
    "vault", "invoice", "clean", "zalo", "sort", "settings", "ask_documents",
];

/// Turn a free-form Vietnamese request into ONE structured app action (JSON).
/// The model only classifies; the app validates every field before acting.
pub fn parse_command(text: &str, model: &str) -> Result<serde_json::Value, String> {
    parse_command_at(BASE, text, model)
}

fn parse_command_at(base: &str, text: &str, model: &str) -> Result<serde_json::Value, String> {
    let clipped: String = text.chars().take(400).collect();
    let prompt = format!(
        "Bạn là bộ phân tích lệnh cho ứng dụng quản lý file BIZZTALK. Đọc yêu cầu của người dùng và trả về DUY NHẤT một đối tượng JSON:
{{\"action\": <một trong: {actions}>, \"size_mb\": <số MB tối đa nếu người dùng nói dung lượng, ngược lại null>, \"text\": <chữ cần đóng dấu nếu có, ngược lại null>, \"place\": <\"downloads\"|\"desktop\"|\"documents\"|\"pictures\"|null>, \"view\": <\"big\"|\"dupes\"|\"old\"|\"junk\"|\"empty\"|\"similar\"|\"blurry\"|\"dark\"|\"shots\"|null>}}
Ý nghĩa: pdf_compress = giảm dung lượng PDF; pdf_merge = gộp PDF; pdf_split = tách PDF; pdf_rotate = xoay trang; pdf_extract = lấy một số trang; images_to_pdf = ghép ảnh thành PDF; office_to_pdf = chuyển Word/Excel/PowerPoint sang PDF; shrink_images = giảm dung lượng ảnh; zip = nén file/thư mục; unzip = giải nén; dossier = làm hồ sơ nộp online từ ảnh chụp giấy tờ; watermark = đóng dấu chữ lên bản sao giấy tờ; transfer = chuyển file với điện thoại; vault = cất file vào két mã hoá; invoice = sắp xếp hoá đơn điện tử; clean = dọn dẹp, tìm file trùng/lớn/cũ/rác/ảnh mờ; zalo = dọn file Zalo; sort = sắp xếp, phân loại tài liệu; settings = cài đặt; ask_documents = hỏi đáp về NỘI DUNG tài liệu (mặc định khi không khớp việc nào).
Chỉ trả JSON, không giải thích.

Yêu cầu: {clipped}",
        actions = COMMAND_ACTIONS.join(", ")
    );
    let resp = ureq::post(&format!("{base}/api/generate"))
        .timeout(Duration::from_secs(45))
        .send_json(serde_json::json!({
            "model": model, "prompt": prompt, "stream": false, "format": "json",
            "options": { "temperature": 0 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let raw = body["response"].as_str().unwrap_or("").trim();
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    match v["action"].as_str() {
        Some(a) if COMMAND_ACTIONS.contains(&a) => Ok(v),
        _ => Err("AI không chọn được việc phù hợp".to_string()),
    }
}

/// Context window big enough for the prompt + an answer, rounded to 1 KiB tokens.
/// Vietnamese is ~2.5 characters per token on Qwen/Gemma tokenizers. Capped at
/// 8192, which a 4B model still runs comfortably on an 8 GB machine.
pub fn ctx_window(prompt: &str) -> u32 {
    let need = (prompt.chars().count() as f64 / 2.5) as u32 + 1024;
    need.clamp(4096, 8192).div_ceil(1024) * 1024
}

/// Answer a "summarise / what is this about" request over whole documents
/// (or over part-summaries of long ones). Structured, grounded, deterministic.
pub fn summarize_request(query: &str, model: &str, contexts: &[ContextItem], history: &str) -> Result<String, String> {
    summarize_request_at(BASE, query, model, contexts, history)
}

/// Prompt for a whole-document summary request (shared by Ollama and the
/// optional cloud mode, so both follow the same rules).
pub fn summarize_prompt(query: &str, contexts: &[ContextItem], history: &str) -> String {
    let mut ctx = String::new();
    for c in contexts {
        ctx.push_str(&format!("=== {} ===\n{}\n\n", c.source, c.text));
    }
    let history_block = if history.trim().is_empty() {
        String::new()
    } else {
        format!("HỘI THOẠI TRƯỚC ĐÓ (để hiểu yêu cầu):\n{history}\n\n")
    };
    format!(
        "{history_block}Bạn là trợ lý đọc tài liệu. Người dùng yêu cầu: \"{query}\"

Hãy làm đúng yêu cầu đó dựa trên nội dung bên dưới, theo dạng:
1. Một câu nói tài liệu là gì / nói về việc gì.
2. Các ý chính (3–7 gạch đầu dòng, mỗi ý một dòng, giữ nguyên tên riêng, con số, ngày tháng).
3. Nếu có: việc cần làm, hạn chót hoặc điểm cần lưu ý.
Nếu có nhiều tài liệu, làm lần lượt cho từng tài liệu (ghi tên tài liệu làm tiêu đề). Chỉ dùng thông tin có trong nội dung, không thêm kiến thức bên ngoài. Trả lời bằng tiếng Việt nếu yêu cầu bằng tiếng Việt.

NỘI DUNG:
{ctx}
KẾT QUẢ:"
    )
}

fn summarize_request_at(base: &str, query: &str, model: &str, contexts: &[ContextItem], history: &str) -> Result<String, String> {
    if contexts.is_empty() {
        return Ok("Tài liệu chưa có nội dung đọc được.".to_string());
    }
    let prompt = summarize_prompt(query, contexts, history);
    let resp = ureq::post(&format!("{base}/api/generate"))
        .timeout(Duration::from_secs(300))
        .send_json(serde_json::json!({
            "model": model, "prompt": prompt, "stream": false,
            "options": { "temperature": 0.1, "seed": 7, "num_ctx": ctx_window(&prompt) }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    Ok(clean_answer(body["response"].as_str().unwrap_or("")))
}

/// Summarize document text (grounded) in Vietnamese.
pub fn summarize(text: &str, model: &str) -> Result<String, String> {
    let clipped: String = text.chars().take(6000).collect();
    let prompt = format!(
        "Tóm tắt nội dung tài liệu sau bằng tiếng Việt, khoảng 3-5 câu. CHỈ dựa trên nội dung được cung cấp, không thêm thông tin ngoài. Nếu nội dung bằng tiếng Anh, vẫn tóm tắt bằng tiếng Việt.

NỘI DUNG:
{clipped}

TÓM TẮT:"
    );
    let resp = ureq::post(&format!("{BASE}/api/generate"))
        .timeout(Duration::from_secs(120))
        .send_json(serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            "options": { "temperature": 0.1, "seed": 7, "num_ctx": 4096 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    Ok(body["response"].as_str().unwrap_or("").trim().to_string())
}

/// Document types the profile may name (anything else becomes "khac").
pub const DOC_TYPES: &[&str] = &[
    "hop_dong", "hoa_don", "giay_to_tuy_than", "van_ban_hanh_chinh", "bao_cao", "bai_bao_khoa_hoc",
    "luan_van", "giao_trinh", "bai_giang", "de_thi", "cv", "thu_tu", "bien_ban", "bang_tinh", "khac",
];

/// "Hồ sơ tài liệu": what a document is + its key facts, made once when the
/// file is added and reused by the preview, search and every answer.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DocProfile {
    pub doc_type: String,
    pub title: String,
    pub summary: String,
    pub date: Option<String>,
    pub parties: Vec<String>,
    pub amounts: Vec<String>,
    pub ids: Vec<String>,
    pub deadlines: Vec<String>,
    pub keywords: Vec<String>,
}

fn str_list(v: &serde_json::Value, max: usize, clip: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in v.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let s = match x {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => continue,
        };
        let s: String = s.chars().take(clip).collect();
        if !s.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&s)) {
            out.push(s);
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

fn opt_str(v: &serde_json::Value, clip: usize) -> Option<String> {
    v.as_str().map(|s| s.trim()).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null")).map(|s| s.chars().take(clip).collect())
}

/// Validate the model's JSON into a profile: known type, bounded lists, and
/// only facts that actually appear in the source text (no invented numbers).
pub fn profile_from_json(v: &serde_json::Value, source: &str) -> Option<DocProfile> {
    let summary = opt_str(&v["summary"], 900)?;
    let doc_type = v["doc_type"].as_str().map(|s| s.trim().to_lowercase()).filter(|s| DOC_TYPES.contains(&s.as_str())).unwrap_or_else(|| "khac".into());
    let folded = crate::vault::plain(source).replace(' ', "");
    let digits: String = source.chars().filter(|c| c.is_ascii_digit()).collect();
    // A fact is kept only if its words (or, for numbers, its digits) are in the text.
    let grounded = |s: &String| {
        let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
        if d.len() >= 3 {
            return digits.contains(&d);
        }
        folded.contains(&crate::vault::plain(s).replace(' ', ""))
    };
    let keep = |key: &str, max: usize| -> Vec<String> { str_list(&v[key], max, 160).into_iter().filter(|s| grounded(s)).collect() };
    Some(DocProfile {
        doc_type,
        title: opt_str(&v["title"], 160).unwrap_or_default(),
        summary,
        date: opt_str(&v["date"], 40).filter(|s| grounded(s)),
        parties: keep("parties", 6),
        amounts: keep("amounts", 6),
        ids: keep("ids", 6),
        deadlines: keep("deadlines", 6),
        keywords: str_list(&v["keywords"], 8, 40),
    })
}

pub fn profile_doc(text: &str, name: &str, model: &str) -> Result<DocProfile, String> {
    profile_doc_at(BASE, text, name, model)
}

fn profile_doc_at(base: &str, text: &str, name: &str, model: &str) -> Result<DocProfile, String> {
    let clipped: String = text.chars().take(8000).collect();
    let prompt = format!(
        "Đọc tài liệu \"{name}\" dưới đây và lập HỒ SƠ TÀI LIỆU. Trả về DUY NHẤT một đối tượng JSON:
{{\"doc_type\": <một trong: {types}>, \"title\": <tên/tiêu đề tài liệu>, \"summary\": <tóm tắt tiếng Việt 3-5 câu: tài liệu là gì, của ai, nội dung chính>, \"date\": <ngày của tài liệu hoặc null>, \"parties\": [<người, cơ quan, công ty liên quan>], \"amounts\": [<số tiền kèm đơn vị>], \"ids\": [<số hợp đồng, số hoá đơn, mã số thuế, số CCCD…>], \"deadlines\": [<hạn, thời hạn, ngày phải làm gì>], \"keywords\": [<3-8 từ khoá>]}}
Quy tắc: CHỈ ghi thông tin có trong tài liệu, chép đúng như trong văn bản; không có thì để null hoặc []. Tóm tắt luôn bằng tiếng Việt.

TÀI LIỆU:
{clipped}",
        types = DOC_TYPES.join(", ")
    );
    let resp = ureq::post(&format!("{base}/api/generate"))
        .timeout(Duration::from_secs(180))
        .send_json(serde_json::json!({
            "model": model, "prompt": prompt, "stream": false, "format": "json",
            "options": { "temperature": 0.1, "seed": 7, "num_ctx": ctx_window(&prompt) }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let raw = body["response"].as_str().unwrap_or("").trim();
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    profile_from_json(&v, text).ok_or_else(|| "AI không lập được hồ sơ tài liệu".to_string())
}

// ---- Local AI step 3: office work ----------------------------------------

pub(crate) fn generate_at(base: &str, model: &str, prompt: &str, json: bool, temperature: f32) -> Result<String, String> {
    let mut req = serde_json::json!({
        "model": model, "prompt": prompt, "stream": false,
        "options": { "temperature": temperature, "seed": 7, "num_ctx": ctx_window(prompt) }
    });
    if json {
        req["format"] = "json".into();
    }
    let resp = ureq::post(&format!("{base}/api/generate"))
        .timeout(Duration::from_secs(300))
        .send_json(req)
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    Ok(body["response"].as_str().unwrap_or("").trim().to_string())
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ExtractedTable {
    pub title: String,
    /// Header first, then data rows (all strings, same width).
    pub rows: Vec<Vec<String>>,
    /// Number cells blanked because the value is not in the document.
    pub dropped: usize,
}

/// Turn the model's {title, columns, rows} into a table, blanking every number
/// that does not appear in the source (no invented figures reach Excel).
pub fn table_from_json(v: &serde_json::Value, source: &str) -> Option<ExtractedTable> {
    let cell = |x: &serde_json::Value| match x {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    };
    let cols: Vec<String> = v["columns"].as_array()?.iter().map(cell).filter(|c| !c.is_empty()).take(12).collect();
    if cols.is_empty() {
        return None;
    }
    let digits: String = source.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut dropped = 0;
    let mut rows = vec![cols.clone()];
    for r in v["rows"].as_array().map(|a| a.as_slice()).unwrap_or(&[]).iter().take(500) {
        let cells: Vec<serde_json::Value> = match r {
            serde_json::Value::Array(a) => a.clone(),
            serde_json::Value::Object(o) => cols.iter().map(|c| o.get(c).cloned().unwrap_or(serde_json::Value::Null)).collect(),
            _ => continue,
        };
        let mut row: Vec<String> = cells.iter().take(cols.len()).map(cell).collect();
        row.resize(cols.len(), String::new());
        for c in row.iter_mut() {
            let d: String = c.chars().filter(|ch| ch.is_ascii_digit()).collect();
            // Compare digits only: "8.000.000 đ" in the text = "8000000" from the model.
            let d_trim = d.trim_end_matches('0');
            if d.len() >= 3 && !digits.contains(&d) && (d_trim.len() < 2 || !digits.contains(d_trim)) {
                c.clear();
                dropped += 1;
            }
        }
        if row.iter().any(|c| !c.is_empty()) {
            rows.push(row);
        }
    }
    if rows.len() < 2 {
        return None;
    }
    let title = v["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("Bảng trích xuất").chars().take(80).collect();
    Some(ExtractedTable { title, rows, dropped })
}

pub fn extract_table(text: &str, request: &str, model: &str) -> Result<ExtractedTable, String> {
    extract_table_at(BASE, text, request, model)
}

fn extract_table_at(base: &str, text: &str, request: &str, model: &str) -> Result<ExtractedTable, String> {
    let clipped: String = text.chars().take(14_000).collect();
    let want = if request.trim().is_empty() { "các số liệu, khoản mục, danh sách quan trọng nhất trong tài liệu" } else { request.trim() };
    let prompt = format!(
        "Trích từ tài liệu dưới đây một BẢNG gồm: {want}.
Trả về DUY NHẤT JSON: {{\"title\": <tên bảng ngắn>, \"columns\": [<tên cột tiếng Việt>], \"rows\": [[<giá trị từng cột>], ...]}}
Quy tắc: chép số, ngày, tên ĐÚNG như trong tài liệu (giữ cách viết Việt Nam như 8.000.000, 05/03/2025); không có thì để \"\"; không tự tính, không bịa thêm dòng; tối đa 12 cột.

TÀI LIỆU:
{clipped}"
    );
    let raw = generate_at(base, model, &prompt, true, 0.0)?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    table_from_json(&v, text).ok_or_else(|| "Không tìm thấy dữ liệu dạng bảng phù hợp trong tài liệu.".to_string())
}

/// Explain exact (code-computed) differences between two versions.
pub fn explain_changes(changes: &str, old_name: &str, new_name: &str, model: &str) -> Result<String, String> {
    explain_changes_at(BASE, changes, old_name, new_name, model)
}

fn explain_changes_at(base: &str, changes: &str, old_name: &str, new_name: &str, model: &str) -> Result<String, String> {
    let clipped: String = changes.chars().take(12_000).collect();
    let prompt = format!(
        "Dưới đây là danh sách thay đổi CHÍNH XÁC (do máy so từng câu) giữa bản cũ \"{old_name}\" và bản mới \"{new_name}\".
Viết bằng tiếng Việt, dễ hiểu cho người không chuyên luật:
1. Một câu tổng quát: bản mới thay đổi gì là chính.
2. Với từng thay đổi QUAN TRỌNG (tiền, thời hạn, trách nhiệm, phạt, quyền lợi): ghi số thứ tự thay đổi, nói rõ trước–sau và ảnh hưởng tới các bên.
3. Những điểm nên hỏi lại hoặc cân nhắc trước khi ký.
CHỈ dựa vào danh sách thay đổi, không thêm thông tin ngoài; thay đổi nhỏ về chữ (chính tả, dấu câu) thì gộp lại một dòng.

THAY ĐỔI:
{clipped}"
    );
    generate_at(base, model, &prompt, false, 0.1)
}

/// Document templates people draft most in Vietnamese offices and schools.
pub const DRAFT_KINDS: &[(&str, &str)] = &[
    ("bien_ban_hop", "BIÊN BẢN HỌP theo mẫu hành chính: Quốc hiệu – Tiêu ngữ; tên văn bản; thời gian, địa điểm; thành phần (chủ trì, thư ký, người tham dự); nội dung (mỗi vấn đề một mục ##, ý kiến chính); kết luận; BẢNG phân công | Việc | Người thực hiện | Thời hạn |; giờ kết thúc; chỗ ký THƯ KÝ và CHỦ TRÌ."),
    ("don_xin_nghi", "ĐƠN XIN NGHỈ PHÉP: Quốc hiệu – Tiêu ngữ; địa danh, ngày … tháng … năm …; tên đơn; Kính gửi; thông tin người làm đơn (họ tên, chức vụ, bộ phận); thời gian nghỉ từ ngày … đến ngày …; lý do; bàn giao công việc cho ai; cam kết; người làm đơn ký, ghi rõ họ tên."),
    ("cong_van", "CÔNG VĂN theo Nghị định 30/2020/NĐ-CP: tên cơ quan; Số: …/…; V/v (trích yếu); Quốc hiệu – Tiêu ngữ; địa danh, ngày … tháng … năm …; Kính gửi; nội dung (căn cứ, nội dung chính, đề nghị); Nơi nhận (- Như trên; - Lưu: VT); chức vụ, chữ ký, họ tên người ký."),
    ("to_trinh", "TỜ TRÌNH đề xuất: tên đơn vị; Số; Quốc hiệu – Tiêu ngữ; tên văn bản TỜ TRÌNH về việc …; Kính gửi; sự cần thiết; nội dung đề xuất (## từng mục); kinh phí/nguồn lực nếu có; kiến nghị; Nơi nhận; người trình ký."),
    ("thong_bao", "THÔNG BÁO nội bộ: tên đơn vị; Số; Quốc hiệu – Tiêu ngữ; THÔNG BÁO về việc …; nội dung (thời gian, địa điểm, đối tượng, yêu cầu); Nơi nhận; người ký."),
    ("giay_uy_quyen", "GIẤY ỦY QUYỀN: Quốc hiệu – Tiêu ngữ; tên văn bản; căn cứ; BÊN ỦY QUYỀN (họ tên, ngày sinh, số CCCD, nơi cấp, địa chỉ); BÊN NHẬN ỦY QUYỀN (như trên); nội dung ủy quyền; thời hạn; cam kết; chữ ký hai bên."),
    ("email", "EMAIL công việc tiếng Việt, lịch sự: dòng 'Tiêu đề: …'; 'Kính gửi Anh/Chị …,'; mở đầu ngắn; nội dung chính rõ ràng (gạch đầu dòng nếu nhiều ý); đề nghị/việc cần làm và hạn; 'Trân trọng,'; chữ ký (họ tên, chức vụ, điện thoại). KHÔNG dùng Quốc hiệu."),
    ("thu_xin_viec", "THƯ XIN VIỆC: địa danh, ngày; Kính gửi Phòng Nhân sự …; vị trí ứng tuyển và nơi biết tin tuyển dụng; học vấn, kinh nghiệm, kỹ năng phù hợp; lý do muốn làm ở công ty; mong được phỏng vấn; Trân trọng; họ tên, điện thoại, email. KHÔNG dùng Quốc hiệu."),
];

pub fn draft_document(kind: &str, notes: &str, context: &str, model: &str) -> Result<String, String> {
    draft_document_at(BASE, kind, notes, context, model)
}

fn draft_document_at(base: &str, kind: &str, notes: &str, context: &str, model: &str) -> Result<String, String> {
    let spec = DRAFT_KINDS.iter().find(|(k, _)| *k == kind).map(|(_, s)| *s).ok_or("Không có mẫu văn bản này")?;
    let notes: String = notes.chars().take(4000).collect();
    let ctx: String = context.chars().take(10_000).collect();
    let prompt = format!(
        "Soạn {spec}

Quy tắc bắt buộc:
- Tiếng Việt chuẩn mực, văn phong hành chính – công sở Việt Nam, xưng hô đúng mực.
- CHỈ dùng thông tin trong GHI CHÚ và TÀI LIỆU. Thiếu thông tin nào thì để chỗ trống dạng […] (vd: [họ tên], [ngày]); TUYỆT ĐỐI không bịa tên, số, ngày.
- Ngày viết kiểu \"ngày 05 tháng 3 năm 2026\" hoặc dd/mm/yyyy; tiền viết 8.000.000 đồng.
- Định dạng: dòng bắt đầu bằng \"# \" là tên văn bản; \"## \" là đề mục; \"- \" là gạch đầu dòng; bảng viết dạng | cột | cột |. Không dùng ``` hay giải thích thêm ngoài văn bản.

GHI CHÚ CỦA NGƯỜI DÙNG:
{notes}

TÀI LIỆU LIÊN QUAN:
{ctx}

VĂN BẢN:"
    );
    let out = generate_at(base, model, &prompt, false, 0.2)?;
    Ok(out.trim_start_matches("```markdown").trim_start_matches("```").trim_end_matches("```").trim().to_string())
}

// ---- Local AI step 4: study pack -------------------------------------------

/// Share of a phrase's meaningful words (≥ 3 letters, accent-folded) found in the source.
pub fn grounding(phrase: &str, source_folded: &str) -> f32 {
    let words: Vec<String> = crate::vault::plain(phrase).split_whitespace().filter(|w| w.chars().count() >= 3).map(String::from).collect();
    if words.is_empty() {
        return 1.0;
    }
    words.iter().filter(|w| source_folded.contains(w.as_str())).count() as f32 / words.len() as f32
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Card {
    pub front: String,
    pub back: String,
    /// "Trang 3" / "05:12" when the model could tell.
    pub source: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct QuizQ {
    pub question: String,
    pub options: Vec<String>,
    /// 0..=3
    pub answer: usize,
    pub explain: String,
    pub source: String,
}

fn s_of(v: &serde_json::Value, clip: usize) -> String {
    match v {
        serde_json::Value::String(s) => s.trim().chars().take(clip).collect(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Keep cards whose answer really comes from the material (no invented facts).
pub fn cards_from_json(v: &serde_json::Value, source: &str) -> Vec<Card> {
    let folded = crate::vault::plain(source);
    let mut out: Vec<Card> = Vec::new();
    for c in v["cards"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let front = s_of(&c["front"], 240);
        let back = s_of(&c["back"], 400);
        if front.is_empty() || back.is_empty() || grounding(&back, &folded) < 0.6 {
            continue;
        }
        if out.iter().any(|o| crate::vault::plain(&o.front) == crate::vault::plain(&front)) {
            continue;
        }
        out.push(Card { front, back, source: s_of(&c["source"], 30) });
    }
    out
}

/// Keep well-formed questions: 4 distinct options, a valid answer that the
/// material supports.
pub fn quiz_from_json(v: &serde_json::Value, source: &str) -> Vec<QuizQ> {
    let folded = crate::vault::plain(source);
    let mut out = Vec::new();
    for q in v["questions"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let question = s_of(&q["question"], 400);
        let options: Vec<String> = q["options"]
            .as_array()
            .map(|a| a.iter().map(|o| {
                // Drop "A. " / "B) " prefixes the model sometimes adds.
                let t = s_of(o, 200);
                let b = t.as_bytes();
                if b.len() > 3 && b[0].is_ascii_alphabetic() && (b[1] == b'.' || b[1] == b')') && b[2] == b' ' { t[3..].to_string() } else { t }
            }).collect())
            .unwrap_or_default();
        let answer = match &q["answer"] {
            serde_json::Value::Number(n) => n.as_u64().map(|n| n as usize),
            serde_json::Value::String(s) => s.trim().chars().next().and_then(|c| "ABCDabcd".find(c)).map(|i| i % 4),
            _ => None,
        };
        let distinct = {
            let mut k: Vec<String> = options.iter().map(|o| crate::vault::plain(o)).collect();
            k.sort();
            k.dedup();
            k.len() == 4
        };
        let Some(answer) = answer.filter(|a| *a < 4) else { continue };
        if question.is_empty() || options.len() != 4 || !distinct || options.iter().any(|o| o.is_empty()) {
            continue;
        }
        let support = format!("{} {}", options[answer], s_of(&q["explain"], 400));
        if grounding(&support, &folded) < 0.5 {
            continue;
        }
        out.push(QuizQ { question, options, answer, explain: s_of(&q["explain"], 400), source: s_of(&q["source"], 30) });
    }
    out
}

pub fn study_outline(text: &str, title: &str, model: &str) -> Result<String, String> {
    study_outline_at(BASE, text, title, model)
}

fn study_outline_at(base: &str, text: &str, title: &str, model: &str) -> Result<String, String> {
    let clipped: String = text.chars().take(14_000).collect();
    let prompt = format!(
        "Lập ĐỀ CƯƠNG ÔN TẬP bằng tiếng Việt cho học liệu \"{title}\" dưới đây (giáo trình, bài giảng hoặc bản ghi bài giảng).
Định dạng:
# ĐỀ CƯƠNG ÔN TẬP: <tên chủ đề>
## I. <phần lớn>
- **<khái niệm>**: <định nghĩa ngắn gọn, đúng như học liệu>
- <ý chính, công thức, ví dụ>
(tiếp ## II., ## III. … theo đúng trình tự học liệu)
## Câu hỏi tự kiểm tra
- <3-5 câu hỏi mở>
Quy tắc: CHỈ dùng nội dung trong học liệu, không thêm kiến thức ngoài; giữ đúng thuật ngữ; ghi (Trang n) hoặc [mm:ss] sau ý quan trọng nếu học liệu có mốc đó.

HỌC LIỆU:
{clipped}"
    );
    let out = generate_at(base, model, &prompt, false, 0.1)?;
    Ok(out.trim_start_matches("```markdown").trim_start_matches("```").trim_end_matches("```").trim().to_string())
}

pub fn study_cards(text: &str, n: usize, model: &str) -> Result<Vec<Card>, String> {
    study_cards_at(BASE, text, n, model)
}

fn study_cards_at(base: &str, text: &str, n: usize, model: &str) -> Result<Vec<Card>, String> {
    let clipped: String = text.chars().take(12_000).collect();
    let n = n.clamp(3, 30);
    let prompt = format!(
        "Từ học liệu dưới đây, tạo {n} THẺ GHI NHỚ (flashcard) bằng tiếng Việt để ôn thi.
Trả về DUY NHẤT JSON: {{\"cards\": [{{\"front\": <câu hỏi hoặc thuật ngữ ngắn>, \"back\": <câu trả lời/định nghĩa ngắn, chép sát học liệu>, \"source\": <\"Trang n\" hoặc \"mm:ss\" nếu có, ngược lại \"\">}}]}}
Ưu tiên: khái niệm, định nghĩa, công thức, mốc thời gian, phân loại, nguyên nhân – kết quả. Mặt sau tối đa 2 câu. CHỈ dùng nội dung trong học liệu.

HỌC LIỆU:
{clipped}"
    );
    let raw = generate_at(base, model, &prompt, true, 0.2)?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    let cards = cards_from_json(&v, text);
    if cards.is_empty() {
        return Err("Chưa tạo được thẻ nào bám sát học liệu — thử với phần tài liệu khác.".into());
    }
    Ok(cards)
}

pub fn study_quiz(text: &str, n: usize, model: &str) -> Result<Vec<QuizQ>, String> {
    study_quiz_at(BASE, text, n, model)
}

fn study_quiz_at(base: &str, text: &str, n: usize, model: &str) -> Result<Vec<QuizQ>, String> {
    let clipped: String = text.chars().take(12_000).collect();
    let n = n.clamp(3, 30);
    let prompt = format!(
        "Từ học liệu dưới đây, soạn {n} câu hỏi TRẮC NGHIỆM 4 lựa chọn (A, B, C, D) bằng tiếng Việt, kiểu đề thi đại học/học phần.
Trả về DUY NHẤT JSON: {{\"questions\": [{{\"question\": <câu hỏi>, \"options\": [<4 phương án, không ghi chữ A/B/C/D>], \"answer\": <0-3 là vị trí đáp án đúng>, \"explain\": <giải thích ngắn vì sao đúng, dựa vào học liệu>, \"source\": <\"Trang n\" hoặc \"mm:ss\" nếu có>}}]}}
Quy tắc: chỉ MỘT đáp án đúng, có trong học liệu; phương án sai phải hợp lý (cùng loại), không đùa cợt; trộn vị trí đáp án đúng; không hỏi chi tiết vụn vặt.

HỌC LIỆU:
{clipped}"
    );
    let raw = generate_at(base, model, &prompt, true, 0.2)?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    let qs = quiz_from_json(&v, text);
    if qs.is_empty() {
        return Err("Chưa soạn được câu hỏi nào bám sát học liệu — thử với phần tài liệu khác.".into());
    }
    Ok(qs)
}

// ---- Local AI step 5: research pack -----------------------------------------

/// Fill the gaps the offline reader left (title, authors, journal…) with the
/// model's reading of the first pages. Each field must be found in the text:
/// names and titles word-for-word (accents ignored), numbers digit-for-digit.
pub fn meta_from_json(v: &serde_json::Value, text: &str) -> crate::research::PaperMeta {
    use crate::vault::plain;
    let folded = plain(text);
    let squashed: String = folded.split_whitespace().collect::<Vec<_>>().join(" ");
    let digits: String = text.chars().filter(|c| c.is_ascii_digit() || c.is_whitespace()).collect();
    let has = |s: &str| !s.is_empty() && squashed.contains(&plain(s).split_whitespace().collect::<Vec<_>>().join(" "));
    let num = |s: &str| {
        let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
        !d.is_empty() && digits.split_whitespace().any(|w| w.contains(&d)) || text.contains(s)
    };
    let mut m = crate::research::PaperMeta::default();
    let title = s_of(&v["title"], 300);
    if has(&title) || grounding(&title, &folded) >= 0.9 {
        m.title = title;
    }
    for a in v["authors"].as_array().map(|a| a.as_slice()).unwrap_or(&[]).iter().take(20) {
        let a = s_of(a, 60);
        if a.split_whitespace().count() >= 2 && has(&a) && !m.authors.contains(&a) {
            m.authors.push(a);
        }
    }
    let year = s_of(&v["year"], 4);
    if year.len() == 4 && year.chars().all(|c| c.is_ascii_digit()) && text.contains(&year) {
        m.year = year;
    }
    for (field, key) in [(&mut m.journal, "journal"), (&mut m.publisher, "publisher"), (&mut m.place, "place")] {
        let x = s_of(&v[key], 200);
        if has(&x) {
            *field = x;
        }
    }
    for (field, key) in [(&mut m.volume, "volume"), (&mut m.issue, "issue"), (&mut m.pages, "pages")] {
        let x = s_of(&v[key], 20).replace(['–', '—'], "-");
        if num(&x) {
            *field = x;
        }
    }
    let kind = s_of(&v["kind"], 20);
    if ["bai_bao", "sach", "luan_van", "bao_cao", "web"].contains(&kind.as_str()) {
        m.kind = kind;
    }
    m
}

/// Invoice fields from PDF/photo text (Full). The caller keeps only values that
/// are really in the text (`invoice_text::fill_from_ai`).
pub fn invoice_fields(text: &str, model: &str) -> Result<crate::invoice::Invoice, String> {
    invoice_fields_at(BASE, text, model)
}

pub(crate) fn invoice_fields_at(base: &str, text: &str, model: &str) -> Result<crate::invoice::Invoice, String> {
    let head: String = text.chars().take(5000).collect();
    let prompt = format!(
        "Đây là chữ đọc được từ một hoá đơn Việt Nam. Lấy các thông tin sau.
Trả về DUY NHẤT JSON: {{\"series\": <ký hiệu hoá đơn>, \"number\": <số hoá đơn>, \"date\": <ngày lập dạng YYYY-MM-DD>, \"seller\": <tên đơn vị bán>, \"seller_tax\": <mã số thuế người bán>, \"buyer\": <tên người/đơn vị mua>, \"buyer_tax\": <mã số thuế người mua>, \"before_tax\": <cộng tiền hàng, số>, \"tax\": <tiền thuế GTGT, số>, \"total\": <tổng tiền thanh toán, số>}}
Quy tắc: chép đúng như trong văn bản; số tiền viết thành số nguyên không dấu chấm (3780000); không thấy thì để \"\" hoặc 0 — tuyệt đối không đoán.

VĂN BẢN:
{head}"
    );
    let raw = generate_at(base, model, &prompt, true, 0.0)?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    let s = |k: &str| match &v[k] {
        serde_json::Value::String(x) => x.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let n = |k: &str| match &v[k] {
        serde_json::Value::Number(x) => x.as_f64().unwrap_or(0.0),
        serde_json::Value::String(x) => x.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0.0),
        _ => 0.0,
    };
    Ok(crate::invoice::Invoice {
        series: s("series"),
        number: s("number"),
        date: s("date"),
        seller: s("seller"),
        seller_tax: s("seller_tax"),
        buyer: s("buyer"),
        buyer_tax: s("buyer_tax"),
        before_tax: n("before_tax"),
        tax: n("tax"),
        total: n("total"),
        ..Default::default()
    })
}

pub fn paper_meta(text: &str, model: &str) -> Result<crate::research::PaperMeta, String> {
    paper_meta_at(BASE, text, model)
}

fn paper_meta_at(base: &str, text: &str, model: &str) -> Result<crate::research::PaperMeta, String> {
    let head: String = text.chars().take(5000).collect();
    let prompt = format!(
        "Đọc phần đầu tài liệu học thuật dưới đây và lấy THÔNG TIN THƯ MỤC để trích dẫn.
Trả về DUY NHẤT JSON: {{\"title\": <tên đầy đủ của bài/sách>, \"authors\": [<họ tên từng tác giả, bỏ học hàm học vị như PGS.TS., ThS., Dr.>], \"year\": <năm xuất bản 4 chữ số>, \"journal\": <tên tạp chí/kỷ yếu>, \"volume\": <tập>, \"issue\": <số>, \"pages\": <trang, dạng 15-27>, \"publisher\": <nhà xuất bản/trường>, \"place\": <nơi xuất bản>, \"kind\": <\"bai_bao\"|\"sach\"|\"luan_van\"|\"bao_cao\"|\"web\">}}
Quy tắc: chép ĐÚNG như trong tài liệu, giữ dấu tiếng Việt; không thấy thì để \"\" — tuyệt đối không đoán.

TÀI LIỆU:
{head}"
    );
    let raw = generate_at(base, model, &prompt, true, 0.0)?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    Ok(meta_from_json(&v, text))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SummaryPart {
    pub text: String,
    /// "Trang 3" when the model could tell.
    pub source: String,
}

/// Structured summary of a paper — the columns of a literature review table.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PaperSummary {
    pub problem: SummaryPart,
    pub objective: SummaryPart,
    pub method: SummaryPart,
    pub data: SummaryPart,
    pub findings: SummaryPart,
    pub limits: SummaryPart,
    pub contribution: SummaryPart,
    /// Parts dropped because they did not match the paper.
    pub dropped: usize,
}

pub const SUMMARY_KEYS: [(&str, &str); 7] = [
    ("problem", "Vấn đề nghiên cứu"),
    ("objective", "Mục tiêu / câu hỏi nghiên cứu"),
    ("method", "Phương pháp"),
    ("data", "Dữ liệu / mẫu"),
    ("findings", "Kết quả chính"),
    ("limits", "Hạn chế"),
    ("contribution", "Đóng góp / hàm ý"),
];

/// Keep only parts that come from the paper (words + every figure).
pub fn summary_from_json(v: &serde_json::Value, text: &str) -> PaperSummary {
    let folded = crate::vault::plain(text);
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut out = PaperSummary::default();
    for (k, _) in SUMMARY_KEYS {
        let (t, src) = match &v[k] {
            serde_json::Value::Object(o) => (s_of(o.get("text").unwrap_or(&serde_json::Value::Null), 700), s_of(o.get("source").unwrap_or(&serde_json::Value::Null), 30)),
            other => (s_of(other, 700), String::new()),
        };
        let none = ["không có", "không nêu", "không đề cập", "n/a", ""].contains(&t.to_lowercase().trim_end_matches('.'));
        // Every number of 2+ digits the model writes must exist in the paper.
        let invented_number = t
            .split(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
            .map(|w| w.chars().filter(|c| c.is_ascii_digit()).collect::<String>())
            .any(|d| d.len() >= 2 && !digits.contains(&d));
        let part = if none {
            SummaryPart::default()
        } else if grounding(&t, &folded) < 0.5 || invented_number {
            out.dropped += 1;
            SummaryPart::default()
        } else {
            SummaryPart { text: t, source: src }
        };
        match k {
            "problem" => out.problem = part,
            "objective" => out.objective = part,
            "method" => out.method = part,
            "data" => out.data = part,
            "findings" => out.findings = part,
            "limits" => out.limits = part,
            _ => out.contribution = part,
        }
    }
    out
}

pub fn paper_summary(text: &str, title: &str, model: &str) -> Result<PaperSummary, String> {
    paper_summary_at(BASE, text, title, model)
}

fn paper_summary_at(base: &str, text: &str, title: &str, model: &str) -> Result<PaperSummary, String> {
    // Head (abstract, intro, method) + tail (results, conclusion) of long papers.
    let n = text.chars().count();
    let clipped: String = if n <= 14_000 {
        text.to_string()
    } else {
        let head: String = text.chars().take(8_000).collect();
        let tail: String = text.chars().skip(n - 6_000).collect();
        format!("{head}\n[…]\n{tail}")
    };
    let field = |k: &str| format!("\"{k}\": {{\"text\": <…>, \"source\": <\"Trang n\" nếu có>}}");
    let prompt = format!(
        "Tóm tắt CÓ CẤU TRÚC bài nghiên cứu \"{title}\" dưới đây bằng tiếng Việt (bài tiếng Anh thì dịch sang tiếng Việt, giữ thuật ngữ gốc trong ngoặc khi cần).
Trả về DUY NHẤT JSON: {{{}}}
Ý nghĩa: problem = vấn đề/khoảng trống nghiên cứu; objective = mục tiêu, câu hỏi hoặc giả thuyết; method = phương pháp (định tính/định lượng, mô hình, kỹ thuật phân tích); data = dữ liệu, mẫu, địa bàn, thời gian; findings = kết quả chính kèm con số quan trọng; limits = hạn chế tác giả tự nêu; contribution = đóng góp, hàm ý chính sách/quản trị.
Quy tắc: mỗi mục 1–3 câu, CHỈ dùng nội dung trong bài, chép số liệu đúng như bài; bài không nêu thì ghi \"Không nêu\".

BÀI:
{clipped}",
        SUMMARY_KEYS.iter().map(|(k, _)| field(k)).collect::<Vec<_>>().join(", ")
    );
    let raw = generate_at(base, model, &prompt, true, 0.1)?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "AI trả lời không đúng dạng".to_string())?;
    let s = summary_from_json(&v, text);
    if s.objective.text.is_empty() && s.method.text.is_empty() && s.findings.text.is_empty() {
        return Err("Chưa tóm tắt được bài này bám sát nội dung — có thể bài là ảnh scan chưa đọc được chữ.".into());
    }
    Ok(s)
}

// ---- Local AI step 6: vision model reads images and scans -------------------

/// Ollama models that accept images (by name). gemma3:1b is text-only.
pub fn is_vision_model(name: &str) -> bool {
    let n = name.to_lowercase();
    (n.starts_with("gemma3") && !n.starts_with("gemma3:1b") && !n.starts_with("gemma3:270m"))
        || ["qwen2.5vl", "qwen2.5-vl", "qwen3-vl", "llava", "minicpm-v", "llama3.2-vision", "granite3.2-vision", "moondream"].iter().any(|k| n.starts_with(k))
}

const VISION_PROMPT: &str = "Chép lại NGUYÊN VĂN toàn bộ chữ trong ảnh này.
Quy tắc: giữ đúng dấu tiếng Việt, số, ngày tháng, số tiền, xuống dòng như trong ảnh; bảng thì mỗi hàng một dòng, các ô cách nhau bằng \" | \"; chữ viết tay cũng chép; chỗ nào không đọc được ghi [không rõ] — tuyệt đối không đoán hay thêm chữ.
Nếu ảnh KHÔNG có chữ, chỉ viết một dòng mô tả ngắn bằng tiếng Việt, bắt đầu bằng \"Ảnh: \".
Không viết lời mở đầu, không giải thích.";

/// Text of one image (PNG/JPEG bytes) read by a vision model.
pub fn vision_read_at(base: &str, model: &str, image: &[u8]) -> Result<String, String> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(image);
    let resp = ureq::post(&format!("{base}/api/generate"))
        .timeout(Duration::from_secs(300))
        .send_json(serde_json::json!({
            "model": model, "prompt": VISION_PROMPT, "images": [b64], "stream": false,
            "options": { "temperature": 0, "seed": 7, "num_ctx": 8192 }
        }))
        .map_err(|e| format!("Không gọi được mô hình đọc ảnh: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let out = body["response"].as_str().unwrap_or("").trim();
    let out = out.trim_start_matches("```text").trim_start_matches("```").trim_end_matches("```").trim();
    Ok(out.to_string())
}

pub fn vision_read(model: &str, image: &[u8]) -> Result<String, String> {
    vision_read_at(BASE, model, image)
}

/// Name a topic cluster in 2-4 words, grounded in the file names + summaries.
/// Returns a short Vietnamese label like "Hồ sơ visa Nhật" or "Tờ khai thuế".
pub fn label_topic(context: &str, model: &str) -> Result<String, String> {
    let clipped: String = context.chars().take(2500).collect();
    let prompt = format!(
        "Dưới đây là tên file và tóm tắt của một nhóm tài liệu cùng chủ đề. Hãy đặt MỘT tên nhóm NGẮN GỌN (2-4 từ) bằng tiếng Việt, phản ánh đúng chủ đề chung. CHỈ trả về tên nhóm, không giải thích, không dấu ngoặc.\n\nTÀI LIỆU:\n{clipped}\n\nTÊN NHÓM:"
    );
    let resp = ureq::post(&format!("{BASE}/api/generate"))
        .timeout(Duration::from_secs(60))
        .send_json(serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            "options": { "temperature": 0.2 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let label = body["response"]
        .as_str()
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '"' || c == '.' || c == '\n')
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if label.is_empty() {
        Err("nhãn rỗng".to_string())
    } else {
        Ok(label)
    }
}

/// Suggest a few starter questions based on the user's file names.
pub fn suggest(context: &str, model: &str) -> Result<Vec<String>, String> {
    let clipped: String = context.chars().take(1500).collect();
    let prompt = format!(
        "Người dùng có các file sau trên máy:
{clipped}

Hãy đề xuất ĐÚNG 3 câu hỏi ngắn (tiếng Việt, mỗi câu một dòng) mà người dùng có thể muốn hỏi về các file này. KHÔNG đánh số, KHÔNG giải thích, mỗi dòng chỉ một câu hỏi."
    );
    let resp = ureq::post(&format!("{BASE}/api/generate"))
        .timeout(Duration::from_secs(60))
        .send_json(serde_json::json!({
            "model": model, "prompt": prompt, "stream": false, "options": { "temperature": 0.5 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let text = body["response"].as_str().unwrap_or("");
    let mut out = Vec::new();
    for line in text.lines() {
        let s = line
            .trim()
            .trim_start_matches(|c: char| c.is_numeric() || c == '-' || c == '.' || c == ')' || c == ' ' || c == '*')
            .trim()
            .to_string();
        if s.chars().count() >= 5 && s.chars().count() <= 120 && !out.contains(&s) {
            out.push(s);
        }
        if out.len() >= 3 {
            break;
        }
    }
    Ok(out)
}

/// Ask the model to expand a question into a few short search queries
/// (including an English variant) to improve retrieval recall.
pub fn rewrite(query: &str, model: &str) -> Result<Vec<String>, String> {
    let prompt = format!(
        "Bạn là công cụ tạo truy vấn tìm kiếm. Cho câu hỏi của người dùng, hãy tạo 2-3 cụm từ khoá tìm kiếm ngắn gọn để tìm trong tài liệu, BAO GỒM một bản tiếng Anh nếu phù hợp. Mỗi cụm trên một dòng, KHÔNG đánh số, KHÔNG giải thích.

Câu hỏi: {query}

Các cụm từ khoá:"
    );
    let resp = ureq::post(&format!("{BASE}/api/generate"))
        .timeout(Duration::from_secs(60))
        .send_json(serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            "options": { "temperature": 0, "seed": 7 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let text = body["response"].as_str().unwrap_or("");
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let s = line
            .trim()
            .trim_start_matches(|c: char| {
                c.is_numeric() || c == '-' || c == '.' || c == ')' || c == ' '
            })
            .trim()
            .to_string();
        if !s.is_empty() && s.chars().count() <= 100 && !out.contains(&s) {
            out.push(s);
        }
        if out.len() >= 3 {
            break;
        }
    }
    Ok(out)
}

/// Generate a grounded answer from retrieved chunks via Ollama. The model is
/// instructed to answer ONLY from the provided passages (grounded-generative).
/// Prompt for a grounded answer (shared by Ollama and the optional cloud mode).
pub fn answer_prompt(query: &str, contexts: &[ContextItem], personalization: &str, history: &str) -> String {
    let mut ctx = String::new();
    for (i, c) in contexts.iter().enumerate() {
        ctx.push_str(&format!("[{}] ({})\n{}\n\n", i + 1, c.source, c.text));
    }
    // Conversation history (recent turns) helps the model understand follow-up
    // questions like "giải thích rõ hơn". It is CONTEXT ONLY — the answer must
    // still come from the evidence passages, never from the history or the
    // model's own knowledge.
    let history_block = if history.trim().is_empty() {
        String::new()
    } else {
        format!("HỘI THOẠI TRƯỚC ĐÓ (chỉ để hiểu câu hỏi, KHÔNG phải nguồn thông tin):\n{history}\n\n")
    };
    // Note: the app already shows source chips under the answer, so the model is
    // NOT asked to inline-cite — that only added noise (e.g. a literal "[nguồn]")
    // and hurt small-model quality. Grounding is enforced by the rules below.
    format!(
        "{personalization}{history_block}Bạn là trợ lý đọc tài liệu cho người dùng. Hãy trả lời câu hỏi dựa trên NỘI DUNG TÀI LIỆU bên dưới.

CÁCH LÀM:
- Đọc kỹ toàn bộ nội dung, hiểu ý rồi trả lời mạch lạc bằng lời của bạn: được phép tổng hợp, so sánh, suy luận và giải thích, miễn là dựa trên những gì tài liệu nói.
- Trả lời thẳng vào câu hỏi trước (1–2 câu), sau đó mới nêu chi tiết hoặc gạch đầu dòng nếu cần.
- Giữ nguyên tên riêng, con số, ngày tháng như trong tài liệu.
- KHÔNG đưa thông tin không có trong tài liệu (tên, số liệu, sự kiện, nguồn bên ngoài). Nếu tài liệu chỉ trả lời được một phần, nói rõ phần nào có và phần nào tài liệu không đề cập.
- Chỉ khi tài liệu hoàn toàn không liên quan đến câu hỏi mới trả lời: \"Tài liệu không có thông tin này.\"
- Trả lời bằng đúng ngôn ngữ của câu hỏi (hỏi tiếng Việt thì trả lời tiếng Việt). Không ghi ký hiệu nguồn như [1].

NỘI DUNG TÀI LIỆU:
{ctx}
CÂU HỎI: {query}

TRẢ LỜI:"
    )
}

pub fn answer(
    query: &str,
    model: &str,
    contexts: &[ContextItem],
    personalization: &str,
    history: &str,
) -> Result<String, String> {
    if contexts.is_empty() {
        return Ok("Không tìm thấy thông tin này trong nguồn.".to_string());
    }
    let prompt = answer_prompt(query, contexts, personalization, history);

    let resp = ureq::post(&format!("{BASE}/api/generate"))
        .timeout(Duration::from_secs(300))
        .send_json(serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            // Low temperature + fixed seed: the same question gets the same answer.
            "options": { "temperature": 0.1, "seed": 7, "num_ctx": ctx_window(&prompt) }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    Ok(clean_answer(body["response"].as_str().unwrap_or("")))
}

/// Strip leaked prompt scaffolding from a model answer: stray "[nguồn]"/"[source]"
/// labels, a leading "TRẢ LỜI:" echo, and inline citation brackets like "[1]".
pub fn clean_answer(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Drop a leading echo of the answer label.
    for lead in ["TRẢ LỜI:", "Trả lời:", "ANSWER:"] {
        if let Some(rest) = s.strip_prefix(lead) {
            s = rest.trim_start().to_string();
        }
    }
    let cleaned: Vec<String> = s
        .lines()
        .filter(|line| {
            let t = line.trim().to_lowercase();
            // Remove lines that are only a leaked source label.
            !(t == "[nguồn]" || t == "[nguồn]:" || t == "[source]" || t == "nguồn:" || t == "[1]")
        })
        .map(|line| {
            // Remove standalone inline citation tokens like [1], [nguồn] mid-text.
            line.replace("[nguồn]", "").replace("[source]", "")
        })
        .collect();
    cleaned.join("\n").trim().to_string()
}

/// Progress for the auto-install of Ollama (macOS). Emitted on `ollama-install-progress`.
#[derive(Serialize, Clone)]
pub struct InstallProgress {
    pub stage: String, // downloading | extracting | installing | starting | done | error
    pub completed_mb: u64,
    pub total_mb: u64,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fake Ollama: answers each /api/generate with the next canned `response`
    /// and hands back the request bodies it saw.
    fn fake_ollama(answers: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<serde_json::Value>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr().to_ip().unwrap());
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for a in answers {
                let mut rq = server.recv().unwrap();
                let mut body = String::new();
                rq.as_reader().read_to_string(&mut body).unwrap();
                seen.push(serde_json::from_str(&body).unwrap());
                let out = serde_json::json!({ "response": a }).to_string();
                rq.respond(tiny_http::Response::from_string(out)).unwrap();
            }
            seen
        });
        (base, h)
    }

    #[test]
    fn whole_document_prompts_are_grounded_and_deterministic() {
        let (base, h) = fake_ollama(vec!["Đây là hợp đồng thuê nhà.\n- Bên A: Nguyễn Văn An"]);
        let ctx = vec![ContextItem { text: "HỢP ĐỒNG THUÊ NHÀ\nBên A: Nguyễn Văn An\n[Trang 2]\nGiá thuê 8.000.000 đồng/tháng".into(), source: "hop-dong.pdf".into() }];
        let out = summarize_request_at(&base, "tóm tắt nội dung", "qwen3:4b", &ctx, "Người dùng: chào").unwrap();
        assert!(out.starts_with("Đây là hợp đồng"));
        let seen = h.join().unwrap();
        let p = seen[0]["prompt"].as_str().unwrap();
        assert!(p.contains("Giá thuê 8.000.000") && p.contains("=== hop-dong.pdf ===") && p.contains("tóm tắt nội dung") && p.contains("Người dùng: chào"));
        assert_eq!(seen[0]["options"]["temperature"], 0.1);
        assert_eq!(seen[0]["options"]["seed"], 7);
        assert_eq!(seen[0]["options"]["num_ctx"], 4096);
        // A long prompt gets a bigger window, never above 8192.
        assert_eq!(ctx_window(&"a".repeat(12_000)), 6144);
        assert_eq!(ctx_window(&"a".repeat(100_000)), 8192);
    }

    #[test]
    fn parse_command_validates_model_output() {
        let (base, h) = fake_ollama(vec![
            r#"{"action":"pdf_compress","size_mb":2,"text":null,"place":null,"view":null}"#,
            r#"{"action":"rm_rf_home"}"#,
            "xin chào, tôi là AI",
        ]);
        let v = parse_command_at(&base, "làm cho file pdf nhẹ đi tầm 2 mb", "qwen2.5:3b").unwrap();
        assert_eq!(v["action"], "pdf_compress");
        assert_eq!(v["size_mb"], 2);
        assert!(parse_command_at(&base, "x", "m").is_err(), "unknown action must be rejected");
        assert!(parse_command_at(&base, "x", "m").is_err(), "non-JSON must be rejected");
        let seen = h.join().unwrap();
        assert_eq!(seen[0]["format"], "json");
        assert_eq!(seen[0]["model"], "qwen2.5:3b");
        assert!(seen[0]["prompt"].as_str().unwrap().contains("làm cho file pdf nhẹ đi tầm 2 mb"));
    }

    #[test]
    fn profile_keeps_only_grounded_facts() {
        let src = "HỢP ĐỒNG THUÊ NHÀ số 12/2025/HĐTN\nBên A: Nguyễn Văn An\nBên B: Công ty TNHH Minh Phát\nGiá thuê: 8.000.000 đồng/tháng. Ngày 05/03/2025. Thanh toán trước ngày 10 hằng tháng.";
        let (base, h) = fake_ollama(vec![
            r#"{"doc_type":"hop_dong","title":"Hợp đồng thuê nhà","summary":"Hợp đồng thuê nhà giữa ông An và Minh Phát.","date":"05/03/2025","parties":["Nguyễn Văn An","Công ty TNHH Minh Phát","Trần Thị Bịa"],"amounts":["8.000.000 đồng/tháng","99.999.999 đồng"],"ids":["12/2025/HĐTN"],"deadlines":["trước ngày 10 hằng tháng"],"keywords":["thuê nhà","hợp đồng","thuê nhà"]}"#,
            r#"{"doc_type":"spaceship","summary":"Một tài liệu."}"#,
            r#"{"doc_type":"hop_dong","summary":""}"#,
        ]);
        let p = profile_doc_at(&base, src, "hd.pdf", "qwen3:4b").unwrap();
        assert_eq!(p.doc_type, "hop_dong");
        assert_eq!(p.parties, vec!["Nguyễn Văn An", "Công ty TNHH Minh Phát"], "invented party dropped");
        assert_eq!(p.amounts, vec!["8.000.000 đồng/tháng"], "invented amount dropped");
        assert_eq!(p.ids, vec!["12/2025/HĐTN"]);
        assert_eq!(p.date.as_deref(), Some("05/03/2025"));
        assert_eq!(p.keywords, vec!["thuê nhà", "hợp đồng"]);
        let q = profile_doc_at(&base, "x", "a.txt", "m").unwrap();
        assert_eq!(q.doc_type, "khac");
        assert!(profile_doc_at(&base, "x", "a.txt", "m").is_err(), "empty summary rejected");
        let seen = h.join().unwrap();
        assert_eq!(seen[0]["format"], "json");
        assert_eq!(seen[0]["options"]["seed"], 7);
        assert!(seen[0]["prompt"].as_str().unwrap().contains("Bên B: Công ty TNHH Minh Phát"));
    }

    #[test]
    fn office_tasks_are_grounded() {
        let src = "BẢNG CHI PHÍ\nTiền nhà: 8.000.000 đồng\nTiền điện: 1.250.000 đồng\nNgày 05/03/2025";
        let (base, h) = fake_ollama(vec![
            r#"{"title":"Chi phí","columns":["Khoản","Số tiền"],"rows":[["Tiền nhà","8.000.000"],{"Khoản":"Tiền điện","Số tiền":1250000},["Tiền nước","777.777"]]}"#,
            r#"{"columns":[],"rows":[]}"#,
            "Bản mới tăng giá thuê.",
            "```\n# ĐƠN XIN NGHỈ PHÉP\nKính gửi: [tên người nhận]\n```",
        ]);
        let t = extract_table_at(&base, src, "các khoản chi", "m").unwrap();
        assert_eq!(t.rows[0], vec!["Khoản", "Số tiền"]);
        assert_eq!(t.rows[1], vec!["Tiền nhà", "8.000.000"]);
        assert_eq!(t.rows[2], vec!["Tiền điện", "1250000"]);
        assert_eq!(t.rows[3], vec!["Tiền nước", ""], "invented amount blanked");
        assert_eq!(t.dropped, 1);
        assert!(extract_table_at(&base, src, "", "m").is_err());
        let e = explain_changes_at(&base, "1. SỬA (Điều 1): …", "cu.pdf", "moi.pdf", "m").unwrap();
        assert_eq!(e, "Bản mới tăng giá thuê.");
        let d = draft_document_at(&base, "don_xin_nghi", "nghỉ 3 ngày", "", "m").unwrap();
        assert!(d.starts_with("# ĐƠN XIN NGHỈ PHÉP") && !d.contains("```"));
        assert!(draft_document_at(&base, "khong_co", "", "", "m").is_err());
        let seen = h.join().unwrap();
        assert_eq!(seen[0]["format"], "json");
        assert_eq!(seen[0]["options"]["temperature"], 0.0);
        assert!(seen[0]["prompt"].as_str().unwrap().contains("các khoản chi"));
        assert!(seen[2]["prompt"].as_str().unwrap().contains("cu.pdf"));
        let p = seen[3]["prompt"].as_str().unwrap();
        assert!(p.contains("ĐƠN XIN NGHỈ PHÉP") && p.contains("nghỉ 3 ngày") && p.contains("không bịa"));
    }

    #[test]
    fn study_pack_is_grounded() {
        let src = "Chương 2. Cung và cầu\nCầu là số lượng hàng hoá người mua muốn mua ở mỗi mức giá.\nKhi giá tăng, lượng cầu giảm (luật cầu).\nĐiểm cân bằng là nơi cung bằng cầu.";
        let (base, h) = fake_ollama(vec![
            r#"{"cards":[{"front":"Cầu là gì?","back":"Số lượng hàng hoá người mua muốn mua ở mỗi mức giá","source":"Trang 2"},{"front":"cầu là gì?","back":"trùng lặp người mua muốn mua"},{"front":"GDP là gì?","back":"Tổng sản phẩm quốc nội tính theo năm tài chính"}]}"#,
            r#"{"questions":[{"question":"Theo luật cầu, khi giá tăng thì?","options":["A. Lượng cầu giảm","B. Lượng cầu tăng","C. Cung giảm","D. Không đổi"],"answer":"A","explain":"Khi giá tăng, lượng cầu giảm."},{"question":"Trùng phương án?","options":["x","x","y","z"],"answer":0,"explain":""},{"question":"Lạm phát mục tiêu?","options":["Bốn phần trăm năm nay","Hai","Ba","Năm"],"answer":0,"explain":"Ngân hàng trung ương đặt mục tiêu"}]}"#,
            "```markdown\n# ĐỀ CƯƠNG ÔN TẬP: Cung và cầu\n## I. Cầu\n```",
        ]);
        let cards = study_cards_at(&base, src, 10, "m").unwrap();
        assert_eq!(cards.len(), 1, "duplicate + invented card dropped: {cards:?}");
        assert_eq!(cards[0].source, "Trang 2");
        let qs = study_quiz_at(&base, src, 5, "m").unwrap();
        assert_eq!(qs.len(), 1, "malformed + ungrounded dropped: {qs:?}");
        assert_eq!(qs[0].options[0], "Lượng cầu giảm", "letter prefix removed");
        assert_eq!(qs[0].answer, 0);
        let o = study_outline_at(&base, src, "Kinh tế vi mô", "m").unwrap();
        assert!(o.starts_with("# ĐỀ CƯƠNG ÔN TẬP") && !o.contains("```"));
        let seen = h.join().unwrap();
        assert_eq!(seen[0]["format"], "json");
        assert!(seen[0]["prompt"].as_str().unwrap().contains("10 THẺ GHI NHỚ"));
        assert!(seen[2]["prompt"].as_str().unwrap().contains("Kinh tế vi mô"));
        assert!(grounding("hoàn toàn không liên quan", &crate::vault::plain(src)) < 0.3);
    }

    #[test]
    fn research_pack_is_grounded() {
        let src = "Tạp chí Kinh tế và Phát triển, Số 290 (2021), tr. 12-20\nTÁC ĐỘNG CỦA TÍN DỤNG VI MÔ ĐẾN THU NHẬP HỘ NÔNG DÂN\nNguyễn Thị Hoa, Lê Văn Bình\nTóm tắt: Nghiên cứu sử dụng dữ liệu khảo sát 450 hộ tại tỉnh Nghệ An năm 2019 và mô hình hồi quy PSM. Kết quả cho thấy tín dụng vi mô làm tăng thu nhập hộ 12,5%. Hạn chế: mẫu chỉ ở một tỉnh.";
        let (base, h) = fake_ollama(vec![
            r#"{"title":"Tác động của tín dụng vi mô đến thu nhập hộ nông dân","authors":["Nguyễn Thị Hoa","Lê Văn Bình","Trần Văn Bịa"],"year":"2021","journal":"Tạp chí Kinh tế và Phát triển","volume":"","issue":"290","pages":"12–20","publisher":"Nhà xuất bản Không Có","kind":"bai_bao"}"#,
            r#"{"problem":{"text":"Không nêu"},"objective":{"text":"Đánh giá tác động của tín dụng vi mô đến thu nhập hộ nông dân","source":"Trang 1"},"method":{"text":"Mô hình hồi quy PSM"},"data":{"text":"Khảo sát 450 hộ tại tỉnh Nghệ An năm 2019"},"findings":{"text":"Tín dụng vi mô làm tăng thu nhập hộ 35%"},"limits":"Mẫu chỉ ở một tỉnh","contribution":{"text":"Ngân hàng trung ương nên nới lỏng chính sách tiền tệ toàn cầu"}}"#,
        ]);
        let m = paper_meta_at(&base, src, "m").unwrap();
        assert_eq!(m.authors, vec!["Nguyễn Thị Hoa", "Lê Văn Bình"], "invented author dropped");
        assert_eq!((m.year.as_str(), m.issue.as_str(), m.pages.as_str()), ("2021", "290", "12-20"));
        assert_eq!(m.journal, "Tạp chí Kinh tế và Phát triển");
        assert!(m.publisher.is_empty(), "publisher not in text");
        assert!(m.title.starts_with("Tác động"));
        let s = paper_summary_at(&base, src, "Tín dụng vi mô", "m").unwrap();
        assert!(s.problem.text.is_empty());
        assert_eq!(s.objective.source, "Trang 1");
        assert!(s.data.text.contains("450"));
        assert!(s.findings.text.is_empty(), "35% is not in the paper");
        assert_eq!(s.limits.text, "Mẫu chỉ ở một tỉnh");
        assert!(s.contribution.text.is_empty());
        assert_eq!(s.dropped, 2);
        let seen = h.join().unwrap();
        assert!(seen[1]["prompt"].as_str().unwrap().contains("Tín dụng vi mô"));
    }

    #[test]
    fn vision_reads_images_through_ollama() {
        assert!(is_vision_model("gemma3:4b") && is_vision_model("qwen2.5vl:7b") && is_vision_model("llava:latest"));
        assert!(!is_vision_model("gemma3:1b") && !is_vision_model("qwen3:4b"));
        let (base, h) = fake_ollama(vec!["```text\nCỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nSố tiền: 8.000.000 đồng\n```"]);
        let out = vision_read_at(&base, "gemma3:4b", &[0x89, b'P', b'N', b'G']).unwrap();
        assert_eq!(out, "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nSố tiền: 8.000.000 đồng");
        let seen = h.join().unwrap();
        assert_eq!(seen[0]["images"][0], "iVBORw==");
        assert_eq!(seen[0]["options"]["temperature"], 0);
        assert!(seen[0]["prompt"].as_str().unwrap().contains("không đoán"));
    }
}
