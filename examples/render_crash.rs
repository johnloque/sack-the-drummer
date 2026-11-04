//! Offline listening test for the Crash, before the GUI exists.
//!
//! `cargo run --release --example render_crash` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/crash/`: one accented hit left to ring out, or (`*_quarters`)
//! 4 quarter-note hits at 140 BPM, to hear re-hits pile up, then (`*_choke`)
//! accented hits grabbed by the hand after a while.

mod common;

use std::cell::RefCell;

use sack_the_drummer::voices::crash::Crash;
use sack_the_drummer::voices::GRAB_DEFAULT;

/// (file name, decay, abrasiveness, grit-buffer, quarter notes)
const PRESETS: &[(&str, f32, f32, f32, bool)] = &[
    ("01_default", 0.5, 0.0, 0.0, false),
    ("02_short", 0.2, 0.0, 0.0, false),
    ("03_long", 0.9, 0.0, 0.0, false),
    ("04_abrasive_light", 0.5, 0.2, 0.0, false),
    ("05_abrasive_half", 0.5, 0.5, 0.0, false),
    ("06_abrasive_max", 0.5, 1.0, 0.0, false),
    ("07_grit_half", 0.5, 0.0, 0.5, false),
    ("08_grit_max", 0.5, 0.0, 1.0, false),
    ("09_broken_sampler", 0.7, 0.8, 0.8, false),
    ("10_default_quarters", 0.5, 0.0, 0.0, true),
];

/// (file name, decay, abrasiveness, grit-buffer, grab after (s), grab velocity,
/// Grab knob)
const CHOKES: &[(&str, f32, f32, f32, f32, f32, f32)] = &[
    ("11_choke_firm", 0.9, 0.0, 0.0, 0.4, 1.0, GRAB_DEFAULT),
    ("12_choke_soft", 0.9, 0.0, 0.0, 0.4, 0.3, GRAB_DEFAULT),
    ("13_choke_early", 0.9, 0.0, 0.0, 0.1, 1.0, GRAB_DEFAULT),
    ("14_choke_abrasive", 0.9, 0.8, 0.0, 0.4, 1.0, GRAB_DEFAULT),
    ("15_choke_broken_sampler", 0.7, 0.8, 0.8, 0.4, 1.0, GRAB_DEFAULT),
    ("16_choke_slow_hand", 0.9, 0.0, 0.0, 0.4, 0.7, 0.0),
    ("17_choke_pinch", 0.9, 0.0, 0.0, 0.4, 0.7, 1.0),
];

fn main() -> std::io::Result<()> {
    let dir = common::out_dir("crash")?;
    for &(name, decay, abrasive, grit, quarters) in PRESETS {
        let crash = RefCell::new(Crash::new(common::SAMPLE_RATE as f32));
        let trigger = |velocity| crash.borrow_mut().trigger(velocity);
        let next = || crash.borrow_mut().next_sample(decay, abrasive, grit);
        let samples = if quarters {
            common::render_hits(4.0, trigger, next)
        } else {
            common::render_single(5.0, trigger, next)
        };
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!(
            "{name:<22} decay {decay:.2} abrasiveness {abrasive:.2} grit {grit:.2}  peak {peak:+.1} dBFS"
        );
    }
    for &(name, decay, abrasive, grit, grab_s, grab_velocity, grab) in CHOKES {
        let crash = RefCell::new(Crash::new(common::SAMPLE_RATE as f32));
        let trigger = |velocity| crash.borrow_mut().trigger(velocity);
        let choke = || crash.borrow_mut().choke(grab_velocity, grab);
        let next = || crash.borrow_mut().next_sample(decay, abrasive, grit);
        let samples = common::render_choked(grab_s, 1.0, trigger, choke, next);
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!(
            "{name:<22} grab after {grab_s:.1} s at {grab_velocity:.1}, Grab {grab:.1}  peak {peak:+.1} dBFS"
        );
    }
    println!("\nWrote {} files to {}", PRESETS.len() + CHOKES.len(), dir.display());
    Ok(())
}
