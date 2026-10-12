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
/// banks' load `0x285FD0`; gp+0x42C…+0x450 as it writes them, the
/// executable's words gp−0x4618…gp−0x4600): category 0 keeps 1.
pub const RACE_TRIMS: [f32; 11] = [1.0, 1.0, 0.55, 0.429_999_98, 0.799_999_95, 0.799_999_95, 0.75, 0.799_999_95, 0.5, 0.75, 0.75];

/// Category 4's ten sub-trims in a race, by character slot (gp+0x454…).
pub const RACE_CHARACTER_TRIMS: [f32; 10] = [0.9, 0.9, 0.9, 0.9, 0.799_999_95, 0.849_999_96, 0.9, 1.0, 1.0, 0.95];

/// The front end's trims (`sound_set_trims` set 0, from `audio_fe_enter`
/// `0x285CD8`): every category 1 but the characters' (4), 0.599_999_96
/// (gp−0x4618); category 4's sub-trims all 1.
pub const FE_TRIMS: [f32; 11] = [1.0, 1.0, 1.0, 1.0, 0.599_999_96, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];

/// The level every category starts at: the master's (`0x49E408`, set by
/// the sound object's constructor `0x284990`) and preset 0's, which the
/// options' defaults (`0x14F458`: every slider at 10 of 11, the arcade and
/// the DJ on) leave as they are.
pub const DEFAULT_LEVEL: f32 = 0.909_090_94;

/// `options_volume_to_level` (`0x287100`): a slider's 0–11 × 1/11
/// (gp−0x4634), clamped to 0–1.
pub fn volume_level(v: u32) -> f32 {
    (v as i32 as f32 * f32::from_bits(0x3DBA_2E8C)).clamp(0.0, 1.0)
}

/// The options word's sound settings as a new game has them
/// (`options_defaults_audio`, `0x14F458`: every slider 10, the arcade sounds
/// and the DJ on, bit 18 stereo).
pub const OPTIONS_AUDIO_DEFAULTS: u32 = 0x7_0AAA;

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
    /// The trims (`+4` is level × trim), and category 4's by character
    /// slot.
    trim: [f32; 11],
    character_trim: [f32; 10],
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
    /// The fade (`+0x63C0` on, `+0x63C4` its mask, `+0x63C8` its step per
    /// audio frame, `+0x63CC` its target, `+0x63D0` the one value it moves,
    /// 1 at first).
    fading: bool,
    fade_mask: u32,
    fade_step: f32,
    fade_target: f32,
    fade_value: f32,
    /// The duck (`+0x63D4` its kind, 3 none or released; `+0x63D8` its
    /// level; `+0x63DC` on; `+0x63E0` the speech stream seen sounding).
    duck_kind: i32,
    duck_level: f32,
    ducked: bool,
    duck_seen: bool,
    /// `+0x62B8` the DJ on, `+0x62B4` the arcade sounds on (the options'
    /// defaults: both).
    dj: bool,
    arcade: bool,
}

/// The categories a fade's mask names (`mix_fade`'s bits, in order): 1
/// music, 2 effects, 4 characters, 8 DJ, 0x10 ambient, 0x20 board, 0x40
/// impacts, 0x80 PA, 0x100 arcade effects, 0x200 announcer.
const FADE_BITS: [(u32, usize); 10] = [(1, 1), (2, 5), (4, 4), (8, 2), (0x10, 8), (0x20, 6), (0x40, 7), (0x80, 3), (0x100, 9), (0x200, 10)];

/// What a fade's step is per audio frame of its time (gp−0x4628,
/// `0x49E448`: 1/60).
const FADE_FRAME: f32 = f32::from_bits(0x3C88_8889);

/// `mix_duck_mask` (`0x2848C8`): kind 0's categories, everything but the
/// voices (music, effects, ambient, board, impacts, arcade effects); none
/// for any other kind.
pub fn duck_mask(kind: i32) -> u32 {
    if kind == 0 { 0x173 } else { 0 }
}

impl Default for Mix {
    fn default() -> Self {
        Mix {
            level: [DEFAULT_LEVEL; 11],
            trim: RACE_TRIMS,
            character_trim: RACE_CHARACTER_TRIMS,
            fader: [1.0; 11],
            ramp: [1.0; 11],
            target: [1.0; 11],
            step: [0.0; 11],
            ramping: false,
            current: -1,
            mixes: Vec::new(),
            fading: false,
            fade_mask: 0,
            fade_step: 0.0,
            fade_target: 0.0,
            fade_value: 1.0,
            duck_kind: 3,
            duck_level: 1.0,
            ducked: false,
            duck_seen: false,
            dj: true,
            arcade: true,
        }
    }
}

