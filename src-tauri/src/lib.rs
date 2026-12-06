use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager, State};

mod chunk;
mod cleaner;
mod similar;
mod tools;
mod office;
mod workdocs;
mod research;
mod rerank;
mod cloud;
mod sensitive;
mod invoice_text;
mod openwith;
mod backup;
mod secure;
mod telemetry;
mod update;
#[cfg(test)]
mod eval;
mod audio;
mod dossier;
mod transfer;
mod vault;
mod invoice;
mod finder;
#[cfg(feature = "ai")]
mod voice;
#[cfg(feature = "ai")]
mod embed;
// Lite flavor: same API, no ONNX Runtime/model — every call reports "not available".
#[cfg(not(feature = "ai"))]
#[path = "embed_lite.rs"]
mod embed;
mod enrich;
mod extract;
mod facts;
mod scan;
mod llm;
mod profile;
mod store;

use store::{DocMeta, IndexOutcome};

/// Identity of the local Rust core, returned to the UI over the bridge.
#[derive(Serialize)]
struct CoreInfo {
    name: String,
    version: String,
}

/// Prove the Rust <-> UI bridge works (from T0).
#[tauri::command]
fn ping() -> CoreInfo {
    CoreInfo {
        name: "Personal Data Layer Core".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

// ---- T1: session sources -------------------------------------------------

/// A single file the user brought into the session. Metadata only — T1 does
/// NOT read file contents (that is T2).
#[derive(Serialize, Clone)]
struct FileEntry {
    path: String,
    name: String,
    ext: String,
    kind: String, // "document" | "image" | "audio" | "video"
    size: u64,
    modified: Option<u64>, // unix seconds, if readable
}

/// Result of scanning a folder the user picked.
#[derive(Serialize)]
struct FolderScan {
    path: String,
    name: String,
    files: Vec<FileEntry>,
    truncated: bool, // true if the file cap was reached
}

/// Map a lowercase extension to the kind of source it is, or None to ignore.
fn classify(ext: &str) -> Option<&'static str> {
    match ext {
        "pdf" | "docx" | "txt" | "md" | "markdown" | "csv" | "xlsx" | "xls" => Some("document"),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "heic" => Some("image"),
        "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" => Some("audio"),
        "mp4" | "mov" | "mkv" | "avi" | "webm" => Some("video"),
        _ => None,
    }
}

fn make_entry(p: &Path) -> Option<FileEntry> {
    let name = p.file_name()?.to_string_lossy().to_string();
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let kind = classify(&ext)?;
    let meta = fs::metadata(p).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    Some(FileEntry {
        path: p.to_string_lossy().to_string(),
        name,
        ext,
        kind: kind.to_string(),
        size,
        modified,
    })
}

const MAX_FILES: usize = 10_000;

/// Recursively collect supported files, skipping hidden entries and noise dirs.
/// Only ever touches the folder the user explicitly picked.
fn walk(dir: &Path, out: &mut Vec<FileEntry>) {
    if out.len() >= MAX_FILES {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_FILES {
            return;
        }
        let fname = entry.file_name().to_string_lossy().to_string();
        if fname.starts_with('.') || fname == "node_modules" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else if let Some(e) = make_entry(&path) {
            out.push(e);
        }
    }
}

#[tauri::command(async)]
fn scan_folder(path: String) -> FolderScan {
    let p = Path::new(&path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone());
    let mut files = Vec::new();
    walk(p, &mut files);
    let truncated = files.len() >= MAX_FILES;
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    FolderScan {
        path: path.clone(),
        name,
        files,
        truncated,
    }
}

/// Describe loose files the user added directly (metadata only).
#[tauri::command(async)]
fn describe_files(paths: Vec<String>) -> Vec<FileEntry> {
    paths
        .iter()
        .filter_map(|s| make_entry(Path::new(s)))
        .collect()
}

/// Classify dropped paths (files vs folders) so the UI can route them:
/// folders -> scan+add, files -> add as loose sources.
#[tauri::command(async)]
fn describe_dropped(paths: Vec<String>) -> Vec<BrowseEntry> {
    let mut out = Vec::new();
    for s in &paths {
        let p = Path::new(s);
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| s.clone());
        if p.is_dir() {
            out.push(BrowseEntry {
                path: s.clone(),
                name,
                is_dir: true,
                kind: None,
                size: 0,
            });
        } else if let Some(entry) = make_entry(p) {
            out.push(BrowseEntry {
                path: entry.path,
                name: entry.name,
                is_dir: false,
                kind: Some(entry.kind),
                size: entry.size,
            });
        }
    }
    out
}

// ---- T2: text extraction -------------------------------------------------

/// Extract normalized text blocks (with position locators) from a file.
/// Corrupt/unreadable files return ok=false with an error, never panic.
#[tauri::command(async)]
fn extract_text(path: String) -> extract::Extraction {
    extract::extract_text(&path)
}

// ---- T3: chunking + embedding + index ------------------------------------

use std::sync::atomic::{AtomicBool, Ordering};

/// Shared app state: the active index DB (swapped per session) and the
/// (lazily loaded) embedder.
struct AppState {
    db: Mutex<Option<rusqlite::Connection>>,
    embedder: Mutex<Option<embed::Embedder>>,
    model_dir: PathBuf,
    indexes_dir: PathBuf,
    global_db_path: PathBuf,
    current_session: Mutex<String>,
    cancel_index: AtomicBool,
    // The `ollama serve` process Asoka started itself (if any). Kept so we can
    // shut it down when the app exits. Stays None if Ollama was already running
    // (the user's own) — we never kill something we didn't start.
    ollama_child: Mutex<Option<std::process::Child>>,
}

fn safe_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

/// Build a `Command` whose PATH includes the common Homebrew / system bin dirs.
///
/// GUI apps launched from Finder (i.e. the packaged .app/.dmg) get a minimal
/// PATH that does NOT include `/opt/homebrew/bin` or `/usr/local/bin`, so bare
/// `Command::new("ollama"|"tesseract"|"pdftoppm")` fails there even when the
/// tools are installed (it works under `tauri dev` only because that inherits
/// the shell PATH). Prepending the standard dirs fixes detection in the .dmg.
pub(crate) fn tool_command(bin: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(bin);
    // GUI apps launch with a minimal PATH; on macOS, add the usual CLI locations
    // so tools like `ollama`, `mdfind`, `sysctl` resolve. On Windows/Linux the
    // default PATH is fine — and Windows uses `;` (not `:`), so we must NOT apply
    // the Unix-style munging there.
    #[cfg(target_os = "macos")]
    {
        let extra = "/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";
        let path = match std::env::var("PATH") {
            Ok(p) if !p.is_empty() => format!("{extra}:{p}"),
            _ => extra.to_string(),
        };
        cmd.env("PATH", path);
    }
    cmd
}

/// True if a directory is missing or has no files in it.
fn dir_is_empty(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(mut rd) => rd.next().is_none(),
        Err(_) => true,
    }
}

/// Recursively copy a directory tree (used to seed the bundled model into the
/// writable app-data cache on first run).
fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn doc_meta_of(path: &str) -> Option<DocMeta> {
    let p = Path::new(path);
    let name = p.file_name()?.to_string_lossy().to_string();
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let meta = fs::metadata(p).ok()?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some(DocMeta {
        path: path.to_string(),
        name,
        ext,
        size,
        mtime,
    })
}

#[derive(Serialize)]
struct IndexReport {
    indexed: usize,
    skipped: usize,
    failed: usize,
    chunks_added: usize,
    total_documents: i64,
    total_chunks: i64,
    elapsed_ms: u128,
    cancelled: bool,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
struct IndexProgress {
    done: usize,
    total: usize,
}

/// Index the given document paths: extract -> chunk -> embed -> store.
/// Incremental (unchanged files are skipped); safe to re-run; interruptible
/// via `cancel_indexing`.
#[tauri::command(async)]
fn index_sources(paths: Vec<String>, app: tauri::AppHandle, state: State<AppState>) -> IndexReport {
    let start = Instant::now();
    let total = paths.len();
    let sid = state.current_session.lock().unwrap().clone();
    state.cancel_index.store(false, Ordering::SeqCst);
    let mut report = IndexReport {
        indexed: 0,
        skipped: 0,
        failed: 0,
        chunks_added: 0,
        total_documents: 0,
        total_chunks: 0,
        elapsed_ms: 0,
        cancelled: false,
        error: None,
    };

    // Lazily load the embedding model (first index pays the cost).
    {
        let mut guard = state.embedder.lock().unwrap();
        if guard.is_none() {
            match embed::Embedder::new(state.model_dir.clone()) {
                Ok(e) => *guard = Some(e),
                Err(e) => {
                    report.error = Some(format!("Không nạp được model embedding: {e}"));
                    report.elapsed_ms = start.elapsed().as_millis();
                    return report;
                }
            }
        }
    }

    let now = now_secs();
    let mut db_guard = state.db.lock().unwrap();
    let db = match db_guard.as_mut() {
        Some(c) => c,
        None => {
            report.error = Some("Chưa chọn phiên làm việc".to_string());
            report.elapsed_ms = start.elapsed().as_millis();
            return report;
        }
    };
    for (i, path) in paths.iter().enumerate() {
        if state.cancel_index.load(Ordering::SeqCst) {
            report.cancelled = true;
            break;
        }
        let _ = app.emit("index-progress", IndexProgress { done: i, total });
        // Compute metadata first and skip unchanged docs *before* the expensive
        // extract + embed work — this is what keeps re-indexing cheap.
        let meta = match doc_meta_of(path) {
            Some(m) => m,
            None => {
                report.failed += 1;
                continue;
            }
        };
        if store::is_current(db, &meta) {
            report.skipped += 1;
            continue;
        }

        let ex = extract::extract_text(path);
        if !ex.ok || ex.blocks.is_empty() {
            report.failed += 1;
            continue;
        }
        let inblocks: Vec<chunk::InBlock> = ex
            .blocks
            .iter()
            .map(|b| chunk::InBlock {
                text: b.text.clone(),
                locator: b.locator.clone(),
                page: b.page,
            })
            .collect();
        let chunks = chunk::chunk_parent_child(&inblocks);
        if chunks.is_empty() {
            report.failed += 1;
            continue;
        }

        let texts: Vec<String> = chunks.iter().map(|c| c.text.clone()).collect();
        let embeddings = {
            let guard = state.embedder.lock().unwrap();
            match guard.as_ref().unwrap().embed_passages(&texts) {
                Ok(e) => e,
                Err(e) => {
                    report.error = Some(format!("Lỗi embedding: {e}"));
                    report.failed += 1;
                    continue;
                }
            }
        };

        match store::index_document(db, &meta, &chunks, &embeddings, now) {
            Ok(IndexOutcome::Indexed(n)) => {
                report.indexed += 1;
                report.chunks_added += n;
            }
            Ok(IndexOutcome::Skipped) => report.skipped += 1,
            Err(e) => {
                report.error = Some(format!("Lỗi lưu index: {e}"));
                report.failed += 1;
            }
        }
        if !sid.is_empty() {
            if let Some(doc_id) = store::doc_id_by_path(db, path) {
                let _ = store::link_session_doc(db, &sid, doc_id, now_secs() as i64);
            }
        }
        // Small pause between heavy files to keep the UI responsive.
        std::thread::sleep(std::time::Duration::from_millis(25));
    }

    let _ = app.emit("index-progress", IndexProgress { done: total, total });
    if let Ok((d, c)) = store::stats(db) {
        report.total_documents = d;
        report.total_chunks = c;
    }
    report.elapsed_ms = start.elapsed().as_millis();
    report
}

/// Current (documents, chunks) counts in the active index.
#[tauri::command(async)]
fn index_stats(state: State<AppState>) -> (i64, i64) {
    let sid = state.current_session.lock().unwrap().clone();
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => {
            if sid.is_empty() {
                store::stats(db).unwrap_or((0, 0))
            } else {
                store::session_stats(db, &sid).unwrap_or((0, 0))
            }
        }
        None => (0, 0),
    }
}

// ---- #4: two-phase indexing (text now, embeddings in background) ----------

/// Phase A: extract + chunk + store TEXT (+ FTS) only. Fast; makes keyword
/// search usable immediately. Embeddings are added later by `embed_pending`.
#[tauri::command(async)]
fn index_text(paths: Vec<String>, app: tauri::AppHandle, state: State<AppState>) -> IndexReport {
    let start = Instant::now();
    let total = paths.len();
    let sid = state.current_session.lock().unwrap().clone();
    state.cancel_index.store(false, Ordering::SeqCst);
    let mut report = IndexReport {
        indexed: 0,
        skipped: 0,
        failed: 0,
        chunks_added: 0,
        total_documents: 0,
        total_chunks: 0,
        elapsed_ms: 0,
        cancelled: false,
        error: None,
    };

    let mut db_guard = state.db.lock().unwrap();
    let db = match db_guard.as_mut() {
        Some(c) => c,
        None => {
            report.error = Some("Chưa chọn phiên làm việc".to_string());
            return report;
        }
    };

    for (i, path) in paths.iter().enumerate() {
        if state.cancel_index.load(Ordering::SeqCst) {
            report.cancelled = true;
            break;
        }
        let _ = app.emit("index-progress", IndexProgress { done: i, total });
        let meta = match doc_meta_of(path) {
            Some(m) => m,
            None => {
                report.failed += 1;
                continue;
            }
        };
        if store::is_current(db, &meta) {
            report.skipped += 1;
            continue;
        }
        let ex = extract::extract_text(path);
        if !ex.ok || ex.blocks.is_empty() {
            report.failed += 1;
            continue;
        }
        let inblocks: Vec<chunk::InBlock> = ex
            .blocks
            .iter()
            .map(|b| chunk::InBlock {
                text: b.text.clone(),
                locator: b.locator.clone(),
                page: b.page,
            })
            .collect();
        let chunks = chunk::chunk_parent_child(&inblocks);
        if chunks.is_empty() {
            report.failed += 1;
            continue;
        }
        match store::index_document_text(db, &meta, &chunks, now_secs()) {
            Ok(IndexOutcome::Indexed(n)) => {
                report.indexed += 1;
                report.chunks_added += n;
            }
            Ok(IndexOutcome::Skipped) => report.skipped += 1,
            Err(e) => {
                report.error = Some(format!("Lỗi lưu text: {e}"));
                report.failed += 1;
            }
        }
        // Global model: reference this document from the current session (no-op
        // duplicate-safe). The document itself is shared across sessions.
        if !sid.is_empty() {
            if let Some(doc_id) = store::doc_id_by_path(db, path) {
                let _ = store::link_session_doc(db, &sid, doc_id, now_secs() as i64);
            }
        }
    }
    let _ = app.emit("index-progress", IndexProgress { done: total, total });
    if let Ok((d, c)) = store::stats(db) {
        report.total_documents = d;
        report.total_chunks = c;
    }
    report.elapsed_ms = start.elapsed().as_millis();
    report
}

#[derive(Serialize)]
struct EmbedStatus {
    embedded: i64,
    total: i64,
    done: bool,
}

/// Phase B: embed one batch of not-yet-embedded chunks. Call repeatedly until
/// `done` is true. Keeps each call short so the UI stays responsive.
#[tauri::command(async)]
fn embed_pending(state: State<AppState>) -> Result<EmbedStatus, String> {
    ensure_embedder(&state)?;

    let pending = {
        let guard = state.db.lock().unwrap();
        let db = guard.as_ref().ok_or("Chưa chọn phiên làm việc")?;
        store::pending_chunks(db, 16).map_err(|e| e.to_string())?
    };

    if pending.is_empty() {
        let guard = state.db.lock().unwrap();
        let db = guard.as_ref().ok_or("Chưa chọn phiên làm việc")?;
        let (embedded, total) = store::embed_progress(db).map_err(|e| e.to_string())?;
        return Ok(EmbedStatus { embedded, total, done: true });
    }

    let texts: Vec<String> = pending.iter().map(|(_, t)| t.clone()).collect();
    let embeddings = {
        let guard = state.embedder.lock().unwrap();
        guard.as_ref().unwrap().embed_passages(&texts)?
    };
    let items: Vec<(i64, Vec<f32>)> = pending
        .iter()
        .map(|(id, _)| *id)
        .zip(embeddings)
        .collect();

    let (embedded, total) = {
        let mut guard = state.db.lock().unwrap();
        let db = guard.as_mut().ok_or("Chưa chọn phiên làm việc")?;
        store::add_embeddings(db, &items).map_err(|e| e.to_string())?;
        store::embed_progress(db).map_err(|e| e.to_string())?
    };
    Ok(EmbedStatus { embedded, total, done: false })
}

// ---- File browser (Finder-style) ----------------------------------------

#[derive(Serialize)]
struct BrowseEntry {
    path: String,
    name: String,
    is_dir: bool,
    kind: Option<String>, // for files: document | image | audio | video
    size: u64,
}

#[derive(Serialize)]
struct DirListing {
    path: String,
    parent: Option<String>,
    entries: Vec<BrowseEntry>,
}

