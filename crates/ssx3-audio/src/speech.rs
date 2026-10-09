//! The game's speech around EA's library (`docs/code/speech.md`): the
//! anti-repeat list every line goes through (`speech_queue`), channel 0's
//! tick (`speech_channel_tick`: the DJ's next line, the library resolving a
//! request when the stream is about to fall idle, then playing it), the
//! callback that turns each part into a stream segment (`0x2B0200`: the
//! speaker, its falloff, the mix category by the bank's name), and the
//! lines themselves: the riders' and the announcer's.
//!
//! The stream is the platform's: [`StreamState`] is what the game asks of
//! it, [`Segment`] what it queues. The functions run where the game runs
//! theirs: [`Speech::tick`] once an audio frame (`audio_tick` → `speech_tick`),
//! the lines from the riders' and the sound code's events.

use std::path::{Path, PathBuf};

use ssx3_formats::speech::{EventDb, Header};

use crate::mix::cat;
use crate::sed::{Library, Played};

/// How long a line's entry in the anti-repeat list lives (audio frames;
/// `speech_queue`, 0xB4).
pub const QUEUE_LIFE: i32 = 180;
/// The list's length (`+0x18`, 0x20 bytes each).
const ENTRIES: usize = 10;
/// A rider's line is heard within this of a listener (`0x288868` with
/// gp+0x600, `0x4A3070`).
pub const LINE_REACH: f32 = 30.0;
/// A speaker's falloff when the request names none: a local human rider's
/// (gp−0x4664, `0x49E40C`), anyone else's 100 m (`speech_play_stream`).
pub const LOCAL_FALLOFF: f32 = f32::from_bits(0x41EF_FB51);
pub const FAR_FALLOFF: f32 = 100.0;
/// A channel counts as free with less than this left (ms;
/// `speech_channel_idle` `0x2AFFB8`).
pub const IDLE_LEFT_MS: f32 = 500.0;
/// The takeoff line wants at least this much predicted air (s; gp−0x4578,
/// `0x49E4F8`).
pub const TAKEOFF_AIR: f32 = f32::from_bits(0x4080_0219);
/// A DJ line ducks the rest over this long to this level (gp−0x4584,
/// gp−0x4580: `speech_mix_scalar` → `mix_duck`).
pub const DUCK_TIME: f32 = f32::from_bits(0x3F7F_F99C);
pub const DUCK_LEVEL: f32 = f32::from_bits(0x3F26_665C);

/// The speaker values the non-rider lines carry in place of a character
/// slot (`speech_queue`'s sixth argument; the voice's `+0x80`): the DJ, the
/// PA and the announcer.
pub mod speaker {
    pub const DJ: i32 = 10;
    pub const PA: i32 = 11;
    pub const ANNOUNCER: i32 = 12;
}

/// The library's handle for an event (`0x3D7B58(1, 0, id)`).
pub fn handle(id: u16) -> u32 {
    Library::handle(1, 0, id)
}

/// `0x29EFD8`: a rider's speaker code, the bit the events' rules test for
/// its character (by slot: 0 Moby 4, 1 Kaori 0x10, 2 Allegra 0x200, 3 Mac
/// 2, 4 Zoe 0x20, 5 Griff 0x100, 6 Elise 1, 7 Nate 0x40, 8 Psymon 8, 9
/// Viggo 0x80); 0, matching nothing, for another outfit variant.
pub fn speaker_code(character: usize, variant: u32) -> u32 {
    const CODES: [u32; 10] = [4, 0x10, 0x200, 2, 0x20, 0x100, 1, 0x40, 8, 0x80];
    if variant != 0 { 0 } else { CODES.get(character).copied().unwrap_or(0) }
}

/// `speech_name_code` (`0x2A1A70` → `0x2A1AC8`, its table at `0x482950`): a
/// rider's name as the lines' arguments carry it, the speaker codes with
/// Nate's and Viggo's swapped; 0x1000 for another outfit.
pub fn name_code(character: usize, variant: u32) -> u32 {
    const CODES: [u32; 10] = [4, 0x10, 0x200, 2, 0x20, 0x100, 1, 0x80, 8, 0x40];
    if variant != 0 { 0x1000 } else { CODES.get(character).copied().unwrap_or(0x1000) }
}

