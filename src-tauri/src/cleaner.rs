//! Cleaner + Folder Sort core logic — pure std, no Tauri, so it can be unit
//! tested on any machine (`cargo test` in a scratch crate). lib.rs only wraps
//! these functions as commands.
//!
//! Safety principles (data on the user's disk):
//! - Never follow symlinks while walking (no loops, no escaping the folder).
//! - Never descend into OS/app-managed data (Library, AppData, *.photoslibrary,
//!   *.app bundles…): "duplicates" inside those are part of a database, and
//!   trashing them corrupts the app (e.g. the Photos library).
//! - Duplicates are confirmed BYTE-FOR-BYTE, not by a partial fingerprint.
//! - Hard links to the same inode are not reported as duplicates (trashing one
//!   frees no space).
//! - Sort moves stay inside the chosen folder, never overwrite, and every batch
//!   is appended to an undo log; undo keeps entries that failed so nothing is
//!   silently forgotten.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

// ---------------------------------------------------------------------------
// Scan
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileMeta {
    pub path: String,
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub mtime: i64, // unix seconds; 0 if unknown
}

#[derive(Serialize, Debug, Default)]
pub struct ScanResult {
    pub files: Vec<FileMeta>,
    /// Folders with nothing inside (or only OS junk like .DS_Store).
    pub empty_dirs: Vec<String>,
    /// True when the file cap was hit — the UI must say results are partial.
    pub truncated: bool,
    /// Protected folders we deliberately did not enter (app data, bundles…).
    pub skipped_protected: usize,
}

pub const SCAN_CAP: usize = 50_000;

/// Directory names never entered by the cleaner (system/app-managed/VCS/build).
const PROTECTED_DIRS: &[&str] = &[
    "node_modules", ".git", ".svn", ".hg", "Library", "System", "Applications",
    "AppData", "Program Files", "Program Files (x86)", "Windows", "ProgramData",
    "$Recycle.Bin", ".Trash", ".Trashes", "System Volume Information",
    ".cargo", ".rustup", ".npm", ".gradle", ".m2", "venv", ".venv", "__pycache__",
];

/// macOS packages = folders the OS shows as a single file. Their contents are
/// owned by an app; never list or trash files inside.
const BUNDLE_EXTS: &[&str] = &[
    "app", "bundle", "framework", "plugin", "kext", "photoslibrary",
    "musiclibrary", "tvlibrary", "imovielibrary", "fcpbundle", "lrdata",
    "lrlibrary", "aplibrary", "photolibrary", "migratedphotolibrary", "xcodeproj",
    "xcworkspace", "pages", "numbers", "key", "logicx", "band", "rtfd",
    "sparsebundle", "pkg", "mpkg", "workflow", "scptd", "playground",
];

/// OS junk that does not make a folder "non-empty".
fn is_os_junk(name: &str) -> bool {
    matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini" | ".localized")
}

pub fn is_protected_dir(name: &str) -> bool {
    if PROTECTED_DIRS.iter().any(|d| d.eq_ignore_ascii_case(name)) {
        return true;
    }
    if let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str()) {
        let ext = ext.to_ascii_lowercase();
        if BUNDLE_EXTS.contains(&ext.as_str()) {
            return true;
        }
    }
    false
}

