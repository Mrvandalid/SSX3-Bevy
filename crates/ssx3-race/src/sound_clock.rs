//! The sounds' clock (`docs/code/sound.md`, *The sounds' clock*): whether
//! a voice the simulation asks after still plays, worked out from the
//! sound's known length instead of read from the audio being heard.
//!
//! The game asks the sound library (`0x2AD278`, a voice record still
//! found) and the library learns a voice's end at its service passes: the
//! IOP driver's AutoDMA half, every 512 SPU samples (93.75 a second),
//! wakes it. A voice the game starts waits for the next pass, which keys
//! it on; it plays its sample at its step (the rate × its pitch over the
//! SPU's 48 kHz) and once its last frame has played, the pass after lets
//! it go (`SNDIOP_updatevoices` reports the channel in its silent block,
//! the library frees it). Its envelope runs on the library's ticks (94
//! passes make 100, `0x3B5090`), and one whose last segment runs out is
//! let go in that pass. A looped sample plays until it is stopped.
//!
//! So the answer is a function of the start's tick, the sound's length and
//! the passes since, on the race's 60 Hz tick (800 SPU samples a tick, the
//! clock the port's library runs on without an output): the same on every
//! machine and in a tick stepped again, whatever the output's buffer, the
//! speakers' rate or the sound being off. The real voices only play.

/// The SPU samples a 60 Hz tick spans (48,000 / 60).
pub const TICK_SAMPLES: u64 = 800;

/// The SPU samples between the library's service passes
/// (`ssx3_audio::snd::PASS_SAMPLES`).
pub const PASS_SAMPLES: u64 = 512;

/// The library's ticks a second and the passes it assumes make a second
/// (`0x3B5090`: ticks run while their count is at most passes × 100 / 94).
const TICK_HZ: u32 = 100;
const ASSUMED_PASSES: u32 = 94;

/// A region's length as the library plays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RegionLength {
    /// The SPU samples it plays before its last frame is reached (its
    /// frames less one over its step, rounded up); none for a looped
    /// sample, which plays until stopped.
    pub samples: Option<u64>,
    /// The library ticks its envelope runs before its last segment is
    /// over; none when a segment holds for ever.
    pub env_ticks: Option<u32>,
}

/// A sound's length: a region for each voice its play request starts
/// (none: nothing started, the voice not found at once).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Length(pub Vec<RegionLength>);

/// A region's voice as the library sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Region {
    len: RegionLength,
    /// Taken into the library's list (keyed on) at a pass.
    keyed: bool,
    /// The SPU samples it has played.
    played: u64,
    /// Its last frame played: let go at the next pass.
    over: bool,
    /// The envelope's ticks run so far.
    ticks: u32,
    ended: bool,
}

/// The clock and the voices it follows, by slot (a cinematic's cue list's
/// four voices, [`crate::nis::Nis`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SoundClock {
    /// SPU samples since the clock began.
    spu: u64,
    /// The library's passes and ticks so far (`snd::Pacer`, from the
    /// clock's start).
    passes: u32,
    ticks: u32,
    voices: Vec<Vec<Region>>,
}

impl SoundClock {
    /// A sound started in slot `slot` this tick (after the tick's
    /// [`SoundClock::tick`]): it waits for the next pass. A start with no
    /// region is a voice that isn't there.
    pub fn start(&mut self, slot: usize, length: &Length) {
        if self.voices.len() <= slot {
            self.voices.resize(slot + 1, Vec::new());
        }
        self.voices[slot] = length.0.iter().map(|&len| Region { len, keyed: false, played: 0, over: false, ticks: 0, ended: false }).collect();
    }

    /// Slot `slot`'s voice stopped or forgotten.
    pub fn forget(&mut self, slot: usize) {
        if let Some(v) = self.voices.get_mut(slot) {
            v.clear();
        }
    }

    /// Every voice forgotten.
    pub fn forget_all(&mut self) {
        self.voices.clear();
    }

    /// Whether slot `slot`'s voice still plays: some region not yet let go.
    pub fn playing(&self, slot: usize) -> bool {
        self.voices.get(slot).is_some_and(|v| v.iter().any(|r| !r.ended))
    }

    /// A tick of the race: the passes that fall in its 800 samples. With
    /// `held` (`voices_pause_all`: every voice at pitch 0) the samples
    /// don't move, but the envelopes' ticks run on.
    pub fn tick(&mut self, held: bool) {
        let from = self.spu;
        self.spu += TICK_SAMPLES;
        let mut pass = (from / PASS_SAMPLES + 1) * PASS_SAMPLES;
        while pass <= self.spu {
            self.pass(held);
            pass += PASS_SAMPLES;
        }
    }

