//! The `coyote-time` mod (`docs/mods.md`): a late jump forgiven. Riding off
//! a lip, a rollover or a bump with the jump held, the game keeps the
//! crouch on in the air, and letting it go there takes off with no kick
//! (`docs/code/physics.md`, *A late release*). Within the mod's window of
//! the leave, the release gives the game's ollie as it would have come on
//! the snow: worked out from the ground and velocity of the leave, with the
//! crouch as charged at the release, added to the velocity now
//! ([`ssx3_rider::board::CoyoteTime`], at the seam in the air's crouch
//! state). With `buffer`, a jump let go in the air just before a touchdown
//! kicks off the new ground on the first step after it. It acts through
//! [`Tuning::coyote`](ssx3_rider::board::Tuning::coyote), which the race
//! gives the players (and the AI with `ai`) each tick.

use ssx3_rider::board::CoyoteTime;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options.
pub const OPTIONS: [ModOption; 3] = [
    ModOption {
        key: "window",
        label: "Window",
        about: "A jump let go up to this long after the board left the ground (without an ollie) still kicks, as if let go on the snow.",
        unit: "ms",
        kind: OptionKind::Range { min: 0.0, max: 200.0, step: 10.0 },
        default: 100.0,
    },
    ModOption {
        key: "buffer",
        label: "Jump buffer",
        about: "A jump let go in the air up to this long before landing kicks off the landing (0: off, the game's).",
        unit: "ms",
        kind: OptionKind::Range { min: 0.0, max: 200.0, step: 10.0 },
        default: 0.0,
    },
    ModOption {
        key: "ai",
        label: "AI riders too",
        about: "The AI riders get the window (and the buffer) too.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// Milliseconds as the game's 60 Hz ticks, to the nearest.
fn ticks(ms: f32) -> i32 {
    (ms * 60.0 / 1000.0).round() as i32
}

/// The mod as the run's options ask for it.
pub fn coyote(options: &Options) -> CoyoteTime {
    CoyoteTime {
        window: ticks(options.get(Mod::CoyoteTime, "window")),
        buffer: ticks(options.get(Mod::CoyoteTime, "buffer")),
        ai: options.get(Mod::CoyoteTime, "ai") != 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModSet;

    #[test]
    fn off_is_the_game_and_on_takes_the_defaults() {
        let o = Options::default();
        assert_eq!(ModSet::default().tuning(&o).coyote, None);
        let c = coyote(&o);
        assert_eq!((c.window, c.buffer, c.ai), (6, 0, false));
        assert_eq!(CoyoteTime::for_rider(Some(c), false), None);
        assert_eq!(CoyoteTime::for_rider(Some(c), true), Some(c));
        let mut o = Options::default();
        o.set(Mod::CoyoteTime, "buffer", 150.0).unwrap();
        assert_eq!(coyote(&o).buffer, 9);
    }
}