fn mtime_of(md: &fs::Metadata) -> i64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Recursively scan `root` (metadata only). Hidden FILES are included (junk
/// like .DS_Store must be visible to the cleaner) but hidden DIRS, protected
/// dirs and symlinks are not entered.
pub fn scan(root: &str, cap: usize) -> ScanResult {
    let mut res = ScanResult::default();
    // The root itself is always entered (the user chose it explicitly); only
    // protected folders *inside* it are skipped.
    let root_path = PathBuf::from(root);
    let mut stack = vec![root_path.clone()];
    while let Some(dir) = stack.pop() {
        if res.files.len() >= cap {
            res.truncated = true;
            break;
        }
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let mut meaningful = 0usize;
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            // file_type() does NOT follow symlinks.
            let ft = match ent.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_symlink() {
                meaningful += 1;
                continue;
            }
            if ft.is_dir() {
                meaningful += 1;
                if name.starts_with('.') {
                    continue;
                }
                if is_protected_dir(&name) {
                    res.skipped_protected += 1;
                    continue;
                }
                stack.push(ent.path());
            } else if ft.is_file() {
                if !is_os_junk(&name) {
                    meaningful += 1;
                }
                if res.files.len() >= cap {
                    res.truncated = true;
                    continue;
                }
                let md = match ent.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                res.files.push(FileMeta {
                    path: ent.path().to_string_lossy().to_string(),
                    name,
                    size: md.len(),
                    mtime: mtime_of(&md),
                });
            } else {
                meaningful += 1; // sockets, fifos… leave the folder alone
            }
        }
        if meaningful == 0 && dir != root_path {
            res.empty_dirs.push(dir.to_string_lossy().to_string());
        }
    }
    res
}

// ---------------------------------------------------------------------------
// Duplicates
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Clone)]
pub struct DupeGroup {
    pub size: u64,
    /// Files with identical content. files[0] is the suggested copy to KEEP.
    pub files: Vec<FileMeta>,
}

#[derive(Serialize, Debug, Default)]
pub struct DupeReport {
    pub groups: Vec<DupeGroup>,
    /// Same-size candidates that were checked (for the UI's "đã kiểm tra N file").
    pub checked: usize,
}

/// Fingerprint of the first and last 64 KB — a cheap pre-filter only.
fn partial_fingerprint(path: &str, len: u64) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut f = fs::File::open(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    len.hash(&mut h);
    let mut buf = vec![0u8; 65536];
    let n = read_full(&mut f, &mut buf).ok()?;
    buf[..n].hash(&mut h);
    if len > 131_072 {
        f.seek(SeekFrom::End(-65536)).ok()?;
        let n2 = read_full(&mut f, &mut buf).ok()?;
        buf[..n2].hash(&mut h);
    }
    Some(h.finish())
}

fn read_full(f: &mut fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = f.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

/// Exact byte-for-byte comparison (streamed, 256 KB at a time).
pub fn same_content(a: &str, b: &str) -> bool {
    let (mut fa, mut fb) = match (fs::File::open(a), fs::File::open(b)) {
        (Ok(x), Ok(y)) => (x, y),
        _ => return false,
    };
    match (fa.metadata(), fb.metadata()) {
        (Ok(ma), Ok(mb)) if ma.len() == mb.len() => {}
        _ => return false,
    }
    let mut ba = vec![0u8; 262_144];
    let mut bb = vec![0u8; 262_144];
    loop {
        let na = match read_full(&mut fa, &mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let nb = match read_full(&mut fb, &mut bb) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na != nb || ba[..na] != bb[..nb] {
            return false;
        }
        if na == 0 {
            return true;
        }
    }
}

/// Identity of the underlying file (hard links share it). None = unknown.
#[cfg(unix)]
fn file_identity(path: &str) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}
#[cfg(not(unix))]
fn file_identity(_path: &str) -> Option<(u64, u64)> {
    None
}

/// Lower score = better copy to keep. Prefers originals over obvious copies,
/// non-Downloads/temp locations, shorter paths, then the oldest file.
fn keep_score(f: &FileMeta) -> (u8, u8, usize, i64) {
    let lname = f.name.to_lowercase();
    let lpath = f.path.replace('\\', "/").to_lowercase();
    let copy_like = lname.contains(" copy")
        || lname.contains("- copy")
        || lname.contains("bản sao")
        || lname.contains("ban sao")
        || has_copy_counter(&lname);
    let transient = lpath.contains("/downloads/")
        || lpath.contains("/tmp/")
        || lpath.contains("/temp/")
        || lpath.contains("/.trash/");
    (copy_like as u8, transient as u8, f.path.len(), f.mtime)
}

/// "report (1).pdf", "photo(2).jpg", "file 3.txt"-style counters.
fn has_copy_counter(lname: &str) -> bool {
    let stem = match lname.rfind('.') {
        Some(i) if i > 0 => &lname[..i],
        _ => lname,
    };
    let stem = stem.trim_end();
    if let Some(open) = stem.rfind('(') {
        if stem.ends_with(')') {
            let inner = &stem[open + 1..stem.len() - 1];
            return !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit());
        }
    }
    false
}

