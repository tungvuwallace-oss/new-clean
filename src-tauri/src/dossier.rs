//! Paperwork tools (roadmap wave 1) — all offline, pure Rust, Lite and Full.
//!
//! - **Watermark copies** of ID documents: diagonal, repeated, semi-transparent
//!   text ("Chỉ dùng để nộp hồ sơ tại …") over images and PDF pages. Text is
//!   rendered with a bundled font (DejaVu Sans Bold, full Vietnamese), so PDF
//!   pages get it as a transparent image overlay — no font embedding needed.
//! - **Document clean-up** for phone photos of paper: crop the table/background
//!   away, stretch contrast, optional greyscale.
//! - **Compress to a target size** ("under 2 MB"): re-encode the images inside a
//!   PDF step by step (smaller/lower quality) until the file fits; Ghostscript
//!   is tried last when installed.
//! - **Dossier builder**: images (cleaned up) + PDFs → one PDF → optional
//!   watermark → optional target size.
//!
//! Same rules as tools.rs: inputs are never modified, outputs are new uniquely
//! named files written via a temp name.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{DynamicImage, GrayImage, Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::tools::{
    commit, decode_oriented, encode_jpeg, ext_lower, file_len, image_pages_doc, is_image, load_pdf, merge_docs,
    parent_of, stem_of, temp_for, to_rgb_on_white, unique_path, PageJpeg, Progress, Skipped, ToolResult,
};

static FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf");

// ---------------------------------------------------------------------------
// Watermark rendering
// ---------------------------------------------------------------------------

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct WatermarkOptions {
    pub text: String,
    /// 0.05–0.6
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    /// "gray" | "red" | "blue"
    #[serde(default = "default_color")]
    pub color: String,
}
fn default_opacity() -> f32 {
    0.28
}
fn default_color() -> String {
    "gray".into()
}

fn wm_rgb(color: &str) -> [u8; 3] {
    match color {
        "red" => [200, 30, 30],
        "blue" => [30, 70, 200],
        _ => [70, 70, 70],
    }
}

/// One line of text as an alpha mask (white = ink).
fn render_line(text: &str, px: f32) -> GrayImage {
    let font = FontRef::try_from_slice(FONT_BYTES).expect("bundled font");
    let scale = PxScale::from(px);
    let sf = font.as_scaled(scale);
    let mut caret = 0.0f32;
    let mut glyphs = Vec::new();
    let mut prev = None;
    for c in text.chars() {
        let id = sf.glyph_id(c);
        if let Some(p) = prev {
            caret += sf.kern(p, id);
        }
        glyphs.push(id.with_scale_and_position(scale, ab_glyph::point(caret, sf.ascent())));
        caret += sf.h_advance(id);
        prev = Some(id);
    }
    let w = caret.ceil().max(1.0) as u32 + 2;
    let h = (sf.ascent() - sf.descent()).ceil().max(1.0) as u32 + 2;
    let mut img = GrayImage::new(w, h);
    for g in glyphs {
        if let Some(og) = font.outline_glyph(g) {
            let b = og.px_bounds();
            og.draw(|x, y, c| {
                let px = b.min.x as i32 + x as i32;
                let py = b.min.y as i32 + y as i32;
                if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                    let v = (c * 255.0).round() as u8;
                    let cur = img.get_pixel(px as u32, py as u32)[0];
                    img.put_pixel(px as u32, py as u32, image::Luma([cur.max(v)]));
                }
            });
        }
    }
    img
}

/// Rotate a mask by `deg` (counter-clockwise) into a new, larger canvas (bilinear).
fn rotate_mask(src: &GrayImage, deg: f32) -> GrayImage {
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let (s, c) = deg.to_radians().sin_cos();
    let w = (sw * c.abs() + sh * s.abs()).ceil() as u32;
    let h = (sw * s.abs() + sh * c.abs()).ceil() as u32;
    let mut out = GrayImage::new(w, h);
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (scx, scy) = (sw / 2.0, sh / 2.0);
    for y in 0..h {
        for x in 0..w {
            // inverse rotation (screen y points down → flip sign of angle)
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let sx = dx * c - dy * s + scx - 0.5;
            let sy = dx * s + dy * c + scy - 0.5;
            if sx < -1.0 || sy < -1.0 || sx > sw || sy > sh {
                continue;
            }
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let get = |xx: f32, yy: f32| -> f32 {
                if xx < 0.0 || yy < 0.0 || xx >= sw || yy >= sh {
                    0.0
                } else {
                    src.get_pixel(xx as u32, yy as u32)[0] as f32
                }
            };
            let v = get(x0, y0) * (1.0 - fx) * (1.0 - fy)
                + get(x0 + 1.0, y0) * fx * (1.0 - fy)
                + get(x0, y0 + 1.0) * (1.0 - fx) * fy
                + get(x0 + 1.0, y0 + 1.0) * fx * fy;
            out.put_pixel(x, y, image::Luma([v.round().clamp(0.0, 255.0) as u8]));
        }
    }
    out
}

