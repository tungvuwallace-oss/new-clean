//! Local AI step 4: recordings (Lite + Full).
//!
//! - `decode_stream`: any common recording (phone voice memo .m4a, .mp3, .wav,
//!   .flac, .ogg) → 16 kHz mono f32, handed over in chunks so a 3-hour lecture
//!   never sits in memory at once. Pure Rust (symphonia), nothing to install.
//! - `Recorder`: records a lecture / meeting from the microphone straight to a
//!   16 kHz mono WAV file; the UI streams PCM16 every few seconds.

// Decoding is only used by the Full flavor (transcription); Lite records only.
#![cfg_attr(not(feature = "ai"), allow(dead_code))]

use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const RATE: u32 = 16_000;

/// Streaming box-filter resampler (any rate → 16 kHz). Enough for speech.
struct Resampler {
    step: f64,
    next: f64,
    idx: f64,
    sum: f32,
    n: u32,
    last: f32,
}

impl Resampler {
    fn new(from: u32) -> Self {
        let step = from as f64 / RATE as f64;
        Resampler { step, next: step, idx: 0.0, sum: 0.0, n: 0, last: 0.0 }
    }
    fn push(&mut self, x: f32, out: &mut Vec<f32>) {
        self.sum += x;
        self.n += 1;
        self.idx += 1.0;
        self.last = x;
        while self.idx >= self.next {
            out.push(if self.n > 0 { self.sum / self.n as f32 } else { self.last });
            self.sum = 0.0;
            self.n = 0;
            self.next += self.step;
        }
    }
}

/// Length in seconds, when the container says (for progress bars).
pub fn duration_secs(path: &Path) -> Option<f64> {
    let (format, _) = open(path).ok()?;
    let t = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
    let frames = t.codec_params.n_frames? as f64;
    Some(frames / t.codec_params.sample_rate? as f64)
}

