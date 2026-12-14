//! The `rail-magnet` mod (`docs/mods.md`): the rail catch made easier. The
//! game catches a rail only at the one nearest rail point within 300 cm of
//! the board bone, and only inside a capsule along the board (50 cm round,
//! ±120 cm), shrunk to 25 cm and ±57.5 cm just off a rail
//! (`docs/code/rails.md`, *The catch* and *Why some rails are hard to
//! catch*). Failing that catch, the mod tries its own
//! ([`ssx3_rider::board::RailMagnet`], at the seam in `Board::rail_to_catch`),
//! entering the grind by the game's own catch (`Board::catch_rail`) with the
//! board bone moved on to the rail point. It acts through
//! [`Tuning::rail_magnet`], which the race gives the players (and the AI with
//! `ai`) each tick.

use ssx3_rider::board::RailMagnet;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options.
pub const OPTIONS: [ModOption; 10] = [
    ModOption {
        key: "reach",
        label: "Reach",
        about: "The board's catching capsule (its radius and length) times this (the game's 1x: 50 cm round, 120 cm each way along the board).",
        unit: "x",
        kind: OptionKind::Range { min: 1.0, max: 3.0, step: 0.25 },
        default: 1.5,
    },
    ModOption {
        key: "any_rail",
        label: "Any rail in range",
        about: "Try every rail within 300 cm, nearest first, not only the single nearest rail point: a rail beside another can't hide it.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "recover",
        label: "Whole reach off a rail",
        about: "Off a rail the reach stays whole (the game shrinks it to half and regrows it over 0.6 s, so a rail just after another is hard to catch).",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
    ModOption {
        key: "starts",
        label: "Rail starts catch",
        about: "A sphere at each rail's start catches the board on contact, from the snow or the air, travelling into the rail.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "start_radius",
        label: "Start sphere radius",
        about: "The start spheres' radius.",
        unit: "cm",
        kind: OptionKind::Range { min: 50.0, max: 200.0, step: 10.0 },
        default: 100.0,
    },
    ModOption {
        key: "ends",
        label: "Rail ends catch",
        about: "The spheres at the rails' ends too, catching the board travelling back along the rail.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
    ModOption {
        key: "lift",
        label: "Lift from the snow",
        about: "On the snow, a rail up to this far above the board counts as at its height: low rails caught without an ollie.",
        unit: "cm",
        kind: OptionKind::Range { min: 0.0, max: 100.0, step: 5.0 },
        default: 40.0,
    },
    ModOption {
        key: "aim",
        label: "Aim at the next rail",
        about: "Riding off a rail's end, the exit's height is changed (within the limit below) and its direction turned so the jump lands on a rail starting ahead, up to 15 m on: a row of rails taken at any speed.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "aim_limit",
        label: "Aim's limit",
        about: "How much the aim may change the exit's vertical speed: a rail it would take more to reach gets no help.",
        unit: "cm/s",
        kind: OptionKind::Range { min: 200.0, max: 2000.0, step: 100.0 },
        default: 1500.0,
    },
    ModOption {
        key: "ai",
        label: "AI riders too",
        about: "The AI riders catch by the mod too (their lines were made for the game's catch).",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// The catch the run's options ask for.
pub fn magnet(options: &Options) -> RailMagnet {
    let on = |k: &str| options.get(Mod::RailMagnet, k) != 0.0;
    RailMagnet {
        reach: options.get(Mod::RailMagnet, "reach"),
        any_rail: on("any_rail"),
        recover: on("recover"),
        starts: on("starts").then(|| options.get(Mod::RailMagnet, "start_radius")),
        ends: on("ends"),
        lift: options.get(Mod::RailMagnet, "lift"),
        ai: on("ai"),
        aim: on("aim").then(|| options.get(Mod::RailMagnet, "aim_limit")),
        gravity: ssx3_rider::board::Tuning::GAME_GRAVITY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModSet;

    #[test]
    fn off_leaves_the_game_catch_and_on_sets_the_defaults() {
        let o = Options::default();
        assert_eq!(ModSet::default().tuning(&o).rail_magnet, None);
        let m = magnet(&o);
        assert_eq!((m.reach, m.any_rail, m.recover, m.starts, m.ends, m.lift, m.ai, m.aim), (1.5, true, false, Some(100.0), false, 40.0, false, Some(1500.0)));
        assert_eq!(RailMagnet::for_rider(Some(m), false), None);
        assert_eq!(RailMagnet::for_rider(Some(m), true), Some(m));
    }
}
