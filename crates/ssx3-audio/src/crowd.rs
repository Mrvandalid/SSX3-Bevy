//! The crowd's cheers, falls and anticipation (`docs/code/sound.md`, *The
//! crowd*): MIDI sequences (`.eam`, played by the library's sequencer,
//! [`crate::seq`]) on the CROWD bank, started on a view's crowd instance
//! ([`Crowd`]) at the blend of its CROWD volumes, and the bend of the
//! instance's voices while a cheer's or fall's ATTACK + DECAY runs.
//!
//! The cues come from the focused rider of the instance's view: a landing's
//! meter gain (`sound_landing`, `0x2945F8`) picks TRICK1–3 or ends the
//! anticipation; a crash's severity (`crowd_crash_reaction`, `0x295F18`)
//! FALL1–3 or the same end; a takeoff with more than 2 s of predicted air
//! (`takeoff_cue`, `0x2943A0`) asks for the anticipation, which starts once
//! the level function (`0x290CF8`) gives a level and plays ANTICIPATE1–3.

use std::sync::Arc;

use ssx3_formats::eam::Eam;
use ssx3_formats::inf::{self, Section};

use crate::wtrig::{CAT_TRIGGER, CROWD_BANK, Crowd, Player, V3};

/// A level's sequences and its bend (`crowd_create`'s level records,
/// 0x54 bytes from the crowd manager's `+0x1C`).
#[derive(Debug, Clone, Default)]
pub struct Level {
    /// TRICKn (`+0x00`), FALLn (`+0x18`), ANTICIPATEn (`+0x30`): up to five
    /// sequences each (`0x2A4950`), one picked at random to play.
    pub trick: Vec<Arc<Eam>>,
    pub fall: Vec<Arc<Eam>>,
    pub anticipate: Vec<Arc<Eam>>,
    /// ATTACKn and DECAYn (`+0x48`, `+0x4C`, s) and MAXBENDn (`+0x50`, bend
    /// steps above 64).
    pub attack: f32,
    pub decay: f32,
    pub max_bend: f32,
}

/// The three levels (1–3 in `CROWD.INF`'s keys).
#[derive(Debug, Clone, Default)]
pub struct Levels(pub [Level; 3]);

/// Keys and their lists, each with up to this many sequences.
const LIST: usize = 5;

impl Levels {
    /// `crowd_create` (`0x2A6AA0`) → `crowd_load_levels` (`0x2A6D68`):
    /// `CROWD.INF`'s `GLOBAL` section, then the track's when there is one
    /// (all empty on the disc): each line's key, without case, names a
    /// level's list (a string: the file loaded, kept if it loads and the
    /// list has room) or value (a float, `atof`).
    pub fn load(sections: &[Section], track: Option<&str>, mut load: impl FnMut(&str) -> Option<Eam>) -> Levels {
        let mut levels = Levels::default();
        let names = std::iter::once("GLOBAL").chain(track);
        for section in names.filter_map(|n| inf::section(sections, n)) {
            for (key, value) in &section.entries {
                let key = key.to_ascii_uppercase();
                let Some((name, n)) = key.char_indices().find(|(_, c)| c.is_ascii_digit()).map(|(i, _)| key.split_at(i)) else { continue };
                let Some(l) = (match n {
                    "1" => Some(0),
                    "2" => Some(1),
                    "3" => Some(2),
                    _ => None,
                })
                .map(|k| &mut levels.0[k]) else {
                    continue;
                };
                let list = match name {
                    "TRICK" => &mut l.trick,
                    "FALL" => &mut l.fall,
                    "ANTICIPATE" => &mut l.anticipate,
                    "ATTACK" => {
                        l.attack = inf::atof(value);
                        continue;
                    }
                    "DECAY" => {
                        l.decay = inf::atof(value);
                        continue;
                    }
                    "MAXBEND" => {
                        l.max_bend = inf::atof(value);
                        continue;
                    }
                    _ => continue,
                };
                if list.len() < LIST
                    && let Some(e) = load(value)
                {
                    list.push(Arc::new(e));
                }
            }
        }
        levels
    }
}

