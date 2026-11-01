//! Offline listening test for the Ride, before the GUI exists.
//!
//! `cargo run --release --example render_ride` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/ride/`: one accented hit left to ring out, or (`*_quarters`)
//! 4 quarter-note hits at 140 BPM, like a ride pattern.

mod common;

use std::cell::RefCell;

use sack_the_drummer::voices::ride::Ride;

/// (file name, decay, dirt, chop, quarter notes)
const PRESETS: &[(&str, f32, f32, f32, bool)] = &[
    ("01_default", 0.5, 0.2, 0.0, false),
    ("02_short", 0.15, 0.2, 0.0, false),
    ("03_long", 0.9, 0.2, 0.0, false),
    ("04_clean", 0.5, 0.0, 0.0, false),
    ("05_dirt_half", 0.5, 0.5, 0.0, false),
    ("06_dirt_max", 0.5, 1.0, 0.0, false),
    ("07_chop_light", 0.6, 0.2, 0.15, false),
    ("08_chop_half", 0.6, 0.2, 0.5, false),
    ("09_chop_max", 0.6, 0.2, 1.0, false),
    ("10_default_quarters", 0.5, 0.2, 0.0, true),
    ("11_chopped_quarters", 0.6, 0.6, 0.6, true),
];

fn main() -> std::io::Result<()> {
    let dir = common::out_dir("ride")?;
    for &(name, decay, dirt, chop, quarters) in PRESETS {
        let ride = RefCell::new(Ride::new(common::SAMPLE_RATE as f32));
        let trigger = |velocity| ride.borrow_mut().trigger(velocity);
        let next = || ride.borrow_mut().next_sample(decay, dirt, chop);
        let samples = if quarters {
            common::render_hits(3.0, trigger, next)
        } else {
            common::render_single(4.0, trigger, next)
        };
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!("{name:<22} decay {decay:.2} dirt {dirt:.2} chop {chop:.2}  peak {peak:+.1} dBFS");
    }
    println!("\nWrote {} files to {}", PRESETS.len(), dir.display());
    Ok(())
}
