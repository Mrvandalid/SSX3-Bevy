//! Sound: the game's banks played back through our own voices.
//!
//! The banks (`AUDIO.BIG`, `docs/formats/ea-audio.md`) are read through
//! `ssx3_formats::data` (from the dump or the disc image) and their sounds
//! decoded by the port itself (`ssx3_formats::ea_codec`) as a bank loads;
//! their headers give each sound's slot, loop and regions. A play starts a voice for each region the game's request takes,
//! each run by EA's library as the game's is (`ssx3_audio::snd`: the patch's
//! volume, pitch, envelope and tables, ticked 100 times for 94 of the
//! library's passes (93.75 a second), and a stop's fade), at the level, azimuth and pitch
//! the game's logic sets each audio frame ([`AudioFrame`]); its sides
//! through the library's speaker tables into the SPU's volumes, which the
//! IOP driver sets or sweeps (`docs/code/sound.md`, *The output*). The sequencer's notes ([`Audio::play_note`]) are
//! plays at their own key, velocity and bend, released by a note-off.
//! A bank that isn't there leaves its slots silent.

pub mod library;
pub mod race_music;
pub mod ride_sound;
pub mod speech;
pub mod world_sound;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};

use bevy::audio::{AddAudioSource, PlaybackSettings};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_audio::mix::Mix;
use ssx3_audio::snd;
use ssx3_formats::ea_audio::{Bank, Region};
use ssx3_race::sound_clock::{Length, RegionLength};

use crate::Args;

/// The banks kept for the session ([`Resident`]): the loading screens'.
pub const RESIDENT: [u8; 1] = [bank::LOADING];

/// The world's banks by the game's bank index (`0x285FD0`, from `BANKS.INF`,
/// section `[WORLD]`; AUX 6 and TRICKY 7 have none).
pub mod bank {
    pub const MAIN: u8 = 0;
    pub const BOARD: u8 = 1;
    pub const MOUNTAIN: u8 = 2;
    pub const TRANSPORT: u8 = 4;
    /// The ambience a world trigger names (`zone_bank_load`: `<name>.bnk`).
    pub const ZONE: u8 = 3;
    pub const CROWD: u8 = 5;
    /// The location's own banks (its `.ssb` kind-20 blocks, rid 0 and 1,
    /// `0x2869D0`): 8 and 9.
    pub const LOCATION: u8 = 8;
    pub const LAND: u8 = 10;
    pub const SPUBOARD: u8 = 0x10;
    /// `LoadingScreen.bnk`, loaded by `sound_construct` and kept
    /// (`sound_load_loading_bank` `0x28F428`).
    pub const LOADING: u8 = 13;
}

const WORLD_BANKS: [(u8, &str); 7] = [
    (bank::MAIN, "zbxsfx.bnk"),
    (bank::BOARD, "zboard.bnk"),
    (bank::MOUNTAIN, "mtn.bnk"),
    (bank::TRANSPORT, "transport.bnk"),
    (bank::CROWD, "crowd.bnk"),
    (bank::LAND, "land.bnk"),
    (bank::SPUBOARD, "zboardspu.bnk"),
];

/// Voices are mixed at this rate (stereo), the SPU's own (`snd::SPU_RATE`:
/// the IOP driver's AutoDMA plays 48 kHz, `docs/code/iop-sound.md`), so
/// the output's frames are the SPU's samples and a service pass falls on
/// every 512th; rodio converts to the device's.
pub(crate) const OUT_RATE: u32 = snd::SPU_RATE;

/// The output's frames mixed so far by the library's service
/// ([`crate::audio::library::Service`], the one clock every voice's passes and
/// SPU samples are counted on).
static OUTPUT_FRAMES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn publish_output_frames(frame: u64) {
    OUTPUT_FRAMES.store(frame, Ordering::Relaxed);
}

/// The output frames mixed so far on the one clock.
#[allow(dead_code)]
pub(crate) fn output_frames() -> u64 {
    OUTPUT_FRAMES.load(Ordering::Relaxed)
}

/// The SPU's samples (48 kHz) mixed by the end of the output's frame
/// `frame`, on the one clock.
fn spu_samples_at(frame: u64) -> u64 {
    frame * u64::from(snd::SPU_RATE) / u64::from(OUT_RATE)
}

/// Whether a service pass falls in the output's frame `frame` (counted
/// from 1; one each 512 SPU samples, the IOP driver's AutoDMA half,
/// `snd::PASS_SAMPLES`: 93.75 a second), and the SPU samples in it, on the
/// one clock.
pub(crate) fn passes_in(frame: u64) -> (bool, u64) {
    let (was, now) = (spu_samples_at(frame - 1), spu_samples_at(frame));
    (snd::passes_at(now) > snd::passes_at(was), now - was)
}

/// A sound's samples (−1..1, interleaved) and its loop, in frames.
pub struct Pcm {
    data: Vec<f32>,
    channels: usize,
    pub(crate) rate: u32,
    looping: Option<(usize, usize)>,
}

impl Pcm {
    pub(crate) fn frames(&self) -> usize {
        self.data.len() / self.channels
    }

    /// Channel `c` of frame `i` (the last channel for a mono sound's right).
    pub(crate) fn channels(&self) -> usize {
        self.channels
    }

    pub(crate) fn at(&self, i: usize, c: usize) -> f32 {
        self.data.get(i * self.channels + c.min(self.channels - 1)).copied().unwrap_or(0.0)
    }

    /// Samples decoded from the disc's containers (`ssx3_formats::ea_codec`).
    pub(crate) fn from_sound(sound: ssx3_formats::ea_codec::Sound, looping: Option<(u32, u32)>) -> Option<Self> {
        let channels = sound.channels;
        if channels == 0 || sound.rate == 0 {
            return None;
        }
        let frames = sound.frames();
        let data = sound.samples.into_iter().map(|s| f32::from(s) / 32768.0).collect();
        let looping = looping.map(|(a, b)| (a as usize, (b as usize).min(frames))).filter(|(a, b)| a < b);
        Some(Pcm { data, channels, rate: sound.rate, looping })
    }

    /// A bank region's samples, decoded from the bank's bytes.
    pub(crate) fn from_bank(bank: &[u8], region: &Region) -> Option<Self> {
        match ssx3_formats::ea_codec::decode_bank(bank, &region.stream) {
            Ok(s) => Pcm::from_sound(s, region.stream.looping()),
            Err(e) => {
                warn!("sound bank: {e}");
                None
            }
        }
    }

    /// A 16-bit PCM WAV (the tests' sounds only; the game decodes the banks).
    #[cfg(test)]
    pub(crate) fn from_wav(bytes: &[u8], looping: Option<(u32, u32)>) -> Option<Self> {
        if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
            return None;
        }
        let (mut channels, mut rate, mut data) = (0usize, 0u32, None);
        let mut pos = 12;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
            let body = bytes.get(pos + 8..(pos + 8 + len).min(bytes.len()))?;
            match id {
                b"fmt " if body.len() >= 16 && u16::from_le_bytes([body[14], body[15]]) == 16 => {
                    channels = usize::from(u16::from_le_bytes([body[2], body[3]]));
                    rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
                }
                b"data" => data = Some(body.chunks_exact(2).map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0).collect::<Vec<_>>()),
                _ => {}
            }
            pos += 8 + len + (len & 1);
        }
        let data = data?;
        (channels > 0 && rate > 0).then(|| {
            let frames = data.len() / channels;
            let looping = looping.map(|(a, b)| (a as usize, (b as usize).min(frames))).filter(|(a, b)| a < b);
            Pcm { data, channels, rate, looping }
        })
    }
}

/// A playing sound's controls, shared with the mixer thread by each of its
/// regions' voices.
pub(crate) struct VoiceCtrl {
    /// The game's level (0–127, the volume × the mix's scalar), the last
    /// it sent (−1 none: the hysteresis, `0x2ABC88`) and the master.
    level: AtomicI32,
    sent: AtomicI32,
    master: AtomicI32,
    /// The azimuth the library holds for it (0x10000 a turn, 0x4000 right:
    /// `voice_set_azimuth`'s, past its hysteresis, or the sequencer's), to
    /// which each region adds its own pan's (`0x3B8750`); the last the
    /// sound object sent (its `+0xB8`; `i32::MIN` none yet); and the
    /// request's pitch (1 the sound's own, f32 bits).
    azimuth: AtomicU32,
    sent_azimuth: AtomicI32,
    pitch: AtomicU32,
    /// Game voice `+0xB0`, distinct from raw library/note requests.
    sent_pitch: AtomicI32,
    stop: AtomicBool,
    /// The stop's fade (library ticks): `voice_pause`'s 25, or a stop with
    /// a fade time's (`0x2AC8A8`: the seconds × 100).
    stop_ticks: AtomicI32,
    /// The bend (`0x3BC208`, 64 none), a note-off asked for (`0x3C6C88`)
    /// and a stop at once (`0x3B8530`).
    bend: AtomicI32,
    release: AtomicBool,
    kill: AtomicBool,
    /// The regions' voices still sounding.
    alive: AtomicU32,
    /// A voice without a position the voice manager keeps mixed
    /// ([`Audio::play_unplaced`]): its category (−1 none), the category's
    /// sub-index and the callback's volume.
    mix_cat: AtomicI32,
    mix_sub: AtomicI32,
    mix_volume: AtomicI32,
    /// The game's 3D update places it ([`Voice::hear`], a placed
    /// sequence's notes): `positional-audio` renders it from its azimuth.
    placed: AtomicBool,
}

impl Default for VoiceCtrl {
    fn default() -> Self {
        VoiceCtrl {
            level: AtomicI32::new(0),
            sent: AtomicI32::new(-1),
            master: AtomicI32::new(127),
            azimuth: AtomicU32::new(0),
            sent_azimuth: AtomicI32::new(i32::MIN),
            pitch: AtomicU32::new(1f32.to_bits()),
            sent_pitch: AtomicI32::new(snd::PITCH_UNSENT),
            stop: AtomicBool::new(false),
            stop_ticks: AtomicI32::new(snd::STOP_TICKS),
            bend: AtomicI32::new(snd::BEND),
            release: AtomicBool::new(false),
            kill: AtomicBool::new(false),
            alive: AtomicU32::new(0),
            mix_cat: AtomicI32::new(-1),
            mix_sub: AtomicI32::new(0),
            mix_volume: AtomicI32::new(0),
            placed: AtomicBool::new(false),
        }
    }
}

/// A handle on a playing sound.
#[derive(Clone)]
pub struct Voice(pub(crate) Arc<VoiceCtrl>);

impl Voice {
    /// A level (0–127) sent as the sound object sends one (`0x2ABC88`):
    /// only when it moves by more than 4 from the last; and the azimuth
    /// (radians, as the listener gives it) as `voice_set_azimuth`
    /// (`0x2ABAB8`) sends one: in the library's units (`0x285658`: × 65536
    /// / 2π, truncated), only when it moves by more than 0x1FF.
    pub fn send(&self, level: i32, azimuth: f32) {
        let level = level.clamp(0, 127);
        if snd::level_moves(self.0.sent.load(Ordering::Relaxed), level) {
            self.0.sent.store(level, Ordering::Relaxed);
            self.0.level.store(level, Ordering::Relaxed);
        }
        let az = azimuth_int(azimuth);
        let last = self.0.sent_azimuth.load(Ordering::Relaxed);
        if snd::azimuth_moves((last != i32::MIN).then_some(last), az) {
            self.0.sent_azimuth.store(az, Ordering::Relaxed);
            self.0.azimuth.store(u32::from(az as u16), Ordering::Relaxed);
        }
    }

    /// Placed in the world by the game's 3D update (`positional-audio`
    /// renders it from its azimuth; the game's pan is the same either way).
    pub(crate) fn set_placed(&self) {
        self.0.placed.store(true, Ordering::Relaxed);
    }

    /// The library's playback rate, 1 for the sound's own. Initial play
    /// requests and sequencer notes bypass the game voice's hysteresis.
    pub fn set_pitch(&self, pitch: f32) {
        self.0.pitch.store(pitch.max(0.0).to_bits(), Ordering::Relaxed);
    }

    /// A level alone sent as the sound object sends one (`0x2ABC88`): only
    /// when it moves by more than 4 from the last.
    pub fn send_level(&self, level: i32) {
        let level = level.clamp(0, 127);
        if snd::level_moves(self.0.sent.load(Ordering::Relaxed), level) {
            self.0.sent.store(level, Ordering::Relaxed);
            self.0.level.store(level, Ordering::Relaxed);
        }
    }

    /// The game voice's pitch send (`0x2ABBA0`), in SPU 4.12 units.
    pub fn send_pitch(&self, requested: i32) {
        if let Some(pitch) = snd::pitch_change(self.0.sent_pitch.load(Ordering::Relaxed), requested) {
            self.0.sent_pitch.store(pitch, Ordering::Relaxed);
            self.set_pitch(pitch as f32 / 4096.0);
        }
    }

    /// `voice_pause`: the library fades it out over 25 ticks.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }

    /// A stop with a fade time (`0x2AD318` → `0x2AC8A8`): the library fades
    /// it out over (int)(seconds × 100) ticks; 0 is `voice_pause`'s.
    pub fn stop_over(&self, seconds: f32) {
        if seconds != 0.0 {
            self.0.stop_ticks.store((seconds * 100.0) as i32, Ordering::Relaxed);
        }
        self.stop();
    }

    /// Whether it's still sounding (a one-shot ends by itself).
    pub fn playing(&self) -> bool {
        self.0.alive.load(Ordering::Relaxed) > 0
    }

    /// The library's own level set (`0x3B8140`, the sequencer's for its
    /// notes): taken as it is, no hysteresis.
    pub fn set_level(&self, level: i32) {
        let level = level.clamp(0, 127);
        self.0.sent.store(level, Ordering::Relaxed);
        self.0.level.store(level, Ordering::Relaxed);
    }

    /// The library's azimuth set (`0x3B8750`, the sequencer's for its
    /// notes; 0x10000 a turn): taken as it is.
    pub fn set_azimuth(&self, azimuth: u16) {
        self.0.azimuth.store(u32::from(azimuth), Ordering::Relaxed);
    }

