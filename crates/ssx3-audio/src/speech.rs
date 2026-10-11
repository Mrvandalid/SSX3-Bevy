//! The game's speech around EA's library (`docs/code/speech.md`): the
//! anti-repeat list every line goes through (`speech_queue`), channel 0's
//! tick (`speech_channel_tick`: the DJ's next line, the library resolving a
//! request when the stream is about to fall idle, then playing it), the
//! callback that turns each part into a stream segment (`0x2B0200`: the
//! speaker, its falloff, the mix category by the bank's name), and the
//! lines themselves: the riders', the announcer's and the DJ's (its timers,
//! the flags `dj_next_line` plays and the banter, [`Dj`]).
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

/// `0x2A1900(sound, kind, −1)`: an event's code as the DJ's lines carry it
/// (`dj_line_212d`), by its kind through the jump table at `0x482900`: 1,
/// 2, 4, 8, 0x10 for the races 0–4, then 0x40 doubling up to 0x20000 for
/// kind 16 (no 0x20); 0 past 16. (The kinds 17–21 with a second argument,
/// `dj_line_20cc`'s, pick other bits; nothing the port runs asks.)
pub fn event_code(kind: u32) -> u32 {
    const CODES: [u32; 17] = [1, 2, 4, 8, 0x10, 0x40, 0x80, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000, 0x10000, 0x20000];
    CODES.get(kind as usize).copied().unwrap_or(0)
}

/// What the DJ's lines ask of the race's set-up and the career (the
/// backend's answers, which the game reads as each line is made).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DjRace {
    /// The event's kind (`newrace_event_record`'s first word).
    pub event_kind: u32,
    /// `game_mode_is_6_11` (`0x2A3FF0`): the event type `[0x535612]`.
    pub event_type_6_11: bool,
    /// The race's first rider (`ctx+0xC`'s `+0x28`; the first player):
    /// its character slot and outfit variant.
    pub player: usize,
    pub player_variant: u32,
    /// The event's rival character (`location_rival` `0x145750`).
    pub rival: usize,
    /// The first player's career has peak 2 still closed (`0x146008(…, 0,
    /// 1)` → `0x145F90`: bit 12 of the record's `+0x278`, which a new
    /// career sets and `econ_set_flag` clears when the peak opens).
    pub peak2_closed: bool,
    /// The first player's character holds a medal in both of this peak's
    /// back-country events (`reward_medal` (`0x158980`) of types 4 and 5,
    /// event 14, 15 or 16 by the peak, not −1).
    pub back_country_medals: bool,
    /// The events the first player's career has done (the record's
    /// `+0xACC`, a bit per event; `0x145D38` tests one).
    pub events_done: u32,
}

impl Default for DjRace {
    /// The port's race: a race event (kind 0) outside types 6–11, a new
    /// career (peak 2 closed, no medals, no event done), Mac as the rival.
    fn default() -> Self {
        DjRace { event_kind: 0, event_type_6_11: false, player: 0, player_variant: 0, rival: 3, peak2_closed: true, back_country_medals: false, events_done: 0 }
    }
}