/// `speech_rivalry_mood` (`0x2A1548(sound, a, b)`): 2 with exactly two
/// riders (the riders manager's `+0x78`), both riders local, or an
/// aggression (`ai_aggression`) of 2 or more either way; else by the
/// relation (`0x155B20(a, b)`: 2 for the event's rival, else the career
/// records'): 0 stays 0, 1 stays 1, anything else 2.
pub fn rivalry_mood(riders: usize, both_local: bool, aggression_ab: u8, aggression_ba: u8, relation_ab: u8) -> u8 {
    if riders == 2 || both_local || aggression_ab >= 2 || aggression_ba >= 2 {
        2
    } else {
        match relation_ab {
            0 => 0,
            1 => 1,
            _ => 2,
        }
    }
}

/// `speech_category_by_name` (`0x29EC08`): a segment's mix category by its
/// bank's name: `DJ_` the DJ's (11, the front end's own scalar, outside a
/// race), `PA_` the PA's, `Arcade` the announcer's, anything else the
/// characters'.
pub fn category_by_name(name: &str, in_race: bool) -> usize {
    if name.starts_with("DJ_") {
        if in_race { cat::DJ } else { 11 }
    } else if name.starts_with("PA_") {
        cat::PA
    } else if name.starts_with("Arcade") {
        cat::ARCADE_SPEECH
    } else {
        cat::CHARACTER
    }
}

/// `event_peak` (`0x2A1B48`, its table at `0x482980`): the peak of an
/// event by its kind (1, 2 or 4; 0 past 21).
pub fn event_peak(kind: u32) -> u32 {
    const PEAKS: [u32; 22] = [1, 1, 2, 2, 4, 1, 2, 4, 1, 2, 4, 1, 2, 4, 1, 2, 4, 1, 1, 2, 2, 4];
    PEAKS.get(kind as usize).copied().unwrap_or(0)
}

/// What the game asks of the channel's stream.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StreamState {
    /// Something is queued (the stream's state isn't 0).
    pub queued: bool,
    /// It is sounding, with this much left of all it holds (ms).
    pub playing: bool,
    pub left_ms: f32,
    /// The speaker of the segment sounding (its voice's `+0x80`).
    pub speaker: Option<i32>,
}

impl StreamState {
    /// `speech_channel_idle` (`0x2AFFB8`, and `speech_channel_free`): nothing
    /// queued, or sounding with less than half a second left.
    pub fn idle(&self) -> bool {
        !self.queued || (self.playing && self.left_ms < IDLE_LEFT_MS)
    }
}

/// A rider as the speech code sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Speaker {
    pub index: usize,
    /// The character slot (`0x123128`) and the outfit variant
    /// (`0x123168`).
    pub character: usize,
    pub variant: u32,
    /// A local human player (`Rider+0x874` and `+0x87C`; the interface's
    /// `+0x44` and not its `+0x4C`).
    pub local: bool,
    /// The focused rider (`sound_focus_rider(−1)`).
    pub focused: bool,
    /// Past the finish (`Rider+0x470` ≥ 0).
    pub finished: bool,
    /// Within [`LINE_REACH`] of a listener.
    pub near: bool,
}

impl Speaker {
    /// The lines' gate: a local rider, or else the focused one.
    fn may_speak(&self) -> bool {
        self.local || self.focused
    }
}

/// One entry of the anti-repeat list (`speech_queue` `0x2B1180`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Entry {
    life: i32,
    channel: i32,
    event: u16,
    rider: Option<usize>,
    /// `+0x2C`: the speaker value (a character slot, or [`speaker`]).
    speaker: i32,
    /// `+0x30`: the falloff asked for (≤ 0: by the speaker).
    falloff: f32,
}

/// A part to stream (`0x2B0200`'s call of `speech_play_stream`).
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// The header and line: the WAV is [`Speech::wav`].
    pub bank: usize,
    pub line: usize,
    pub event: u16,
    pub category: usize,
    pub speaker: i32,
    /// The rider whose position it follows; none for a flat line.
    pub rider: Option<usize>,
    /// Falloff and cutoff (m).
    pub falloff: f32,
}

