//! Similar-image finder (B4) — perceptual hashing, no AI, no network.
//!
//! Exact duplicates are handled byte-for-byte in cleaner.rs. This module finds
//! photos that LOOK the same but are different files: re-saved/re-compressed
//! copies, resized versions, screenshots of the same thing, burst shots.
//!
//! Method: dHash (difference hash). Downscale to 9×8 grayscale, compare each
//! pixel with its right neighbour → 64 bits. Two images whose hashes differ in
//! ≤ `threshold` bits are "similar". Robust to resize/re-encode/small edits,
//! cheap to compare (one XOR + popcount).
//!
//! Safety/perf:
//! - Decoding runs on a few worker threads, each image inside catch_unwind
//!   (malformed files must never crash the app) and with memory limits.
//! - Results are cached by (path, size, mtime) so a re-scan is near-instant;
//!   the cache can be persisted by the caller (JSON).
//! - Grouping is leader-based (each image joins the best existing group whose
//!   leader is within threshold) to avoid "chaining" A~B~C into one huge group.
//! - Nothing is ever pre-selected for deletion: similar ≠ identical.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::cleaner::FileMeta;

/// Formats we can decode (HEIC/RAW need native codecs — not supported yet).
pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff"];
/// Skip absurdly large files (panoramas, scans) — decoding them costs seconds.
const MAX_IMAGE_BYTES: u64 = 60 * 1024 * 1024;
/// Upper bound on images hashed in one pass.
pub const MAX_IMAGES: usize = 10_000;
/// Default similarity threshold in bits (out of 64). ≤5 ≈ "same photo".
pub const DEFAULT_THRESHOLD: u32 = 5;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HashEntry {
    pub size: u64,
    pub mtime: i64,
    pub hash: u64,
    pub width: u32,
    pub height: u32,
}

/// path → hash entry (valid only while size+mtime match).
pub type HashCache = HashMap<String, HashEntry>;

#[derive(Serialize, Debug, Clone)]
pub struct SimilarImage {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub width: u32,
    pub height: u32,
    /// Hamming distance to the group's best image (0 for the best image itself).
    pub distance: u32,
}

#[derive(Serialize, Debug, Clone)]
pub struct SimilarGroup {
    /// files[0] = best quality (most pixels, then biggest file) — suggested keeper.
    pub files: Vec<SimilarImage>,
}

#[derive(Serialize, Debug, Default)]
pub struct SimilarReport {
    pub groups: Vec<SimilarGroup>,
    /// Images considered (supported format, within size limit).
    pub scanned: usize,
    /// Images that could not be decoded (corrupt, unsupported variant…).
    pub failed: usize,
    /// True when more than MAX_IMAGES images were found (only the biggest were hashed).
    pub truncated: bool,
}

