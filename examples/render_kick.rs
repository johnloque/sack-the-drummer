//! Offline listening test for the Kick voice, before the GUI exists.
//!
//! `cargo run --release --example render_kick` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/kick/`: 4 quarter-note hits at 140 BPM (accent on the first),
//! then the last hit rings out. `00_single` is one hit at the defaults.

mod common;

use sack_the_drummer::voices::kick::Kick;

/// (file name, decay, drive, detonate)
const PRESETS: &[(&str, f32, f32, f32)] = &[
    ("01_default", 0.2, 0.0, 0.0),
    ("02_punk_thud", 0.0, 0.2, 0.0),
    ("03_rave_808", 1.0, 0.1, 0.0),
    ("04_drive_half", 0.4, 0.5, 0.0),
    ("05_drive_max", 0.4, 1.0, 0.0),
    ("06_detonate_half", 0.4, 0.3, 0.5),
    ("07_detonate_max", 0.4, 0.3, 1.0),
    ("08_destruction", 0.7, 1.0, 1.0),
];

fn main() -> std::io::Result<()> {
    let out_dir = common::out_dir("kick")?;
    let kick = std::cell::RefCell::new(Kick::new(common::SAMPLE_RATE as f32));
    let samples = common::render_single(
        1.0,
        |velocity| kick.borrow_mut().trigger(velocity),
        || kick.borrow_mut().next_sample(0.2, 0.0, 0.0),
    );
    common::write_wav(&out_dir.join("00_single.wav"), &samples)?;
    for &(name, decay, drive, detonate) in PRESETS {
        let kick = std::cell::RefCell::new(Kick::new(common::SAMPLE_RATE as f32));
        let samples = common::render_hits(
            1.5,
            |velocity| kick.borrow_mut().trigger(velocity),
            || kick.borrow_mut().next_sample(decay, drive, detonate),
        );
        let peak = common::write_wav(&out_dir.join(format!("{name}.wav")), &samples)?;
        println!("{name:<20} decay {decay:.2} drive {drive:.2} detonate {detonate:.2}  peak {peak:+.1} dBFS");
    }
    println!("\nWrote {} files to {}", PRESETS.len(), out_dir.display());
    Ok(())
}