    /// A service pass (`0x3C0DE8`'s order, as the port's library runs it):
    /// a voice whose sample has played out let go; the pass's library
    /// ticks, an envelope run out letting its voice go; the voices waiting
    /// keyed on; then the pass's block of 512 samples played.
    fn pass(&mut self, held: bool) {
        self.passes = self.passes.wrapping_add(1);
        let due = self.passes.wrapping_mul(TICK_HZ) / ASSUMED_PASSES;
        let mut n = 0;
        while self.ticks < due {
            self.ticks += 1;
            n += 1;
        }
        for r in self.voices.iter_mut().flatten().filter(|r| !r.ended) {
            if r.over {
                r.ended = true;
                continue;
            }
            r.ticks += n;
            if r.len.env_ticks.is_some_and(|t| r.ticks >= t) {
                r.ended = true;
                continue;
            }
            r.keyed = true;
            if !held {
                r.played += PASS_SAMPLES;
            }
            if r.len.samples.is_some_and(|s| r.played > s) {
                r.over = true;
            }
        }
    }
}

/// A sample's playing length in SPU samples: frame `frames − 1` is
/// reached after (frames − 1) × 48,000 / (rate × pitch) samples, the pitch
/// a 4.12 ratio (`0x1000` the sample's own rate); none for a looped one.
pub fn sample_length(frames: u64, rate: u32, pitch_4_12: u32, looped: bool) -> Option<u64> {
    if looped {
        return None;
    }
    let step = u64::from(rate) * u64::from(pitch_4_12);
    if step == 0 {
        return None;
    }
    let num = frames.saturating_sub(1) * 48_000 * 4096;
    Some(num.div_ceil(step))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(samples: Option<u64>, env_ticks: Option<u32>) -> Length {
        Length(vec![RegionLength { samples, env_ticks }])
    }

    /// The ticks a voice started at tick 0 plays for.
    fn heard_for(len: &Length, held: impl Fn(u32) -> bool) -> u32 {
        let mut c = SoundClock::default();
        c.start(0, len);
        let mut t = 0;
        while c.playing(0) {
            t += 1;
            c.tick(held(t));
            assert!(t < 100_000, "never ends");
        }
        t
    }

    #[test]
    fn a_sample_ends_at_the_pass_after_its_last_frame() {
        // One second at 48 kHz: keyed at the pass at 512, its last frame
        // played in the block from 48,128 (frame 47,616 of it), let go at
        // the pass at 48,640: seen in tick 61 (48,800).
        assert_eq!(sample_length(48_001, 48_000, 0x1000, false), Some(48_000));
        assert_eq!(heard_for(&one(Some(48_000), None), |_| false), 61);
        // Twice as fast, half as long.
        assert_eq!(sample_length(48_001, 48_000, 0x2000, false), Some(24_000));
        assert_eq!(sample_length(22_051, 22_050, 0x1000, false), Some(48_000));
        // Nothing started: not playing at all.
        let mut c = SoundClock::default();
        c.start(1, &Length::default());
        assert!(!c.playing(1) && !c.playing(0) && !c.playing(3));
    }

    #[test]
    fn a_looped_sample_plays_until_forgotten() {
        assert_eq!(sample_length(100, 48_000, 0x1000, true), None);
        let mut c = SoundClock::default();
        c.start(2, &one(None, None));
        for _ in 0..10_000 {
            c.tick(false);
        }
        assert!(c.playing(2));
        c.forget(2);
        assert!(!c.playing(2));
    }

    #[test]
    fn an_envelope_run_out_ends_its_voice_at_its_pass() {
        // 100 library ticks: 94 passes from the start's (the pass at 512),
        // the 94th at 48,128: seen in tick 61.
        assert_eq!(heard_for(&one(None, Some(100)), |_| false), 61);
        // The shorter of the two ends it.
        assert_eq!(heard_for(&one(Some(1_000_000), Some(10)), |_| false), heard_for(&one(None, Some(10)), |_| false));
    }

    #[test]
    fn the_longest_region_holds_the_voice() {
        let len = Length(vec![RegionLength { samples: Some(4_000), env_ticks: None }, RegionLength { samples: Some(48_000), env_ticks: None }]);
        assert_eq!(heard_for(&len, |_| false), 61);
    }

    #[test]
    fn a_pause_holds_the_sample_but_not_the_envelope() {
        let plain = heard_for(&one(Some(48_000), None), |_| false);
        // Held for ticks 10–39: 30 ticks later.
        assert_eq!(heard_for(&one(Some(48_000), None), |t| (10..40).contains(&t)), plain + 30);
        let env = heard_for(&one(None, Some(100)), |_| false);
        assert_eq!(heard_for(&one(None, Some(100)), |t| (10..40).contains(&t)), env);
    }

    #[test]
    fn the_answer_depends_on_the_ticks_alone() {
        // Two clocks fed the same starts agree tick by tick, a clone
        // (a rollback's snapshot) going on as the original.
        let mut a = SoundClock::default();
        for t in 0..400u64 {
            a.tick(false);
            if t % 97 == 3 {
                a.start((t % 4) as usize, &one(Some(t * 300), None));
            }
        }
        let mut b = a.clone();
        for t in 0..400u64 {
            a.tick(false);
            b.tick(false);
            if t == 50 {
                a.start(1, &one(Some(10_000), Some(400)));
                b.start(1, &one(Some(10_000), Some(400)));
            }
            assert_eq!((0..4).map(|k| a.playing(k)).collect::<Vec<_>>(), (0..4).map(|k| b.playing(k)).collect::<Vec<_>>());
        }
        assert_eq!(a, b);
    }
}
