//! EA's sound library's thread on the mixer (`docs/code/sound.md`, *The
//! library's voices*, *The service*; `docs/code/iop-sound.md`, *SNDDRV*).
//!
//! The library's service (`0x3C14F8`) is woken by the IOP once each half
//! of the driver's AutoDMA buffer, 512 of the SPU's samples (93.75 times a
//! second), and in each wake runs the library's ticks it owes
//! (`0x3B5090(94)`: one, or two for 6 wakes in 94), each tick its tick list
//! (`0x3B5140`: the timers' `0x2AD6C0`, the sequencer's `0x3B9208`) and
//! then every voice's tick; then it mixes the EE's software voices (every
//! stream: the song's main stream and loops, the speech, a movie's audio:
//! `eemix_render` `0x3C84B8`, a block of 384 samples at 36 kHz, one float
//! buffer a channel) and sends the IOP the tag buffer, whose voices the
//! driver keys on and sets (`SNDIOP_updatevoices`), and the EE's block,
//! which it raises to 48 kHz once (`SNDIOP_ee36_iop24`).
//!
//! Here the mixer's own thread is that service: one source ([`Service`])
//! holds every bank voice the library plays ([`VoiceDecoder`]), counts the
//! SPU's samples, and at each pass runs the ticks, the tick list (the
//! timers' calls and the sequencer's notes start their voices there and
//! then), the voices' ticks and the driver's look, and the EE mix of every
//! registered stream ([`EeStream`]). The game's thread starts voices into
//! the library's list of those waiting for the next pass ([`Voices`]), as
//! its play request makes a voice the next pass keys on.
//!
//! The audio thread never blocks and never allocates: the library is
//! shared behind a mutex the service only *tries* at a pass (a pass that
//! finds it held runs at the next sample, counted as late,
//! [`Library::late_passes`]); its lists have room made by the game's thread
//! ([`upkeep`]), which also takes back what the service let go (the ended
//! voices, the controls and holds it dropped), so that nothing is freed on
//! the audio thread either.
//!
//! With the `hi-fi-audio` mod on (`docs/mods.md`), the library holds its
//! filter ([`Library::set_fine`]): the streams then mix straight into a
//! block at the output's rate ([`EeStream::mix_fine`]), the voices read
//! their samples through the filter, and the mix ends in a limiter instead
//! of the raise; with it off, none of that runs.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use ssx3_audio::music::{TimerPost, TimerView};
use ssx3_audio::timer::{Call, SoundCall, Timers};
use ssx3_audio::{eemix, seq, snd};
use ssx3_mods::hi_fi_audio::{Kernel, Limiter};

use crate::audio::{BankSlots, Gain, Mixer, OUT_RATE, Slot, SpuFlags, SpuVoices, Voice, VoiceCtrl, VoiceDecoder, VoiceGroup, VoiceRecords, log_on};

/// The EE mix's samples a service pass: the driver's 512 at 48 kHz are
/// 384 at the mix's 36 kHz (`eemix_render`'s count).
pub const BLOCK: usize = 384;

/// The output's frames a service pass (48 kHz): the block the streams mix
/// straight into with `hi-fi-audio` on.
pub const PASS: usize = 512;

/// A stream's step at the output's rate with `hi-fi-audio` on: its step at
/// the EE mix's 36 kHz × 36 / 48, so it stands where the game's would at
/// each pass.
pub const FINE_STEP: f64 = 0.75;

/// The room of the voice lists (the voices sounding, those waiting for a
/// pass, those let go), well past the SPU's 48.
const ROOM: usize = 256;

/// The fresh controls and holds kept for the library's thread's starts.
const SPARE: usize = 64;

/// The streams the EE mix can hold at once.
const STREAMS: usize = 8;

/// One of the EE's software voices' sources as the mix asks it for a
/// pass's block (`eemix_block`: its source object's first method).
pub trait EeStream: Send {
    /// The pass's block of the EE mix (36 kHz): this stream's samples, at
    /// their gains, added into `out` (whose first sample is the pass's).
    fn mix(&mut self, out: &mut [[f32; 2]; BLOCK]);

    /// `hi-fi-audio`'s block instead: the pass's output frames (48 kHz),
    /// this stream's samples resampled straight to them through `k`, its
    /// steps × [`FINE_STEP`] (the same positions at each pass), at their
    /// gains, added into `out`.
    fn mix_fine(&mut self, out: &mut [[f32; 2]; PASS], k: &Kernel);
}

/// The last samples of a stream's part before the one sounding, which
/// `hi-fi-audio`'s filter reads across the join (the part itself may have
/// left the queue): [`Tail::TAIL`] frames, the most the filter reaches
/// back. Kept in place: nothing allocated on the mixer's thread.
#[derive(Clone)]
pub struct Tail([[f32; 2]; Tail::TAIL]);

impl Default for Tail {
    fn default() -> Self {
        Tail([[0.0; 2]; Tail::TAIL])
    }
}

impl Tail {
    pub const TAIL: usize = 128;

    /// The tail of a part of `frames` frames (`at(i)`, its frame `i`).
    pub fn take(&mut self, frames: usize, at: impl Fn(usize) -> [f32; 2]) {
        for (k, t) in self.0.iter_mut().enumerate() {
            *t = (frames + k).checked_sub(Self::TAIL).map_or([0.0; 2], &at);
        }
    }

    /// Silence before the part (a voice started afresh).
    pub fn clear(&mut self) {
        self.0 = [[0.0; 2]; Self::TAIL];
    }

