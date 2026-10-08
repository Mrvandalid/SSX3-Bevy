//! The sound object's categories and mix (`docs/code/sound.md`,
//! *Categories and the mix*): eleven categories, each with a level (the
//! options' sliders), a trim (per front end or race), a fader (the fades
//! and the duck) and an option ramp (the WorldPainter's Mix layer, which
//! picks one of `MIX.INF`'s mixes). A voice's volume is × its category's
//! scalar, the product of the four; category 0's goes to the driver as the
//! master volume.

use ssx3_formats::inf::Section;

/// The categories, by who uses them.
pub mod cat {
    pub const MASTER: usize = 0;
    pub const MUSIC: usize = 1;
    pub const DJ: usize = 2;
    pub const PA: usize = 3;
    /// Rider lines, grunts, the anim markers' sounds.
    pub const CHARACTER: usize = 4;
    /// Collisions, crashes, world sounds, the wind, thunder, the countdown.
    pub const EFFECTS: usize = 5;
    /// The board's loops, takeoffs and landings.
    pub const BOARD: usize = 6;
    /// The world triggers' impact sounds.
    pub const IMPACT: usize = 7;
    /// The peaks' ambient songs.
    pub const AMBIENT: usize = 8;
    /// Boost, trick levels, meters.
    pub const ARCADE: usize = 9;
    /// The announcer.
    pub const ARCADE_SPEECH: usize = 10;
}

/// The race's trims (`sound_set_trims` `0x288A40`, set 1, from the world
/// banks' load `0x285FD0`; gp+0x42C…+0x450 as it writes them): category 0
/// keeps 1.
pub const RACE_TRIMS: [f32; 11] = [1.0, 1.0, 0.55, 0.43, 0.8, 0.8, 0.75, 0.8, 0.5, 0.75, 0.75];

/// Category 4's ten sub-trims in a race, by character slot (gp+0x454…).
pub const RACE_CHARACTER_TRIMS: [f32; 10] = [0.9, 0.9, 0.9, 0.9, 0.8, 0.85, 0.9, 1.0, 1.0, 0.95];

/// The level every category starts at: the master's (`0x49E408`, set by
/// the sound object's constructor `0x284990`) and preset 0's, which the
/// options' defaults (`0x14F458`: every slider at 10 of 11, the arcade and
/// the DJ on) leave as they are.
pub const DEFAULT_LEVEL: f32 = 0.909_090_94;

/// A `MIX.INF` mix (`mix_load_config` `0x287CF0`): MUSIC, DJ, PA,
/// CHARACTER, BOARD, COLLISION, AMBIENT, ARCADESFX, ARCADESPEECH (0–100,
/// −1 keeps the level), then TIME in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixRecord {
    pub levels: [i32; 9],
    pub time: f32,
}

/// The categories a mix's nine levels go to, in `MIX.INF`'s order
/// (`mix_apply` `0x2880D8`; category 5 isn't mixed).
const MIX_CATEGORIES: [usize; 9] = [1, 2, 3, 4, 6, 7, 8, 9, 10];

/// The mix's state.
#[derive(Debug, Clone, PartialEq)]
pub struct Mix {
    /// `+0x62BC` + 16 × cat: the level (0–1).
    level: [f32; 11],
    /// The trims (`+4` is level × trim).
    trim: [f32; 11],
    /// `+0x6394` the faders.
    fader: [f32; 11],
    /// `+0x63E4` the option ramps, `+0x6440` their targets, `+0x6414`
    /// their steps per audio frame; `+0x6410` ramping.
    ramp: [f32; 11],
    target: [f32; 11],
    step: [f32; 11],
    ramping: bool,
    /// `+0x646C` the mix applied (−1 none yet).
    current: i32,
    pub mixes: Vec<MixRecord>,
}

impl Default for Mix {
    fn default() -> Self {
        Mix {
            level: [DEFAULT_LEVEL; 11],
            trim: RACE_TRIMS,
            fader: [1.0; 11],
            ramp: [1.0; 11],
            target: [1.0; 11],
            step: [0.0; 11],
            ramping: false,
            current: -1,
            mixes: Vec::new(),
        }
    }
}

impl Mix {
    /// The race's mix: every level at the options' default, the race's
    /// trims, `MIX.INF`'s mixes.
    pub fn race(mix_inf: &[Section]) -> Self {
        Mix { mixes: load_mixes(mix_inf), ..Mix::default() }
    }

    /// A category's scalar (`sound_mix_scalar` `0x287690`: `+0xC`): level
    /// (clamped to 0–1) × trim × fader × ramp.
    pub fn scalar(&self, c: usize) -> f32 {
        self.level[c].clamp(0.0, 1.0) * self.trim[c] * self.fader[c] * self.ramp[c]
    }

    /// The driver's master volume (0–127): category 0's scalar × 127
    /// (`sound_set_category_level`, `0x3B7CB0`).
    pub fn master(&self) -> u8 {
        (self.scalar(cat::MASTER) * 127.0) as i32 as u8
    }