fn open(path: &Path) -> Result<(Box<dyn symphonia::core::formats::FormatReader>, ()), String> {
    let file = fs::File::open(path).map_err(|e| format!("Không mở được file ghi âm: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|_| "Định dạng ghi âm này chưa đọc được (hãy dùng .m4a, .mp3, .wav).".to_string())?;
    Ok((probed.format, ()))
}

/// Decode to 16 kHz mono, calling `on_chunk` with `chunk_secs` of audio at a
/// time (the last one shorter). `on_chunk` returns false to stop early.
pub fn decode_stream(path: &Path, chunk_secs: u32, on_chunk: &mut dyn FnMut(&[f32]) -> bool) -> Result<(), String> {
    let (mut format, _) = open(path)?;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("File không có tiếng.")?;
    let track_id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(RATE);
    let mut dec = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|_| "Chưa giải mã được kiểu âm thanh này.".to_string())?;
    let mut rs = Resampler::new(rate);
    let want = (chunk_secs.max(1) * RATE) as usize;
    let mut buf: Vec<f32> = Vec::with_capacity(want + RATE as usize);
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(format!("Lỗi đọc file ghi âm: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(_)) => continue, // skip a damaged frame
            Err(e) => return Err(format!("Lỗi giải mã: {e}")),
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let sb = match &mut sample_buf {
            Some(sb) if sb.capacity() >= decoded.capacity() * ch => sb,
            _ => {
                sample_buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
                sample_buf.as_mut().unwrap()
            }
        };
        sb.copy_interleaved_ref(decoded);
        for frame in sb.samples().chunks(ch) {
            let mono = frame.iter().sum::<f32>() / ch as f32;
            rs.push(mono, &mut buf);
        }
        while buf.len() >= want {
            let rest = buf.split_off(want);
            if !on_chunk(&buf) {
                return Ok(());
            }
            buf = rest;
        }
    }
    if !buf.is_empty() {
        on_chunk(&buf);
    }
    Ok(())
}

/// "05:07" or "1:02:03".
pub fn fmt_ts(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

// ---- Microphone → WAV -------------------------------------------------------

pub struct Recorder {
    file: fs::File,
    path: PathBuf,
    samples: u64,
    /// Half a sample left over from the previous piece.
    carry: Option<u8>,
}

fn wav_header(data_bytes: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes()); // PCM
    h.extend_from_slice(&1u16.to_le_bytes()); // mono
    h.extend_from_slice(&RATE.to_le_bytes());
    h.extend_from_slice(&(RATE * 2).to_le_bytes());
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_bytes.to_le_bytes());
    h
}

impl Recorder {
    /// Start a new WAV (never overwrites: a free name is picked).
    pub fn start(wanted: &Path) -> Result<Recorder, String> {
        if let Some(d) = wanted.parent() {
            fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let mut path = wanted.to_path_buf();
        let stem = wanted.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Ghi am".into());
        let mut k = 2;
        while path.exists() {
            path = wanted.with_file_name(format!("{stem} ({k}).wav"));
            k += 1;
        }
        let mut file = fs::File::create(&path).map_err(|e| format!("Không tạo được file ghi âm: {e}"))?;
        file.write_all(&wav_header(0)).map_err(|e| e.to_string())?;
        Ok(Recorder { file, path, samples: 0, carry: None })
    }
    pub fn append(&mut self, pcm16: &[u8]) -> Result<f64, String> {
        let mut bytes: Vec<u8> = self.carry.take().into_iter().collect();
        bytes.extend_from_slice(pcm16);
        if bytes.len() % 2 == 1 {
            self.carry = bytes.pop();
        }
        let even = &bytes[..];
        self.file.write_all(even).map_err(|e| format!("Ghi file lỗi (đầy ổ đĩa?): {e}"))?;
        self.samples += even.len() as u64 / 2;
        // Keep the header valid as we go: a crash still leaves a playable file.
        self.fix_header()?;
        Ok(self.seconds())
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn seconds(&self) -> f64 {
        self.samples as f64 / RATE as f64
    }
    fn fix_header(&mut self) -> Result<(), String> {
        let bytes = (self.samples * 2).min(u32::MAX as u64 - 36) as u32;
        self.file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        self.file.write_all(&wav_header(bytes)).map_err(|e| e.to_string())?;
        self.file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn finish(mut self) -> Result<(PathBuf, f64), String> {
        self.fix_header()?;
        self.file.flush().map_err(|e| e.to_string())?;
        Ok((self.path.clone(), self.seconds()))
    }
}

pub fn recorder() -> &'static Mutex<Option<Recorder>> {
    static R: OnceLock<Mutex<Option<Recorder>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_then_decode_round_trip() {
        let dir = std::env::temp_dir().join(format!("bz_audio_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // 2.5 s of a 440 Hz tone, appended in pieces like the UI does.
        let tone: Vec<u8> = (0..(RATE as usize * 5 / 2))
            .flat_map(|i| (((i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 12000.0) as i16).to_le_bytes())
            .collect();
        let mut r = Recorder::start(&dir.join("Bai giang.wav")).unwrap();
        for part in tone.chunks(16_001) {
            r.append(part).unwrap();
        }
        let (p, secs) = r.finish().unwrap();
        assert!((secs - 2.5).abs() < 0.01, "{secs}");
        assert_eq!(fs::metadata(&p).unwrap().len(), 44 + (RATE as u64 * 5 / 2) * 2);
        assert!((duration_secs(&p).unwrap() - 2.5).abs() < 0.01);
        // Never overwrites.
        let r2 = Recorder::start(&dir.join("Bai giang.wav")).unwrap();
        assert!(r2.path.ends_with("Bai giang (2).wav"));

        let mut chunks = Vec::new();
        decode_stream(&p, 1, &mut |c| {
            chunks.push(c.len());
            true
        })
        .unwrap();
        assert_eq!(chunks, vec![16_000, 16_000, 8_000]);
        // Stopping early.
        let mut n = 0;
        decode_stream(&p, 1, &mut |_| {
            n += 1;
            false
        })
        .unwrap();
        assert_eq!(n, 1);
        assert!(decode_stream(&dir.join("khong-co.m4a"), 1, &mut |_| true).is_err());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resampler_rates_and_timestamps() {
        for (from, secs) in [(48_000u32, 2usize), (44_100, 2), (8_000, 2)] {
            let mut rs = Resampler::new(from);
            let mut out = Vec::new();
            for _ in 0..from as usize * secs {
                rs.push(0.5, &mut out);
            }
            let want = RATE as usize * secs;
            assert!((out.len() as i64 - want as i64).abs() <= 2, "{from}: {}", out.len());
            assert!(out.iter().all(|v| (v - 0.5).abs() < 1e-6));
        }
        assert_eq!(fmt_ts(307.9), "05:07");
        assert_eq!(fmt_ts(3723.0), "1:02:03");
    }
}
