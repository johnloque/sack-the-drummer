//! Velocity audit: does velocity shape each voice's tone, or only its gain?
//!
//! `cargo run --release --example velocity_audit` plays every voice at the
//! default knobs and a few velocities, and prints gain-independent measures:
//! - brightness: RMS frequency `sr / 2pi * sqrt(sum(dx^2) / sum(x^2))`, the
//!   spectrum's second moment, over the attack (0-30 ms) and the body (30-500 ms);
//! - T-20: time for the 10 ms RMS envelope to fall 20 dB under its maximum.
//!
//! A voice that only scales its gain prints the same brightness and T-20 on every
//! line. It also writes `target/renders/velocity/<voice>.wav` (the hits as played)
//! and `<voice>_normalized.wav` (every hit at the same peak, to hear the tone alone).

mod common;

use std::f32::consts::TAU;

use sack_the_drummer::voices::crash::Crash;
use sack_the_drummer::voices::high_tom::HighTom;
use sack_the_drummer::voices::hihat::HiHat;
use sack_the_drummer::voices::kick::Kick;
use sack_the_drummer::voices::low_tom::LowTom;
use sack_the_drummer::voices::ride::Ride;
use sack_the_drummer::voices::snare::Snare;
use sack_the_drummer::voices::tambourine::Tambourine;

const VELOCITIES: [f32; 4] = [0.25, 0.5, 0.7, 1.0];
const VOICES: [&str; 8] = [
    "kick",
    "snare",
    "hihat",
    "high_tom",
    "low_tom",
    "crash",
    "ride",
    "tambourine",
];

/// One hit at `velocity` on a fresh voice with the default knobs, `length_s` long.
fn render(voice: &str, velocity: f32, length_s: f32) -> Vec<f32> {
    let sr = common::SAMPLE_RATE as f32;
    let n = (sr * length_s) as usize;
    macro_rules! hit {
        ($voice:expr, $a:expr, $b:expr, $c:expr) => {{
            let mut v = $voice;
            v.trigger(velocity);
            (0..n).map(|_| v.next_sample($a, $b, $c)).collect()
        }};
    }
    match voice {
        "kick" => hit!(Kick::new(sr), 0.2, 0.0, 0.0),
        "snare" => hit!(Snare::new(sr), 0.3, 0.0, 0.0),
        "hihat" => hit!(HiHat::new(sr), 0.2, 0.0, 0.0),
        "high_tom" => hit!(HighTom::new(sr), 0.4, 0.5, 0.0),
        "low_tom" => hit!(LowTom::new(sr), 0.5, 0.5, 0.0),
        "crash" => hit!(Crash::new(sr), 0.5, 0.0, 0.0),
        "ride" => hit!(Ride::new(sr), 0.5, 0.2, 0.0),
        "tambourine" => hit!(Tambourine::new(sr), 0.3, 0.3, 0.0),
        _ => unreachable!(),
    }
}

fn is_cymbal(voice: &str) -> bool {
    matches!(voice, "crash" | "ride")
}

fn brightness(x: &[f32]) -> f32 {
    let power: f32 = x.iter().map(|s| s * s).sum();
    let diff: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
    common::SAMPLE_RATE as f32 / TAU * (diff / power.max(1e-20)).sqrt()
}

fn t20_ms(x: &[f32]) -> f32 {
    let win = common::SAMPLE_RATE as usize / 100;
    let env: Vec<f32> = x
        .chunks(win)
        .map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt())
        .collect();
    let (max_at, max) = env
        .iter()
        .enumerate()
        .fold((0, 0.0f32), |m, (i, &e)| if e > m.1 { (i, e) } else { m });
    let below = env[max_at..].iter().position(|&e| e < max * 0.1);
    below.map_or(f32::INFINITY, |i| ((max_at + i) * 10) as f32)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn main() -> std::io::Result<()> {
    let dir = common::out_dir("velocity")?;
    let ms = |t: f32| (common::SAMPLE_RATE as f32 * t / 1000.0) as usize;
    for voice in VOICES {
        let length_s = if is_cymbal(voice) { 3.0 } else { 1.0 };
        println!("{voice}");
        println!("  vel   peak dB   attack Hz   body Hz   T-20 ms");
        let mut raw = Vec::new();
        let mut normalized = Vec::new();
        for velocity in VELOCITIES {
            let hit = render(voice, velocity, length_s);
            let p = peak(&hit);
            println!(
                "  {velocity:.2}  {:+7.1}   {:9.0}   {:7.0}   {:7.0}",
                20.0 * p.log10(),
                brightness(&hit[..ms(30.0)]),
                brightness(&hit[ms(30.0)..ms(500.0)]),
                t20_ms(&hit),
            );
            raw.extend(hit.iter().map(|s| s * 0.5));
            normalized.extend(hit.iter().map(|s| s * 0.5 / p.max(1e-9)));
        }
        common::write_wav(&dir.join(format!("{voice}.wav")), &raw)?;
        common::write_wav(&dir.join(format!("{voice}_normalized.wav")), &normalized)?;
    }
    Ok(())
}