/// Full-size alpha mask (0–255) of the repeated diagonal text for a W×H canvas.
pub fn watermark_mask(w: u32, h: u32, text: &str) -> GrayImage {
    let text = text.trim();
    let mut out = GrayImage::new(w, h);
    if text.is_empty() || w == 0 || h == 0 {
        return out;
    }
    let px = (w.min(h) as f32 / 16.0).clamp(14.0, 160.0);
    let stamp = rotate_mask(&render_line(text, px), 30.0);
    let (tw, th) = (stamp.width() as i64, stamp.height() as i64);
    // Parallel diagonal lines of text, close enough that no part of the
    // document can be cropped out clean, with gaps so it stays readable.
    let step_x = tw + (px * 1.5) as i64;
    let step_y = (px * 3.6) as i64;
    let mut row = 0i64;
    let mut y0 = -th / 2;
    while y0 < h as i64 {
        let mut x0 = -tw / 2 + if row % 2 == 1 { step_x / 2 } else { 0 };
        while x0 < w as i64 {
            for sy in 0..th {
                let ty = y0 + sy;
                if ty < 0 || ty >= h as i64 {
                    continue;
                }
                for sx in 0..tw {
                    let tx = x0 + sx;
                    if tx < 0 || tx >= w as i64 {
                        continue;
                    }
                    let v = stamp.get_pixel(sx as u32, sy as u32)[0];
                    if v > 0 {
                        let p = out.get_pixel_mut(tx as u32, ty as u32);
                        p[0] = p[0].max(v);
                    }
                }
            }
            x0 += step_x;
        }
        y0 += step_y;
        row += 1;
    }
    out
}

/// Blend the watermark into an RGB image in place.
pub fn apply_watermark(img: &mut RgbImage, opt: &WatermarkOptions) {
    let mask = watermark_mask(img.width(), img.height(), &opt.text);
    let col = wm_rgb(&opt.color);
    let op = opt.opacity.clamp(0.05, 0.6);
    for (p, m) in img.pixels_mut().zip(mask.pixels()) {
        let a = m[0] as f32 / 255.0 * op;
        if a <= 0.0 {
            continue;
        }
        for c in 0..3 {
            p[c] = (p[c] as f32 * (1.0 - a) + col[c] as f32 * a).round() as u8;
        }
    }
}

// ---------------------------------------------------------------------------
// Watermark: images and PDFs
// ---------------------------------------------------------------------------

/// Watermark each image / PDF into "<name> (dong dau).<ext>" next to it.
pub fn watermark_files(inputs: &[PathBuf], opt: &WatermarkOptions, on_progress: Progress) -> Result<ToolResult, String> {
    if opt.text.trim().is_empty() {
        return Err("Chưa nhập nội dung đóng dấu".into());
    }
    let mut res = ToolResult::default();
    let total = inputs.len();
    for (i, input) in inputs.iter().enumerate() {
        on_progress(i, total);
        let r = if ext_lower(input) == "pdf" {
            watermark_pdf_file(input, opt)
        } else if is_image(input) {
            watermark_image_file(input, opt)
        } else {
            Err("Không phải ảnh hay PDF".into())
        };
        match r {
            Ok(out) => {
                res.bytes_in += file_len(input);
                res.bytes_out += file_len(&out);
                res.count += 1;
                res.outputs.push(out.to_string_lossy().to_string());
            }
            Err(e) => res.skipped.push(Skipped { path: input.to_string_lossy().to_string(), reason: e }),
        }
    }
    on_progress(total, total);
    Ok(res)
}

fn watermark_image_file(input: &Path, opt: &WatermarkOptions) -> Result<PathBuf, String> {
    let img = decode_oriented(input)?;
    let mut rgb = to_rgb_on_white(&img);
    apply_watermark(&mut rgb, opt);
    let png = ext_lower(input) == "png";
    let bytes = if png {
        let mut buf = Vec::new();
        DynamicImage::ImageRgb8(rgb)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        buf
    } else {
        encode_jpeg(&rgb, 92)?
    };
    let wanted = unique_path(&parent_of(input), &format!("{} (dong dau)", stem_of(input)), if png { "png" } else { "jpg" });
    write_new(&wanted, &bytes)
}