/// A sequence for the player to start (`0x2A8178` then `0x2A83E0`): on the
/// instance's bank (CROWD), at its volume and mix scalar, at its place
/// (followed) unattenuated, for its view. A placed request starts at level 0
/// (byte 0 of the request), the voice's 3D update sets it.
#[derive(Debug, Clone)]
pub struct SequenceStart {
    pub seq: Arc<Eam>,
    pub bank: u32,
    pub volume: i32,
    pub cat: usize,
    pub at: V3,
    pub view: usize,
}

/// `0x2A49C8`: one of a list at random (`rand_clock` modulo the count,
/// unsigned); none from an empty list, which draws nothing.
fn pick(list: &[Arc<Eam>], p: &mut impl Player) -> Option<Arc<Eam>> {
    if list.is_empty() {
        return None;
    }
    let k = p.rand() as usize % list.len();
    Some(list[k].clone())
}

/// The anticipation's level function (the sound object's vtable `+0x14`,
/// `0x290CF8`) for the focused rider: in the air (physics mode 1), with the
/// air time left (the predictor's time − its time now when it has an
/// answer, 1 or 3; else 4 s) at most 3 s and the jump's points
/// (`trick+0x14`, which `trick_tick` copies for the focused rider each tick,
/// `0x290C80` → the sound object's `+0x6074` + 4 × view) above 0: below
/// 0.25 level 0, below 0.5 level 1, else 2. Otherwise 3, none yet.
pub fn anticipation_level(in_air: bool, answered: bool, time: f32, now: f32, points: f32) -> usize {
    if !in_air {
        return 3;
    }
    let left = if answered { time - now } else { 4.0 };
    if left <= 3.0 && points > 0.0 {
        if points < 0.25 {
            0
        } else if points < 0.5 {
            1
        } else {
            2
        }
    } else {
        3
    }
}

/// The cheer by a landing's meter gain (`sound_landing`): ≤ 0 none (the
/// anticipation's end), below 0.25 level 0, below 0.65 (`0x49E4C4`) 1,
/// else 2. A fall's by |a crash's severity| alike (`crowd_crash_reaction`,
/// its 0.65 at `0x49E4C8`).
pub fn cue_level(x: f32) -> Option<usize> {
    if x <= 0.0 {
        None
    } else if x < 0.25 {
        Some(0)
    } else if x < 0.65 {
        Some(1)
    } else {
        Some(2)
    }
}

impl Crowd {
    /// `crowd_instance_cheer` (`0x2A61C8`): TRICKn.
    pub fn cheer(&mut self, level: usize, levels: &Levels, p: &mut impl Player) {
        self.react(level, false, levels, p);
    }

    /// `crowd_instance_fall` (`0x2A6370`): FALLn.
    pub fn fall(&mut self, level: usize, levels: &Levels, p: &mut impl Player) {
        self.react(level, true, levels, p);
    }

    /// The last sequence stopped; with sources, the level and its ATTACK +
    /// DECAY taken, and a sequence of its list started at the instance's
    /// volume (last update's), place and view; the cue its level + 1 (a
    /// fall's !level).
    fn react(&mut self, level: usize, fall: bool, levels: &Levels, p: &mut impl Player) {
        self.stop_sequence(p);
        if self.count() == 0 {
            return;
        }
        let Some(l) = levels.0.get(level) else { return };
        self.level = level;
        self.bend_left = l.attack + l.decay;
        if let Some(seq) = pick(if fall { &l.fall } else { &l.trick }, p) {
            self.sequence = p.start_sequence(SequenceStart { seq, bank: CROWD_BANK, volume: self.volume, cat: CAT_TRIGGER, at: self.at, view: self.view });
            self.cue = if fall { !(level as i32) } else { level as i32 + 1 };
        }
    }