    /// `0x3BC208`: the bend (64 none; within the region's range).
    pub fn set_bend(&self, bend: i32) {
        self.0.bend.store(bend, Ordering::Relaxed);
    }

    /// A MIDI note-off (`0x3C6C88`): the envelope's release, or the voice
    /// keyed off.
    pub fn release(&self) {
        self.0.release.store(true, Ordering::Relaxed);
    }

    /// `0x3B8530`: stopped at once (at the library's next tick).
    pub fn kill(&self) {
        self.0.kill.store(true, Ordering::Relaxed);
    }
}

/// A region's hold on its SPU voice records ([`SpuVoices`]): freed by the
/// library, or stolen by a later play (`snd_voice_stop`, at once).
#[derive(Default)]
pub(crate) struct SpuFlags {
    freed: AtomicBool,
    /// The library's tick count when it let the voice go (`voice_free`'s
    /// stamp, `+0x2C`), once [`SpuFlags::freed`].
    freed_at: AtomicU32,
    /// The play's group when it started more than one region
    /// (`0x3BB0D8`, `+0x26`), and whether this region carries its mark
    /// (`+0x27`: the last one started).
    group: std::sync::OnceLock<(Arc<VoiceGroup>, bool)>,
    stolen: AtomicBool,
    /// The driver has keyed the channel on and its envelope isn't at 0
    /// (`SNDIOP_updatevoices` reads ENVX): not before the key-on, not once
    /// the sample has played to its end or its release is over.
    sounding: AtomicBool,
    /// It took a channel still sounding for a voice not yet keyed off (a
    /// steal), so the driver keys it on a pass later.
    late: AtomicBool,
}

/// A play's regions started together (`0x3BB0D8`: `voice_new_group`'s
/// byte on each, the mark on the last), for `voice_free` (`0x3BA0A0`).
#[derive(Default)]
pub(crate) struct VoiceGroup {
    /// The members the library hasn't let go yet (state `+0x69` not 0).
    live: AtomicU32,
    /// The library's tick count at the latest member's free.
    last_free: AtomicU32,
}

impl SpuFlags {
    /// The library lets the voice go at its tick count `stamp`
    /// (`voice_free`); once only.
    pub(crate) fn free(&self, stamp: u32) {
        if self.freed.swap(true, Ordering::Relaxed) {
            return;
        }
        self.freed_at.store(stamp, Ordering::Relaxed);
        if let Some((g, _)) = self.group.get() {
            g.last_free.fetch_max(stamp, Ordering::Relaxed);
            g.live.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Whether its records are busy (`+0x69` not 0), and their stamp
    /// (`+0x2C`; `taken` the take's). A freed voice that carries its group's
    /// mark is held (state 2) while any other of the group plays, and is
    /// let go with the last of them, at its stamp (`voice_free`).
    fn state(&self, taken: u32) -> (bool, u32) {
        if !self.freed.load(Ordering::Relaxed) {
            return (true, taken);
        }
        match self.group.get() {
            Some((g, true)) if g.live.load(Ordering::Relaxed) > 0 => (true, taken),
            Some((g, true)) => (false, g.last_free.load(Ordering::Relaxed)),
            _ => (false, self.freed_at.load(Ordering::Relaxed)),
        }
    }
}

/// The library's SPU voice records (`[0x50A4D8]`, the first 48): each
/// region of a bank sound takes as many as its sample has channels
/// (`voice_alloc` `0x3B9C00`, [`snd::voice_alloc_into`]), stealing older
/// ones of lower priority when none are free, or doesn't play.
pub(crate) struct SpuVoices {
    records: [Option<(Arc<SpuFlags>, i8, u32)>; snd::SPU_VOICES],
}

impl Default for SpuVoices {
    fn default() -> Self {
        SpuVoices { records: std::array::from_fn(|_| None) }
    }
}

impl SpuVoices {
    /// `n` records at `priority` for a new region's voice (its hold
    /// `flags`, fresh), the stolen ones stopped, at the library's tick
    /// count `stamp`; false when they can't be found. A stolen voice's
    /// channel still sounding is keyed off by the IOP driver at the buffer
    /// that brings the new address, which it keys on only at the next,
    /// once the envelope is at 0 (`SNDIOP_updatevoices`): the new voice is
    /// late. The records' old holds go to `retire` (let go on the game's
    /// thread). Allocates nothing.
    pub(crate) fn alloc(&mut self, n: usize, priority: i8, flags: &Arc<SpuFlags>, stamp: u32, retire: &mut dyn FnMut(Arc<SpuFlags>)) -> bool {
        let view: [snd::VoiceRecord; snd::SPU_VOICES] = std::array::from_fn(|i| match &self.records[i] {
            Some((f, priority, taken)) => {
                let (busy, stamp) = f.state(*taken);
                snd::VoiceRecord { busy, priority: *priority, stamp }
            }
            None => snd::VoiceRecord { busy: false, priority: 0, stamp: 0 },
        });
        let Some(taken) = snd::voice_alloc_into(&view, n, priority) else { return false };
        for &i in taken.as_slice() {
            if view[i].busy
                && let Some((f, ..)) = self.records[i].as_ref()
            {
                f.stolen.store(true, Ordering::Relaxed);
                f.free(stamp);
                if f.sounding.load(Ordering::Relaxed) {
                    flags.late.store(true, Ordering::Relaxed);
                }
            }
            if let Some((old, ..)) = self.records[i].replace((flags.clone(), priority, stamp)) {
                retire(old);
            }
        }
        true
    }
}

/// One region's voice of a play on the library's thread
/// ([`crate::audio::library`]): it steps through the sound at its rate × the
/// pitches, interpolating, round its loop if it has one; stereo out. The
/// library's service passes (93.75 a second, every voice on the one
/// clock) run the library's ticks they owe (`snd::Pacer`), each tick every
/// voice's after the tick list ([`VoiceDecoder::lib_tick`]: the level the
/// game set, a stop's fade, the envelope and tables), and then the IOP
/// driver's look at the channels' bytes ([`VoiceDecoder::pass_end`]: the
/// factor through each speaker's gain, `snd::Speakers`), which sets the
/// SPU's volume or sweeps it there (`snd::SpuVolume`) at the SPU's 48 kHz.
/// A voice sounds from the first pass after its start, which keys it on
/// with the bytes as they then stand (the driver's key-on from the tag
/// buffer); a library stop keys it off in that pass, and the SPU's
/// release ends it (`snd::SpuEnvelope`).
pub(crate) struct VoiceDecoder {
    pcm: Arc<Pcm>,
    ctrl: Arc<VoiceCtrl>,
    hold: Arc<SpuFlags>,
    snd: Option<snd::Voice>,
    /// The region's own azimuth (`+0x4C`).
    region: u16,
    pos: f64,
    /// VOLL and VOLR, and the channel's envelope.
    spu: [snd::SpuVolume; 2],
    env: snd::SpuEnvelope,
    keyed: bool,
    applied: i32,
    /// The bend last taken, and whether the note-off has been.
    bent: i32,
    released: bool,
    stopping: bool,
    factor: f32,
    pitch: f32,
    /// The library has let the voice go (it no longer plays for the
    /// game), and the output has ended.
    freed: bool,
    ended: bool,
    /// The sample has played to its end (the SPU's channel silent), and
    /// the library lets the voice go at the next pass.
    over: bool,
    /// A late key-on ([`SpuFlags::late`]) has waited its pass.
    waited: bool,
    /// The position has come round its loop (`hi-fi-audio`'s filter then
    /// reads the loop's end before its start).
    looped: bool,
    /// Whether this pass's ticks are run for it (the library hasn't let it
    /// go before or in them).
    ticking: bool,
    /// The library's tick count at its last pass (or its start): the stamp
    /// of a free outside a pass.
    stamp: u32,
    /// `positional-audio`'s state for it (untouched with the mod off).
    placer: ssx3_mods::positional_audio::Placer,
}

/// A voice's output frame before its gains: none (it has ended), silence,
/// or its sample (each side's) and each side's gain (the SPU's volume ×
/// the envelope).
enum Step {
    Ended,
    Silent,
    Sound { s: [f32; 2], g: [f32; 2], mono: bool },
}

impl VoiceDecoder {
    /// A region's voice as the play request starts it, at the library's
    /// tick count `stamp`.
    pub(crate) fn new(pcm: Arc<Pcm>, ctrl: Arc<VoiceCtrl>, hold: Arc<SpuFlags>, snd: snd::Voice, stamp: u32) -> Self {
        let master = ctrl.master.load(Ordering::Relaxed);
        let (factor, pitch) = (snd.factor(master), snd.pitch() as f32 / 4096.0);
        let applied = ctrl.level.load(Ordering::Relaxed);
        let region = snd.azimuth();
        let bent = ctrl.bend.load(Ordering::Relaxed);
        VoiceDecoder {
            pcm,
            ctrl,
            hold,
            snd: Some(snd),
            region,
            pos: 0.0,
            spu: [snd::SpuVolume::default(); 2],
            env: snd::SpuEnvelope::default(),
            keyed: false,
            applied,
            bent,
            released: false,
            stopping: false,
            factor,
            pitch,
            freed: false,
            ended: false,
            over: false,
            waited: false,
            looped: false,
            ticking: false,
            stamp,
            placer: ssx3_mods::positional_audio::Placer::new(OUT_RATE),
        }
    }

    fn free(&mut self, stamp: u32) {
        if !std::mem::replace(&mut self.freed, true) {
            self.ctrl.alive.fetch_sub(1, Ordering::Relaxed);
            self.hold.free(stamp);
        }
    }

    fn end(&mut self) -> Option<[f32; 2]> {
        self.free(self.stamp);
        self.ended = true;
        None
    }

    /// Whether it has ended: the library let it go and the output is over.
    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// Stopped before any pass keyed it on (`snd_voice_stop` as the voice
    /// manager finds no record): its records let go at `stamp`, its control
    /// not counted (the play's caller zeroes it).
    pub(crate) fn discard(&mut self, stamp: u32) {
        self.freed = true;
        self.ended = true;
        self.hold.free(stamp);
    }

    /// The channels' bytes (`0x3C3430` → `0x3C25A0`): the azimuth the
    /// library holds plus the region's, each speaker's gain × the factor;
    /// VOLL speaker 1's (left), VOLR speaker 0's.
    fn bytes(&self) -> (i8, i8) {
        let az = (self.ctrl.azimuth.load(Ordering::Relaxed) as u16).wrapping_add(self.region);
        let s = snd::Speakers::stereo();
        (snd::channel_byte(s.gain(1, az), self.factor), snd::channel_byte(s.gain(0, az), self.factor))
    }

    /// A service pass begins, its ticks bringing the library's count to
    /// `stamp`. A voice whose sample has played out is let go: the driver
    /// reports its channel's address in the silent block it loops on at
    /// the end (`SNDIOP_updatevoices`: NAX below 0x5040 sent as 0), and the
    /// library frees its channels on that report (`0x3C0DE8`, in the pass
    /// the report wakes).
    pub(crate) fn pass_begin(&mut self, stamp: u32) {
        self.stamp = stamp;
        self.ticking = !self.freed;
        if self.ticking && self.over {
            self.free(stamp);
            self.ticking = false;
        }
    }

    /// One of the pass's library ticks for this voice (after the tick
    /// list's): a library stop keys it off.
    pub(crate) fn lib_tick(&mut self) {
        if self.ticking && !self.tick() {
            self.free(self.stamp);
            self.env.key_off();
            self.ticking = false;
        }
    }

    /// The pass's end: the driver's look at the channels (the key-on at the
    /// first, or the second for a late one).
    pub(crate) fn pass_end(&mut self) {
        if !std::mem::replace(&mut self.ticking, false) {
            return;
        }
        let (l, r) = self.bytes();
        if self.keyed {
            self.spu[0].update(l);
            self.spu[1].update(r);
        } else if self.hold.late.load(Ordering::Relaxed) && !std::mem::replace(&mut self.waited, true) {
            // The stolen channel keyed off at this buffer; on at the next.
        } else {
            self.spu = [snd::SpuVolume::key_on(l), snd::SpuVolume::key_on(r)];
            self.keyed = true;
            self.hold.sounding.store(true, Ordering::Relaxed);
        }
    }

    /// The library's tick: the game's level or a stop taken in, the voice
    /// stepped; false once the library has stopped it.
    fn tick(&mut self) -> bool {
        let Some(v) = self.snd.as_mut() else { return false };
        if self.ctrl.kill.load(Ordering::Relaxed) || self.hold.stolen.load(Ordering::Relaxed) {
            return false;
        }
        if !self.released && self.ctrl.release.load(Ordering::Relaxed) {
            self.released = true;
            if !v.release() {
                return false;
            }
        }
        let bend = self.ctrl.bend.load(Ordering::Relaxed);
        if bend != self.bent {
            self.bent = bend;
            v.set_bend(bend);
        }
        if !self.stopping && self.ctrl.stop.load(Ordering::Relaxed) {
            self.stopping = true;
            v.fade(self.ctrl.stop_ticks.load(Ordering::Relaxed), -1);
        } else if !self.stopping {
            let level = self.ctrl.level.load(Ordering::Relaxed);
            if level != self.applied {
                self.applied = level;
                v.set_level(level);
            }
        }
        if !v.tick() {
            return false;
        }
        self.factor = v.factor(self.ctrl.master.load(Ordering::Relaxed));
        self.pitch = v.pitch() as f32 / 4096.0;
        true
    }

    /// The output's next frame (one of the SPU's samples: the volumes'
    /// sweeps and the envelope step once); none once it has ended. With
    /// `hi-fi-audio`'s filter (`fine`), the sample at the position through
    /// it instead of the linear blend; the position, the end and the gains
    /// are the same.
    pub(crate) fn frame(&mut self, fine: Option<&ssx3_mods::hi_fi_audio::Kernel>) -> Option<[f32; 2]> {
        match self.step(fine) {
            Step::Ended => None,
            Step::Silent => Some([0.0; 2]),
            Step::Sound { s: [s0, s1], g: [left, right], .. } => Some([s0 * left, s1 * right]),
        }
    }

    /// `positional-audio`: [`VoiceDecoder::frame`] added into the output's
    /// channels `o`, a placed voice from its azimuth (the library's plus
    /// the region's, as the game's pan takes it) through `render`, its
    /// level the power of the game's two sides; any other as the game
    /// pans it.
    pub(crate) fn frame_placed(&mut self, fine: Option<&ssx3_mods::hi_fi_audio::Kernel>, render: ssx3_mods::positional_audio::Render, o: &mut [f32; 8]) {
        use ssx3_mods::positional_audio::Render;
        let Step::Sound { s, g, mono } = self.step(fine) else { return };
        let game = [s[0] * g[0], s[1] * g[1]];
        if !self.ctrl.placed.load(Ordering::Relaxed) {
            o[0] += game[0];
            o[1] += game[1];
            return;
        }
        let az = (self.ctrl.azimuth.load(Ordering::Relaxed) as u16).wrapping_add(self.region);
        let x = if mono { s[0] } else { 0.5 * (s[0] + s[1]) } * (g[0] * g[0] + g[1] * g[1]).sqrt();
        match render {
            Render::Hrtf { strength } => {
                let [l, r] = self.placer.hrtf(x, az, strength, game);
                o[0] += l;
                o[1] += r;
            }
            Render::Speakers(layout) => self.placer.speakers(x, az, layout, o),
            Render::Stereo => {
                o[0] += game[0];
                o[1] += game[1];
            }
        }
    }

    /// The output's next frame before its gains ([`VoiceDecoder::frame`]).
    fn step(&mut self, fine: Option<&ssx3_mods::hi_fi_audio::Kernel>) -> Step {
        if self.ended {
            return Step::Ended;
        }
        if !self.keyed || self.over {
            if self.freed {
                self.end();
                return Step::Ended;
            }
            return Step::Silent;
        }
        self.spu[0].step();
        self.spu[1].step();
        self.env.step();
        if self.env.ended() {
            self.hold.sounding.store(false, Ordering::Relaxed);
            self.end();
            return Step::Ended;
        }
        let p = &*self.pcm;
        if let Some((a, b)) = p.looping {
            while self.pos >= b as f64 {
                self.pos -= (b - a) as f64;
                self.looped = true;
            }
        }
        let i = self.pos as usize;
        if i + 1 >= p.frames() {
            self.hold.sounding.store(false, Ordering::Relaxed);
            if self.freed {
                self.end();
                return Step::Ended;
            }
            self.over = true;
            return Step::Silent;
        }
        let f = (self.pos - i as f64) as f32;
        let next = match p.looping {
            Some((a, b)) if i + 1 >= b => a,
            _ => i + 1,
        };
        let sample = |c| p.at(i, c) * (1.0 - f) + p.at(next, c) * f;
        let bits = |g: &AtomicU32| f32::from_bits(g.load(Ordering::Relaxed));
        let env = self.env.gain();
        let (left, right) = (LEVEL * self.spu[0].gain() * env, LEVEL * self.spu[1].gain() * env);
        let step = f64::from(p.rate) * f64::from(self.pitch * bits(&self.ctrl.pitch)) / f64::from(OUT_RATE);
        let (s0, s1) = match fine {
            None => (sample(0), sample(1)),
            Some(k) => {
                let tap = |k: isize| -> usize {
                    match p.looping {
                        Some((a, b)) if k >= b as isize => a + (k - b as isize) as usize % (b - a),
                        Some((a, b)) if self.looped && k < a as isize => (k + (b - a) as isize).max(0) as usize,
                        _ if k < 0 => usize::MAX,
                        _ => k as usize,
                    }
                };
                let at = |k: usize, c| if k == usize::MAX { 0.0 } else { p.at(k, c) };
                if p.channels() == 1 {
                    // Away from the loop's join, straight over the samples.
                    let h = (k.taps() / 2 + 1) as f64;
                    let inside = p.looping.is_none_or(|(a, b)| self.pos + h < b as f64 && (!self.looped || self.pos - h >= a as f64));
                    let s = inside.then(|| k.sample_mono(self.pos, step, &p.data)).flatten();
                    let s = s.unwrap_or_else(|| k.sample(self.pos, step, |j| [at(tap(j), 0)])[0]);
                    (s, s)
                } else {
                    let [l, r] = k.sample(self.pos, step, |j| {
                        let t = tap(j);
                        [at(t, 0), at(t, 1)]
                    });
                    (l, r)
                }
            }
        };
        self.pos += step;
        Step::Sound { s: [s0, s1], g: [left, right], mono: p.channels() == 1 }
    }
}

/// A voice let go before it ended (a reset, the app's end) lets its
/// records go.
impl Drop for VoiceDecoder {
    fn drop(&mut self) {
        self.free(self.stamp);
    }
}

/// A slot's sound: its regions, each with its samples and its tables; a
/// request plays those whose ranges take its velocity and key.
pub struct Slot {
    regions: Vec<(Region, Arc<Pcm>, Arc<snd::Tables>)>,
}

impl Slot {
    /// A play request on it (`0x3BB0D8`): a voice for each region whose
    /// ranges take the velocity and key, sharing one control, handed to the
    /// library's thread (`lib`'s voices waiting for its next pass). With
    /// `spawn` false the library's voices are stopped at once (the voice
    /// manager had no record for it, `voice_start`), before any pass keys
    /// them on; the start's draws and records stand. On the library's own
    /// thread nothing is allocated (a start that finds no room in its
    /// lists doesn't start).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start(&self, lib: &mut crate::audio::library::Voices, master: u8, level: i32, velocity: i8, key: i8, bend: i32, azimuth: u16, pitch: f32, spawn: bool) -> Option<Voice> {
        let ctrl = lib.new_ctrl()?;
        let voice = Voice(ctrl);
        voice.0.master.store(i32::from(master), Ordering::Relaxed);
        voice.0.level.store(level, Ordering::Relaxed);
        voice.0.azimuth.store(u32::from(azimuth), Ordering::Relaxed);
        voice.0.bend.store(bend, Ordering::Relaxed);
        voice.set_pitch(pitch);
        let first = lib.pending_len();
        for (r, pcm, tables) in self.regions.iter().filter(|(r, ..)| r.plays(velocity, key)) {
            if !lib.has_room() {
                lib.note_dropped();
                continue;
            }
            let Some(flags) = lib.new_flags() else {
                lib.note_dropped();
                continue;
            };
            // The voice start (`0x3BAC90`) takes its records before any
            // draw; a region that finds none doesn't start (−9).
            if !lib.spu_alloc(pcm.channels, r.priority, &flags) {
                lib.retire_flags(flags);
                continue;
            }
            let v = snd::Voice::start_with(r, tables.clone(), lib.rand(), velocity, key, level, bend);
            voice.0.alive.fetch_add(1, Ordering::Relaxed);
            lib.push_pending(VoiceDecoder::new(pcm.clone(), voice.0.clone(), flags, v, lib.ticks()));
        }
        // More than one region started: a group, the last one marked
        // (`voice_new_group`; with one, none).
        let started = lib.pending_len() - first;
        if started > 1
            && let Some(group) = lib.new_group()
        {
            group.live.store(started as u32, Ordering::Relaxed);
            for (k, d) in lib.pending_from(first).iter().enumerate() {
                let _ = d.hold.group.set((group.clone(), k + 1 == started));
            }
            lib.retire_group(group);
        }
        if !spawn {
            voice.0.alive.store(0, Ordering::Relaxed);
            lib.stop_pending_from(first);
        }
        if !spawn || !voice.playing() {
            // Let go on the game's thread.
            lib.retire_ctrl(voice.0);
            return None;
        }
        Some(voice)
    }

    /// Slot `slot` of `bank` (parsed from `data`), each region's samples
    /// decoded from the bank (regions on the first region's stream share
    /// its samples), each looped as its region's stream says. A region that
    /// doesn't decode stays silent.
    fn load(bank: &Bank, data: &[u8], slot: usize) -> Option<Arc<Slot>> {
        let patch = bank.slots.get(slot)?.as_ref()?;
        let mut first: Option<Arc<Pcm>> = None;
        let mut regions = Vec::new();
        for (k, r) in patch.regions.iter().enumerate() {
            let read = || Pcm::from_bank(data, r).map(Arc::new);
            let pcm = if patch.own_samples(k) {
                read()
            } else {
                if first.is_none() {
                    first = read();
                }
                first.clone()
            };
            regions.extend(pcm.map(|p| (r.clone(), p, snd::Tables::of(r))));
        }
        (!regions.is_empty()).then(|| Arc::new(Slot { regions }))
    }
}

/// The loaded banks: each slot's sound, mirrored to the library's thread
/// as they change.
#[derive(Resource)]
pub struct Sounds {
    banks: HashMap<u8, BankSlots>,
    /// Each slot's length from its bank's header ([`slot_length`]), for
    /// the simulation's clock: there whether its sounds decode or not.
    lengths: HashMap<u8, Arc<Vec<Length>>>,
    lib: Option<crate::audio::library::Library>,
}

/// A slot's length as its play request starts it, from the bank's own
/// header (`ssx3_race::sound_clock`): each region the template's key and
/// velocity take (`0x3BB0D8`), its sample's frames (tag 0x85) at its rate
/// (0x84) and its pitch at that key (the fine tune and the root key, the
/// bend at its centre; no spread, no vibrato), unless it loops (0x86,
/// 0x87); its envelope's ticks, unless a segment holds for ever.
fn slot_length(bank: &Bank, slot: usize) -> Length {
    let Some(Some(patch)) = bank.slots.get(slot) else { return Length::default() };
    Length(
        patch
            .regions
            .iter()
            .filter(|r| r.plays(snd::VELOCITY, snd::KEY))
            .map(|r| {
                let mut cents = i32::from(r.fine_tune) + (i32::from(r.root_key) - i32::from(snd::KEY)) * -100;
                if r.bend_range != 0 {
                    cents += ((snd::BEND - 0x40) * i32::from(r.bend_range) * 100) >> 6;
                }
                let ratio = snd::cents_ratio(cents).max(0) as u32;
                let samples = ssx3_race::sound_clock::sample_length(u64::from(r.stream.samples()), r.stream.rate(), ratio, r.stream.looping().is_some());
                let env_ticks = if r.envelope.is_empty() { None } else { r.envelope.iter().try_fold(0u32, |n, &(t, _)| (t >= 0).then(|| n.saturating_add(t.max(1) as u32))) };
                RegionLength { samples, env_ticks }
            })
            .collect(),
    )
}

/// Every slot of a bank, its sounds decoded (`docs/formats/ea-audio.md`,
/// *Codecs*).
fn slots_of(bank: &Bank, data: &[u8]) -> BankSlots {
    Arc::new((0..bank.slots.len()).map(|slot| Slot::load(bank, data, slot)).collect())
}

fn lengths_of(bank: &Bank) -> Arc<Vec<Length>> {
    Arc::new((0..bank.slots.len()).map(|slot| slot_length(bank, slot)).collect())
}

impl FromWorld for Sounds {
    fn from_world(world: &mut World) -> Self {
        let lib = world.get_resource_or_init::<crate::audio::library::Library>().clone();
        let mut s = Sounds { banks: HashMap::new(), lengths: HashMap::new(), lib: Some(lib) };
        if let Some(r) = world.get_resource::<Resident>() {
            s.keep(r);
        }
        s.mirror();
        s
    }
}

/// The banks the sound object loads at its construction and keeps for the
/// session (`sound_construct`: `LoadingScreen.bnk` in bank 13,
/// `sound_load_loading_bank` `0x28F428`), which no race's or front end's
/// banks replace. The port reads it the first time it's wanted (the disc
/// reader takes no time), then keeps it as the game does.
#[derive(Resource, Default)]
pub struct Resident {
    banks: Vec<(u8, BankSlots, Arc<Vec<Length>>)>,
}

impl Resident {
    pub fn has(&self, bank: u8) -> bool {
        self.banks.iter().any(|(b, _, _)| *b == bank)
    }

