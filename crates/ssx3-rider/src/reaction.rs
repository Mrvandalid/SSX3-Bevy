//! The riders' reactions (`rider_reaction`, `0x115B58`, `docs/code/rails.md`):
//! a gesture on the body's layer 1 after a good landing, a filled meter, the
//! trick level running out, getting up from a crash or the finish. Asked for
//! here (`0x10E028`: a kind, `Rider+0x358`, and the tick it may start from,
//! `+0x354`); the drawing plays it (`ssx3-game`), since whether it may start
//! depends on what the body plays.

use crate::pose::BoneMask;

/// A reaction asked for and not yet started: its kind and the seconds
/// since it was asked. Asking again replaces it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    pub kind: u8,
    pub age: f32,
}

/// Kind 1: the player's landing scored at least [`CHEER_POINTS`], or the
/// finish through to the next heat: anim 0x13B and a voice line (0).
pub const CHEER: u8 = 1;
/// Kind 2: the player's landing raised the Ubers landed (`trick+0x114`):
/// anim 0x13B and a voice line (1).
pub const UBER: u8 = 2;
/// Kind 3: the player's landing paid a combo (`trick+0x134` grew; combos
/// end only in `trick_tick`, so a landing never does): anim 0x13B.
pub const COMBO: u8 = 3;
/// Kind 4: the finish out of the next heat, or the player leaving the crash
/// state on an even tick (`0x12E690`): anim 0x13A.
pub const SHRUG: u8 = 4;
/// Kind 5: a gain filled the meter with no trick level running
/// (`rider_meter_add`); kind 6: the trick level's timer ran out
/// (`rider_meter_tick`). Both anim 0x13E, only while riding with the anim
/// lean under 0.75.
pub const METER: u8 = 5;
pub const LEVEL_OVER: u8 = 6;

/// How long after it's asked a reaction may still start: within 179 ticks.
/// Until the rider is in a state that calls `rider_reaction` with layer 1
/// free it waits; past this it's dropped unplayed.
pub const WINDOW: f32 = 179.0 / 60.0;

/// The points a landing must score for kind 1 (`0x149778`, the table at
/// `0x459EB0`), by the average of the rider's seven stat levels (`0x148950`:
/// each level / 5, summed, / 7, at least 1, [`crate::stats::Stats::average_level`])
/// less one: 3,000 for a new career.
pub const CHEER_POINTS: [u32; 11] = [3000, 5000, 7000, 9000, 12000, 15000, 20000, 25000, 30000, 40000, 50000];

/// Blended in and out (anims 0x13A, 0x13B and 0x13E, records +0x14 and
/// +0x18): from weight 0 to 1 over 0.23 s, and held under (length − time) /
/// 0.33 near the end, where it goes.
pub const FADE_IN: f32 = 0.23;
pub const FADE_OUT: f32 = 0.33;

/// At the finish (state 10, phase 2) reactions start at 0.75 of their rate
/// (the controller's `+0x1C`, copied to the instance's rate).
pub const FINISH_RATE: f32 = 0.75;

/// What a kind plays: its anim's variant records (clip, style mask; records
/// at `0x449560`, each weighted 100; anim 0x13B's clip 26 has the mask
/// 0xFFFFFDFB, leaving out Kaori and Elise), drawn by
/// [`crate::anim::pick_variant`], and the bones it covers: the upper body
/// (the mask `Rider+0x8C8`), or for anim 0x13E the whole body.
pub fn records(kind: u8) -> (&'static [(usize, u32)], BoneMask) {
    match kind {
        CHEER | UBER | COMBO => (&[(23, !0), (24, !0), (25, !0), (26, 0xFFFF_FDFB), (27, !0)], BoneMask::Upper),
        SHRUG => (&[(18, !0), (19, !0), (20, !0), (21, !0), (22, !0)], BoneMask::Upper),
        METER | LEVEL_OVER => (&[(72, !0)], BoneMask::All),
        _ => (&[], BoneMask::All),
    }
}

impl Pending {
    pub fn new(kind: u8) -> Self {
        Pending { kind, age: 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kaori_and_elise_skip_clip_26() {
        // The clips a character's style covers.
        let covered = |kind, character| records(kind).0.iter().filter(|r| r.1 & crate::glance::style(character) != 0).map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(covered(CHEER, 1), vec![23, 24, 25, 27]);
        assert_eq!(covered(UBER, 0), vec![23, 24, 25, 26, 27]);
        assert_eq!(covered(SHRUG, 6), (18..=22).collect::<Vec<_>>());
        assert_eq!(records(METER), (&[(72, !0)][..], BoneMask::All));
    }
}