    /// `0x2A6570`: the bend cut to 0.25 s, the anticipation off, the
    /// sequence stopped (`0x2AD318` with no fade time: `voice_pause`, its
    /// level to −1 over 25 ticks).
    fn stop_sequence(&mut self, p: &mut impl Player) {
        if self.bend_left > 0.25 {
            self.bend_left = 0.25;
        }
        self.anticipation = 0;
        if let Some(v) = self.sequence.take() {
            p.stop(v);
        }
    }

    /// `crowd_instance_anticipate` (`0x2A6518`): asked for, unless it is.
    pub fn anticipate(&mut self) {
        if self.anticipation == 0 {
            self.anticipation = 1;
        }
    }

    /// `crowd_instance_anticipate_end` (`0x2A6530`): one playing stopped;
    /// off either way.
    pub fn anticipate_end(&mut self, p: &mut impl Player) {
        if self.anticipation == 2 {
            self.stop_sequence(p);
        }
        self.anticipation = 0;
    }

    /// `sound_emitter_update`'s sequences, after the voices (with sources):
    /// asked for, the anticipation's level (the cue takes 1 or 2), and with
    /// one (not 3) the last sequence stopped and ANTICIPATEn started at the
    /// blend's volume × the scale (0x1000: the level function sets neither
    /// its pitch nor its scale); then the sequence playing follows the blend
    /// (the anticipation's at the pitch, 0x1000, and the scale), and one
    /// ended stops (the cue cleared).
    pub(crate) fn sequences(&mut self, levels: &Levels, at: V3, volume: i32, p: &mut impl Player) {
        let (pitch, scale) = (0x1000, 0x1000);
        if self.anticipation != 0 {
            let level = p.anticipation(self.view);
            if level == 1 || level == 2 {
                self.cue = level as i32;
            }
            if self.anticipation == 1 && level != 3 {
                self.stop_sequence(p);
                if let Some(seq) = levels.0.get(level).and_then(|l| pick(&l.anticipate, p)) {
                    self.sequence = p.start_sequence(SequenceStart { seq, bank: CROWD_BANK, volume: (volume * scale) >> 12, cat: CAT_TRIGGER, at, view: self.view });
                    if self.sequence.is_none() {
                        return;
                    }
                    self.anticipation = 2;
                }
            }
        }
        let Some(v) = self.sequence else { return };
        if !p.playing(v) {
            self.stop_sequence(p);
            self.cue = 0;
            return;
        }
        let mut volume = volume;
        if self.anticipation == 2 {
            p.set_pitch(v, pitch);
            volume = (volume * scale) >> 12;
        }
        p.set_volume(v, volume);
        p.place(v, at);
    }

    /// The voices' callback (`0x4A3098` → `0x2A74D0` → `0x2A65D8`), run on
    /// each of the instance's voices every tick before its 3D update: while
    /// the cheer's time left is above 0 it falls by the tick (once a voice,
    /// so faster with more voices), and the voice's bend is 64 + MAXBEND ×
    /// the share of the ATTACK done (the time left above the DECAY) or of the
    /// DECAY left, truncated; 64 once it's out.
    pub fn bend_voices(&mut self, dt: f32, levels: &Levels, p: &mut impl Player) {
        if dt <= 0.0 {
            return;
        }
        for k in 0..self.voices.len() {
            let Some(v) = self.voices[k].voice else { continue };
            if self.bend_left <= 0.0 {
                continue;
            }
            self.bend_left -= dt;
            let t = self.bend_left;
            let Some(l) = levels.0.get(self.level) else { continue };
            let bend = if l.decay < t {
                (l.max_bend * (l.attack - (t - l.decay))) / l.attack
            } else if t > 0.0 {
                (l.max_bend * t) / l.decay
            } else {
                0.0
            };
            p.bend(v, bend as i32 + 0x40);
        }
    }