/// The DJ's part of the sound object (from `+0x573C`): the flags
/// `dj_next_line` plays, in its order, the banter's topics, and the race's
/// first-time flags. Flags no code the port runs sets are left out:
/// `+0x5788` (`0x2A0E60`, from the scripts), `+0x5750` and `+0x5754` (a
/// music zone's 13 and the game events' banter), `+0x5758` (`0x20CC`) and
/// `+0x5740` (`0x20E6`) (zones 14–17), `+0x5744` (a rider's line,
/// `0x2A1128`).
#[derive(Debug, Clone, PartialEq)]
pub struct Dj {
    /// What the lines ask of the race (set at the race's enter).
    pub race: DjRace,
    /// `+0x5768`: the welcome.
    pub welcome: bool,
    /// `+0x5784`: `0x212B` (`DJ_BC_Intro`), with the peak.
    pub back_country_intro: bool,
    /// `+0x576C`: `0x20BA` (`DJ_First_Spoke`), with the peak.
    pub first_spoke: bool,
    /// `+0x577C`: `0x212C` (`DJ_Text_Message`), with [`Dj::text_arg`].
    pub text_message: bool,
    /// `+0x5770`: `0x212D` (`DJ_Free_Ride_Intro`), with the event's code.
    pub free_ride_intro: bool,
    /// `+0x5774` with `+0x5778`: the song's announcement with its SEDVALUE.
    pub song: Option<i32>,
    /// `+0x574C`: a banter (`dj_banter(0)`).
    pub banter: bool,
    /// `+0x5780`: `0x212C`'s second argument: 1 from the constructor, 2
    /// from a kind-0 DJ timer on peak 1, back to 1 once the line is asked.
    pub text_arg: u32,
    /// `+0x573C`: the banter topics used, a bit each (the allocation clears
    /// it; never reset by a race).
    pub topics_used: u32,
    /// `+0x5790`: 1 from the constructor; 0 (World Circuit's back-country
    /// start side) makes the next banter the first one.
    pub banter_mark: i32,
    /// `+0x5798`: the topic the next banter takes (−1 none).
    pub next_topic: i32,
    /// `+0x579C`: per event kind, the first time in the event this race
    /// (from the career at the race's enter).
    pub first_time: [bool; 23],
    /// `+0x6258` (the music's: set with the transport's welcome), which
    /// holds back the first banter's topic 0.
    pub hold: bool,
}

