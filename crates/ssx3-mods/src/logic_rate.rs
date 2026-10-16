//! The `logic-rate` mod (`docs/mods.md`): the riders' motion sampled finer
//! than the game's 60 Hz tick. The tick itself stays the game's (its states,
//! forces, turn, smoothing, counters, AI, scripts, events, random draws,
//! the HUD), and only the integration is refined: the flight and its landing
//! search step at the rate ([`Tuning::flight_step`]) and the riding state's
//! move and ground probe are split into the rate's pieces of the tick
//! ([`Tuning::ground_substeps`]), each per-step factor rescaled to its step.
//! It acts through the board's constants ([`Tuning::logic_rate`]), every
//! rider's alike, from the next race.

use ssx3_rider::board::Tuning;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's option: the rate.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "rate",
    label: "Rate",
    about: "Steps a second the riders' motion is sampled at (the game's 60): the flight and the ground's probe; the rest of each tick stays at 60.",
    unit: "Hz",
    kind: OptionKind::Choice(&[90.0, 120.0, 180.0, 240.0]),
    default: 120.0,
}];

/// Sets the rate in `t` from the run's options.
pub fn apply(t: &mut Tuning, options: &Options) {
    t.logic_rate = options.get(Mod::LogicRate, "rate") as u32;
}