pub fn is_image(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// dHash of an already-decoded image. Also returns its dimensions.
pub fn dhash_image(img: &image::DynamicImage) -> u64 {
    use image::imageops::FilterType;
    // Cheap pre-shrink first (fast sampling), then an accurate 9×8 resize.
    let small = if img.width() > 64 || img.height() > 64 { img.thumbnail(64, 64) } else { img.clone() };
    let g = small.grayscale().resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut bits: u64 = 0;
    for y in 0..8 {
        for x in 0..8 {
            let l = g.get_pixel(x, y)[0];
            let r = g.get_pixel(x + 1, y)[0];
            bits = (bits << 1) | (l > r) as u64;
        }
    }
    bits
}

/// Decode a file and hash it. None on any failure (including decoder panics).
pub fn hash_file(path: &str) -> Option<(u64, u32, u32)> {
    let path = path.to_string();
    std::panic::catch_unwind(move || {
        let mut reader = image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(512 * 1024 * 1024);
        limits.max_image_width = Some(20_000);
        limits.max_image_height = Some(20_000);
        reader.limits(limits);
        let img = reader.decode().ok()?;
        Some((dhash_image(&img), img.width(), img.height()))
    })
    .ok()
    .flatten()
}

#[inline]
pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Hash all images among `files` (using/updating `cache`) and group similar ones.
/// `on_progress(done, total)` is called from worker threads.
pub fn find_similar(
    files: &[FileMeta],
    threshold: u32,
    cache: &mut HashCache,
    on_progress: &(dyn Fn(usize, usize) + Sync),
) -> SimilarReport {
    let mut imgs: Vec<&FileMeta> = files
        .iter()
        .filter(|f| f.size > 0 && f.size <= MAX_IMAGE_BYTES && is_image(&f.name))
        .collect();
    let truncated = imgs.len() > MAX_IMAGES;
    if truncated {
        // Keep the biggest ones: that's where the reclaimable space is.
        imgs.sort_by(|a, b| b.size.cmp(&a.size));
        imgs.truncate(MAX_IMAGES);
    }
    let total = imgs.len();

    // Split into cached vs. to-hash.
    let mut entries: Vec<Option<HashEntry>> = imgs
        .iter()
        .map(|f| cache.get(&f.path).filter(|e| e.size == f.size && e.mtime == f.mtime).cloned())
        .collect();
    let todo: Vec<usize> = (0..total).filter(|&i| entries[i].is_none()).collect();
    let done = AtomicUsize::new(total - todo.len());
    on_progress(done.load(Ordering::Relaxed), total);

    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Option<HashEntry>)>> = Mutex::new(Vec::with_capacity(todo.len()));
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= todo.len() {
                    break;
                }
                let i = todo[k];
                let f = imgs[i];
                let e = hash_file(&f.path).map(|(hash, width, height)| HashEntry {
                    size: f.size,
                    mtime: f.mtime,
                    hash,
                    width,
                    height,
                });
                results.lock().unwrap().push((i, e));
                let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                if d % 16 == 0 || d == total {
                    on_progress(d, total);
                }
            });
        }
    });
    let mut failed = 0;
    for (i, e) in results.into_inner().unwrap() {
        match &e {
            Some(entry) => {
                cache.insert(imgs[i].path.clone(), entry.clone());
            }
            None => failed += 1,
        }
        entries[i] = e;
    }

    // Best quality first so each group's leader is its best image.
    let mut hashed: Vec<(&FileMeta, HashEntry)> = imgs
        .iter()
        .zip(entries)
        .filter_map(|(f, e)| e.map(|e| (*f, e)))
        .collect();
    hashed.sort_by(|(fa, a), (fb, b)| {
        let pa = a.width as u64 * a.height as u64;
        let pb = b.width as u64 * b.height as u64;
        pb.cmp(&pa).then(fb.size.cmp(&fa.size)).then(fa.path.cmp(&fb.path))
    });

    let groups = group_hashes(&hashed.iter().map(|(_, e)| e.hash).collect::<Vec<_>>(), threshold);
    let mut out: Vec<SimilarGroup> = groups
        .into_iter()
        .filter(|g| g.len() > 1)
        .map(|g| {
            let leader = hashed[g[0]].1.hash;
            SimilarGroup {
                files: g
                    .into_iter()
                    .map(|i| {
                        let (f, e) = &hashed[i];
                        SimilarImage {
                            path: f.path.clone(),
                            name: f.name.clone(),
                            size: f.size,
                            mtime: f.mtime,
                            width: e.width,
                            height: e.height,
                            distance: hamming(leader, e.hash),
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    // Most reclaimable space first.
    out.sort_by(|a, b| {
        let ra: u64 = a.files[1..].iter().map(|f| f.size).sum();
        let rb: u64 = b.files[1..].iter().map(|f| f.size).sum();
        rb.cmp(&ra)
    });
    SimilarReport { groups: out, scanned: total, failed, truncated }
}

/// Leader-based grouping over hashes already sorted best-first. Each hash joins
/// the group whose LEADER is closest (within threshold); otherwise it starts a
/// new group. Returns index lists, leader first.
pub fn group_hashes(hashes: &[u64], threshold: u32) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, &h) in hashes.iter().enumerate() {
        let mut best: Option<(usize, u32)> = None;
        for (gi, g) in groups.iter().enumerate() {
            let d = hamming(hashes[g[0]], h);
            if d <= threshold && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((gi, d));
            }
        }
        match best {
            Some((gi, _)) => groups[gi].push(i),
            None => groups.push(vec![i]),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageBuffer, Rgb};
    use std::path::PathBuf;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "asoka-similar-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A "photo": smooth gradient with a bright blob at (cx, cy).
    fn scene(w: u32, h: u32, cx: f32, cy: f32, flip: bool) -> DynamicImage {
        let img = ImageBuffer::from_fn(w, h, |x, y| {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let blob = (-((fx - cx).powi(2) + (fy - cy).powi(2)) * 30.0).exp();
            let base = if flip { 1.0 - fx } else { fx };
            let v = ((base * 0.6 + fy * 0.2 + blob * 0.8).min(1.0) * 255.0) as u8;
            Rgb([v, (v as f32 * 0.8) as u8, 255 - v])
        });
        DynamicImage::ImageRgb8(img)
    }

    fn meta(p: &PathBuf) -> FileMeta {
        let md = std::fs::metadata(p).unwrap();
        FileMeta {
            path: p.to_string_lossy().to_string(),
            name: p.file_name().unwrap().to_string_lossy().to_string(),
            size: md.len(),
            mtime: md
                .modified()
                .unwrap()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64,
        }
    }

    #[test]
    fn resized_and_reencoded_copies_are_similar_different_scene_is_not() {
        let d = tmpdir("groups");
        let a = scene(1200, 800, 0.3, 0.4, false);
        a.save(d.join("original.png")).unwrap();
        a.resize(600, 400, image::imageops::FilterType::Lanczos3).save(d.join("small.jpg")).unwrap();
        a.to_rgb8().save_with_format(d.join("recompressed.jpg"), image::ImageFormat::Jpeg).unwrap();
        scene(1200, 800, 0.75, 0.7, true).save(d.join("other.png")).unwrap();
        std::fs::write(d.join("broken.jpg"), b"not really a jpeg").unwrap();
        std::fs::write(d.join("notes.txt"), b"hello").unwrap();

        let files: Vec<FileMeta> = std::fs::read_dir(&d).unwrap().flatten().map(|e| meta(&e.path())).collect();
        let mut cache = HashCache::new();
        let calls = AtomicUsize::new(0);
        let rep = find_similar(&files, DEFAULT_THRESHOLD, &mut cache, &|_, _| {
            calls.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(rep.scanned, 5); // 4 images + broken.jpg; notes.txt ignored
        assert_eq!(rep.failed, 1);
        assert_eq!(rep.groups.len(), 1, "{:#?}", rep.groups);
        let names: Vec<&str> = rep.groups[0].files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names.len(), 3);
        assert!(!names.contains(&"other.png"));
        // Best quality (largest resolution, then biggest file) leads.
        assert_eq!(rep.groups[0].files[0].width, 1200);
        assert_eq!(rep.groups[0].files[0].distance, 0);
        assert!(calls.load(Ordering::Relaxed) >= 1);

        // Second pass is served from cache (same result, nothing re-decoded).
        assert_eq!(cache.len(), 4);
        let rep2 = find_similar(&files, DEFAULT_THRESHOLD, &mut cache, &|_, _| {});
        assert_eq!(rep2.groups.len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn grouping_does_not_chain() {
        // 0 and 2 are 8 bits apart; 1 sits in the middle (4 from each).
        let h0 = 0u64;
        let h1 = 0b1111u64;
        let h2 = 0b1111_1111u64;
        let g = group_hashes(&[h0, h1, h2], 5);
        assert_eq!(g, vec![vec![0, 1], vec![2]]);
    }

    #[test]
    fn hamming_and_ext() {
        assert_eq!(hamming(0, u64::MAX), 64);
        assert!(is_image("A.JPG") && is_image("x.webp") && !is_image("x.heic") && !is_image("x"));
    }
}