fn write_new(wanted: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let tmp = temp_for(wanted);
    let r = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = r {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    commit(&tmp, wanted).map_err(|e| e.to_string())
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

fn media_box(doc: &lopdf::Document, page: lopdf::ObjectId) -> (f32, f32, f32, f32) {
    let num = |o: &lopdf::Object| o.as_float().ok().or_else(|| o.as_i64().ok().map(|v| v as f32)).unwrap_or(0.0);
    doc.get_dictionary(page)
        .ok()
        .and_then(|d| d.get(b"MediaBox").ok())
        .and_then(|o| match o {
            lopdf::Object::Reference(r) => doc.get_object(*r).ok(),
            other => Some(other),
        })
        .and_then(|o| o.as_array().ok())
        .filter(|a| a.len() == 4)
        .map(|a| (num(&a[0]), num(&a[1]), num(&a[2]), num(&a[3])))
        .unwrap_or((0.0, 0.0, 595.0, 842.0))
}

/// Add the watermark to every page of a loaded document.
pub fn watermark_doc(doc: &mut lopdf::Document, opt: &WatermarkOptions) -> Result<(), String> {
    use lopdf::{dictionary, Object, Stream};
    crate::tools::flatten_inherited(doc);
    let col = wm_rgb(&opt.color);
    let op = opt.opacity.clamp(0.05, 0.6);
    let mut cache: std::collections::HashMap<(i64, i64), lopdf::ObjectId> = std::collections::HashMap::new();
    let pages: Vec<lopdf::ObjectId> = doc.get_pages().into_values().collect();
    for pid in pages {
        let (x0, y0, x1, y1) = media_box(doc, pid);
        let (pw, ph) = ((x1 - x0).abs().max(1.0), (y1 - y0).abs().max(1.0));
        let key = (pw.round() as i64, ph.round() as i64);
        let xobj = match cache.get(&key) {
            Some(id) => *id,
            None => {
                // ~2 px per point, capped so a poster-size page stays light.
                let scale = (1800.0 / pw.max(ph)).min(2.0);
                let (w, h) = ((pw * scale).round().max(1.0) as u32, (ph * scale).round().max(1.0) as u32);
                let mask = watermark_mask(w, h, &opt.text);
                let alpha: Vec<u8> = mask.pixels().map(|p| (p[0] as f32 * op).round() as u8).collect();
                let color: Vec<u8> = std::iter::repeat(col).take((w * h) as usize).flatten().collect();
                let mut smask = Stream::new(
                    dictionary! {"Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
                        "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8, "Filter" => "FlateDecode"},
                    zlib(&alpha),
                );
                smask.allows_compression = false;
                let smask_id = doc.add_object(smask);
                let mut img = Stream::new(
                    dictionary! {"Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
                        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "FlateDecode", "SMask" => smask_id},
                    zlib(&color),
                );
                img.allows_compression = false;
                let id = doc.add_object(img);
                cache.insert(key, id);
                id
            }
        };
        // Resources: resolve (inline or referenced), copy, add our XObject.
        let mut res = match doc.get_dictionary(pid).ok().and_then(|d| d.get(b"Resources").ok()).cloned() {
            Some(Object::Reference(r)) => doc.get_dictionary(r).cloned().unwrap_or_default(),
            Some(Object::Dictionary(d)) => d,
            _ => lopdf::Dictionary::new(),
        };
        let mut xobjs = match res.get(b"XObject").ok().cloned() {
            Some(Object::Reference(r)) => doc.get_dictionary(r).cloned().unwrap_or_default(),
            Some(Object::Dictionary(d)) => d,
            _ => lopdf::Dictionary::new(),
        };
        xobjs.set("BzWm", Object::Reference(xobj));
        res.set("XObject", Object::Dictionary(xobjs));
        // Contents: wrap the original in q…Q so its graphics state can't leak.
        let old: Vec<Object> = match doc.get_dictionary(pid).ok().and_then(|d| d.get(b"Contents").ok()).cloned() {
            Some(Object::Array(a)) => a,
            Some(o @ Object::Reference(_)) => vec![o],
            _ => vec![],
        };
        let pre = doc.add_object(Stream::new(dictionary! {}, b"q\n".to_vec()));
        let draw = format!("\nQ\nq {pw:.2} 0 0 {ph:.2} {x0:.2} {y0:.2} cm /BzWm Do Q\n", x0 = x0.min(x1), y0 = y0.min(y1));
        let post = doc.add_object(Stream::new(dictionary! {}, draw.into_bytes()));
        let mut contents = vec![Object::Reference(pre)];
        contents.extend(old);
        contents.push(Object::Reference(post));
        let page = doc.get_dictionary_mut(pid).map_err(|e| e.to_string())?;
        page.set("Resources", Object::Dictionary(res));
        page.set("Contents", Object::Array(contents));
    }
    Ok(())
}

fn watermark_pdf_file(input: &Path, opt: &WatermarkOptions) -> Result<PathBuf, String> {
    let mut doc = load_pdf(input)?;
    watermark_doc(&mut doc, opt)?;
    crate::tools::save_pdf(&mut doc, &parent_of(input), &format!("{} (dong dau)", stem_of(input)))
}

// ---------------------------------------------------------------------------
// Document clean-up (phone photo of paper)
// ---------------------------------------------------------------------------

fn otsu(hist: &[u64; 256], total: u64) -> u8 {
    let sum: f64 = (0..256).map(|i| i as f64 * hist[i] as f64).sum();
    let (mut sum_b, mut w_b, mut best, mut thr) = (0.0f64, 0u64, 0.0f64, 127u8);
    for t in 0..256 {
        w_b += hist[t];
        if w_b == 0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0 {
            break;
        }
        sum_b += t as f64 * hist[t] as f64;
        let m_b = sum_b / w_b as f64;
        let m_f = (sum - sum_b) / w_f as f64;
        let between = w_b as f64 * w_f as f64 * (m_b - m_f).powi(2);
        if between > best {
            best = between;
            thr = t as u8;
        }
    }
    thr
}

/// Crop to the bright paper area (when it clearly stands out from a darker
/// background), then stretch contrast. Conservative: when unsure, no crop.
pub fn enhance_document(img: &DynamicImage, grayscale: bool) -> RgbImage {
    let mut rgb = to_rgb_on_white(img);
    let (w, h) = rgb.dimensions();
    // --- crop on a small copy ---
    let small = image::imageops::thumbnail(&DynamicImage::ImageRgb8(rgb.clone()).to_luma8(), 400, 400);
    let (sw, sh) = small.dimensions();
    let mut hist = [0u64; 256];
    for p in small.pixels() {
        hist[p[0] as usize] += 1;
    }
    let thr = otsu(&hist, (sw * sh) as u64);
    let bright = |x: u32, y: u32| small.get_pixel(x, y)[0] > thr;
    let rows: Vec<bool> = (0..sh).map(|y| (0..sw).filter(|&x| bright(x, y)).count() as f32 > sw as f32 * 0.45).collect();
    let cols: Vec<bool> = (0..sw).map(|x| (0..sh).filter(|&y| bright(x, y)).count() as f32 > sh as f32 * 0.45).collect();
    let span = |v: &[bool]| -> Option<(u32, u32)> {
        let a = v.iter().position(|b| *b)? as u32;
        let b = v.iter().rposition(|b| *b)? as u32;
        Some((a, b))
    };
    if let (Some((r0, r1)), Some((c0, c1))) = (span(&rows), span(&cols)) {
        let area = ((r1 - r0 + 1) * (c1 - c0 + 1)) as f32 / (sw * sh) as f32;
        // Paper must be most of the photo but leave a visible border to remove.
        if (0.35..0.97).contains(&area) {
            let fx = w as f32 / sw as f32;
            let fy = h as f32 / sh as f32;
            // Inset by ~1% so no sliver of the table survives at the edge.
            let ix = ((c1 - c0 + 1) as f32 * fx * 0.01).ceil();
            let iy = ((r1 - r0 + 1) as f32 * fy * 0.01).ceil();
            let x = (c0 as f32 * fx + ix) as u32;
            let y = (r0 as f32 * fy + iy) as u32;
            let cw = (((c1 + 1) as f32 * fx - ix) as u32).min(w).saturating_sub(x).max(1);
            let ch = (((r1 + 1) as f32 * fy - iy) as u32).min(h).saturating_sub(y).max(1);
            rgb = image::imageops::crop_imm(&rgb, x, y, cw, ch).to_image();
        }
    }
    // --- auto levels per channel (1st–99th percentile): stretches contrast
    // AND neutralises the yellow/blue cast of indoor light, so paper is white.
    let mut hists = [[0u64; 256]; 3];
    for p in rgb.pixels() {
        for c in 0..3 {
            hists[c][p[c] as usize] += 1;
        }
    }
    let n = (rgb.width() as u64 * rgb.height() as u64).max(1);
    let pct = |h: &[u64; 256], q: f64| -> f32 {
        let target = (n as f64 * q) as u64;
        let mut acc = 0;
        for (i, c) in h.iter().enumerate() {
            acc += c;
            if acc >= target {
                return i as f32;
            }
        }
        255.0
    };
    let levels: Vec<(f32, f32)> = hists.iter().map(|h| (pct(h, 0.01), pct(h, 0.99))).collect();
    if levels.iter().all(|(lo, hi)| hi - lo > 20.0) {
        for p in rgb.pixels_mut() {
            for c in 0..3 {
                let (lo, hi) = levels[c];
                p[c] = ((p[c] as f32 - lo) * 255.0 / (hi - lo)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    if grayscale {
        for p in rgb.pixels_mut() {
            let l = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).round() as u8;
            *p = Rgb([l, l, l]);
        }
    }
    rgb
}

// ---------------------------------------------------------------------------
// Compress to a target size
// ---------------------------------------------------------------------------

/// (longest side px, JPEG quality) — tried in order until the file fits.
const LADDER: &[(u32, u8)] = &[(2400, 85), (2000, 78), (1700, 70), (1400, 62), (1200, 55), (1000, 48), (850, 42), (700, 36)];

/// Re-encode the raster images inside a PDF: downscale to `max_side`, JPEG at
/// `quality`. Only plain 8-bit RGB/Gray images (JPEG or Flate) are touched, and
/// only when the result is smaller. Returns how many were replaced.
pub fn recompress_pdf_images(doc: &mut lopdf::Document, max_side: u32, quality: u8) -> usize {
    use lopdf::Object;
    let ids: Vec<lopdf::ObjectId> = doc.objects.keys().cloned().collect();
    let mut changed = 0;
    for id in ids {
        let stream = match doc.objects.get(&id) {
            Some(Object::Stream(s)) => s.clone(),
            _ => continue,
        };
        let d = &stream.dict;
        if d.get(b"Subtype").ok().and_then(|s| s.as_name().ok()) != Some(b"Image") {
            continue;
        }
        if d.get(b"ImageMask").ok().and_then(|b| b.as_bool().ok()).unwrap_or(false) {
            continue;
        }
        if d.get(b"BitsPerComponent").ok().and_then(|b| b.as_i64().ok()) != Some(8) {
            continue;
        }
        let comps = match d.get(b"ColorSpace").ok().and_then(|c| c.as_name().ok()) {
            Some(b"DeviceRGB") => 3,
            Some(b"DeviceGray") => 1,
            _ => continue,
        };
        let (w, h) = match (
            d.get(b"Width").ok().and_then(|v| v.as_i64().ok()),
            d.get(b"Height").ok().and_then(|v| v.as_i64().ok()),
        ) {
            (Some(w), Some(h)) if w > 0 && h > 0 => (w as u32, h as u32),
            _ => continue,
        };
        let filter: Vec<Vec<u8>> = match d.get(b"Filter") {
            Ok(Object::Name(n)) => vec![n.clone()],
            Ok(Object::Array(a)) => a.iter().filter_map(|o| o.as_name().ok().map(|n| n.to_vec())).collect(),
            _ => vec![],
        };
        let img: Option<DynamicImage> = match filter.as_slice() {
            [f] if f == b"DCTDecode" => image::load_from_memory_with_format(&stream.content, image::ImageFormat::Jpeg).ok(),
            [f] if f == b"FlateDecode" => {
                if d.has(b"DecodeParms") {
                    None // predictors: leave as is
                } else {
                    stream.decompressed_content().ok().and_then(|raw| raw_to_image(raw, w, h, comps))
                }
            }
            [] => raw_to_image(stream.content.clone(), w, h, comps),
            _ => None,
        };
        let img = match img {
            Some(i) => i,
            None => continue,
        };
        let img = if img.width().max(img.height()) > max_side { img.resize(max_side, max_side, image::imageops::FilterType::CatmullRom) } else { img };
        let mut buf = Vec::new();
        let ok = if comps == 1 {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality).encode_image(&img.to_luma8()).is_ok()
        } else {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality).encode_image(&img.to_rgb8()).is_ok()
        };
        if !ok || buf.len() >= stream.content.len() {
            continue;
        }
        let mut ns = stream.clone();
        ns.dict.set("Width", img.width() as i64);
        ns.dict.set("Height", img.height() as i64);
        ns.dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
        ns.dict.remove(b"DecodeParms");
        ns.set_content(buf);
        ns.allows_compression = false;
        doc.objects.insert(id, Object::Stream(ns));
        changed += 1;
    }
    changed
}

fn raw_to_image(raw: Vec<u8>, w: u32, h: u32, comps: u32) -> Option<DynamicImage> {
    if raw.len() != (w * h * comps) as usize {
        return None;
    }
    if comps == 1 {
        GrayImage::from_raw(w, h, raw).map(DynamicImage::ImageLuma8)
    } else {
        RgbImage::from_raw(w, h, raw).map(DynamicImage::ImageRgb8)
    }
}

#[derive(Serialize, Debug, Default)]
pub struct TargetResult {
    #[serde(flatten)]
    pub result: ToolResult,
    /// Every output fits the target.
    pub reached: bool,
}

/// Save `doc` as small as needed to fit `target` bytes; returns (bytes, reached).
/// Tries the doc as-is, then the LADDER, then Ghostscript /screen if installed.
fn save_doc_to_target(doc: &lopdf::Document, out_tmp: &Path, target: u64) -> Result<(u64, bool), String> {
    let save = |d: &mut lopdf::Document, p: &Path| -> Result<u64, String> {
        d.save(p).map_err(|e| format!("Không ghi được PDF: {e}"))?;
        Ok(file_len(p))
    };
    let mut best: Option<(u64, PathBuf)> = None;
    let keep = |size: u64, p: &Path, best: &mut Option<(u64, PathBuf)>| {
        if best.as_ref().map(|b| size < b.0).unwrap_or(true) {
            let _ = fs::copy(p, out_tmp);
            *best = Some((size, out_tmp.to_path_buf()));
        }
    };
    let trial = out_tmp.with_extension("trial.pdf");
    let mut d0 = doc.clone();
    d0.compress();
    let s0 = save(&mut d0, &trial)?;
    keep(s0, &trial, &mut best);
    if s0 > target {
        for &(side, q) in LADDER {
            let mut d = doc.clone();
            recompress_pdf_images(&mut d, side, q);
            d.compress();
            let s = save(&mut d, &trial)?;
            keep(s, &trial, &mut best);
            if s <= target {
                break;
            }
        }
    }
    if best.as_ref().map(|b| b.0 > target).unwrap_or(true) {
        if let Some(gs) = crate::office::find_gs() {
            let r = crate::office::compress_pdfs(Some(&gs), &[out_tmp.to_path_buf()], "strong", &|_, _| {});
            if let Some(o) = r.result.outputs.first() {
                let s = file_len(Path::new(o));
                if best.as_ref().map(|b| s < b.0).unwrap_or(true) {
                    let _ = fs::copy(o, out_tmp);
                    best = Some((s, out_tmp.to_path_buf()));
                }
                let _ = fs::remove_file(o);
            }
        }
    }
    let _ = fs::remove_file(&trial);
    let size = best.map(|b| b.0).unwrap_or(0);
    Ok((size, size <= target))
}

/// Compress PDFs / images to "<name> (duoi N MB).<ext>" no larger than `target`.
pub fn compress_to_target(inputs: &[PathBuf], target: u64, on_progress: Progress) -> TargetResult {
    let mut res = TargetResult { reached: true, ..Default::default() };
    let label = target_label(target);
    let total = inputs.len();
    for (i, input) in inputs.iter().enumerate() {
        on_progress(i, total);
        let r: Result<(PathBuf, bool), String> = if ext_lower(input) == "pdf" {
            (|| {
                let doc = load_pdf(input)?;
                let wanted = unique_path(&parent_of(input), &format!("{} ({label})", stem_of(input)), "pdf");
                let tmp = temp_for(&wanted);
                let (_, ok) = save_doc_to_target(&doc, &tmp, target)?;
                Ok((commit(&tmp, &wanted).map_err(|e| e.to_string())?, ok))
            })()
        } else if is_image(input) {
            image_to_target(input, target, &label)
        } else {
            Err("Không phải ảnh hay PDF".into())
        };
        match r {
            Ok((out, ok)) => {
                res.reached &= ok;
                res.result.bytes_in += file_len(input);
                res.result.bytes_out += file_len(&out);
                res.result.count += 1;
                res.result.outputs.push(out.to_string_lossy().to_string());
                if !ok {
                    res.result.skipped.push(Skipped {
                        path: input.to_string_lossy().to_string(),
                        reason: format!("Nhỏ nhất làm được là {} — chưa xuống được {label}", human(file_len(&out))),
                    });
                }
            }
            Err(e) => res.result.skipped.push(Skipped { path: input.to_string_lossy().to_string(), reason: e }),
        }
    }
    on_progress(total, total);
    res
}

fn image_to_target(input: &Path, target: u64, label: &str) -> Result<(PathBuf, bool), String> {
    let rgb = to_rgb_on_white(&decode_oriented(input)?);
    let mut best: Option<Vec<u8>> = None;
    for &(side, q) in LADDER {
        let img = DynamicImage::ImageRgb8(rgb.clone());
        let img = if img.width().max(img.height()) > side { img.resize(side, side, image::imageops::FilterType::CatmullRom) } else { img };
        let bytes = encode_jpeg(&img.to_rgb8(), q)?;
        let fits = bytes.len() as u64 <= target;
        if best.as_ref().map(|b| bytes.len() < b.len()).unwrap_or(true) {
            best = Some(bytes);
        }
        if fits {
            break;
        }
    }
    let bytes = best.ok_or("Không nén được ảnh")?;
    let ok = bytes.len() as u64 <= target;
    let wanted = unique_path(&parent_of(input), &format!("{} ({label})", stem_of(input)), "jpg");
    Ok((write_new(&wanted, &bytes)?, ok))
}

fn human(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / 1048576.0)
    } else {
        format!("{} KB", (b / 1024).max(1))
    }
}

fn target_label(target: u64) -> String {
    if target >= 1024 * 1024 && target % (1024 * 1024) == 0 {
        format!("duoi {} MB", target / (1024 * 1024))
    } else if target >= 1024 * 1024 {
        format!("duoi {:.1} MB", target as f64 / 1048576.0)
    } else {
        format!("duoi {} KB", target / 1024)
    }
}

// ---------------------------------------------------------------------------
// Dossier builder
// ---------------------------------------------------------------------------

#[derive(Deserialize, Debug, Clone)]
pub struct DossierOptions {
    /// Clean up photos of paper (crop background, contrast).
    #[serde(default = "yes")]
    pub enhance: bool,
    #[serde(default)]
    pub grayscale: bool,
    #[serde(default)]
    pub watermark: Option<WatermarkOptions>,
    /// Maximum output size in bytes.
    #[serde(default)]
    pub target_bytes: Option<u64>,
    /// Output file name (without extension); default "Ho so".
    #[serde(default)]
    pub name: Option<String>,
    /// Full: with no name, name the file after the papers inside (OCR).
    #[serde(default)]
    pub auto_name: bool,
    /// Full: local model to ask when the rules cannot tell the paper.
    #[serde(default)]
    pub model: Option<String>,
}
fn yes() -> bool {
    true
}

/// Images and PDFs, in the given order → one PDF next to the first input.
pub fn build_dossier(inputs: &[PathBuf], opt: &DossierOptions, on_progress: Progress) -> Result<TargetResult, String> {
    if inputs.is_empty() {
        return Err("Chưa chọn file nào".into());
    }
    let mut res = TargetResult { reached: true, ..Default::default() };
    let total = inputs.len() + 1;
    let mut docs: Vec<lopdf::Document> = Vec::new();
    let mut pending: Vec<PageJpeg> = Vec::new();
    let flush = |pending: &mut Vec<PageJpeg>, docs: &mut Vec<lopdf::Document>| -> Result<(), String> {
        if !pending.is_empty() {
            docs.push(image_pages_doc(std::mem::take(pending))?);
        }
        Ok(())
    };
    for (i, input) in inputs.iter().enumerate() {
        on_progress(i, total);
        let r: Result<(), String> = if ext_lower(input) == "pdf" {
            load_pdf(input).and_then(|d| {
                flush(&mut pending, &mut docs)?;
                docs.push(d);
                Ok(())
            })
        } else if is_image(input) {
            (|| {
                let img = decode_oriented(input)?;
                let rgb = if opt.enhance || opt.grayscale { enhance_document(&img, opt.grayscale) } else { to_rgb_on_white(&img) };
                let (w, h) = rgb.dimensions();
                pending.push((encode_jpeg(&rgb, 90)?, w, h, "DeviceRGB"));
                Ok(())
            })()
        } else {
            Err("Không phải ảnh hay PDF".into())
        };
        match r {
            Ok(()) => {
                res.result.bytes_in += file_len(input);
                res.result.count += 1;
            }
            Err(e) => res.result.skipped.push(Skipped { path: input.to_string_lossy().to_string(), reason: e }),
        }
    }
    flush(&mut pending, &mut docs)?;
    if docs.is_empty() {
        return Err("Không file nào dùng được".into());
    }
    let mut doc = if docs.len() == 1 { docs.pop().unwrap() } else { merge_docs(docs) };
    if let Some(wm) = opt.watermark.as_ref().filter(|w| !w.text.trim().is_empty()) {
        watermark_doc(&mut doc, wm)?;
    }
    let name = opt
        .name
        .as_deref()
        .map(|n| n.chars().filter(|c| !"/\\:*?\"<>|".contains(*c) && !c.is_control()).collect::<String>())
        .map(|n| n.trim().trim_start_matches('.').to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Ho so".into());
    let wanted = unique_path(&parent_of(&inputs[0]), &name, "pdf");
    let tmp = temp_for(&wanted);
    let reached = match opt.target_bytes {
        Some(t) => save_doc_to_target(&doc, &tmp, t)?.1,
        None => {
            doc.compress();
            doc.save(&tmp).map_err(|e| format!("Không ghi được PDF: {e}"))?;
            true
        }
    };
    let out = commit(&tmp, &wanted).map_err(|e| e.to_string())?;
    res.reached = reached;
    res.result.bytes_out = file_len(&out);
    if !reached {
        res.result.skipped.push(Skipped {
            path: out.to_string_lossy().to_string(),
            reason: format!(
                "Nhỏ nhất làm được là {} — chưa xuống được {}",
                human(res.result.bytes_out),
                target_label(opt.target_bytes.unwrap_or(0))
            ),
        });
    }
    res.result.outputs.push(out.to_string_lossy().to_string());
    on_progress(total, total);
    Ok(res)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "bz-dossier-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn noprog() -> impl Fn(usize, usize) + Sync {
        |_, _| {}
    }
    /// "Photo of a document": noisy dark table with a white sheet + text lines.
    fn doc_photo(w: u32, h: u32) -> RgbImage {
        let mut seed = 9u32;
        RgbImage::from_fn(w, h, |x, y| {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            let n = (seed >> 27) as u8;
            let in_paper = x > w / 8 && x < w * 7 / 8 && y > h / 10 && y < h * 9 / 10;
            if in_paper {
                let line = (y / 18) % 3 == 0 && x > w / 5 && x < w * 3 / 4;
                if line { Rgb([60 + n, 60 + n, 70 + n]) } else { Rgb([205 + n, 200 + n, 190 + n]) }
            } else {
                Rgb([70 + n, 50 + n, 35 + n])
            }
        })
    }
    fn wm() -> WatermarkOptions {
        WatermarkOptions { text: "Chỉ dùng để nộp hồ sơ tại Ngân hàng Á Châu".into(), opacity: 0.3, color: "gray".into() }
    }

    #[test]
    fn vietnamese_text_renders_and_tiles() {
        let line = render_line("Chỉ dùng để nộp hồ sơ — Đặng Ữ", 40.0);
        let ink = line.pixels().filter(|p| p[0] > 128).count();
        assert!(ink > 500, "too little ink: {ink}");
        let mask = watermark_mask(1200, 900, &wm().text);
        let covered = mask.pixels().filter(|p| p[0] > 0).count() as f32 / (1200.0 * 900.0);
        assert!((0.03..0.6).contains(&covered), "coverage {covered}");
        // Different text → different mask; empty text → nothing.
        assert!(watermark_mask(300, 300, "  ").pixels().all(|p| p[0] == 0));
    }

    #[test]
    fn watermark_image_and_pdf_keep_originals() {
        let d = tmpdir("wm");
        DynamicImage::ImageRgb8(doc_photo(900, 1200)).save(d.join("cccd.jpg")).unwrap();
        let before = fs::read(d.join("cccd.jpg")).unwrap();
        let pdf = crate::tools::images_to_pdf(&[d.join("cccd.jpg")], &noprog()).unwrap();
        let r = watermark_files(&[d.join("cccd.jpg"), PathBuf::from(&pdf.outputs[0]), d.join("x.txt")], &wm(), &noprog()).unwrap();
        assert_eq!(r.count, 2);
        assert_eq!(r.skipped.len(), 1);
        assert_eq!(fs::read(d.join("cccd.jpg")).unwrap(), before);
        assert!(r.outputs[0].ends_with("cccd (dong dau).jpg"));
        let a = image::open(d.join("cccd.jpg")).unwrap().to_rgb8();
        let b = image::open(&r.outputs[0]).unwrap().to_rgb8();
        let diff = a.pixels().zip(b.pixels()).filter(|(x, y)| (x[0] as i32 - y[0] as i32).abs() > 12).count();
        assert!(diff > 5000, "watermark not visible: {diff}");
        let wdoc = lopdf::Document::load(&r.outputs[1]).unwrap();
        assert_eq!(wdoc.get_pages().len(), 1);
        let page = wdoc.get_dictionary(wdoc.get_pages()[&1]).unwrap();
        let res = page.get(b"Resources").unwrap().as_dict().unwrap();
        assert!(res.get(b"XObject").unwrap().as_dict().unwrap().has(b"BzWm"));
        assert!(res.get(b"XObject").unwrap().as_dict().unwrap().has(b"Im0"));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn enhance_crops_background_and_stretches() {
        let src = DynamicImage::ImageRgb8(doc_photo(1000, 800));
        let out = enhance_document(&src, false);
        assert!(out.width() < 900 && out.width() > 650, "w {}", out.width());
        assert!(out.height() < 730 && out.height() > 560, "h {}", out.height());
        let brightest = out.pixels().map(|p| p[0]).max().unwrap();
        assert!(brightest >= 250);
        let g = enhance_document(&src, true);
        assert!(g.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
        // A photo without a clear paper border is left uncropped.
        let flat = DynamicImage::ImageRgb8(RgbImage::from_pixel(500, 400, Rgb([200, 200, 200])));
        assert_eq!(enhance_document(&flat, false).dimensions(), (500, 400));
    }

    #[test]
    fn compress_pdf_and_image_to_target() {
        let d = tmpdir("target");
        for i in 0..3 {
            DynamicImage::ImageRgb8(doc_photo(2400, 3200)).save(d.join(format!("p{i}.png"))).unwrap();
        }
        // Big PDF from large photos so there is room to shrink.
        let paths: Vec<PathBuf> = (0..3).map(|i| d.join(format!("p{i}.png"))).collect();
        let pdf = crate::tools::images_to_pdf(&paths, &noprog()).unwrap();
        let pdf_path = PathBuf::from(&pdf.outputs[0]);
        let before = file_len(&pdf_path);
        let target = (before / 4).max(150 * 1024);
        let r = compress_to_target(&[pdf_path.clone(), paths[0].clone()], target, &noprog());
        assert_eq!(r.result.count, 2, "{:?}", r.result.skipped);
        assert!(r.reached, "{:?}", r.result.skipped);
        for o in &r.result.outputs {
            assert!(file_len(Path::new(o)) <= target, "{o} too big");
        }
        assert_eq!(lopdf::Document::load(&r.result.outputs[0]).unwrap().get_pages().len(), 3);
        assert_eq!(file_len(&pdf_path), before);
        // Impossible target → best effort, reported.
        let tiny = compress_to_target(&[pdf_path], 2 * 1024, &noprog());
        assert!(!tiny.reached);
        assert_eq!(tiny.result.skipped.len(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dossier_mixes_images_and_pdfs_in_order() {
        let d = tmpdir("dossier");
        DynamicImage::ImageRgb8(doc_photo(1200, 1600)).save(d.join("1-cccd-truoc.jpg")).unwrap();
        DynamicImage::ImageRgb8(doc_photo(1200, 1600)).save(d.join("2-cccd-sau.jpg")).unwrap();
        let two = crate::tools::images_to_pdf(&[d.join("1-cccd-truoc.jpg"), d.join("2-cccd-sau.jpg")], &noprog()).unwrap();
        let opt = DossierOptions {
            enhance: true,
            grayscale: false,
            watermark: Some(wm()),
            target_bytes: Some(2 * 1024 * 1024),
            name: Some("Hồ sơ vay/ngân hàng".into()),
            auto_name: false,
            model: None,
        };
        let inputs = vec![d.join("1-cccd-truoc.jpg"), PathBuf::from(&two.outputs[0]), d.join("2-cccd-sau.jpg"), d.join("nope.doc")];
        let r = build_dossier(&inputs, &opt, &noprog()).unwrap();
        assert!(r.reached);
        assert_eq!(r.result.count, 3);
        assert_eq!(r.result.skipped.len(), 1);
        let out = PathBuf::from(&r.result.outputs[0]);
        assert!(out.file_name().unwrap().to_string_lossy().starts_with("Hồ sơ vayngân hàng"));
        let doc = lopdf::Document::load(&out).unwrap();
        assert_eq!(doc.get_pages().len(), 4); // 1 image + 2-page pdf + 1 image
        assert!(file_len(&out) <= 2 * 1024 * 1024);
        fs::remove_dir_all(&d).unwrap();
    }
}
