//! Offline listening test for the Tambourine / shaker, before the GUI exists.
//!
//! `cargo run --release --example render_tambourine` writes mono 48 kHz 16-bit WAV
//! files to `target/renders/tambourine/`: 4 quarter-note hits at 140 BPM (accent
//! on the first), or one bar of 16th notes (`*_16ths`), the way a shaker or a
//! tambourine plays in a pattern.

mod common;

use std::cell::RefCell;

use sack_the_drummer::voices::tambourine::Tambourine;

/// (file name, decay, jangle, rattle-rust, 16th notes)
const PRESETS: &[(&str, f32, f32, f32, bool)] = &[
    ("01_default", 0.3, 0.3, 0.0, false),
    ("02_shaker", 0.25, 0.0, 0.0, false),
    ("03_half", 0.4, 0.5, 0.0, false),
    ("04_tambourine", 0.5, 1.0, 0.0, false),
    ("05_short", 0.0, 0.5, 0.0, false),
    ("06_long", 0.9, 0.7, 0.0, false),
    ("07_rust_half", 0.4, 0.6, 0.5, false),
    ("08_rust_max", 0.4, 0.6, 1.0, false),
    ("09_shaker_16ths", 0.2, 0.0, 0.0, true),
    ("10_default_16ths", 0.3, 0.3, 0.0, true),
    ("11_tambourine_16ths", 0.4, 1.0, 0.0, true),
    ("12_rusty_16ths", 0.3, 0.8, 0.8, true),
];

fn main() -> std::io::Result<()> {
    let dir = common::out_dir("tambourine")?;
    for &(name, decay, jangle, rust, sixteenths) in PRESETS {
        let tamb = RefCell::new(Tambourine::new(common::SAMPLE_RATE as f32));
        let trigger = |velocity| tamb.borrow_mut().trigger(velocity);
        let next = || tamb.borrow_mut().next_sample(decay, jangle, rust);
        let samples = if sixteenths {
            common::render_sixteenths(1.0, trigger, next)
        } else {
            common::render_hits(1.0, trigger, next)
        };
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!(
            "{name:<22} decay {decay:.2} jangle {jangle:.2} rust {rust:.2}  peak {peak:+.1} dBFS"
        );
    }
    println!("\nWrote {} files to {}", PRESETS.len(), dir.display());
    Ok(())
}