/// Find byte-identical duplicates among `files`.
/// Stages: size → (skip hard links) → partial fingerprint → full byte compare.
/// Runs the IO-heavy stages on a few worker threads.
pub fn find_duplicates(files: Vec<FileMeta>) -> DupeReport {
    // 1) group by size (empty files are not "wasted space").
    let mut by_size: HashMap<u64, Vec<FileMeta>> = HashMap::new();
    for f in files {
        if f.size > 0 {
            by_size.entry(f.size).or_default().push(f);
        }
    }
    let mut size_groups: Vec<Vec<FileMeta>> = by_size
        .into_values()
        .filter(|g| g.len() > 1)
        .map(|g| {
            // 2) drop extra hard links of the same inode (keep one per identity).
            let mut seen = std::collections::HashSet::new();
            g.into_iter()
                .filter(|f| match file_identity(&f.path) {
                    Some(id) => seen.insert(id),
                    None => true,
                })
                .collect::<Vec<_>>()
        })
        .filter(|g| g.len() > 1)
        .collect();
    // Biggest first so the most valuable groups finish early.
    size_groups.sort_by(|a, b| b[0].size.cmp(&a[0].size));
    let checked: usize = size_groups.iter().map(|g| g.len()).sum();

    // 3+4) per size-group work, spread over worker threads.
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4);
    let queue = std::sync::Mutex::new(size_groups.into_iter());
    let results = std::sync::Mutex::new(Vec::<DupeGroup>::new());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let next = queue.lock().unwrap().next();
                let group = match next {
                    Some(g) => g,
                    None => break,
                };
                let found = confirm_group(group);
                if !found.is_empty() {
                    results.lock().unwrap().extend(found);
                }
            });
        }
    });
    let mut groups = results.into_inner().unwrap();
    for g in groups.iter_mut() {
        g.files.sort_by(|a, b| keep_score(a).cmp(&keep_score(b)));
    }
    groups.sort_by(|a, b| {
        let wa = a.size * (a.files.len() as u64 - 1);
        let wb = b.size * (b.files.len() as u64 - 1);
        wb.cmp(&wa)
    });
    DupeReport { groups, checked }
}

