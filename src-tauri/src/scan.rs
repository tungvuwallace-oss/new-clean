//! Selective Background Indexer — Step 2b: metadata-first scanner.
//!
//! Walks watched folders and records lightweight metadata (path/size/mtime)
//! WITHOUT reading content. Heavy work (extract/chunk/embed) is left to the
//! background Worker (Step 3). Exclusions keep it off system/cache dirs so an
//! 8GB machine stays responsive; oversized files are recorded but not indexed.

/// Indexing policy — comes from capability/config, NOT hard-coded into the
/// pipeline. `max_file_bytes` is the size above which a file is recorded as
/// `skipped_large` (metadata only) instead of being content-indexed.
#[derive(Clone, Copy)]
pub struct IndexPolicy {
    pub max_file_bytes: u64,
}

impl IndexPolicy {
    /// Default policy for a given RAM size. 8GB → ~50MB cap. Bigger machines can
    /// raise it later (this stays config-driven, not baked into extraction).
    pub fn for_ram(ram_gb: u32) -> Self {
        let mb = if ram_gb >= 16 { 200 } else { 50 };
        IndexPolicy { max_file_bytes: mb * 1024 * 1024 }
    }
}

/// A file discovered by the scanner (metadata only).
pub struct Discovered {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size: u64,
    pub mtime: i64,
    pub oversized: bool,
}

/// Directory names we never descend into (system, caches, VCS, build output).
const EXCLUDED_DIRS: &[&str] = &[
    "node_modules", ".git", ".svn", ".hg", "venv", ".venv", "env", "__pycache__",
    "target", "build", "dist", ".cache", "Caches", "Library", "System",
    "Applications", ".Trash", ".npm", ".cargo", ".rustup", ".gradle", ".m2",
    "DerivedData", "Pods", ".next", ".nuxt", ".idea", ".vscode",
];

/// Extensions we can content-index. Others are recorded as metadata only.
const SUPPORTED_EXTS: &[&str] = &[
    "txt", "md", "markdown", "csv", "pdf", "docx", "xlsx", "xls",
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic",
];

pub fn is_supported_ext(ext: &str) -> bool {
    SUPPORTED_EXTS.contains(&ext.to_lowercase().as_str())
}

/// Should this directory be skipped entirely (not descended)?
fn is_excluded_dir(name: &str) -> bool {
    // Hidden dirs (dotfiles) and known heavy/system dirs.
    if name.starts_with('.') && name != "." && name != ".." {
        return true;
    }
    EXCLUDED_DIRS.iter().any(|d| d.eq_ignore_ascii_case(name))
}

fn ext_of(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

/// Recursively scan a root folder, collecting metadata for supported files.
/// Bounded depth + count to stay light. Never reads file content.
pub fn scan_root(root: &str, policy: IndexPolicy, out: &mut Vec<Discovered>) {
    scan_dir(std::path::Path::new(root), policy, out, 0);
}

fn scan_dir(dir: &std::path::Path, policy: IndexPolicy, out: &mut Vec<Discovered>, depth: usize) {
    const MAX_DEPTH: usize = 12;
    const MAX_FILES: usize = 100_000; // safety cap for a single scan pass
    if depth > MAX_DEPTH || out.len() >= MAX_FILES {
        return;
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let ft = match entry.file_type() {
            Ok(f) => f,
            Err(_) => continue,
        };
        if ft.is_dir() {
            if is_excluded_dir(&name) {
                continue;
            }
            scan_dir(&path, policy, out, depth + 1);
        } else if ft.is_file() {
            if name.starts_with('.') {
                continue; // hidden files
            }
            // Office/temp lock & autosave files: same extension as real docs but
            // binary junk that hangs parsers. Skip them entirely.
            if name.starts_with("~$") || name.starts_with("~") || name.ends_with(".tmp") || name.starts_with(".~") {
                continue;
            }
            let ext = ext_of(&name);
            if !is_supported_ext(&ext) {
                continue; // unsupported type — not even metadata (keeps it lean)
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let size = meta.len();
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push(Discovered {
                path: path.to_string_lossy().to_string(),
                name,
                ext,
                size,
                mtime,
                oversized: size > policy.max_file_bytes,
            });
            if out.len() >= MAX_FILES {
                return;
            }
        }
    }
}