impl Default for Dj {
    /// As the sound object's constructor (`0x284990`) leaves it.
    fn default() -> Self {
        Dj { race: DjRace::default(), welcome: false, back_country_intro: false, first_spoke: false, text_message: false, free_ride_intro: false, song: None, banter: false, text_arg: 1, topics_used: 0, banter_mark: 1, next_topic: -1, first_time: [false; 23], hold: false }
    }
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
    /// The DJ's part of the sound object.
    pub dj: Dj,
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
        Speech { lib: Library::new(db, 0, headers, seed), dats, entries: [None; ENTRIES], flag: true, in_race: true, dj: Dj::default(), stop_stream: false, log: Vec::new() }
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
    /// `local` gives a rider's local flag for a segment's falloff; `draw`
    /// is the sound object's generator (`0x2ADC88`, the banter's pick).
    pub fn tick(&mut self, stream: &StreamState, now: u32, local: impl Fn(usize) -> bool, draw: &mut dyn FnMut() -> u32) -> Vec<Segment> {
        let mut out = Vec::new();
        if !stream.idle() {
            self.flag = true;
        } else if !self.flag {
            let played = self.lib.poll(0, now);
            out = self.segments(&played, &local);
            self.flag = true;
        } else {
            self.dj_next_line(now, draw);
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
        self.dj.song = Some(sed_value);
    }

    /// The DJ's part of `audio_race_enter` (`0x286510`): the race's facts
    /// for the lines, and the 23 first-time flags (`+0x579C`), each event
    /// the career hasn't done (`0x145D38`; outside split screen).
    pub fn dj_race_enter(&mut self, race: DjRace) {
        self.dj.race = race;
        for (k, f) in self.dj.first_time.iter_mut().enumerate() {
            *f = race.events_done & (1 << k) == 0;
        }
    }

    /// `dj_flags_clear` (`0x2A4278`, from `audio_race_leave`): every flag
    /// `dj_next_line` reads cleared (`0x212C`'s argument, the topics, the
    /// waiting topic and the first-banter mark are kept).
    pub fn dj_flags_clear(&mut self) {
        let d = &mut self.dj;
        (d.welcome, d.back_country_intro, d.first_spoke, d.text_message, d.free_ride_intro, d.banter) = (false, false, false, false, false, false);
        d.song = None;
    }

    /// `dj_timer_fired` (`0x28E270`), a DJ timer run out (the music's
    /// timers, record `0x4A2FE8`; its arguments `+0x1C` the kind, `+0x20`
    /// a value). Kinds 0, 1, 2 and 7 stop the stream, say the welcome
    /// (`dj_line_20e5` (1, 0), (1, 1), (0, 1), (1, 0)) and resolve it at
    /// once; then, outside event types 6–11, kind 0 flags `0x20BA` and, on
    /// peak 1, `0x212C` with 2; kinds 1 and 2 a banter; kind 7 (in any
    /// type) the current song's announcement (`sed_value`,
    /// `music_current_sedvalue`) and `0x212B`. Kinds 3–5 do nothing for a
    /// value of −1; else 3 and 4 the welcome ((1, 0), (0, 0)) resolved at
    /// once, and all three the song's announcement with the value; outside
    /// types 6–11, with peak 2 closed in the first player's career, on a
    /// peak 1 event its first time this race (cleared then): `0x212D` for
    /// a race or slope style (kinds 0–4, 5–7). Others nothing. (Kinds 0
    /// and 7 also zero `+0x57D4`, `+0x57D8` or `+0x57DC`, which nothing
    /// reads.)
    pub fn dj_timer(&mut self, kind: i32, value: i32, sed_value: i32, now: u32) {
        self.log.push(format!("DJ timer {kind} ({value})"));
        let race = self.dj.race;
        let peak = event_peak(race.event_kind);
        match kind {
            0 | 1 | 2 | 7 => {
                self.dj_welcome_line(kind != 2, matches!(kind, 1 | 2), now);
                self.resolve_now(now);
                match kind {
                    0 if !race.event_type_6_11 => {
                        self.dj.first_spoke = true;
                        if peak == 1 {
                            self.dj.text_message = true;
                            self.dj.text_arg = 2;
                        }
                    }
                    1 | 2 if !race.event_type_6_11 => self.dj.banter = true,
                    7 => {
                        self.dj.song = Some(sed_value);
                        self.dj.back_country_intro = true;
                    }
                    _ => {}
                }
            }
            3..=5 if value != -1 => {
                if kind != 5 {
                    self.dj_welcome_line(kind == 3, false, now);
                    self.resolve_now(now);
                }
                if !race.event_type_6_11 && race.peak2_closed && peak == 1 {
                    let k = race.event_kind;
                    if let Some(first) = self.dj.first_time.get_mut(k as usize).filter(|f| **f) {
                        // `event_kind_is_race` (`0x2A3E08`), `_slopestyle`
                        // (`0x2A3E80`).
                        if k < 8 {
                            self.dj.free_ride_intro = true;
                        }
                        *first = false;
                    }
                }
                self.dj.song = Some(value);
            }
            _ => {}
        }
    }

    /// `dj_next_line` (`0x2A40E0`, the speech interface's `+0x24`, from
    /// channel 0's tick when it falls idle): the first flagged line in this
    /// order, its flag cleared: the welcome (`dj_line_20e5(0, 0)`),
    /// `0x212B`, `0x20BA`, `0x212C`, `0x212D`, (`+0x5788`), the song, the
    /// banter (then `+0x5750`'s, `+0x5754`'s short one, `0x20CC`, `0x20E6`
    /// and `+0x5744`'s rider line, which nothing the port runs flags).
    pub fn dj_next_line(&mut self, now: u32, draw: &mut dyn FnMut() -> u32) {
        let d = &mut self.dj;
        if std::mem::take(&mut d.welcome) {
            self.dj_welcome_line(false, false, now);
        } else if std::mem::take(&mut d.back_country_intro) {
            self.dj_peak_line(0x212B, now);
        } else if std::mem::take(&mut d.first_spoke) {
            self.dj_peak_line(0x20BA, now);
        } else if std::mem::take(&mut d.text_message) {
            self.dj_text_message_line(now);
        } else if std::mem::take(&mut d.free_ride_intro) {
            // `dj_line_212d` (`0x2A2958`): the event's code.
            let code = event_code(d.race.event_kind);
            self.line(0x212D, None, speaker::DJ, &[ENGLISH, code], now);
        } else if let Some(v) = d.song.take() {
            self.dj_song_line(v, now);
        } else if std::mem::take(&mut d.banter) {
            self.dj_banter(false, now, draw);
        }
    }

    /// The DJ's lines that carry the event's peak: `dj_line_212b`
    /// (`0x2A27F8`), `dj_line_20ba` (`0x2A2360`) and the banter's topics 1,
    /// 2, 5, 6 and 7 (`0x2A20F8` with −1, the current event; `0x2A1D40`,
    /// `0x2A1F88`, `0x2A2040`, `0x2A1DF8`): [language, peak], speaker 10.
    fn dj_peak_line(&mut self, event: u16, now: u32) {
        let peak = event_peak(self.dj.race.event_kind);
        self.line(event, None, speaker::DJ, &[ENGLISH, peak], now);
    }

    /// `dj_line_212c` (`0x2A28B0`): `0x212C` [language, `+0x5780`], then
    /// `+0x5780` back to 1 (whether or not the list took the line).
    fn dj_text_message_line(&mut self, now: u32) {
        let arg = self.dj.text_arg;
        self.line(0x212C, None, speaker::DJ, &[ENGLISH, arg], now);
        self.dj.text_arg = 1;
    }

    /// `dj_banter` (`0x2A2B78(sound, short)`): one of eight topics (the
    /// first five when short), resolved at once (`speech_resolve_now`).
    /// The first banter after the mark `+0x5790` was cleared (with
    /// `+0x6258` clear, which only `music_game_event` and
    /// `music_request_new_song` set) is topic 0, marks topic 7 used and
    /// leaves topic 3 for the next (`+0x5798`; it also zeroes `+0x578C`,
    /// which only World Circuit's intro reads). Otherwise, unless
    /// `0x2A4498` speaks of a result instead ([`Speech::dj_banter_veto`]):
    /// a topic left waiting, else a draw of the sound object's generator,
    /// (r & 0x7FFF) × n / 0x7FFF + 1 (`divu`), names the n-th unused topic
    /// counting on from topic 0, n the unused ones among the eight (or
    /// five); with none unused the set is emptied and n is all eight (or
    /// five), topic 3 marked used first when the player's character holds
    /// medals in both of the peak's back-country events. The walk can go
    /// past the five, or past topic 7, where nothing is said; the topic is
    /// marked used either way.
    pub fn dj_banter(&mut self, short: bool, now: u32, draw: &mut dyn FnMut() -> u32) {
        // `+0x6258`, the music's (the transport's welcome).
        let held = self.dj.hold;
        let topic = if self.dj.banter_mark == 0 && !held {
            self.dj.banter_mark = 1;
            self.dj.next_topic = 3;
            self.dj.topics_used |= 0x80;
            0
        } else {
            if self.dj_banter_veto() {
                return;
            }
            if self.dj.next_topic != -1 && !held {
                std::mem::replace(&mut self.dj.next_topic, -1) as u32
            } else {
                let n = if short { 5 } else { 8 };
                let unused = (0..n).filter(|t| self.dj.topics_used >> t & 1 == 0).count() as u32;
                let count = if unused == 0 {
                    self.dj.topics_used = 0;
                    if self.dj.race.back_country_medals {
                        self.dj.topics_used |= 8;
                    }
                    n
                } else {
                    unused
                };
                let target = (draw() & 0x7FFF) * count / 0x7FFF + 1;
                let (mut topic, mut seen) = (0u32, 0);
                loop {
                    seen += !(self.dj.topics_used >> (topic & 31)) & 1;
                    if seen >= target {
                        break topic;
                    }
                    topic += 1;
                }
            }
        };
        self.dj.topics_used |= 1 << (topic & 31);
        self.log.push(format!("DJ banter: topic {topic}"));
        match topic {
            // `0x2A1EB0`: `0x20CA` [language, the first rider's name code,
            // peak].
            0 => {
                let (r, peak) = (self.dj.race, event_peak(self.dj.race.event_kind));
                self.line(0x20CA, None, speaker::DJ, &[ENGLISH, name_code(r.player, r.player_variant), peak], now);
            }
            1 => self.dj_peak_line(0x20E9, now),
            2 => self.dj_peak_line(0x20C8, now),
            // `0x2A2738`: `0x210B` [language, the event's rival's name
            // code (`0x2A1AC8` with variant 0)].
            3 => {
                let rival = name_code(self.dj.race.rival, 0);
                self.line(0x210B, None, speaker::DJ, &[ENGLISH, rival], now);
            }
            4 => self.dj_text_message_line(now),
            5 => self.dj_peak_line(0x20E7, now),
            6 => self.dj_peak_line(0x20E8, now),
            7 => self.dj_peak_line(0x20C9, now),
            _ => {}
        }
        self.resolve_now(now);
    }

    /// `0x2A4498`: a banter replaced by a line about the last result. It
    /// acts only once the DJ's finish line (`0x2A42E8`, from
    /// `audio_rider_finish`, through `0x2A4388`) has noted one (`+0x57F8`),
    /// which the port doesn't run: never.
    pub fn dj_banter_veto(&self) -> bool {
        false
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

    /// A speech without the disc's data, for the DJ's logic.
    fn bare() -> Speech {
        Speech::new(EventDb { key: (1, 0), events: Vec::new() }, Vec::new(), 0)
    }

    /// The events asked of the library, in order, from the log.
    fn said(s: &mut Speech) -> Vec<String> {
        s.log.drain(..).filter_map(|l| l.strip_prefix("say ").map(|x| x.trim_end_matches(": refused").to_string())).collect()
    }

    /// The DJ timers: the welcome stops the stream (kinds 0–4 and 7, not
    /// 5); the song's flag takes the timer's value (kinds 3–5, none for
    /// −1) or the current song's (7); kind 0 flags `0x20BA` and on peak 1
    /// `0x212C` with 2; kinds 1 and 2 a banter; kind 7 `0x212B`; kinds 3–5
    /// `0x212D` the first time in a peak 1 race with peak 2 closed.
    #[test]
    fn dj_timers() {
        let mut s = bare();
        s.dj_race_enter(DjRace::default());
        s.dj_timer(3, -1, 4, 10);
        assert_eq!((s.stop_stream, &s.dj), (false, &Dj { first_time: [true; 23], ..Dj::default() }));
        s.dj_timer(1, 0, 4, 10);
        assert_eq!((std::mem::take(&mut s.stop_stream), s.dj.song, std::mem::take(&mut s.dj.banter)), (true, None, true));
        s.dj_timer(2, 0, 4, 10);
        assert!(std::mem::take(&mut s.stop_stream) && std::mem::take(&mut s.dj.banter));
        s.dj_timer(5, 9, 4, 10);
        assert_eq!((std::mem::take(&mut s.stop_stream), s.dj.song.take(), std::mem::take(&mut s.dj.free_ride_intro)), (false, Some(9), true));
        // Only the first time in the event.
        s.dj_timer(3, 7, 4, 10);
        assert_eq!((std::mem::take(&mut s.stop_stream), s.dj.song.take(), s.dj.free_ride_intro), (true, Some(7), false));
        s.dj_timer(0, 0, 4, 10);
        assert_eq!((std::mem::take(&mut s.dj.first_spoke), std::mem::take(&mut s.dj.text_message), s.dj.text_arg), (true, true, 2));
        s.dj_timer(7, 0, 4, 10);
        assert_eq!((s.stop_stream, s.dj.song, s.dj.back_country_intro), (true, Some(4), true));
        // Event types 6–11: only the welcome, and kind 7's flags.
        let mut s = bare();
        s.dj_race_enter(DjRace { event_type_6_11: true, ..DjRace::default() });
        for kind in [0, 1, 3] {
            s.dj_timer(kind, 7, 4, 10);
        }
        assert_eq!((s.dj.first_spoke, s.dj.text_message, s.dj.banter, s.dj.free_ride_intro, s.dj.song), (false, false, false, false, Some(7)));
        // Peak 2's event (kind 2): `0x20BA` without `0x212C`, and no
        // `0x212D`; nor with peak 2 open, nor for an event done.
        for race in [DjRace { event_kind: 2, ..DjRace::default() }, DjRace { peak2_closed: false, ..DjRace::default() }, DjRace { events_done: 1, ..DjRace::default() }] {
            let mut s = bare();
            s.dj_race_enter(race);
            s.dj_timer(0, 0, 4, 10);
            s.dj_timer(4, 7, 4, 10);
            assert_eq!((s.dj.first_spoke, s.dj.text_message, s.dj.free_ride_intro), (true, race.event_kind == 0, false));
        }
        // A big air (kind 8) is neither race nor slope style: its
        // first-time flag goes, with no line (it is on peak 1).
        let mut s = bare();
        s.dj_race_enter(DjRace { event_kind: 8, ..DjRace::default() });
        s.dj_timer(4, 7, 4, 10);
        assert_eq!((s.dj.free_ride_intro, s.dj.first_time[8]), (false, false));
    }

    /// `dj_next_line` plays one flag a call, in its order, with each
    /// line's arguments; the race's leave clears the flags.
    #[test]
    fn dj_next_line_order() {
        let mut s = bare();
        s.dj_race_enter(DjRace { player: 7, ..DjRace::default() });
        let d = &mut s.dj;
        (d.welcome, d.back_country_intro, d.first_spoke, d.text_message, d.free_ride_intro, d.song, d.banter) = (true, true, true, true, true, Some(105), true);
        d.text_arg = 2;
        let mut draw = || 0u32;
        for _ in 0..8 {
            s.dj_next_line(10, &mut draw);
        }
        assert_eq!(
            said(&mut s),
            [
                "0x20e5 [1, 2, 1]",
                "0x212b [1, 1]",
                "0x20ba [1, 1]",
                "0x212c [1, 2]",
                "0x212d [1, 1]",
                "0x20cf [1, 3, 0, 20]",
                // The banter's first draw, topic 0: Nate's name code.
                "0x20ca [1, 80, 1]",
            ]
        );
        assert_eq!((s.dj.text_arg, s.dj.topics_used), (1, 1));
        s.dj.banter = true;
        s.dj.song = Some(3);
        s.dj_flags_clear();
        assert_eq!((s.dj.banter, s.dj.song, s.dj.topics_used), (false, None, 1));
    }

    /// `dj_banter`'s topics: the n-th unused one by the draw, the set
    /// refilled when spent (topic 3 out with both back-country medals),
    /// the first banter's topic 0 then 3, the walk past the end.
    #[test]
    fn dj_banter_topics() {
        let mut s = bare();
        s.dj_race_enter(DjRace { rival: 8, ..DjRace::default() });
        let topic = |s: &mut Speech, short: bool, r: u32| -> u32 {
            s.dj_banter(short, 10, &mut || r);
            let l = s.log.iter().rev().find_map(|l| l.strip_prefix("DJ banter: topic "));
            l.and_then(|t| t.parse().ok()).expect("a topic")
        };
        // (r & 0x7FFF) × n / 0x7FFF + 1: 0 the first unused, 0x7FFF one
        // past the last (topic 8: nothing said).
        assert_eq!(topic(&mut s, false, 0), 0);
        assert_eq!(topic(&mut s, false, 0x7FFF), 8);
        // 0x4000 × 7 / 0x7FFF = 3: the fourth unused of 1–7.
        assert_eq!(topic(&mut s, false, 0x4000), 4);
        // Short: the unused among topics 0–4 (1, 2, 3): the second.
        assert_eq!(topic(&mut s, true, 0x4000), 2);
        let said_now = said(&mut s);
        assert_eq!(said_now, ["0x20ca [1, 4, 1]", "0x212c [1, 1]", "0x20c8 [1, 1]"]);
        // All five used: refilled, five again (the bits above 4 cleared too).
        s.dj.topics_used = 0x1F;
        assert_eq!(topic(&mut s, true, 0x7FFF), 5);
        assert_eq!(s.dj.topics_used, 0x20);
        // All eight used, both back-country medals: topic 3 out first
        // (0x3000 × 8 / 0x7FFF = 3: the fourth unused, past 3).
        s.dj.topics_used = 0xFF;
        s.dj.race.back_country_medals = true;
        assert_eq!(topic(&mut s, false, 0x3000), 4);
        assert_eq!(s.dj.topics_used, 0x18);
        // The first banter after the mark is cleared: topic 0, 7 marked,
        // then 3 (the rival's name) without a draw.
        let mut s = bare();
        s.dj_race_enter(DjRace { rival: 8, ..DjRace::default() });
        s.dj.banter_mark = 0;
        s.dj_banter(false, 10, &mut || panic!("no draw"));
        assert_eq!((s.dj.banter_mark, s.dj.next_topic, s.dj.topics_used), (1, 3, 0x81));
        s.dj_banter(false, 10, &mut || panic!("no draw"));
        assert_eq!((s.dj.next_topic, s.dj.topics_used), (-1, 0x89));
        assert_eq!(said(&mut s), ["0x20ca [1, 4, 1]", "0x210b [1, 8]"]);
        assert_eq!(event_code(0), 1);
        assert_eq!((event_code(4), event_code(5), event_code(16), event_code(17)), (0x10, 0x40, 0x20000, 0));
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
        let mut draw = || 0u32;
        assert!(s.tick(&idle, 101, |_| true, &mut draw).is_empty());
        let segs = s.tick(&idle, 102, |_| true, &mut draw);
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
        let segs = s.tick(&idle, 201, |_| true, &mut draw);
        let names: Vec<&str> = segs.iter().map(|g| s.name(g.bank)).collect();
        assert_eq!(names, ["DJ_Silence_500", "DJ_Radio_Big_Intro_eng", "DJ_Silence_500"], "{:?}", s.log);
        assert_eq!(s.lib.banks[segs[1].bank].header.lines[segs[1].line].attrs, [0]);
        assert!(segs.iter().all(|g| g.category == cat::DJ && g.speaker == speaker::DJ && g.rider.is_none()));
        // Then, idle again, the song's announcement is asked for.
        assert!(s.tick(&idle, 202, |_| true, &mut draw).is_empty());
        assert_eq!(s.dj.song, None);
        assert!(!s.tick(&idle, 203, |_| true, &mut draw).is_empty(), "{:?}", s.log);
        // The announcer at level 10: a silence and prompt 4.
        s.level_line(&psy, 0x10, 300);
        assert!(s.tick(&idle, 301, |_| true, &mut draw).is_empty());
        let segs = s.tick(&idle, 302, |_| true, &mut draw);
        assert_eq!(segs.iter().map(|g| s.name(g.bank)).collect::<Vec<_>>(), ["Arcade_Silence_500", "Arcade_Prompts"]);
        assert_eq!(s.lib.banks[segs[1].bank].header.lines[segs[1].line].attrs, [4]);
        assert_eq!((segs[1].category, segs[1].speaker), (cat::ARCADE_SPEECH, speaker::ANNOUNCER));
        // A music zone's DJ timer (kind 1), once Go's welcome has left the
        // list: the welcome's other form (the radio intro's sound effect),
        // then, idle, the banter: the first draw's topic 0, the stories of
        // the first rider (Psymon) on peak 1, and a silence.
        for t in 0..QUEUE_LIFE as u32 {
            s.tick(&idle, 310 + t, |_| true, &mut draw);
        }
        s.dj_race_enter(DjRace { player: 8, ..DjRace::default() });
        s.dj_timer(1, 0, 4, 600);
        let names = |s: &Speech, segs: &[Segment]| segs.iter().map(|g| s.name(g.bank).to_string()).collect::<Vec<_>>();
        let segs = s.tick(&idle, 601, |_| true, &mut draw);
        assert_eq!(names(&s, &segs), ["DJ_Radio_Big_Intro_FX_eng"], "{:?}", s.log);
        assert!(s.tick(&idle, 602, |_| true, &mut draw).is_empty());
        let segs = s.tick(&idle, 603, |_| true, &mut draw);
        assert_eq!(names(&s, &segs), ["DJ_Hub_Char_Stories_eng", "DJ_Silence_1000"], "{:?}", s.log);
        assert!(segs.iter().all(|g| g.category == cat::DJ && g.speaker == speaker::DJ));
    }
}
