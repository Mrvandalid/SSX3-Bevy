//! EA's sound library's MIDI sequencer (`0x3B88E8`–`0x3B9B70`), which plays
//! the crowd's `.eam` sequences (`ssx3_formats::eam`) on a bank's patches
//! (`docs/code/sound.md`, *The sequencer*).
//!
//! Sixteen sequences (`0x509B20`, 0x70 bytes each) share 24 note records
//! (`0x50A220`, 8 bytes: the voice, the sequence, the channel, the key and
//! the velocity). The library's tick (`0x3B5140`, 100 a second) runs the
//! sequencer (`0x3B9208`, registered by `0x3B9328`) before its voices: a
//! playing sequence's fade moves, then its clock runs as many steps as its
//! tempo makes; each step (`0x3B9000`) counts its wait down and, at 0, runs
//! records until one has a wait. A note plays its channel's program of the
//! sequence's bank at its key and velocity, at the channel's volume × the
//! sequence's level / 128, with the channel's bend and pan; the sequence's
//! level, azimuth and pitch, which the voice manager sets as for any voice
//! (`0x2ABC88` and the 3D update), reach its notes still sounding. At the end
//! record the sequence waits for its notes to end, then stops.

use std::sync::Arc;

use ssx3_formats::eam::{Eam, Kind, control};

use crate::snd;

/// The sequences that can play at once (`0x3B9550` finds a free one).
pub const SEQUENCES: usize = 16;
/// The note records all sequences share.
pub const NOTES: usize = 24;

/// The play request a note makes (`0x3B9B70`'s template, then the note's):
/// byte 0 the level, 1 the bend, 2 the key, 3 the velocity, `+0x08` the
/// azimuth (0x10000 a turn, 0x4000 right) and `+0x0C` the pitch (4.12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub level: i32,
    pub bend: i32,
    pub key: i8,
    pub velocity: i8,
    pub azimuth: u16,
    pub pitch: u16,
}

/// The library's voices, as the sequencer drives them.
pub trait Notes {
    /// `0x3B6370`: a play of the bank's patch (its slot), a voice for each
    /// region the request takes; its handle, none if it couldn't.
    fn play(&mut self, bank: u16, patch: i32, request: &Request) -> Option<u32>;
    /// `0x3BA238`: whether the voice still sounds.
    fn playing(&self, voice: u32) -> bool;
    /// `0x3C6C88`: a note-off ([`snd::Voice::release`]).
    fn release(&mut self, voice: u32);
    /// `0x3B8530`: stopped at once.
    fn kill(&mut self, voice: u32);
    /// `0x3B8140`: its level (0–127).
    fn set_level(&mut self, voice: u32, level: i32);
    /// `0x3BC208`: its bend (64 none).
    fn set_bend(&mut self, voice: u32, bend: i32);
    /// `0x3B8750(voice, azimuth, 0)`: its azimuth, to which each region adds
    /// its own pan's.
    fn set_azimuth(&mut self, voice: u32, azimuth: u16);
    /// `0x3B82E0`: its request's pitch (4.12).
    fn set_pitch(&mut self, voice: u32, pitch: u16);
}

/// A sequence's state (`+0x28`).
const PLAYING: u8 = 3;
const STOPPED: u8 = 2;
const PAUSED: u8 = 5;

/// A channel's word (`+0x30` + 4 × channel) as a play sets it
/// (`& 0xFF01FC00 | 0x81FC00`, byte 3 0xFF): bits 0–9 its pan's
/// azimuth, shifted down 6 (0), 10–16 its volume (127), 17–23 its bend
/// (64), 24–31 its program.
const CHANNEL: u32 = 0xFF81_FC00;

fn volume(channel: u32) -> i32 {
    ((channel >> 10) & 0x7F) as i32
}

fn pan(channel: u32) -> u16 {
    (channel & 0x3FF) as u16
}

