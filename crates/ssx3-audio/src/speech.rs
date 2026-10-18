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
/// kind 16 (no 0x20); 0 past 16.
pub fn event_code(kind: u32) -> u32 {
    event_code_in(kind, -1)
}

/// `0x2A1900(sound, kind, zone)`: [`event_code`] for kinds 0–16 whatever
/// the second argument; past 16, with one other than −1 (`dj_line_20cc`'s
/// music zone value, 14–17), a bit by the free-ride kind and the zone
/// (read in the disassembly): 17 → 14: 1, 15: 0x40, 16: 0x200; 18 → 14:
/// 2, 17: 0x1000; 19 → 14: 4, 16: 0x400, 17: 0x2000; 20 → 14: 8, 15:
/// 0x80; 21 → 14: 0x10, 15: 0x100, 16: 0x800, 17: 0x4000; else 0.
pub fn event_code_in(kind: u32, zone: i32) -> u32 {
    const CODES: [u32; 17] = [1, 2, 4, 8, 0x10, 0x40, 0x80, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000, 0x10000, 0x20000];
    if let Some(&c) = CODES.get(kind as usize) {
        return c;
    }
    match (kind, zone) {
        (17, 14) => 1,
        (17, 15) => 0x40,
        (17, 16) => 0x200,
        (18, 14) => 2,
        (18, 17) => 0x1000,
        (19, 14) => 4,
        (19, 16) => 0x400,
        (19, 17) => 0x2000,
        (20, 14) => 8,
        (20, 15) => 0x80,
        (21, 14) => 0x10,
        (21, 15) => 0x100,
        (21, 16) => 0x800,
        (21, 17) => 0x4000,
        _ => 0,
    }
}

/// `0x2A1B90`: the PA's place code outside split screen, by your place
/// (`[0x536130]`, 0 first): 1, 2, 4, 8, 0x10, 0x200, 0x40, 0x80, 0x100,
/// 0x200 for places 0–9, else 0. (In split screen it reads the rider's own
/// place, `+0xEC`, in a race-like event, and 2 or 1 otherwise; not
/// ported.)
pub fn pa_place_code(place: i32) -> u32 {
    const CODES: [u32; 10] = [1, 2, 4, 8, 0x10, 0x200, 0x40, 0x80, 0x100, 0x200];
    usize::try_from(place).ok().and_then(|p| CODES.get(p)).copied().unwrap_or(0)
}

/// What `dj_rider_finish` (`0x2A42E8`) reads at the focused rider's
/// finish in World Circuit (`audio_rider_finish` calls it only with
/// `[0x535611]` 0).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DjFinish {
    /// The `GameModeMan`'s heat (`+0x00`), next heat (`+0x70`) and `+0x98`.
    pub heat: i32,
    pub next_heat: i32,
    pub heats_flag: bool,
    /// Your place (`[0x536130]`, 0 first).
    pub place: i32,
    /// The first rider's trick object (`Rider+0x790`): its knockdowns
    /// (`+0x128`, counted only in a race-like event, `0x2A3DA0`) and its
    /// Ubers landed (`+0x114`).
    pub knockdowns: i32,
    pub ubers: i32,
    /// The first rider still in (`Rider+0x480` ^ 1).
    pub still_in: bool,
    /// The event's kind (`newrace_event_record`'s first word).
    pub event_kind: i32,
}

/// The DJ's note of the last results (`+0x57F8`–`+0x5814`), which
/// `dj_banter_veto` speaks of in place of a banter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DjResult {
    /// `+0x57F8`: a result noted; `+0x57FC`: the final heat with the
    /// rider still in.
    pub noted: bool,
    pub eligible: bool,
    /// `+0x5800` your place, `+0x5804` the knockdowns and `+0x5808` the
    /// Ubers summed over the heats, `+0x5810` the event's kind.
    pub place: i32,
    pub knockdowns: i32,
    pub ubers: i32,
    pub event: i32,
    /// `+0x580C`: the result line said last (−1 none).
    pub last: i32,
    /// `+0x6254` (back to the mountain, `music_game_event(20)`) and
    /// `+0x5814` (the event it named; 0x17 none).
    pub mountain: bool,
    pub mountain_event: i32,
}

impl Default for DjResult {
    /// As the constructor's `dj_result_clear(sound, 1)` leaves it.
    fn default() -> Self {
        DjResult { noted: false, eligible: false, place: -1, knockdowns: 0, ubers: 0, event: -1, last: -1, mountain: false, mountain_event: 0x17 }
    }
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
    /// The first player's character holds a medal of both types 4 and 5
    /// in its peak's back-country event (`dj_banter` `0x2A2B78`:
    /// `reward_medal` (`0x158980`, signed: none −1) of profile 0 and the
    /// first used slot's character, event 14 on NewRace's event's peak 1,
    /// 15 on peak 2, else 16; read 2026-10-12).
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
/// first-time flags. A flag no code the port runs sets is left out:
/// `+0x5744` (a rider's line, `0x2A1128`).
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
    /// `+0x5788`: the rival's line (`rider_line_20d3(0, 0)`: the riders'
    /// manager's second rider about the first, [`Speech::riders`]).
    pub rival_line: bool,
    /// `+0x5774` with `+0x5778`: the song's announcement with its SEDVALUE.
    pub song: Option<i32>,
    /// `+0x574C`: a banter (`dj_banter(0)`).
    pub banter: bool,
    /// `+0x5750`: a banter from a music zone's 13 (`dj_banter(0)`).
    pub zone_banter: bool,
    /// `+0x5754`: a short banter (`dj_banter(1)`), from the welcome back
    /// on the mountain (`music_game_event(20)`).
    pub short_banter: bool,
    /// `+0x5758` with `+0x575C`: `dj_line_20cc` with a music zone's
    /// value (14–17); `+0x5740`: `dj_line_20e6`.
    pub zone_line: Option<i32>,
    pub zone_20e6: bool,
    /// The results `dj_banter_veto` speaks of.
    pub result: DjResult,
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
    /// `+0x578C`: World Circuit's back-country intro (set by
    /// `gamestate_start_side_begin` with the marks above; cleared by the
    /// first banter, `music_request_new_song` and the return to the
    /// mountain), which `music_game_event(19, 1)` reads as a cinematic
    /// ends.
    pub bc_intro: bool,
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
        Dj { race: DjRace::default(), welcome: false, back_country_intro: false, first_spoke: false, text_message: false, free_ride_intro: false, rival_line: false, song: None, banter: false, zone_banter: false, short_banter: false, zone_line: None, zone_20e6: false, result: DjResult::default(), text_arg: 1, topics_used: 0, banter_mark: 1, next_topic: -1, bc_intro: false, first_time: [false; 23], hold: false }
    }
}