/// The game's speech state (the speech object at the sound object's
/// `+0x5560`, with channel 0 and its library).
#[derive(Debug, Clone)]
pub struct Speech {
    pub lib: Library,
    /// Each loaded bank's `.dat` (its WAVs are `<dat>.<line:03>.asf.wav`).
    pub dats: Vec<PathBuf>,
    entries: [Option<Entry>; ENTRIES],
    /// Channel 0's `+0x900`: set once a resolution has been played or the
    /// stream was busy; clear while a resolution waits to play.
    flag: bool,
    /// In a race (`0x28AED8`: a DJ segment then takes the DJ's category).
    pub in_race: bool,
    /// The DJ's flags `dj_next_line` plays (`+0x5768` the welcome,
    /// `+0x5774` the song with its SEDVALUE `+0x5778`); the others (the
    /// banter, the zones' and timers' lines) aren't set by anything the
    /// port runs.
    pub dj_welcome: bool,
    pub dj_song: Option<i32>,
    /// A line asked for stopped channel 0's stream (`speech_stop`): the
    /// platform's to act on.
    pub stop_stream: bool,
    pub log: Vec<String>,
}

/// `speech_language_code` (`0x29EAB8`'s source): the profile's language
/// as the DJ's and PA's first argument; English.
pub const ENGLISH: u32 = 1;

impl Speech {
    /// The library for channel 0, its banks in load order: the speech's
    /// own (`audio/speech.big`'s `headers.big`) then the language's
    /// (`langhead.big`).
    pub fn new(db: EventDb, banks: Vec<(PathBuf, Header)>, seed: u32) -> Self {
        let (dats, headers): (Vec<_>, Vec<_>) = banks.into_iter().unzip();
        Speech { lib: Library::new(db, 0, headers, seed), dats, entries: [None; ENTRIES], flag: true, in_race: true, dj_welcome: false, dj_song: None, stop_stream: false, log: Vec::new() }
    }

    /// Loads the event database and the banks from the extracted dump's
    /// `DATA/AUDIO` (`SPEECH.BIG` and a language's `.BIG`, e.g. `ENGLISH`),
    /// each folder's headers in name order (the order only tags the
    /// library's anti-repeat draws, which compare tags for equality).
    pub fn load(audio: &Path, language: &str, seed: u32) -> Option<Self> {
        let speech = audio.join("SPEECH.BIG/data/speech/char");
        let lang = audio.join(format!("{language}.BIG/data/speech/char"));
        let db = EventDb::parse(&std::fs::read(speech.join("headers.big/data/speech/char/eventdat/Events.evt")).ok()?).ok()?;
        let mut banks = Vec::new();
        for (dir, sub) in [(&speech, "headers.big"), (&lang, "langhead.big")] {
            let mut names: Vec<PathBuf> = std::fs::read_dir(dir.join(sub).join("data/speech/char")).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hdr"))).collect();
            names.sort();
            for h in names {
                let header = Header::parse(&std::fs::read(&h).ok()?).ok()?;
                let stem = h.file_stem()?.to_string_lossy().into_owned();
                banks.push((dir.join(format!("{stem}.dat")), header));
            }
        }
        Some(Speech::new(db, banks, seed))
    }

    /// A bank's name (its file's stem).
    pub fn name(&self, bank: usize) -> &str {
        self.dats.get(bank).and_then(|p| p.file_stem()).and_then(|s| s.to_str()).unwrap_or("")
    }

    /// The converted WAV of a bank's line.
    pub fn wav(&self, bank: usize, line: usize) -> Option<PathBuf> {
        let dat = self.dats.get(bank)?;
        Some(PathBuf::from(format!("{}.{line:03}.asf.wav", dat.display())))
    }

    /// `speech_queue` (`0x2B1180`): a line's entry in the anti-repeat
    /// list. A live entry for the same channel and event refuses it (or,
    /// with `refresh`, lives anew and says yes); otherwise the first free
    /// entry takes it for [`QUEUE_LIFE`] frames, none free refusing.
    pub fn queue(&mut self, falloff: f32, event: u16, rider: Option<usize>, speaker: i32, refresh: bool) -> bool {
        let mut free = None;
        for (i, e) in self.entries.iter_mut().enumerate() {
            match e {
                None => {
                    free.get_or_insert(i);
                }
                Some(e) if e.channel == 0 && e.event == event => {
                    if !refresh {
                        return false;
                    }
                    e.life = QUEUE_LIFE;
                    return true;
                }
                Some(_) => {}
            }
        }
        let Some(i) = free else { return false };
        self.entries[i] = Some(Entry { life: QUEUE_LIFE, channel: 0, event, rider, speaker, falloff });
        true
    }

    /// `speech_queue_tick` (`0x2B1448`): each entry lives a frame less.
    fn queue_tick(&mut self) {
        for e in self.entries.iter_mut() {
            if let Some(x) = e {
                x.life -= 1;
                if x.life <= 0 {
                    *e = None;
                }
            }
        }
    }