    /// The mix in use (−1 none yet).
    pub fn current(&self) -> i32 {
        self.current
    }

    /// `mix_apply` (`0x2880D8`): a mix by its index (negative counts as 0),
    /// unless it's the one applied. Its levels × 0.01 become the option
    /// ramps' targets (−1 keeps the current or pending target), reached at
    /// once with TIME 0, else stepped (target − now) / TIME / 60 each audio
    /// frame.
    pub fn apply(&mut self, index: i32) {
        let index = index.max(0);
        if index == self.current {
            return;
        }
        self.current = index;
        let Some(m) = self.mixes.get(index as usize).copied() else { return };
        let levels: Vec<f32> = MIX_CATEGORIES.iter().zip(m.levels).map(|(&c, l)| self.mix_level(c, l)).collect();
        if m.time == 0.0 {
            for (&c, l) in MIX_CATEGORIES.iter().zip(levels) {
                self.ramp[c] = l;
            }
        } else {
            for ((&c, l), raw) in MIX_CATEGORIES.iter().zip(levels).zip(m.levels) {
                self.target[c] = l;
                if l == self.ramp[c] {
                    self.step[c] = 0.0;
                } else if raw != -1 {
                    self.step[c] = (l - self.ramp[c]) / m.time * (1.0 / 60.0);
                }
            }
            self.ramping = true;
        }
    }

    /// `mix_level` (`0x288098`): a mix's level × 0.01, or for −1 the
    /// category's ramp (or its target while ramping).
    fn mix_level(&self, c: usize, level: i32) -> f32 {
        if level >= 0 {
            level as f32 * 0.01
        } else if self.ramping {
            self.target[c]
        } else {
            self.ramp[c]
        }
    }

    /// One audio frame (`mix_option_ramp_tick` `0x288520`): each moving
    /// ramp steps toward its target and stops there.
    pub fn tick(&mut self) {
        if !self.ramping {
            return;
        }
        self.ramping = false;
        for c in 0..11 {
            if self.step[c] == 0.0 {
                continue;
            }
            self.ramp[c] += self.step[c];
            let reached = if self.step[c] < 0.0 { self.ramp[c] <= self.target[c] } else { self.target[c] <= self.ramp[c] };
            if reached {
                self.ramp[c] = self.target[c];
                self.step[c] = 0.0;
            } else {
                self.ramping = true;
            }
        }
    }
}

/// `MIX.INF`'s `[Mix n]` sections in order, at most 25.
pub fn load_mixes(sections: &[Section]) -> Vec<MixRecord> {
    const KEYS: [&str; 9] = ["MUSIC", "DJ", "PA", "CHARACTER", "BOARD", "COLLISION", "AMBIENT", "ARCADESFX", "ARCADESPEECH"];
    sections
        .iter()
        .filter(|s| s.name.starts_with("Mix"))
        .take(25)
        .map(|s| MixRecord { levels: KEYS.map(|k| s.int(k).unwrap_or(-1)), time: s.int("TIME").unwrap_or(0) as f32 * 0.001 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mixes() -> Vec<MixRecord> {
        let text = "[Mix 0]\nMUSIC = 100\nDJ = 100\nPA = 100\nCHARACTER = 100\nBOARD = 100\nCOLLISION = 100\nAMBIENT = 100\nARCADESFX = 100\nARCADESPEECH = 100\nTIME = 3000\n[Mix 1]\nMUSIC = 100\nDJ = 70\nPA = 70\nCHARACTER = 70\nBOARD = 70\nCOLLISION = 70\nAMBIENT = 100\nARCADESFX = 70\nARCADESPEECH = 70\nTIME = 3000\n";
        load_mixes(&ssx3_formats::inf::parse(text))
    }

    #[test]
    fn scalars_are_level_trim_fader_ramp() {
        let m = Mix::default();
        assert!((m.scalar(cat::BOARD) - DEFAULT_LEVEL * 0.75).abs() < 1e-6);
        assert_eq!(m.master(), 115);
    }

    /// Mix 1 brings the board to 0.7 over 3 s of audio frames (180 at 60).
    #[test]
    fn a_mix_ramps_over_its_time() {
        let mut m = Mix { mixes: mixes(), ..Mix::default() };
        m.apply(0);
        assert_eq!(m.current(), 0);
        m.apply(1);
        for _ in 0..90 {
            m.tick();
        }
        assert!((m.ramp[cat::BOARD] - 0.85).abs() < 1e-3, "{}", m.ramp[cat::BOARD]);
        assert_eq!(m.ramp[cat::MUSIC], 1.0);
        for _ in 0..100 {
            m.tick();
        }
        assert_eq!((m.ramp[cat::BOARD], m.ramping), (0.7, false));
        // The effects (category 5) are never mixed.
        assert_eq!(m.ramp[cat::EFFECTS], 1.0);
    }
}