    /// A bank read once from its file and kept; false if it isn't there.
    pub fn load(&mut self, index: u8, path: &Path) -> bool {
        let Ok(data) = ssx3_formats::data::read(path) else { return false };
        let Ok(bank) = Bank::parse(&data) else { return false };
        self.banks.push((index, slots_of(&bank, &data), lengths_of(&bank)));
        true
    }
}

/// A loaded bank's slots, shared with the library's thread
/// ([`crate::audio::library::Voices`], which the sequencer's notes and the timers'
/// sounds play from).
pub(crate) type BankSlots = Arc<Vec<Option<Arc<Slot>>>>;

impl Sounds {
    /// The world's banks from `dir` (`…/AUDIO.BIG/data/audio`): each bank's
    /// header and its slots' sounds, decoded. Missing files leave slots silent.
    pub fn load(dir: &Path) -> Self {
        let files: HashMap<String, std::path::PathBuf> = ssx3_formats::data::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().to_ascii_lowercase(), e.path()))
            .collect();
        let mut banks = HashMap::new();
        let mut lengths = HashMap::new();
        for (index, name) in WORLD_BANKS {
            let Some(path) = files.get(name) else { continue };
            let Ok(data) = ssx3_formats::data::read(path) else { continue };
            let Ok(bank) = Bank::parse(&data) else { continue };
            banks.insert(index, slots_of(&bank, &data));
            lengths.insert(index, lengths_of(&bank));
        }
        Sounds { banks, lengths, lib: None }
    }

    /// The banks handed to the library's thread.
    fn mirror(&self) {
        if let Some(lib) = &self.lib {
            lib.set_banks(self.banks.clone());
        }
    }

    /// Every bank replaced by those of `other` (a race's world banks),
    /// those resident kept.
    pub fn replace(&mut self, other: Sounds) {
        let resident: Vec<u8> = RESIDENT.iter().copied().filter(|b| self.banks.contains_key(b)).collect();
        let kept: Vec<_> = resident.iter().filter_map(|b| Some((*b, self.banks.get(b)?.clone(), self.lengths.get(b)?.clone()))).collect();
        self.banks = other.banks;
        self.lengths = other.lengths;
        for (b, slots, lengths) in kept {
            self.banks.insert(b, slots);
            self.lengths.insert(b, lengths);
        }
        self.mirror();
    }

    /// The resident banks put in (a new race's or front end's banks).
    pub fn keep(&mut self, r: &Resident) {
        for (b, slots, lengths) in &r.banks {
            self.banks.insert(*b, slots.clone());
            self.lengths.insert(*b, lengths.clone());
        }
        self.mirror();
    }

    /// One more bank into an index from its file (`BANKS.INF`'s or a
    /// grunt bank, `DATA/AUDIO/GRNT_<x>.BNK`), its sounds decoded;
    /// false if the file isn't there.
    pub fn load_bank(&mut self, index: u8, path: &Path) -> bool {
        ssx3_formats::data::read(path).is_ok_and(|d| self.load_bank_data(index, &d))
    }

    /// A bank from its bytes (a `.bnk`, or a world's kind-20 block).
    pub fn load_bank_data(&mut self, index: u8, data: &[u8]) -> bool {
        let Ok(bank) = Bank::parse(data) else { return false };
        self.banks.insert(index, slots_of(&bank, data));
        self.lengths.insert(index, lengths_of(&bank));
        self.mirror();
        true
    }

    pub fn get(&self, bank: u8, slot: usize) -> Option<Arc<Slot>> {
        self.banks.get(&bank)?.get(slot)?.clone()
    }

    /// A slot's length ([`slot_length`]; none for a bank not loaded).
    pub fn length(&self, bank: u8, slot: usize) -> Length {
        self.lengths.get(&bank).and_then(|l| l.get(slot)).cloned().unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.banks.is_empty()
    }

    /// Whether a bank is loaded (the bank manager's record in state 1).
    pub fn has_bank(&self, bank: u8) -> bool {
        self.banks.contains_key(&bank)
    }

    /// A bank let go (its sounds no longer start).
    pub fn unload_bank(&mut self, bank: u8) {
        self.lengths.remove(&bank);
        if self.banks.remove(&bank).is_some() {
            self.mirror();
        }
    }
}