    /// A line asked of the library (gp+0x1754 with the handle).
    pub fn say(&mut self, event: u16, args: &[u32], now: u32) -> bool {
        let ok = self.lib.say(handle(event), args, now);
        self.log.push(format!("say {event:#06x} {args:x?}{}", if ok { "" } else { ": refused" }));
        ok
    }

    /// `speech_queue` then the request, as every line function does.
    fn line(&mut self, event: u16, rider: Option<usize>, speaker: i32, args: &[u32], now: u32) {
        if self.queue(0.0, event, rider, speaker, false) {
            self.say(event, args, now);
        }
    }

    /// `speech_tick` (`0x2B09A0`) for channel 0 (`speech_channel_tick`
    /// `0x2AF9B0`), then the list's tick. A busy stream sets the flag; an
    /// idle one with the flag clear plays what the library resolved (or
    /// resolves and plays at once), setting it; with the flag set the DJ
    /// is asked for its next line ([`Speech::dj_next_line`]) and the
    /// library resolves the best request, clearing the flag when it did.
    /// `local` gives a rider's local flag for a segment's falloff.
    pub fn tick(&mut self, stream: &StreamState, now: u32, local: impl Fn(usize) -> bool) -> Vec<Segment> {
        let mut out = Vec::new();
        if !stream.idle() {
            self.flag = true;
        } else if !self.flag {
            let played = self.lib.poll(0, now);
            out = self.segments(&played, &local);
            self.flag = true;
        } else {
            self.dj_next_line(now);
            if self.lib.resolve(0, now) {
                self.flag = false;
            }
        }
        self.queue_tick();
        out
    }

    /// `0x2B1480` (`0x2AFA38`): the best request resolved now, so the next
    /// idle frame plays it (the DJ's timers and Go).
    pub fn resolve_now(&mut self, now: u32) {
        if self.lib.resolve(0, now) {
            self.flag = false;
        }
    }

    /// The library's callback for each part (`0x2AF5D0` → `0x2B0C70` →
    /// `0x2B0200`): a part whose request has a live entry in the list
    /// (`0x2B1248`, by channel and event) is streamed with that entry's
    /// speaker; one without is dropped.
    fn segments(&mut self, played: &[Played], local: &impl Fn(usize) -> bool) -> Vec<Segment> {
        let mut out = Vec::new();
        for p in played {
            let event = p.handle as u16;
            let Some(e) = self.entries.iter().flatten().find(|e| e.channel == 0 && e.event == event).copied() else {
                self.log.push(format!("drop {event:#06x}: no entry"));
                continue;
            };
            let falloff = if e.falloff > 0.0 {
                e.falloff
            } else if e.rider.is_some_and(local) {
                LOCAL_FALLOFF
            } else {
                FAR_FALLOFF
            };
            let category = category_by_name(self.name(p.pick.bank), self.in_race);
            self.log.push(format!("play {event:#06x} {} line {} (cat {category}, speaker {})", self.name(p.pick.bank), p.pick.line, e.speaker));
            out.push(Segment { bank: p.pick.bank, line: p.pick.line, event, category, speaker: e.speaker, rider: e.rider, falloff });
        }
        out
    }

    /// The lines' common gate: the rider before the finish, local or the
    /// focused one.
    fn rider_gate(&self, r: &Speaker) -> bool {
        !r.finished && r.may_speak()
    }