/// List folders + supported files in a directory (for the in-app browser).
/// Hidden entries and node_modules are skipped; unsupported files are omitted.
#[tauri::command(async)]
fn list_dir(path: String) -> Result<DirListing, String> {
    let p = Path::new(&path);
    let rd = fs::read_dir(p).map_err(|e| format!("Không đọc được thư mục: {e}"))?;
    let mut entries = Vec::new();
    for ent in rd.flatten() {
        let ep = ent.path();
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let md = ent.metadata().ok();
        let is_dir = md.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        if is_dir {
            entries.push(BrowseEntry {
                path: ep.to_string_lossy().to_string(),
                name,
                is_dir: true,
                kind: None,
                size: 0,
            });
        } else {
            let ext = ep
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if let Some(kind) = classify(&ext) {
                entries.push(BrowseEntry {
                    path: ep.to_string_lossy().to_string(),
                    name,
                    is_dir: false,
                    kind: Some(kind.to_string()),
                    size: md.as_ref().map(|m| m.len()).unwrap_or(0),
                });
            }
        }
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let parent = p.parent().map(|pp| pp.to_string_lossy().to_string());
    Ok(DirListing {
        path,
        parent,
        entries,
    })
}

/// Common starting points (Home, Desktop, Documents, Downloads) that exist.
#[tauri::command(async)]
fn browse_roots(app: tauri::AppHandle) -> Vec<BrowseEntry> {
    let mut roots = Vec::new();
    if let Ok(home) = app.path().home_dir() {
        let candidates = [
            ("Nhà", home.clone()),
            ("Desktop", home.join("Desktop")),
            ("Documents", home.join("Documents")),
            ("Downloads", home.join("Downloads")),
        ];
        for (label, path) in candidates {
            if path.is_dir() {
                roots.push(BrowseEntry {
                    path: path.to_string_lossy().to_string(),
                    name: label.to_string(),
                    is_dir: true,
                    kind: None,
                    size: 0,
                });
            }
        }
    }
    roots
}

// ---- Dọn dẹp (Cleaner) ---------------------------------------------------

#[derive(Serialize, Clone)]
struct FileMeta {
    path: String,
    name: String,
    size: u64,
    #[serde(default)]
    mtime: i64, // unix seconds; 0 if unknown
}

/// Recursively scan a folder for the Cleaner (metadata only). Never follows
/// symlinks and never enters app-managed data (Library, *.photoslibrary, *.app…).
/// See cleaner.rs for the safety rules.
#[tauri::command(async)]
fn scan_files_deep(path: String) -> cleaner::ScanResult {
    cleaner::scan(&path, cleaner::SCAN_CAP)
}

/// Byte-for-byte duplicate detection over the scanned files (size → partial
/// fingerprint → full compare, hard links excluded). files[0] of each group is
/// the suggested copy to keep.
#[tauri::command(async)]
fn find_duplicates(files: Vec<cleaner::FileMeta>) -> cleaner::DupeReport {
    cleaner::find_duplicates(files)
}

/// Find images that LOOK alike (resized / re-compressed / near-identical shots)
/// using a perceptual hash — no AI. Emits `similar-progress` {done,total}.
/// Hashes are cached in app data by (path,size,mtime) so re-scans are instant.
#[tauri::command(async)]
fn find_similar_images(
    files: Vec<cleaner::FileMeta>,
    threshold: Option<u32>,
    app: tauri::AppHandle,
) -> similar::SimilarReport {
    let cache_path = app.path().app_data_dir().ok().map(|d| d.join("phash-cache.json"));
    let mut cache: similar::HashCache = cache_path
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let emit_app = app.clone();
    let report = similar::find_similar(
        &files,
        threshold.unwrap_or(similar::DEFAULT_THRESHOLD).min(16),
        &mut cache,
        &move |done, total| {
            let _ = emit_app.emit("similar-progress", serde_json::json!({ "done": done, "total": total }));
        },
    );
    // Keep the cache bounded: drop entries for files that no longer exist.
    if cache.len() > 50_000 {
        cache.retain(|p, _| Path::new(p).exists());
    }
    if let Some(p) = cache_path {
        if let Some(dir) = p.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string(&cache) {
            let _ = fs::write(p, json);
        }
    }
    report
}

// ---- Công cụ văn phòng (tools.rs) ------------------------------------------
// Every tool writes NEW files next to its inputs and never modifies an input.
// Progress is emitted as `tool-progress` {done,total}.

fn tool_progress(app: &tauri::AppHandle) -> impl Fn(usize, usize) + Sync {
    let app = app.clone();
    move |done, total| {
        let _ = app.emit("tool-progress", serde_json::json!({ "done": done, "total": total }));
    }
}

fn to_paths(paths: &[String]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

/// Zip files/folders. With `trash_originals`, the inputs go to the Trash ONLY
/// after the new archive was re-read and every file checked (count + bytes + CRC).
#[tauri::command(async)]
fn tool_zip(paths: Vec<String>, trash_originals: bool, app: tauri::AppHandle) -> Result<tools::ToolResult, String> {
    let mut res = tools::zip_paths(&to_paths(&paths), &tool_progress(&app))?;
    if trash_originals {
        let ok = res
            .outputs
            .first()
            .map(|z| tools::verify_zip(Path::new(z), res.count, res.bytes_in))
            .unwrap_or(false);
        if !ok {
            return Err("Đã tạo file nén nhưng kiểm tra lại không khớp — giữ nguyên bản gốc".into());
        }
        for p in &paths {
            if let Err(e) = trash::delete(p) {
                res.skipped.push(tools::Skipped { path: p.clone(), reason: format!("Không chuyển được vào Thùng rác: {e}") });
            }
        }
    }
    Ok(res)
}

#[tauri::command(async)]
fn tool_extract(paths: Vec<String>, app: tauri::AppHandle) -> Result<tools::ToolResult, String> {
    tools::extract_archives(&to_paths(&paths), &tool_progress(&app))
}

#[tauri::command(async)]
fn tool_images_to_pdf(paths: Vec<String>, app: tauri::AppHandle) -> Result<tools::ToolResult, String> {
    tools::images_to_pdf(&to_paths(&paths), &tool_progress(&app))
}

#[tauri::command(async)]
fn tool_pdf_merge(paths: Vec<String>, app: tauri::AppHandle) -> Result<tools::ToolResult, String> {
    tools::merge_pdfs(&to_paths(&paths), &tool_progress(&app))
}

#[tauri::command(async)]
fn tool_pdf_extract(path: String, pages: String) -> Result<tools::ToolResult, String> {
    tools::extract_pages(Path::new(&path), &pages)
}

#[tauri::command(async)]
fn tool_pdf_split(path: String, app: tauri::AppHandle) -> Result<tools::ToolResult, String> {
    tools::split_pages(Path::new(&path), &tool_progress(&app))
}

#[tauri::command(async)]
fn tool_pdf_rotate(path: String, degrees: i64, pages: String) -> Result<tools::ToolResult, String> {
    tools::rotate_pdf(Path::new(&path), degrees, &pages)
}

/// Shrink images into new "-nho" files. With `replace`, each original goes to
/// the Trash and the smaller file takes its name (only when that succeeded).
#[tauri::command(async)]
fn tool_shrink_images(
    paths: Vec<String>,
    options: tools::ShrinkOptions,
    replace: bool,
    app: tauri::AppHandle,
) -> tools::ShrinkResult {
    let mut res = tools::shrink_images(&to_paths(&paths), options, &tool_progress(&app));
    if replace {
        for f in res.files.iter_mut() {
            match trash::delete(&f.input) {
                Ok(_) => {
                    if let Ok(p) = tools::take_original_name(Path::new(&f.output), Path::new(&f.input)) {
                        f.output = p.to_string_lossy().to_string();
                    }
                }
                Err(e) => res.skipped.push(tools::Skipped {
                    path: f.input.clone(),
                    reason: format!("Đã tạo bản nhỏ nhưng không chuyển được bản gốc vào Thùng rác: {e}"),
                }),
            }
        }
    }
    res
}

#[derive(Serialize)]
struct DiskUsage {
    total: u64,
    free: u64,
}

/// Total / free bytes of the disk that holds the user's home folder.
#[tauri::command(async)]
fn disk_usage(app: tauri::AppHandle) -> Result<DiskUsage, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    disk_usage_of(&home)
}

#[cfg(unix)]
fn disk_usage_of(path: &Path) -> Result<DiskUsage, String> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let unit = st.f_frsize as u64;
    Ok(DiskUsage { total: st.f_blocks as u64 * unit, free: st.f_bavail as u64 * unit })
}

#[cfg(windows)]
fn disk_usage_of(path: &Path) -> Result<DiskUsage, String> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let (mut avail, mut total, mut _free_all) = (0u64, 0u64, 0u64);
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut _free_all)
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(DiskUsage { total, free: avail })
}

#[derive(Serialize)]
struct ZaloFolder {
    path: String,
    /// Bytes (best effort; capped walk).
    size: u64,
    /// What to show: "Zalo – tài khoản …6290" (Mac) or "Zalo Received Files".
    label: String,
}

/// Total bytes under `dir` (no symlinks; stops after `cap` entries).
fn dir_size(dir: &Path, cap: usize) -> u64 {
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > cap {
                return total;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else if ft.is_file() {
                total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

/// Where Zalo PC keeps files received in chats, under `home`:
/// - Windows: "Zalo Received Files" (Documents, Downloads, OneDrive…);
/// - Mac: ~/Library/Application Support/ZaloData/media/<account>/ZaloDownloads,
///   one folder per Zalo account signed in on this Mac.
/// Only these download folders — never Zalo's messages database.
fn zalo_candidates(home: &Path) -> Vec<(PathBuf, String)> {
    let win = "Zalo Received Files".to_string();
    let mut cands: Vec<(PathBuf, String)> = ["Documents", "Downloads", "", "Desktop"]
        .iter()
        .map(|d| (if d.is_empty() { home.to_path_buf() } else { home.join(d) }.join("Zalo Received Files"), win.clone()))
        .collect();
    if let Ok(rd) = fs::read_dir(home) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("OneDrive") {
                cands.push((e.path().join("Documents").join("Zalo Received Files"), win.clone()));
            }
        }
    }
    let media = home.join("Library").join("Application Support").join("ZaloData").join("media");
    if let Ok(rd) = fs::read_dir(&media) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            let tail: String = id.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
            cands.push((e.path().join("ZaloDownloads"), format!("Zalo – tài khoản …{tail}")));
        }
    }
    cands
}

#[tauri::command(async)]
fn zalo_folders(app: tauri::AppHandle) -> Vec<ZaloFolder> {
    let home = match app.path().home_dir() {
        Ok(h) => h,
        Err(_) => return Vec::new(),
    };
    zalo_found(&home)
}