/// The listener (`0x285658`, the sound object's per-viewport listener):
/// the camera, from its eye and the point it looks at (game space, cm; no
/// roll). The game takes a sound's position into the camera's space (x
/// right, y down, z ahead, as taken here: the axes' signs aren't read),
/// shifts it by 25 cm along y and −1 m along z, and works in metres.
#[derive(Debug, Clone, Copy)]
pub struct Listener {
    pub eye: Vec3,
    right: Vec3,
    down: Vec3,
    ahead: Vec3,
}

impl Listener {
    pub fn new(eye: Vec3, look: Vec3) -> Self {
        let ahead = (look - eye).normalize_or(Vec3::Y);
        let right = ahead.cross(Vec3::Z).normalize_or(Vec3::X);
        Listener { eye, right, down: ahead.cross(right), ahead }
    }

    /// A point's distance (m) and direction (rad; 0 ahead, π/2 to the
    /// right, ±π behind; the game's ×65536/2π).
    pub fn place(&self, p: Vec3) -> (f32, f32) {
        let r = p - self.eye;
        let (x, y, z) = (r.dot(self.right) * 0.01, (r.dot(self.down) + 25.0) * 0.01, (r.dot(self.ahead) - 100.0) * 0.01);
        ((x * x + y * y + z * z).sqrt(), x.atan2(z))
    }

    /// Whether a point lies within `m` metres of the camera's eye: the
    /// sound code's reach test (`0x288868`, the view's camera object
    /// `+0x20`), not the listener's shifted point.
    pub fn within(&self, p: Vec3, m: f32) -> bool {
        (p - self.eye).length_squared() < m * 100.0 * m * 100.0
    }
}

/// What the 3D update makes of a voice this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    /// 0–127, before the mix's scalar.
    pub volume: i32,
    /// The direction (radians, 0 ahead, π/2 right).
    pub azimuth: f32,
    /// SPU units, 4096 the sample's own rate.
    pub pitch: i32,
    /// Past the cutoff the voice is stopped (`Some(true)`), back within it
    /// started again from the beginning (`Some(false)`).
    pub cut: Option<bool>,
}

/// A voice placed in 3D (`0x2AC590`, the voice manager's update, run on
/// every voice each tick right after its callback): its falloff and cutoff
/// (m; `0x2A96B0` sets them per sound, 0 if not), its distance last tick,
/// and whether the cutoff has stopped it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spatial {
    pub falloff: f32,
    pub cutoff: f32,
    /// The reference volume (`+0x98`, 127 unless set): the volume is
    /// scaled by 127 / it after the falloff, then clamped.
    pub reference: i32,
    last: Option<f32>,
    pub culled: bool,
    /// No attenuation (`+0x94`, the request's `+0x24C`): no cutoff, no
    /// falloff, the callback's volume as it is (clamped); the direction
    /// and the doppler still.
    pub flat: bool,
}

impl Spatial {
    pub fn new(falloff: f32, cutoff: f32) -> Self {
        Spatial { falloff, cutoff, reference: 127, last: None, culled: false, flat: false }
    }

    /// Unattenuated (the world triggers' volumes, the crowd's voices).
    pub fn unattenuated() -> Self {
        Spatial { flat: true, ..Spatial::new(0.0, 0.0) }
    }

    /// The distance forgotten (`0x2AD538`, the resume's: every record's
    /// `+0x5C` −1), so the next update takes doppler 1 as a first one does.
    pub fn forget(&mut self) {
        self.last = None;
    }

    /// With a reference volume other than 127.
    pub fn with_reference(self, reference: i32) -> Self {
        Spatial { reference, ..self }
    }

    /// One tick: with a cutoff (`0x2AC518`), a playing voice beyond it is
    /// stopped and a stopped one within it started again; a voice in range
    /// gets the doppler pitch (`0x2AB9C8`: 1 + v / 8000, v the speed it
    /// closes at in m/s within ±894.08; 1 on its first tick), which replaces
    /// whatever pitch its callback set (`0x2ABBA0` takes the last value),
    /// its direction, and its callback's volume × ((R − d′)/R)² (`0x2AB940`;
    /// d′ = d − 0.5 m, at least 0; R the falloff, 30 m if 0; nothing from R
    /// on), out of range silence.
    pub fn update(&mut self, (d, dir): (f32, f32), volume: i32, dt: f32) -> Heard {
        let mut cut = None;
        let audible = if self.flat || self.cutoff == 0.0 {
            true
        } else if self.culled {
            self.culled = d >= self.cutoff;
            cut = (!self.culled).then_some(false);
            !self.culled
        } else {
            self.culled = self.cutoff < d;
            cut = self.culled.then_some(true);
            !self.culled
        };
        let mut heard = Heard { volume: 0, azimuth: dir, pitch: 4096, cut };
        if audible {
            let doppler = match self.last {
                Some(last) if dt > 0.0 => (8000.0 + ((last - d) / dt).clamp(-894.08, 894.08)) * 0.000125,
                _ => 1.0,
            };
            heard.pitch = (doppler * 4096.0) as i32;
            if self.flat {
                self.last = Some(d);
                return Heard { volume: volume.clamp(0, 127), ..heard };
            }
            let r = if self.falloff == 0.0 { 30.0 } else { self.falloff };
            let near = (d - 0.5).max(0.0);
            if near < r && r > 0.0 {
                let k = (r - near) / r;
                let mut v = if physical_distance() {
                    // `positional-audio`'s physical distance model.
                    (volume as f32 * ssx3_mods::positional_audio::physical_gain(near, r)) as i32
                } else {
                    (volume as f32 * k * k) as i32
                };
                if self.reference != 127 && self.reference != 0 {
                    v = v * 127 / self.reference;
                }
                heard.volume = v.clamp(0, 127);
            }
        }
        self.last = Some(d);
        heard
    }
}

/// `positional-audio`'s physical distance model on ([`Spatial::update`]
/// takes it in place of the game's falloff); off with the mod off.
static PHYSICAL_DISTANCE: AtomicBool = AtomicBool::new(false);

fn physical_distance() -> bool {
    PHYSICAL_DISTANCE.load(Ordering::Relaxed)
}

/// The output's level for the SPU's full scale: a voice's byte 127
/// (0x3FFF, full) and a stream's full-scale sample reach the console's
/// output at full scale (both cores' masters 0x3FFF, core 1's input of
/// core 0 at 0x7FFF, the AutoDMA's input at 0x7FFF: `SNDDRV.IRX`'s
/// `SNDIOP_init` and libsd's start-up, `docs/code/iop-sound.md`, *The
/// output's levels*), as the movies' streams already do here.
pub const LEVEL: f32 = 1.0;

/// The sound object's mix (`ssx3_audio::mix`): the categories' scalars, from
/// `MIX.INF` and the race's trims.
#[derive(Resource, Default)]
pub struct Mixer(pub Mix);

impl Mixer {
    /// What a category's volume 127 comes out at on a stream (the speech's
    /// deck), by a sub-index (category 4's character slots,
    /// [`Mix::scalar_for`]): the port's [`LEVEL`] × the scalar × the
    /// driver's master volume (category 0's, × 127 → 0–127).
    pub fn gain_for(&self, category: usize, sub: i32) -> f32 {
        LEVEL * self.0.scalar_for(category, sub) * f32::from(self.0.master()) / 127.0
    }

    /// What a bank voice of a category takes: its scalar and the master.
    pub fn voice(&self, category: usize) -> Gain {
        Gain { scalar: self.0.scalar(category), master: self.0.master() }
    }

    /// The same with a sub-index.
    pub fn voice_for(&self, category: usize, sub: i32) -> Gain {
        Gain { scalar: self.0.scalar_for(category, sub), master: self.0.master() }
    }
}

/// A bank voice's mix: the category's scalar, which makes the level the
/// sound object sends (`0x2ABC88`: the volume × it, truncated), and the
/// master (the library's `[0x50A45D]`, category 0's level).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gain {
    pub scalar: f32,
    pub master: u8,
}

impl Gain {
    /// The level a volume (0–127) is sent at.
    pub fn level(self, volume: i32) -> i32 {
        ((volume as f32 * self.scalar) as i32).clamp(0, 127)
    }
}

impl Voice {
    /// Applies the 3D update's result: its volume (0–127) at the mix's level
    /// ([`Gain::level`], sent past the hysteresis), the pan, and the pitch
    /// clamped as `0x2ABBA0` does, below 0x4000.
    pub fn hear(&self, h: &Heard, gain: Gain) {
        self.set_placed();
        self.0.master.store(i32::from(gain.master), Ordering::Relaxed);
        self.send(gain.level(h.volume), h.azimuth);
        self.send_pitch(h.pitch);
    }
}

/// Starting sounds from a system: the banks, and the library its voices
/// are handed to ([`crate::audio::library::Library`]).
#[derive(SystemParam)]
pub struct Audio<'w, 's> {
    sounds: Res<'w, Sounds>,
    lib: Res<'w, crate::audio::library::Library>,
    /// A tick of the `online` mod's race stepped again in a rollback
    /// (`crate::mods::online_race`): its sounds played the first time,
    /// none start now. Absent with the mod off.
    again: Option<Res<'w, crate::mods::online_race::Resim>>,
    marker: std::marker::PhantomData<&'s ()>,
}

impl Audio<'_, '_> {
    /// Starts a bank's sound at a volume (0–127, sent at `gain`'s level),
    /// azimuth (radians) and pitch: a voice for each of its regions the request takes
    /// (`0x3BB0D8`); none if the slot holds nothing or the banks aren't
    /// loaded.
    pub fn play(&mut self, bank: u8, slot: usize, gain: Gain, volume: i32, azimuth: f32, pitch: f32) -> Option<Voice> {
        if self.again.is_some() {
            return None;
        }
        let sound = self.sounds.get(bank, slot)?;
        self.lib.lock().core.voices.play(&sound, bank, slot, gain, volume, azimuth, pitch)
    }

    /// A voice record for a voice of another kind (`voice_start` with
    /// kind 2, a crowd sequence, from `0x2A83E0`; kind 3, a speech
    /// segment's stream, from `speech_play_stream` `0x285220`): held while
    /// the marker returned lives (the record ends with its sequence or its
    /// stream request, `0x2AB768`); none when all 64 are taken
    /// (`voice_record_find_free` `0x2ACC88`), when the caller stops what
    /// it started.
    pub fn claim_record(&mut self) -> Option<Voice> {
        if self.again.is_some() {
            return None;
        }
        self.lib.lock().core.voices.records.claim()
    }

    /// [`Audio::play`] for a voice without a position, in a category (and
    /// its sub-index: category 4's character slot, −1 none) at a volume: the voice
    /// manager sends it the volume × the category's scalar each audio
    /// frame as it sends a placed voice its 3D update
    /// ([`VoiceRecords::send_unplaced`]; `0x2AB4C8` → `voice_tick`).
    #[allow(clippy::too_many_arguments)]
    pub fn play_unplaced(&mut self, bank: u8, slot: usize, mixer: &Mixer, category: usize, sub: i32, volume: i32, pitch: f32) -> Option<Voice> {
        if self.again.is_some() {
            return None;
        }
        let sound = self.sounds.get(bank, slot)?;
        self.lib.lock().core.voices.play_unplaced(&sound, bank, slot, mixer, category, sub, volume, pitch)
    }

    /// The voice manager's sends to its voices without a position, in an
    /// audio frame with time ([`VoiceRecords::send_unplaced`]).
    pub fn send_unplaced(&mut self, mixer: &Mixer) {
        self.lib.lock().core.voices.records.send_unplaced(mixer);
    }

    /// Whether a bank is loaded.
    pub fn has_bank(&self, bank: u8) -> bool {
        self.sounds.has_bank(bank)
    }

    /// A slot's length from its bank's header, for the simulation's clock
    /// ([`Sounds::length`]): known in a tick stepped again too.
    pub fn length(&self, bank: u8, slot: usize) -> Length {
        self.sounds.length(bank, slot)
    }

    /// The library ([`crate::audio::library::Library`]): its sequencer, timers and
    /// voice records.
    pub fn library(&self) -> &crate::audio::library::Library {
        &self.lib
    }
}

/// Radians as the sound object's azimuth (`0x285658`: × 65536 / 2π,
/// truncated; 0 ahead, 0x4000 right).
pub fn azimuth_int(radians: f32) -> i32 {
    (radians * 65536.0 / std::f32::consts::TAU) as i32
}