/// A sequence (`0x509B20` + 0x70 × n).
#[derive(Debug, Clone)]
struct Sequence {
    seq: Option<Arc<Eam>>,
    /// `+0x00` the ticks run, `+0x04` the sequence's own clock.
    ticks: u32,
    clock: u32,
    /// `+0x08` the next record, `+0x0C` the loop's start.
    at: usize,
    loop_at: usize,
    /// `+0x10` the handle (−1: free).
    handle: i32,
    /// `+0x14` the level (16.16), `+0x18` a fade's step, `+0x1C` its end.
    level: i32,
    fade: i32,
    target: i32,
    /// `+0x20` the azimuth, `+0x22` the pitch, `+0x24` the tempo (100 the
    /// file's).
    azimuth: u16,
    pitch: u16,
    tempo: u16,
    /// `+0x26` the loop's count left (0xFF none yet), `+0x27` the wait.
    loops: u8,
    wait: u8,
    state: u8,
    /// `+0x2C` the bank, `+0x2E` a drum bank for channel 9 (−1 none).
    bank: u16,
    drums: i16,
    channels: [u32; 16],
}

impl Default for Sequence {
    fn default() -> Self {
        Sequence {
            seq: None,
            ticks: 0,
            clock: 0,
            at: 0,
            loop_at: 0,
            handle: -1,
            level: 0,
            fade: 0,
            target: 0,
            azimuth: 0,
            pitch: 0,
            tempo: 0,
            loops: 0,
            wait: 0,
            state: 0,
            bank: 0,
            drums: -1,
            channels: [CHANNEL; 16],
        }
    }
}

/// A note record (`0x50A220` + 8 × n): the voice (none: −1 or a failed
/// play's error), the sequence (byte 4), the channel (5; −1 cleared), the
/// key (6), the velocity (7; −1 released).
#[derive(Debug, Clone, Copy)]
struct Note {
    voice: Option<u32>,
    seq: i8,
    channel: i8,
    key: i8,
    velocity: i8,
}

/// The sequencer (`0x3B9328` sets it up).
#[derive(Debug, Clone)]
pub struct Sequencer {
    seqs: [Sequence; SEQUENCES],
    notes: [Note; NOTES],
    /// `0x50A2E0`: the handles' count, 0x20 more each play.
    count: i32,
    /// `0x44C074`: the note record last taken.
    last: usize,
}

impl Default for Sequencer {
    fn default() -> Self {
        let note = Note { voice: None, seq: 0, channel: -1, key: 0, velocity: 0 };
        Sequencer { seqs: Default::default(), notes: [note; NOTES], count: 0, last: 0 }
    }
}

impl Sequencer {
    /// `0x3B88E8`: the sequence a handle names (its low five bits), if it
    /// still holds it.
    fn find(&self, handle: i32) -> Option<usize> {
        let n = (handle & 0x1F) as usize;
        (handle >= 0 && n < SEQUENCES && self.seqs[n].handle == handle).then_some(n)
    }

    /// `0x3B9550`: plays a sequence on a bank (a drum bank for channel 9,
    /// −1 none) from a request's level (byte 0), azimuth, pitch and tempo
    /// (`+0x10`, 0x1000 the file's): the first free of the sixteen; its
    /// handle (the count, 0x20 more each play, | its index), none when all
    /// play.
    #[allow(clippy::too_many_arguments)]
    pub fn play(&mut self, seq: Arc<Eam>, bank: u16, drums: i16, level: i8, azimuth: u16, pitch: u16, tempo: u16) -> Option<i32> {
        self.count = self.count.wrapping_add(0x20);
        if self.count < 0 {
            self.count = 0;
        }
        let n = self.seqs.iter().position(|s| s.handle < 0)?;
        self.seqs[n] = Sequence {
            seq: Some(seq),
            handle: self.count | n as i32,
            level: i32::from(level) << 16,
            azimuth,
            pitch,
            tempo: ((u32::from(tempo) * 100) >> 12) as u16,
            loops: 0xFF,
            wait: 1,
            state: PLAYING,
            bank,
            drums,
            ..Sequence::default()
        };
        Some(self.seqs[n].handle)
    }

    /// `0x3B9B18`: a sequence's state: 3 playing, 6 playing with a fade, 2
    /// stopped; none for a handle no sequence holds.
    pub fn state(&self, handle: i32) -> Option<u8> {
        let s = &self.seqs[self.find(handle)?];
        Some(if s.state == PLAYING && s.fade != 0 { 6 } else { s.state })
    }

    /// Whether the voice manager still has it (`0x2AB768`: not stopped).
    pub fn playing(&self, handle: i32) -> bool {
        self.state(handle).is_some_and(|s| s != STOPPED)
    }

