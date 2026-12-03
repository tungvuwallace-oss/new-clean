//! Quick file search across the user's own folders (Lite + Full).
//!
//! A name-only index (path, accent-folded name, size, mtime) is built in the
//! background from the home folder, skipping hidden folders, app/OS data and
//! bundles (same rules as the cleaner), and refreshed when older than 10 min.
//! Search is in memory: every word must appear in the name ("hop dong thue"
//! finds "Hợp đồng thuê nhà 2025.pdf"), ranked by how well and how recently.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const INDEX_CAP: usize = 400_000;
const STALE: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub name: String,
    key: String,
    pub size: u64,
    pub mtime: i64,
    pub dir: bool,
}

#[derive(Default)]
pub struct Index {
    pub entries: Vec<Entry>,
    pub truncated: bool,
}

#[derive(Serialize, Debug, Clone)]
pub struct Hit {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub dir: bool,
}

#[derive(Serialize, Debug)]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    /// The first index is still being built — results may be incomplete.
    pub indexing: bool,
    pub indexed: usize,
}

fn mtime_of(md: &fs::Metadata) -> i64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Walk `roots` (no symlinks, no hidden or protected folders) into a name index.
pub fn build(roots: &[PathBuf], cap: usize) -> Index {
    let mut idx = Index::default();
    let mut stack: Vec<PathBuf> = roots.iter().filter(|r| r.is_dir()).cloned().collect();
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            if idx.entries.len() >= cap {
                idx.truncated = true;
                return idx;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || matches!(name.as_str(), "Thumbs.db" | "desktop.ini") || name.starts_with("~$") {
                continue;
            }
            let Ok(ft) = ent.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = ent.path();
            let is_dir = ft.is_dir();
            if is_dir && crate::cleaner::is_protected_dir(&name) {
                continue;
            }
            let md = ent.metadata().ok();
            idx.entries.push(Entry {
                key: crate::vault::plain(&name),
                path: path.to_string_lossy().to_string(),
                size: if is_dir { 0 } else { md.as_ref().map(|m| m.len()).unwrap_or(0) },
                mtime: md.as_ref().map(mtime_of).unwrap_or(0),
                name,
                dir: is_dir,
            });
            if is_dir {
                stack.push(path);
            }
        }
    }
    idx
}

/// Every query word must be in the name; better (whole word / prefix / exact)
/// and more recent matches rank first; files before folders on ties.
pub fn search(idx: &Index, q: &str, limit: usize, now: i64) -> Vec<Hit> {
    let words: Vec<String> = crate::vault::plain(q).split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let full = words.join(" ");
    let mut scored: Vec<(i64, &Entry)> = Vec::new();
    for e in &idx.entries {
        let k = &e.key;
        if !words.iter().all(|w| k.contains(w.as_str())) {
            continue;
        }
        let padded = format!(" {k} ");
        let stem = k.rsplit_once(' ').map(|(a, _)| a).unwrap_or(k);
        let mut s: i64 = 0;
        if stem.trim() == full || k == &full {
            s += 1000;
        }
        if k.starts_with(&words[0]) {
            s += 300;
        }
        if k.contains(&full) {
            s += 200;
        }
        for w in &words {
            if padded.contains(&format!(" {w} ")) {
                s += 120;
            } else if padded.contains(&format!(" {w}")) {
                s += 60;
            }
        }
        // Recency: up to +150 for files touched in the last month, fading over a year.
        let age_days = ((now - e.mtime).max(0) / 86_400) as i64;
        s += (150 - age_days.min(365) * 150 / 365).max(0);
        if e.dir {
            s -= 20;
        }
        // Shallower paths are usually what people mean.
        s -= e.path.matches(['/', '\\']).count() as i64 * 3;
        scored.push((s, e));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.mtime.cmp(&a.1.mtime)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, e)| Hit { path: e.path.clone(), name: e.name.clone(), size: e.size, mtime: e.mtime, dir: e.dir })
        .collect()
}