/// The voice manager's records (`+0x8EC`, 64 of them): every voice the
/// sound object started (`voice_start` `0x2ACD08`), which its pause and
/// resume walk; a crowd sequence's and a speech segment's (kinds 2 and 3)
/// by a marker ([`Audio::claim_record`]). A record is taken while its
/// voice sounds (or its marker is held); the list keeps every voice it
/// was given until the game's thread prunes it ([`VoiceRecords::prune`]),
/// so that the library's thread never lets one go.
pub(crate) struct VoiceRecords(Vec<Arc<VoiceCtrl>>);

impl Default for VoiceRecords {
    fn default() -> Self {
        VoiceRecords(Vec::with_capacity(Self::ROOM))
    }
}

impl VoiceRecords {
    /// The records (`0x2ACC88` walks 64).
    pub const COUNT: usize = 64;

    /// The list's room: the records given since the game's thread last
    /// pruned it, live or not (the library's thread adds within it).
    const ROOM: usize = 1024;

    /// [`Audio::claim_record`].
    pub fn claim(&mut self) -> Option<Voice> {
        if self.taken() >= Self::COUNT {
            if log_on() {
                info!("sound: no free voice record for a sequence or stream");
            }
            return None;
        }
        self.prune();
        let marker = Voice(Arc::new(VoiceCtrl { alive: AtomicU32::new(1), ..Default::default() }));
        self.0.push(marker.0.clone());
        Some(marker)
    }

    /// Whether a record holds this voice still: it sounds, and someone
    /// besides the list holds it (a marker's caller, a voice's output).
    fn live(c: &Arc<VoiceCtrl>) -> bool {
        Arc::strong_count(c) > 1 && c.alive.load(Ordering::Relaxed) > 0
    }

    /// The records taken.
    pub(crate) fn taken(&self) -> usize {
        self.0.iter().filter(|c| Self::live(c)).count()
    }

    /// A voice's record taken; false when the list has no room (the
    /// library's thread, which mustn't grow it).
    pub(crate) fn take(&mut self, c: &Arc<VoiceCtrl>, rt: bool) -> bool {
        if rt && self.0.len() >= self.0.capacity() {
            return false;
        }
        self.0.push(c.clone());
        true
    }

    /// The records let go of since the last (the game's thread).
    pub(crate) fn prune(&mut self) {
        self.0.retain(Self::live);
        if self.0.capacity() < Self::ROOM {
            self.0.reserve(Self::ROOM - self.0.len());
        }
    }

    /// [`VoiceRecords::prune`], the records let go handed back (to be
    /// dropped once the library is let go).
    pub(crate) fn prune_out(&mut self) -> Vec<Arc<VoiceCtrl>> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.0.len() {
            if Self::live(&self.0[i]) {
                i += 1;
            } else {
                out.push(self.0.swap_remove(i));
            }
        }
        out
    }

    pub(crate) fn each(&self) -> impl Iterator<Item = Voice> + '_ {
        self.0.iter().filter(|c| Self::live(c)).cloned().map(Voice)
    }

    /// `0x2ACFD0`'s walk (`0x2AC7F0` on each record): a record not ended
    /// (`0x2AB8A8`) and not stopping (`+0x54`) gets pitch 0
    /// (`voice_set_pitch`) and level 0 (`0x2ABC88`), each past its
    /// hysteresis.
    pub(crate) fn pause_all(&mut self) {
        for v in self.each().filter(|v| !v.0.stop.load(Ordering::Relaxed)) {
            v.send_pitch(0);
            v.send_level(0);
        }
    }

    /// The voice manager's tick for the voices without a position (in an
    /// audio frame with time, `voice_tick` `0x2AB3D8`): each not ended and
    /// not stopping (`+0x54`) sent its volume × its category's scalar
    /// past the hysteresis (`0x2ABC88`), as the mix stands now.
    fn send_unplaced(&mut self, mixer: &Mixer) {
        for v in self.each().filter(|v| !v.0.stop.load(Ordering::Relaxed)) {
            let cat = v.0.mix_cat.load(Ordering::Relaxed);
            if cat >= 0 {
                let gain = mixer.voice_for(cat as usize, v.0.mix_sub.load(Ordering::Relaxed));
                v.0.master.store(i32::from(gain.master), Ordering::Relaxed);
                v.send_level(gain.level(v.0.mix_volume.load(Ordering::Relaxed)));
            }
        }
    }

    /// `0x2AD028`'s walk (`0x2AC858`): each record not ended gets pitch
    /// 0x1000 (its level waits for the next 3D update).
    pub(crate) fn resume_all(&mut self) {
        for v in self.each() {
            v.send_pitch(0x1000);
        }
    }
}

impl Voice {
    /// Marks a voice as one without a position, in a category (and its
    /// sub-index) at a volume, which the voice manager sends each audio
    /// frame ([`VoiceRecords::send_unplaced`]).
    pub(crate) fn set_unplaced(&self, category: usize, sub: i32, volume: i32) {
        self.0.mix_cat.store(category as i32, Ordering::Relaxed);
        self.0.mix_sub.store(sub, Ordering::Relaxed);
        self.0.mix_volume.store(volume, Ordering::Relaxed);
    }
}

/// A change of the sound object's pause in this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseChange {
    /// `audio_pause` (`0x289898`), as the pause menu opens: the voices
    /// paused (`voices_pause_all` `0x29CB50`), the song (`music_pause`).
    Pause,
    /// `audio_resume` (`0x2898E0`), in the audio frame (state 6) once the
    /// game-state word's pause bit is clear: after the frame's voice
    /// manager tick, the song and the voices resumed (`0x29CB98`: the
    /// world triggers kept, `wtrig_keep_all`; every distance −1,
    /// `0x2AD538`).
    Resume,
}

/// The game's audio frame (`audio_tick`, `0x285920`), at the game's rate
/// counted off the game's ticks (`ssx3_audio::frame::Pacing`: 50 a second,
/// after 5 of every 6 ticks, on PAL; 60, after each, on NTSC): how many have come and the last one's time
/// (its ticks × 1/60), and the sound object's pause. Each system does its
/// part of the frame once for each frame that comes ([`AudioFrame::take`]);
/// the voices' callbacks and 3D updates only in a frame of the voice
/// manager's ([`AudioFrame::voices`]).
#[derive(Resource, Default)]
pub struct AudioFrame {
    pacing: ssx3_audio::frame::Pacing,
    /// The GameModule's mode base (`+0x04` its fade, `mode_base_tick`
    /// `0x231D08` each tick): at full black the draw stops before the
    /// audio frame. Black as the race enters, clear after its first tick;
    /// it climbs back only as the mode is let go (`gamemodule_may_leave`,
    /// [`AudioFrame::may_leave`], `crate::mode::RaceLeave`).
    fade: ssx3_hud::loading::ModeBase,
    count: u64,
    dt: f32,
    voices: bool,
    paused: bool,
    /// The voices paused (the sound object's `+0x5FB0`, and with it the
    /// voice manager's `+0x8E8`: `voices_pause_all` `0x29CB50`, by the
    /// pause's `audio_pause` or the NIS video player's play): the voice
    /// manager's ticks pass dt 0 until `voices_resume_all` (`0x29CB98`).
    voices_held: bool,
    change: Option<PauseChange>,
    /// What this tick did to the voices' hold (`voices_pause_all` /
    /// `voices_resume_all`: the pause's, or a NIS video's play and close).
    voices_change: Option<PauseChange>,
    /// The sound object's `+0x5828`: set by `music_next_song` (`0x28F808`,
    /// the session overlay's Yes), cleared by the constructor and the
    /// resume.
    next_song: bool,
    /// The resume took `+0x5828`: the speech's stream stopped and the DJ's
    /// flags cleared (`audio_resume` `0x2898E0`).
    resume_stops_speech: bool,
}

impl AudioFrame {
    /// `gamemodule_may_leave` (`0x230E88`)'s test of the mode base
    /// (`mode_base_may_leave`): leaving from now, yes once its fade is back
    /// at 0.2 (`GenericStreamPause`'s `+0x1C`, the other test, is always 1).
    pub fn may_leave(&mut self) -> bool {
        self.fade.may_leave()
    }

    /// The mode's fade as `mode_fade_draw` draws it (its black quad's
    /// alpha; at 1 the GameModule's draw stops, `0x22B0E4`).
    pub fn fade(&self) -> f32 {
        self.fade.fade()
    }

    /// The frame's time, if one has come since `seen` (which then takes it).
    pub fn take(&self, seen: &mut u64) -> Option<f32> {
        (self.count > *seen).then(|| {
            *seen = self.count;
            self.dt
        })
    }

    /// The frames drawn since the race was made, as the main loop of a
    /// console that keeps up draws them (the frame swap's count,
    /// `gfx+0x5A74`, raised by `0x382630`, counts from boot).
    pub fn frames(&self) -> u64 {
        self.count
    }

    /// Whether the last frame ran the voice manager's tick
    /// (`voice_manager_tick` `0x2AB4C8`: its dt 0 while the manager is
    /// paused, `+0x8E8`, and `voice_tick` `0x2AB3D8` does nothing unless
    /// dt > 0): every voice's callback and 3D update.
    pub fn voices(&self) -> bool {
        self.voices
    }

    /// The voices paused (the sound object's `+0x5FB0`, by
    /// `voices_pause_all`: the pause's, or a NIS video's).
    pub fn voices_held(&self) -> bool {
        self.voices_held
    }

    /// What this tick did to the pause (`audio_pause` / `audio_resume`:
    /// the song's pause and the resume's own steps).
    pub fn change(&self) -> Option<PauseChange> {
        self.change
    }

    /// What this tick did to the voices (`voices_pause_all`, its walk
    /// `voice_manager_pause` `0x2ACFD0` over the 64 records, and
    /// `voices_resume_all` `0x29CB98`): the pause's and a NIS video's alike.
    pub fn voices_change(&self) -> Option<PauseChange> {
        self.voices_change
    }

    /// `music_next_song` changed the song (`+0x5828` set): the next
    /// resume stops the speech and clears the DJ's flags.
    pub fn set_next_song(&mut self) {
        self.next_song = true;
    }

    /// Whether this tick's resume stops the speech (`speech_stop`) and
    /// clears the DJ's flags (`dj_flags_clear`): `+0x5828` was set.
    pub fn resume_stops_speech(&self) -> bool {
        self.resume_stops_speech
    }
}

/// The sound object's timers ([`ssx3_audio::timer`]): the one table every
/// sound's timers share, which the library's thread runs (its tick list,
/// [`crate::audio::library`]: the timers' passes at the service's own moments).
/// Made anew with each race, as the port's race resources are (with it the
/// library's race state: its sequencer, voice records and SPU records).
#[derive(Resource)]
pub struct SoundTimers(crate::audio::library::Library);

impl FromWorld for SoundTimers {
    fn from_world(world: &mut World) -> Self {
        let lib = world.get_resource_or_init::<crate::audio::library::Library>().clone();
        lib.reset_race();
        SoundTimers(lib)
    }
}

/// The timers' table, held (the library's thread waits for it).
pub struct TableGuard<'a>(std::sync::MutexGuard<'a, crate::audio::library::Lib>);

impl std::ops::Deref for TableGuard<'_> {
    type Target = ssx3_audio::timer::Timers;
    fn deref(&self) -> &Self::Target {
        &self.0.core.timers
    }
}

impl std::ops::DerefMut for TableGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0.core.timers
    }
}

impl SoundTimers {
    /// The table. Holds the library: start no sound while it is held.
    pub fn table(&self) -> TableGuard<'_> {
        TableGuard(self.0.lock())
    }

    /// The timers' pass count (`+0x88`), the category queue's clock.
    pub fn count(&self) -> u32 {
        self.0.lock().core.timers.count
    }

    /// The library.
    pub fn library(&self) -> &crate::audio::library::Library {
        &self.0
    }
}

/// The sound object's category queue ([`ssx3_audio::queue`]) and the
/// voices its entries name (by the ids given here; the game's are the
/// library's handles). Kept from race to race as the game's is; its
/// deadlines are in [`SoundTimers`]' pass count, which starts again with
/// each race in the port: the deadlines are moved back by the count last
/// seen when it does.
#[derive(Resource)]
pub struct CategoryQueue {
    ring: ssx3_audio::queue::Queue,
    voices: HashMap<i32, Voice>,
    next: i32,
    seen: u32,
}

impl Default for CategoryQueue {
    fn default() -> Self {
        CategoryQueue { ring: Default::default(), voices: HashMap::new(), next: 1, seen: 0 }
    }
}

impl CategoryQueue {
    fn plays(voices: &HashMap<i32, Voice>) -> impl Fn(i32) -> bool + '_ {
        |v| voices.get(&v).is_some_and(Voice::playing)
    }

    fn stop(voices: &HashMap<i32, Voice>) -> impl FnMut(i32) + '_ {
        |v| {
            if let Some(v) = voices.get(&v) {
                v.stop();
            }
        }
    }

    /// The pass count now; a count gone back (a new race) moves the
    /// deadlines back by the last seen.
    fn now(&mut self, now: u32) -> i32 {
        if now < self.seen {
            self.ring.rebase(self.seen as i32);
        }
        self.seen = now;
        now as i32
    }

    /// `sound_category_playing` (`0x294D50`).
    pub fn playing(&self, cat: i32, sub: i32) -> bool {
        self.ring.playing(cat, sub, Self::plays(&self.voices))
    }

    /// `sound_queue` (`0x295350`) of a voice started (none: the start
    /// failed, the library's negative handle), its deadline `ticks` passes
    /// from `now`, the stop word 0 (every caller's).
    pub fn push(&mut self, cat: i32, voice: Option<&Voice>, now: u32, ticks: i32, sub: i32) {
        let id = match voice {
            Some(v) => {
                let id = self.next;
                self.next = if self.next == i32::MAX { 1 } else { self.next + 1 };
                self.voices.insert(id, v.clone());
                id
            }
            None => -1,
        };
        let deadline = self.now(now).wrapping_add(ticks);
        self.ring.push(cat, id, deadline, 0, sub, Self::stop(&self.voices));
    }

    /// `audio_race_restart`'s marker: category 0, voice 0, no deadline,
    /// unless one is queued.
    pub fn restart_marker(&mut self) {
        if !self.playing(ssx3_audio::queue::cat::RESTART, 0) {
            self.ring.push(ssx3_audio::queue::cat::RESTART, 0, -1, 0, 0, Self::stop(&self.voices));
        }
    }

    /// `sound_queue_set_deadline` (`0x295678`), `ticks` passes from `now`.
    pub fn set_deadline(&mut self, cat: i32, now: u32, ticks: i32, sub: i32) {
        let deadline = self.now(now).wrapping_add(ticks);
        self.ring.set_deadline(cat, deadline, sub);
    }

    /// `sound_queue_tick` (`0x294F30`), then the voices no entry names
    /// any more let go.
    pub fn tick(&mut self, now: u32) {
        let now = self.now(now);
        self.ring.tick(now, Self::plays(&self.voices), Self::stop(&self.voices));
        let named: std::collections::HashSet<i32> = self.ring.words().collect();
        self.voices.retain(|id, v| v.playing() && named.contains(id));
    }
}

