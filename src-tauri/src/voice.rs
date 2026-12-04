//! Full flavor: offline Vietnamese speech-to-text for the command box.
//!
//! whisper.cpp (via whisper-rs) runs entirely on this computer. The model
//! (~190 MB, multilingual "small", 5-bit quantised) is downloaded once on
//! first use into the app data folder — nothing is ever sent anywhere else.
//! The UI records the microphone, converts it to 16 kHz mono 16-bit PCM and
//! hands it over base64-encoded.

use base64::Engine;
use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

pub const MODEL_FILE: &str = "ggml-small-q5_1.bin";
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin";
/// The real file is ~190 MB; anything far smaller is an error page / cut-off download.
const MODEL_MIN_BYTES: u64 = 120 * 1024 * 1024;
const MODEL_MAX_BYTES: u64 = 400 * 1024 * 1024;
/// ggml model files start with the magic 0x67676d6c ("lmgg" little-endian).
const GGML_MAGIC: [u8; 4] = [0x6c, 0x6d, 0x67, 0x67];
/// At most 30 s of audio per request (whisper's window); the UI stops at 15 s.
const MAX_SAMPLES: usize = 16_000 * 30;
/// Words the app's commands use — biases recognition toward them.
const PROMPT: &str = "Nén PDF dưới 2 MB, gộp PDF, tách PDF, chuyển Word sang PDF, giải nén, dọn dẹp file trùng, ảnh mờ, ảnh chụp màn hình, Tải về, màn hình nền, Zalo, hoá đơn điện tử, két sắt, đóng dấu bản sao, hồ sơ nộp online, chuyển file sang điện thoại.";

#[derive(Serialize)]
pub struct VoiceStatus {
    pub available: bool,
    pub model_ready: bool,
    pub model_path: String,
    pub download_mb: u32,
}

pub fn model_path(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join(MODEL_FILE)
}

fn model_ok(p: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(p) else { return false };
    if meta.len() < MODEL_MIN_BYTES || meta.len() > MODEL_MAX_BYTES {
        return false;
    }
    let mut head = [0u8; 4];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == GGML_MAGIC
}

pub fn status(data_dir: &Path) -> VoiceStatus {
    let p = model_path(data_dir);
    VoiceStatus { available: true, model_ready: model_ok(&p), model_path: p.to_string_lossy().into(), download_mb: 190 }
}

/// Download the model once with the system `curl` (macOS / Windows 10+ ship it;
/// the app's HTTP client has no TLS): write to `.part`, poll its size for
/// progress, check size + ggml magic, then rename into place.
pub fn download(data_dir: &Path, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let dest = model_path(data_dir);
    if model_ok(&dest) {
        return Ok(());
    }
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    let part = dest.with_extension("bin.part");
    let _ = std::fs::remove_file(&part);
    let total = 190 * 1024 * 1024;
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-L", "--fail", "-s", "--max-filesize", &MODEL_MAX_BYTES.to_string(), "-o"]).arg(&part).arg(MODEL_URL);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("Không chạy được curl: {e}"))?;
    let ok = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(st) => break st.success(),
            None => {
                progress(std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0), total);
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
    };
    if !ok || !model_ok(&part) {
        let _ = std::fs::remove_file(&part);
        return Err("Không tải được mô hình giọng nói (cần Internet một lần, ~190 MB). Thử lại sau.".into());
    }
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    progress(total, total);
    Ok(())
}

fn ctx_slot() -> &'static Mutex<Option<WhisperContext>> {
    static SLOT: OnceLock<Mutex<Option<WhisperContext>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// 16-bit little-endian PCM → f32 in [-1, 1].
pub fn pcm16_to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
}

