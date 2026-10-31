//! Offline listening test for the Kick voice, before the GUI exists.
//!
//! `cargo run --example render_kick` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/kick/`: 4 quarter-note hits at 140 BPM (accent on the first),
//! then the last hit rings out.

use std::fs;
use std::path::Path;

use sack_the_drummer::voices::kick::Kick;

const SAMPLE_RATE: u32 = 48_000;
const BPM: f32 = 140.0;
const HITS: usize = 4;
const TAIL_S: f32 = 1.5;
/// Matches the default -6 dB voice Level.
const LEVEL: f32 = 0.5;
const ACCENT_VELOCITY: f32 = 1.0;
const NORMAL_VELOCITY: f32 = 0.7;

/// (file name, decay, drive, detonate)
const PRESETS: &[(&str, f32, f32, f32)] = &[
    ("01_default", 0.4, 0.3, 0.0),
    ("02_punk_thud", 0.0, 0.2, 0.0),
    ("03_rave_808", 1.0, 0.1, 0.0),
    ("04_drive_half", 0.4, 0.5, 0.0),
    ("05_drive_max", 0.4, 1.0, 0.0),
    ("06_detonate_half", 0.4, 0.3, 0.5),
    ("07_detonate_max", 0.4, 0.3, 1.0),
    ("08_destruction", 0.7, 1.0, 1.0),
];

fn main() -> std::io::Result<()> {
    let out_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/renders/kick");
    fs::create_dir_all(&out_dir)?;

    let beat_len = (SAMPLE_RATE as f32 * 60.0 / BPM) as usize;
    let total_len = beat_len * (HITS - 1) + (SAMPLE_RATE as f32 * TAIL_S) as usize;

    for &(name, decay, drive, detonate) in PRESETS {
        let mut kick = Kick::new(SAMPLE_RATE as f32);
        let samples: Vec<f32> = (0..total_len)
            .map(|i| {
                if i % beat_len == 0 && i / beat_len < HITS {
                    let accent = i == 0;
                    kick.trigger(if accent { ACCENT_VELOCITY } else { NORMAL_VELOCITY });
                }
                kick.next_sample(decay, drive, detonate) * LEVEL
            })
            .collect();

        let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let path = out_dir.join(format!("{name}.wav"));
        fs::write(&path, wav_16bit_mono(&samples, SAMPLE_RATE))?;
        println!(
            "{:<20} decay {decay:.2} drive {drive:.2} detonate {detonate:.2}  peak {:+.1} dBFS",
            name,
            20.0 * peak.log10()
        );
    }

    println!("\nWrote {} files to {}", PRESETS.len(), out_dir.display());
    Ok(())
}

/// Minimal RIFF/WAVE writer (PCM, 16-bit, mono).
fn wav_16bit_mono(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // channels
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav
}
