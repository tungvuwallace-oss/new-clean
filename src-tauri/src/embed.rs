use fastembed::{EmbeddingModel, InitOptions, TextEmbedding};
use std::path::PathBuf;

/// Local embedding engine wrapping a MultilingualE5Small ONNX model (384-d,
/// multilingual incl. Vietnamese). The model is loaded from `cache_dir`; if it
/// isn't there yet it is fetched once, then reused offline.
pub struct Embedder {
    model: TextEmbedding,
}

impl Embedder {
    pub fn new(cache_dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&cache_dir).ok();
        // Leave CPU headroom for the UI: cap the model's inference threads so a
        // heavy index job doesn't saturate every core and make the app lag.
        if std::env::var("OMP_NUM_THREADS").is_err() {
            std::env::set_var("OMP_NUM_THREADS", "4");
        }
        if std::env::var("ORT_INTRA_OP_NUM_THREADS").is_err() {
            std::env::set_var("ORT_INTRA_OP_NUM_THREADS", "4");
        }
        let opts = InitOptions::new(EmbeddingModel::MultilingualE5Small)
            .with_cache_dir(cache_dir)
            .with_show_download_progress(true);
        let model = TextEmbedding::try_new(opts).map_err(|e| e.to_string())?;
        Ok(Self { model })
    }

    /// Embed passages (documents to be indexed). E5 wants a "passage:" prefix.
    /// A small batch size bounds peak memory (important on low-RAM machines).
    pub fn embed_passages(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let prefixed: Vec<String> = texts.iter().map(|t| format!("passage: {t}")).collect();
        self.model
            .embed(prefixed, Some(8))
            .map_err(|e| e.to_string())
    }

    /// Embed a search query. E5 wants a "query:" prefix. (Used by T4.)
    pub fn embed_query(&self, query: &str) -> Result<Vec<f32>, String> {
        let out = self
            .model
            .embed(vec![format!("query: {query}")], None)
            .map_err(|e| e.to_string())?;
        out.into_iter().next().ok_or_else(|| "no embedding".to_string())
    }
}