    /// `speech_takeoff_line` (`0x29F9F0`, from `takeoff_cue` once the
    /// landing predictor answers): with at least [`TAKEOFF_AIR`] of air
    /// ahead, not in events of kinds 14–16, a free channel and the rider
    /// near a listener: by the event's peak `0x2084`, `0x2083` or `0x2091`,
    /// with the speaker code and 3.
    pub fn takeoff_line(&mut self, r: &Speaker, air: f32, event_kind: u32, stream: &StreamState, now: u32) {
        if matches!(event_kind, 14..=16) || r.finished || air < TAKEOFF_AIR || !self.rider_gate(r) || !stream.idle() || !r.near {
            return;
        }
        let event = match event_peak(event_kind) {
            1 => 0x2084,
            2 => 0x2083,
            _ => 0x2091,
        };
        self.line(event, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant), 3], now);
    }

    /// `speech_reaction_line` (`0x29FCA8`, from `rider_reaction` as a
    /// reaction of kind 1 or 2 starts): the rider near a listener (no free
    /// channel needed): a cheer (`uber` false) `0x2082`, `0x209A`, `0x209C`
    /// by the peak, an Uber `0x2090`, `0x209B`, `0x209D`; the speaker code.
    pub fn reaction_line(&mut self, r: &Speaker, uber: bool, event_kind: u32, now: u32) {
        if !self.rider_gate(r) || !r.near {
            return;
        }
        let event = match (uber, event_peak(event_kind)) {
            (false, 1) => 0x2082,
            (false, 2) => 0x209A,
            (false, _) => 0x209C,
            (true, 1) => 0x2090,
            (true, 2) => 0x209B,
            (true, _) => 0x209D,
        };
        self.line(event, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant)], now);
    }

    /// `speech_crash_leave_line` (`0x2A0000`, from `state_crash_leave` on
    /// even game ticks): a free channel, the rider near a listener: by the
    /// peak `0x2088`, `0x20A0`, `0x20A1`, with the speaker code and 1 in
    /// free riding (events 17–21) or game mode 4, else 3.
    pub fn crash_leave_line(&mut self, r: &Speaker, event_kind: u32, game_mode: u32, stream: &StreamState, now: u32) {
        if !self.rider_gate(r) || !stream.idle() || !r.near {
            return;
        }
        let second = if matches!(event_kind, 17..=21) || game_mode == 4 { 1 } else { 3 };
        let event = match event_peak(event_kind) {
            1 => 0x2088,
            2 => 0x20A0,
            _ => 0x20A1,
        };
        self.line(event, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant), second], now);
    }

    /// `speech_knock_lines` (`0x2A0758`)'s lines, for a punch that wobbled
    /// (the caller has checked the riders' gate and played the knocked
    /// rider's grunt): channel 0 free, either rider near; by the mood
    /// ([`rivalry_mood`]): 2 the knocked `0x208F`, 1 `0x207E`, each then the
    /// knocker `0x208A`; 0 the knocked `0x2078` and the knocker `0x208E`;
    /// each [its speaker code, 3].
    pub fn knock_lines(&mut self, knocker: &Speaker, knocked: &Speaker, mood: u8, stream: &StreamState, now: u32) {
        if !stream.idle() || !(knocker.near || knocked.near) {
            return;
        }
        let (a, b) = (speaker_code(knocker.character, knocker.variant), speaker_code(knocked.character, knocked.variant));
        let knocked_line = match mood {
            2 => 0x208F,
            1 => 0x207E,
            0 => {
                self.line(0x2078, Some(knocked.index), knocked.character as i32, &[b, 3], now);
                self.line(0x208E, Some(knocker.index), knocker.character as i32, &[a, 3], now);
                return;
            }
            _ => return,
        };
        self.line(knocked_line, Some(knocked.index), knocked.character as i32, &[b, 3], now);
        self.line(0x208A, Some(knocker.index), knocker.character as i32, &[a, 3], now);
    }

    /// `speech_pass_lines` (`0x2A0288(sound, passer, passed)`, from
    /// `sound_place_change`): both riders in the normal outfit and before
    /// the finish, more than 599 ticks since Go, one local or the focus,
    /// channel 0 free, both near the same listener, and the passer closing
    /// on the passed rider along the passed rider's line direction at
    /// between 670.56 and 1,788.16 cm/s (15 and 40 mph); the second
    /// argument 2 from 1,341.12 (30 mph), else 1. Mood 2: the passer
    /// `0x2081`, the passed `0x207F`; below: the passer `0x2080` (with the
    /// passed rider's name code | 0x1000) and the passed `0x207D`.
    #[allow(clippy::too_many_arguments)]
    pub fn pass_lines(&mut self, passer: &Speaker, passed: &Speaker, closing: f32, since_go: i64, mood: u8, stream: &StreamState, now: u32) {
        const SLOW: f32 = f32::from_bits(0x4427_A3D7);
        const FAST: f32 = f32::from_bits(0x44DF_851E);
        const QUICK: f32 = f32::from_bits(0x44A7_A3D7);
        if passer.variant != 0 || passed.variant != 0 || since_go <= 599 || passer.finished || passed.finished {
            return;
        }
        if !(passer.may_speak() || passed.may_speak()) || !stream.idle() || !passer.near || !passed.near {
            return;
        }
        if !(SLOW < closing && closing < FAST) {
            return;
        }
        let second = if QUICK <= closing { 2 } else { 1 };
        let (a, b) = (speaker_code(passer.character, passer.variant), speaker_code(passed.character, passed.variant));
        if mood == 2 {
            self.line(0x2081, Some(passer.index), passer.character as i32, &[a, second], now);
            self.line(0x207F, Some(passed.index), passed.character as i32, &[b, second], now);
        } else if mood < 2 {
            let name = name_code(passed.character, passed.variant) | 0x1000;
            self.line(0x2080, Some(passer.index), passer.character as i32, &[a, second, name], now);
            self.line(0x207D, Some(passed.index), passed.character as i32, &[b, second], now);
        }
    }

    /// `speech_press_line` (`0x2A1288`, from `press_depth` each step while
    /// the press's hold, before the step moves it, is over 0.8): the rider
    /// local or the focus (the finish not checked), channel 0 free, near a
    /// listener: `0x20B8` with the speaker code.
    pub fn press_line(&mut self, r: &Speaker, stream: &StreamState, now: u32) {
        if r.may_speak() && stream.idle() && r.near {
            self.line(0x20B8, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant)], now);
        }
    }

    /// `speech_bump_line` (`0x2A0B98`, from `rider_bump` with its flag set,
    /// after the wobble's anim)'s gate: the rider before the finish, local
    /// or the focus, channel 0 free, near a listener. Then a grunt (kind
    /// 2), then, for a stumble, [`Speech::bump_line`].
    pub fn bump_heard(r: &Speaker, stream: &StreamState) -> bool {
        !r.finished && r.may_speak() && stream.idle() && r.near
    }

    /// `speech_bump_line`'s line, after its grunt: for a stumble (anims
    /// 0x3A, 0x3C) of a local human rider, `0x2077` with the speaker code.
    pub fn bump_line(&mut self, r: &Speaker, stumble: bool, now: u32) {
        if stumble && r.local {
            self.line(0x2077, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant)], now);
        }
    }

    /// `arcade_level_line` (`0x2A3928`, from `sound_trick_level` as the
    /// trick level's timer starts): the announcer's `0x20A8` for the focused
    /// rider, before the finish unless the argument is 2; no position,
    /// speaker 12.
    pub fn level_line(&mut self, r: &Speaker, arg: u32, now: u32) {
        if r.focused && (arg == 2 || !r.finished) {
            self.line(0x20A8, None, speaker::ANNOUNCER, &[arg], now);
        }
    }

    /// `arcade_effect_line` (`0x2A3BE0`, `0x2145`, the meter's multiplier)
    /// and `arcade_trick_line` (`0x2A3B08`, `0x2133`, tricks): the
    /// announcer for a rider before the finish.
    pub fn effect_line(&mut self, r: &Speaker, arg: u32, now: u32) {
        if !r.finished {
            self.line(0x2145, None, speaker::ANNOUNCER, &[arg], now);
        }
    }

    pub fn trick_line(&mut self, r: &Speaker, arg: u32, now: u32) {
        if !r.finished {
            self.line(0x2133, None, speaker::ANNOUNCER, &[arg], now);
        }
    }

    /// `dj_line_20e5` (`0x2A2418(sound, a, b)`, the welcome): the stream
    /// stopped (`speech_stop`), then `0x20E5` [language, 1 if `a` else 2,
    /// 2 if `b` else 1], speaker 10, no position.
    pub fn dj_welcome_line(&mut self, a: bool, b: bool, now: u32) {
        self.stop_stream = true;
        self.log.push("speech stopped for the DJ".into());
        self.line(0x20E5, None, speaker::DJ, &[ENGLISH, if a { 1 } else { 2 }, if b { 2 } else { 1 }], now);
    }

    /// `dj_line_song` (`0x2A2588`): the song announcement `0x20CF`
    /// [language, 3, bit v of the low word for a SEDVALUE v below 100, of
    /// the high word for v − 100 from 100; none for 999 or a negative].
    pub fn dj_song_line(&mut self, v: i32, now: u32) {
        let (lo, hi) = match v {
            ..0 | 999 => (0, 0),
            0..100 => (1u32 << (v & 31), 0),
            _ => (0, 1u32 << ((v - 100) & 31)),
        };
        self.line(0x20CF, None, speaker::DJ, &[ENGLISH, 3, lo, hi], now);
    }

    /// `dj_go_lines` (`0x2A2E98`, at Go in Quick Play and split screen):
    /// the welcome, resolved at once (`speech_resolve_now`), and the song's
    /// announcement flagged with the playing song's SEDVALUE.
    pub fn dj_go_lines(&mut self, sed_value: i32, now: u32) {
        self.dj_welcome_line(false, false, now);
        self.resolve_now(now);
        self.dj_song = Some(sed_value);
    }

    /// `dj_timer_fired` (`0x28E270`), a DJ timer run out (the music's
    /// timers, record `0x4A2FE8`; its arguments `+0x1C` the kind, `+0x20`
    /// a value): kind 0 the welcome (`dj_line_20e5(1, 0)`), kinds 1 and 2
    /// its other forms ((1, 1), (0, 1)), each resolved at once; kinds 3–5
    /// (a value of −1 does nothing) the song's announcement flagged with
    /// the value, after the welcome (3: (1, 0), 4: (0, 0)) for 3 and 4;
    /// kind 7 the welcome (1, 0) and the announcement of the current song
    /// (`sed_value`, `music_current_sedvalue`). Others nothing. The flags
    /// for lines the port doesn't have aren't set: kind 0's `0x20BA`
    /// (`+0x576C`) and, on peak 1, `0x212C` (`+0x577C`, `+0x5780` = 2);
    /// kinds 1 and 2's banter (`+0x574C`); kinds 3–5's `0x212D` (`+0x5770`,
    /// a first-time event's); kind 7's `0x212B` (`+0x5784`).
    pub fn dj_timer(&mut self, kind: i32, value: i32, sed_value: i32, now: u32) {
        self.log.push(format!("DJ timer {kind} ({value})"));
        match kind {
            0 | 1 | 2 | 7 => {
                self.dj_welcome_line(kind != 2, matches!(kind, 1 | 2), now);
                self.resolve_now(now);
                if kind == 7 {
                    self.dj_song = Some(sed_value);
                }
            }
            3..=5 if value != -1 => {
                if kind != 5 {
                    self.dj_welcome_line(kind == 3, false, now);
                    self.resolve_now(now);
                }
                self.dj_song = Some(value);
            }
            _ => {}
        }
    }

    /// `dj_next_line` (`0x2A40E0`, the speech interface's `+0x24`, from
    /// channel 0's tick when it falls idle): the first flagged line, its
    /// flag cleared; of those the port raises, the welcome, then the song.
    pub fn dj_next_line(&mut self, now: u32) {
        if self.dj_welcome {
            self.dj_welcome = false;
            self.dj_welcome_line(false, false, now);
        } else if let Some(v) = self.dj_song.take() {
            self.dj_song_line(v, now);
        }
    }

    /// `speech_is_riders` (`0x2A0DE8`): the segment sounding is this
    /// speaker's.
    pub fn is_speaking(stream: &StreamState, speaker: i32) -> bool {
        stream.speaker == Some(speaker)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_by_name() {
        assert_eq!(category_by_name("DJ_Event_Intro_eng", true), cat::DJ);
        assert_eq!(category_by_name("DJ_Event_Intro_eng", false), 11);
        assert_eq!(category_by_name("PA_Medals_eng", true), cat::PA);
        assert_eq!(category_by_name("Arcade_Prompts", true), cat::ARCADE_SPEECH);
        assert_eq!(category_by_name("Arcadia", true), cat::CHARACTER);
        assert_eq!(category_by_name("Char_Silence_500", true), cat::CHARACTER);
        assert_eq!((speaker_code(8, 0), speaker_code(8, 14), event_peak(0), event_peak(4), event_peak(22)), (8, 0, 1, 4, 0));
    }

    #[test]
    fn moods_and_names() {
        // Six riders, no one aggressive: by the relation.
        assert_eq!((rivalry_mood(6, false, 1, 0, 0), rivalry_mood(6, false, 0, 1, 1), rivalry_mood(6, false, 0, 0, 3)), (0, 1, 2));
        assert_eq!((rivalry_mood(2, false, 0, 0, 0), rivalry_mood(6, true, 0, 0, 0), rivalry_mood(6, false, 0, 2, 0)), (2, 2, 2));
        assert_eq!((name_code(7, 0), name_code(9, 0), speaker_code(7, 0), name_code(2, 14)), (0x80, 0x40, 0x40, 0x1000));
    }

    #[test]
    fn the_list_refuses_repeats() {
        let db = EventDb { key: (1, 0), events: Vec::new() };
        let mut s = Speech::new(db, Vec::new(), 0);
        assert!(s.queue(0.0, 0x2077, Some(0), 3, false));
        assert!(!s.queue(0.0, 0x2077, Some(1), 4, false));
        assert!(s.queue(0.0, 0x2077, Some(1), 4, true));
        for _ in 0..QUEUE_LIFE {
            s.queue_tick();
        }
        assert!(s.queue(0.0, 0x2077, Some(1), 4, false));
        for i in 0..9 {
            assert!(s.queue(0.0, 0x3000 + i, None, 10, false));
        }
        assert!(!s.queue(0.0, 0x4000, None, 10, false));
    }

    /// The DJ timers: the welcome stops the stream (kinds 0–4 and 7, not
    /// 5); the song's flag takes the timer's value (kinds 3–5, none for
    /// −1) or the current song's (7).
    #[test]
    fn dj_timers() {
        let db = EventDb { key: (1, 0), events: Vec::new() };
        let mut s = Speech::new(db, Vec::new(), 0);
        s.dj_timer(3, -1, 4, 10);
        assert_eq!((s.stop_stream, s.dj_song), (false, None));
        s.dj_timer(1, 0, 4, 10);
        assert_eq!((std::mem::take(&mut s.stop_stream), s.dj_song), (true, None));
        s.dj_timer(5, 9, 4, 10);
        assert_eq!((std::mem::take(&mut s.stop_stream), s.dj_song.take()), (false, Some(9)));
        s.dj_timer(3, 7, 4, 10);
        assert_eq!((std::mem::take(&mut s.stop_stream), s.dj_song.take()), (true, Some(7)));
        s.dj_timer(7, 0, 4, 10);
        assert_eq!((s.stop_stream, s.dj_song), (true, Some(4)));
    }

    /// The disc's bump line for Psymon: the silence, then one of his
    /// collision lines of attribute 0 (`SSX3_EXTRACTED`, the dump's root).
    #[test]
    fn the_discs_bump_line() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED") else { return };
        let mut s = Speech::load(&Path::new(&root).join("DATA/AUDIO"), "ENGLISH", 5).expect("speech");
        assert_eq!(s.dats.len(), 323);
        let psy = Speaker { index: 0, character: 8, local: true, focused: true, near: true, ..Speaker::default() };
        s.bump_line(&psy, true, 100);
        let idle = StreamState::default();
        assert!(s.tick(&idle, 101, |_| true).is_empty());
        let segs = s.tick(&idle, 102, |_| true);
        assert_eq!(segs.len(), 2, "{:?}", s.log);
        assert_eq!(s.name(segs[0].bank), "Char_Silence_500");
        assert_eq!(s.name(segs[1].bank), "Post_Object_Collision_psy");
        assert_eq!(s.lib.banks[segs[1].bank].header.lines[segs[1].line].attrs, [0]);
        assert_eq!((segs[1].category, segs[1].speaker, segs[1].falloff), (cat::CHARACTER, 8, LOCAL_FALLOFF));
        assert!(s.wav(segs[1].bank, segs[1].line).unwrap().exists());
        // The DJ's welcome at Go: a silence, the big radio intro (attribute
        // 0: argument 3 is 1), a silence; the DJ's category, speaker 10.
        s.dj_go_lines(5, 200);
        assert!(s.stop_stream);
        let segs = s.tick(&idle, 201, |_| true);
        let names: Vec<&str> = segs.iter().map(|g| s.name(g.bank)).collect();
        assert_eq!(names, ["DJ_Silence_500", "DJ_Radio_Big_Intro_eng", "DJ_Silence_500"], "{:?}", s.log);
        assert_eq!(s.lib.banks[segs[1].bank].header.lines[segs[1].line].attrs, [0]);
        assert!(segs.iter().all(|g| g.category == cat::DJ && g.speaker == speaker::DJ && g.rider.is_none()));
        // Then, idle again, the song's announcement is asked for.
        assert!(s.tick(&idle, 202, |_| true).is_empty());
        assert_eq!(s.dj_song, None);
        assert!(!s.tick(&idle, 203, |_| true).is_empty(), "{:?}", s.log);
        // The announcer at level 10: a silence and prompt 4.
        s.level_line(&psy, 0x10, 300);
        assert!(s.tick(&idle, 301, |_| true).is_empty());
        let segs = s.tick(&idle, 302, |_| true);
        assert_eq!(segs.iter().map(|g| s.name(g.bank)).collect::<Vec<_>>(), ["Arcade_Silence_500", "Arcade_Prompts"]);
        assert_eq!(s.lib.banks[segs[1].bank].header.lines[segs[1].line].attrs, [4]);
        assert_eq!((segs[1].category, segs[1].speaker), (cat::ARCADE_SPEECH, speaker::ANNOUNCER));
    }
}