    /// `0x3B9470`: stops a sequence: its notes' voices at once, its records
    /// cleared.
    pub fn stop(&mut self, handle: i32, out: &mut impl Notes) {
        let Some(n) = self.find(handle) else { return };
        if self.seqs[n].state == 0 {
            return;
        }
        for note in self.notes.iter_mut().filter(|r| r.seq == n as i8) {
            if let Some(v) = note.voice {
                out.kill(v);
            }
            *note = Note { voice: None, seq: note.seq, channel: -1, key: 0, velocity: 0 };
        }
        let s = &mut self.seqs[n];
        (s.state, s.handle) = (STOPPED, -1);
    }

    /// `seq_pause` (`0x3B9850`): a playing sequence paused (state 5), its
    /// notes' voices stopped at once (their records keep them); its clock,
    /// fade, level, pitch and azimuth then wait, as every call that wants
    /// state 3 does nothing.
    pub fn pause(&mut self, handle: i32, out: &mut impl Notes) {
        let Some(n) = self.find(handle) else { return };
        if self.seqs[n].state != PLAYING {
            return;
        }
        self.seqs[n].state = PAUSED;
        for v in self.notes.iter().filter(|r| r.seq == n as i8).filter_map(|r| r.voice) {
            out.kill(v);
        }
    }

    /// `seq_resume` (`0x3B9918`): a paused sequence playing again.
    pub fn resume(&mut self, handle: i32) {
        if let Some(n) = self.find(handle)
            && self.seqs[n].state == PAUSED
        {
            self.seqs[n].state = PLAYING;
        }
    }

