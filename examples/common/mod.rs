//! Shared helpers for the offline render examples.

use std::fs;
use std::path::{Path, PathBuf};

pub const SAMPLE_RATE: u32 = 48_000;
const BPM: f32 = 140.0;
#[allow(dead_code)] // Not every example uses it.
const HITS: usize = 4;
/// Matches the default -6 dB voice Level.
const LEVEL: f32 = 0.5;
const ACCENT_VELOCITY: f32 = 1.0;
const NORMAL_VELOCITY: f32 = 0.7;

/// Creates and returns `target/renders/<voice>/`.
pub fn out_dir(voice: &str) -> std::io::Result<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/renders").join(voice);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// 4 quarter-note hits at 140 BPM (accent on the first), then `tail_s` of ring-out.
/// `trigger(velocity)` starts a hit, `next()` renders one sample.
#[allow(dead_code)] // Not every example uses it.
pub fn render_hits(
    tail_s: f32,
    mut trigger: impl FnMut(f32),
    mut next: impl FnMut() -> f32,
) -> Vec<f32> {
    let beat_len = (SAMPLE_RATE as f32 * 60.0 / BPM) as usize;
    let total_len = beat_len * (HITS - 1) + (SAMPLE_RATE as f32 * tail_s) as usize;
    (0..total_len)
        .map(|i| {
            if i % beat_len == 0 && i / beat_len < HITS {
                trigger(if i == 0 { ACCENT_VELOCITY } else { NORMAL_VELOCITY });
            }
            next() * LEVEL
        })
        .collect()
}

/// One accented hit, then `length_s` of ring-out.
#[allow(dead_code)] // Not every example uses it.
pub fn render_single(
    length_s: f32,
    mut trigger: impl FnMut(f32),
    mut next: impl FnMut() -> f32,
) -> Vec<f32> {
    trigger(ACCENT_VELOCITY);
    (0..(SAMPLE_RATE as f32 * length_s) as usize).map(|_| next() * LEVEL).collect()
}

/// One accented hit, choked after `grab_s`, then `tail_s` of ring-out.
#[allow(dead_code)] // Not every example uses it.
pub fn render_choked(
    grab_s: f32,
    tail_s: f32,
    mut trigger: impl FnMut(f32),
    mut choke: impl FnMut(),
    mut next: impl FnMut() -> f32,
) -> Vec<f32> {
    trigger(ACCENT_VELOCITY);
    let grab_at = (SAMPLE_RATE as f32 * grab_s) as usize;
    (0..grab_at + (SAMPLE_RATE as f32 * tail_s) as usize)
        .map(|i| {
            if i == grab_at {
                choke();
            }
            next() * LEVEL
        })
        .collect()
}

/// One bar of 16th notes at 140 BPM (accents on the quarters), then `tail_s`.
#[allow(dead_code)] // Not every example uses it.
pub fn render_sixteenths(
    tail_s: f32,
    mut trigger: impl FnMut(f32),
    mut next: impl FnMut() -> f32,
) -> Vec<f32> {
    let step_len = (SAMPLE_RATE as f32 * 60.0 / BPM / 4.0) as usize;
    let total_len = step_len * 15 + (SAMPLE_RATE as f32 * tail_s) as usize;
    (0..total_len)
        .map(|i| {
            if i % step_len == 0 && i / step_len < 16 {
                let accent = (i / step_len).is_multiple_of(4);
                trigger(if accent { ACCENT_VELOCITY } else { NORMAL_VELOCITY });
            }
            next() * LEVEL
        })
        .collect()
}

/// Writes the file and returns its peak in dBFS.
pub fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<f32> {
    fs::write(path, wav_16bit(samples, 1, SAMPLE_RATE))?;
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    Ok(20.0 * peak.log10())
}

/// Writes the stereo file and returns its peak in dBFS.
#[allow(dead_code)]
pub fn write_wav_stereo(path: &Path, frames: &[[f32; 2]]) -> std::io::Result<f32> {
    let samples: Vec<f32> = frames.iter().flatten().copied().collect();
    fs::write(path, wav_16bit(&samples, 2, SAMPLE_RATE))?;
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    Ok(20.0 * peak.log10())
}

/// Minimal RIFF/WAVE writer (PCM, 16-bit, interleaved `channels`).
fn wav_16bit(samples: &[f32], channels: u16, sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2 * channels as u32).to_le_bytes()); // byte rate
    wav.extend_from_slice(&(2 * channels).to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav
}