    /// Frame `j` < 0 of the part sounding: the part before's `-j`th from
    /// its end.
    pub fn at(&self, j: isize) -> [f32; 2] {
        Self::TAIL.checked_add_signed(j).and_then(|k| self.0.get(k)).copied().unwrap_or([0.0; 2])
    }
}

/// A stream registered with the EE mix.
pub type Stream = Arc<Mutex<dyn EeStream>>;

/// Who a stream belongs to (one of each at a time: a new one replaces the
/// last).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    RaceMusic,
    FeMusic,
    RaceSpeech,
    FeSpeech,
    Movie,
}

/// What a timer's call left the game's thread (made at its next tick):
/// the music's, or `rider_place_line_timer`'s rider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Post {
    Music(TimerPost),
    PlaceLine(i32),
}

/// The library's voices and what starting one takes: the voice manager's
/// records, the SPU's, the library's random numbers, the banks, the
/// sequencer's notes, and the lists the game's thread keeps room in.
pub struct Voices {
    pub(crate) records: VoiceRecords,
    spu: SpuVoices,
    rand: snd::Rand,
    banks: HashMap<u8, BankSlots>,
    /// The mix as the game's thread last left it (the timers' sounds'
    /// categories) and the driver's master (the notes').
    mixer: Mixer,
    note_master: u8,
    /// The sequencer's notes' voices by the ids it holds.
    notes: Vec<(u32, Voice)>,
    next_note: u32,
    /// Voices started since the last pass, waiting for it.
    pending: Vec<VoiceDecoder>,
    /// What the library's thread let go, for the game's thread to drop.
    graveyard: Vec<VoiceDecoder>,
    trash: Vec<Arc<VoiceCtrl>>,
    trash_flags: Vec<Arc<SpuFlags>>,
    trash_groups: Vec<Arc<VoiceGroup>>,
    /// Fresh controls and holds for the library's thread's starts.
    spare: Vec<Arc<VoiceCtrl>>,
    spare_flags: Vec<Arc<SpuFlags>>,
    spare_groups: Vec<Arc<VoiceGroup>>,
    /// The library's tick count (`0x50A468`).
    ticks: u32,
    /// On the library's thread (in a pass): nothing allocated.
    rt: bool,
    /// Starts the library's thread couldn't make for want of room.
    dropped: u32,
}

impl Default for Voices {
    fn default() -> Self {
        Voices {
            records: VoiceRecords::default(),
            spu: SpuVoices::default(),
            rand: snd::Rand::default(),
            banks: HashMap::new(),
            mixer: Mixer::default(),
            note_master: 127,
            notes: Vec::with_capacity(64),
            next_note: 0,
            pending: Vec::with_capacity(ROOM),
            graveyard: Vec::with_capacity(ROOM),
            trash: Vec::with_capacity(ROOM),
            trash_flags: Vec::with_capacity(ROOM),
            trash_groups: Vec::with_capacity(ROOM),
            spare: Vec::with_capacity(SPARE),
            spare_flags: Vec::with_capacity(SPARE),
            spare_groups: Vec::with_capacity(SPARE),
            ticks: 0,
            rt: false,
            dropped: 0,
        }
    }
}

/// Puts `x` in `list` unless that would grow it on the library's thread
/// (then it is dropped there, which a full list makes rare; counted).
fn keep<T>(list: &mut Vec<T>, x: T, rt: bool, dropped: &mut u32) {
    if rt && list.len() >= list.capacity() {
        *dropped += 1;
        return;
    }
    list.push(x);
}

impl Voices {
    /// A fresh control for a play.
    pub(crate) fn new_ctrl(&mut self) -> Option<Arc<VoiceCtrl>> {
        match self.spare.pop() {
            Some(c) => Some(c),
            None if !self.rt => Some(Arc::default()),
            None => {
                self.dropped += 1;
                None
            }
        }
    }

    pub(crate) fn new_flags(&mut self) -> Option<Arc<SpuFlags>> {
        match self.spare_flags.pop() {
            Some(c) => Some(c),
            None if !self.rt => Some(Arc::default()),
            None => None,
        }
    }

    pub(crate) fn new_group(&mut self) -> Option<Arc<VoiceGroup>> {
        match self.spare_groups.pop() {
            Some(c) => Some(c),
            None if !self.rt => Some(Arc::default()),
            None => None,
        }
    }

    pub(crate) fn retire_flags(&mut self, f: Arc<SpuFlags>) {
        keep(&mut self.trash_flags, f, self.rt, &mut self.dropped);
    }

    pub(crate) fn retire_group(&mut self, g: Arc<VoiceGroup>) {
        keep(&mut self.trash_groups, g, self.rt, &mut self.dropped);
    }

    pub(crate) fn retire_ctrl(&mut self, c: Arc<VoiceCtrl>) {
        keep(&mut self.trash, c, self.rt, &mut self.dropped);
    }

    /// `voice_alloc` for a region's voice (its hold `flags`), at the
    /// library's tick count.
    pub(crate) fn spu_alloc(&mut self, n: usize, priority: i8, flags: &Arc<SpuFlags>) -> bool {
        let Voices { spu, trash_flags, rt, dropped, ticks, .. } = self;
        spu.alloc(n, priority, flags, *ticks, &mut |old| keep(trash_flags, old, *rt, dropped))
    }

    pub(crate) fn rand(&mut self) -> &mut snd::Rand {
        &mut self.rand
    }

    pub(crate) fn ticks(&self) -> u32 {
        self.ticks
    }