    /// The live notes of sequence `n` (their record's voice set).
    fn live(&self, n: usize) -> impl Iterator<Item = (u32, usize)> + '_ {
        self.notes.iter().filter(move |r| r.seq == n as i8).filter_map(|r| Some((r.voice?, r.channel as u8 as usize & 0x0F)))
    }

    /// `0x3B9998`: its level (0–127), its fade dropped; its notes' levels
    /// the channel's volume × it / 128.
    pub fn set_level(&mut self, handle: i32, level: i32, out: &mut impl Notes) {
        let Some(n) = self.find(handle) else { return };
        self.seqs[n].fade = 0;
        if self.seqs[n].level == level << 16 || self.seqs[n].state != PLAYING {
            return;
        }
        self.seqs[n].level = level << 16;
        let channels = self.seqs[n].channels;
        for (v, c) in self.live(n).collect::<Vec<_>>() {
            out.set_level(v, (volume(channels[c]) * level) >> 7);
        }
    }

    /// `0x3B9A88`: a fade of its level to `target` over `ticks` (at least
    /// 1); a level below 0 stops it (`voice_pause`'s: 25 ticks to −1).
    pub fn fade(&mut self, handle: i32, ticks: i32, target: i32) {
        let Some(n) = self.find(handle) else { return };
        let s = &mut self.seqs[n];
        if s.state == PLAYING {
            s.target = target << 16;
            s.fade = (s.target - s.level) / ticks.max(1);
        }
    }

    /// `0x3B96B8`: its pitch (4.12), to its notes.
    pub fn set_pitch(&mut self, handle: i32, pitch: u16, out: &mut impl Notes) {
        let Some(n) = self.find(handle) else { return };
        if pitch == self.seqs[n].pitch || self.seqs[n].state != PLAYING {
            return;
        }
        self.seqs[n].pitch = pitch;
        for (v, _) in self.live(n).collect::<Vec<_>>() {
            out.set_pitch(v, pitch);
        }
    }

    /// `0x3B9770`: its azimuth, to its notes with each one's channel pan.
    pub fn set_azimuth(&mut self, handle: i32, azimuth: u16, out: &mut impl Notes) {
        let Some(n) = self.find(handle) else { return };
        if azimuth == self.seqs[n].azimuth || self.seqs[n].state != PLAYING {
            return;
        }
        self.seqs[n].azimuth = azimuth;
        let channels = self.seqs[n].channels;
        for (v, c) in self.live(n).collect::<Vec<_>>() {
            out.set_azimuth(v, azimuth.wrapping_add(pan(channels[c]) << 6));
        }
    }

    /// The library's tick (`0x3B9208`): each playing sequence's fade
    /// (`0x3B8938`; stopped by it, nothing more), then the steps its clock
    /// owes at its tempo: the ticks so far × the tempo / 100.
    pub fn tick(&mut self, out: &mut impl Notes) {
        for n in 0..SEQUENCES {
            if self.seqs[n].state != PLAYING {
                continue;
            }
            if self.seqs[n].fade != 0 && self.fade_tick(n, out) {
                continue;
            }
            let s = &mut self.seqs[n];
            let due = s.ticks.wrapping_mul(u32::from(s.tempo)) / 100;
            s.ticks = s.ticks.wrapping_add(1);
            if s.clock > due {
                continue;
            }
            while self.seqs[n].state == PLAYING {
                self.step(n, out);
                let s = &mut self.seqs[n];
                s.clock = s.clock.wrapping_add(1);
                if due < s.clock {
                    break;
                }
            }
        }
    }

    /// `0x3B8938`: the fade's step (held at its end, where it stops); a
    /// level below 0 stops the sequence (true); else its notes take the
    /// level.
    fn fade_tick(&mut self, n: usize, out: &mut impl Notes) -> bool {
        let s = &mut self.seqs[n];
        s.level = s.level.wrapping_add(s.fade);
        let short = if s.fade < 0 { s.target < s.level } else { s.level < s.target };
        if !short {
            (s.level, s.fade) = (s.target, 0);
        }
        if s.level < 0 {
            let handle = s.handle;
            self.stop(handle, out);
            return true;
        }
        let (level, channels) = (s.level >> 16, s.channels);
        for (v, c) in self.live(n).collect::<Vec<_>>() {
            out.set_level(v, (volume(channels[c]) * level) >> 7);
        }
        false
    }

    /// `0x3B8A38`: true once none of the sequence's notes sounds.
    fn notes_over(&self, n: usize, out: &impl Notes) -> bool {
        !self.live(n).any(|(v, _)| out.playing(v))
    }

    fn record(&self, n: usize, at: usize) -> Option<ssx3_formats::eam::Record> {
        self.seqs[n].seq.as_ref()?.records.get(at).copied()
    }

    /// `0x3B9000`: a step. The wait counts down; the next record, if it's
    /// the end, stops the sequence once its notes are over (and nothing
    /// else runs). At 0 the records run in turn until one has a wait, which
    /// becomes the count; the end with notes still sounding is read again
    /// next tick.
    fn step(&mut self, n: usize, out: &mut impl Notes) {
        let s = &mut self.seqs[n];
        s.wait = s.wait.wrapping_sub(1);
        let at = s.at;
        let Some(next) = self.record(n, at) else {
            let handle = self.seqs[n].handle;
            self.stop(handle, out);
            return;
        };
        if next.kind == Kind::End {
            if self.notes_over(n, out) {
                let handle = self.seqs[n].handle;
                self.stop(handle, out);
            }
            return;
        }
        if self.seqs[n].wait != 0 {
            return;
        }
        loop {
            let Some(r) = self.record(n, self.seqs[n].at) else { return };
            self.seqs[n].at += 1;
            let mut wait = r.wait;
            match r.kind {
                Kind::Control { channel, control, value } => self.control(n, channel, control, value, out),
                Kind::NoteOff { channel, key, .. } => self.note_off(n, channel, key, out),
                Kind::NoteOn { channel, key, velocity } => self.note_on(n, channel, key, velocity, out),
                Kind::Bend { channel, lsb, msb } => self.bend(n, channel, lsb, msb, out),
                Kind::Program { channel, program } => {
                    let c = &mut self.seqs[n].channels[usize::from(channel)];
                    *c = (*c & 0x00FF_FFFF) | u32::from(program) << 24;
                }
                Kind::End => {
                    if self.notes_over(n, out) {
                        let handle = self.seqs[n].handle;
                        self.stop(handle, out);
                    } else {
                        // Back on the end, to be read again next tick.
                        self.seqs[n].at -= 1;
                        wait = 1;
                    }
                }
                Kind::Other { .. } => {}
            }
            let s = &mut self.seqs[n];
            if wait != 0 {
                s.wait = wait;
                return;
            }
            if s.state != PLAYING {
                s.wait = 0;
                return;
            }
        }
    }

    /// `0x3B8AC8`: a note: the first record after the last taken whose
    /// voice doesn't sound (none free: dropped); a request at the channel's
    /// volume × the sequence's level / 128, bend and pan (+ the sequence's
    /// azimuth), the sequence's pitch, the note's velocity, and its key on
    /// the channel's program (channel 9 with a drum bank: the key's patch of
    /// that bank at key 60).
    fn note_on(&mut self, n: usize, channel: u8, key: u8, velocity: u8, out: &mut impl Notes) {
        let mut free = None;
        for k in self.last + 1..self.last + 1 + NOTES {
            self.last = k % NOTES;
            if !self.notes[self.last].voice.is_some_and(|v| out.playing(v)) {
                free = Some(self.last);
                break;
            }
        }
        let Some(k) = free else { return };
        let s = &self.seqs[n];
        let c = s.channels[usize::from(channel)];
        let level = ((volume(c) * (s.level >> 16)) as u32 >> 7) as u8 as i8;
        let azimuth = (pan(c) << 6).wrapping_add(s.azimuth);
        let (bank, patch, key_played) = if channel == 9 && s.drums >= 0 { (s.drums as u16, i32::from(key), 60) } else { (s.bank, i32::from((c >> 24) as u8 as i8), key as i8) };
        let request = Request { level: i32::from(level), bend: ((c >> 17) & 0x7F) as i32, key: key_played, velocity: velocity as i8, azimuth, pitch: s.pitch };
        let voice = out.play(bank, patch, &request);
        let note = &mut self.notes[k];
        (note.voice, note.velocity) = (voice, velocity as i8);
        if voice.is_some() {
            (note.key, note.channel, note.seq) = (key as i8, channel as i8, n as i8);
        }
    }

    /// `0x3B8C90`: the first record of the sequence, channel and key not
    /// released yet is released.
    fn note_off(&mut self, n: usize, channel: u8, key: u8, out: &mut impl Notes) {
        if let Some(note) = self.notes.iter_mut().find(|r| r.seq == n as i8 && r.channel == channel as i8 && r.key == key as i8 && r.velocity >= 0) {
            if let Some(v) = note.voice {
                out.release(v);
            }
            note.velocity = -1;
        }
    }

    /// `0x3B8D30`: the controllers: the loop's start and end, the channel's
    /// volume and pan (each to its notes); the others do nothing.
    fn control(&mut self, n: usize, channel: u8, number: u8, value: u8, out: &mut impl Notes) {
        let ch = usize::from(channel);
        match number {
            control::LOOP_START => self.seqs[n].loop_at = self.seqs[n].at,
            control::LOOP_END => {
                let s = &mut self.seqs[n];
                if s.loops >= 0x7F {
                    s.loops = value;
                }
                if s.loops != 0 {
                    s.loops -= 1;
                    s.at = s.loop_at;
                }
            }
            control::VOLUME => {
                let s = &mut self.seqs[n];
                s.channels[ch] = (s.channels[ch] & 0xFFFE_03FF) | u32::from(value & 0x7F) << 10;
                let level = (volume(s.channels[ch]) * (s.level >> 16)) >> 7;
                for note in self.notes.iter().filter(|r| r.seq == n as i8 && r.channel == channel as i8) {
                    if let Some(v) = note.voice {
                        out.set_level(v, level);
                    }
                }
            }
            control::PAN => {
                let s = &mut self.seqs[n];
                let azimuth = snd::pan_azimuth(i32::from(value)) as u16;
                s.channels[ch] = (s.channels[ch] & 0xFFFF_FC00) | u32::from(azimuth >> 6);
                let azimuth = (pan(s.channels[ch]) << 6).wrapping_add(s.azimuth);
                for note in self.notes.iter().filter(|r| r.seq == n as i8 && r.channel == channel as i8) {
                    if let Some(v) = note.voice {
                        out.set_azimuth(v, azimuth);
                    }
                }
            }
            _ => {}
        }
    }

    /// `0x3B8F18`: the channel's bend, the high seven bits of msb × 128 +
    /// lsb, to its notes.
    fn bend(&mut self, n: usize, channel: u8, lsb: u8, msb: u8, out: &mut impl Notes) {
        let bend = ((i32::from(msb) * 128 + i32::from(lsb)) >> 7) & 0x7F;
        let c = &mut self.seqs[n].channels[usize::from(channel)];
        *c = (*c & 0xFF01_FFFF) | (bend as u32) << 17;
        for note in self.notes.iter().filter(|r| r.seq == n as i8 && r.channel == channel as i8) {
            if let Some(v) = note.voice {
                out.set_bend(v, bend);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::eam::Record;

    /// Voices that last `life` ticks after their play (counted by the test),
    /// and a log of what was asked.
    #[derive(Default)]
    struct Log {
        voices: Vec<(u16, i32, Request, u32)>,
        now: u32,
        life: u32,
        released: Vec<u32>,
        killed: Vec<u32>,
        levels: Vec<(u32, i32)>,
    }

    impl Notes for Log {
        fn play(&mut self, bank: u16, patch: i32, request: &Request) -> Option<u32> {
            self.voices.push((bank, patch, *request, self.now));
            Some(self.voices.len() as u32 - 1)
        }
        fn playing(&self, voice: u32) -> bool {
            !self.killed.contains(&voice) && self.now < self.voices[voice as usize].3 + self.life
        }
        fn release(&mut self, voice: u32) {
            self.released.push(voice);
        }
        fn kill(&mut self, voice: u32) {
            self.killed.push(voice);
        }
        fn set_level(&mut self, voice: u32, level: i32) {
            self.levels.push((voice, level));
        }
        fn set_bend(&mut self, _: u32, _: i32) {}
        fn set_azimuth(&mut self, _: u32, _: u16) {}
        fn set_pitch(&mut self, _: u32, _: u16) {}
    }

    fn rec(wait: u8, kind: Kind) -> Record {
        Record { kind, wait }
    }

    /// `Cheer20.eam`: program 18, the pan and volume, two notes two ticks
    /// apart held 2,000 ticks, then the end.
    fn cheer() -> Arc<Eam> {
        Arc::new(Eam {
            records: vec![
                rec(1, Kind::Program { channel: 0, program: 18 }),
                rec(0, Kind::Control { channel: 0, control: control::PAN, value: 64 }),
                rec(1, Kind::Control { channel: 0, control: control::VOLUME, value: 127 }),
                rec(2, Kind::NoteOn { channel: 0, key: 63, velocity: 90 }),
                rec(255, Kind::NoteOn { channel: 0, key: 62, velocity: 127 }),
                rec(255, Kind::Other { status: 0xFF, data: 0xF8 }),
                rec(255, Kind::Other { status: 0xFF, data: 0xF8 }),
                rec(255, Kind::Other { status: 0xFF, data: 0xF8 }),
                rec(255, Kind::Other { status: 0xFF, data: 0xF8 }),
                rec(255, Kind::Other { status: 0xFF, data: 0xF8 }),
                rec(255, Kind::Other { status: 0xFF, data: 0xF8 }),
                rec(213, Kind::Other { status: 0xFF, data: 0xF8 }),
                rec(2, Kind::NoteOff { channel: 0, key: 63, velocity: 0 }),
                rec(0, Kind::NoteOff { channel: 0, key: 62, velocity: 0 }),
                rec(0, Kind::End),
            ],
        })
    }

    fn run(s: &mut Sequencer, log: &mut Log, ticks: u32) {
        for _ in 0..ticks {
            log.now += 1;
            s.tick(log);
        }
    }

    #[test]
    fn a_cheer_plays_its_notes_and_ends_after_them() {
        let (mut s, mut log) = (Sequencer::default(), Log { life: 2500, ..Log::default() });
        let h = s.play(cheer(), 5, -1, 100, 0, 0x1000, 0x1000).unwrap();
        assert_eq!(h, 0x20);
        run(&mut s, &mut log, 3);
        // Tick 3 the first note: patch 18 of bank 5, at 127 × 100 / 128.
        assert_eq!(log.voices.len(), 1);
        let (bank, patch, req, at) = log.voices[0];
        assert_eq!((bank, patch, at), (5, 18, 3));
        assert_eq!(req, Request { level: 99, bend: 64, key: 63, velocity: 90, azimuth: 0, pitch: 0x1000 });
        run(&mut s, &mut log, 2);
        assert_eq!((log.voices.len(), log.voices[1].3, log.voices[1].2.key), (2, 5, 62));
        // Released at ticks 2,003 and 2,005; the sequence runs on while
        // they sound, and stops once they're over.
        run(&mut s, &mut log, 2000);
        assert_eq!(log.released, [0, 1]);
        assert!(s.playing(h));
        run(&mut s, &mut log, 1000);
        assert!(!s.playing(h) && s.state(h).is_none());
        // The stop clears its records, their voices (over already) stopped.
        assert_eq!(log.killed, [0, 1]);
    }

    /// The pause stops the notes and holds the sequence (state 5): its
    /// clock, its pitch wait; the resume plays on from where it was.
    #[test]
    fn a_pause_stops_the_notes_and_holds_the_sequence() {
        let (mut s, mut log) = (Sequencer::default(), Log { life: 2500, ..Log::default() });
        let h = s.play(cheer(), 5, -1, 100, 0, 0x1000, 0x1000).unwrap();
        run(&mut s, &mut log, 5);
        s.pause(h, &mut log);
        assert_eq!((s.state(h), log.killed.as_slice()), (Some(5), &[0, 1][..]));
        s.set_pitch(h, 0x800, &mut log);
        run(&mut s, &mut log, 3000);
        assert!(s.playing(h) && log.voices.len() == 2 && log.released.is_empty());
        s.resume(h);
        assert_eq!(s.state(h), Some(3));
    }

    #[test]
    fn a_level_reaches_the_notes_and_a_fade_stops_the_sequence() {
        let (mut s, mut log) = (Sequencer::default(), Log { life: 5000, ..Log::default() });
        let h = s.play(cheer(), 5, -1, 0, 0, 0x1000, 0x1000).unwrap();
        s.set_level(h, 120, &mut log);
        run(&mut s, &mut log, 5);
        assert_eq!(log.voices[0].2.level, 119);
        s.set_level(h, 64, &mut log);
        assert_eq!(log.levels, [(0, 63), (1, 63)]);
        // `voice_pause`: 25 ticks to −1, the notes killed with it.
        s.fade(h, 25, -1);
        assert_eq!(s.state(h), Some(6));
        run(&mut s, &mut log, 24);
        assert!(s.playing(h));
        run(&mut s, &mut log, 1);
        assert!(!s.playing(h));
        assert_eq!(log.killed, [0, 1]);
    }

    /// A loop of a filler three times more, then on; the tempo halved.
    #[test]
    fn loops_and_tempo() {
        let seq = Arc::new(Eam {
            records: vec![
                rec(0, Kind::Control { channel: 0, control: control::LOOP_START, value: 0 }),
                rec(10, Kind::NoteOn { channel: 0, key: 60, velocity: 127 }),
                rec(0, Kind::Control { channel: 0, control: control::LOOP_END, value: 3 }),
                rec(0, Kind::End),
            ],
        });
        let (mut s, mut log) = (Sequencer::default(), Log { life: 1, ..Log::default() });
        s.play(seq.clone(), 5, -1, 127, 0, 0x1000, 0x1000).unwrap();
        run(&mut s, &mut log, 100);
        assert_eq!(log.voices.iter().map(|v| v.3).collect::<Vec<_>>(), [1, 11, 21, 31]);
        let (mut s, mut log) = (Sequencer::default(), Log { life: 1, ..Log::default() });
        s.play(seq, 5, -1, 127, 0, 0x1000, 0x800).unwrap();
        run(&mut s, &mut log, 100);
        assert_eq!(log.voices.iter().map(|v| v.3).collect::<Vec<_>>(), [1, 21, 41, 61]);
    }

    /// Sixteen sequences at most; the 24 note records are shared, a note
    /// with none free dropped.
    #[test]
    fn sixteen_sequences_and_24_notes() {
        let (mut s, mut log) = (Sequencer::default(), Log { life: 10_000, ..Log::default() });
        let handles: Vec<_> = (0..16).map(|_| s.play(cheer(), 5, -1, 127, 0, 0x1000, 0x1000).unwrap()).collect();
        assert!(s.play(cheer(), 5, -1, 127, 0, 0x1000, 0x1000).is_none());
        assert_eq!(handles[15], 0x200 | 15);
        run(&mut s, &mut log, 10);
        assert_eq!(log.voices.len(), 24);
    }
}