fn zalo_found(home: &Path) -> Vec<ZaloFolder> {
    let mut out: Vec<ZaloFolder> = Vec::new();
    for (c, label) in zalo_candidates(home) {
        if c.is_dir() && !out.iter().any(|o| Path::new(&o.path) == c.as_path()) {
            let size = dir_size(&c, 400_000);
            out.push(ZaloFolder { path: c.to_string_lossy().to_string(), size, label });
        }
    }
    // Biggest first: "dọn Zalo" opens the one worth cleaning.
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

#[cfg(test)]
mod zalo_tests {
    use super::*;

    #[test]
    fn finds_zalo_downloads_on_mac_and_windows() {
        let home = std::env::temp_dir().join(format!("bz-zalo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let media = home.join("Library/Application Support/ZaloData/media");
        fs::create_dir_all(media.join("1561721025701066290/ZaloDownloads/2025-10")).unwrap();
        fs::write(media.join("1561721025701066290/ZaloDownloads/2025-10/bao-gia.pdf"), vec![0u8; 5000]).unwrap();
        fs::create_dir_all(media.join("2131595643366256826/ZaloDownloads")).unwrap();
        fs::write(media.join("2131595643366256826/ZaloDownloads/a.jpg"), vec![0u8; 100]).unwrap();
        fs::create_dir_all(media.join("999/Thumbs")).unwrap(); // no ZaloDownloads → ignored
        // The messages database next to media is never offered.
        fs::create_dir_all(home.join("Library/Application Support/ZaloData/Partitions/zalo")).unwrap();
        fs::create_dir_all(home.join("Documents/Zalo Received Files")).unwrap();
        let f = zalo_found(&home);
        let labels: Vec<&str> = f.iter().map(|z| z.label.as_str()).collect();
        assert_eq!(labels, vec!["Zalo – tài khoản …6290", "Zalo – tài khoản …6826", "Zalo Received Files"]);
        assert_eq!(f[0].size, 5000);
        assert!(f.iter().all(|z| z.path.ends_with("ZaloDownloads") || z.path.ends_with("Zalo Received Files")));
        fs::remove_dir_all(&home).ok();
    }
}

// ---- Giấy tờ & hạn: lịch cho điện thoại ------------------------------------

/// Is this a calendar file the app made (and nothing else)?
fn valid_ics(content: &str) -> bool {
    content.len() <= 512 * 1024 && content.starts_with("BEGIN:VCALENDAR\r\n") && content.trim_end().ends_with("END:VCALENDAR")
}

/// Write the reminders calendar (.ics). `dest` = where the user chose to save it;
/// none = a temporary copy to share with the phone over Wi-Fi.
#[tauri::command(async)]
fn papers_ics(content: String, dest: Option<String>, app: tauri::AppHandle) -> Result<String, String> {
    if !valid_ics(&content) {
        return Err("Lịch không hợp lệ".into());
    }
    let path = match dest {
        Some(d) if !d.is_empty() => {
            let p = PathBuf::from(d);
            let ok = p.extension().map(|e| e.eq_ignore_ascii_case("ics")).unwrap_or(false);
            if !ok {
                return Err("Tên file phải kết thúc bằng .ics".into());
            }
            p
        }
        _ => {
            let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            dir.join("Lich-giay-to-BIZZTALK.ics")
        }
    };
    std::fs::write(&path, content.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

#[cfg(test)]
mod ics_tests {
    #[test]
    fn only_calendars() {
        assert!(super::valid_ics("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n"));
        assert!(!super::valid_ics("#!/bin/sh\nrm -rf ~\n"));
        assert!(!super::valid_ics("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(!super::valid_ics(&format!("BEGIN:VCALENDAR\r\n{}END:VCALENDAR", "x".repeat(600_000))));
    }
}

// ---- Chuyển file qua Wi-Fi (transfer.rs) ---------------------------------

/// Start the local transfer server. Received files go to `dest` (default:
/// Downloads/BIZZTALK); `share` are files the phone may download.
#[tauri::command(async)]
fn transfer_start(dest: Option<String>, share: Vec<String>, app: tauri::AppHandle) -> Result<transfer::TransferInfo, String> {
    let dest = match dest {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => app.path().download_dir().map_err(|e| e.to_string())?.join("BIZZTALK"),
    };
    let emit_app = app.clone();
    transfer::start(
        dest,
        to_paths(&share),
        std::sync::Arc::new(move |ev| {
            let _ = emit_app.emit("transfer-event", ev);
        }),
    )
}

/// Windows: allow BIZZTALK through the firewall for devices on the local
/// network only (asks for admin via UAC). Windows' own prompt ticks only
/// "Private networks", so on a Wi-Fi marked Public the phone is silently blocked.
#[tauri::command(async)]
fn transfer_allow_firewall() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.to_string_lossy().replace('\'', "''");
        let rule = "BIZZTALK - chuyen file";
        let cmd = format!(
            "/c netsh advfirewall firewall delete rule name=\"{rule}\" >nul 2>&1 & netsh advfirewall firewall add rule name=\"{rule}\" dir=in action=allow program=\"{exe}\" enable=yes profile=any protocol=TCP remoteip=localsubnet"
        );
        let ps = format!(
            "$p = Start-Process -FilePath cmd.exe -ArgumentList '{}' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode",
            cmd.replace('\'', "''")
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        return Err("Chưa mở được tường lửa (bạn đã bấm Không ở hộp hỏi quyền quản trị, hoặc máy chặn).".into());
    }
    #[allow(unreachable_code)]
    Err("Chỉ cần trên Windows.".into())
}

#[tauri::command]
fn transfer_stop() {
    transfer::stop("user");
}

#[tauri::command]
fn transfer_current() -> Option<transfer::TransferInfo> {
    transfer::current()
}

// ---- Két sắt (vault.rs) ----------------------------------------------------

fn vault_dir(app: &tauri::AppHandle, dir: Option<String>) -> Result<PathBuf, String> {
    match dir {
        Some(d) if !d.is_empty() => Ok(PathBuf::from(d)),
        _ => Ok(app.path().document_dir().map_err(|e| e.to_string())?.join("BIZZTALK Ket sat")),
    }
}

#[tauri::command(async)]
fn vault_status(dir: Option<String>, app: tauri::AppHandle) -> Result<vault::VaultStatus, String> {
    Ok(vault::status(&vault_dir(&app, dir)?))
}

#[tauri::command(async)]
fn vault_create(dir: Option<String>, password: String, app: tauri::AppHandle) -> Result<(), String> {
    vault::create(&vault_dir(&app, dir)?, &password)
}

#[tauri::command(async)]
fn vault_unlock(dir: Option<String>, password: String, app: tauri::AppHandle) -> Result<(), String> {
    vault::unlock(&vault_dir(&app, dir)?, &password)
}

#[tauri::command]
fn vault_lock() {
    vault::lock();
}

#[tauri::command(async)]
fn vault_list() -> Result<Vec<vault::Entry>, String> {
    vault::list()
}

/// Seal files; with `trash_originals`, only originals that were verified
/// (decrypted back and compared) are moved to the Trash.
#[tauri::command(async)]
fn vault_add(paths: Vec<String>, trash_originals: bool) -> Result<vault::AddResult, String> {
    let mut r = vault::add(&to_paths(&paths))?;
    if trash_originals {
        for p in r.verified.clone() {
            if let Err(e) = trash::delete(&p) {
                r.skipped.push(tools::Skipped { path: p, reason: format!("Đã cất nhưng không chuyển được bản gốc vào Thùng rác: {e}") });
            }
        }
    }
    Ok(r)
}

#[tauri::command(async)]
fn vault_extract(ids: Vec<String>, dest: String) -> Result<Vec<String>, String> {
    vault::extract(&ids, Path::new(&dest))
}

/// Remove entries from the vault (to the Trash — still encrypted there).
#[tauri::command(async)]
fn vault_delete(ids: Vec<String>) -> Result<usize, String> {
    let mut n = 0;
    for p in vault::entry_paths(&ids)? {
        if trash::delete(&p).is_ok() {
            n += 1;
        }
    }
    Ok(n)
}

/// Files in Desktop / Documents / Downloads whose names look sensitive.
#[tauri::command(async)]
fn find_sensitive_files(app: tauri::AppHandle) -> Vec<vault::SensitiveFile> {
    let mut roots = Vec::new();
    for d in [app.path().desktop_dir(), app.path().document_dir(), app.path().download_dir()].into_iter().flatten() {
        if d.is_dir() {
            roots.push(d);
        }
    }
    let vault_root = vault_dir(&app, None).ok();
    vault::find_sensitive(&roots)
        .into_iter()
        .filter(|f| vault_root.as_ref().map(|v| !Path::new(&f.path).starts_with(v)).unwrap_or(true))
        .collect()
}

/// Deeper scan: read the CONTENT of files in Desktop / Documents / Downloads
/// (OCR for photos when `ocr`) to find ID papers, statements… with harmless
/// names. Capped at 3 minutes; `complete` = false when time ran out.
#[tauri::command(async)]
fn find_sensitive_content(app: tauri::AppHandle, ocr: bool, skip: Vec<String>) -> serde_json::Value {
    let mut roots = Vec::new();
    for d in [app.path().desktop_dir(), app.path().document_dir(), app.path().download_dir()].into_iter().flatten() {
        if d.is_dir() {
            roots.push(d);
        }
    }
    let vault_root = vault_dir(&app, None).ok();
    let skip: std::collections::HashSet<String> = skip.into_iter().collect();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    let (files, complete) = vault::find_sensitive_content(&roots, &skip, ocr, deadline, &tool_progress(&app));
    let files: Vec<_> = files
        .into_iter()
        .filter(|f| vault_root.as_ref().map(|v| !Path::new(&f.path).starts_with(v)).unwrap_or(true))
        .collect();
    serde_json::json!({ "files": files, "complete": complete })
}

/// E-invoices: parse XML, copy into month/seller folders, write Excel summary.
#[tauri::command(async)]
fn tool_invoices(paths: Vec<String>, model: Option<String>, app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    // Full: the local model fills gaps the rules could not read (PDF/photo only).
    let model = model.filter(|m| !m.is_empty() && llm::status().running);
    let fill = move |text: &str| model.as_deref().and_then(|m| llm::invoice_fields(text, m).ok());
    let rep = invoice::organize_with(&to_paths(&paths), &tool_progress(&app), Some(&fill))?;
    let from_text = rep.invoices.iter().filter(|i| !i.note.is_empty()).count();
    let total: f64 = rep.invoices.iter().map(|i| i.total).sum();
    Ok(serde_json::json!({
        "count": rep.invoices.len(),
        "duplicates": rep.duplicates,
        "total": total,
        "total_text": invoice::vn_money(total),
        "months": invoice::month_totals(&rep.invoices),
        "out_dir": rep.out_dir,
        "excel": rep.excel,
        "skipped": rep.skipped,
        "from_text": from_text,
    }))
}

/// Watermark ID copies (images / PDFs) with repeated diagonal text.
#[tauri::command(async)]
fn tool_watermark(paths: Vec<String>, options: dossier::WatermarkOptions, app: tauri::AppHandle) -> Result<tools::ToolResult, String> {
    dossier::watermark_files(&to_paths(&paths), &options, &tool_progress(&app))
}

/// Compress PDFs / images to fit under `target_bytes`.
#[tauri::command(async)]
fn tool_compress_target(paths: Vec<String>, target_bytes: u64, app: tauri::AppHandle) -> dossier::TargetResult {
    dossier::compress_to_target(&to_paths(&paths), target_bytes.max(50 * 1024), &tool_progress(&app))
}

/// Build one dossier PDF from photos of papers + PDFs (clean-up, watermark, size cap).
#[tauri::command(async)]
fn tool_dossier(paths: Vec<String>, options: dossier::DossierOptions, app: tauri::AppHandle) -> Result<dossier::TargetResult, String> {
    dossier::build_dossier(&to_paths(&paths), &options, &tool_progress(&app))
}

/// Which helper programs the Group-2 tools can use right now.
#[tauri::command(async)]
fn office_status() -> office::OfficeStatus {
    office::status()
}

/// Word/Excel/PowerPoint → PDF. LibreOffice first (own profile in app data);
/// on Windows, Microsoft Office when LibreOffice is missing.
#[tauri::command(async)]
fn tool_office_to_pdf(paths: Vec<String>, app: tauri::AppHandle) -> Result<tools::ToolResult, String> {
    let conv = if let Some(soffice) = office::find_soffice() {
        let profile = app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .join("libreoffice-profile");
        office::Converter::LibreOffice { soffice, profile }
    } else {
        let apps = office::find_ms_office();
        if apps.is_empty() {
            return Err("Máy chưa có LibreOffice (miễn phí) hay Microsoft Office để chuyển file".into());
        }
        office::Converter::MsOffice { apps }
    };
    Ok(office::convert_to_pdf(&conv, &to_paths(&paths), &tool_progress(&app)))
}

/// Compress PDFs: Ghostscript when installed, otherwise a basic lossless pass.
#[tauri::command(async)]
fn tool_pdf_compress(paths: Vec<String>, level: String, app: tauri::AppHandle) -> office::CompressResult {
    let gs = office::find_gs();
    office::compress_pdfs(gs.as_deref(), &to_paths(&paths), &level, &tool_progress(&app))
}

/// Run an automatic sort rule on `folder` (files directly inside, at least
/// `min_age_secs` old, never downloads in progress). Moves go to the undo log.
#[tauri::command(async)]
fn auto_sort_folder(folder: String, mode: String, min_age_secs: i64, state: State<AppState>) -> Result<cleaner::ApplyReport, String> {
    let rep = cleaner::auto_sort(&folder, &mode, min_age_secs.max(60), now_secs() as i64)?;
    relink_moved(&state, rep.done.iter().map(|m| (m.from.as_str(), m.to.as_str())));
    Ok(rep)
}

/// Move files to the OS Trash (recoverable — never a hard delete).
#[derive(Serialize)]
struct TrashResult {
    moved: Vec<String>,
    failed: Vec<TrashFailure>,
}

#[derive(Serialize)]
struct TrashFailure {
    path: String,
    error: String,
}

/// Move files to the OS trash, REPORTING per-file outcomes. Returns which paths
/// were actually trashed and which failed (with the reason) — so the UI only
/// removes truly-trashed files and can surface failures (e.g. macOS Full Disk
/// Access not granted). Previously errors were swallowed, which made files
/// vanish from the list while still sitting on disk.
#[tauri::command(async)]
fn move_to_trash(paths: Vec<String>) -> TrashResult {
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    for p in paths {
        match trash::delete(&p) {
            Ok(_) => moved.push(p),
            Err(e) => failed.push(TrashFailure { path: p, error: e.to_string() }),
        }
    }
    TrashResult { moved, failed }
}

/// Canary check: can we list the OS-protected folders (Desktop/Documents/
/// Downloads)? On macOS these require user consent (TCC) — a denied app
/// gets a silent empty result from mdfind with no error, so this canary is
/// how we detect it. On Windows this is essentially always true (no
/// equivalent blanket restriction), so the banner naturally stays hidden.
#[tauri::command(async)]
fn check_disk_access(app: tauri::AppHandle) -> bool {
    let home = match app.path().home_dir() {
        Ok(h) => h,
        Err(_) => return true,
    };
    for d in ["Desktop", "Documents", "Downloads"] {
        let p = home.join(d);
        if p.is_dir() && std::fs::read_dir(&p).is_err() {
            return false;
        }
    }
    true
}

/// Spotlight (`mdfind`) query → user files only.
fn spotlight_query(query: &str, limit: usize) -> Vec<String> {
    let is_user_file = |l: &&str| -> bool {
        l.starts_with("/Users/")
            && !l.contains("/Library/")
            && !l.contains("/.Trash/")
            && !l.contains("/.")
    };
    let run = |q: &str| -> Vec<String> {
        crate::tool_command("mdfind")
            .arg(q)
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .filter(is_user_file)
                    .take(limit)
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut hits = run(query);
    if hits.is_empty() {
        let esc = query.replace('\'', "\\'");
        hits = run(&format!("kMDItemDisplayName == '*{esc}*'c"));
    }
    hits
}

/// Fallback for when Spotlight is disabled / hasn't indexed the home folder:
/// walk the home directory and match files by NAME against the query tokens.
/// Metadata-only, budget-capped, skips heavy/hidden dirs.
/// True if a filename matches a query token. Tokens of 3+ chars match as a
/// substring; short tokens (e.g. Vietnamese 2-char syllables) must match a whole
/// word, so "vi" (from "tử vi") no longer matches "VISA".
fn filename_token_matches(lname: &str, token: &str) -> bool {
    if token.chars().count() >= 3 {
        lname.contains(token)
    } else {
        lname.split(|c: char| !c.is_alphanumeric()).any(|w| w == token)
    }
}

fn walk_filename_search(app: &tauri::AppHandle, query: &str, limit: usize) -> Vec<String> {
    let home = match app.path().home_dir() {
        Ok(h) => h,
        Err(_) => return Vec::new(),
    };
    let tokens: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 2)
        .map(|s| s.to_string())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let skip = ["Library", "node_modules", "Applications", ".Trash"];
    // Collect candidates with how many distinct query tokens each filename
    // matches, then return the best-matching files first (a file matching 3
    // tokens ranks above one matching 1) — kills spurious single-token hits.
    let mut scored: Vec<(usize, String)> = Vec::new();
    let mut stack = vec![home];
    let mut budget = 40000i32;
    let cand_cap = 400usize;
    while let Some(dir) = stack.pop() {
        if scored.len() >= cand_cap || budget <= 0 {
            break;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for ent in rd.flatten() {
            budget -= 1;
            if budget <= 0 {
                break;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || skip.contains(&name.as_str()) {
                continue;
            }
            let md = match ent.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            if md.is_dir() {
                stack.push(ent.path());
            } else {
                let lname = name.to_lowercase();
                let count = tokens.iter().filter(|t| filename_token_matches(&lname, t)).count();
                if count > 0 {
                    scored.push((count, ent.path().to_string_lossy().to_string()));
                    if scored.len() >= cand_cap {
                        break;
                    }
                }
            }
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(limit).map(|(_, p)| p).collect()
}

/// Find files anywhere in the user's space: Spotlight first (fast, searches
/// contents too), falling back to a filename walk if Spotlight returns nothing
/// (e.g. Spotlight indexing disabled on this Mac).
fn mdfind(app: &tauri::AppHandle, query: &str, limit: usize) -> Vec<String> {
    let hits = spotlight_query(query, limit);
    if !hits.is_empty() {
        hits
    } else {
        walk_filename_search(app, query, limit)
    }
}

/// Whole-machine file search via macOS Spotlight (`mdfind`) — searches names
/// AND contents the OS already indexed, across the disk, without us indexing
/// anything. Keyword-based (not semantic).
#[tauri::command(async)]
fn spotlight_search(query: String, app: tauri::AppHandle) -> Result<Vec<FileMeta>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for line in mdfind(&app, q, 50) {
        let p = Path::new(&line);
        if let Some(name) = p.file_name() {
            let size = p.metadata().map(|m| m.len()).unwrap_or(0);
            let mtime = p
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            files.push(FileMeta {
                path: line.clone(),
                name: name.to_string_lossy().to_string(),
                size,
                mtime,
            });
        }
    }
    Ok(files)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for i in 0..a.len().min(b.len()) {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

#[derive(Serialize, Clone)]
struct MachineSource {
    path: String,
    name: String,
    locator: String,
    text: String,
}
#[derive(Serialize)]
struct MachineAnswer {
    answer: String,
    sources: Vec<MachineSource>,
}

/// Whole-machine AI Q&A: Spotlight finds relevant files → we read only those
/// on demand → embed & pick the best passages → LLM answers grounded on them.
/// No pre-indexing of the disk (feasible on light hardware).
#[tauri::command(async)]
fn machine_answer(
    query: String,
    model: String,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> Result<MachineAnswer, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(MachineAnswer { answer: String::new(), sources: Vec::new() });    }

    // Personalization: prepend the user's profile (role + preferred style) to the
    // LLM prompt so answers fit them. Empty when no profile is set.
    let personalization = {
        let g = state.db.lock().unwrap();
        g.as_ref()
            .map(|db| profile::load_profile(db).to_prompt_context())
            .unwrap_or_default()
    };

    // 1) Turn the natural-language question into search keywords (Spotlight
    //    needs keywords, not a full sentence), then Spotlight → candidate files.
    use std::collections::HashSet;
    let mut queries = vec![q.to_string()];
    if let Ok(variants) = llm::rewrite(q, &model) {
        for v in variants {
            if !queries.contains(&v) {
                queries.push(v);
            }
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut paths: Vec<String> = Vec::new();
    for query in queries.iter().take(4) {
        for p in mdfind(&app, query, 6) {
            if seen.insert(p.clone()) {
                paths.push(p);
            }
            if paths.len() >= 8 {
                break;
            }
        }
        if paths.len() >= 8 {
            break;
        }
    }
    if paths.is_empty() {
        return Ok(MachineAnswer {
            answer: "Không tìm thấy file nào liên quan trên máy.".to_string(),
            sources: Vec::new(),
        });
    }

    // 2) Read + chunk only the top few files (on demand, bounded).
    let mut cand: Vec<MachineSource> = Vec::new();
    for path in paths.iter().take(5) {
        let ex = extract::extract_text(path);
        if !ex.ok || ex.blocks.is_empty() {
            continue;
        }
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        let inblocks: Vec<chunk::InBlock> = ex
            .blocks
            .iter()
            .map(|b| chunk::InBlock {
                text: b.text.clone(),
                locator: b.locator.clone(),
                page: b.page,
            })
            .collect();
        for c in chunk::chunk_blocks(&inblocks).into_iter().take(20) {
            cand.push(MachineSource {
                path: path.clone(),
                name: name.clone(),
                locator: c.locator,
                text: c.text,
            });
            if cand.len() >= 80 {
                break;
            }
        }
        if cand.len() >= 80 {
            break;
        }
    }
    if cand.is_empty() {
        return Ok(MachineAnswer {
            answer: "Tìm thấy file nhưng không đọc được nội dung để trả lời.".to_string(),
            sources: Vec::new(),
        });
    }

    // Drop duplicate passages (same file+locator, or same leading text) so the
    // same chunk can't fill several source slots.
    let cand = {
        let mut seen_key: HashSet<String> = HashSet::new();
        let mut out: Vec<MachineSource> = Vec::new();
        for c in cand.into_iter() {
            let tkey: String = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let tkey: String = tkey.chars().take(120).collect::<String>().to_lowercase();
            let key = format!("{}|{}|{}", c.name, c.locator, tkey);
            if seen_key.insert(key) {
                out.push(c);
            }
        }
        out
    };

    // 3) Embed query + candidate passages → pick the most relevant.
    ensure_embedder(&state)?;
    let (qemb, embs) = {
        let guard = state.embedder.lock().unwrap();
        let e = guard.as_ref().unwrap();
        let qemb = e.embed_query(q)?;
        let texts: Vec<String> = cand.iter().map(|c| c.text.clone()).collect();
        let embs = e.embed_passages(&texts)?;
        (qemb, embs)
    };
    let mut scored: Vec<(f32, usize)> = embs
        .iter()
        .enumerate()
        .map(|(i, e)| (cosine(&qemb, e), i))
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    // Diverse selection: pass 1 takes the best passage from each DISTINCT file
    // (so an "all documents" question sees many files, not one); pass 2 fills
    // the remaining slots with the next best-scored passages.
    const TOP_N: usize = 8;
    let mut top: Vec<usize> = Vec::new();
    let mut files_used: HashSet<String> = HashSet::new();
    for (_, i) in scored.iter() {
        if top.len() >= TOP_N {
            break;
        }
        if files_used.insert(cand[*i].name.clone()) {
            top.push(*i);
        }
    }
    if top.len() < TOP_N {
        let chosen: HashSet<usize> = top.iter().cloned().collect();
        for (_, i) in scored.iter() {
            if top.len() >= TOP_N {
                break;
            }
            if !chosen.contains(i) {
                top.push(*i);
            }
        }
    }

    // 4) Grounded LLM answer on the chosen passages.
    let contexts: Vec<llm::ContextItem> = top
        .iter()
        .map(|&i| llm::ContextItem {
            text: cand[i].text.clone(),
            source: format!("{} · {}", cand[i].name, cand[i].locator),
        })
        .collect();
    let answer = llm::answer(q, &model, &contexts, &personalization, "")?;
    let sources: Vec<MachineSource> = top.iter().map(|&i| cand[i].clone()).collect();
    Ok(MachineAnswer { answer, sources })
}

/// Request the current indexing pass to stop after the in-flight file.
#[tauri::command]
fn cancel_indexing(state: State<AppState>) {
    state.cancel_index.store(true, Ordering::SeqCst);
}

/// Count how many of the given paths are indexable documents (for a
/// pre-confirmation prompt before a large indexing job starts).
#[tauri::command]
fn count_documents(paths: Vec<String>) -> usize {
    paths
        .iter()
        .filter(|p| {
            Path::new(p)
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .and_then(|ext| classify(&ext))
                .map(|k| k == "document")
                .unwrap_or(false)
        })
        .count()
}

/// Full: offline voice input — status of the speech model.
#[tauri::command]
fn voice_status(app: tauri::AppHandle) -> serde_json::Value {
    #[cfg(feature = "ai")]
    {
        if let Ok(d) = app.path().app_data_dir() {
            return serde_json::to_value(voice::status(&d)).unwrap_or_default();
        }
    }
    let _ = &app;
    serde_json::json!({ "available": false, "model_ready": false, "model_path": "", "download_mb": 0 })
}

/// Full: download the speech model once (progress on "voice-progress").
#[tauri::command(async)]
fn voice_download(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(feature = "ai")]
    {
        use tauri::Emitter;
        let d = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let a = app.clone();
        return voice::download(&d, &move |done, total| {
            let _ = a.emit("voice-progress", serde_json::json!({ "done": done, "total": total }));
        });
    }
    #[allow(unreachable_code)]
    {
        let _ = app;
        Err("Bản Lite không có nhập giọng nói.".into())
    }
}

/// Full: transcribe base64 16 kHz mono PCM16 (Vietnamese) on this computer.
#[tauri::command(async)]
fn voice_transcribe(pcm: String, app: tauri::AppHandle) -> Result<String, String> {
    #[cfg(feature = "ai")]
    {
        let d = app.path().app_data_dir().map_err(|e| e.to_string())?;
        return voice::transcribe(&d, &pcm);
    }
    #[allow(unreachable_code)]
    {
        let _ = (app, pcm);
        Err("Bản Lite không có nhập giọng nói.".into())
    }
}

// ---- Local AI step 4: recordings + study pack -------------------------------

fn recordings_dir(app: &tauri::AppHandle) -> std::path::PathBuf {
    app.path().document_dir().unwrap_or_else(|_| std::env::temp_dir()).join("BIZZTALK").join("Ghi âm")
}

/// Start recording the microphone to Documents/BIZZTALK/Ghi âm/<name>.wav.
#[tauri::command(async)]
fn audio_rec_start(name: String, app: tauri::AppHandle) -> Result<String, String> {
    let mut g = audio::recorder().lock().map_err(|e| e.to_string())?;
    if g.is_some() {
        return Err("Đang ghi âm rồi.".into());
    }
    let wanted = recordings_dir(&app).join(format!("{}.wav", workdocs::safe_file_name(&name)));
    let r = audio::Recorder::start(&wanted)?;
    let p = r.path().to_string_lossy().to_string();
    *g = Some(r);
    Ok(p)
}

/// Append base64 PCM16 @16 kHz; returns seconds recorded so far.
#[tauri::command(async)]
fn audio_rec_append(pcm: String) -> Result<f64, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(pcm).map_err(|_| "Dữ liệu âm thanh không hợp lệ".to_string())?;
    let mut g = audio::recorder().lock().map_err(|e| e.to_string())?;
    g.as_mut().ok_or("Chưa bắt đầu ghi âm")?.append(&bytes)
}

#[derive(Serialize)]
struct RecDone {
    path: String,
    seconds: f64,
}

#[tauri::command(async)]
fn audio_rec_stop() -> Result<RecDone, String> {
    let r = audio::recorder().lock().map_err(|e| e.to_string())?.take().ok_or("Chưa bắt đầu ghi âm")?;
    let (p, seconds) = r.finish()?;
    Ok(RecDone { path: p.to_string_lossy().to_string(), seconds })
}

#[derive(Serialize)]
struct TranscriptDto {
    path: String,
    text: String,
    seconds: f64,
    cancelled: bool,
}

/// Full: transcribe a recording (progress on "transcribe-progress"); the text
/// is saved next to the recordings as "<name> - bản ghi.txt".
#[tauri::command(async)]
fn audio_transcribe(path: String, app: tauri::AppHandle) -> Result<TranscriptDto, String> {
    #[cfg(feature = "ai")]
    {
        use tauri::Emitter;
        let d = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let a = app.clone();
        let src = std::path::PathBuf::from(&path);
        let t = voice::transcribe_file(&d, &src, &move |done, total| {
            let _ = a.emit("transcribe-progress", serde_json::json!({ "done": done, "total": total }));
        })?;
        if t.text.trim().is_empty() {
            return Err(if t.cancelled { "Đã dừng chép lời.".into() } else { "Không nghe được lời nói nào trong file này.".into() });
        }
        let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Ghi am".into());
        let out = recordings_dir(&app).join(format!("{stem} - bản ghi.txt"));
        std::fs::create_dir_all(out.parent().unwrap()).map_err(|e| e.to_string())?;
        let body = format!(
            "BẢN GHI: {}\nThời lượng: {}{}\n(Chép lời tự động trên máy — có thể sai tên riêng, thuật ngữ; đối chiếu file ghi âm khi cần.)\n\n{}\n",
            src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            audio::fmt_ts(t.seconds),
            if t.cancelled { " (dừng giữa chừng)" } else { "" },
            t.text
        );
        let tmp = tools::temp_for(&out);
        std::fs::write(&tmp, &body).map_err(|e| e.to_string())?;
        let saved = tools::commit(&tmp, &out).map_err(|e| e.to_string())?;
        return Ok(TranscriptDto { path: saved.to_string_lossy().to_string(), text: t.text, seconds: t.seconds, cancelled: t.cancelled });
    }
    #[allow(unreachable_code)]
    {
        let _ = (path, app);
        Err("Chép lời ghi âm có ở bản Full (chạy AI trên máy).".into())
    }
}

#[tauri::command]
fn audio_transcribe_cancel() {
    #[cfg(feature = "ai")]
    voice::cancel_flag().store(true, std::sync::atomic::Ordering::SeqCst);
}

#[tauri::command(async)]
fn study_outline(text: String, title: String, model: String) -> Result<String, String> {
    llm::study_outline(&text, &title, &model)
}

#[tauri::command(async)]
fn study_cards(text: String, n: usize, model: String) -> Result<Vec<llm::Card>, String> {
    llm::study_cards(&text, n, &model)
}

#[tauri::command(async)]
fn study_quiz(text: String, n: usize, model: String) -> Result<Vec<llm::QuizQ>, String> {
    llm::study_quiz(&text, n, &model)
}

/// Local AI step 5: bibliographic details read offline (Lite + Full).
/// `text` = the first pages, already extracted by the UI.
#[tauri::command(async)]
fn research_meta(path: String, text: String) -> research::PaperMeta {
    research::meta_from_text(&text, research::pdf_info(std::path::Path::new(&path)))
}

#[tauri::command(async)]
fn research_meta_ai(text: String, model: String) -> Result<research::PaperMeta, String> {
    llm::paper_meta(&text, &model)
}

#[tauri::command(async)]
fn research_summary(text: String, title: String, model: String) -> Result<llm::PaperSummary, String> {
    llm::paper_summary(&text, &title, &model)
}

/// Local AI step 6: read an image or a scanned PDF with a vision model
/// (Gemma 3, Qwen2.5-VL… via Ollama). Returns blocks like extract_text.
#[tauri::command(async)]
fn vision_read(path: String, model: String) -> Result<Vec<extract::TextBlock>, String> {
    if !llm::is_vision_model(&model) {
        return Err("Mô hình này không đọc được ảnh — tải mô hình đọc ảnh trong Cài đặt.".into());
    }
    let ext = std::path::Path::new(&path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut images: Vec<(String, Vec<u8>)> = Vec::new();
    let tmp = std::env::temp_dir().join(format!("bz_vision_{}_{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    let _ = std::fs::create_dir_all(&tmp);
    let result = (|| {
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" => {
                images.push(("Ảnh".into(), std::fs::read(&path).map_err(|e| format!("Không mở được ảnh: {e}"))?));
            }
            "heic" | "heif" => {
                // iPhone photos: convert with the system's own tool (macOS sips).
                let out = tmp.join("anh.jpg");
                let ok = tool_command("sips").args(["-s", "format", "jpeg"]).arg(&path).arg("--out").arg(&out).output().map(|o| o.status.success()).unwrap_or(false);
                if !ok {
                    return Err("Ảnh HEIC chưa đọc được trên máy này — hãy xuất ảnh sang JPG.".to_string());
                }
                images.push(("Ảnh".into(), std::fs::read(&out).map_err(|e| e.to_string())?));
            }
            "pdf" => {
                const MAX_PAGES: u32 = 10;
                let ok = tool_command("pdftoppm").args(["-png", "-r", "110", "-l", &MAX_PAGES.to_string()]).arg(&path).arg(tmp.join("p")).output().map(|o| o.status.success()).unwrap_or(false);
                if !ok {
                    return Err("Để AI đọc PDF scan cần công cụ tách trang (poppler). Ảnh chụp thì đọc được ngay.".to_string());
                }
                let mut pages: Vec<std::path::PathBuf> = std::fs::read_dir(&tmp).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
                pages.sort();
                for (i, p) in pages.iter().enumerate() {
                    images.push((format!("Trang {}", i + 1), std::fs::read(p).map_err(|e| e.to_string())?));
                }
            }
            _ => return Err("Chỉ đọc được ảnh (JPG, PNG, HEIC…) và PDF scan.".to_string()),
        }
        let mut blocks = Vec::new();
        for (i, (loc, bytes)) in images.iter().enumerate() {
            let text = llm::vision_read(&model, bytes)?;
            if !text.trim().is_empty() {
                blocks.push(extract::TextBlock { index: i as u32, text, locator: format!("{loc} · AI đọc ảnh"), page: if ext == "pdf" { Some(i as u32 + 1) } else { None } });
            }
        }
        if blocks.is_empty() {
            return Err("AI không đọc được nội dung ảnh.".to_string());
        }
        Ok(blocks)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

// ---- Local AI step 6: advanced mode (own API key; the UI asks every time) ----

fn cloud_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn cloud_config_get(app: tauri::AppHandle) -> Result<cloud::CloudPublic, String> {
    Ok(cloud::public(cloud::load(&cloud_dir(&app)?).as_ref()))
}

#[tauri::command(async)]
fn cloud_config_set(base_url: String, model: String, key: String, app: tauri::AppHandle) -> Result<cloud::CloudPublic, String> {
    cloud::save(&cloud_dir(&app)?, &base_url, &model, &key)
}

#[tauri::command(async)]
fn cloud_config_clear(app: tauri::AppHandle) -> Result<(), String> {
    cloud::clear(&cloud_dir(&app)?);
    Ok(())
}

/// Answer (or summarize) with the user's own cloud model, same grounded prompt
/// as the local model. Called only after the user agreed in the consent dialog.
#[tauri::command(async)]
fn cloud_answer(
    query: String,
    contexts: Vec<llm::ContextItem>,
    history: Option<String>,
    summarize: bool,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let cfg = cloud::load(&cloud_dir(&app)?).ok_or("Chưa cài đặt chế độ nâng cao.")?;
    if contexts.is_empty() {
        return Ok("Không tìm thấy thông tin này trong nguồn.".to_string());
    }
    let h = history.unwrap_or_default();
    let prompt = if summarize { llm::summarize_prompt(&query, &contexts, &h) } else { llm::answer_prompt(&query, &contexts, "", &h) };
    cloud::complete(&cfg, &prompt)
}

/// Quick file search (names) across the home folder; index builds in the background.
#[tauri::command(async)]
fn quick_search(q: String, app: tauri::AppHandle) -> finder::SearchResult {
    let roots = finder::default_roots(app.path().home_dir().ok().as_deref());
    finder::query(roots, &q, 60)
}

/// The system-wide shortcut for quick search (⌘⇧Space / Ctrl+Shift+Space).
fn search_shortcut() -> tauri_plugin_global_shortcut::Shortcut {
    use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};
    #[cfg(target_os = "macos")]
    let m = Modifiers::SUPER | Modifiers::SHIFT;
    #[cfg(not(target_os = "macos"))]
    let m = Modifiers::CONTROL | Modifiers::SHIFT;
    Shortcut::new(Some(m), Code::Space)
}

/// Turn the system-wide quick-search shortcut on/off (a setting; another app may already own it).
#[tauri::command]
fn set_search_shortcut(enabled: bool, app: tauri::AppHandle) -> Result<bool, String> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let gs = app.global_shortcut();
    let sc = search_shortcut();
    let on = gs.is_registered(sc);
    if enabled && !on {
        gs.register(sc).map_err(|e| format!("Phím tắt đang được ứng dụng khác dùng: {e}"))?;
    } else if !enabled && on {
        gs.unregister(sc).map_err(|e| e.to_string())?;
    }
    Ok(enabled)
}

/// Full: free-form command → structured action (validated again in the UI).
#[tauri::command(async)]
fn ai_parse_command(text: String, model: String) -> Result<serde_json::Value, String> {
    llm::parse_command(&text, &model)
}

/// Ollama status + downloaded models.
#[tauri::command(async)]
fn ollama_status() -> llm::OllamaStatus {
    llm::status()
}

/// A snapshot of what this machine can do, used to route features and pick
/// models/chunking. Tiers: 0 = file search only, 1 = local AI (small model),
/// 2 = local AI (larger model / topic clustering), 3 = server (Graph RAG).
#[derive(Clone, Serialize)]
struct Capability {
    ram_gb: u32,
    cpu_cores: u32,
    tier: u8,
    class: String, // "low" | "mid" | "high"
    // signals
    ollama_running: bool,
    ollama_installed: bool,
    models: Vec<String>,
    ocr_ready: bool,
    server_configured: bool,
    // recommended defaults (user may override)
    suggested_model: String,
    // feature flags (recommendations)
    can_ai: bool,
    can_overview: bool,
    can_topic_sort: bool,
    can_graph: bool,
}

fn ram_class(ram: u32) -> &'static str {
    if ram == 0 {
        "low"
    } else if ram < 8 {
        "low"
    } else if ram < 16 {
        // 8GB machines: mid hardware but treated as "low" tier for heavy AI —
        // per project decision, 8GB gets small-model tier-1, not 7B/graph.
        "mid"
    } else {
        "high"
    }
}

/// Pick a sensible default model for the machine's RAM (only among installed
/// ones when possible; otherwise the name we'd suggest downloading).
fn suggest_model(ram: u32, installed: &[String]) -> String {
    // Same thresholds as src/lib/models.ts (step 6: Qwen 3 family).
    let want = if ram == 0 {
        "qwen3:4b"
    } else if ram < 8 {
        "qwen3:1.7b"
    } else if ram < 16 {
        "qwen3:4b"
    } else {
        "qwen3:8b"
    };
    // Prefer an installed model near the target; else the target name.
    if installed.iter().any(|m| m == want) {
        return want.to_string();
    }
    // An installed text model (not an image-only pick) beats downloading one.
    if let Some(m) = installed.iter().find(|m| !llm::is_vision_model(m) || m.starts_with("gemma3")) {
        return m.clone();
    }
    want.to_string()
}

#[tauri::command(async)]
fn capability() -> Capability {
    let ram = system_ram_gb();
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1);
    let st = llm::status();
    let ollama_installed = st.running || llm::binary_installed();
    let ocr_ready = enrich::status().2;
    let server_configured = false; // C2 seam — no server tier yet.

    let class = ram_class(ram).to_string();
    let has_model = !st.models.is_empty();
    let can_ai = st.running && has_model;

    // Tier from the strongest available capability.
    let tier: u8 = if server_configured {
        3
    } else if can_ai && class == "high" {
        2
    } else if can_ai {
        1
    } else {
        0
    };

    Capability {
        ram_gb: ram,
        cpu_cores,
        tier,
        class,
        ollama_running: st.running,
        ollama_installed,
        models: st.models.clone(),
        ocr_ready,
        server_configured,
        suggested_model: suggest_model(ram, &st.models),
        can_ai,
        can_overview: can_ai, // summaries need a local model
        can_topic_sort: can_ai, // clustering names need a model
        can_graph: server_configured, // Graph RAG is a server-tier feature
    }
}

/// Total physical RAM in gigabytes (rounded), for suggesting a model size.
/// Returns 0 if it can't be determined.
#[tauri::command(async)]
fn system_ram_gb() -> u32 {
    // macOS: `sysctl -n hw.memsize`. Windows: PowerShell CIM query. Linux: /proc.
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = tool_command("sysctl").arg("-n").arg("hw.memsize").output() {
            if let Ok(s) = String::from_utf8(out.stdout) {
                if let Ok(bytes) = s.trim().parse::<u64>() {
                    return ((bytes as f64) / 1_073_741_824.0).round() as u32;
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        // PowerShell is present on all supported Windows; CIM avoids the deprecated wmic.
        if let Ok(out) = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
            ])
            .output()
        {
            if let Ok(s) = String::from_utf8(out.stdout) {
                if let Ok(bytes) = s.trim().parse::<u64>() {
                    return ((bytes as f64) / 1_073_741_824.0).round() as u32;
                }
            }
        }
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
            for line in s.lines() {
                if let Some(kb) = line.strip_prefix("MemTotal:") {
                    if let Some(num) = kb.trim().split_whitespace().next() {
                        if let Ok(kb) = num.parse::<u64>() {
                            return ((kb as f64) / 1_048_576.0).round() as u32;
                        }
                    }
                }
            }
        }
    }
    0
}

/// Whether the `ollama` binary is installed (even if not running yet).
#[tauri::command(async)]
fn ollama_binary_status() -> bool {
    llm::binary_installed()
}

/// Pull an Ollama model, streaming progress to the frontend via
/// `ollama-pull-progress` events (see `onOllamaPullProgress`).
#[tauri::command(async)]
fn ollama_pull(model: String, app: tauri::AppHandle) -> Result<(), String> {
    llm::pull_model(&model, &app)
}

/// Locate the `ollama` CLI binary inside Asoka's managed runtime dir (if set up).
// ---- Managed Ollama runtime (no GUI; user never sees or manages Ollama) ------

/// Recursively find a file named `name` under `dir`.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn walk_for(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = walk_for(&p, name) {
                return Some(f);
            }
        } else if p.file_name().map(|n| n == name).unwrap_or(false) {
            return Some(p);
        }
    }
    None
}

/// Extract a .zip into `dest` using the bundled `zip` crate (Windows: the Ollama
/// Windows build is a flat zip of exe + dlls, so no symlink/bundle concerns).
#[cfg(target_os = "windows")]
fn extract_zip(zip_path: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|e| e.to_string())?;
        let outpath = match f.enclosed_name() {
            Some(p) => dest.join(p),
            None => continue,
        };
        if f.name().ends_with('/') {
            std::fs::create_dir_all(&outpath).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = outpath.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = std::fs::File::create(&outpath).map_err(|e| e.to_string())?;
            std::io::copy(&mut f, &mut out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Spawn `ollama serve` detached and wait until the local API answers. On Windows
/// we suppress the console window so nothing flashes on screen.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn spawn_and_wait_serve(app: &tauri::AppHandle, bin: &std::path::Path) -> bool {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(bin);
    cmd.arg("serve")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }
    // Keep the handle so we can stop THIS server (the one we started) on exit.
    if let Ok(child) = cmd.spawn() {
        if let Some(state) = app.try_state::<AppState>() {
            *state.ollama_child.lock().unwrap() = Some(child);
        }
    }
    for _ in 0..40 {
        if llm::status().running {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    llm::status().running
}

/// Locate the `ollama` binary inside Asoka's managed runtime dir (if set up).
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn ollama_runtime_binary(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    let root = app.path().app_data_dir().ok()?.join("ollama-runtime");
    #[cfg(target_os = "windows")]
    {
        let exe = root.join("ollama.exe");
        if exe.exists() {
            return Some(exe);
        }
        return walk_for(&root, "ollama.exe");
    }
    #[cfg(target_os = "macos")]
    {
        for c in [
            root.join("Ollama.app/Contents/Resources/ollama"),
            root.join("Ollama.app/Contents/MacOS/ollama"),
        ] {
            if c.exists() {
                return Some(c);
            }
        }
        walk_for(&root, "ollama")
    }
}

/// Find ANY usable `ollama` binary: Asoka's managed runtime first, then a system
/// install (PATH / common locations). Lets Asoka start `ollama serve` for a user
/// who already has Ollama but never launched it — no Terminal needed.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn find_any_ollama_binary(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    if let Some(b) = ollama_runtime_binary(app) {
        return Some(b);
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = tool_command("which").arg("ollama").output() {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() && std::path::Path::new(&p).exists() {
                    return Some(std::path::PathBuf::from(p));
                }
            }
        }
        let home = std::env::var("HOME").unwrap_or_default();
        let candidates = [
            "/opt/homebrew/bin/ollama".to_string(),
            "/usr/local/bin/ollama".to_string(),
            "/Applications/Ollama.app/Contents/Resources/ollama".to_string(),
            "/Applications/Ollama.app/Contents/MacOS/ollama".to_string(),
            format!("{home}/Applications/Ollama.app/Contents/Resources/ollama"),
            format!("{home}/Applications/Ollama.app/Contents/MacOS/ollama"),
        ];
        for c in candidates {
            let p = std::path::PathBuf::from(&c);
            if p.exists() {
                return Some(p);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        // `where ollama` (PATH). CREATE_NO_WINDOW so no console flashes.
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            if let Ok(out) = std::process::Command::new("where")
                .arg("ollama")
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if out.status.success() {
                    if let Some(first) = String::from_utf8_lossy(&out.stdout).lines().next() {
                        let p = std::path::PathBuf::from(first.trim());
                        if p.exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
        // Common install locations (the Windows installer puts it here).
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let pf = std::env::var("ProgramFiles").unwrap_or_default();
        let candidates = [
            format!("{local}\\Programs\\Ollama\\ollama.exe"),
            format!("{pf}\\Ollama\\ollama.exe"),
        ];
        for c in candidates {
            let p = std::path::PathBuf::from(&c);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// Best-effort total download size (MB) via `curl -sIL` (macOS + Win10 1803+).
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn curl_content_length_mb(url: &str) -> u64 {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-sIL", url]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut mb = 0u64;
    if let Ok(o) = cmd.output() {
        for line in String::from_utf8_lossy(&o.stdout).to_lowercase().lines() {
            if let Some(v) = line.strip_prefix("content-length:") {
                if let Ok(b) = v.trim().parse::<u64>() {
                    mb = b / 1024 / 1024;
                }
            }
        }
    }
    mb
}

/// Download `url` to `dest` with `curl`, polling file size for progress via `on_mb`.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn curl_download<F: Fn(u64)>(url: &str, dest: &std::path::Path, on_mb: F) -> Result<(), String> {
    let _ = std::fs::remove_file(dest);
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-L", "--fail", "-s", "-o"]).arg(dest).arg(url);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Không chạy được curl: {e}"))?;
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => {
                if !status.success() {
                    return Err("Tải thất bại (kiểm tra mạng)".to_string());
                }
                return Ok(());
            }
            None => {
                let mb = std::fs::metadata(dest).map(|m| m.len() / 1024 / 1024).unwrap_or(0);
                on_mb(mb);
                std::thread::sleep(std::time::Duration::from_millis(600));
            }
        }
    }
}

/// First-time setup of the Ollama RUNTIME on macOS (download .app zip, extract
/// with ditto, run `ollama serve` headless from app-data).
///
/// License note: Ollama is MIT-licensed. We download at runtime from the official
/// source rather than bundling the binary — the safest path.
#[cfg(target_os = "macos")]
#[tauri::command(async)]
fn setup_ollama_runtime(app: tauri::AppHandle) -> Result<(), String> {
    use std::process::Command;
    let emit = |stage: &str, completed_mb: u64, total_mb: u64, error: Option<String>| {
        let _ = app.emit(
            "ollama-install-progress",
            llm::InstallProgress { stage: stage.to_string(), completed_mb, total_mb, error },
        );
    };

    if llm::status().running {
        emit("done", 0, 0, None);
        return Ok(());
    }
    if let Some(bin) = find_any_ollama_binary(&app) {
        emit("starting", 0, 0, None);
        if spawn_and_wait_serve(&app, &bin) {
            emit("done", 0, 0, None);
            return Ok(());
        }
    }

    let url = "https://ollama.com/download/Ollama-darwin.zip";
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let runtime_dir = data_dir.join("ollama-runtime");
    let tmp = std::env::temp_dir();
    let zip_path = tmp.join("Asoka-Ollama-darwin.zip");
    let extract_dir = tmp.join("asoka_ollama_extract");

    let total_mb = curl_content_length_mb(url);
    emit("downloading", 0, total_mb, None);
    if let Err(m) = curl_download(url, &zip_path, |mb| emit("downloading", mb, total_mb, None)) {
        emit("error", 0, total_mb, Some(m.clone()));
        return Err(m);
    }

    emit("extracting", total_mb, total_mb, None);
    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;
    let st = Command::new("ditto").arg("-xk").arg(&zip_path).arg(&extract_dir).status()
        .map_err(|e| format!("Giải nén lỗi: {e}"))?;
    if !st.success() {
        let m = "Giải nén Ollama thất bại".to_string();
        emit("error", total_mb, total_mb, Some(m.clone()));
        return Err(m);
    }
    let src_app = extract_dir.join("Ollama.app");
    if !src_app.exists() {
        let m = "Không thấy Ollama.app sau giải nén".to_string();
        emit("error", total_mb, total_mb, Some(m.clone()));
        return Err(m);
    }
    // Only run what Apple has checked: a valid Developer ID signature, notarized.
    let signed = Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&src_app).status().map(|s| s.success()).unwrap_or(false)
        && Command::new("spctl").args(["--assess", "--type", "execute"]).arg(&src_app).status().map(|s| s.success()).unwrap_or(false);
    if !signed {
        let _ = std::fs::remove_dir_all(&extract_dir);
        let _ = std::fs::remove_file(&zip_path);
        let m = "File Ollama tải về không có chữ ký hợp lệ của Apple — đã huỷ để an toàn. Hãy tải từ ollama.com.".to_string();
        emit("error", total_mb, total_mb, Some(m.clone()));
        return Err(m);
    }

    emit("installing", total_mb, total_mb, None);
    std::fs::create_dir_all(&runtime_dir).map_err(|e| e.to_string())?;
    let dst_app = runtime_dir.join("Ollama.app");
    let _ = std::fs::remove_dir_all(&dst_app);
    let st = Command::new("ditto").arg(&src_app).arg(&dst_app).status()
        .map_err(|e| format!("Sao chép runtime lỗi: {e}"))?;
    if !st.success() {
        let m = "Thiết lập runtime thất bại".to_string();
        emit("error", total_mb, total_mb, Some(m.clone()));
        return Err(m);
    }
    let _ = std::fs::remove_dir_all(&extract_dir);
    let _ = std::fs::remove_file(&zip_path);

    emit("starting", total_mb, total_mb, None);
    let bin = ollama_runtime_binary(&app)
        .ok_or_else(|| "Không tìm thấy binary ollama trong runtime".to_string())?;
    spawn_and_wait_serve(&app, &bin);
    emit("done", total_mb, total_mb, None);
    Ok(())
}

/// First-time setup of the Ollama RUNTIME on Windows (download the official
/// windows zip, extract exe + dlls into app-data, run `ollama.exe serve` hidden).
#[cfg(target_os = "windows")]
#[tauri::command(async)]
fn setup_ollama_runtime(app: tauri::AppHandle) -> Result<(), String> {
    let emit = |stage: &str, completed_mb: u64, total_mb: u64, error: Option<String>| {
        let _ = app.emit(
            "ollama-install-progress",
            llm::InstallProgress { stage: stage.to_string(), completed_mb, total_mb, error },
        );
    };

    if llm::status().running {
        emit("done", 0, 0, None);
        return Ok(());
    }
    if let Some(bin) = find_any_ollama_binary(&app) {
        emit("starting", 0, 0, None);
        if spawn_and_wait_serve(&app, &bin) {
            emit("done", 0, 0, None);
            return Ok(());
        }
    }

    let url = "https://ollama.com/download/ollama-windows-amd64.zip";
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let runtime_dir = data_dir.join("ollama-runtime");
    let tmp = std::env::temp_dir();
    let zip_path = tmp.join("Asoka-ollama-windows.zip");

    let total_mb = curl_content_length_mb(url);
    emit("downloading", 0, total_mb, None);
    if let Err(m) = curl_download(url, &zip_path, |mb| emit("downloading", mb, total_mb, None)) {
        emit("error", 0, total_mb, Some(m.clone()));
        return Err(m);
    }

    emit("extracting", total_mb, total_mb, None);
    let _ = std::fs::remove_dir_all(&runtime_dir);
    if let Err(m) = extract_zip(&zip_path, &runtime_dir) {
        emit("error", total_mb, total_mb, Some(m.clone()));
        return Err(m);
    }
    let _ = std::fs::remove_file(&zip_path);

    emit("starting", total_mb, total_mb, None);
    let bin = ollama_runtime_binary(&app)
        .ok_or_else(|| "Không tìm thấy ollama.exe trong runtime".to_string())?;
    // A signature that is present but broken means the file was changed: never run it.
    if let Err(m) = check_authenticode(&bin) {
        let _ = std::fs::remove_dir_all(&runtime_dir);
        emit("error", total_mb, total_mb, Some(m.clone()));
        return Err(m);
    }
    spawn_and_wait_serve(&app, &bin);
    emit("done", total_mb, total_mb, None);
    Ok(())
}

/// Windows: refuse an executable whose Authenticode signature is tampered/invalid,
/// or validly signed by someone other than Ollama. (Unsigned: allowed — HTTPS from ollama.com.)
#[cfg(target_os = "windows")]
fn check_authenticode(exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const PS: &str = "$s = Get-AuthenticodeSignature -LiteralPath $env:BZ_EXE; Write-Output (\"$($s.Status)|$($s.SignerCertificate.Subject)\")";
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", PS])
        .env("BZ_EXE", exe)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let (status, subject) = text.split_once('|').unwrap_or((text.as_str(), ""));
    match status {
        "Valid" if subject.to_lowercase().contains("ollama") => Ok(()),
        "NotSigned" => Ok(()),
        _ => Err(format!("ollama.exe có chữ ký không hợp lệ ({status}) — đã huỷ để an toàn. Hãy tải từ ollama.com.")),
    }
}

/// The current OS, so the frontend can hide platform-specific UI (e.g. the macOS
/// Full Disk Access shortcut on Windows).
/// Which build this is: "full" (with local AI) or "lite" (Clean + Sort only,
/// built with `--no-default-features`). The UI locks Lite builds to Lite mode.
#[tauri::command]
fn build_flavor() -> &'static str {
    if cfg!(feature = "ai") { "full" } else { "lite" }
}

#[tauri::command(async)]
fn os_platform() -> String {
    #[cfg(target_os = "macos")]
    { "macos".to_string() }
    #[cfg(target_os = "windows")]
    { "windows".to_string() }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    { "linux".to_string() }
}

/// On launch (or when AI is needed): start the server if it's down — managed
/// runtime OR an existing system install. Saves the user from any Terminal.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[tauri::command(async)]
fn start_ollama_runtime(app: tauri::AppHandle) -> bool {
    if llm::status().running {
        return true;
    }
    if let Some(bin) = find_any_ollama_binary(&app) {
        return spawn_and_wait_serve(&app, &bin);
    }
    false
}

// Linux (and any other OS): auto-setup not supported; app still runs without AI.
#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
#[tauri::command(async)]
fn setup_ollama_runtime(_app: tauri::AppHandle) -> Result<(), String> {
    Err("Tự thiết lập AI hiện hỗ trợ macOS và Windows.".to_string())
}
#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
#[tauri::command(async)]
fn start_ollama_runtime(_app: tauri::AppHandle) -> bool {
    false
}


/// Grounded answer over retrieved chunks (provided by the caller).
#[tauri::command(async)]
fn ollama_answer(
    query: String,
    model: String,
    contexts: Vec<llm::ContextItem>,
    history: Option<String>,
    state: State<AppState>,
) -> Result<String, String> {
    let personalization = {
        let g = state.db.lock().unwrap();
        g.as_ref()
            .map(|db| profile::load_profile(db).to_prompt_context())
            .unwrap_or_default()
    };
    llm::answer(&query, &model, &contexts, &personalization, &history.unwrap_or_default())
}

/// Expand a question into a few search queries (incl. English) for better recall.
#[tauri::command(async)]
fn ollama_rewrite(query: String, model: String) -> Result<Vec<String>, String> {
    llm::rewrite(&query, &model)
}

/// "Tóm tắt / tài liệu nói về gì" over whole documents or part-summaries.
#[tauri::command(async)]
fn ollama_summarize_request(query: String, model: String, contexts: Vec<llm::ContextItem>, history: Option<String>) -> Result<String, String> {
    llm::summarize_request(&query, &model, &contexts, &history.unwrap_or_default())
}

/// Summarize document text (grounded, Vietnamese).
#[tauri::command(async)]
fn ollama_summarize(text: String, model: String) -> Result<String, String> {
    llm::summarize(&text, &model)
}

/// Suggest starter questions from the user's file names.
#[tauri::command(async)]
fn ollama_suggest(context: String, model: String) -> Result<Vec<String>, String> {
    llm::suggest(&context, &model)
}

/// How many documents in the active index were built by an older pipeline
/// (and will be re-indexed in the background).
#[tauri::command(async)]
fn pipeline_outdated(state: State<AppState>) -> i64 {
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => store::outdated_count(db).unwrap_or(0),
        None => 0,
    }
}

#[derive(Serialize)]
struct SummaryDocDto {
    doc_id: i64,
    path: String,
    name: String,
}

/// Documents in the active index that still need a document-level summary.
#[tauri::command(async)]
fn docs_needing_summary(state: State<AppState>) -> Vec<SummaryDocDto> {
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => store::docs_needing_summary(db)
            .unwrap_or_default()
            .into_iter()
            .map(|d| SummaryDocDto { doc_id: d.doc_id, path: d.path, name: d.name })
            .collect(),
        None => Vec::new(),
    }
}

/// Embed a document summary and store it in the Summary Index (called in the
/// background after indexing; summary text is produced by the frontend LLM).
#[tauri::command(async)]
fn save_doc_summary(doc_id: i64, summary: String, state: State<AppState>) -> Result<(), String> {
    ensure_embedder(&state)?;
    let emb = {
        let guard = state.embedder.lock().unwrap();
        let e = guard.as_ref().ok_or("Embedder chưa sẵn sàng")?;
        e.embed_passages(&[summary.clone()])?
            .into_iter()
            .next()
            .ok_or("Không tạo được embedding tóm tắt")?
    };
    let db_guard = state.db.lock().unwrap();
    let db = db_guard.as_ref().ok_or("Chưa chọn phiên")?;
    let hash = store::doc_hash(db, doc_id).unwrap_or_default();
    store::save_summary(db, doc_id, &summary, &hash, &emb, now_secs() as i64)
        .map_err(|e| e.to_string())
}

// ---- Local AI step 3: office work ------------------------------------------

/// Exact clause-level differences between two versions (no AI).
#[tauri::command(async)]
fn work_diff(old_text: String, new_text: String) -> Vec<workdocs::Change> {
    workdocs::diff_versions(&old_text, &new_text)
}

/// The model explains the computed differences in plain Vietnamese.
#[tauri::command(async)]
fn work_explain_changes(changes: Vec<workdocs::Change>, old_name: String, new_name: String, model: String) -> Result<String, String> {
    llm::explain_changes(&workdocs::changes_text(&changes, 600), &old_name, &new_name, &model)
}

#[tauri::command(async)]
fn work_extract_table(text: String, request: String, model: String) -> Result<llm::ExtractedTable, String> {
    llm::extract_table(&text, &request, &model)
}

#[tauri::command(async)]
fn work_draft(kind: String, notes: String, context: String, model: String) -> Result<String, String> {
    llm::draft_document(&kind, &notes, &context, &model)
}

/// Save a draft as Word in Documents/BIZZTALK; returns the file's path.
#[tauri::command(async)]
fn work_export_docx(name: String, text: String, app: tauri::AppHandle) -> Result<String, String> {
    let p = workdocs::export_path(app.path().document_dir().ok(), &name, "docx");
    workdocs::write_docx(&p, &text).map(|p| p.to_string_lossy().to_string())
}

/// Save a table as Excel in Documents/BIZZTALK; returns the file's path.
#[tauri::command(async)]
fn work_export_xlsx(name: String, rows: Vec<Vec<String>>, app: tauri::AppHandle) -> Result<String, String> {
    let p = workdocs::export_path(app.path().document_dir().ok(), &name, "xlsx");
    workdocs::write_table_xlsx(&p, &name, &rows).map(|p| p.to_string_lossy().to_string())
}

/// Local AI step 2: build a document profile (type, summary, key facts).
#[tauri::command(async)]
fn ollama_profile(text: String, name: String, model: String) -> Result<llm::DocProfile, String> {
    llm::profile_doc(&text, &name, &model)
}

/// Store a profile: its summary goes into the Summary Index (embedded, so
/// "find my lease" works), the whole profile is kept alongside as JSON.
#[tauri::command(async)]
fn save_doc_profile(doc_id: i64, profile: llm::DocProfile, state: State<AppState>) -> Result<(), String> {
    let mut text = profile.summary.clone();
    if !profile.title.is_empty() {
        text = format!("{}. {}", profile.title, text);
    }
    if !profile.keywords.is_empty() {
        text.push_str(&format!(" ({})", profile.keywords.join(", ")));
    }
    save_doc_summary(doc_id, text, state.clone())?;
    let json = serde_json::to_string(&profile).map_err(|e| e.to_string())?;
    let db_guard = state.db.lock().unwrap();
    let db = db_guard.as_ref().ok_or("Chưa chọn phiên")?;
    store::save_profile(db, doc_id, &json).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct ProfileDto {
    path: String,
    profile: llm::DocProfile,
}

/// Stored profiles for these files (those not profiled yet are left out).
#[tauri::command(async)]
fn doc_profiles(paths: Vec<String>, state: State<AppState>) -> Vec<ProfileDto> {
    let guard = state.db.lock().unwrap();
    let Some(db) = guard.as_ref() else { return Vec::new() };
    store::profiles_for_paths(db, &paths)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(path, j)| serde_json::from_str(&j).ok().map(|profile| ProfileDto { path, profile }))
        .collect()
}

#[derive(Serialize)]
struct SummaryHitDto {
    path: String,
    name: String,
    summary: String,
}

/// Search the Summary Index for the document summaries most relevant to a query.
#[tauri::command(async)]
fn summary_search(query: String, k: Option<usize>, scope: Option<String>, state: State<AppState>) -> Vec<SummaryHitDto> {
    if ensure_embedder(&state).is_err() {
        return Vec::new();
    }
    let scope = scope.unwrap_or_else(|| "session".to_string());
    let qemb = {
        let guard = state.embedder.lock().unwrap();
        match guard.as_ref().and_then(|e| e.embed_query(&query).ok()) {
            Some(q) => q,
            None => return Vec::new(),
        }
    };
    let db_guard = state.db.lock().unwrap();
    match db_guard.as_ref() {
        Some(db) => {
            let allow = scope_filter(db, &state, &scope);
            let want = k.unwrap_or(6);
            let fetch = if allow.is_some() { want * 6 + 12 } else { want };
            store::summary_search(db, &qemb, fetch)
                .unwrap_or_default()
                .into_iter()
                .filter(|h| allow.as_ref().map(|s| s.contains(&h.doc_id)).unwrap_or(true))
                .take(want)
                .map(|h| SummaryHitDto { path: h.path, name: h.name, summary: h.summary })
                .collect()
        }
        None => Vec::new(),
    }
}

#[derive(Serialize)]
struct FactHitDto {
    value_text: String,
    value_num: Option<f64>,
    currency: Option<String>,
    fact_type: String,
    doc_path: String,
    doc_name: String,
    page: Option<i64>,
    snippet: String,
}

/// FACT query: retrieve the chunks most relevant to `query`, then return the
/// facts (money/date/contract_no/percent) attached to exactly those chunks —
/// each with document + page for citation. Values come from regex-extracted
/// evidence, never from an LLM guess. Works with Ollama OFF.
#[tauri::command(async)]
fn query_facts(query: String, fact_type: Option<String>, scope: Option<String>, state: State<AppState>) -> Result<Vec<FactHitDto>, String> {
    let ft = fact_type.unwrap_or_else(|| "money".to_string());
    let scope = scope.unwrap_or_else(|| "session".to_string());
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    // No embedding model (Lite, or not downloaded yet) → keyword search only.
    let qemb = ensure_embedder(&state).ok().and_then(|_| {
        let guard = state.embedder.lock().unwrap();
        guard.as_ref().and_then(|e| e.embed_query(q).ok())
    });
    let db_guard = state.db.lock().unwrap();
    let db = match db_guard.as_ref() {
        Some(c) => c,
        None => return Err("Chưa mở được chỉ mục".to_string()),
    };
    let allow = scope_filter(db, &state, &scope);
    // Retrieve evidence chunks, honoring scope isolation, then pull facts.
    let hits: Vec<SearchHit> = retrieve_scored(db, qemb.as_deref(), q, 120, allow.as_ref())
        .into_iter()
        .map(|(_, h)| h)
        .filter(|h| allow.as_ref().map(|s| s.contains(&h.doc_id)).unwrap_or(true))
        .take(40)
        .collect();
    let chunk_ids: Vec<i64> = hits.iter().map(|h| h.chunk_id).collect();
    let rows = store::facts_for_chunks(db, &chunk_ids, &ft).map_err(|e| e.to_string())?;
    Ok(rows
        .into_iter()
        .map(|f| {
            let snippet: String = f.chunk_text.chars().take(160).collect();
            FactHitDto {
                value_text: f.value_text,
                value_num: f.value_num,
                currency: f.currency,
                fact_type: f.fact_type,
                doc_path: f.doc_path,
                doc_name: f.doc_name,
                page: f.page,
                snippet,
            }
        })
        .collect())
}

/// C3 status: (provider id, label, available) for the active media enricher.
#[tauri::command(async)]
fn ocr_status() -> (String, String, bool) {
    enrich::status()
}

/// T8/C3: whether audio-video transcription is available (Phase 1: false).
#[tauri::command]
fn av_status() -> bool {
    enrich::av_available()
}

/// T6: compare 2–4 documents (grounded via C1). Reads + samples each file,
/// then asks the model for common points + per-file differences with citations.
#[tauri::command(async)]
fn compare_files(paths: Vec<String>, model: String) -> Result<String, String> {
    if paths.len() < 2 {
        return Err("Cần ít nhất 2 file để so sánh".to_string());
    }
    let mut docs: Vec<(String, String)> = Vec::new();
    for p in paths.iter().take(4) {
        let ex = extract::extract_text(p);
        if !ex.ok || ex.blocks.is_empty() {
            continue;
        }
        let name = Path::new(p)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| p.clone());
        // Sample text spread across the document, capped.
        let blocks = &ex.blocks;
        let step = (blocks.len() / 8).max(1);
        let mut text = String::new();
        let mut i = 0;
        while i < blocks.len() && text.chars().count() < 2500 {
            text.push_str(&blocks[i].text);
            text.push('\n');
            i += step;
        }
        docs.push((name, text));
    }
    if docs.len() < 2 {
        return Err("Không đọc được đủ 2 file để so sánh (file lỗi hoặc không có chữ).".to_string());
    }
    llm::compare(&docs, &model)
}

#[derive(Serialize)]
struct CleanupCountsDto {
    orphan: i64,
    failed: i64,
    missing: i64,
}

/// Counts of removable index data: orphan (folder unwatched + not in a session),
/// failed (unreadable files), missing (deleted on disk — kept for restore).
#[tauri::command(async)]
fn cleanup_counts(state: State<AppState>) -> CleanupCountsDto {
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => {
            let c = store::cleanup_counts(db).unwrap_or(store::CleanupCounts { orphan: 0, failed: 0, missing: 0 });
            CleanupCountsDto { orphan: c.orphan, failed: c.failed, missing: c.missing }
        }
        None => CleanupCountsDto { orphan: 0, failed: 0, missing: 0 },
    }
}