    pub(crate) fn note_dropped(&mut self) {
        self.dropped += 1;
    }

    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Whether another voice can wait for the pass (always on the game's
    /// thread, which may grow the list).
    pub(crate) fn has_room(&self) -> bool {
        !self.rt || self.pending.len() < self.pending.capacity()
    }

    pub(crate) fn push_pending(&mut self, d: VoiceDecoder) {
        self.pending.push(d);
    }

    pub(crate) fn pending_from(&self, first: usize) -> &[VoiceDecoder] {
        &self.pending[first..]
    }

    /// The voices from `first` on stopped before any pass keys them on
    /// (`snd_voice_stop`): their records let go at the tick count, the
    /// voices to the graveyard.
    pub(crate) fn stop_pending_from(&mut self, first: usize) {
        let stamp = self.ticks;
        while self.pending.len() > first {
            let Some(mut d) = self.pending.pop() else { break };
            d.discard(stamp);
            let rt = self.rt;
            keep(&mut self.graveyard, d, rt, &mut self.dropped);
        }
    }

    /// The sound object's play (`audio_play` → the library's play request
    /// and `voice_start` `0x2ACD08`): a voice for each region of the slot
    /// the template's request takes, at the volume × the gain's scalar and
    /// the master, azimuth (radians) and pitch; with all 64 voice records
    /// taken (`voice_record_find_free` `0x2ACC88`) the library's voices are
    /// stopped at once, before any pass keys them on, their start's draws
    /// standing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn play(&mut self, sound: &Slot, bank: u8, slot: usize, gain: Gain, volume: i32, azimuth: f32, pitch: f32) -> Option<Voice> {
        if log_on() && !self.rt {
            info!("sound: bank {bank} slot {slot} at {volume}");
        }
        let full = self.records.taken() >= VoiceRecords::COUNT;
        let voice = sound.start(self, gain.master, gain.level(volume), snd::VELOCITY, snd::KEY, snd::BEND, crate::audio::azimuth_int(azimuth) as u16, pitch, !full)?;
        if full {
            if log_on() && !self.rt {
                info!("sound: no free voice record for bank {bank} slot {slot}");
            }
            return None;
        }
        if !self.records.take(&voice.0, self.rt) {
            voice.kill();
            self.dropped += 1;
            return None;
        }
        Some(voice)
    }

    /// [`Voices::play`] for a voice without a position, in a category (and
    /// its sub-index) at a volume, which the voice manager then sends each
    /// audio frame.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn play_unplaced(&mut self, sound: &Slot, bank: u8, slot: usize, mixer: &Mixer, category: usize, sub: i32, volume: i32, pitch: f32) -> Option<Voice> {
        let v = self.play(sound, bank, slot, mixer.voice_for(category, sub), volume, 0.0, pitch)?;
        v.set_unplaced(category, sub, volume);
        Some(v)
    }

    /// A timer's delayed one-shot come due (the riding delays'
    /// `timer_sound` callbacks): its sound played without a position in
    /// its category (no sub-index), at its volume and pitch.
    fn timer_sound(&mut self, c: SoundCall) {
        let Some(sound) = self.banks.get(&c.bank).and_then(|b| b.get(usize::from(c.slot))).cloned().flatten() else { return };
        let gain = self.mixer.voice_for(usize::from(c.category), -1);
        if let Some(v) = self.play(&sound, c.bank, usize::from(c.slot), gain, c.volume, 0.0, c.pitch as f32 / 4096.0) {
            v.set_unplaced(usize::from(c.category), -1, c.volume);
        }
    }

    fn note(&self, id: u32) -> Option<&Voice> {
        self.notes.iter().find(|(n, _)| *n == id).map(|(_, v)| v)
    }

    /// The notes no longer sounding let go (to the trash).
    fn prune_notes(&mut self) {
        let mut i = 0;
        while i < self.notes.len() {
            if self.notes[i].1.playing() {
                i += 1;
            } else {
                let (_, v) = self.notes.swap_remove(i);
                self.retire_ctrl(v.0);
            }
        }
    }
}

/// The library's voices as the sequencer plays its notes on them
/// (`0x3B6370` and the voice calls of `0x3B8AC8`…).
impl seq::Notes for Voices {
    fn play(&mut self, bank: u16, patch: i32, r: &seq::Request) -> Option<u32> {
        let slot = usize::try_from(patch).ok()?;
        let sound = self.banks.get(&u8::try_from(bank).ok()?)?.get(slot)?.clone()?;
        if log_on() && !self.rt {
            info!("note: bank {bank} slot {slot} key {} velocity {} at {}", r.key, r.velocity, r.level);
        }
        let master = self.note_master;
        let voice = sound.start(self, master, r.level, r.velocity, r.key, r.bend, r.azimuth, f32::from(r.pitch) / 4096.0, true)?;
        voice.set_level(r.level);
        self.prune_notes();
        if self.rt && self.notes.len() >= self.notes.capacity() {
            voice.kill();
            self.retire_ctrl(voice.0);
            self.dropped += 1;
            return None;
        }
        self.next_note = self.next_note.wrapping_add(1);
        self.notes.push((self.next_note, voice));
        Some(self.next_note)
    }
    fn playing(&self, voice: u32) -> bool {
        self.note(voice).is_some_and(Voice::playing)
    }
    fn release(&mut self, voice: u32) {
        if let Some(v) = self.note(voice) {
            v.release();
        }
    }
    fn kill(&mut self, voice: u32) {
        if let Some(v) = self.note(voice) {
            v.kill();
        }
    }
    fn set_level(&mut self, voice: u32, level: i32) {
        if let Some(v) = self.note(voice) {
            v.set_level(level);
        }
    }
    fn set_bend(&mut self, voice: u32, bend: i32) {
        if let Some(v) = self.note(voice) {
            v.set_bend(bend);
        }
    }
    fn set_azimuth(&mut self, voice: u32, azimuth: u16) {
        if let Some(v) = self.note(voice) {
            v.set_azimuth(azimuth);
        }
    }
    fn set_pitch(&mut self, voice: u32, pitch: u16) {
        if let Some(v) = self.note(voice) {
            v.set_pitch(f32::from(pitch) / 4096.0);
        }
    }
}