/// What the game asks of the channel's stream.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StreamState {
    /// Something is queued (the stream's state isn't 0).
    pub queued: bool,
    /// Its requests (`streams_queued_count` `0x2AAB30`: the segments
    /// queued, the one sounding among them; 0 taken as 1 when `queued`).
    pub requests: usize,
    /// It is sounding (`streams_is_playing` `0x2AAD50`), with this much
    /// left of the request sounding (`stream_ms_left` `0x2A9E30`: the
    /// current request's in state 2, its samples left × 1000 / its rate,
    /// `sstream_request_status` `0x3B7790`; 0 otherwise).
    pub playing: bool,
    pub left_ms: f32,
    /// The speaker of the segment sounding (its voice's `+0x80`).
    pub speaker: Option<i32>,
}

impl StreamState {
    /// `speech_channel_idle` (`0x2AFFB8`, and `speech_channel_free`): nothing
    /// queued, or one request alone, sounding with less than half a second
    /// left (its ms truncated to an int).
    pub fn idle(&self) -> bool {
        !self.queued || (self.requests <= 1 && self.playing && ((self.left_ms as i32) as f32) < IDLE_LEFT_MS)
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

/// What a cue list's speech ([`Speech::cue_speech`]) reads of the race.
#[derive(Debug, Clone, Copy)]
pub struct CueSpeech {
    /// The riders' manager's first two riders (the second the first again
    /// when there is none) and their places (`[0x536130]`, `[0x536134]`).
    pub riders: [Speaker; 2],
    pub places: [i32; 2],
    /// `[0x535611]` (0 World Circuit, 2 split screen), `[0x535612]`, game
    /// mode 4, the riders' count, something of category 0 playing
    /// (`sound_category_playing(0, 0)`), a replay playing
    /// (`sound_game_blocked`).
    pub setup_mode: u8,
    pub event_type: u8,
    pub game_mode_4: bool,
    pub count: usize,
    pub category_0: bool,
    pub blocked: bool,
    /// The Reward interface's `+0x14`: the medal (0 platinum, −1 none).
    pub medal: i32,
}

/// Whom `pa_rider_line` speaks of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaRider {
    /// A rider given, with its result's place (`[0x536130]`).
    Given { rider: Speaker, place: i32 },
    /// None given (id 77): the focused rider and its place in the race
    /// (`Rider+0xEC`); whether the event is race-like (`0x2A3DA0`) and
    /// game mode 4 (`0x2A3D68`).
    Focus { rider: Speaker, place: i32, race_like: bool, game_mode_4: bool },
}

/// What `pa_rider_line` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaTook {
    /// Channel 0 was busy and the caller asked to check (0).
    Refused,
    /// Said, or nothing to say (1).
    Taken,
    /// The rider's place-line timer (1000 ms, record `0x4A3080`) for this
    /// rider (1).
    PlaceTimer(usize),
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
    /// The riders' manager's first two riders (`game_riders` `+0x28`,
    /// `+0x2C`) as the platform last saw them, for the DJ's rival line.
    pub riders: Option<(Speaker, Speaker)>,
    pub log: Vec<String>,
    /// The language's code (`speech_language_code`, the sound object's
    /// `+0x572C`), the DJ's and PA's lines' first argument.
    pub language: u32,
}

/// `speech_language_code`: English's code.
pub const ENGLISH: u32 = 1;

/// `speech_language_code` of the options word's language (bits 22–24: 0
/// American, 1 French, 2 German, 3 Spanish): 1, 2, 4, 8; English's for any
/// other.
pub fn language_code(language: u32) -> u32 {
    if language < 4 { 1 << language } else { ENGLISH }
}

/// The language bank `speech_set_language` (`0x29EAB8`) mounts for a
/// code: `FRENCH.BIG` for 2, `GERMAN.BIG` for 4, `SPANISH.BIG` for 8,
/// else `ENGLISH.BIG`.
pub fn language_bank(code: u32) -> &'static str {
    match code {
        2 => "FRENCH",
        4 => "GERMAN",
        8 => "SPANISH",
        _ => "ENGLISH",
    }
}

impl Speech {
    /// The library for channel 0, its banks in load order: the speech's
    /// own (`audio/speech.big`'s `headers.big`) then the language's
    /// (`langhead.big`).
    pub fn new(db: EventDb, banks: Vec<(PathBuf, Header)>, seed: u32) -> Self {
        let (dats, headers): (Vec<_>, Vec<_>) = banks.into_iter().unzip();
        Speech { lib: Library::new(db, 0, headers, seed), dats, entries: [None; ENTRIES], flag: true, in_race: true, dj: Dj::default(), stop_stream: false, riders: None, log: Vec::new(), language: ENGLISH }
    }