    /// `sound_emitter_state` (`0x2A74F0`): the cue (`+0x18C`), which sets
    /// how fast the crowds' camera flashes come (`ssx3_script::crowd`).
    pub fn emitter_state(&self) -> i32 {
        self.cue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wtrig::Start;
    use ssx3_formats::eam::{Kind, Record};

    /// A player that logs: started sounds and sequences, stops, bends,
    /// volumes; the anticipation's level as set.
    #[derive(Default)]
    struct Log {
        started: usize,
        sequences: Vec<SequenceStart>,
        stopped: Vec<u32>,
        bends: Vec<(u32, i32)>,
        volumes: Vec<(u32, i32)>,
        level: usize,
    }

    impl Player for Log {
        fn start(&mut self, _: Start) -> Option<u32> {
            self.started += 1;
            Some(self.started as u32)
        }
        fn playing(&self, v: u32) -> bool {
            !self.stopped.contains(&v)
        }
        fn set_volume(&mut self, v: u32, volume: i32) {
            self.volumes.push((v, volume));
        }
        fn place(&mut self, _: u32, _: V3) {}
        fn stop(&mut self, v: u32) {
            self.stopped.push(v);
        }
        fn zone_bank(&mut self, _: &str) -> bool {
            false
        }
        fn pa_line(&mut self, _: usize) -> bool {
            true
        }
        fn focus_view(&self) -> usize {
            0
        }
        fn rand(&mut self) -> u32 {
            7
        }
        fn start_sequence(&mut self, s: SequenceStart) -> Option<u32> {
            self.sequences.push(s);
            Some(100 + self.sequences.len() as u32)
        }
        fn set_pitch(&mut self, _: u32, _: i32) {}
        fn bend(&mut self, v: u32, bend: i32) {
            self.bends.push((v, bend));
        }
        fn anticipation(&self, _: usize) -> usize {
            self.level
        }
    }

    fn eam(program: u8) -> Eam {
        Eam { records: vec![Record { kind: Kind::Program { channel: 0, program }, wait: 0 }, Record { kind: Kind::End, wait: 0 }] }
    }

    /// `CROWD.INF`'s `GLOBAL` section, as the disc has it.
    fn levels() -> Levels {
        let text = "[GLOBAL]\nTRICK1 = \"|data\\audio\\Cheer10.eam\"\nTRICK2 = \"|data\\audio\\Cheer20.eam\"\nTRICK3 = \"|data\\audio\\Cheer30.eam\"\nFALL1 = \"|data\\audio\\Ahh10.eam\"\nFALL2 = \"|data\\audio\\Ahh20.eam\"\nFALL3 = \"|data\\audio\\Ahh30.eam\"\nANTICIPATE1 = \"|data\\audio\\Anticipation10.eam\"\nANTICIPATE2 = \"|data\\audio\\Anticipation20.eam\"\nANTICIPATE3 = \"|data\\audio\\Anticipation30.eam\"\nATTACK1 = 1.0\nDECAY1 = 4.0\nMAXBEND1 = 32.0\nATTACK2 = 1.0\nDECAY2 = 4.0\nMAXBEND2 = 32.0\nATTACK3 = 1.0\nDECAY3 = 4.0\nMAXBEND3 = 32.0\n[CIRCUIT]\n";
        Levels::load(&inf::parse(text), Some("CIRCUIT"), |path| {
            let name = path.rsplit('\\').next()?;
            let program = if name.starts_with("Ahh") { 16 } else if name.starts_with("Anticipation") { 17 } else { 18 };
            Some(eam(program + name.as_bytes()[name.len() - 6] - b'1'))
        })
    }

    #[test]
    fn the_levels_from_crowd_inf() {
        let l = levels();
        assert_eq!((l.0[0].trick.len(), l.0[2].fall.len(), l.0[1].anticipate.len()), (1, 1, 1));
        assert_eq!(l.0[1].trick[0].records[0].kind, Kind::Program { channel: 0, program: 19 });
        assert_eq!((l.0[2].attack, l.0[2].decay, l.0[2].max_bend), (1.0, 4.0, 32.0));
    }

    #[test]
    fn the_cues_levels() {
        assert_eq!([0.0, 0.1, 0.25, 0.649, 0.65, 3.0].map(cue_level), [None, Some(0), Some(1), Some(1), Some(2), Some(2)]);
        assert_eq!(anticipation_level(true, true, 5.0, 2.5, 0.3), 1);
        assert_eq!(anticipation_level(true, true, 5.0, 1.5, 0.3), 3);
        assert_eq!(anticipation_level(true, false, 0.0, 0.0, 0.3), 3);
        assert_eq!(anticipation_level(true, true, 3.0, 0.0, 0.0), 3);
        assert_eq!((anticipation_level(true, true, 3.0, 0.0, 0.1), anticipation_level(true, true, 3.0, 0.0, 0.5)), (0, 2));
        assert_eq!(anticipation_level(false, true, 3.0, 0.0, 0.5), 3);
    }

    /// A cheer plays at the blend's volume and sets the cue; a fall stops
    /// it; the voices bend up through the attack and back down the decay.
    #[test]
    fn a_cheer_a_fall_and_the_bend() {
        let l = levels();
        let (mut c, mut p) = (Crowd::default(), Log::default());
        // No sources: nothing.
        c.cheer(1, &l, &mut p);
        assert!(p.sequences.is_empty());
        c.add(0, 100, [0.0; 3], 0, &mut p).unwrap();
        c.update(&l, &mut p);
        c.cheer(1, &l, &mut p);
        assert_eq!((p.sequences.len(), p.sequences[0].volume, c.emitter_state(), c.bend_left), (1, 100, 2, 5.0));
        c.fall(2, &l, &mut p);
        assert_eq!((p.stopped.as_slice(), c.emitter_state()), ([101].as_slice(), !2));
        assert_eq!(p.sequences[1].seq.records[0].kind, Kind::Program { channel: 0, program: 18 });
        // Half way into the attack: 32 × (1 − (4.5 − 4)) / 1 = 16.
        c.bend_left = 4.75;
        c.bend_voices(0.25, &l, &mut p);
        assert_eq!(p.bends, [(1, 64 + 16)]);
        // Into the decay: 32 × 2 / 4.
        c.bend_left = 2.25;
        c.bend_voices(0.25, &l, &mut p);
        assert_eq!(p.bends[1], (1, 64 + 16));
        c.bend_left = 0.125;
        c.bend_voices(0.25, &l, &mut p);
        assert_eq!(p.bends[2], (1, 64));
        // Out: no more bends.
        c.bend_voices(0.25, &l, &mut p);
        assert_eq!(p.bends.len(), 3);
    }

    /// Asked for at the takeoff, the anticipation waits for a level, then
    /// plays its list's sequence; a landing ends it; its sequence ended,
    /// the cue clears.
    #[test]
    fn the_anticipation() {
        let l = levels();
        let (mut c, mut p) = (Crowd::default(), Log { level: 3, ..Log::default() });
        c.add(0, 90, [0.0; 3], 0, &mut p).unwrap();
        c.anticipate();
        c.update(&l, &mut p);
        assert!(p.sequences.is_empty());
        p.level = 1;
        c.update(&l, &mut p);
        assert_eq!((p.sequences.len(), p.sequences[0].volume, c.emitter_state()), (1, 90, 1));
        assert_eq!(p.sequences[0].seq.records[0].kind, Kind::Program { channel: 0, program: 18 });
        // It plays on, followed; another update starts nothing new.
        c.update(&l, &mut p);
        assert_eq!((p.sequences.len(), p.volumes.last()), (1, Some(&(101, 90))));
        c.anticipate_end(&mut p);
        assert_eq!(p.stopped, [101]);
        // A cheer's sequence that ends clears the cue.
        c.cheer(0, &l, &mut p);
        assert_eq!(c.emitter_state(), 1);
        p.stopped.push(102);
        c.update(&l, &mut p);
        assert_eq!(c.emitter_state(), 0);
    }
}