/// Purge one cleanup group permanently. kind: "orphan" | "failed" | "missing".
/// Never removes files that belong to a session. Returns how many were removed.
#[tauri::command(async)]
fn cleanup_purge(kind: String, state: State<AppState>) -> Result<usize, String> {
    let guard = state.db.lock().unwrap();
    let db = match guard.as_ref() {
        Some(c) => c,
        None => return Ok(0),
    };
    let n = match kind.as_str() {
        "orphan" => store::cleanup_orphans(db),
        "failed" => store::cleanup_failed(db),
        "missing" => store::cleanup_missing(db),
        _ => return Err("nhóm không hợp lệ".to_string()),
    }
    .map_err(|e| e.to_string())?;
    Ok(n)
}

#[derive(Serialize)]
struct TopicDoc {
    id: i64,
    name: String,
    path: String,
}

#[derive(Serialize)]
struct TopicGroup {
    id: i64,
    label: String,
    docs: Vec<TopicDoc>,
}

#[derive(Serialize)]
struct IndexStatusDto {
    indexed: i64,
    pending: i64,
}

/// Whether the first-run onboarding has been completed (meta flag). Safe to call
/// before anything is set up.
#[tauri::command(async)]
fn is_onboarded(state: State<AppState>) -> bool {
    let guard = state.db.lock().unwrap();
    guard
        .as_ref()
        .map(|db| store::meta_get(db, "onboarded").as_deref() == Some("1"))
        .unwrap_or(false)
}