    /// Loads the event database and the banks from the extracted dump's
    /// `DATA/AUDIO` (`SPEECH.BIG` and the language's `.BIG`,
    /// [`language_bank`] of its code `language`), each folder's headers in
    /// name order (the order only tags the library's anti-repeat draws,
    /// which compare tags for equality).
    pub fn load(audio: &Path, language: u32, seed: u32) -> Option<Self> {
        let speech = audio.join("SPEECH.BIG/data/speech/char");
        let lang = audio.join(format!("{}.BIG/data/speech/char", language_bank(language)));
        let db = EventDb::parse(&ssx3_formats::data::read(speech.join("headers.big/data/speech/char/eventdat/Events.evt")).ok()?).ok()?;
        let mut banks = Vec::new();
        for (dir, sub) in [(&speech, "headers.big"), (&lang, "langhead.big")] {
            let mut names: Vec<PathBuf> = ssx3_formats::data::read_dir(dir.join(sub).join("data/speech/char")).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hdr"))).collect();
            names.sort();
            for h in names {
                let header = Header::parse(&ssx3_formats::data::read(&h).ok()?).ok()?;
                let stem = h.file_stem()?.to_string_lossy().into_owned();
                banks.push((dir.join(format!("{stem}.dat")), header));
            }
        }
        let mut speech = Speech::new(db, banks, seed);
        speech.language = language;
        Some(speech)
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

    /// `pa_finish_line` (`0x2A3430`, from `audio_rider_finish` for the
    /// focused rider still in): in the normal outfit (`0x123168`), outside
    /// the rival challenges (event types 4 and 5, `0x2A3F70`): `0x20C5`
    /// [language, the rider's name code, [`pa_place_code`]] at speaker 11.
    /// In the rival challenges it asks instead for a 1000 ms timer (record
    /// `0x4A3080`, `rider_place_line_timer` `0x2A10B0`) that has the rider
    /// say [`Speech::rider_place_line`]: true then.
    pub fn pa_finish_line(&mut self, r: &Speaker, place: i32, event_type: u8, now: u32) -> bool {
        if r.variant != 0 {
            return false;
        }
        if matches!(event_type, 4 | 5) {
            return true;
        }
        self.line(0x20C5, None, speaker::PA, &[self.language, name_code(r.character, r.variant), pa_place_code(place)], now);
        false
    }

    /// `cue_speech` (`0x2A1700(sound, command)`, a cue list's audio
    /// command but 0x10 and 0x11, `cues_keys` `0x280610`), read
    /// 2026-10-12: 0 `pa_line_20c0` (`0x2A2EE8`: outside game mode 4, in
    /// World Circuit with one rider and nothing of category 0 playing,
    /// `0x20C0` [language, 1]; its music part is the platform's); 1 and 2
    /// `pa_line_20c1`, `pa_line_20c2` (`0x2A2FD8`, `0x2A3080`: `0x20C1`,
    /// `0x20C2` [language, the first rider's name code]); 3 `pa_go_line`
    /// (`0x2A3128`: no replay playing, `0x20C3` [language, the event's
    /// code]); 5 `pa_finish_line` for the first rider (its timer asked:
    /// true); 7 `pa_line_20c7` (`0x2A3588`: no replay playing; in split
    /// screen the second player when its place is better, `0x20C7`
    /// [language, its name code, places 0–2 → 1, 2, 4, else 0; outside
    /// split screen 8 when the Reward interface's medal, `+0x14`, is
    /// platinum]); 8 `dj_line_20c8`; 10 `dj_line_20ca`; 12 `dj_line_20cc`
    /// (`0x2A2290` with −1: `0x20CC` [language, the event's code, 3]); 14
    /// `dj_line_20ba`; 15 `pa_line_20bb` (`0x2A3708`: `0x20BB` [language,
    /// the event's code]). Any other nothing. At speaker 11 (the PA) or
    /// 10 (the DJ).
    pub fn cue_speech(&mut self, command: u32, c: &CueSpeech, now: u32) -> bool {
        let first = name_code(c.riders[0].character, c.riders[0].variant);
        let code = event_code(self.dj.race.event_kind);
        match command {
            0 if !c.game_mode_4 && c.setup_mode == 0 && c.count < 2 && !c.category_0 => self.line(0x20C0, None, speaker::PA, &[self.language, 1], now),
            1 => self.line(0x20C1, None, speaker::PA, &[self.language, first], now),
            2 => self.line(0x20C2, None, speaker::PA, &[self.language, first], now),
            3 if !c.blocked => self.line(0x20C3, None, speaker::PA, &[self.language, code], now),
            5 => return self.pa_finish_line(&c.riders[0], c.places[0], c.event_type, now),
            7 if !c.blocked => {
                let k = usize::from(c.setup_mode == 2 && c.places[1] < c.places[0]);
                let r = c.riders[k];
                let place = if c.setup_mode == 2 || c.medal != 0 {
                    match c.places[k] {
                        0 => 1,
                        1 => 2,
                        2 => 4,
                        _ => 0,
                    }
                } else {
                    8
                };
                self.line(0x20C7, None, speaker::PA, &[self.language, name_code(r.character, r.variant), place], now);
            }
            8 => self.dj_peak_line(0x20C8, now),
            10 => {
                let (r, peak) = (self.dj.race, event_peak(self.dj.race.event_kind));
                self.line(0x20CA, None, speaker::DJ, &[self.language, name_code(r.player, r.player_variant), peak], now);
            }
            12 => self.line(0x20CC, None, speaker::DJ, &[self.language, code, 3], now),
            14 => self.dj_peak_line(0x20BA, now),
            15 => self.line(0x20BB, None, speaker::PA, &[self.language, code], now),
            _ => {}
        }
        false
    }

    /// `rider_line_20d3` (`0x2A0E60(sound, speaker, about)`): the speaker
    /// near a listener: `0x20D3` [its speaker code, the other's name code,
    /// 4], spoken by the speaker's character.
    pub fn rider_line_20d3(&mut self, r: &Speaker, about: &Speaker, now: u32) {
        if r.near {
            self.line(0x20D3, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant), name_code(about.character, about.variant), 4], now);
        }
    }

    /// `rider_line_20d4` (`0x2A0FA8(sound, speaker, about)`, a cinematic's
    /// rider line 1): the speaker near a listener: `0x20D4` [its speaker
    /// code, the other's name code], spoken by the speaker's character.
    pub fn rider_line_20d4(&mut self, r: &Speaker, about: &Speaker, now: u32) {
        if r.near {
            self.line(0x20D4, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant), name_code(about.character, about.variant)], now);
        }
    }

    /// `rider_place_line` (`0x2A1128`): the rider near a listener: `0x20B9`
    /// [its speaker code, 1 when its [`pa_place_code`] is 1 (first); else
    /// 2 in the rival challenges (event types 4, 5) or split screen (set-up
    /// mode 2); else 4 for codes 2 and 4 (second, third), else 2].
    pub fn rider_place_line(&mut self, r: &Speaker, place: i32, event_type: u8, setup_mode: u8, now: u32) {
        if !r.near {
            return;
        }
        let code = pa_place_code(place);
        let second = if code == 1 {
            1
        } else if matches!(event_type, 4 | 5) || setup_mode == 2 {
            2
        } else if matches!(code, 2 | 4) {
            4
        } else {
            2
        };
        self.line(0x20B9, Some(r.index), r.character as i32, &[speaker_code(r.character, r.variant), second], now);
    }

    /// `pa_rider_line` (`0x2A31F8(sound, rider, check, view)`): a rider
    /// given (the finish's) in the rival challenges (event types 4, 5,
    /// `0x2A3F70`) asks for a 1000 ms timer (record `0x4A3080`) that has
    /// the rider say [`Speech::rider_place_line`]. Otherwise, outside event
    /// types 6–11: refused when `check` finds channel 0 busy; with no
    /// rider (a world trigger's id 77) nothing outside a race-like event or
    /// in game mode 4, else the focused rider with its place in the race
    /// (`Rider+0xEC`, 0 first: 0–5 → 1, 2, 4, 8, 0x10, 0x200, else 0) for
    /// the place code; a rider given has [`pa_place_code`] of its result.
    /// In the normal outfit (`0x123168`): `0x20C4` [language, the name
    /// code, the place code] at speaker 11.
    pub fn pa_rider_line(&mut self, who: PaRider, check: bool, event_type: u8, stream: &StreamState, now: u32) -> PaTook {
        if let PaRider::Given { rider, .. } = who
            && matches!(event_type, 4 | 5)
        {
            return PaTook::PlaceTimer(rider.index);
        }
        if (6..=11).contains(&event_type) {
            return PaTook::Taken;
        }
        if check && !stream.idle() {
            return PaTook::Refused;
        }
        let (r, code) = match who {
            PaRider::Given { rider, place } => (rider, pa_place_code(place)),
            PaRider::Focus { race_like, game_mode_4, .. } if !race_like || game_mode_4 => return PaTook::Taken,
            PaRider::Focus { rider, place, .. } => (rider, if (0..6).contains(&place) { pa_place_code(place) } else { 0 }),
        };
        if r.variant == 0 {
            self.line(0x20C4, None, speaker::PA, &[self.language, name_code(r.character, r.variant), code], now);
        }
        PaTook::Taken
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
    /// The rider's front-end lines (`rider_view_speak` `0x1A0390`):
    /// `fe_rider_line_20bd` (`0x2A14A0`, Equip Gear left) and
    /// `fe_rider_line_20bc` (`0x2A13D8`, a character chosen; not in World
    /// Circuit, set-up mode 0): channel 0 free, `0x20BD` or `0x20BC`
    /// [the character's speaker code] at the character's speaker, its
    /// anti-repeat entry refreshed.
    pub fn fe_rider_line(&mut self, character: usize, equip: bool, setup_mode: u8, stream: &StreamState, now: u32) {
        if !stream.idle() || (!equip && setup_mode == 0) {
            return;
        }
        let event = if equip { 0x20BD } else { 0x20BC };
        if self.queue(0.0, event, None, character as i32, true) {
            self.say(event, &[speaker_code(character, 0)], now);
        }
    }

    /// `arcade_boost_line` (`0x2A3840`, from `rider_speed_boost` with 1 and
    /// `rider_trick_boost` with 2): the announcer's `0x20A7` [n] for the
    /// focused rider before the finish; no position, speaker 12.
    pub fn boost_line(&mut self, r: &Speaker, arg: u32, now: u32) {
        if r.focused && !r.finished {
            self.line(0x20A7, None, speaker::ANNOUNCER, &[arg], now);
        }
    }

    /// `arcade_checkpoint_line` (`0x2A3A10`, from `trick_checkpoint` with 1
    /// for a local human rider): the announcer's `0x20A9` [n] for a rider
    /// before the finish, the focused one unless n is 1; nothing for 0.
    pub fn checkpoint_line(&mut self, r: &Speaker, arg: u32, now: u32) {
        if !r.finished && (arg == 1 || r.focused) && arg != 0 {
            self.line(0x20A9, None, speaker::ANNOUNCER, &[arg], now);
        }
    }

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
        self.line(0x20E5, None, speaker::DJ, &[self.language, if a { 1 } else { 2 }, if b { 2 } else { 1 }], now);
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
        self.line(0x20CF, None, speaker::DJ, &[self.language, 3, lo, hi], now);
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
        d.rival_line = false;
        (d.zone_banter, d.short_banter, d.zone_20e6) = (false, false, false);
        d.zone_line = None;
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
    /// `0x212B`, `0x20BA`, `0x212C`, `0x212D`, the rival's line, the song, the
    /// banter, a music zone's banter (`+0x5750`), the short one
    /// (`+0x5754`), `dj_line_20cc` with the zone's value (`+0x5758`),
    /// `dj_line_20e6` (`+0x5740`) (then `+0x5744`'s rider line, which
    /// nothing the port runs flags).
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
            self.line(0x212D, None, speaker::DJ, &[self.language, code], now);
        } else if std::mem::take(&mut d.rival_line) {
            if let Some((first, second)) = self.riders {
                self.rider_line_20d3(&second, &first, now);
            }
        } else if let Some(v) = d.song.take() {
            self.dj_song_line(v, now);
        } else if std::mem::take(&mut d.banter) || std::mem::take(&mut d.zone_banter) {
            self.dj_banter(false, now, draw);
        } else if std::mem::take(&mut d.short_banter) {
            self.dj_banter(true, now, draw);
        } else if let Some(zone) = d.zone_line.take() {
            // `dj_line_20cc` (`0x2A2290`): [language, the event's code by
            // the zone, 3].
            let code = event_code_in(d.race.event_kind, zone);
            self.line(0x20CC, None, speaker::DJ, &[self.language, code, 3], now);
        } else if std::mem::take(&mut d.zone_20e6) {
            // `dj_line_20e6` (`0x2A2500`): [language].
            self.line(0x20E6, None, speaker::DJ, &[self.language], now);
        }
    }

    /// A music zone's DJ flags (`music_zone` `0x28D6B0`, for the focused
    /// rider, a new cue in a new region outside event types 6–11): 13 a
    /// banter (`+0x5750`), 14–17 `0x20CC` with the value and `0x20E6`
    /// (`+0x575C`, `+0x5758`, `+0x5740`).
    pub fn dj_zone(&mut self, value: i32) {
        match value {
            13 => self.dj.zone_banter = true,
            14..=17 => {
                self.dj.zone_line = Some(value);
                self.dj.zone_20e6 = true;
            }
            _ => {}
        }
    }

    /// `music_game_event(20)`'s DJ part (`0x28E8E8`–`0x28E904`, back to the
    /// mountain): `0x212C` unflagged (`+0x577C`), the event it names noted
    /// (`+0x5814`) with the mark `+0x6254`; with the welcome
    /// (`0x28EAF4`–`0x28EB14`) the short banter (`+0x5754`).
    pub fn dj_to_mountain(&mut self, event: i32, welcome: bool) {
        self.dj.text_message = false;
        self.dj.bc_intro = false;
        self.dj.result.mountain_event = event;
        self.dj.result.mountain = true;
        if welcome {
            self.dj.short_banter = true;
        }
    }

    /// `dj_result_clear` (`0x2A42B8(sound, all)`): the result forgotten,
    /// the last line said too with `all`, the event named none (0x17).
    pub fn dj_result_clear(&mut self, all: bool) {
        let r = &mut self.dj.result;
        (r.noted, r.eligible, r.knockdowns, r.ubers, r.place, r.event, r.mountain_event) = (false, false, 0, 0, -1, -1, 0x17);
        if all {
            r.last = -1;
        }
    }

    /// `dj_rider_finish` (`0x2A42E8`, from `audio_rider_finish` for the
    /// focused rider in World Circuit only, `[0x535611]` 0): in heat 1
    /// the result cleared first (`dj_result_clear(0)`); then
    /// `dj_note_result` (`0x2A4388`): unless more heats follow (`+0x98`
    /// clear and the heat below the next), noted, eligible in heat 3 with
    /// the rider still in, the place and the event's kind kept; the
    /// knockdowns and Ubers summed either way.
    pub fn dj_rider_finish(&mut self, f: &DjFinish) {
        if f.heat == 1 {
            self.dj_result_clear(false);
        }
        let r = &mut self.dj.result;
        if f.heats_flag || f.heat >= f.next_heat {
            r.noted = true;
            if f.still_in && f.heat == 3 {
                r.eligible = true;
            }
            r.place = f.place;
            r.event = f.event_kind;
        }
        r.knockdowns += f.knockdowns;
        r.ubers += f.ubers;
    }

    /// The DJ's lines that carry the event's peak: `dj_line_212b`
    /// (`0x2A27F8`), `dj_line_20ba` (`0x2A2360`) and the banter's topics 1,
    /// 2, 5, 6 and 7 (`0x2A20F8` with −1, the current event; `0x2A1D40`,
    /// `0x2A1F88`, `0x2A2040`, `0x2A1DF8`): [language, peak], speaker 10.
    fn dj_peak_line(&mut self, event: u16, now: u32) {
        let peak = event_peak(self.dj.race.event_kind);
        self.line(event, None, speaker::DJ, &[self.language, peak], now);
    }

    /// `dj_line_212c` (`0x2A28B0`): `0x212C` [language, `+0x5780`], then
    /// `+0x5780` back to 1 (whether or not the list took the line).
    fn dj_text_message_line(&mut self, now: u32) {
        let arg = self.dj.text_arg;
        self.line(0x212C, None, speaker::DJ, &[self.language, arg], now);
        self.dj.text_arg = 1;
    }

    /// `dj_banter` (`0x2A2B78(sound, short)`): one of eight topics (the
    /// first five when short), resolved at once (`speech_resolve_now`).
    /// The first banter after the mark `+0x5790` was cleared (with
    /// `+0x6258` clear, which only `music_game_event` and
    /// `music_request_new_song` set) is topic 0, marks topic 7 used and
    /// leaves topic 3 for the next (`+0x5798`; it also zeroes `+0x578C`,
    /// which `music_game_event(19, 1)` reads). Otherwise, unless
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
            self.dj.bc_intro = false;
            0
        } else {
            if self.dj_banter_veto(now, draw) {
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
                self.line(0x20CA, None, speaker::DJ, &[self.language, name_code(r.player, r.player_variant), peak], now);
            }
            1 => self.dj_peak_line(0x20E9, now),
            2 => self.dj_peak_line(0x20C8, now),
            // `0x2A2738`: `0x210B` [language, the event's rival's name
            // code (`0x2A1AC8` with variant 0)].
            3 => {
                let rival = name_code(self.dj.race.rival, 0);
                self.line(0x210B, None, speaker::DJ, &[self.language, rival], now);
            }
            4 => self.dj_text_message_line(now),
            5 => self.dj_peak_line(0x20E7, now),
            6 => self.dj_peak_line(0x20E8, now),
            7 => self.dj_peak_line(0x20C9, now),
            _ => {}
        }
        self.resolve_now(now);
    }

    /// `dj_banter_veto` (`0x2A4498`, read in the disassembly): a banter
    /// replaced by a line about the last result, once one is noted
    /// (`+0x57F8`, cleared here; [`Speech::dj_rider_finish`]). When it was
    /// eligible (`+0x57FC`, cleared too), up to three lines are candidates:
    /// first place (`dj_line_2102` `0x2A2660`: `0x2102` [language, the
    /// first rider's name code, the peak]), five knockdowns or more
    /// (`dj_line_212e` `0x2A2A18`: `0x212E` [language, the event's code]),
    /// Ubers at least 27 in a race, slope style or superpipe (24 in
    /// others; `dj_line_212f` `0x2A2AC8`: `0x212F` [language, the event's
    /// code]). With two or more, the one said last (`+0x580C`) is struck
    /// out; a draw of the sound object's generator, (r & 0x7FFF) × n /
    /// 0x7FFF + 1 (`divu`), names the t-th left, which it says and keeps
    /// as the last. (The walk runs past the three when r & 0x7FFF is
    /// 0x7FFF, into the stack beyond the table: nothing is said, and the
    /// port keeps 3 as the last.) Any of that returns 1. With no
    /// candidate, back on the mountain (`+0x6254`) with an event named
    /// (`+0x5814` not 0x17): free ride's (17–21, `0x2A3D00`) a banter
    /// (`dj_banter(0)`), the back country's (14–16) `dj_line_20e9` with
    /// it, else `0x20CC` with its code (`0x2A21D8`); returns 1. Else 0.
    pub fn dj_banter_veto(&mut self, now: u32, draw: &mut dyn FnMut() -> u32) -> bool {
        if !std::mem::take(&mut self.dj.result.noted) {
            return false;
        }
        let r = self.dj.result;
        let mut cand = [false; 3];
        if r.eligible {
            cand[0] = r.place == 0;
            cand[1] = r.knockdowns >= 5;
            // `event_kind_is_race`, `_slopestyle`, `_superpipe`.
            let threshold = if matches!(r.event, 0..=7) || matches!(r.event, 11..=13) { 27 } else { 24 };
            cand[2] = r.ubers >= threshold;
        }
        self.dj.result.eligible = false;
        let mut n = cand.iter().filter(|&&c| c).count() as u32;
        if n == 0 {
            if !r.mountain || r.mountain_event == 0x17 {
                return false;
            }
            let e = r.mountain_event;
            if (17..=21).contains(&e) {
                self.dj_banter(false, now, draw);
            } else if (14..=16).contains(&e) {
                // `dj_line_20e9` (`0x2A20F8`) with the event: its peak.
                let peak = event_peak(e as u32);
                self.line(0x20E9, None, speaker::DJ, &[self.language, peak], now);
            } else {
                let code = event_code(e as u32);
                self.line(0x20CC, None, speaker::DJ, &[self.language, code, 3], now);
            }
            return true;
        }
        if n >= 2 && (0..3).contains(&r.last) && cand[r.last as usize] {
            cand[r.last as usize] = false;
            n -= 1;
        }
        let mut t = (draw() & 0x7FFF) * n / 0x7FFF + 1;
        let mut pick = -1i32;
        while t > 0 {
            pick += 1;
            if cand.get(pick as usize).copied().unwrap_or(false) {
                t -= 1;
            } else if pick >= 3 {
                break;
            }
        }
        let code = event_code(r.event as u32);
        match pick {
            0 => {
                // The peak of the event set up now (`newrace_event_record`).
                let (race, peak) = (self.dj.race, event_peak(self.dj.race.event_kind));
                self.line(0x2102, None, speaker::DJ, &[self.language, name_code(race.player, race.player_variant), peak], now);
            }
            1 => self.line(0x212E, None, speaker::DJ, &[self.language, code], now),
            2 => self.line(0x212F, None, speaker::DJ, &[self.language, code], now),
            _ => {}
        }
        self.dj.result.last = pick;
        true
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

    /// `speech_channel_idle`: one request alone sounding under half a
    /// second (its ms truncated); two queued never.
    #[test]
    fn the_channel_is_idle_on_its_last_request() {
        let one = StreamState { queued: true, requests: 1, playing: true, left_ms: 499.9, speaker: None };
        assert!(one.idle());
        assert!(!StreamState { left_ms: 500.0, ..one }.idle());
        assert!(!StreamState { requests: 2, left_ms: 100.0, ..one }.idle());
        assert!(!StreamState { playing: false, left_ms: 0.0, ..one }.idle());
        assert!(StreamState::default().idle());
    }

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
        assert_eq!((event_code_in(17, 15), event_code_in(19, 17), event_code_in(21, 16), event_code_in(20, 16), event_code_in(3, 14)), (0x40, 0x2000, 0x800, 0, 8));
    }

    /// The PA at the finish: `0x20C5` with the name and place codes; the
    /// rider line `0x20C4`; none in another outfit or the rival challenges.
    /// The cue lists' speech: the PA's intro only alone in World Circuit;
    /// the winner's line with 8 for a platinum outside split screen, in
    /// split screen the better placed of the two with its place's code;
    /// the go line held in a replay.
    #[test]
    fn cue_list_speech() {
        let mut s = bare();
        s.dj_race_enter(DjRace::default());
        let r = Speaker { index: 0, character: 7, variant: 0, local: true, focused: true, finished: true, near: true };
        let other = Speaker { index: 1, character: 3, ..r };
        let c = CueSpeech { riders: [r, other], places: [1, 0], setup_mode: 0, event_type: 0, game_mode_4: false, count: 1, category_0: false, blocked: false, medal: 0 };
        s.cue_speech(0, &c, 10);
        s.cue_speech(0, &CueSpeech { count: 2, ..c }, 10);
        s.cue_speech(7, &c, 10);
        s.cue_speech(7, &CueSpeech { setup_mode: 2, ..c }, 10);
        s.cue_speech(3, &CueSpeech { blocked: true, ..c }, 10);
        s.cue_speech(15, &c, 10);
        assert_eq!(said(&mut s), ["0x20c0 [1, 1]", "0x20c7 [1, 80, 8]", "0x20bb [1, 1]"]);
        // The list refuses a repeat: the split screen's winner line waits.
        s.entries = Default::default();
        s.cue_speech(7, &CueSpeech { setup_mode: 2, ..c }, 10);
        assert_eq!(said(&mut s), [format!("0x20c7 [1, {:x}, 1]", name_code(3, 0))]);
    }

    #[test]
    fn pa_finish_lines() {
        let mut s = bare();
        let r = Speaker { index: 0, character: 7, variant: 0, local: true, focused: true, finished: true, near: true };
        s.pa_finish_line(&r, 5, 0, 10);
        s.pa_finish_line(&Speaker { variant: 14, ..r }, 0, 0, 10);
        s.pa_finish_line(&r, 0, 4, 10);
        let idle = StreamState::default();
        assert_eq!(s.pa_rider_line(PaRider::Given { rider: r, place: 2 }, false, 0, &idle, 10), PaTook::Taken);
        assert_eq!(s.pa_rider_line(PaRider::Given { rider: r, place: 2 }, false, 7, &idle, 10), PaTook::Taken);
        assert_eq!(s.pa_rider_line(PaRider::Given { rider: r, place: 2 }, false, 5, &idle, 10), PaTook::PlaceTimer(0));
        assert_eq!(said(&mut s), ["0x20c5 [1, 80, 200]", "0x20c4 [1, 80, 4]"]);
        // Id 77: the focus with its place in the race (7th: code 0), only
        // in a race-like event outside game mode 4, refused while channel
        // 0 speaks when checking.
        let focus = |place, race_like, game_mode_4| PaRider::Focus { rider: r, place, race_like, game_mode_4 };
        let busy = StreamState { queued: true, ..idle };
        let mut s = bare();
        assert_eq!(s.pa_rider_line(focus(1, true, false), true, 0, &busy, 10), PaTook::Refused);
        assert_eq!(s.pa_rider_line(focus(1, false, false), true, 0, &idle, 10), PaTook::Taken);
        assert_eq!(s.pa_rider_line(focus(1, true, true), true, 0, &idle, 10), PaTook::Taken);
        assert_eq!(s.pa_rider_line(focus(6, true, false), true, 5, &idle, 10), PaTook::Taken);
        assert_eq!(said(&mut s), ["0x20c4 [1, 80, 0]"]);
        assert_eq!((pa_place_code(0), pa_place_code(9), pa_place_code(10), pa_place_code(-1)), (1, 0x200, 0, 0));
    }

    /// The zones' DJ lines after the banter: 13 a banter, 14–17 `0x20CC`
    /// with the zone's code, then `0x20E6`; the mountain's short banter.
    #[test]
    fn dj_zone_lines() {
        let mut s = bare();
        s.dj_race_enter(DjRace { event_kind: 19, ..DjRace::default() });
        s.dj_zone(16);
        s.dj_zone(12);
        let mut draw = || 0u32;
        for _ in 0..3 {
            s.dj_next_line(10, &mut draw);
        }
        assert_eq!(said(&mut s), ["0x20cc [1, 400, 3]", "0x20e6 [1]"]);
        s.dj_zone(13);
        s.dj_to_mountain(5, true);
        assert!(s.dj.zone_banter && s.dj.short_banter && s.dj.result.mountain);
        s.dj_next_line(10, &mut draw);
        assert!(!s.dj.zone_banter && s.dj.short_banter);
        s.dj_flags_clear();
        assert!(!s.dj.short_banter);
    }

    /// The front end's lines: a choice's not in World Circuit, Equip
    /// Gear's anywhere; none while channel 0 is busy.
    #[test]
    fn front_end_lines() {
        let idle = StreamState::default();
        let mut s = bare();
        s.fe_rider_line(3, false, 0, &idle, 10);
        assert!(said(&mut s).is_empty());
        s.fe_rider_line(3, false, 1, &idle, 10);
        assert_eq!(said(&mut s), [format!("0x20bc [{}]", speaker_code(3, 0))]);
        let busy = StreamState { queued: true, requests: 1, playing: true, left_ms: 2000.0, speaker: Some(3) };
        s.fe_rider_line(3, true, 0, &busy, 10);
        assert!(said(&mut s).is_empty());
        s.fe_rider_line(3, true, 0, &idle, 10);
        assert_eq!(said(&mut s), [format!("0x20bd [{}]", speaker_code(3, 0))]);
    }

    /// A cinematic's rider line 1 (`rider_line_20d4`): the speaker's code
    /// and the other's name code; none from a speaker far from the views.
    #[test]
    fn a_cinematics_rider_line() {
        let mut s = bare();
        let you = Speaker { index: 0, character: 3, local: true, focused: true, near: true, ..Speaker::default() };
        let other = Speaker { index: 1, character: 8, near: true, ..Speaker::default() };
        s.rider_line_20d4(&Speaker { near: false, ..other }, &you, 10);
        assert!(said(&mut s).is_empty());
        s.rider_line_20d4(&other, &you, 10);
        assert_eq!(said(&mut s), [format!("0x20d4 [{}, {}]", speaker_code(8, 0), name_code(3, 0))]);
    }

    /// The rival line flagged at the session's start is the second rider
    /// about the first; the place line's second argument; the announcer's
    /// boost line for the focus alone.
    #[test]
    fn rival_place_and_boost_lines() {
        let mut s = bare();
        let first = Speaker { index: 0, character: 3, local: true, focused: true, near: true, ..Speaker::default() };
        let second = Speaker { index: 1, character: 8, near: true, ..Speaker::default() };
        s.riders = Some((first, second));
        s.dj.rival_line = true;
        s.dj_next_line(10, &mut || 0);
        assert!(!s.dj.rival_line);
        let line = format!("0x20d3 [{}, {}, 4]", speaker_code(8, 0), name_code(3, 0));
        assert_eq!(said(&mut s), [line]);
        // (A second place line waits on the anti-repeat list.)
        s.rider_place_line(&first, 1, 0, 0, 10);
        assert_eq!(said(&mut s), [format!("0x20b9 [{}, 4]", speaker_code(3, 0))]);
        let mut t = bare();
        t.rider_place_line(&second, 1, 4, 0, 10);
        assert_eq!(said(&mut t), [format!("0x20b9 [{}, 2]", speaker_code(8, 0))]);
        s.boost_line(&second, 1, 10);
        s.boost_line(&first, 2, 10);
        assert_eq!(said(&mut s), ["0x20a7 [2]"]);
        assert!(s.pa_finish_line(&first, 0, 5, 10));
    }

    /// The veto: noted results in heat 3 make candidates, the last said
    /// struck out among two or more, the draw picking; none, and nothing
    /// named on the mountain, lets the banter go on.
    #[test]
    fn dj_result_lines() {
        let finish = DjFinish { heat: 3, next_heat: 3, place: 0, knockdowns: 5, ubers: 10, still_in: true, event_kind: 2, ..DjFinish::default() };
        let mut s = bare();
        s.dj_race_enter(DjRace { player: 7, ..DjRace::default() });
        s.dj_rider_finish(&finish);
        // Two candidates (first place, knockdowns), the draw's 0: the first.
        assert!(s.dj_banter_veto(10, &mut || 0));
        assert_eq!((s.dj.result.last, s.dj.result.noted), (0, false));
        // Noted again: the place struck out as the last, the knockdowns'.
        s.dj_rider_finish(&finish);
        assert!(s.dj_banter_veto(10, &mut || 0));
        assert_eq!(s.dj.result.last, 1);
        assert_eq!(said(&mut s), ["0x2102 [1, 80, 1]", "0x212e [1, 4]"]);
        // More heats to go: summed but not noted; heat 1 clears first.
        s.dj_rider_finish(&DjFinish { heat: 1, next_heat: 3, ubers: 30, ..finish });
        assert!(!s.dj.result.noted && s.dj.result.ubers == 30 && s.dj.result.knockdowns == 5);
        assert!(!s.dj_banter_veto(10, &mut || panic!("no draw")));
        // Out of the race: noted, not eligible, no candidates, nothing named.
        s.dj_rider_finish(&DjFinish { still_in: false, ..finish });
        assert!(!s.dj_banter_veto(10, &mut || panic!("no draw")));
        // Back on the mountain naming a back-country event: `0x20E9`.
        s.dj_to_mountain(15, false);
        s.dj_rider_finish(&DjFinish { still_in: false, ..finish });
        assert!(s.dj_banter_veto(10, &mut || panic!("no draw")));
        assert_eq!(said(&mut s), ["0x20e9 [1, 2]"]);
    }

    /// The options' four languages and their banks (`speech_set_language`);
    /// each bank on the disc loads (`SSX3_EXTRACTED`).
    #[test]
    fn languages() {
        assert_eq!([0, 1, 2, 3, 5].map(language_code), [1, 2, 4, 8, 1]);
        assert_eq!([1, 2, 4, 8, 3].map(language_bank), ["ENGLISH", "FRENCH", "GERMAN", "SPANISH", "ENGLISH"]);
        let Some(root) = std::env::var_os("SSX3_EXTRACTED") else { return };
        for code in [1, 2, 4, 8] {
            let s = Speech::load(&Path::new(&root).join("DATA/AUDIO"), code, 5).expect("speech");
            assert_eq!(s.language, code);
            assert!(s.dats.iter().any(|d| d.to_string_lossy().contains(language_bank(code))));
        }
    }

    /// The disc's bump line for Psymon: the silence, then one of his
    /// collision lines of attribute 0 (`SSX3_EXTRACTED`, the dump's root).
    #[test]
    fn the_discs_bump_line() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED") else { return };
        let mut s = Speech::load(&Path::new(&root).join("DATA/AUDIO"), ENGLISH, 5).expect("speech");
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
