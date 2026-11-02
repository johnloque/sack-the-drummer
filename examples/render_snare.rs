//! Offline listening test for the Snare voice, before the GUI exists.
//!
//! `cargo run --release --example render_snare` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/snare/`: 4 quarter-note hits at 140 BPM (accent on the first),
//! then the last hit rings out. `00_single` is one hit at the defaults.

mod common;

use sack_the_drummer::voices::snare::Snare;

/// (file name, decay, garageness, slag)
const PRESETS: &[(&str, f32, f32, f32)] = &[
    ("01_default", 0.3, 0.0, 0.0),
    ("02_tight_punk", 0.35, 0.0, 0.0),
    ("03_long", 0.8, 0.0, 0.0),
    ("04_garage_half", 0.4, 0.5, 0.0),
    ("05_st_anger", 0.35, 1.0, 0.0),
    ("06_slag_half", 0.4, 0.0, 0.5),
    ("07_slag_max", 0.4, 0.0, 1.0),
    ("08_garage_slag", 0.6, 1.0, 0.6),
    ("09_full_trash", 1.0, 1.0, 1.0),
];

fn main() -> std::io::Result<()> {
    let out_dir = common::out_dir("snare")?;
    let snare = std::cell::RefCell::new(Snare::new(common::SAMPLE_RATE as f32));
    let samples = common::render_single(
        1.0,
        |velocity| snare.borrow_mut().trigger(velocity),
        || snare.borrow_mut().next_sample(0.3, 0.0, 0.0),
    );
    common::write_wav(&out_dir.join("00_single.wav"), &samples)?;
    for &(name, decay, garage, slag) in PRESETS {
        let snare = std::cell::RefCell::new(Snare::new(common::SAMPLE_RATE as f32));
        let samples = common::render_hits(
            2.0,
            |velocity| snare.borrow_mut().trigger(velocity),
            || snare.borrow_mut().next_sample(decay, garage, slag),
        );
        let peak = common::write_wav(&out_dir.join(format!("{name}.wav")), &samples)?;
        println!("{name:<16} decay {decay:.2} garage {garage:.2} slag {slag:.2}  peak {peak:+.1} dBFS");
    }
    println!("\nWrote {} files to {}", PRESETS.len(), out_dir.display());
    Ok(())
}