/// What the library's thread and the game's share: the timers' table, the
/// sequencer, the voices, the music's view for the timers' calls and what
/// those calls left the game, and the service's count.
pub struct Core {
    pub timers: Timers,
    pub seq: seq::Sequencer,
    pub voices: Voices,
    pub view: TimerView,
    posts: Vec<Post>,
    pacer: snd::Pacer,
    passes: u64,
}

impl Default for Core {
    fn default() -> Self {
        Core { timers: Timers::default(), seq: seq::Sequencer::default(), voices: Voices::default(), view: TimerView::default(), posts: Vec::with_capacity(64), pacer: snd::Pacer::default(), passes: 0 }
    }
}

impl Core {
    /// The library's tick list (`0x3B5140`, its list at `0x50A46C` in
    /// order): the timers' tick (`0x2AD6C0` → `sound_timers_tick`: each
    /// timer due makes its call: a delayed one-shot played, the music's
    /// decided on the view the game's thread left, a place line handed
    /// over), then the sequencer's (`0x3B9208`), its notes started there.
    fn tick_list(&mut self) {
        let Core { timers, voices, view, posts, seq, .. } = self;
        let view = *view;
        timers.pass(|table, t| match t.call {
            Call::Sound(c) => {
                voices.timer_sound(c);
                true
            }
            Call::Music(m) => {
                let (end, post) = ssx3_audio::music::timer_call(m, t, view, table);
                if let Some(p) = post {
                    keep(posts, Post::Music(p), voices.rt, &mut voices.dropped);
                }
                end
            }
            Call::PlaceLine => {
                keep(posts, Post::PlaceLine(t.a), voices.rt, &mut voices.dropped);
                true
            }
        });
        seq.tick(voices);
    }

    /// What the timers' calls left the game's thread since it last asked.
    pub fn take_posts(&mut self) -> std::vec::Drain<'_, Post> {
        self.posts.drain(..)
    }

    /// The sequencer and the voices its notes play on.
    pub fn seq(&mut self) -> (&mut seq::Sequencer, &mut Voices) {
        (&mut self.seq, &mut self.voices)
    }

    /// The race's own (the port's race resources, made anew each race):
    /// the timers' table and count, the sequencer and its notes, the voice
    /// manager's records and the SPU's.
    fn reset_race(&mut self) {
        self.timers = Timers::default();
        self.seq = seq::Sequencer::default();
        self.voices.notes.clear();
        self.voices.records = VoiceRecords::default();
        self.voices.spu = SpuVoices::default();
        self.posts.clear();
    }
}

/// The library and the EE mix's streams.
pub struct Lib {
    pub core: Core,
    streams: Vec<(StreamKind, Stream)>,
    /// Streams let go that the service may still hold (dropped by the
    /// game's thread once it doesn't).
    retired: Vec<Stream>,
    /// `hi-fi-audio`'s filter while the mod is on (none: the game's mix),
    /// and every filter made, kept so the service never frees one.
    fine: Option<Arc<Kernel>>,
    kernels: Vec<Arc<Kernel>>,
}

/// What the service tells the game's thread.
#[derive(Default)]
struct Stats {
    /// Passes that found the library held and ran a sample or more late.
    late: AtomicU64,
    /// Streams' blocks mixed late (their deck held by the game's thread at
    /// the pass), and those missed (still held at the next).
    late_streams: AtomicU64,
    missed_streams: AtomicU64,
    /// The samples the EE mix's raise found no block for.
    starved: AtomicU64,
}

/// The library, shared by the game's thread and the mixer's.
#[derive(Resource, Clone)]
pub struct Library {
    lib: Arc<Mutex<Lib>>,
    stats: Arc<Stats>,
    /// The service until the output takes it (then none): while it waits,
    /// the game's thread drives it ([`Library::drive`]).
    parked: Arc<Mutex<Option<Service>>>,
}

impl Default for Library {
    fn default() -> Self {
        // The speaker tables made here, not on the library's thread.
        let _ = snd::Speakers::stereo();
        let lib = Arc::new(Mutex::new(Lib { core: Core::default(), streams: Vec::with_capacity(STREAMS), retired: Vec::new(), fine: None, kernels: Vec::new() }));
        let stats = Arc::new(Stats::default());
        let library = Library { lib, stats, parked: Arc::new(Mutex::new(None)) };
        *library.parked.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Service::new(library.clone(), true));
        library
    }
}