/// Transcribe base64 16 kHz mono PCM16 to Vietnamese text.
pub fn transcribe(data_dir: &Path, pcm_b64: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(pcm_b64)
        .map_err(|_| "Dữ liệu âm thanh không hợp lệ".to_string())?;
    let mut samples = pcm16_to_f32(&bytes);
    if samples.len() < 16_000 / 2 {
        return Err("Đoạn ghi âm quá ngắn — giữ nút micro và nói rõ hơn.".into());
    }
    samples.truncate(MAX_SAMPLES);
    let path = model_path(data_dir);
    if !model_ok(&path) {
        return Err("Chưa có mô hình giọng nói.".into());
    }
    let mut slot = ctx_slot().lock().map_err(|_| "Bộ nhận giọng nói đang bận".to_string())?;
    if slot.is_none() {
        let ctx = WhisperContext::new_with_params(&path, WhisperContextParameters::default())
            .map_err(|e| format!("Không mở được mô hình giọng nói: {e}"))?;
        *slot = Some(ctx);
    }
    let ctx = slot.as_ref().unwrap();
    let mut state = ctx.create_state().map_err(|e| e.to_string())?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("vi"));
    params.set_initial_prompt(PROMPT);
    params.set_n_threads(std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4));
    params.set_no_timestamps(true);
    params.set_single_segment(true);
    params.set_suppress_nst(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    state.full(params, &samples).map_err(|e| format!("Nhận giọng nói lỗi: {e}"))?;
    let mut text = String::new();
    for seg in state.as_iter() {
        if let Ok(s) = seg.to_str_lossy() {
            text.push_str(&s);
        }
    }
    Ok(clean_text(&text))
}

// ---- Step 4: long recordings (lectures, meetings) --------------------------

/// Bias for lectures / meetings (punctuation + common academic words).
const LONG_PROMPT: &str = "Bài giảng, cuộc họp bằng tiếng Việt, có dấu câu đầy đủ. Khái niệm, định nghĩa, ví dụ, kết luận, phân công.";
/// Phrases whisper invents on silence / music (frequent on Vietnamese audio).
const HALLUCINATIONS: &[&str] = &["subscribe", "đăng ký kênh", "ghiền mì gõ", "like và share", "cảm ơn các bạn đã theo dõi", "hẹn gặp lại các bạn trong những video"];
/// Audio is fed in 2-minute pieces: progress + cancel stay responsive.
const PIECE_SECS: u32 = 120;

pub fn cancel_flag() -> &'static AtomicBool {
    static C: AtomicBool = AtomicBool::new(false);
    &C
}

pub struct Transcript {
    pub text: String,
    pub seconds: f64,
    pub cancelled: bool,
}

/// Is this segment real speech worth keeping?
pub fn keep_segment(text: &str, prev: &str) -> bool {
    let t = text.trim();
    let low = t.to_lowercase();
    !t.is_empty() && t != prev.trim() && !HALLUCINATIONS.iter().any(|h| low.contains(h)) && t.chars().any(|c| c.is_alphanumeric())
}

pub fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Segments → paragraphs of ~45 s, each starting with its [mm:ss] time.
pub struct Paragrapher {
    pub out: String,
    cur: String,
    start: f64,
}

impl Paragrapher {
    pub fn new() -> Self {
        Paragrapher { out: String::new(), cur: String::new(), start: 0.0 }
    }
    pub fn push(&mut self, t0: f64, text: &str) {
        if self.cur.is_empty() {
            self.start = t0;
        }
        if !self.cur.is_empty() {
            self.cur.push(' ');
        }
        self.cur.push_str(text.trim());
        let long = t0 - self.start > 45.0 || self.cur.chars().count() > 600;
        if long && self.cur.ends_with(['.', '?', '!', '…']) {
            self.flush();
        }
    }
    pub fn flush(&mut self) {
        if !self.cur.is_empty() {
            self.out.push_str(&format!("[{}] {}\n\n", crate::audio::fmt_ts(self.start), self.cur));
            self.cur.clear();
        }
    }
}

