//! Offline listening test for the Ride, before the GUI exists.
//!
//! `cargo run --release --example render_ride` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/ride/`: one accented hit left to ring out, or (`*_quarters`)
//! 4 quarter-note hits at 140 BPM, like a ride pattern, then (`*_choke`)
//! accented hits grabbed by the hand after a while.

mod common;

use std::cell::RefCell;

use sack_the_drummer::voices::ride::Ride;
use sack_the_drummer::voices::GRAB_DEFAULT;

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

/// (file name, decay, dirt, chop, grab after (s), grab velocity, Grab knob)
const CHOKES: &[(&str, f32, f32, f32, f32, f32, f32)] = &[
    ("12_choke_firm", 0.9, 0.2, 0.0, 0.5, 1.0, GRAB_DEFAULT),
    ("13_choke_soft", 0.9, 0.2, 0.0, 0.5, 0.3, GRAB_DEFAULT),
    ("14_choke_early", 0.9, 0.2, 0.0, 0.15, 1.0, GRAB_DEFAULT),
    ("15_choke_dirty", 0.9, 0.8, 0.0, 0.5, 1.0, GRAB_DEFAULT),
    ("16_choke_chopped", 0.9, 0.2, 0.6, 0.5, 1.0, GRAB_DEFAULT),
    ("17_choke_slow_hand", 0.9, 0.2, 0.0, 0.5, 0.7, 0.0),
    ("18_choke_pinch", 0.9, 0.2, 0.0, 0.5, 0.7, 1.0),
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
    for &(name, decay, dirt, chop, grab_s, grab_velocity, grab) in CHOKES {
        let ride = RefCell::new(Ride::new(common::SAMPLE_RATE as f32));
        let trigger = |velocity| ride.borrow_mut().trigger(velocity);
        let choke = || ride.borrow_mut().choke(grab_velocity, grab);
        let next = || ride.borrow_mut().next_sample(decay, dirt, chop);
        let samples = common::render_choked(grab_s, 1.0, trigger, choke, next);
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!("{name:<22} grab after {grab_s:.2} s at {grab_velocity:.1}, Grab {grab:.1}  peak {peak:+.1} dBFS");
    }
    println!("\nWrote {} files to {}", PRESETS.len() + CHOKES.len(), dir.display());
    Ok(())
}