impl Library {
    /// The library, for the game's thread (which may wait for it).
    pub fn lock(&self) -> MutexGuard<'_, Lib> {
        self.lib.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A stream of `kind` mixed from the next pass (the last of its kind
    /// let go), or none.
    pub fn set_stream(&self, kind: StreamKind, stream: Option<Stream>) {
        let mut old = Vec::new();
        {
            let mut lib = self.lock();
            let mut i = 0;
            while i < lib.streams.len() {
                if lib.streams[i].0 == kind {
                    let s = lib.streams.remove(i).1;
                    lib.retired.push(s);
                } else {
                    i += 1;
                }
            }
            if let Some(s) = stream
                && lib.streams.len() < STREAMS
            {
                lib.streams.push((kind, s));
            }
            // Those the service no longer holds go now.
            let mut k = 0;
            while k < lib.retired.len() {
                if Arc::strong_count(&lib.retired[k]) == 1 {
                    old.push(lib.retired.swap_remove(k));
                } else {
                    k += 1;
                }
            }
        }
        drop(old);
    }

    /// `hi-fi-audio` on with a filter of `taps`, or off (none), from the
    /// next pass. The filter is made here, on the game's thread.
    pub fn set_fine(&self, taps: Option<usize>) {
        let made = taps.map(|t| {
            let kept = self.lock().kernels.iter().find(|k| k.taps() == t).cloned();
            kept.unwrap_or_else(|| Arc::new(Kernel::new(t)))
        });
        let mut lib = self.lock();
        if let Some(k) = &made
            && !lib.kernels.iter().any(|x| Arc::ptr_eq(x, k))
        {
            lib.kernels.push(k.clone());
        }
        lib.fine = made;
    }

    /// Whether a stream is the one of its kind mixed now.
    pub fn has_stream(&self, kind: StreamKind, stream: &Stream) -> bool {
        self.lock().streams.iter().any(|(k, s)| *k == kind && Arc::ptr_eq(s, stream))
    }

    /// The passes run late (the library held when they fell).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn late_passes(&self) -> u64 {
        self.stats.late.load(Ordering::Relaxed)
    }

    /// The service's source for the output (its first taker gets the
    /// service).
    pub fn source(&self) -> LibrarySource {
        LibrarySource(self.parked.clone())
    }

    /// Without an output (none yet, or none at all), the game's thread runs
    /// the service for `frames` of the SPU's samples (counted off its
    /// ticks); false once the output has it.
    pub fn drive(&self, frames: u32) -> bool {
        let mut parked = self.parked.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(service) = parked.as_mut() else { return false };
        for _ in 0..frames {
            service.frame();
        }
        true
    }

    /// The race's own state made anew (as the port's race resources are).
    pub fn reset_race(&self) {
        let old = {
            let mut lib = self.lock();
            let notes = std::mem::take(&mut lib.core.voices.notes);
            let records = std::mem::take(&mut lib.core.voices.records);
            let spu = std::mem::take(&mut lib.core.voices.spu);
            lib.core.voices.notes.reserve(64);
            lib.core.reset_race();
            (notes, records, spu)
        };
        drop(old);
    }

    /// The banks the library's thread plays from (the game's, mirrored).
    pub(crate) fn set_banks(&self, banks: HashMap<u8, BankSlots>) {
        let old = std::mem::replace(&mut self.lock().core.voices.banks, banks);
        drop(old);
    }
}

/// The game's thread's care of the library, each frame and each race tick:
/// what the library's thread let go dropped here, its lists' room and
/// spares made again, the voice records pruned, the mix it plays the
/// timers' sounds at; and the late passes logged.
pub(crate) fn upkeep(lib: &Library, mixer: Option<&Mixer>) {
    // Allocated before the library is held, so the game's thread holds it
    // only for moments (a pass that finds it held runs late).
    let mut lists = (Vec::with_capacity(ROOM), Vec::with_capacity(ROOM), Vec::with_capacity(ROOM), Vec::with_capacity(ROOM));
    let need = {
        let mut l = lib.lock();
        let v = &mut l.core.voices;
        std::mem::swap(&mut v.graveyard, &mut lists.0);
        std::mem::swap(&mut v.trash, &mut lists.1);
        std::mem::swap(&mut v.trash_flags, &mut lists.2);
        std::mem::swap(&mut v.trash_groups, &mut lists.3);
        (SPARE - v.spare.len().min(SPARE), SPARE - v.spare_flags.len().min(SPARE), SPARE - v.spare_groups.len().min(SPARE), v.pending.capacity() - v.pending.len() < ROOM)
    };
    let spare: Vec<Arc<VoiceCtrl>> = (0..need.0).map(|_| Arc::default()).collect();
    let spare_flags: Vec<Arc<SpuFlags>> = (0..need.1).map(|_| Arc::default()).collect();
    let spare_groups: Vec<Arc<VoiceGroup>> = (0..need.2).map(|_| Arc::default()).collect();
    let mut pending = need.3.then(|| Vec::with_capacity(4 * ROOM));
    let mixer = mixer.map(|m| (m.0.clone(), m.voice(0).master));
    let (records, streams, old_mix) = {
        let mut l = lib.lock();
        let mut streams = Vec::new();
        let mut k = 0;
        while k < l.retired.len() {
            if Arc::strong_count(&l.retired[k]) == 1 {
                streams.push(l.retired.swap_remove(k));
            } else {
                k += 1;
            }
        }
        let v = &mut l.core.voices;
        v.spare.extend(spare);
        v.spare_flags.extend(spare_flags);
        v.spare_groups.extend(spare_groups);
        if let Some(p) = pending.as_mut() {
            p.append(&mut v.pending);
            std::mem::swap(&mut v.pending, p);
        }
        if v.notes.capacity() < 64 {
            v.notes.reserve(64);
        }
        let records = v.records.prune_out();
        let old_mix = match mixer {
            Some((m, master)) if v.mixer.0 != m => {
                v.note_master = master;
                Some(std::mem::replace(&mut v.mixer.0, m))
            }
            _ => None,
        };
        if std::mem::take(&mut v.dropped) > 0 && log_on() {
            info!("sound: the library's thread found no room for a start");
        }
        (records, streams, old_mix)
    };
    drop((lists, pending, records, streams, old_mix));
    // The service's late passes, logged at most every ten seconds.
    static LOGGED: Mutex<(u64, Option<std::time::Instant>)> = Mutex::new((0, None));
    let s = &lib.stats;
    let total = s.late.load(Ordering::Relaxed) + s.late_streams.load(Ordering::Relaxed) + s.missed_streams.load(Ordering::Relaxed);
    let mut logged = LOGGED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if total > logged.0 && logged.1.is_none_or(|t| t.elapsed().as_secs() >= 10) {
        warn!(
            "sound: {} service passes ran late (the library held); {} streams' blocks mixed late and {} missed (their deck held); {} EE samples raised from no block",
            s.late.load(Ordering::Relaxed),
            s.late_streams.load(Ordering::Relaxed),
            s.missed_streams.load(Ordering::Relaxed),
            s.starved.load(Ordering::Relaxed)
        );
        *logged = (total, Some(std::time::Instant::now()));
    }
}