/// The queue's category for a world instance (the game queues an
/// instance's impacts and once-sounds under its address, which no small
/// category meets): its location and id folded, with bit 30 set.
pub fn instance_category((location, id): ssx3_formats::world::model::ObjectId) -> i32 {
    ((u32::from(location) << 24 ^ id) & 0x3FFF_FFFF) as i32 | 0x4000_0000
}

/// `sound_pause_click` (`0x294C70`): MAIN 0 at the default volume, mix 5,
/// no position (`sound_play_simple`).
fn pause_click() -> (u8, usize) {
    (bank::MAIN, 0)
}

/// `OVUISound`'s play (`0x1A2FA8`): its id as a front-end sound
/// (`fe_sound` `0x294CA0`: 1 → 11, 2 → 12, 3 → 10, 4 → 13, 5 and 6 → 9),
/// that one MAIN's slot (11 → 2, 12 → 1, 10 → 4, 13 → 13, 9 → 3) played
/// through the sound object's `+0xC` interface (`0x483028`, its `+0xC`
/// `sound_play_simple` `0x2909E8`: bank 0, mix 5).
pub fn ov_ui_sound(id: u32) -> Option<usize> {
    match id {
        1 => Some(2),
        2 => Some(1),
        3 => Some(4),
        4 => Some(13),
        5 | 6 => Some(3),
        _ => None,
    }
}

/// `fe_sound` (`0x294CA0`): a front-end sound's MAIN slot (0 and 9 → 3, 1
/// and 10 → 4, 2 and 11 → 2, 3 and 12 → 1, 4 and 13 → 13, 7 → 16, 8 → 17,
/// 14 → 18, 15 → 7; 5, 6 and any other none), played through the sound
/// object's `+0xC` interface (`sound_play_simple`: bank 0, mix 5).
pub fn fe_sound_slot(n: u32) -> Option<usize> {
    match n {
        0 | 9 => Some(3),
        1 | 10 => Some(4),
        2 | 11 => Some(2),
        3 | 12 => Some(1),
        4 | 13 => Some(13),
        7 => Some(16),
        8 => Some(17),
        14 => Some(18),
        15 => Some(7),
        _ => None,
    }
}

/// `FEUISound`'s play (`feuisound_play` `0x1A2E90`): the UI's sound id as
/// a front-end sound (1 → 2, 2 → 3, 3 → 1, 4 → 4, 5 and 6 → 0; any other
/// none).
pub fn fe_ui_sound(id: u32) -> Option<u32> {
    match id {
        1 => Some(2),
        2 => Some(3),
        3 => Some(1),
        4 => Some(4),
        5 | 6 => Some(0),
        _ => None,
    }
}

/// The front end's file for bank 0 (`BANKS.INF`'s `[FE]` `MAIN`).
const FE_BANK: &str = "SSX3Menu.bnk";

/// `audio_fe_enter` (`0x285CD8`)'s sounds: the front end's trims (set 0)
/// under the options' levels, and bank 0 from `[FE]` (`SSX3Menu.bnk`).
/// (Its song, `charsel`, is `crate::audio::race_music`'s, after this.)
pub(crate) fn fe_enter(args: Res<Args>, mut sounds: ResMut<Sounds>, mut mixer: ResMut<Mixer>, career: Res<crate::save::Career>) {
    mixer.0 = Mix::front_end();
    mixer.0.apply_options(career.options, career.radio_mode);
    if args.screenshot.is_some() {
        return;
    }
    let path = extracted(&args).join("DATA/AUDIO/AUDIO.BIG/data/audio").join(FE_BANK);
    if !sounds.load_bank(bank::MAIN, &path) {
        info!("sound: no {FE_BANK} (run `ssx3-extract audio`): the front end silent");
    }
}

/// `audio_fe_leave` (`0x285F28`)'s sounds: every voice stopped and bank 0
/// unloaded.
fn fe_leave(mut sounds: ResMut<Sounds>, lib: Res<crate::audio::library::Library>) {
    let old = {
        let mut l = lib.lock();
        let records = &mut l.core.voices.records;
        for v in records.each() {
            v.kill();
        }
        std::mem::take(records)
    };
    drop(old);
    sounds.unload_bank(bank::MAIN);
}

/// The front end's UI sounds this tick (`ssx3_hud::frontend`'s, taken
/// after its tick): the UI's ids through `FEUISound` (1–6), and the
/// transition's own `fe_sound(15)` (`fe_transition_message` `0x1946E0`,
/// 0xF in the list: no UI id is above 6), each played as `fe_sound` plays
/// it, drawing from the library's numbers as the game's do.
fn fe_sounds(fe: Option<ResMut<crate::ui::frontend::Fe>>, mut audio: Audio, mixer: Res<Mixer>) {
    let Some(mut fe) = fe else { return };
    for id in fe.fe.take_sounds() {
        let n = if id == 0xF { Some(0xF) } else { fe_ui_sound(id) };
        if let Some(slot) = n.and_then(fe_sound_slot) {
            audio.play_unplaced(bank::MAIN, slot, &mixer, ssx3_audio::mix::cat::EFFECTS, 0, 127, 1.0);
        }
    }
}

/// Plays the overlays' UI sounds this tick asked for.
pub fn play_ui_sounds(audio: &mut Audio, mixer: &Mixer, ids: impl IntoIterator<Item = u32>) {
    for slot in ids.into_iter().filter_map(ov_ui_sound) {
        audio.play_unplaced(bank::MAIN, slot, mixer, ssx3_audio::mix::cat::EFFECTS, 0, 127, 1.0);
    }
}

/// Plays front-end sounds by number as `fe_sound` (`0x294CA0`) does.
pub fn play_fe_sounds(audio: &mut Audio, mixer: &Mixer, ns: impl IntoIterator<Item = u32>) {
    for slot in ns.into_iter().filter_map(fe_sound_slot) {
        audio.play_unplaced(bank::MAIN, slot, mixer, ssx3_audio::mix::cat::EFFECTS, 0, 127, 1.0);
    }
}

/// The pause's sound (`0x230AD4`–`0x230AF0`, as the pause menu opens in
/// the GameModule's tick, `crate::ui::hud::pause`): `audio_pause` (`0x289898`:
/// every voice paused, the timers held, the pause flag) and the click
/// (`sound_pause_click`, `0x294C70`), on that tick.
pub(crate) fn pause_sound(frame: &mut AudioFrame, audio: &mut Audio, mixer: &Mixer) {
    if frame.paused {
        return;
    }
    voices_pause(frame, audio);
    frame.paused = true;
    frame.change = Some(PauseChange::Pause);
    let (b, slot) = pause_click();
    audio.play_unplaced(b, slot, mixer, ssx3_audio::mix::cat::EFFECTS, 0, 127, 1.0);
}

/// `voices_pause_all` (`0x29CB50`, the NIS video player's play,
/// `nis_video_play`; and `audio_pause`'s): once (`+0x5FB0`), every voice
/// paused and the timers held, the voice manager paused (`+0x8E8`). The
/// draw after this tick runs the voice manager's tick with dt 0
/// (`voice_manager_tick` `0x2AB4C8`), so no callback or 3D update sends a
/// level or pitch over the pause's: [`frame_tick`] took this tick's frame
/// before, and its 3D update would otherwise send the voices' pitch
/// 0x1000 back at once.
pub(crate) fn voices_pause(frame: &mut AudioFrame, audio: &mut Audio) {
    if std::mem::replace(&mut frame.voices_held, true) {
        return;
    }
    let mut lib = audio.library().lock();
    lib.core.voices.records.pause_all();
    lib.core.timers.held = true;
    frame.voices = false;
    frame.voices_change = Some(PauseChange::Pause);
}

/// `voices_resume_all` (`0x29CB98`, the video player's close): every voice
/// resumed and the timers let go, once (`+0x5FB0`).
pub(crate) fn voices_resume(frame: &mut AudioFrame, audio: &mut Audio) {
    if !std::mem::replace(&mut frame.voices_held, false) {
        return;
    }
    let mut lib = audio.library().lock();
    lib.core.voices.records.resume_all();
    lib.core.timers.held = false;
    frame.voices_change = Some(PauseChange::Resume);
}

/// Each game tick, before the race's (and before the pause's check,
/// `crate::ui::hud::pause`, which pauses the sound itself, [`pause_sound`]):
/// the GameModule's tick count (none
/// with the pause menu up or while the race waits for the views), the
/// audio frame if the draw would run one after this tick (none while the
/// race waits or at the mode's fade's full black), and in it the resume
/// (`audio_resume`) once no pause holds the game. The library's service
/// runs on the mixer's thread at its own moments ([`crate::audio::library`]);
/// without an output it is run here, a tick's SPU samples each tick.
#[allow(clippy::too_many_arguments)]
pub(crate) fn frame_tick(ride: Option<Res<crate::ride::Ride>>, hud: Option<Res<crate::ui::hud::GameHud>>, stream: Option<Res<crate::world::stream::WorldStream>>, mut frame: ResMut<AudioFrame>, mixer: Res<Mixer>, mut audio: Audio) {
    frame.change = None;
    frame.voices_change = None;
    frame.resume_stops_speech = false;
    crate::audio::library::upkeep(audio.library(), Some(&mixer));
    audio.library().drive(OUT_RATE / ssx3_audio::frame::TICKS_HZ);
    let Some(ride) = ride else { return };
    // The draw policy (the game manager's `+0x34`, set by `gamemodule_tick`
    // each tick, `docs/code/main.md`): draws in pairs of ticks with two
    // players or more; with one, when the view's SkyBox value passes 0.9,
    // which no record on the disc does.
    // (In a race of the `online` mod the other players are another
    // machine's: one view.)
    let players = if ride.online { 1 } else { ride.race.racers.iter().filter(|r| matches!(r.control, ssx3_race::race::Control::Player)).count() };
    frame.pacing.policy = if players >= 2 { ssx3_audio::frame::Policy::Pairs } else { ssx3_audio::frame::Policy::Every };
    // The display's rate: the main loop's passes follow it (50 on PAL, 60
    // on NTSC: `docs/releases.md`).
    frame.pacing.frames_hz = ssx3_formats::release::current().display_hz();

    // `mode_base_tick` (`0x231D08`), early in every GameModule tick.
    frame.fade.tick();
    let black = frame.fade.black();
    let held = stream.is_some_and(|s| s.held);
    let menu = hud.as_ref().is_some_and(|h| h.pause_menu_up());
    if let Some(dt) = frame.pacing.tick(!held && !menu, !held && !black) {
        frame.count += 1;
        frame.dt = dt;
        frame.voices = dt > 0.0 && !frame.voices_held;
        // Audio state 6's last step: the pause flag set and the game-state
        // word's pause bit (gp−0x6A0 bit 1) clear.
        if frame.paused && !hud.as_ref().is_some_and(|h| h.paused()) {
            voices_resume(&mut frame, &mut audio);
            frame.paused = false;
            frame.change = Some(PauseChange::Resume);
            frame.resume_stops_speech = std::mem::take(&mut frame.next_song);
        }
    }
}

/// Each drawn frame: the game's thread's care of the library
/// ([`crate::audio::library::upkeep`]); outside a race, without an output, the
/// service run for the frame's time.
///
/// The `hi-fi-audio` seam: the mod's filter handed to the library when the
/// mod or its option changes ([`crate::audio::library::Library::set_fine`]; none
/// with it off, the game's mix).
///
/// The `positional-audio` seam: the mod's render handed to the library
/// when the mod or its options change ([`crate::audio::library::Library::set_place`];
/// none with it off, the game's pan), and its distance model to the 3D
/// update ([`Spatial::update`]; the game's with it off).
#[allow(clippy::too_many_arguments)]
fn library_frame(lib: Res<crate::audio::library::Library>, mixer: Option<Res<Mixer>>, state: Res<State<crate::mode::AppState>>, time: Res<Time<Real>>, args: Res<crate::Args>, mut fine: Local<Option<usize>>, mut place: Local<Option<ssx3_mods::positional_audio::Render>>, mut carry: Local<f64>) {
    let want = crate::mods::on(&args, ssx3_mods::Mod::HiFiAudio).then(|| ssx3_mods::hi_fi_audio::taps(&args.mod_options));
    if want != *fine {
        lib.set_fine(want);
        *fine = want;
    }
    let positional = crate::mods::on(&args, ssx3_mods::Mod::PositionalAudio);
    let want = positional.then(|| ssx3_mods::positional_audio::render(&args.mod_options, device_channels(), lib.channels()));
    if want != *place {
        lib.set_place(want);
        *place = want;
    }
    PHYSICAL_DISTANCE.store(positional && ssx3_mods::positional_audio::physical(&args.mod_options), Ordering::Relaxed);
    crate::audio::library::upkeep(&lib, mixer.as_deref());
    if *state.get() != crate::mode::AppState::Race {
        *carry += f64::from(time.delta_secs()) * f64::from(OUT_RATE);
        let n = carry.floor();
        *carry -= n;
        if !lib.drive(n.min(f64::from(OUT_RATE)) as u32) {
            *carry = 0.0;
        }
    }
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::audio::library::Library>()
            .add_audio_source::<crate::audio::library::LibrarySource>()
            .add_systems(Startup, start_library)
            .init_resource::<Resident>()
            .init_race_resource::<Sounds>()
            .init_race_resource::<Mixer>()
            .init_race_resource::<AudioFrame>()
            .init_resource::<CategoryQueue>()
            .init_race_resource::<SoundTimers>()
            .add_systems(OnEnter(crate::mode::AppState::Race), load_sounds)
            .add_systems(OnEnter(crate::mode::AppState::FrontEnd), fe_enter)
            .add_systems(OnExit(crate::mode::AppState::FrontEnd), fe_leave)
            .add_systems(Update, fe_sounds.after(crate::ui::frontend::FrontendTick).run_if(in_state(crate::mode::AppState::FrontEnd)))
            .add_systems(Last, library_frame)
            .add_systems(FixedUpdate, frame_tick.after(crate::world::stream::tick).before(crate::ride::RaceTick));
    }
}

