//! The `carve` mod (`docs/mods.md`): the riding turn's grip raised where the
//! game gives it least. The game turns the board toward its travel and the
//! lean's aim by a grip that grows across the fall line: from the surface's
//! floor (`Surface::grip[1]`, 0.1 on every surface) straight down it to 1
//! across it, or 0.9 × the lean when the lean turns the same way and that is
//! more (`docs/code/physics.md`, step 9). Straight down the fall line, as
//! into most rails, a small correction hardly turns the board. The mod puts
//! its own floor in place of the surface's and multiplies the lean's 0.9,
//! that grip still held to 1. It acts through the board's constants
//! ([`Tuning::turn_grip_floor`], [`Tuning::turn_lean_bite`]), every rider's
//! alike, from the next race.

use ssx3_rider::board::Tuning;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the floor and the small lean's multiplier.
pub const OPTIONS: [ModOption; 2] = [
    ModOption {
        key: "downhill_grip",
        label: "Downhill grip",
        about: "The turn's grip straight down the fall line, in place of the game's 0.1 (across the slope it is 1 either way).",
        unit: "",
        kind: OptionKind::Range { min: 0.1, max: 1.0, step: 0.05 },
        default: 0.6,
    },
    ModOption {
        key: "small_lean",
        label: "Small lean bite",
        about: "The lean's own grip (the game's 0.9 x the lean) times this, held to 1: small leans turn the board more.",
        unit: "x",
        kind: OptionKind::Range { min: 1.0, max: 3.0, step: 0.25 },
        default: 1.5,
    },
];

/// The game's same-way lean factor, which `small_lean` multiplies.
const LEAN_BITE: f32 = 0.9;

/// Sets the turn's grip in `t` from the run's options.
pub fn apply(t: &mut Tuning, options: &Options) {
    t.turn_grip_floor = Some(options.get(Mod::Carve, "downhill_grip"));
    t.turn_lean_bite = LEAN_BITE * options.get(Mod::Carve, "small_lean");
}