/// The service's source: the first decoder made takes the service.
#[derive(Asset, TypePath)]
pub struct LibrarySource(Arc<Mutex<Option<Service>>>);

impl Decodable for LibrarySource {
    type Decoder = Service;

    fn decoder(&self) -> Service {
        let taken = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        taken.unwrap_or_else(Service::ended)
    }
}

/// The library's service on the mixer: every voice it plays, the SPU's
/// samples counted (the output's frames, 48 kHz), the passes at each
/// 512th, the EE mix's block for each and its raise to 48 kHz.
pub struct Service {
    lib: Option<Library>,
    voices: Vec<VoiceDecoder>,
    /// The output's frames so far (counted from 1 at the first).
    frame: u64,
    /// A pass fallen and not yet run (its frame), the library having been
    /// held.
    due: Option<u64>,
    /// The EE mix's block of the last pass, the next of its samples the
    /// raise takes.
    block: Box<[[f32; 2]; BLOCK]>,
    at: usize,
    raise: eemix::Raise,
    right: Option<f32>,
    /// The streams as of the last pass, and those whose block waits for
    /// their deck (held by the game's thread at the pass).
    streams: [Option<Stream>; STREAMS],
    owed: [bool; STREAMS],
    /// The output's frame count published ([`crate::audio::output_frames`]).
    publish: bool,
    /// `hi-fi-audio`: its filter as of the last pass (none: the game's
    /// mix), the streams' block at the output's rate, and the limiter.
    fine: Option<Arc<Kernel>>,
    fine_block: Box<[[f32; 2]; PASS]>,
    limiter: Limiter,
}

impl Service {
    fn new(lib: Library, publish: bool) -> Self {
        Service { lib: Some(lib), voices: Vec::with_capacity(ROOM), frame: 0, due: None, block: Box::new([[0.0; 2]; BLOCK]), at: BLOCK, raise: eemix::Raise::default(), right: None, streams: Default::default(), owed: [false; STREAMS], publish, fine: None, fine_block: Box::new([[0.0; 2]; PASS]), limiter: Limiter::new(OUT_RATE) }
    }

    fn ended() -> Self {
        Service { lib: None, voices: Vec::new(), frame: 0, due: None, block: Box::new([[0.0; 2]; BLOCK]), at: BLOCK, raise: eemix::Raise::default(), right: None, streams: Default::default(), owed: [false; STREAMS], publish: false, fine: None, fine_block: Box::new([[0.0; 2]; PASS]), limiter: Limiter::new(OUT_RATE) }
    }

    /// A service for tests, not publishing the output's frames.
    #[cfg(test)]
    pub(crate) fn offline(lib: &Library) -> Self {
        Service::new(lib.clone(), false)
    }

    /// One output frame: a pass falling in it runs first (the voices see
    /// it in this frame; the EE mix's block plays from the next), then
    /// every voice's sample and the EE mix's raised.
    pub(crate) fn frame(&mut self) -> [f32; 2] {
        self.frame += 1;
        let f = self.frame;
        if self.publish {
            crate::audio::publish_output_frames(f);
        }
        if crate::audio::passes_in(f).0 {
            self.due = Some(f);
        }
        if let Some(at) = self.due
            && self.pass(at, f)
        {
            self.due = None;
        }
        if self.owed.contains(&true) {
            self.mix_owed();
        }
        let mut out = [0.0f32; 2];
        let fine = self.fine.as_deref();
        for v in &mut self.voices {
            if let Some([l, r]) = v.frame(fine) {
                out[0] += l;
                out[1] += r;
            }
        }
        if fine.is_some() {
            // `hi-fi-audio`: the streams' block is at the output's rate,
            // and the mix ends in the limiter.
            let [l, r] = if self.at < PASS {
                self.at += 1;
                self.fine_block[self.at - 1]
            } else {
                if let Some(lib) = &self.lib {
                    lib.stats.starved.fetch_add(1, Ordering::Relaxed);
                }
                [0.0; 2]
            };
            return self.limiter.frame([out[0] + l, out[1] + r]);
        }
        let (block, at) = (&self.block, &mut self.at);
        let mut starved = 0;
        let [l, r] = self.raise.frame(f, || {
            if *at < BLOCK {
                *at += 1;
                block[*at - 1]
            } else {
                starved += 1;
                [0.0; 2]
            }
        });
        if starved > 0
            && let Some(lib) = &self.lib
        {
            lib.stats.starved.fetch_add(starved, Ordering::Relaxed);
        }
        [out[0] + l, out[1] + r]
    }