/// The library's service ([`crate::audio::library::Service`]) handed to the
/// output, playing from the start.
/// The output's source spawned; with `positional-audio` on and speakers
/// asked for (or found), opened with their channels.
fn start_library(mut commands: Commands, lib: Res<crate::audio::library::Library>, args: Res<crate::Args>, mut sources: ResMut<Assets<crate::audio::library::LibrarySource>>) {
    if crate::mods::on(&args, ssx3_mods::Mod::PositionalAudio) {
        let device = device_channels();
        let channels = ssx3_mods::positional_audio::channels(&args.mod_options, device);
        lib.set_channels(channels);
        info!("positional-audio: the output's device has {device} channels; {channels} opened");
    }
    commands.spawn((AudioPlayer(sources.add(lib.source())), PlaybackSettings::ONCE));
}

/// The default output device's channels (its default configuration's, as
/// the output opens it), asked once; 2 without a device.
fn device_channels() -> usize {
    static CHANNELS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CHANNELS.get_or_init(|| {
        use cpal::traits::{DeviceTrait, HostTrait};
        cpal::default_host().default_output_device().and_then(|d| d.default_output_config().ok()).map_or(2, |c| usize::from(c.channels()))
    })
}

/// With `SSX3_SOUND_LOG` set, every sound started (bank, slot, volume) and
/// the music's choices are logged.
pub fn log_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SSX3_SOUND_LOG").is_some())
}

/// With `SSX3_SOUND_CLOCK` set, each change of an answer the simulation
/// takes from the sounds' clock (`ssx3_race::sound_clock`, the speech's
/// model) is logged beside the same question asked of the audio heard,
/// with its tick: the check that the two agree (`docs/code/sound.md`, *The
/// sounds' clock*).
pub fn clock_check_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SSX3_SOUND_CLOCK").is_some())
}

/// The answers last logged by [`clock_check_on`]'s check, by question.
#[derive(Default)]
pub struct ClockCheck(HashMap<String, (bool, bool)>);

impl ClockCheck {
    /// The model's and the heard answer to `what` at tick `tick`: logged
    /// when either changes.
    pub fn note(&mut self, what: &str, tick: i64, model: bool, heard: bool) {
        let last = self.0.insert(what.to_owned(), (model, heard));
        if last.is_none_or(|l| l != (model, heard)) {
            info!("sound clock: tick {tick} {what} model {} heard {}", u8::from(model), u8::from(heard));
        }
    }
}

/// The extracted dump's root, from the world's path.
pub fn extracted(args: &Args) -> &Path {
    Path::new(&args.world).ancestors().nth(6).unwrap_or(Path::new("extracted"))
}

/// A config file of `DATA/CONFIG` as `.inf` sections (none if missing).
pub fn config(args: &Args, name: &str) -> Vec<ssx3_formats::inf::Section> {
    ssx3_formats::data::read(extracted(args).join("DATA/CONFIG").join(name)).map(|b| ssx3_formats::inf::parse(&String::from_utf8_lossy(&b))).unwrap_or_default()
}