/// Same-size files → groups of byte-identical files.
fn confirm_group(group: Vec<FileMeta>) -> Vec<DupeGroup> {
    let size = group[0].size;
    let mut by_fp: HashMap<u64, Vec<FileMeta>> = HashMap::new();
    for f in group {
        if let Some(fp) = partial_fingerprint(&f.path, f.size) {
            by_fp.entry(fp).or_default().push(f);
        }
    }
    let mut out = Vec::new();
    for (_, cands) in by_fp {
        if cands.len() < 2 {
            continue;
        }
        // Partition candidates into exact-equality classes.
        let mut classes: Vec<Vec<FileMeta>> = Vec::new();
        'next: for f in cands {
            for class in classes.iter_mut() {
                if same_content(&class[0].path, &f.path) {
                    class.push(f);
                    continue 'next;
                }
            }
            classes.push(vec![f]);
        }
        for c in classes {
            if c.len() > 1 {
                out.push(DupeGroup { size, files: c });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Rule-based sort (no AI, works on every file type, instant)
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Clone)]
pub struct RuleSortItem {
    pub name: String,
    pub path: String,
    /// Destination sub-folder name (ASCII-safe).
    pub topic: String,
}

pub fn kind_folder(ext: &str) -> &'static str {
    match ext {
        "pdf" | "doc" | "docx" | "txt" | "md" | "markdown" | "rtf" | "odt" | "pages" | "epub" => "Tai lieu",
        "xls" | "xlsx" | "csv" | "numbers" | "ods" => "Bang tinh",
        "ppt" | "pptx" | "key" | "odp" => "Trinh chieu",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "heif" | "bmp" | "tif" | "tiff" | "svg" | "raw" | "cr2" | "nef" | "arw" | "dng" => "Hinh anh",
        "mp4" | "mov" | "avi" | "mkv" | "webm" | "wmv" | "m4v" | "flv" => "Video",
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "wma" | "aiff" => "Am thanh",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" => "File nen",
        "dmg" | "pkg" | "exe" | "msi" | "apk" | "deb" | "rpm" | "appimage" => "Bo cai dat",
        "js" | "ts" | "py" | "rs" | "java" | "c" | "cpp" | "h" | "go" | "rb" | "php" | "html" | "css" | "json" | "xml" | "yaml" | "yml" | "sh" | "sql" | "ipynb" => "Ma nguon",
        "ttf" | "otf" | "woff" | "woff2" => "Font",
        _ => "Khac",
    }
}

fn year_month(mtime: i64) -> String {
    // Civil-from-days (Howard Hinnant), UTC — no chrono dependency.
    let days = mtime.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}")
}

/// Propose a sort for the files DIRECTLY inside `folder` (not recursive — the
/// typical "tidy my Downloads/Desktop" case). `mode` = "type" | "date".
/// Hidden files, OS junk and the undo log are left alone. Touches nothing.
pub fn propose_rule_sort(folder: &str, mode: &str) -> Vec<RuleSortItem> {
    let mut out = Vec::new();
    let rd = match fs::read_dir(folder) {
        Ok(r) => r,
        Err(_) => return out,
    };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with("~$") || is_os_junk(&name) {
            continue;
        }
        let ft = match ent.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if !ft.is_file() {
            continue; // folders, bundles (.app is a dir), symlinks stay put
        }
        let ext = Path::new(&name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let topic = match mode {
            "date" => {
                let mt = ent.metadata().map(|m| mtime_of(&m)).unwrap_or(0);
                if mt > 0 { year_month(mt) } else { "Khong ro ngay".to_string() }
            }
            _ => kind_folder(&ext).to_string(),
        };
        out.push(RuleSortItem { name, path: ent.path().to_string_lossy().to_string(), topic });
    }
    out.sort_by(|a, b| a.topic.cmp(&b.topic).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// Extensions of downloads still in progress (Chrome, Firefox, Safari, Edge,
/// Opera, torrent clients). Never moved by automatic rules.
const PARTIAL_EXTS: &[&str] = &[
    "crdownload", "part", "partial", "download", "opdownload", "tmp", "temp", "!ut", "aria2",
];

fn is_partial_download(name: &str) -> bool {
    let lname = name.to_ascii_lowercase();
    PARTIAL_EXTS.iter().any(|e| lname.ends_with(&format!(".{e}")))
}

// ---------------------------------------------------------------------------
// Apply / undo sort
// ---------------------------------------------------------------------------

pub const UNDO_FILE: &str = ".asoka-sort-undo.json";

#[derive(Deserialize, Debug, Clone)]
pub struct MovePlan {
    pub from: String,
    /// Destination sub-folder name (one path component).
    pub topic: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MoveDone {
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Debug, Default)]
pub struct ApplyReport {
    pub done: Vec<MoveDone>,
    pub skipped: Vec<String>,
}

#[derive(Serialize, Debug, Default)]
pub struct UndoReport {
    pub restored: usize,
    /// Entries that could not be restored; kept in the undo log for retry.
    pub remaining: usize,
}

/// A topic must be exactly one normal path component (no "..", "/", "\",
/// drive letters, hidden names). Returns the cleaned name or None.
pub fn safe_topic(topic: &str) -> Option<String> {
    let t: String = topic
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control())
        .collect();
    let t = t.trim().trim_end_matches('.').trim().to_string();
    if t.is_empty() || t.starts_with('.') {
        return None;
    }
    let mut comps = Path::new(&t).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Some(t),
        _ => None,
    }
}