    /// The voices waiting moved into the list (as room allows), those
    /// joining mid-pass begun at `stamp`.
    fn take_pending(&mut self, core: &mut Core, stamp: Option<u32>) {
        let room = self.voices.capacity() - self.voices.len();
        let n = core.voices.pending.len().min(room);
        let first = self.voices.len();
        self.voices.extend(core.voices.pending.drain(..n));
        if let Some(stamp) = stamp {
            for v in &mut self.voices[first..] {
                v.pass_begin(stamp);
            }
        }
    }

    /// The service's pass fallen at frame `at`, run at frame `now` if the
    /// library and the streams can be had at once: the ticks it owes, each
    /// the tick list and then every voice's, the driver's look, the EE
    /// mix's block; the voices ended handed back. False if held.
    fn pass(&mut self, at: u64, now: u64) -> bool {
        let Some(library) = self.lib.clone() else { return true };
        let mut guard = match library.lib.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                library.stats.late.fetch_add(u64::from(at == now), Ordering::Relaxed);
                return false;
            }
        };
        let Lib { core, streams, fine, .. } = &mut *guard;
        if self.fine.as_ref().map(Arc::as_ptr) != fine.as_ref().map(Arc::as_ptr) {
            // The library keeps every filter: none is freed here.
            self.fine = fine.clone();
        }
        // The streams as the game's thread left them (one it let go stays
        // in its retired list while held here, so none is freed here).
        for (i, slot) in self.streams.iter_mut().enumerate() {
            let now = streams.get(i).map(|(_, s)| s);
            if slot.as_ref().map(Arc::as_ptr) != now.map(Arc::as_ptr) {
                *slot = now.cloned();
                self.owed[i] = false;
            }
        }
        core.voices.rt = true;
        core.passes += 1;
        // The voices the game's thread started since the last pass.
        self.take_pending(core, None);
        let n = core.pacer.pass();
        let stamp = core.voices.ticks.wrapping_add(n);
        for v in &mut self.voices {
            v.pass_begin(stamp);
        }
        for _ in 0..n {
            core.voices.ticks = core.voices.ticks.wrapping_add(1);
            core.tick_list();
            self.take_pending(core, Some(stamp));
            for v in &mut self.voices {
                v.lib_tick();
            }
        }
        for v in &mut self.voices {
            v.pass_end();
        }
        // The voices ended, handed to the game's thread.
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].ended() && core.voices.graveyard.len() < core.voices.graveyard.capacity() {
                let v = self.voices.swap_remove(i);
                core.voices.graveyard.push(v);
            } else {
                i += 1;
            }
        }
        core.voices.rt = false;
        drop(guard);
        // The EE mix's block (`eemix_render`): every stream's samples into
        // the float buffers, which the raise holds to 16 bits as it takes
        // them. A stream whose deck the game's thread holds is mixed in as
        // soon as it lets go (`mix_owed`), its first samples raised without
        // it; one still held at the next pass loses its block.
        let missed = self.owed.iter().filter(|&&o| o).count() as u64;
        if missed > 0 {
            library.stats.missed_streams.fetch_add(missed, Ordering::Relaxed);
        }
        self.block.fill([0.0; 2]);
        self.fine_block.fill([0.0; 2]);
        for (slot, owed) in self.streams.iter().zip(self.owed.iter_mut()) {
            *owed = slot.is_some();
        }
        self.mix_owed();
        let late = self.owed.iter().filter(|&&o| o).count() as u64;
        if late > 0 {
            library.stats.late_streams.fetch_add(late, Ordering::Relaxed);
        }
        // Run late, the raise has passed the samples it would have taken
        // (with `hi-fi-audio`, one a frame).
        self.at = if self.fine.is_some() { (now - at) as usize } else { 3 * ((now - at).saturating_sub(1)).div_ceil(4) as usize };
        true
    }

    /// The streams whose block is owed mixed into it, each whose deck can
    /// be had now.
    fn mix_owed(&mut self) {
        for (slot, owed) in self.streams.iter().zip(self.owed.iter_mut()) {
            let Some(s) = slot.as_ref().filter(|_| *owed) else {
                *owed = false;
                continue;
            };
            let mut g = match s.try_lock() {
                Ok(g) => g,
                Err(TryLockError::Poisoned(p)) => p.into_inner(),
                Err(TryLockError::WouldBlock) => continue,
            };
            match self.fine.as_deref() {
                Some(k) => g.mix_fine(&mut self.fine_block, k),
                None => g.mix(&mut self.block),
            }
            *owed = false;
        }
    }
}

impl Iterator for Service {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        self.lib.as_ref()?;
        let [l, r] = self.frame();
        self.right = Some(r);
        Some(l)
    }
}

impl Source for Service {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(OUT_RATE).unwrap()
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    /// The allocator, counting what a thread allocates or frees while it
    /// is watched.
    struct Counting;

    thread_local! {
        static WATCH: Cell<bool> = const { Cell::new(false) };
        static COUNT: Cell<u64> = const { Cell::new(0) };
    }

