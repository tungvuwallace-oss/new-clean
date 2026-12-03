//! Lite flavor stand-in for `embed.rs` (built without the `ai` feature).
//!
//! Keeps the exact same API so the rest of the app compiles unchanged, but
//! never loads ONNX Runtime or a model: `Embedder::new` always fails, so every
//! semantic feature degrades the same way it does when the model is missing
//! (keyword search / rule-based sort keep working).
use std::path::PathBuf;

pub struct Embedder {
    _never: (),
}

const MSG: &str = "Bản Lite không có AI (embedding). Dùng bản Full để tìm kiếm ngữ nghĩa.";

impl Embedder {
    pub fn new(_cache_dir: PathBuf) -> Result<Self, String> {
        Err(MSG.to_string())
    }

    pub fn embed_passages(&self, _texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        Err(MSG.to_string())
    }

    pub fn embed_query(&self, _query: &str) -> Result<Vec<f32>, String> {
        Err(MSG.to_string())
    }
}