fn load_sounds(args: Res<Args>, mut sounds: ResMut<Sounds>, mut mixer: ResMut<Mixer>, career: Res<crate::save::Career>) {
    // The race's mix (the world banks' load sets the race's trims), the
    // levels the options' (the sound object's, kept from race to race in
    // the game).
    mixer.0 = Mix::race(&config(&args, "MIX.INF"));
    mixer.0.apply_options(career.options, career.radio_mode);
    if args.screenshot.is_some() {
        return;
    }
    let extracted = extracted(&args);
    let started = std::time::Instant::now();
    sounds.replace(Sounds::load(&extracted.join("DATA/AUDIO/AUDIO.BIG/data/audio")));
    if sounds.is_empty() {
        info!("sound: no banks in the data: silent");
    } else {
        info!("sound: {} banks in {:.1?}", sounds.banks.len(), started.elapsed());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn delayed_sound_can_fire_without_an_audio_frame() {
        use ssx3_audio::timer::{Call, Clock, SoundCall, Timers};
        let mut frames = ssx3_audio::frame::Pacing::default();
        let mut clock = Clock::default();
        let mut timers = Timers::default();
        for _ in 0..4 {
            frames.tick(true, true);
            clock.tick();
        }
        timers.start(ssx3_race::sound::METER_DELAY, Call::Sound(SoundCall { bank: 0, slot: 101, volume: 127, pitch: 0x1000, category: 9 }), 0, 0);
        for tick in 5..=13 {
            let frame = frames.tick(true, true);
            let mut fired = false;
            for _ in 0..clock.tick() {
                timers.pass(|_, _| {
                    fired = true;
                    true
                });
            }
            if fired {
                assert_eq!(tick, 13);
                assert!(frame.is_none());
                return;
            }
        }
        panic!("meter delay did not fire on the driver's fifteenth pass");
    }

    /// The pause: every live record pitch 0 and level 0 (one stopping
    /// left alone); the resume pitch 0x1000 and the level left at 0.
    #[test]
    fn sequences_and_streams_take_records() {
        let mut records = VoiceRecords::default();
        let held: Vec<Voice> = (0..VoiceRecords::COUNT).map(|_| records.claim().expect("a record free")).collect();
        assert!(records.claim().is_none(), "all 64 taken");
        drop(held);
        assert!(records.claim().is_some(), "freed as their markers go");
    }

    #[test]
    fn the_pause_walks_the_records() {
        let pitch = |voice: &Voice| f32::from_bits(voice.0.pitch.load(Ordering::Relaxed));
        let mut records = VoiceRecords::default();
        let make = |level: i32| {
            let v = Voice(Arc::new(VoiceCtrl::default()));
            v.0.alive.store(1, Ordering::Relaxed);
            v.send_level(level);
            v.send_pitch(0x1100);
            v
        };
        let (a, b) = (make(100), make(90));
        b.stop();
        records.0.extend([a.0.clone(), b.0.clone()]);
        records.pause_all();
        assert_eq!((pitch(&a), a.0.level.load(Ordering::Relaxed)), (0.0, 0));
        assert_eq!(b.0.level.load(Ordering::Relaxed), 90);
        records.resume_all();
        assert_eq!((pitch(&a), a.0.level.load(Ordering::Relaxed)), (1.0, 0));
    }

    #[test]
    fn pitch_sends_preserve_raw_library_requests_and_start_cache() {
        let pitch = |voice: &Voice| f32::from_bits(voice.0.pitch.load(Ordering::Relaxed));
        let voice = Voice(Arc::new(VoiceCtrl::default()));
        voice.set_pitch(1.0);
        assert_eq!(voice.0.sent_pitch.load(Ordering::Relaxed), snd::PITCH_UNSENT);
        voice.send_pitch(4096);
        voice.send_pitch(4200);
        assert_eq!(pitch(&voice), 1.0);
        voice.send_pitch(4352);
        assert_eq!(voice.0.sent_pitch.load(Ordering::Relaxed), 4352);
        assert_eq!(pitch(&voice), 4352.0 / 4096.0);
        // Notes update the library directly, without moving the manager's
        // last-sent cache or applying its threshold to the note's change.
        voice.set_pitch(4353.0 / 4096.0);
        assert_eq!(pitch(&voice), 4353.0 / 4096.0);
        assert_eq!(voice.0.sent_pitch.load(Ordering::Relaxed), 4352);
        voice.stop();
        let restarted = Voice(Arc::new(VoiceCtrl::default()));
        assert_eq!(restarted.0.sent_pitch.load(Ordering::Relaxed), snd::PITCH_UNSENT);
        restarted.send_pitch(0);
        assert_eq!(pitch(&restarted), 0.0);
    }

    pub(crate) fn wav(samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut b = b"RIFF".to_vec();
        b.extend(((36 + data.len()) as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 1, 0]);
        b.extend(22050u32.to_le_bytes());
        b.extend((22050u32 * 2).to_le_bytes());
        b.extend([2, 0, 16, 0]);
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    /// A voice alone on the library's clock, as the service runs it
    /// (`crate::audio::library::Service`): the output's frames counted from 1, a
    /// pass at every 512th with the ticks it owes; its samples interleaved.
    pub(crate) struct Solo {
        d: VoiceDecoder,
        pacer: snd::Pacer,
        frame: u64,
        ticks: u32,
        right: Option<f32>,
    }

    impl Solo {
        pub(crate) fn new(pcm: Arc<Pcm>, ctrl: Arc<VoiceCtrl>, snd: snd::Voice) -> Self {
            Solo { d: VoiceDecoder::new(pcm, ctrl, Arc::default(), snd, 0), pacer: snd::Pacer::default(), frame: 0, ticks: 0, right: None }
        }
    }

    impl Iterator for Solo {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            if let Some(r) = self.right.take() {
                return Some(r);
            }
            self.frame += 1;
            if passes_in(self.frame).0 {
                let n = self.pacer.pass();
                self.ticks += n;
                self.d.pass_begin(self.ticks);
                for _ in 0..n {
                    self.d.lib_tick();
                }
                self.d.pass_end();
            }
            let [l, r] = self.d.frame(None)?;
            self.right = Some(r);
            Some(l)
        }
    }

    fn run(pcm: Pcm, n: usize, stop_after: Option<usize>) -> (Vec<f32>, bool) {
        let ctrl = Arc::new(VoiceCtrl::default());
        let voice = Voice(ctrl.clone());
        voice.send(127, 0.0);
        voice.set_pitch(1.0);
        ctrl.alive.store(1, Ordering::Relaxed);
        let snd = snd::Voice::start(&Region::default(), &mut snd::Rand::default(), snd::VELOCITY, snd::KEY, 127);
        let mut d = Solo::new(Arc::new(pcm), ctrl, snd);
        let mut out = Vec::new();
        for k in 0..n {
            if stop_after == Some(k) {
                voice.stop();
            }
            match d.next() {
                Some(s) => out.push(s),
                None => break,
            }
        }
        (out, voice.playing())
    }

    #[test]
    fn one_shots_end_and_loops_go_round() {
        let samples: Vec<i16> = (0..1000).map(|i| (i * 30) as i16).collect();
        let (out, playing) = run(Pcm::from_wav(&wav(&samples), None).unwrap(), 10_000, None);
        // Silent until the first service pass keys it on (512 SPU samples,
        // the output's frames), then 1000 frames at 22,050 Hz, mixed at
        // 48,000: about 2177 stereo frames; then silent until the next pass
        // lets it go (the sixth, at frame 3,072).
        assert!(!playing && out.len() == 2 * 3071, "{}", out.len());
        assert!(out[..1022].iter().all(|&s| s == 0.0) && out[1024..1040].iter().any(|&s| s != 0.0));
        assert!(out[2 * 2700..].iter().all(|&s| s == 0.0));
        let (out, playing) = run(Pcm::from_wav(&wav(&samples), Some((100, 900))).unwrap(), 10_000, None);
        assert!(playing && out.len() == 10_000);
        // A stop fades out over 25 of the library's ticks (10 ms each), then
        // the key-off's release (64 SPU samples).
        let (out, playing) = run(Pcm::from_wav(&wav(&samples), Some((100, 900))).unwrap(), 100_000, Some(2000));
        let ticks = (OUT_RATE / snd::TICK_HZ * 2) as usize;
        assert!(!playing && (2000 + 23 * ticks..=2000 + 27 * ticks).contains(&out.len()), "{}", out.len());
    }

    /// The release after a library stop: the voice no longer plays for the
    /// game at once, while the SPU's envelope runs down over 64 samples at
    /// 48 kHz (as many output frames).
    #[test]
    fn a_stop_keys_off_and_releases() {
        let pcm = Arc::new(Pcm::from_wav(&wav(&[16384; 2000]), Some((0, 1000))).unwrap());
        let ctrl = Arc::new(VoiceCtrl::default());
        let voice = Voice(ctrl.clone());
        voice.send(127, 0.0);
        ctrl.alive.store(1, Ordering::Relaxed);
        let snd = snd::Voice::start(&Region::default(), &mut snd::Rand::default(), snd::VELOCITY, snd::KEY, 127);
        let mut d = Solo::new(pcm, ctrl, snd);
        let held = frames(&mut d, 1000);
        assert!(held[..511].iter().all(|&(l, r)| l == 0.0 && r == 0.0) && held[999].0 > 0.0);
        voice.kill();
        // Killed at the next pass: the game sees it gone, the sound fades.
        let mut waited = 0;
        while voice.playing() {
            frames(&mut d, 1);
            waited += 1;
            assert!(waited <= 512);
        }
        let tail: Vec<f32> = std::iter::from_fn(|| d.next().zip(d.next()).map(|(l, _)| l)).collect();
        assert!(!voice.playing());
        assert!((55..=62).contains(&tail.len()), "{}", tail.len());
        assert!(tail[0] > tail[30] && tail[30] > 0.0);
    }

    /// A steal of a channel still sounding keys the new voice on a pass
    /// late; of one whose sample has played out (or not yet keyed on), at
    /// once. The holds the records let go are handed back, not dropped.
    #[test]
    fn a_stolen_channel_still_sounding_keys_on_late() {
        for sounding in [true, false] {
            let mut spu = SpuVoices::default();
            let mut retired = Vec::new();
            let mut alloc = |spu: &mut SpuVoices, priority| {
                let f = Arc::new(SpuFlags::default());
                assert!(spu.alloc(1, priority, &f, 0, &mut |old| retired.push(old)));
                f
            };
            let held: Vec<Arc<SpuFlags>> = (0..snd::SPU_VOICES).map(|_| alloc(&mut spu, 1)).collect();
            for f in &held {
                f.sounding.store(sounding, Ordering::Relaxed);
            }
            let new = alloc(&mut spu, 2);
            assert!(held.iter().any(|f| f.stolen.load(Ordering::Relaxed)));
            assert_eq!(new.late.load(Ordering::Relaxed), sounding);
            assert_eq!(retired.len(), 1);
        }
    }

    /// A held voice's stereo frames.
    fn frames(d: &mut Solo, n: usize) -> Vec<(f32, f32)> {
        (0..n).map(|_| (d.next().unwrap(), d.next().unwrap())).collect()
    }

    /// The pan by the library's speaker tables: ahead each side's byte at
    /// 181/255 (90 of 127), a quarter turn right (0x4000) all on the right;
    /// a level dropped from 127 to nothing goes at the next pass and the
    /// SPU sweeps it down over about 3 ms (0xA01B) rather than at once.
    #[test]
    fn voices_pan_and_sweep() {
        let pcm = Arc::new(Pcm::from_wav(&wav(&[16384; 2000]), Some((0, 1000))).unwrap());
        let start = |azimuth: f32| {
            let ctrl = Arc::new(VoiceCtrl::default());
            let voice = Voice(ctrl.clone());
            voice.send(127, azimuth);
            ctrl.alive.store(1, Ordering::Relaxed);
            let snd = snd::Voice::start(&Region::default(), &mut snd::Rand::default(), snd::VELOCITY, snd::KEY, 127);
            let mut d = Solo::new(pcm.clone(), ctrl, snd);
            // Keyed on at the first pass (frame 512), the envelope full
            // three SPU samples on.
            frames(&mut d, 515);
            (voice, d)
        };
        let at = |byte: i32| 0.5 * LEVEL * (byte * 258) as f32 / 32768.0 * (0x7FFF as f32 / 32768.0);
        let near = |(l, r): (f32, f32), (a, b): (f32, f32)| (l - a).abs() < 1e-6 && (r - b).abs() < 1e-6;
        let (_, mut d) = start(0.0);
        assert!(near(frames(&mut d, 1)[0], (at(90), at(90))));
        let (voice, mut d) = start(std::f32::consts::FRAC_PI_2);
        assert!(near(frames(&mut d, 1)[0], (0.0, at(127))));
        // Turned ahead within 0x1FF: not sent; past it, sent.
        voice.send(127, std::f32::consts::FRAC_PI_2 - 0.04);
        assert_eq!(voice.0.azimuth.load(Ordering::Relaxed), 0x4000);
        voice.send(127, 0.0);
        assert_eq!(voice.0.azimuth.load(Ordering::Relaxed), 0);
        // The level dropped, once the turn's sweeps have settled.
        frames(&mut d, 5000);
        assert!(near(frames(&mut d, 1)[0], (at(90), at(90))));
        voice.send(0, 0.0);
        let out = frames(&mut d, 1000);
        let first_lower = out.iter().position(|&(_, r)| r < out[0].1).unwrap();
        let silent = out.iter().position(|&(_, r)| r == 0.0).unwrap();
        assert!(first_lower < 512, "{first_lower}");
        assert!((100..170).contains(&(silent - first_lower)), "{}", silent - first_lower);
        assert!(out[first_lower + 50].1 > 0.0 && out[first_lower + 50].1 < out[0].1);
    }

    /// Every world bank's sounds through the library's voices, a second
    /// each, when the dump's banks are there: each slot keeps every
    /// region the game's request plays, those on samples of their own (49)
    /// with their own (as long as their stream says), and no voice blows past the
    /// output's full scale (the dump at `SSX3_EXTRACTED`, else at the
    /// repository's root).
    #[test]
    fn the_world_banks_play() {
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        let dir = root.join("DATA/AUDIO/AUDIO.BIG/data/audio");
        let sounds = Sounds::load(&dir);
        if sounds.is_empty() {
            return;
        }
        let mut rand = snd::Rand::default();
        let (mut played, mut regions, mut own) = (0, 0, 0);
        for (index, name) in WORLD_BANKS {
            let Some(bank) = ssx3_formats::data::read(dir.join(name)).ok().and_then(|d| Bank::parse(&d).ok()) else { continue };
            for (k, patch) in bank.slots.iter().enumerate() {
                let Some(patch) = patch else { continue };
                let slot = sounds.get(index, k).unwrap_or_else(|| panic!("{name} slot {k}"));
                played += 1;
                let plays: Vec<_> = (0..patch.regions.len()).filter(|&r| patch.regions[r].plays(snd::VELOCITY, snd::KEY)).collect();
                assert_eq!(slot.regions.iter().filter(|(r, ..)| r.plays(snd::VELOCITY, snd::KEY)).count(), plays.len(), "{name} slot {k}");
                own += plays.iter().filter(|&&r| patch.own_samples(r)).count();
                for (r, pcm, _) in &slot.regions {
                    regions += 1;
                    assert_eq!(pcm.frames(), r.stream.samples() as usize, "{name} slot {k}");
                    let ctrl = Arc::new(VoiceCtrl::default());
                    ctrl.level.store(127, Ordering::Relaxed);
                    ctrl.master.store(115, Ordering::Relaxed);
                    ctrl.alive.store(1, Ordering::Relaxed);
                    let v = snd::Voice::start(r, &mut rand, snd::VELOCITY, snd::KEY, 127);
                    let d = Solo::new(pcm.clone(), ctrl, v);
                    let peak = d.take(OUT_RATE as usize * 2).fold(0f32, |m, x| m.max(x.abs()));
                    assert!(peak <= 1.0, "peak {peak}");
                }
            }
        }
        assert!(played > 100 && regions >= played && own == 49, "{played} sounds, {regions} regions, {own} on samples of their own");
    }

    /// The crowd's sequences (`AUDIO.BIG`'s `.eam`) through the library's
    /// sequencer on the CROWD bank's voices, the library's service run
    /// offline (`crate::audio::library::Service`: the sequencer ticked in its
    /// passes' tick lists, its notes started there and mixed with the
    /// voices) at the level a CROWD volume's full weight takes in a race
    /// (127 × category 5's scalar, the master at 127), when the dump has
    /// them: each sounds for as long as its notes' samples at their keys
    /// (the cheers' patch 9.4 s at its root, the falls' 3.1 s, the
    /// anticipation's 3.9 s; ±2 semitones of spread on the cheers and
    /// falls), its notes released at 20 s, past their end; nothing clips.
    /// With `SSX3_RENDER` set to a folder, each is written there as a WAV.
    #[test]
    fn the_crowd_sequences_render() {
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        let dir = root.join("DATA/AUDIO/AUDIO.BIG/data/audio");
        let sounds = Sounds::load(&dir);
        if !sounds.has_bank(bank::CROWD) {
            return;
        }
        // A CROWD volume's full weight (127) at the race's mix of its
        // category (5), as the 3D update sends it.
        let mix = ssx3_formats::data::read(root.join("DATA/CONFIG/MIX.INF")).map(|b| Mix::race(&ssx3_formats::inf::parse(&String::from_utf8_lossy(&b)))).unwrap_or_default();
        let level = Gain { scalar: mix.scalar(ssx3_audio::mix::cat::EFFECTS), master: 127 }.level(127);
        let out = std::env::var_os("SSX3_RENDER").map(std::path::PathBuf::from);
        let mut rendered = 0;
        for name in ["Cheer10", "Cheer20", "Cheer30", "Ahh10", "Ahh20", "Ahh30", "Anticipation10", "Anticipation20", "Anticipation30"] {
            let Ok(data) = ssx3_formats::data::read(dir.join(format!("{name}.eam"))) else { continue };
            let eam = Arc::new(ssx3_formats::eam::parse(&data).unwrap());
            let lib = crate::audio::library::Library::default();
            lib.set_fine(std::env::var("SSX3_RENDER_FINE").ok().and_then(|t| t.parse().ok()));
            lib.set_banks(sounds.banks.clone());
            crate::audio::library::upkeep(&lib, None);
            let mut service = crate::audio::library::Service::offline(&lib);
            let h = {
                let mut l = lib.lock();
                let (s, notes) = l.core.seq();
                let h = s.play(eam, u16::from(bank::CROWD), -1, 0, 0, 0x1000, 0x1000).unwrap();
                s.set_level(h, level, notes);
                h
            };
            let mut mix: Vec<f32> = Vec::new();
            loop {
                let (playing, ticks) = {
                    let mut l = lib.lock();
                    (l.core.seq().0.playing(h), l.core.voices.ticks())
                };
                if !playing || ticks >= 3000 {
                    break;
                }
                for _ in 0..512 {
                    mix.extend(service.frame());
                }
                crate::audio::library::upkeep(&lib, None);
            }
            let ticks = lib.lock().core.voices.ticks();
            let peak = mix.iter().fold(0f32, |m, x| m.max(x.abs()));
            let last = mix.iter().rposition(|x| x.abs() > 1e-4).unwrap_or(0) / 2;
            let heard = last as f32 / OUT_RATE as f32;
            // The sequence holds its notes 20 s, then waits for them.
            assert!((2000..2100).contains(&ticks), "{name}: {ticks} ticks");
            let (lo, hi) = if name.starts_with("Cheer") { (6.5, 11.0) } else if name.starts_with("Ahh") { (2.2, 4.0) } else { (3.0, 4.6) };
            assert!(heard > lo && heard < hi, "{name}: heard for {heard:.2} s");
            assert!(peak > 0.05 && peak <= 1.0, "{name}: peak {peak}");
            assert_eq!(lib.late_passes(), 0);
            if let Some(out) = &out {
                std::fs::create_dir_all(out).unwrap();
                std::fs::write(out.join(format!("{name}.wav")), wav_stereo(&mix)).unwrap();
                eprintln!("{name}: level {level}, {ticks} ticks, heard {heard:.2} s, peak {peak:.3}");
            }
            rendered += 1;
        }
        assert_eq!(rendered, 9);
    }

    /// 32-bit float stereo at the output's rate (the mix's samples as they
    /// are, unclipped and unrounded, so renders compare exactly).
    pub(crate) fn wav_stereo(samples: &[f32]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut b = b"RIFF".to_vec();
        b.extend(((36 + data.len()) as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([3, 0, 2, 0]);
        b.extend(OUT_RATE.to_le_bytes());
        b.extend((OUT_RATE * 8).to_le_bytes());
        b.extend([8, 0, 32, 0]);
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    /// A slot of one region on a sample of `n` frames (22,050 Hz), as a
    /// bank's.
    pub(crate) fn test_slot(n: usize, looping: Option<(u32, u32)>) -> Arc<Slot> {
        test_slot_panned(n, looping, 0)
    }

    /// The same with the region's pan (64 the middle; 0, a default
    /// region's, hard left).
    pub(crate) fn test_slot_panned(n: usize, looping: Option<(u32, u32)>, pan: i8) -> Arc<Slot> {
        let samples: Vec<i16> = (0..n).map(|i| ((i * 37) % 20000) as i16).collect();
        let r = Region { pan, ..Region::default() };
        let pcm = Arc::new(Pcm::from_wav(&wav(&samples), looping).unwrap());
        Arc::new(Slot { regions: vec![(r.clone(), pcm, snd::Tables::of(&r))] })
    }

    /// One of the library's sequences: a note on and off on the bank's
    /// slot 0 every `gap` ticks, `n` times.
    pub(crate) fn test_sequence(n: usize, gap: u8) -> Arc<ssx3_formats::eam::Eam> {
        use ssx3_formats::eam::{Kind, Record};
        let mut records = vec![Record { kind: Kind::Program { channel: 0, program: 0 }, wait: 0 }];
        for k in 0..n {
            let key = 55 + (k % 10) as u8;
            records.push(Record { kind: Kind::NoteOn { channel: 0, key, velocity: 100 }, wait: gap });
            records.push(Record { kind: Kind::NoteOff { channel: 0, key, velocity: 0 }, wait: 0 });
        }
        records.push(Record { kind: Kind::End, wait: 0 });
        Arc::new(ssx3_formats::eam::Eam { records })
    }

    /// The listener sits 1 m ahead of the eye and 25 cm up; the falloff is quadratic,
    /// the cutoff stops and restarts, the doppler follows the closing speed.
    #[test]
    fn the_games_3d_update() {
        let l = Listener::new(Vec3::ZERO, Vec3::Y * 1000.0);
        let (d, dir) = l.place(Vec3::new(0.0, 100.0, 25.0));
        assert!(d.abs() < 1e-4 && dir.abs() < 1e-4, "{d} {dir}");
        let (d, dir) = l.place(Vec3::new(500.0, 100.0, 25.0));
        assert!((d - 5.0).abs() < 1e-4 && (dir - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "{d} {dir}");
        let mut s = Spatial::new(100.0, 100.0);
        let h = s.update((50.5, 0.0), 127, 1.0 / 60.0);
        assert_eq!((h.volume, h.pitch, h.cut), (31, 4096, None));
        // Closing at 6 m/s: 1 + 6/8000.
        let h = s.update((50.4, 0.0), 127, 1.0 / 60.0);
        assert_eq!(h.pitch, (4096.0 * (1.0 + 6.0 / 8000.0_f64)) as i32);
        assert_eq!(s.update((101.0, 0.0), 127, 1.0 / 60.0).cut, Some(true));
        assert_eq!(s.update((100.5, 0.0), 127, 1.0 / 60.0), Heard { volume: 0, azimuth: 0.0, pitch: 4096, cut: None });
        assert_eq!(s.update((99.0, 0.0), 127, 1.0 / 60.0).cut, Some(false));
        // No falloff set: 30 m.
        assert_eq!(Spatial::new(0.0, 0.0).update((30.5, 0.0), 127, 1.0 / 60.0).volume, 0);
        // Unattenuated: the volume as given at any distance, clamped.
        let mut flat = Spatial::unattenuated();
        assert_eq!((flat.update((500.0, 0.0), 90, 1.0 / 60.0).volume, flat.update((500.0, 0.0), 140, 1.0 / 60.0).volume), (90, 127));
    }
}