    fn note() {
        let _ = WATCH.try_with(|w| {
            if w.get() {
                let _ = COUNT.try_with(|c| c.set(c.get() + 1));
                w.set(false);
                if std::env::var_os("SSX3_ALLOC_TRACE").is_some() {
                    eprintln!("{}", std::backtrace::Backtrace::force_capture());
                }
                w.set(true);
            }
        });
    }

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            note();
            unsafe { System.alloc(l) }
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            note();
            unsafe { System.alloc_zeroed(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            note();
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
            note();
            unsafe { System.realloc(p, l, size) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    /// A stream of the EE mix that adds a slow ramp.
    struct Ramp(f32);

    impl EeStream for Ramp {
        fn mix(&mut self, out: &mut [[f32; 2]; BLOCK]) {
            for o in out.iter_mut() {
                self.0 = (self.0 + 1e-4) % 0.25;
                o[0] += self.0;
                o[1] -= self.0;
            }
        }

        fn mix_fine(&mut self, out: &mut [[f32; 2]; PASS], _: &Kernel) {
            for o in out.iter_mut() {
                self.0 = (self.0 + 0.75e-4) % 0.25;
                o[0] += self.0;
                o[1] -= self.0;
            }
        }
    }

    /// The library's thread allocates and frees nothing: ten seconds of a
    /// busy race's sounds (the game's thread starting voices each tick, the
    /// timers' one-shots and the music's calls coming due, a sequence's
    /// notes, a stream in the EE mix) run through the service with its
    /// thread watched, the game's thread's upkeep between ticks. No pass is
    /// late (nothing else holds the library here).
    #[test]
    fn the_service_allocates_nothing() {
        busy_race(None);
    }

    /// The same with `hi-fi-audio` on, at each of its filter's lengths
    /// (each run timing its frames: the mixer's cost a second of output,
    /// with the SPU's 48 voices sounding at most).
    #[test]
    fn the_service_allocates_nothing_with_hi_fi_audio() {
        for taps in [16, 32, 64] {
            busy_race(Some(taps));
        }
    }

    fn busy_race(fine: Option<usize>) {
        use crate::audio::tests::{test_sequence, test_slot};
        let lib = Library::default();
        lib.set_fine(fine);
        let banks: HashMap<u8, BankSlots> = [(0u8, Arc::new(vec![Some(test_slot(4000, Some((500, 3500)))), Some(test_slot(1500, None))]))].into_iter().collect();
        lib.set_banks(banks.clone());
        lib.set_stream(StreamKind::RaceMusic, Some(Arc::new(Mutex::new(Ramp(0.0))) as Stream));
        let mixer = Mixer::default();
        upkeep(&lib, Some(&mixer));
        {
            let mut l = lib.lock();
            l.core.view = TimerView { present: true, song_live: true, dj_speaking: false };
            for k in 0..40 {
                let c = SoundCall { bank: 0, slot: (k % 2) as u16, volume: 100, pitch: 0x1000, category: 9 };
                l.core.timers.start(10 + 237 * k, Call::Sound(c), 0, 0);
            }
            l.core.timers.start(500, Call::Music(ssx3_audio::music::TimerCall::Change), 2, 0);
            l.core.timers.start(700, Call::Music(ssx3_audio::music::TimerCall::Retry), 0, 0);
            l.core.timers.start(900, Call::PlaceLine, 3, 0);
            let (seq, voices) = l.core.seq();
            let h = seq.play(test_sequence(60, 9), 0, -1, 100, 0, 0x1000, 0x1000).unwrap();
            seq.set_level(h, 100, voices);
        }
        let mut service = Service::offline(&lib);
        let mut posts = Vec::new();
        let mut held = Vec::new();
        let mut peak = 0f32;
        let (mut spent, mut most) = (std::time::Duration::ZERO, 0);
        for tick in 0..600 {
            {
                let slot = banks[&0][tick % 2].clone().unwrap();
                let mut l = lib.lock();
                if let Some(v) = l.core.voices.play(&slot, 0, tick % 2, mixer.voice(9), 90, 0.3, 1.0) {
                    if tick % 7 == 0 {
                        v.stop();
                    }
                    held.push(v);
                }
                posts.extend(l.core.take_posts());
            }
            held.retain(Voice::playing);
            WATCH.with(|w| w.set(true));
            let t = std::time::Instant::now();
            for _ in 0..OUT_RATE / 60 {
                let [l, r] = service.frame();
                peak = peak.max(l.abs()).max(r.abs());
                most = most.max(service.voices.len());
            }
            spent += t.elapsed();
            WATCH.with(|w| w.set(false));
            upkeep(&lib, Some(&mixer));
        }
        eprintln!("mixer: {:.1} ms a second of output, {most} voices at most ({fine:?})", spent.as_secs_f64() * 1000.0 / 10.0);
        let l = lib.lock();
        assert_eq!(COUNT.with(Cell::get), 0, "allocations on the library's thread");
        assert_eq!(lib.late_passes(), 0);
        assert_eq!(l.core.timers.running().filter(|t| matches!(t.call, Call::Sound(_))).count(), 0, "every one-shot played");
        // The change timer looks again while the song plays; the retry's
        // forced request and its DJ timer come due on their own.
        assert!(posts.contains(&Post::PlaceLine(3)) && !posts.contains(&Post::Music(TimerPost::Request(2))), "{posts:?}");
        assert!(posts.iter().any(|p| matches!(p, Post::Music(TimerPost::Retry { dj_slot: Some(_) }))), "{posts:?}");
        assert!(posts.contains(&Post::Music(TimerPost::Request(1))) && posts.contains(&Post::Music(TimerPost::Dj(3, 0))), "{posts:?}");
        assert!(l.core.voices.ticks() > 990 && peak > 0.0);
    }
}