impl Mix {
    /// The race's mix: every level at the options' default, the race's
    /// trims, `MIX.INF`'s mixes.
    pub fn race(mix_inf: &[Section]) -> Self {
        Mix { mixes: load_mixes(mix_inf), ..Mix::default() }
    }

    /// The front end's mix: every level at the options' default, the front
    /// end's trims ([`FE_TRIMS`]).
    pub fn front_end() -> Self {
        Mix { trim: FE_TRIMS, character_trim: [1.0; 10], ..Mix::default() }
    }

    /// The options' sound settings applied, as the options overlay's setup
    /// and changes do (`0x1F91D0`, `0x1FA280`) in their order: the music
    /// slider (`options_set_music_volume`, `0x287138`: categories 1 and 8,
    /// and 2 while the DJ is on and the radio mode isn't 2), the effects
    /// (`options_set_sfx_volume`, `0x2871B0`: 5, 3, 6, 7, and 9 and 10
    /// while the arcade sounds are on), the speech (`0x287248`: 4), the DJ
    /// switch (`options_set_dj`, `0x287280`: category 2 the music's level,
    /// or 0 when off or in radio modes 2 and 3) and the arcade switch
    /// (`options_set_arcade`, `0x2872F8`: 9 and 10 the effects' level or
    /// 0). `word` is the options word (`0x535010`): bits 0–3 music, 4–7
    /// speech, 8–11 effects, 16 arcade, 17 the DJ.
    pub fn apply_options(&mut self, word: u32, radio_mode: u32) {
        let music = volume_level(word & 0xF);
        for c in [cat::MUSIC, cat::AMBIENT] {
            self.level[c] = music;
        }
        if self.dj && radio_mode != 2 {
            self.level[cat::DJ] = music;
        }
        let effects = volume_level((word >> 8) & 0xF);
        for c in [cat::EFFECTS, cat::PA, cat::BOARD, cat::IMPACT] {
            self.level[c] = effects;
        }
        if self.arcade {
            self.level[cat::ARCADE] = effects;
            self.level[cat::ARCADE_SPEECH] = effects;
        }
        self.level[cat::CHARACTER] = volume_level((word >> 4) & 0xF);
        self.dj = word & (1 << 17) != 0 && radio_mode != 2 && radio_mode != 3;
        self.level[cat::DJ] = if self.dj { self.level[cat::MUSIC] } else { 0.0 };
        self.arcade = word & (1 << 16) != 0;
        let arcade = if self.arcade { effects } else { 0.0 };
        self.level[cat::ARCADE] = arcade;
        self.level[cat::ARCADE_SPEECH] = arcade;
    }

    /// A category's scalar (`sound_mix_scalar` `0x287690`: `+0xC`): level
    /// (clamped to 0–1) × trim × fader × ramp.
    pub fn scalar(&self, c: usize) -> f32 {
        self.level[c].clamp(0.0, 1.0) * self.trim[c] * self.fader[c] * self.ramp[c]
    }

