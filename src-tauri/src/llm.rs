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
            "model": model, "prompt": prompt, "stream": false, "options": { "temperature": 0.2 }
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

/// POST a JSON-mode prompt and parse the model's JSON answer.
fn generate_json(base: &str, model: &str, prompt: &str, timeout_s: u64) -> Result<serde_json::Value, String> {
    let resp = ureq::post(&format!("{base}/api/generate"))
        .timeout(Duration::from_secs(timeout_s))
        .send_json(serde_json::json!({
            "model": model, "prompt": prompt, "stream": false, "format": "json",
            "options": { "temperature": 0 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let raw = body["response"].as_str().unwrap_or("").trim();
    serde_json::from_str(raw).map_err(|_| "AI trả lời không đúng dạng".to_string())
}

/// What kind of paper an OCR text is, and whose. Returns (kind id from `ids`
/// or None, owner name as written or None). The caller checks the name
/// against the text; an id outside `ids` is dropped here.
pub fn classify_paper(text: &str, ids: &[&str], model: &str) -> Result<(Option<String>, Option<String>), String> {
    classify_paper_at(BASE, text, ids, model)
}

fn classify_paper_at(base: &str, text: &str, ids: &[&str], model: &str) -> Result<(Option<String>, Option<String>), String> {
    let clipped: String = text.chars().take(1500).collect();
    let prompt = format!(
        "Đây là chữ đọc (OCR) từ ảnh chụp một giấy tờ ở Việt Nam. Trả về DUY NHẤT một JSON:
{{\"kind\": <một trong: {ids} — hoặc null nếu không chắc>, \"owner\": <họ tên người đứng tên giấy tờ, CHÉP Y NGUYÊN từ văn bản, hoặc null>}}
Ý nghĩa: cccd = căn cước công dân; cmnd = chứng minh nhân dân; passport = hộ chiếu; birth = giấy khai sinh; marriage = đăng ký kết hôn; residence = xác nhận cư trú/hộ khẩu; driving = bằng lái xe; vehicle = đăng ký xe; land = sổ đỏ/sổ hồng; health_ins = thẻ BHYT; invoice = hoá đơn; statement = sao kê ngân hàng; payslip = phiếu lương; contract = hợp đồng; degree = bằng tốt nghiệp; transcript = bảng điểm/học bạ; cv = sơ yếu lý lịch; health_check = giấy khám sức khoẻ.
Không đoán, không bịa. Chỉ trả JSON.

VĂN BẢN:
{clipped}",
        ids = ids.join(", ")
    );
    let v = generate_json(base, model, &prompt, 60)?;
    let kind = v["kind"].as_str().map(str::trim).filter(|k| ids.contains(k)).map(String::from);
    let owner = v["owner"].as_str().map(str::trim).filter(|o| !o.is_empty()).map(String::from);
    Ok((kind, owner))
}

/// Invoice fields from OCR text, as the model read them. The caller keeps a
/// value only when it really occurs in the text (`papers::merge_model_invoice`).
pub fn invoice_fields(text: &str, model: &str) -> Result<serde_json::Value, String> {
    invoice_fields_at(BASE, text, model)
}

fn invoice_fields_at(base: &str, text: &str, model: &str) -> Result<serde_json::Value, String> {
    let clipped: String = text.chars().take(3000).collect();
    let prompt = format!(
        "Đây là chữ đọc (OCR) từ một hoá đơn ở Việt Nam. Trả về DUY NHẤT một JSON với các khoá:
\"seller\" (tên người bán), \"seller_tax\" (mã số thuế người bán), \"buyer\" (tên người mua), \"buyer_tax\", \"series\" (ký hiệu hoá đơn), \"number\" (số hoá đơn), \"date\" (ngày lập, dạng YYYY-MM-DD), \"before_tax\" (tiền trước thuế, số), \"tax\" (tiền thuế, số), \"total\" (tổng tiền thanh toán, số).
CHÉP Y NGUYÊN từ văn bản; trường nào không có thì để null. Không đoán, không tính toán thêm.

VĂN BẢN:
{clipped}"
    );
    let v = generate_json(base, model, &prompt, 90)?;
    if !v.is_object() {
        return Err("AI trả lời không đúng dạng".into());
    }
    Ok(v)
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
            "options": { "temperature": 0.3 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    Ok(body["response"].as_str().unwrap_or("").trim().to_string())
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
            "options": { "temperature": 0.3 }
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
    let prompt = format!(
        "{personalization}{history_block}Bạn là trợ lý trả lời câu hỏi CHỈ dựa trên các đoạn trích được cung cấp dưới đây.\n\nQUY TẮC QUAN TRỌNG NHẤT (BẮT BUỘC):\n1. NGÔN NGỮ: Trả lời bằng ĐÚNG ngôn ngữ của câu hỏi — câu hỏi tiếng Việt thì trả lời HOÀN TOÀN bằng tiếng Việt; câu hỏi tiếng Anh thì trả lời bằng tiếng Anh. TUYỆT ĐỐI KHÔNG dùng ngôn ngữ nào khác (không Indonesia, Mã Lai, Trung, Nhật...).\n2. CHỈ dùng thông tin XUẤT HIỆN TRONG các đoạn trích bên dưới. TUYỆT ĐỐI KHÔNG dùng kiến thức có sẵn của bạn, KHÔNG suy đoán, KHÔNG thêm ví dụ/nguồn/tổ chức bên ngoài.\n3. Nếu các đoạn KHÔNG chứa thông tin trả lời câu hỏi, chỉ trả lời ĐÚNG một câu: \"Không tìm thấy thông tin này trong nguồn.\" — rồi DỪNG. Không bịa, không nói kiến thức chung.\n4. Không nêu tên, con số, tổ chức hay sự kiện nếu chúng không có trong các đoạn.\n5. KHÔNG ghi nhãn nguồn hay ký hiệu như [1], [nguồn] trong câu trả lời.\n\nCÁC ĐOẠN:
{ctx}
CÂU HỎI: {query}

TRẢ LỜI:"
    );

    let resp = ureq::post(&format!("{BASE}/api/generate"))
        .timeout(Duration::from_secs(180))
        .send_json(serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            // Larger context window: the prompt now carries conversation history +
            // up to 8 evidence passages + profile. The Ollama default (~2048) would
            // truncate and drop evidence, hurting grounded answers. 4096 fits on 8GB.
            "options": { "temperature": 0.2, "num_ctx": 4096 }
        }))
        .map_err(|e| format!("Không gọi được Ollama: {e}"))?;
    let body: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    Ok(clean_answer(body["response"].as_str().unwrap_or("")))
}

/// Strip leaked prompt scaffolding from a model answer: stray "[nguồn]"/"[source]"
/// labels, a leading "TRẢ LỜI:" echo, and inline citation brackets like "[1]".
fn clean_answer(raw: &str) -> String {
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
    use std::io::Read;

    #[test]
    fn paper_helpers_validate_model_output() {
        let (base, h) = fake_ollama(vec![
            r#"{"kind":"cccd","owner":"NGUYỄN VĂN AN"}"#,
            r#"{"kind":"nuclear_codes","owner":""}"#,
            r#"{"seller":"Cửa hàng Hoa Mai","total":350000}"#,
            "[1,2,3]",
        ]);
        let ids = ["cccd", "birth"];
        let (k, o) = classify_paper_at(&base, "CĂN CƯỚC ... NGUYỄN VĂN AN", &ids, "m").unwrap();
        assert_eq!((k.as_deref(), o.as_deref()), (Some("cccd"), Some("NGUYỄN VĂN AN")));
        let (k, o) = classify_paper_at(&base, "x", &ids, "m").unwrap();
        assert_eq!((k, o), (None, None), "unknown kind and empty owner are dropped");
        let v = invoice_fields_at(&base, "HOÁ ĐƠN ... 350.000", "m").unwrap();
        assert_eq!(v["seller"], "Cửa hàng Hoa Mai");
        assert!(invoice_fields_at(&base, "x", "m").is_err(), "non-object JSON is rejected");
        let seen = h.join().unwrap();
        assert!(seen.iter().all(|r| r["format"] == "json"));
        assert!(seen[0]["prompt"].as_str().unwrap().contains("cccd, birth"));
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
}
