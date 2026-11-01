//! Offline listening test for the High and Low Tom, before the GUI exists.
//!
//! `cargo run --release --example render_toms` writes mono 48 kHz 16-bit WAV files to
//! `target/renders/high_tom/` and `target/renders/low_tom/`: 4 quarter-note hits at
//! 140 BPM (accent on the first), then the last hit rings out. `toms/` holds a
//! fill alternating both toms in 16th notes.

mod common;

use std::cell::RefCell;

use sack_the_drummer::voices::high_tom::HighTom;
use sack_the_drummer::voices::low_tom::LowTom;

/// (file name, decay, tension, dislocate / sub-mutate)
type Preset = (&'static str, f32, f32, f32);

const HIGH_PRESETS: &[Preset] = &[
    ("01_short", 0.1, 0.5, 0.0),
    ("02_default", 0.4, 0.5, 0.0),
    ("03_long", 0.8, 0.5, 0.0),
    ("04_slack", 0.4, 0.0, 0.0),
    ("05_tight_drop", 0.4, 1.0, 0.0),
    ("06_dislocate_half", 0.4, 0.5, 0.5),
    ("07_dislocate_max", 0.4, 0.5, 1.0),
    ("08_screaming_drop", 0.6, 1.0, 0.8),
];

const LOW_PRESETS: &[Preset] = &[
    ("01_short", 0.1, 0.5, 0.0),
    ("02_default", 0.5, 0.5, 0.0),
    ("03_long_room", 0.9, 0.5, 0.0),
    ("04_slack", 0.5, 0.0, 0.0),
    ("05_tight_focus", 0.5, 1.0, 0.0),
    ("06_sub_mutate_light", 0.5, 0.5, 0.3),
    ("07_sub_mutate_half", 0.5, 0.5, 0.6),
    ("08_sub_mutate_max", 0.5, 0.5, 1.0),
    ("09_industrial_roar", 0.8, 0.8, 1.0),
];

/// Fill patterns: (file name, high params, low params) with the default knobs or
/// the robot-rock style drop.
const FILLS: &[(&str, Preset, Preset)] = &[
    ("01_fill_default", ("", 0.4, 0.5, 0.0), ("", 0.5, 0.5, 0.0)),
    ("02_fill_drop", ("", 0.4, 0.7, 0.0), ("", 0.5, 0.7, 0.0)),
    ("03_fill_mutated", ("", 0.4, 0.7, 0.6), ("", 0.5, 0.7, 0.7)),
];

fn main() -> std::io::Result<()> {
    let dir = common::out_dir("high_tom")?;
    for &(name, decay, tension, dislocate) in HIGH_PRESETS {
        let tom = RefCell::new(HighTom::new(common::SAMPLE_RATE as f32));
        let samples = common::render_hits(
            1.5,
            |velocity| tom.borrow_mut().trigger(velocity),
            || tom.borrow_mut().next_sample(decay, tension, dislocate),
        );
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!(
            "high {name:<20} decay {decay:.2} tension {tension:.2} dislocate {dislocate:.2}  peak {peak:+.1} dBFS"
        );
    }

    let dir = common::out_dir("low_tom")?;
    for &(name, decay, tension, sub_mutate) in LOW_PRESETS {
        let tom = RefCell::new(LowTom::new(common::SAMPLE_RATE as f32));
        let samples = common::render_hits(
            2.0,
            |velocity| tom.borrow_mut().trigger(velocity),
            || tom.borrow_mut().next_sample(decay, tension, sub_mutate),
        );
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!(
            "low  {name:<20} decay {decay:.2} tension {tension:.2} sub-mutate {sub_mutate:.2}  peak {peak:+.1} dBFS"
        );
    }

    // 16th notes: 2 high, 2 low, repeated over the bar.
    let dir = common::out_dir("toms")?;
    for &(name, (_, hd, ht, hx), (_, ld, lt, lx)) in FILLS {
        let high = RefCell::new(HighTom::new(common::SAMPLE_RATE as f32));
        let low = RefCell::new(LowTom::new(common::SAMPLE_RATE as f32));
        let step = RefCell::new(0usize);
        let samples = common::render_sixteenths(
            2.0,
            |velocity| {
                let mut step = step.borrow_mut();
                if *step % 4 < 2 {
                    high.borrow_mut().trigger(velocity);
                } else {
                    low.borrow_mut().trigger(velocity);
                }
                *step += 1;
            },
            || high.borrow_mut().next_sample(hd, ht, hx) + low.borrow_mut().next_sample(ld, lt, lx),
        );
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        println!("fill {name:<20} peak {peak:+.1} dBFS");
    }
    Ok(())
}