    /// `sound_mix_scalar` (`0x287690`) with a sub-index: category 4 with a
    /// character slot below 10 has the slot's own scalar (`+0x636C` + 4 ×
    /// slot: category 4's × the slot's trim, [`RACE_CHARACTER_TRIMS`]);
    /// anything else the category's.
    pub fn scalar_for(&self, c: usize, sub: i32) -> f32 {
        if c == cat::CHARACTER && (0..10).contains(&sub) { self.scalar(c) * RACE_CHARACTER_TRIMS[sub as usize] } else { self.scalar(c) }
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

impl Mix {
    /// A category's fader (`+0x6394` + 4 × cat).
    pub fn fader(&self, c: usize) -> f32 {
        self.fader[c]
    }

    fn set_faders(&mut self, mask: u32, v: f32) {
        for (bit, c) in FADE_BITS {
            if mask & bit != 0 {
                self.fader[c] = v;
            }
        }
    }

    /// `mix_fade` (`0x287738(level, time, sound, mask)`): with no time the
    /// mask's faders are set at once; otherwise the fade's one value is to
    /// move to the level, (level − value) / time × 1/60 an audio frame,
    /// carrying the mask's faders with it ([`Mix::fade_tick`]).
    pub fn fade(&mut self, level: f32, time: f32, mask: u32) {
        if time == 0.0 {
            self.set_faders(mask, level);
        } else {
            self.fade_mask = mask;
            self.fade_target = level;
            self.fade_step = (level - self.fade_value) / time * FADE_FRAME;
            if self.fade_step != 0.0 {
                self.fading = true;
            }
        }
    }

    /// `mix_fade_tick` (`0x287970`, each audio frame): the fade's value
    /// steps, stopping at its target, and every fader of its mask takes it.
    pub fn fade_tick(&mut self) {
        if !self.fading {
            return;
        }
        self.fade_value += self.fade_step;
        let past = if self.fade_step < 0.0 { self.fade_value < self.fade_target } else { self.fade_target < self.fade_value };
        if past {
            self.fade_value = self.fade_target;
            self.fading = false;
        }
        self.set_faders(self.fade_mask, self.fade_value);
    }

    /// `mix_duck` (`0x287C28(time, level, sound, kind)`): kind 3 releases a
    /// duck that is on (its mask's faders back to 1 over `time`); any other
    /// kind, with none on, fades its mask ([`duck_mask`]) to `level` over
    /// `time`.
    pub fn duck(&mut self, time: f32, level: f32, kind: i32) {
        if kind == 3 {
            if self.ducked {
                self.fade(1.0, time, duck_mask(self.duck_kind));
                (self.duck_level, self.duck_kind, self.ducked) = (level, 3, false);
            }
        } else if !self.ducked {
            self.fade(level, time, duck_mask(kind));
            (self.duck_kind, self.ducked, self.duck_level, self.duck_seen) = (kind, true, level, false);
        }
    }

    /// The duck's release in the audio frame (`audio_tick` `0x285920`):
    /// while a duck isn't released, once the speech stream has been seen
    /// sounding, its stopping lets the duck go over half a second.
    pub fn duck_tick(&mut self, speech_sounding: bool) {
        if self.duck_kind == 3 {
            return;
        }
        if !self.duck_seen {
            self.duck_seen = speech_sounding;
        } else if !speech_sounding {
            self.duck(0.5, 1.0, 3);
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
    fn the_options_defaults_leave_every_level_at_ten_elevenths() {
        let mut m = Mix::default();
        m.apply_options(0x1208_0000 | OPTIONS_AUDIO_DEFAULTS, 0);
        assert_eq!(m, Mix::default());
        // The music at 0, the DJ off: categories 1, 8 and 2 silent; the
        // arcade sounds off: 9 and 10.
        m.apply_options(0x7_0AA0 & !(3 << 16), 0);
        for c in [cat::MUSIC, cat::AMBIENT, cat::DJ, cat::ARCADE, cat::ARCADE_SPEECH] {
            assert_eq!(m.scalar(c), 0.0, "{c}");
        }
        assert_eq!(m.level[cat::EFFECTS], DEFAULT_LEVEL);
        assert_eq!(volume_level(11), 1.0);
    }

    #[test]
    fn scalars_are_level_trim_fader_ramp() {
        let m = Mix::default();
        assert!((m.scalar(cat::BOARD) - DEFAULT_LEVEL * 0.75).abs() < 1e-6);
        assert_eq!(m.master(), 115);
    }

    /// A DJ line's duck: everything but the voices down to 0.65 over a
    /// second, back to 1 over half a second once the speech has sounded
    /// and stopped.
    #[test]
    fn the_duck_comes_and_goes() {
        let mut m = Mix::default();
        m.duck(f32::from_bits(0x3F7F_F99C), f32::from_bits(0x3F26_665C), 0);
        for _ in 0..30 {
            m.fade_tick();
        }
        assert!((m.fader(cat::MUSIC) - 0.825).abs() < 0.01, "{}", m.fader(cat::MUSIC));
        assert_eq!((m.fader(cat::DJ), m.fader(cat::CHARACTER)), (1.0, 1.0));
        for _ in 0..40 {
            m.fade_tick();
        }
        assert_eq!(m.fader(cat::BOARD), f32::from_bits(0x3F26_665C));
        // A second duck while on does nothing; the release waits for the
        // speech to be seen sounding, then stopping.
        m.duck(1.0, 0.1, 0);
        m.duck_tick(false);
        m.duck_tick(true);
        assert_eq!(m.fader(cat::EFFECTS), f32::from_bits(0x3F26_665C));
        m.duck_tick(false);
        for _ in 0..31 {
            m.fade_tick();
        }
        assert_eq!((m.fader(cat::MUSIC), m.fader(cat::ARCADE)), (1.0, 1.0));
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
