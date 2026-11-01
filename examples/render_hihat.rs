//! Offline listening test for the Hi-Hat voice, before the GUI exists.
//!
//! `cargo run --release --example render_hihat` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/hihat/`: 4 quarter-note hits at 140 BPM (accent on the first),
//! then the last hit rings out. `*_16ths` files play one bar of 16th notes instead,
//! to hear each hit choke the previous one.

mod common;

use sack_the_drummer::voices::hihat::HiHat;

/// (file name, opening, pitch in semitones, scraping, 16th notes)
const PRESETS: &[(&str, f32, f32, f32, bool)] = &[
    ("01_closed_tight", 0.0, 0.0, 0.0, false),
    ("02_default", 0.2, 0.0, 0.0, false),
    ("03_half_open", 0.5, 0.0, 0.0, false),
    ("04_open", 0.7, 0.0, 0.0, false),
    ("05_pitch_down", 0.3, -12.0, 0.0, false),
    ("06_pitch_up", 0.3, 12.0, 0.0, false),
    ("07_scrape_half", 0.3, 0.0, 0.5, false),
    ("08_scrape_max", 0.3, 0.0, 1.0, false),
    ("09_open_scraped", 0.7, 0.0, 0.8, false),
    ("10_closed_16ths", 0.1, 0.0, 0.0, true),
    ("11_half_open_16ths", 0.45, 0.0, 0.0, true),
];

fn main() -> std::io::Result<()> {
    let out_dir = common::out_dir("hihat")?;
    for &(name, opening, pitch, scraping, sixteenths) in PRESETS {
        let hat = std::cell::RefCell::new(HiHat::new(common::SAMPLE_RATE as f32));
        let trigger = |velocity| hat.borrow_mut().trigger(velocity);
        let next = || hat.borrow_mut().next_sample(opening, pitch, scraping);
        let samples = if sixteenths {
            common::render_sixteenths(1.5, trigger, next)
        } else {
            common::render_hits(1.5, trigger, next)
        };
        let peak = common::write_wav(&out_dir.join(format!("{name}.wav")), &samples)?;
        println!(
            "{name:<20} opening {opening:.2} pitch {pitch:+5.1} scraping {scraping:.2}  peak {peak:+.1} dBFS"
        );
    }
    println!("\nWrote {} files to {}", PRESETS.len(), out_dir.display());
    Ok(())
}