/// Mark onboarding complete. Only sets a flag — never touches the Global Index,
/// embeddings, sessions or files.
#[tauri::command(async)]
fn set_onboarded(state: State<AppState>) -> Result<(), String> {
    let guard = state.db.lock().unwrap();
    if let Some(db) = guard.as_ref() {
        store::meta_set(db, "onboarded", "1").map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Get the user profile (local cache; server source of truth when available).
#[tauri::command(async)]
fn get_profile(state: State<AppState>) -> profile::UserProfile {
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => profile::load_profile(db),
        None => profile::UserProfile::default(),
    }
}

/// Save the user profile (writes local cache; pushes to server when available).
#[tauri::command(async)]
fn set_profile(profile: profile::UserProfile, state: State<AppState>) -> Result<(), String> {
    let guard = state.db.lock().unwrap();
    if let Some(db) = guard.as_ref() {
        profile::save_profile(db, &profile).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Content-indexing progress, for status banners. pending = files still queued.
#[tauri::command(async)]
fn index_progress(state: State<AppState>) -> IndexStatusDto {
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => {
            let (indexed, pending) = store::index_progress(db).unwrap_or((0, 0));
            IndexStatusDto { indexed, pending }
        }
        None => IndexStatusDto { indexed: 0, pending: 0 },
    }
}

#[derive(Serialize)]
struct RootProgressDto {
    path: String,
    done: i64,
    total: i64,
}

#[tauri::command(async)]
fn watch_root_progress(state: State<AppState>) -> Vec<RootProgressDto> {
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => store::watch_root_progress(db)
            .unwrap_or_default()
            .into_iter()
            .map(|(path, done, total)| RootProgressDto { path, done, total })
            .collect(),
        None => Vec::new(),
    }
}

/// Re-cluster all indexed documents into topics (view layer). Returns the
/// number of topics created. Safe: never moves/renames files, never duplicates
/// documents — only builds a topic→document mapping over the Global Index.
#[tauri::command(async)]
fn rebuild_topics(state: State<AppState>) -> Result<usize, String> {
    let guard = state.db.lock().unwrap();
    let db = match guard.as_ref() {
        Some(c) => c,
        None => return Ok(0),
    };
    let n = store::rebuild_topics(db, now_secs() as i64).map_err(|e| e.to_string())?;

    // If Ollama is up, give each topic a nicer, grounded name (C1). On any
    // failure we keep the extractive keyword label, so this never blocks.
    let status = llm::status();
    if status.running {
        if let Some(model) = status.models.first().cloned() {
            let ids = store::all_topic_ids(db).unwrap_or_default();
            for id in ids {
                if let Ok(ctx) = store::topic_label_context(db, id) {
                    if !ctx.trim().is_empty() {
                        if let Ok(label) = llm::label_topic(&ctx, &model) {
                            let _ = store::set_topic_label(db, id, &label);
                        }
                    }
                }
            }
        }
    }
    Ok(n)
}

/// Current topic view: topics with their member documents (indexed only).
#[tauri::command(async)]
fn topic_view(state: State<AppState>) -> Vec<TopicGroup> {
    let guard = state.db.lock().unwrap();
    let db = match guard.as_ref() {
        Some(c) => c,
        None => return Vec::new(),
    };
    let topics = store::topic_view(db).unwrap_or_default();
    let mut out = Vec::new();
    for t in topics {
        let names = store::doc_names(db, &t.doc_ids).unwrap_or_default();
        let docs = names
            .into_iter()
            .map(|(id, name, path)| TopicDoc { id, name, path })
            .collect();
        out.push(TopicGroup { id: t.id, label: t.label, docs });
    }
    out
}

#[derive(Serialize)]
struct SortProposalItem {
    doc_id: i64,
    name: String,
    path: String,
    topic: String,
}

/// Propose a topic sort for indexed files under `folder`. Returns items with a
/// suggested topic each (single best). Touches nothing on disk.
#[tauri::command(async)]
fn propose_folder_sort(folder: String, state: State<AppState>) -> Vec<SortProposalItem> {
    let guard = state.db.lock().unwrap();
    let db = match guard.as_ref() {
        Some(c) => c,
        None => return Vec::new(),
    };
    let mut items: Vec<SortProposalItem> = store::propose_folder_sort(db, &folder)
        .unwrap_or_default()
        .into_iter()
        .map(|s| SortProposalItem { doc_id: s.doc_id, name: s.name, path: s.path, topic: s.topic })
        .collect();

    // If Ollama is up, give each cluster a nicer, grounded folder name (C1),
    // then strip accents so it's a safe folder name. Fallback = extractive label.
    let status = llm::status();
    if status.running {
        if let Some(model) = status.models.first().cloned() {
            use std::collections::HashMap;
            // group file names by current (extractive) topic
            let mut groups: HashMap<String, Vec<String>> = HashMap::new();
            for it in &items {
                groups.entry(it.topic.clone()).or_default().push(it.name.clone());
            }
            let mut rename: HashMap<String, String> = HashMap::new();
            for (topic, names) in groups {
                let ctx = names.join("\n");
                if let Ok(label) = llm::label_topic(&ctx, &model) {
                    let safe = store::ascii_folder_name(&label);
                    if !safe.is_empty() {
                        rename.insert(topic, safe);
                    }
                }
            }
            for it in items.iter_mut() {
                if let Some(new_name) = rename.get(&it.topic) {
                    it.topic = new_name.clone();
                }
            }
        }
    }
    items
}

/// Rule-based sort proposal (no AI): files directly inside `folder`, grouped
/// by file type (`mode`="type") or by modified year-month (`mode`="date").
/// Works on every file type, instantly, without indexing. Touches nothing.
#[tauri::command(async)]
fn propose_rule_sort(folder: String, mode: String) -> Vec<cleaner::RuleSortItem> {
    cleaner::propose_rule_sort(&folder, &mode)
}

/// Apply a sort plan: move each file to `<folder>/<topic>/<name>`. The
/// destination is computed in Rust (never trusted from the UI); sources must be
/// files inside `folder`; never overwrites; the batch is appended to the undo
/// log. Index paths are updated so moved files are not re-indexed.
#[tauri::command(async)]
fn apply_folder_sort(folder: String, plan: Vec<cleaner::MovePlan>, state: State<AppState>) -> Result<cleaner::ApplyReport, String> {
    let rep = cleaner::apply_sort(&folder, &plan)?;
    relink_moved(&state, rep.done.iter().map(|m| (m.from.as_str(), m.to.as_str())));
    Ok(rep)
}

/// Undo every logged sort in `folder` (newest first). Entries that cannot be
/// restored safely stay in the log so the user can retry.
#[tauri::command(async)]
fn undo_folder_sort(folder: String, state: State<AppState>) -> Result<cleaner::UndoReport, String> {
    // Snapshot the log before undo so the index can follow the files back.
    let before: Vec<cleaner::MoveDone> = std::fs::canonicalize(&folder)
        .ok()
        .and_then(|r| std::fs::read_to_string(r.join(cleaner::UNDO_FILE)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let rep = cleaner::undo_sort(&folder)?;
    relink_moved(
        &state,
        before
            .iter()
            .filter(|m| Path::new(&m.from).exists() && !Path::new(&m.to).exists())
            .map(|m| (m.to.as_str(), m.from.as_str())),
    );
    Ok(rep)
}

/// Keep the Global Index pointing at files the sort moved (best-effort).
fn relink_moved<'a>(state: &State<AppState>, moves: impl Iterator<Item = (&'a str, &'a str)>) {
    let guard = match state.db.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    if let Some(db) = guard.as_ref() {
        for (from, to) in moves {
            let _ = store::relink_document_path(db, from, to);
        }
    }
}

/// Whether a folder has a pending sort to undo (so the UI can offer Undo).
#[tauri::command(async)]
fn has_sort_undo(folder: String) -> bool {
    cleaner::has_undo(&folder)
}

/// Best-effort available RAM in MB (free + inactive pages), for the background
/// indexer's Resource Guard. macOS: parse `vm_stat`. Returns None if unknown —
/// callers then rely on pacing + the frontend pausing during active AI use.
fn available_ram_mb() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let out = tool_command("vm_stat").output().ok()?;
        let s = String::from_utf8(out.stdout).ok()?;
        let mut page_size: u64 = 4096;
        let mut free: u64 = 0;
        let mut inactive: u64 = 0;
        for line in s.lines() {
            if let Some(idx) = line.find("page size of") {
                if let Some(n) = line[idx..].split_whitespace().nth(3) {
                    if let Ok(v) = n.parse::<u64>() {
                        page_size = v;
                    }
                }
            } else if let Some(rest) = line.strip_prefix("Pages free:") {
                free = rest.trim().trim_end_matches('.').parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("Pages inactive:") {
                inactive = rest.trim().trim_end_matches('.').parse().unwrap_or(0);
            }
        }
        if free + inactive > 0 {
            return Some((free + inactive) * page_size / (1024 * 1024));
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[derive(Serialize)]
struct WorkerTick {
    processed: bool,
    path: Option<String>,
    remaining: i64,
    paused: Option<String>, // "ram" if the Resource Guard held off
}

/// Index ONE discovered file (extract → chunk → embed → store, status→indexed),
/// then report remaining. Called repeatedly by the frontend worker loop, which
/// paces the calls and pauses during active AI use. Resource Guard: if available
/// RAM is low, skips this tick (paused="ram") so the app stays responsive on 8GB.
#[tauri::command(async)]
fn index_next_discovered(state: State<AppState>) -> WorkerTick {
    // Resource Guard — hold off when free memory is tight.
    if let Some(avail) = available_ram_mb() {
        if avail < 1000 {
            let remaining = {
                let g = state.db.lock().unwrap();
                g.as_ref().map(|db| store::discovered_count(db).unwrap_or(0)).unwrap_or(0)
            };
            return WorkerTick { processed: false, path: None, remaining, paused: Some("ram".into()) };
        }
    }
    // Pick the next discovered file.
    let path = {
        let g = state.db.lock().unwrap();
        g.as_ref().and_then(|db| store::next_discovered(db))
    };
    let path = match path {
        Some(p) => p,
        None => {
            return WorkerTick { processed: false, path: None, remaining: 0, paused: None };
        }
    };


    // Office lock/temp files (~$foo.docx) are binary junk that hangs parsers —
    // mark failed instantly instead of trying to extract (belt-and-suspenders;
    // the scanner also skips them now).
    let fname = std::path::Path::new(&path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if fname.starts_with("~$") || fname.starts_with('~') || fname.starts_with(".~") {
        let g = state.db.lock().unwrap();
        if let Some(db) = g.as_ref() {
            let _ = store::mark_doc_status(db, &path, "failed");
        }
        let remaining = g.as_ref().map(|db| store::discovered_count(db).unwrap_or(0)).unwrap_or(0);
        return WorkerTick { processed: false, path: Some(path), remaining, paused: None };
    }

    // Mark as 'indexing' BEFORE heavy work so a file that hangs/crashes the app
    // isn't retried forever (it stays 'indexing', out of the 'discovered' queue).
    {
        let g = state.db.lock().unwrap();
        if let Some(db) = g.as_ref() {
            let _ = store::mark_doc_status(db, &path, "indexing");
        }
    }

    // Fast extraction — NO OCR. Images / scanned PDFs are deferred so one slow
    // OCR file can't stall the background queue (they index via sessions).
    let ex = extract::extract_text_fast(&path);
    if !ex.ok || ex.blocks.is_empty() {
        // Can't read quickly → mark so we don't retry. 'needs_ocr' for image/scan,
        // 'failed' otherwise. Either way it leaves the discovered queue.
        let status = {
            let e = ex.error.clone().unwrap_or_default();
            if e.contains("OCR") { "needs_ocr" } else { "failed" }
        };
        let g = state.db.lock().unwrap();
        let remaining = if let Some(db) = g.as_ref() {
            let _ = store::mark_doc_status(db, &path, status);
            store::discovered_count(db).unwrap_or(0)
        } else {
            0
        };
        drop(g);
        return WorkerTick { processed: false, path: Some(path), remaining, paused: None };
    }

    let inblocks: Vec<chunk::InBlock> = ex
        .blocks
        .iter()
        .map(|b| chunk::InBlock { text: b.text.clone(), locator: b.locator.clone(), page: b.page })
        .collect();
    let chunks = chunk::chunk_parent_child(&inblocks);

    // Embed passages.
    if ensure_embedder(&state).is_err() {
        let g = state.db.lock().unwrap();
        if let Some(db) = g.as_ref() {
            let _ = store::mark_doc_status(db, &path, "discovered"); // retry later
        }
        let remaining = g.as_ref().map(|db| store::discovered_count(db).unwrap_or(0)).unwrap_or(0);
        return WorkerTick { processed: false, path: Some(path), remaining, paused: Some("model".into()) };
    }
    let embeddings = {
        let guard = state.embedder.lock().unwrap();
        let e = match guard.as_ref() {
            Some(e) => e,
            None => {
                drop(guard);
                let g = state.db.lock().unwrap();
                if let Some(db) = g.as_ref() {
                    let _ = store::mark_doc_status(db, &path, "discovered");
                }
                return WorkerTick { processed: false, path: Some(path), remaining: 0, paused: Some("model".into()) };
            }
        };
        let texts: Vec<String> = chunks.iter().map(|c| c.text.clone()).collect();
        match e.embed_passages(&texts) {
            Ok(v) => v,
            Err(_) => {
                drop(guard);
                let g = state.db.lock().unwrap();
                if let Some(db) = g.as_ref() {
                    let _ = store::mark_doc_status(db, &path, "discovered");
                }
                return WorkerTick { processed: false, path: Some(path), remaining: 0, paused: None };
            }
        }
    };

    // Store (index_document sets status='indexed', extracts facts, commits vectors).
    let meta = match doc_meta_of(&path) {
        Some(m) => m,
        None => return WorkerTick { processed: false, path: Some(path), remaining: 0, paused: None },
    };
    {
        let mut g = state.db.lock().unwrap();
        if let Some(db) = g.as_mut() {
            let _ = store::index_document(db, &meta, &chunks, &embeddings, now_secs());
        }
    }
    let remaining = {
        let g = state.db.lock().unwrap();
        g.as_ref().map(|db| store::discovered_count(db).unwrap_or(0)).unwrap_or(0)
    };
    WorkerTick { processed: true, path: Some(path), remaining, paused: None }
}

/// Scan all enabled watched folders and record file metadata (status
/// 'discovered' / 'skipped_large'). Metadata-first: reads NO file content — that
/// is the background Worker's job (Step 3). Returns how many files are now
/// pending content indexing. Light enough to run on app open + on adding a root.
#[tauri::command(async)]
fn scan_watch_roots(state: State<AppState>) -> i64 {
    let ram = system_ram_gb();
    let policy = scan::IndexPolicy::for_ram(ram);
    // Collect enabled roots.
    let roots: Vec<String> = {
        let guard = state.db.lock().unwrap();
        match guard.as_ref() {
            Some(db) => store::list_watch_roots(db)
                .unwrap_or_default()
                .into_iter()
                .filter(|w| w.enabled)
                .map(|w| w.path)
                .collect(),
            None => Vec::new(),
        }
    };
    let now = now_secs() as i64;
    // NOTE: no automatic purge here. Removing index data must be explicit (via
    // the Cleanup UI). Auto-purging on scan risked wiping everything when
    // watch_roots was empty. Removing a specific folder still purges that
    // folder's queue in remove_watch_root (a deliberate user action).
    for root in &roots {
        let mut found = Vec::new();
        scan::scan_root(root, policy, &mut found);
        let guard = state.db.lock().unwrap();
        if let Some(db) = guard.as_ref() {
            for d in &found {
                let _ = store::upsert_discovered(
                    db, &d.path, &d.name, &d.ext, d.size, d.mtime, root, d.oversized, now,
                );
            }
        }
    }
    let guard = state.db.lock().unwrap();
    if let Some(db) = guard.as_ref() {
        // Reconciliation: files deleted on disk → 'missing' (data kept, hidden
        // from search). Restore of reappeared files is handled during upsert.
        let _ = store::mark_missing_absent(db);
    }
    drop(guard);
    let guard2 = state.db.lock().unwrap();
    guard2.as_ref().map(|db| store::discovered_count(db).unwrap_or(0)).unwrap_or(0)
}

#[derive(Serialize)]
struct FileNameHitDto {
    path: String,
    name: String,
    status: String,
}

/// Filename/path search over the index — includes `discovered` files (shown with
/// an "indexing" state) but NOT their content. Content/vector retrieval is
/// unaffected: discovered files have no chunks, so they never leak into semantic
/// results until fully indexed.
#[tauri::command(async)]
fn filename_index_search(query: String, limit: Option<usize>, state: State<AppState>) -> Vec<FileNameHitDto> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => store::search_filenames(db, q, limit.unwrap_or(20))
            .unwrap_or_default()
            .into_iter()
            .map(|h| FileNameHitDto { path: h.path, name: h.name, status: h.status })
            .collect(),
        None => Vec::new(),
    }
}

#[derive(Serialize)]
struct WatchRootDto {
    path: String,
    name: String,
    enabled: bool,
}

/// List the folders the app watches for background indexing (Step 2).
#[tauri::command(async)]
fn list_watch_roots(state: State<AppState>) -> Vec<WatchRootDto> {
    let guard = state.db.lock().unwrap();
    match guard.as_ref() {
        Some(db) => store::list_watch_roots(db)
            .unwrap_or_default()
            .into_iter()
            .map(|w| {
                let name = std::path::Path::new(&w.path)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| w.path.clone());
                WatchRootDto { path: w.path, name, enabled: w.enabled }
            })
            .collect(),
        None => Vec::new(),
    }
}

/// Suggested default watched folders for this machine (Documents/Desktop/
/// Downloads), each with whether it's already added. Pictures/Movies are off by
/// default (heavy, mostly non-text) per the design.
#[tauri::command(async)]
fn suggested_watch_roots(app: tauri::AppHandle, state: State<AppState>) -> Vec<WatchRootDto> {
    let existing: std::collections::HashSet<String> = {
        let guard = state.db.lock().unwrap();
        guard
            .as_ref()
            .map(|db| {
                store::list_watch_roots(db)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|w| w.path)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    if let Ok(home) = app.path().home_dir() {
        for (label, sub) in [("Documents", "Documents"), ("Desktop", "Desktop"), ("Downloads", "Downloads")] {
            let p = home.join(sub);
            if p.is_dir() {
                let path = p.to_string_lossy().to_string();
                let enabled = existing.contains(&path);
                out.push(WatchRootDto { path, name: label.to_string(), enabled });
            }
        }
    }
    out
}

#[tauri::command(async)]
fn add_watch_root(path: String, state: State<AppState>) -> Result<(), String> {
    if path.trim().is_empty() {
        return Ok(());
    }
    let guard = state.db.lock().unwrap();
    if let Some(db) = guard.as_ref() {
        store::add_watch_root(db, &path, now_secs() as i64).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command(async)]
fn remove_watch_root(path: String, state: State<AppState>) -> Result<(), String> {
    let guard = state.db.lock().unwrap();
    if let Some(db) = guard.as_ref() {
        store::remove_watch_root(db, &path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command(async)]
fn set_watch_root_enabled(path: String, enabled: bool, state: State<AppState>) -> Result<(), String> {
    let guard = state.db.lock().unwrap();
    if let Some(db) = guard.as_ref() {
        store::set_watch_root_enabled(db, &path, enabled).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Reconcile a session's references from the frontend's authoritative path list.
/// Links every path that already exists in the global index to this session, and
/// drops references to paths no longer in the session. Fast (no indexing) — makes
/// already-indexed files immediately searchable in-session even if linking at
/// index time drifted. Files not yet in the global index are handled by runIndex.
#[tauri::command(async)]
fn sync_session_refs(session_id: String, paths: Vec<String>, state: State<AppState>) -> Result<(), String> {
    let sid = safe_id(&session_id);
    if sid.is_empty() {
        return Ok(());
    }
    let db_guard = state.db.lock().unwrap();
    let db = match db_guard.as_ref() {
        Some(c) => c,
        None => return Ok(()),
    };
    let now = now_secs() as i64;
    // Desired doc_ids = those of the session's paths that exist in global.
    let mut desired = std::collections::HashSet::new();
    for p in &paths {
        if let Some(doc_id) = store::doc_id_by_path(db, p) {
            let _ = store::link_session_doc(db, &sid, doc_id, now);
            desired.insert(doc_id);
        }
    }
    // Drop stale references (files removed from the session).
    if let Ok(existing) = store::session_doc_ids(db, &sid) {
        for doc_id in existing {
            if !desired.contains(&doc_id) {
                let _ = store::unlink_session_doc(db, &sid, doc_id);
            }
        }
    }
    Ok(())
}

/// Set the session the UI is currently viewing.
#[tauri::command(async)]
fn activate_index(session_id: String, state: State<AppState>) -> Result<(), String> {
    let id = safe_id(&session_id);
    if id.is_empty() {
        return Err("id phiên không hợp lệ".to_string());
    }
    *state.current_session.lock().unwrap() = id;
    Ok(())
}

/// "Delete a session's index" now means: drop the session's REFERENCES. The
/// documents (and their chunks/vectors) remain in the global index for other
/// sessions and whole-machine search (orphans kept by design).
#[tauri::command(async)]
fn delete_index(session_id: String, state: State<AppState>) -> Result<(), String> {
    let id = safe_id(&session_id);
    if id.is_empty() {
        return Ok(());
    }
    {
        let guard = state.db.lock().unwrap();
        if let Some(db) = guard.as_ref() {
            let _ = db.execute("DELETE FROM session_documents WHERE session_id = ?1", [&id]);
        }
    }
    for suffix in ["", "-wal", "-shm"] {
        let p = state.indexes_dir.join(format!("{id}.db{suffix}"));
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

// ---- T4: semantic search -------------------------------------------------

fn ensure_embedder(state: &State<AppState>) -> Result<(), String> {
    let mut guard = state.embedder.lock().unwrap();
    if guard.is_none() {
        let e = embed::Embedder::new(state.model_dir.clone())?;
        *guard = Some(e);
    }
    Ok(())
}

#[derive(Serialize)]
struct SearchHit {
    chunk_id: i64,
    doc_id: i64,
    doc_path: String,
    doc_name: String,
    locator: String,
    page: Option<u32>,
    text: String,
    parent_text: String,
    from_vector: bool,
    from_keyword: bool,
}

/// RRF-fused retrieval on one index connection → (score, hit), ranked.
fn retrieve_scored(
    db: &rusqlite::Connection,
    qemb: Option<&[f32]>,
    q: &str,
    limit: usize,
    allow: Option<&std::collections::HashSet<i64>>,
) -> Vec<(f64, SearchHit)> {
    use std::collections::{HashMap, HashSet};
    // Scope (a session's documents) is applied BEFORE the caps, fusion and relevance
    // floor: otherwise other documents fill the top 30 and the session's own get cut.
    let (vec_k, kw_k) = (30, if qemb.is_some() { 30 } else { 60 });
    let widen = if allow.is_some() { 12 } else { 1 };
    let mut vec_hits = qemb.map(|e| store::knn(db, e, vec_k * widen).unwrap_or_default()).unwrap_or_default();
    // Step 6: accent-free keyword query against the folded index.
    let fts_q = rerank::fts_query(q);
    let mut fts_hits = if fts_q.is_empty() {
        Vec::new()
    } else {
        store::fts_search(db, &fts_q, kw_k * widen).unwrap_or_default()
    };
    if let Some(allow) = allow {
        let ids: Vec<i64> = vec_hits.iter().map(|x| x.0).chain(fts_hits.iter().copied()).collect();
        let doc_of = store::chunk_docs(db, &ids).unwrap_or_default();
        let ok = |id: &i64| doc_of.get(id).is_some_and(|d| allow.contains(d));
        vec_hits.retain(|(id, _)| ok(id));
        fts_hits.retain(ok);
        vec_hits.truncate(vec_k);
        fts_hits.truncate(kw_k);
    }
    let k = 60.0f64;
    // Weight semantic (vector) higher than keyword. Keyword matches on common
    // Vietnamese content words ("hồ sơ", "nộp") otherwise inflate semantically
    // unrelated docs (e.g. a tax form matching a university-application query).
    const VEC_W: f64 = 1.0;
    const KW_W: f64 = 0.5;
    let mut score: HashMap<i64, f64> = HashMap::new();
    let mut from_vec: HashSet<i64> = HashSet::new();
    let mut from_kw: HashSet<i64> = HashSet::new();
    for (rank, (id, _)) in vec_hits.iter().enumerate() {
        *score.entry(*id).or_insert(0.0) += VEC_W / (k + rank as f64 + 1.0);
        from_vec.insert(*id);
    }
    for (rank, id) in fts_hits.iter().enumerate() {
        *score.entry(*id).or_insert(0.0) += KW_W / (k + rank as f64 + 1.0);
        from_kw.insert(*id);
    }
    // Co-occurrence boost: a doc found by BOTH semantic and keyword search is far
    // more likely genuinely relevant than one found by only one signal.
    for id in from_vec.intersection(&from_kw) {
        if let Some(s) = score.get_mut(id) {
            *s *= 1.5;
        }
    }
    let mut ranked: Vec<(i64, f64)> = score.into_iter().collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    // Re-rank a wider pool than we return (step 6), then cut.
    ranked.truncate((limit * 2).max(40));
    // Hide 'missing' documents (deleted on disk) from results — their data is
    // kept for restore/cleanup but they shouldn't surface in search.
    let missing: std::collections::HashSet<i64> =
        store::missing_doc_ids(db).unwrap_or_default().into_iter().collect();
    let mut pool: Vec<(f64, SearchHit)> = Vec::new();
    for (id, sc) in ranked {
        if let Ok(Some(d)) = store::chunk_detail(db, id) {
            if missing.contains(&d.doc_id) {
                continue;
            }
            pool.push((
                sc,
                SearchHit {
                    chunk_id: id,
                    doc_id: d.doc_id,
                    doc_path: d.doc_path,
                    doc_name: d.doc_name,
                    locator: d.locator,
                    page: d.page,
                    text: d.text,
                    parent_text: d.parent_text,
                    from_vector: from_vec.contains(&id),
                    from_keyword: from_kw.contains(&id),
                },
            ));
        }
    }
    // Vietnamese-aware re-ranking: whole words, phrases, numbers, accents;
    // the file name counts too ("hợp đồng thuê nhà.pdf").
    let texts: Vec<String> = pool.iter().map(|(_, h)| format!("{} {}", h.doc_name, h.text)).collect();
    let items: Vec<(f64, &str)> = pool.iter().zip(texts.iter()).map(|((sc, _), t)| (*sc, t.as_str())).collect();
    let order = rerank::rerank(q, &items);
    let mut slots: Vec<Option<(f64, SearchHit)>> = pool.into_iter().map(Some).collect();
    let mut out: Vec<(f64, SearchHit)> = order.iter().filter_map(|(i, s)| slots[*i].take().map(|(_, h)| (*s, h))).collect();
    // Relevance floor: drop the weak tail (far below the best hit). The top hit always survives.
    if let Some(top) = out.first().map(|x| x.0) {
        if top > 0.0 {
            out.retain(|(s, _)| *s >= top * 0.35);
        }
    }
    out.truncate(limit);
    out
}

/// Resolve the doc_id filter for a scope. Returns None for whole-index search
/// (no filter), or Some(set) restricting results to the current session's docs.
/// scope: "whole" → None; anything else (default) → current session's docs.
fn scope_filter(db: &rusqlite::Connection, state: &State<AppState>, scope: &str) -> Option<std::collections::HashSet<i64>> {
    if scope == "whole" {
        return None;
    }
    let sid = state.current_session.lock().unwrap().clone();
    if sid.is_empty() {
        // No active session → an empty set (session scope shows nothing rather
        // than leaking the whole index).
        return Some(std::collections::HashSet::new());
    }
    let ids = store::session_doc_ids(db, &sid).unwrap_or_default();
    Some(ids.into_iter().collect())
}

/// Hybrid semantic + keyword search over the index. Results fused with
/// Reciprocal Rank Fusion, each carrying a source citation. scope=session
/// (default) restricts to the current session's documents; scope=whole searches
/// the entire global index (chat tổng).
#[tauri::command(async)]
fn search(
    query: String,
    limit: Option<usize>,
    scope: Option<String>,
    state: State<AppState>,
) -> Result<Vec<SearchHit>, String> {
    let limit = limit.unwrap_or(15);
    let scope = scope.unwrap_or_else(|| "session".to_string());
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    // No embedding model (Lite, or not downloaded yet) → keyword search only.
    let qemb = ensure_embedder(&state).ok().and_then(|_| {
        let guard = state.embedder.lock().unwrap();
        guard.as_ref().and_then(|e| e.embed_query(q).ok())
    });
    let db_guard = state.db.lock().unwrap();
    let db = match db_guard.as_ref() {
        Some(c) => c,
        None => return Err("Chưa mở được chỉ mục".to_string()),
    };
    let allow = scope_filter(db, &state, &scope);
    // Scope isolation is ABSOLUTE — a doc outside the session is never returned even
    // if its vector is more similar (filtered inside retrieval, and checked again here).
    let hits = retrieve_scored(db, qemb.as_deref(), q, limit, allow.as_ref())
        .into_iter()
        .map(|(_, h)| h)
        .filter(|h| allow.as_ref().map(|s| s.contains(&h.doc_id)).unwrap_or(true))
        .collect();
    Ok(hits)
}

/// Show the main window (from the tray, a second launch or a file opened with BIZZTALK).
fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Files opened with BIZZTALK from Finder / File Explorer: queue them, tell the screen.
fn files_opened(app: &tauri::AppHandle, files: Vec<String>) {
    if files.is_empty() {
        return;
    }
    if let Some(st) = app.try_state::<openwith::OpenState>() {
        st.push(files);
    }
    show_main(app);
    let _ = app.emit("open-files", ());
}

/// Files waiting to be handled (the screen calls this on start and on "open-files").
#[tauri::command]
fn take_opened_files(st: State<openwith::OpenState>) -> Vec<String> {
    st.take()
}

/// "Luôn sẵn sàng": start with the computer (hidden in the tray) and hide instead of quit.
#[tauri::command]
fn always_ready_get(st: State<openwith::OpenState>) -> bool {
    st.keep()
}

#[tauri::command]
fn always_ready_set(on: bool, app: tauri::AppHandle, st: State<openwith::OpenState>) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    let auto = app.autolaunch();
    let r = if on { auto.enable() } else { auto.disable() };
    if let Err(e) = r {
        // Turning off must still stop hiding to the tray.
        if on {
            return Err(format!("Không bật được khởi động cùng máy: {e}"));
        }
    }
    openwith::save_keep_in_tray(&dir, on)?;
    st.set_keep(on);
    Ok(on)
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let open = MenuItem::with_id(app, "open", "Mở BIZZTALK", true, None::<&str>)?;
    let find = MenuItem::with_id(app, "find", "Tìm file…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Thoát BIZZTALK", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &find, &quit])?;
    let mut b = TrayIconBuilder::with_id("main")
        .tooltip("BIZZTALK")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show_main(app),
            "find" => {
                show_main(app);
                let _ = app.emit("quick-search", ());
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}

/// Folders holding the app's own settings files (the same folder on macOS/Windows).
fn app_dirs(app: &tauri::AppHandle) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for d in [app.path().app_data_dir(), app.path().app_config_dir()].into_iter().flatten() {
        if !v.contains(&d) {
            v.push(d);
        }
    }
    v
}

/// Is a statistics address built into this copy of the app? (None → nothing is ever sent.)
#[tauri::command]
fn telemetry_endpoint() -> bool {
    telemetry::endpoint().is_some()
}

/// Send one batch the user agreed to (statistics) or one piece of feedback they wrote.
#[tauri::command(async)]
fn telemetry_send(body: String, kind: String) -> Result<(), String> {
    let url = telemetry::endpoint().ok_or("Bản này không có địa chỉ nhận dữ liệu")?;
    telemetry::send(url, &body, &kind)
}

/// "Kiểm tra bảo mật" in Settings: read-only look at what protects the user's papers.
#[tauri::command(async)]
fn security_check(app: tauri::AppHandle) -> Result<secure::SecurityReport, String> {
    let vdir = vault_dir(&app, None)?;
    let vs = vault::status(&vdir);
    let docs = app.path().document_dir().ok();
    let backup = docs.as_deref().and_then(|d| secure::newest_backup(d, std::time::SystemTime::now()));
    Ok(secure::SecurityReport {
        disk_encryption: secure::disk_encryption(),
        api_key: cloud::key_location(&cloud_dir(&app)?).into(),
        vault_exists: vs.exists,
        vault_unlocked: vs.unlocked,
        backup_days: backup.map(|b| b.0),
        backup_locked: backup.map(|b| b.1).unwrap_or(false),
        loose_sensitive: find_sensitive_files(app.clone()).len(),
        transfer_running: transfer::current().is_some(),
    })
}

/// Save everything worth keeping into one .zip in `dest_dir` (default: Documents).
#[tauri::command(async)]
fn backup_create(dest_dir: Option<String>, with_index: bool, password: Option<String>, app: tauri::AppHandle, state: State<AppState>) -> Result<backup::BackupInfo, String> {
    let dir = match dest_dir {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => app.path().document_dir().map_err(|e| e.to_string())?,
    };
    let password = password.filter(|p| !p.is_empty());
    let ext = if password.is_some() { backup::LOCKED_EXT } else { "zip" };
    let dest = tools::unique_path(&dir, &format!("BIZZTALK sao luu {}", backup::today()), ext);
    let guard = state.db.lock().unwrap();
    let db = if with_index { guard.as_ref() } else { None };
    match password {
        Some(pw) => backup::create_locked(&dest, &app_dirs(&app), db, env!("CARGO_PKG_VERSION"), &backup::today(), &pw),
        None => backup::create(&dest, &app_dirs(&app), db, env!("CARGO_PKG_VERSION"), &backup::today()),
    }
}

/// What is inside a backup (shown before restoring). A locked backup answers
/// `CAN_MAT_KHAU` until its password is given.
#[tauri::command(async)]
fn backup_inspect(path: String, password: Option<String>) -> Result<backup::Manifest, String> {
    let o = backup::open_backup(Path::new(&path), password.as_deref())?;
    backup::inspect(&o.path)
}

/// Restore a backup. The current data is first saved to "Sao luu tu dong" inside the
/// app's folder, so a mistaken restore can be undone. The screen reloads afterwards.
#[tauri::command(async)]
fn backup_restore(path: String, password: Option<String>, app: tauri::AppHandle, state: State<AppState>) -> Result<Vec<String>, String> {
    use tauri_plugin_store::StoreExt;
    let opened = backup::open_backup(Path::new(&path), password.as_deref())?;
    let zip = opened.path.clone();
    let m = backup::inspect(&zip)?;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let safety_dir = data_dir.join("Sao luu tu dong");
    fs::create_dir_all(&safety_dir).map_err(|e| e.to_string())?;
    let mut guard = state.db.lock().unwrap();
    let safety = tools::unique_path(&safety_dir, &format!("truoc khi khoi phuc {}", backup::today()), "zip");
    backup::create(&safety, &app_dirs(&app), if m.with_index { guard.as_ref() } else { None }, env!("CARGO_PKG_VERSION"), &backup::today())?;
    // Swap the search database while it is closed.
    let db_tmp = state.global_db_path.with_extension("db.restore");
    if m.with_index {
        *guard = None;
    }
    let restored = backup::restore(&zip, &data_dir, m.with_index.then_some(db_tmp.as_path()));
    if m.with_index {
        if db_tmp.is_file() {
            for ext in ["db-wal", "db-shm"] {
                let _ = fs::remove_file(state.global_db_path.with_extension(ext));
            }
            let _ = fs::rename(&db_tmp, &state.global_db_path);
        }
        *guard = store::open_index(state.global_db_path.to_string_lossy().as_ref()).ok();
    }
    drop(guard);
    let restored = restored?;
    // Settings files already open in the app re-read the restored copy.
    for name in &restored {
        if name.ends_with(".json") {
            if let Some(st) = app.get_store(name) {
                let _ = st.reload();
            }
        }
    }
    if let Some(st) = app.try_state::<openwith::OpenState>() {
        if let Ok(cfg) = app.path().app_config_dir() {
            st.set_keep(openwith::load_keep_in_tray(&cfg));
        }
    }
    Ok(restored)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // pdf-extract panics on many malformed/unusual PDFs (Identity-H, DeviceN,
    // ObjectNotFound…). We already contain these on a worker thread and skip the
    // file; suppress their stderr spam so the terminal stays readable. Other
    // panics print normally.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(loc) = info.location() {
            if loc.file().contains("pdf-extract") {
                return;
            }
        }
        default_hook(info);
    }));
    tauri::Builder::default()
        // Must come first: a second launch (or "Mở bằng BIZZTALK" while it runs) only
        // hands its files to this window instead of opening another app.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            let files = openwith::files_from_args(&argv, Some(Path::new(&cwd)));
            if files.is_empty() {
                show_main(app);
            } else {
                files_opened(app, files);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![openwith::START_HIDDEN]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        // Public key comes from the build (update.rs); without it the updater stays unused.
        .plugin(tauri_plugin_updater::Builder::new().pubkey(update::pubkey()).build())
        .manage(update::Pending::default())
        .plugin(
            // Quick file search from anywhere: brings BIZZTALK forward with the search box open.
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                        let _ = app.emit("quick-search", ());
                    }
                })
                .build(),
        )
        .setup(|app| {
            // Vault: lock by itself after 5 minutes unused (the screen is told so it can show the lock).
            {
                let h = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    if vault::lock_if_idle(vault::IDLE_LOCK) {
                        let _ = h.emit("vault-locked", "idle");
                    }
                });
            }
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir).ok();
            let indexes_dir = dir.join("indexes");
            std::fs::create_dir_all(&indexes_dir).ok();
            let model_dir = dir.join("models");
            std::fs::create_dir_all(&model_dir).ok();
            // If the model cache is empty, seed it from the copy bundled with the
            // app (resources/models) so search works offline on first run without
            // a download. No-op if nothing was bundled → falls back to fetch.
            if dir_is_empty(&model_dir) {
                if let Ok(res) = app.path().resource_dir() {
                    let bundled = res.join("models");
                    if bundled.is_dir() && !dir_is_empty(&bundled) {
                        let _ = copy_dir_all(&bundled, &model_dir);
                    }
                }
            }
            let global_db_path = dir.join("global.db");
            // Open the single global index up front. One document = one row here,
            // shared across sessions (sessions only reference documents).
            let global_conn = store::open_index(global_db_path.to_string_lossy().as_ref()).ok();
            if let Some(c) = &global_conn {
                let _ = store::meta_set(c, "schema_version", "1");
                // Crash recovery: any file left mid-index becomes 'discovered' so
                // the worker retries it (or skips it fast if it's a junk file).
                let _ = c.execute("UPDATE documents SET status='discovered' WHERE status='indexing'", []);
            }
            app.manage(AppState {
                db: Mutex::new(global_conn),
                embedder: Mutex::new(None),
                model_dir,
                indexes_dir,
                global_db_path,
                current_session: Mutex::new(String::new()),
                cancel_index: AtomicBool::new(false),
                ollama_child: Mutex::new(None),
            });
            // Default-app behaviour: files from the command line, tray, start hidden.
            let open_state = openwith::OpenState::default();
            if let Ok(cfg) = app.path().app_config_dir() {
                open_state.set_keep(openwith::load_keep_in_tray(&cfg));
            }
            let args: Vec<String> = std::env::args().collect();
            open_state.push(openwith::files_from_args(&args, std::env::current_dir().ok().as_deref()));
            let keep = open_state.keep();
            app.manage(open_state);
            if let Err(e) = build_tray(app) {
                eprintln!("tray: {e}");
            }
            if keep && openwith::started_hidden(&args) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            // "Luôn sẵn sàng": closing the window hides it; the tray menu quits.
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if w.label() == "main" && w.app_handle().try_state::<openwith::OpenState>().is_some_and(|s| s.keep()) {
                    api.prevent_close();
                    let _ = w.hide();
                    // Out of sight = locked: nobody can open the vault from a hidden window.
                    if vault::is_unlocked() {
                        vault::lock();
                        let _ = w.app_handle().emit("vault-locked", "hidden");
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            ping,
            scan_folder,
            describe_files,
            describe_dropped,
            extract_text,
            index_sources,
            index_text,
            embed_pending,
            index_stats,
            search,
            activate_index,
            sync_session_refs,
            list_watch_roots,
            suggested_watch_roots,
            add_watch_root,
            remove_watch_root,
            set_watch_root_enabled,
            scan_watch_roots,
            index_next_discovered,
            filename_index_search,
            cleanup_counts,
            cleanup_purge,
            is_onboarded,
            set_onboarded,
            get_profile,
            set_profile,
            index_progress,
            watch_root_progress,
            rebuild_topics,
            topic_view,
            propose_folder_sort,
            apply_folder_sort,
            undo_folder_sort,
            has_sort_undo,
            build_flavor,
            update::update_supported,
            papers_ics,
            update::update_check,
            update::update_install,
            update::update_restart,
            propose_rule_sort,
            delete_index,
            list_dir,
            browse_roots,
            scan_files_deep,
            find_duplicates,
            find_similar_images,
            auto_sort_folder,
            tool_zip,
            tool_extract,
            tool_images_to_pdf,
            tool_pdf_merge,
            tool_pdf_extract,
            tool_pdf_split,
            tool_pdf_rotate,
            tool_shrink_images,
            office_status,
            disk_usage,
            tool_watermark,
            tool_compress_target,
            tool_dossier,
            zalo_folders,
            transfer_start,
            transfer_stop,
            transfer_allow_firewall,
            transfer_current,
            vault_status,
            vault_create,
            vault_unlock,
            vault_lock,
            vault_list,
            vault_add,
            vault_extract,
            vault_delete,
            find_sensitive_files,
            find_sensitive_content,
            tool_invoices,
            ai_parse_command,
            quick_search,
            set_search_shortcut,
            voice_status,
            voice_download,
            voice_transcribe,
            tool_office_to_pdf,
            tool_pdf_compress,
            move_to_trash,
            spotlight_search,
            check_disk_access,
            machine_answer,
            ollama_status,
            ollama_binary_status,
            system_ram_gb,
            capability,
            ollama_pull,
            setup_ollama_runtime,
            start_ollama_runtime,
            os_platform,
            ollama_answer,
            ollama_rewrite,
            ollama_summarize,
            ollama_summarize_request,
            ollama_profile,
            work_diff,
            audio_rec_start,
            audio_rec_append,
            audio_rec_stop,
            audio_transcribe,
            audio_transcribe_cancel,
            study_outline,
            study_cards,
            study_quiz,
            research_meta,
            research_meta_ai,
            research_summary,
            vision_read,
            cloud_config_get,
            cloud_config_set,
            cloud_config_clear,
            cloud_answer,
            work_explain_changes,
            work_extract_table,
            work_draft,
            work_export_docx,
            work_export_xlsx,
            save_doc_profile,
            doc_profiles,
            ollama_suggest,
            compare_files,
            ocr_status,
            pipeline_outdated,
            docs_needing_summary,
            save_doc_summary,
            summary_search,
            query_facts,
            av_status,
            cancel_indexing,
            count_documents,
            take_opened_files,
            always_ready_get,
            always_ready_set,
            backup_create,
            security_check,
            telemetry_endpoint,
            telemetry_send,
            backup_inspect,
            backup_restore
        ])
        .build(tauri::generate_context!())
        .expect("error while building the Personal Data Layer application")
        .run(|app_handle, event| {
            // macOS: "Open with BIZZTALK" / dropping files on the Dock icon.
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            if let tauri::RunEvent::Opened { urls } = &event {
                let files: Vec<String> = urls
                    .iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .filter(|p| p.is_file())
                    .map(|p| p.to_string_lossy().to_string())
                    .collect();
                files_opened(app_handle, files);
            }
            // macOS: clicking the Dock icon while the window is hidden in the tray.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event {
                show_main(app_handle);
            }
            // On exit, stop the Ollama server IF Asoka started it (we never kill a
            // server the user was already running — that stays None).
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    if let Some(mut child) = state.ollama_child.lock().unwrap().take() {
                        let pid = child.id();
                        #[cfg(target_os = "windows")]
                        {
                            use std::os::windows::process::CommandExt;
                            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                            // /T kills the whole tree (serve + model runner), /F force.
                            let _ = std::process::Command::new("taskkill")
                                .args(["/PID", &pid.to_string(), "/T", "/F"])
                                .creation_flags(CREATE_NO_WINDOW)
                                .status();
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            let _ = child.kill();
                            let _ = pid;
                        }
                    }
                }
            }
        });
}