// ---- Background index (one per app run) ----------------------------------

struct Shared {
    index: Option<Arc<Index>>,
    built: Option<Instant>,
    building: bool,
}

fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Shared { index: None, built: None, building: false }))
}

/// Start (re)building in the background if there is no index or it is stale.
pub fn ensure(roots: Vec<PathBuf>) {
    let mut g = shared().lock().unwrap();
    let fresh = g.built.map(|t| t.elapsed() < STALE).unwrap_or(false);
    if g.building || (g.index.is_some() && fresh) {
        return;
    }
    g.building = true;
    drop(g);
    std::thread::spawn(move || {
        let idx = Arc::new(build(&roots, INDEX_CAP));
        let mut g = shared().lock().unwrap();
        g.index = Some(idx);
        g.built = Some(Instant::now());
        g.building = false;
    });
}

pub fn query(roots: Vec<PathBuf>, q: &str, limit: usize) -> SearchResult {
    ensure(roots);
    let (idx, building) = {
        let g = shared().lock().unwrap();
        (g.index.clone(), g.building)
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    match idx {
        Some(i) => SearchResult { hits: search(&i, q, limit, now), indexing: building && i.entries.is_empty(), indexed: i.entries.len() },
        None => SearchResult { hits: Vec::new(), indexing: true, indexed: 0 },
    }
}

/// The folders people keep their own files in: the whole home folder (minus
/// hidden / app-data folders), plus OneDrive-style folders that live there.
pub fn default_roots(home: Option<&Path>) -> Vec<PathBuf> {
    home.map(|h| vec![h.to_path_buf()]).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_and_ranks() {
        let root = std::env::temp_dir().join(format!("bz_find_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["Tai lieu/Hop dong", "Library/Caches", ".hidden", "node_modules/x", "Anh.photoslibrary/db"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("Tai lieu/Hop dong/Hợp đồng thuê nhà 2025.pdf"), b"x").unwrap();
        // macOS stores names decomposed (NFD): "Hợp đồng" with combining marks.
        fs::write(root.join("Tai lieu/Ho\u{31b}\u{323}p đo\u{302}\u{300}ng mua xe.docx"), b"x").unwrap();
        fs::write(root.join("hop_dong_cu.txt"), b"x").unwrap();
        fs::write(root.join("Library/Caches/hop dong.tmp"), b"x").unwrap();
        fs::write(root.join(".hidden/hop dong.pdf"), b"x").unwrap();
        fs::write(root.join("node_modules/x/hop dong.js"), b"x").unwrap();
        fs::write(root.join("Anh.photoslibrary/db/hop dong.jpg"), b"x").unwrap();
        fs::write(root.join("~$hop dong.docx"), b"x").unwrap();

        let idx = build(&[root.clone()], 1000);
        let names: Vec<&str> = idx.entries.iter().map(|e| e.name.as_str()).collect();
        assert!(!names.iter().any(|n| n.ends_with(".tmp") || n.ends_with(".js") || n.ends_with(".jpg") || n.starts_with("~$")), "{names:?}");

        let hits = search(&idx, "hop dong", 10, 0);
        let hn: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(hits.len(), 4, "{hn:?}"); // folder + 3 files
        assert!(hn.iter().any(|n| n.contains("mua xe")), "NFD name must match: {hn:?}");
        assert_eq!(hn[0], "Hop dong", "exact folder name first: {hn:?}");

        let thue = search(&idx, "HỢP ĐỒNG thuê", 10, 0);
        assert_eq!(thue.len(), 1);
        assert!(thue[0].name.starts_with("Hợp đồng thuê"));
        assert!(search(&idx, "   ", 10, 0).is_empty());
        assert!(search(&idx, "khong co gi", 10, 0).is_empty());

        let capped = build(&[root.clone()], 2);
        assert!(capped.truncated && capped.entries.len() == 2);
        fs::remove_dir_all(&root).ok();
    }
}