/// Transcribe a whole recording (any length) into timestamped Vietnamese text.
pub fn transcribe_file(data_dir: &Path, audio: &Path, progress: &dyn Fn(f64, f64)) -> Result<Transcript, String> {
    let path = model_path(data_dir);
    if !model_ok(&path) {
        return Err("Chưa có mô hình giọng nói — tải trong Cài đặt (một lần, ~190 MB).".into());
    }
    cancel_flag().store(false, Ordering::SeqCst);
    let total = crate::audio::duration_secs(audio).unwrap_or(0.0);
    let mut slot = ctx_slot().lock().map_err(|_| "Bộ nhận giọng nói đang bận".to_string())?;
    if slot.is_none() {
        let ctx = WhisperContext::new_with_params(&path, WhisperContextParameters::default())
            .map_err(|e| format!("Không mở được mô hình giọng nói: {e}"))?;
        *slot = Some(ctx);
    }
    let ctx = slot.as_ref().unwrap();
    let mut state = ctx.create_state().map_err(|e| e.to_string())?;
    let threads = std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4);
    let mut para = Paragrapher::new();
    let mut offset = 0.0f64;
    let mut prev = String::new();
    let mut tail = String::new();
    let mut err: Option<String> = None;
    progress(0.0, total);
    crate::audio::decode_stream(audio, PIECE_SECS, &mut |piece| {
        if cancel_flag().load(Ordering::SeqCst) {
            return false;
        }
        let secs = piece.len() as f64 / crate::audio::RATE as f64;
        // Silence (breaks, pauses): skip — saves time and avoids invented text.
        if rms(piece) >= 0.003 {
            let prompt = if tail.is_empty() { LONG_PROMPT.to_string() } else { tail.clone() };
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_language(Some("vi"));
            params.set_initial_prompt(&prompt);
            params.set_n_threads(threads);
            params.set_no_timestamps(false);
            params.set_single_segment(false);
            params.set_suppress_nst(true);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_special(false);
            params.set_print_timestamps(false);
            params.set_abort_callback_safe(|| cancel_flag().load(Ordering::SeqCst));
            if let Err(e) = state.full(params, piece) {
                if !cancel_flag().load(Ordering::SeqCst) {
                    err = Some(format!("Nhận giọng nói lỗi: {e}"));
                }
                return false;
            }
            for seg in state.as_iter() {
                let Ok(t) = seg.to_str_lossy() else { continue };
                let t = clean_text(&t);
                if keep_segment(&t, &prev) {
                    para.push(offset + seg.start_timestamp() as f64 / 100.0, &t);
                    prev = t;
                }
            }
            tail = para_tail(&para, &prev);
        }
        offset += secs;
        progress(offset, total.max(offset));
        true
    })?;
    if let Some(e) = err {
        return Err(e);
    }
    para.flush();
    let cancelled = cancel_flag().load(Ordering::SeqCst);
    Ok(Transcript { text: para.out.trim().to_string(), seconds: offset, cancelled })
}

/// Last ~200 characters said, as the prompt for the next piece (keeps names
/// and terms consistent across pieces).
fn para_tail(_p: &Paragrapher, prev: &str) -> String {
    let chars: Vec<char> = prev.chars().collect();
    chars[chars.len().saturating_sub(200)..].iter().collect()
}

/// Trim whisper artefacts: "[âm nhạc]", "(tiếng ồn)", trailing dots.
pub fn clean_text(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in s.chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', '…', ' ']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_and_text_helpers() {
        let pcm = [0x00, 0x80, 0xff, 0x7f, 0x00, 0x00];
        let f = pcm16_to_f32(&pcm);
        assert_eq!(f.len(), 3);
        assert!((f[0] + 1.0).abs() < 1e-6 && f[1] > 0.999 && f[2] == 0.0);
        assert_eq!(clean_text(" [Âm nhạc] nén pdf dưới 2 MB (tiếng ồn)... "), "nén pdf dưới 2 MB");
    }

    #[test]
    fn long_recording_helpers() {
        assert!(keep_segment("Hôm nay chúng ta học chương 3.", ""));
        assert!(!keep_segment("Hãy subscribe cho kênh Ghiền Mì Gõ", ""));
        assert!(!keep_segment("Chương 3", "Chương 3"), "repeat dropped");
        assert!(!keep_segment(" ... ", ""));
        assert_eq!(rms(&[0.0; 10]), 0.0);
        let mut p = Paragrapher::new();
        p.push(0.0, "Hôm nay học về cung cầu.");
        p.push(30.0, "Cung là lượng hàng người bán muốn bán");
        p.push(50.0, "ở mỗi mức giá.");
        p.push(65.0, "Cầu thì ngược lại.");
        p.flush();
        assert_eq!(p.out, "[00:00] Hôm nay học về cung cầu. Cung là lượng hàng người bán muốn bán ở mỗi mức giá.\n\n[01:05] Cầu thì ngược lại.\n\n");
    }

    #[test]
    fn rejects_bad_model_and_short_audio() {
        let dir = std::env::temp_dir().join(format!("bz_voice_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("models")).unwrap();
        std::fs::write(model_path(&dir), b"<html>not a model</html>").unwrap();
        assert!(!status(&dir).model_ready);
        let short = base64::engine::general_purpose::STANDARD.encode(vec![0u8; 1000]);
        assert!(transcribe(&dir, &short).unwrap_err().contains("ngắn"));
        let long = base64::engine::general_purpose::STANDARD.encode(vec![0u8; 32_000]);
        assert!(transcribe(&dir, &long).unwrap_err().contains("mô hình"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