/// `fs::canonicalize` on Windows returns verbatim paths (`\\?\C:\...`). Strip
/// that prefix so recorded paths match what the rest of the app stores.
pub fn plain_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    p.to_path_buf()
}

fn no_parent_dirs(p: &Path) -> bool {
    !p.components().any(|c| matches!(c, Component::ParentDir))
}

fn unique_dest(dest: PathBuf) -> PathBuf {
    if !dest.exists() {
        return dest;
    }
    let parent = dest.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let stem = dest.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = dest.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut i = 2;
    loop {
        let cand = parent.join(format!("{stem} ({i}){ext}"));
        if !cand.exists() {
            return cand;
        }
        i += 1;
    }
}

fn read_undo_log(root: &Path) -> Vec<MoveDone> {
    fs::read_to_string(root.join(UNDO_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_undo_log(root: &Path, moves: &[MoveDone]) -> std::io::Result<()> {
    let p = root.join(UNDO_FILE);
    if moves.is_empty() {
        let _ = fs::remove_file(&p);
        return Ok(());
    }
    let json = serde_json::to_string(moves).map_err(std::io::Error::other)?;
    fs::write(p, json)
}

/// Move each planned file to `<folder>/<topic>/<file name>`. Destination is
/// computed here (never trusted from the UI). Sources must be files inside
/// `folder`. No overwrite (adds " (2)"). The batch is APPENDED to the undo log.
pub fn apply_sort(folder: &str, plan: &[MovePlan]) -> Result<ApplyReport, String> {
    let root = fs::canonicalize(folder).map_err(|e| e.to_string())?;
    let mut rep = ApplyReport::default();
    for m in plan {
        let topic = match safe_topic(&m.topic) {
            Some(t) => t,
            None => {
                rep.skipped.push(m.from.clone());
                continue;
            }
        };
        let src = match fs::canonicalize(&m.from) {
            Ok(p) if p.starts_with(&root) && p.is_file() => p,
            _ => {
                rep.skipped.push(m.from.clone());
                continue;
            }
        };
        let fname = match src.file_name() {
            Some(n) => n.to_owned(),
            None => {
                rep.skipped.push(m.from.clone());
                continue;
            }
        };
        let dir = root.join(&topic);
        if src.parent() == Some(dir.as_path()) {
            continue; // already in place
        }
        if fs::create_dir_all(&dir).is_err() {
            rep.skipped.push(m.from.clone());
            continue;
        }
        let dest = unique_dest(dir.join(fname));
        match fs::rename(&src, &dest) {
            Ok(_) => rep.done.push(MoveDone {
                from: plain_path(&src).to_string_lossy().to_string(),
                to: plain_path(&dest).to_string_lossy().to_string(),
            }),
            Err(_) => rep.skipped.push(m.from.clone()),
        }
    }
    if !rep.done.is_empty() {
        let mut log = read_undo_log(&root);
        log.extend(rep.done.iter().cloned());
        write_undo_log(&root, &log).map_err(|e| format!("Đã di chuyển nhưng không ghi được nhật ký hoàn tác: {e}"))?;
    }
    Ok(rep)
}

/// Undo every logged move in `folder` (newest first). Never overwrites a file
/// that has since appeared at the original path. Failed entries stay in the
/// log. Topic folders left empty are removed (only if truly empty).
pub fn undo_sort(folder: &str) -> Result<UndoReport, String> {
    let root = fs::canonicalize(folder).map_err(|e| e.to_string())?;
    if !root.join(UNDO_FILE).exists() {
        return Err("Không tìm thấy nhật ký hoàn tác".to_string());
    }
    let log = read_undo_log(&root);
    let root_plain = plain_path(&root);
    let mut remaining: Vec<MoveDone> = Vec::new();
    let mut touched_dirs: Vec<PathBuf> = Vec::new();
    let mut restored = 0;
    for m in log.iter().rev() {
        let to = Path::new(&m.to);
        let from = Path::new(&m.from);
        let inside = to.starts_with(&root_plain)
            && from.starts_with(&root_plain)
            && no_parent_dirs(to)
            && no_parent_dirs(from);
        if !inside || !to.exists() || from.exists() {
            if inside && to.exists() {
                remaining.push(m.clone());
            }
            // `to` gone (user moved/deleted it) → nothing to restore, drop it.
            continue;
        }
        if let Some(p) = from.parent() {
            let _ = fs::create_dir_all(p);
        }
        if fs::rename(to, from).is_ok() {
            restored += 1;
            if let Some(p) = to.parent() {
                touched_dirs.push(p.to_path_buf());
            }
        } else {
            remaining.push(m.clone());
        }
    }
    remaining.reverse(); // keep original order for a later retry
    for d in touched_dirs {
        if d != root_plain && d != root {
            let only_junk = fs::read_dir(&d)
                .map(|rd| rd.flatten().all(|e| is_os_junk(&e.file_name().to_string_lossy())))
                .unwrap_or(false);
            if only_junk {
                let _ = fs::remove_dir_all(&d); // contains nothing but .DS_Store etc.
            }
        }
    }
    write_undo_log(&root, &remaining).map_err(|e| e.to_string())?;
    Ok(UndoReport { restored, remaining: remaining.len() })
}

/// Automatic rule (e.g. "keep Downloads sorted by type"): sort the files
/// directly inside `folder` that are at least `min_age_secs` old and are not
/// downloads in progress. Same safety as a manual sort (scope check, no
/// overwrite) and every move goes to the same undo log.
pub fn auto_sort(folder: &str, mode: &str, min_age_secs: i64, now: i64) -> Result<ApplyReport, String> {
    let plan: Vec<MovePlan> = propose_rule_sort(folder, mode)
        .into_iter()
        .filter(|it| !is_partial_download(&it.name))
        .filter(|it| {
            let mt = fs::metadata(&it.path).map(|m| mtime_of(&m)).unwrap_or(now);
            now - mt >= min_age_secs
        })
        .map(|it| MovePlan { from: it.path, topic: it.topic })
        .collect();
    if plan.is_empty() {
        return Ok(ApplyReport::default());
    }
    apply_sort(folder, &plan)
}

pub fn has_undo(folder: &str) -> bool {
    fs::canonicalize(folder).map(|r| r.join(UNDO_FILE).exists()).unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "asoka-cleaner-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(p: &Path, data: &[u8]) {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, data).unwrap();
    }

    #[test]
    fn scan_skips_protected_bundles_and_symlink_loops() {
        let d = tmpdir("scan");
        write(&d.join("a.txt"), b"hello");
        write(&d.join(".DS_Store"), b"x");
        write(&d.join("Photos Library.photoslibrary/originals/img.jpg"), b"img");
        write(&d.join("My.app/Contents/x.bin"), b"bin");
        write(&d.join("sub/b.txt"), b"world");
        fs::create_dir_all(d.join("empty")).unwrap();
        write(&d.join("junkonly/.DS_Store"), b"x");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&d, d.join("sub/loop")).unwrap();
        let r = scan(d.to_str().unwrap(), SCAN_CAP);
        let names: Vec<_> = r.files.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"a.txt") && names.contains(&"b.txt") && names.contains(&".DS_Store"));
        assert!(!names.contains(&"img.jpg") && !names.contains(&"x.bin"));
        assert_eq!(r.skipped_protected, 2);
        assert!(r.empty_dirs.iter().any(|p| p.ends_with("empty")));
        assert!(r.empty_dirs.iter().any(|p| p.ends_with("junkonly")));
        assert!(!r.truncated);
        let capped = scan(d.to_str().unwrap(), 1);
        assert!(capped.truncated);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn duplicates_are_exact_not_partial() {
        let d = tmpdir("dupes");
        // Same size, same first/last 64KB, different middle → NOT duplicates.
        let mut a = vec![7u8; 400_000];
        let mut b = a.clone();
        b[200_000] = 9;
        write(&d.join("a.bin"), &a);
        write(&d.join("b.bin"), &b);
        // True duplicates, the copy-named one should not be the keeper.
        a[1] = 3;
        write(&d.join("orig.bin"), &a);
        write(&d.join("orig copy.bin"), &a);
        write(&d.join("orig (1).bin"), &a);
        write(&d.join("empty1"), b"");
        write(&d.join("empty2"), b"");
        let files = scan(d.to_str().unwrap(), SCAN_CAP).files;
        let rep = find_duplicates(files);
        assert_eq!(rep.groups.len(), 1, "{:?}", rep.groups);
        let g = &rep.groups[0];
        assert_eq!(g.files.len(), 3);
        assert_eq!(g.files[0].name, "orig.bin");
        fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn hard_links_are_not_duplicates() {
        let d = tmpdir("hl");
        write(&d.join("x.bin"), &[1u8; 5000]);
        fs::hard_link(d.join("x.bin"), d.join("y.bin")).unwrap();
        let rep = find_duplicates(scan(d.to_str().unwrap(), SCAN_CAP).files);
        assert!(rep.groups.is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn verbatim_prefix_is_stripped() {
        assert_eq!(plain_path(Path::new(r"\\?\C:\Users\a")), PathBuf::from(r"C:\Users\a"));
        assert_eq!(plain_path(Path::new(r"\\?\UNC\srv\share\x")), PathBuf::from(r"\\srv\share\x"));
        assert_eq!(plain_path(Path::new("/Users/a")), PathBuf::from("/Users/a"));
    }

    #[test]
    fn auto_sort_skips_partial_and_recent_files() {
        let d = tmpdir("auto");
        write(&d.join("old.pdf"), b"1");
        write(&d.join("video.mp4.crdownload"), b"2");
        write(&d.join("new.jpg"), b"3");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        // Pretend "now" is 1h later, except new.jpg which we touch "now+1h".
        let later = now + 3600;
        let f = fs::File::options().write(true).open(d.join("new.jpg")).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(later as u64)).unwrap();
        let rep = auto_sort(d.to_str().unwrap(), "type", 600, later).unwrap();
        assert_eq!(rep.done.len(), 1);
        assert!(d.join("Tai lieu/old.pdf").exists());
        assert!(d.join("video.mp4.crdownload").exists());
        assert!(d.join("new.jpg").exists());
        assert!(is_partial_download("A.PART") && !is_partial_download("report.pdf"));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn topic_must_be_single_component() {
        assert_eq!(safe_topic("Ho so visa"), Some("Ho so visa".into()));
        assert_eq!(safe_topic("../etc"), None); // would start with "." after cleaning
        assert_eq!(safe_topic(".."), None);
        assert_eq!(safe_topic("a/b"), Some("ab".into()));
        assert_eq!(safe_topic("   "), None);
        assert_eq!(safe_topic(".hidden"), None);
    }

    #[test]
    fn rule_sort_type_and_date() {
        let d = tmpdir("rule");
        write(&d.join("r.pdf"), b"1");
        write(&d.join("p.JPG"), b"2");
        write(&d.join("z.unknownext"), b"3");
        write(&d.join(".DS_Store"), b"4");
        write(&d.join("sub/inner.pdf"), b"5");
        let items = propose_rule_sort(d.to_str().unwrap(), "type");
        let map: HashMap<_, _> = items.iter().map(|i| (i.name.as_str(), i.topic.as_str())).collect();
        assert_eq!(map.len(), 3);
        assert_eq!(map["r.pdf"], "Tai lieu");
        assert_eq!(map["p.JPG"], "Hinh anh");
        assert_eq!(map["z.unknownext"], "Khac");
        assert_eq!(year_month(0), "1970-01");
        assert_eq!(year_month(1_709_251_200), "2024-03"); // 2024-03-01
        assert_eq!(year_month(951_782_400), "2000-02"); // 2000-02-29
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn apply_appends_undo_and_undo_restores_everything() {
        let d = tmpdir("apply");
        write(&d.join("a.pdf"), b"a");
        write(&d.join("b.jpg"), b"b");
        write(&d.join("Tai lieu/a.pdf"), b"existing"); // collision
        let outside = tmpdir("outside");
        write(&outside.join("o.pdf"), b"o");
        let f = |n: &str| d.join(n).to_string_lossy().to_string();

        let r1 = apply_sort(d.to_str().unwrap(), &[
            MovePlan { from: f("a.pdf"), topic: "Tai lieu".into() },
            MovePlan { from: outside.join("o.pdf").to_string_lossy().to_string(), topic: "X".into() },
            MovePlan { from: f("b.jpg"), topic: "../escape".into() },
        ]).unwrap();
        assert_eq!(r1.done.len(), 1); // only a.pdf
        assert_eq!(r1.skipped.len(), 2); // outside file + unsafe topic refused
        assert!(d.join("b.jpg").exists());
        assert!(d.join("Tai lieu/a (2).pdf").exists());
        assert!(d.join("Tai lieu/a.pdf").exists());
        assert!(outside.join("o.pdf").exists());
        assert!(!d.parent().unwrap().join("escape").exists());

        // Second batch: undo log must accumulate, not be overwritten.
        write(&d.join("c.txt"), b"c");
        apply_sort(d.to_str().unwrap(), &[MovePlan { from: f("c.txt"), topic: "Tai lieu".into() }]).unwrap();
        apply_sort(d.to_str().unwrap(), &[MovePlan { from: f("b.jpg"), topic: "Hinh anh".into() }]).unwrap();
        assert_eq!(read_undo_log(&fs::canonicalize(&d).unwrap()).len(), 3);

        let u = undo_sort(d.to_str().unwrap()).unwrap();
        assert_eq!(u.restored, 3);
        assert_eq!(u.remaining, 0);
        assert!(d.join("a.pdf").exists() && d.join("b.jpg").exists() && d.join("c.txt").exists());
        assert!(d.join("Tai lieu/a.pdf").exists()); // pre-existing file untouched
        assert!(!d.join("Hinh anh").exists()); // emptied topic folder removed
        assert!(!has_undo(d.to_str().unwrap()));
        fs::remove_dir_all(&d).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn undo_never_overwrites_new_file_at_origin() {
        let d = tmpdir("undo-safe");
        write(&d.join("a.txt"), b"old");
        let from = d.join("a.txt").to_string_lossy().to_string();
        apply_sort(d.to_str().unwrap(), &[MovePlan { from, topic: "T".into() }]).unwrap();
        write(&d.join("a.txt"), b"new file by user");
        let u = undo_sort(d.to_str().unwrap()).unwrap();
        assert_eq!(u.restored, 0);
        assert_eq!(u.remaining, 1);
        assert_eq!(fs::read(d.join("a.txt")).unwrap(), b"new file by user");
        assert!(has_undo(d.to_str().unwrap()));
        fs::remove_dir_all(&d).unwrap();
    }
}
