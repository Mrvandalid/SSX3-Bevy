//! The game's music in a race (`docs/code/sound.md`, *Music*): the songs of
//! `MUSIC.INF`, the playlist, which song a race plays and the cues it gets
//! (the race's start, Go, the finish, the WorldPainter's music zones), the
//! intensity that steers its branches, and the big-air dip into the loops;
//! the timers that change the song and wake the DJ, and the requests they
//! leave for the audio frame. The song itself plays through [`crate::path`].
//!
//! The functions run where the game runs theirs: [`Music::frame`] once per
//! audio frame (`audio_tick` `0x285920`, per drawn frame), [`Music::zone`]
//! from the focused rider's tick (phase 10), [`Music::service`] on PATH's
//! clock, [`Music::timer_call`] when one of its timers in the shared table
//! ([`crate::timer`]) runs out on the sound driver's tick (100 a second).

use std::collections::HashMap;

use ssx3_formats::inf::{self, Section};
use ssx3_formats::path_map::Map;

use crate::mix::{Mix, cat};
use crate::path::{self, Engine, Pass};

/// A song (`cSongConfiguration`, `music_load_config` `0x2B25E8`).
#[derive(Debug, Clone, PartialEq)]
pub struct SongConfig {
    /// Its section's name (at most 10 characters in the game's table).
    pub name: String,
    /// PATHDATA, MUSDATA, LOOPDATA (the map, its data, the loop bank).
    pub path_data: String,
    pub mus_data: String,
    pub loop_data: Option<String>,
    /// Pathlevel (%; 100 by default): the main stream's level.
    pub path_level: i32,
    /// DUCKTOLOOPS (1 by default): big air dips the song into the loops.
    pub duck_to_loops: bool,
    /// SEDVALUE (−1 by default): the DJ's name for it.
    pub sed_value: i32,
    /// LOWPASS (0–65535, 65535 by default, `song_config_construct`
    /// `0x2B17C0`) on the stream.
    pub lowpass: i32,
    /// ADDTOFE: one of the playlist's.
    pub add_to_fe: bool,
    /// PREVIEW (−1 by default, `song_config_construct` `0x2B17C0`): the
    /// event `charsel`'s map plays the song's preview on.
    pub preview: i32,
    /// The five CATEGORY flags: race, slopestyle, big air, superpipe,
    /// backcountry.
    pub categories: [bool; 5],
    /// SONGBIG: 1 `music.big`, 2 `music2.big`.
    pub song_big: i32,
    /// TITLE, ARTIST, ALBUM (`+0x934`, `+0x2234`, `+0x3B34` + 100 × i;
    /// `music_song_title`…): the HUD's song box.
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// Every song section of `MUSIC.INF` in order (the `[GLOBAL]` section
/// aside; at most 64): a song's index is its place here.
pub fn load_songs(sections: &[Section]) -> Vec<SongConfig> {
    sections
        .iter()
        .filter(|s| !s.name.eq_ignore_ascii_case("GLOBAL"))
        .take(64)
        .map(|s| {
            let mut categories = [false; 5];
            for c in s.all("CATEGORY").map(inf::atoi) {
                if let Some(f) = usize::try_from(c).ok().and_then(|c| categories.get_mut(c)) {
                    *f = true;
                }
            }
            SongConfig {
                name: s.name.clone(),
                path_data: s.get("PATHDATA").unwrap_or_default().to_string(),
                mus_data: s.get("MUSDATA").unwrap_or_default().to_string(),
                loop_data: s.get("LOOPDATA").filter(|l| !l.is_empty()).map(str::to_string),
                path_level: s.int("Pathlevel").unwrap_or(100),
                duck_to_loops: s.int("DUCKTOLOOPS").unwrap_or(1) == 1,
                sed_value: s.int("SEDVALUE").unwrap_or(-1),
                lowpass: s.int("LOWPASS").unwrap_or(0xFFFF),
                add_to_fe: s.int("ADDTOFE").unwrap_or(0) != 0,
                preview: s.int("PREVIEW").unwrap_or(-1),
                categories,
                song_big: s.int("SONGBIG").unwrap_or(1),
                title: s.get("TITLE").unwrap_or_default().to_string(),
                artist: s.get("ARTIST").unwrap_or_default().to_string(),
                album: s.get("ALBUM").unwrap_or_default().to_string(),
            }
        })
        .collect()
}

/// The playlist (`+0x3F8`, a bit per song) and how many of its songs carry
/// each category (`+0x920`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Playlist {
    pub mask: u64,
    pub category_counts: [u32; 5],
}

impl Playlist {
    /// A `PLAYLIST.INF` section's songs (`playlist_load` `0x289248`): each
    /// `SONG` adds the first song whose name contains it (`playlist_add`
    /// `0x2B3C10`, by `strstr`).
    pub fn load(sections: &[Section], name: &str, songs: &[SongConfig]) -> Self {
        let mut p = Playlist::default();
        if let Some(s) = inf::section(sections, name) {
            for song in s.all("SONG") {
                p.add(song, songs);
            }
        }
        p
    }

    /// `playlist_set_mask` (`0x2B3D98`): the list cleared (`0x2B3BD8`) and
    /// each song of the mask below `limit` (`+0x3EC`) added (`0x2B3D10`:
    /// up to 64, its categories counted).
    pub fn set_mask(&mut self, mask: u64, songs: &[SongConfig], limit: usize) {
        *self = Playlist::default();
        let mut n = 0;
        for i in 0..limit.min(64) {
            if mask >> i & 1 == 0 || n >= 0x40 {
                continue;
            }
            n += 1;
            self.mask |= 1 << i;
            if let Some(s) = songs.get(i) {
                for (c, &on) in s.categories.iter().enumerate() {
                    if on {
                        self.category_counts[c] += 1;
                    }
                }
            }
        }
    }

    fn add(&mut self, name: &str, songs: &[SongConfig]) {
        if self.mask.count_ones() >= 64 {
            return;
        }
        if let Some(i) = songs.iter().position(|s| s.name.contains(name)) {
            self.mask |= 1 << i;
            for (c, &on) in songs[i].categories.iter().enumerate() {
                if on {
                    self.category_counts[c] += 1;
                }
            }
        }
    }
}

/// The game's set-up as the music reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    /// The radio mode (`+0x608C`, from the profile; 0 by default).
    pub radio_mode: u32,
    /// The race set-up's mode (`[0x535611]`: 0 World Circuit, 1 Quick
    /// Play, 2 two players).
    pub setup_mode: u8,
    /// The game mode (`[0x535610]`).
    pub game_mode: u8,
    /// The event's kind (`newrace_event_record`'s first word): 0–4 race.
    pub event_kind: u32,
    /// The event type (`[0x535612]`, the rules screens' list): 6–11 are
    /// what `game_mode_is_6_11` (`0x2A3FF0`) asks for.
    pub event_type: u8,
    /// The DJ switch (`+0x62B8`, `options_set_dj`; on in the options'
    /// defaults and radio mode 0's profile).
    pub dj: bool,
}

impl Default for Setup {
    /// A race as the port runs it: Quick Play (the scripts' mode bytes 0,
    /// 1, 0), radio mode 0, a race event, the DJ on.
    fn default() -> Self {
        Setup { radio_mode: 0, setup_mode: 1, game_mode: 0, event_kind: 0, event_type: 0, dj: true }
    }
}

impl Setup {
    /// `music_event_category`: race 0, slopestyle 1, big air 2, superpipe
    /// 3, else 4.
    fn category(&self) -> usize {
        match self.event_kind {
            0..=4 => 0,
            5..=7 => 1,
            8..=10 => 2,
            11..=13 => 3,
            _ => 4,
        }
    }

    /// `music_mode_allows_cues` (`0x28D688`): radio modes 0, 1 and 3.
    pub fn allows_cues(&self) -> bool {
        matches!(self.radio_mode, 0 | 1 | 3)
    }
}

/// What the music plays through beyond PATH's streams: the song's main
/// voice.
pub trait Output: path::Platform {
    /// A song started (`song_create`): its streams' files from now on.
    fn start_song(&mut self, song: usize);
    /// The song ended (`music_stop` `0x2B37E8`).
    fn stop_song(&mut self);
    /// The main stream's voice volume (0–127, `0x3B79C0`), set each frame.
    fn set_main_volume(&mut self, volume: u8);
    /// The main stream's voice faded to 0 over `secs` (`song_fade_out`).
    fn fade_main(&mut self, secs: f32);
    /// Everything paused or resumed (`music_pause`, `0x2B1D40`).
    fn set_paused(&mut self, on: bool);
}

/// The focused rider as the big-air code reads it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Focus {
    /// In the air (physics mode 1).
    pub air: bool,
    /// The landing predictor's status (`+0xAC`: 1 found, 3 none).
    pub predictor: u8,
    /// Its time (`+0x98`: the landing's), the time now (`+0xA0`) and the
    /// time of the highest point (`+0x9C`), from the takeoff.
    pub landing: f32,
    pub now: f32,
    pub apex: f32,
}

/// A playing song (`song_create` `0x2B1978`, a `SongInstance`).
#[derive(Debug, Clone)]
struct Song {
    index: usize,
    engine: Option<Engine>,
    /// `+0x40` the level byte (127; the big air dips it).
    level: u8,
    /// `+0x54` the tick sets the volume (the ambient songs' doesn't).
    tick_volume: bool,
    /// `+0x48` fading out.
    fading: bool,
    /// `+0x30` a cue that came before the streams opened.
    early: i32,
    /// `+0x4C` the loops' bank is in (set once the song has one).
    loops: bool,
    /// `+0x58` its tag (−1 for a playlist song).
    tag: i32,
    /// The mix category its scalar is (1, or 8 for an ambient song).
    category: usize,
}

/// The intensity ramp's lengths (frames) by the focused rider's average
/// stat level (`sound_rider_level_class` `0x289940`: below 4, below 8,
/// else).
pub const INTENSITY_FRAMES: [i32; 3] = [800, 1000, 1200];

/// `sound_rider_level_class` (`0x289940`): the class of a rider's average
/// stat level (`stats_average_level` of its character): 0 below 4, 1 below
/// 8, else 2.
pub fn level_class(average_level: usize) -> usize {
    match average_level {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Big air: the predicted air time above which the song dips into the
/// loops (`0x49E494`), the dip's slope (`0x49E498` × 0.5) and 1/127
/// (`0x49E49C`).
pub const LOOPS_AIR: f32 = 3.999_498_6;
const DIP: f32 = 0.842_519_7;
const BY_127: f32 = 0.007_874_016;

/// What a music timer calls when it runs out (its callback record, each a
/// plain function on the sound object).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerCall {
    /// `music_change_timer` (`0x28DDB0`, record `0x4A2FE0`).
    Change,
    /// `dj_timer_fired` (`0x28E270`, record `0x4A2FE8`): the speech's
    /// (`crate::speech::Speech::dj_timer`), handed over in
    /// [`Music::dj_timers`].
    Dj,
    /// `music_change_retry` (`0x28DD90`, record `0x4A2FF0`).
    Retry,
    /// `0x2A4790` (record `0x4A3088`): the transport zone's mark
    /// (`+0x5818`) cleared ([`Music::transport_zone`]).
    TransportZone,
}

/// The voice manager's timers, which the music's calls share with every
/// other sound's ([`crate::timer`]).
pub use crate::timer::{Timer, Timers};

/// What the music's timer calls read of the music, as the game's thread
/// last left it (they run on the library's thread, `sound_timers_tick` in
/// the library's tick list, in the service's passes): whether there is a
/// music object, whether its song's main stream still plays (a song and
/// `song_path_status` not −1) and whether the DJ is speaking
/// (`speech_is_riders(10)`). The game's thread alone changes these.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimerView {
    pub present: bool,
    pub song_live: bool,
    pub dj_speaking: bool,
}

/// What a music timer's call left the music, which its thread takes up
/// at its next tick ([`Music::timer_post`]): the request of a kind, a
/// DJ timer's kind and value, the retry's song change gone through (the
/// slot of the DJ timer it started, whose value is the new song's
/// SEDVALUE), the transport zone's mark cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerPost {
    Request(i32),
    Dj(i32, i32),
    Retry { dj_slot: Option<usize> },
    TransportZone,
}

/// A music timer due in one of the library's passes (`Timers::pass`), as
/// the library's thread makes it: whether the timer ends, and what it
/// leaves the music. `music_change_timer` ends (posting its request) with
/// no song, its stream stopped or when forced, else looks again;
/// `dj_timer_fired` and the transport zone's call end; the retry
/// (`music_change_retry` → `music_change_song(1)`) waits while the DJ
/// speaks and otherwise starts the change's timers there and then (in 2 s
/// the forced request of kind 1, in 1.5 s the DJ's kind 3), the rest of
/// the change (the fade, cue 18, the pick, the DJ timer's SEDVALUE) left to
/// the music's thread. Without a music object every call ends.
pub fn timer_call(call: TimerCall, t: &Timer, view: TimerView, timers: &mut Timers) -> (bool, Option<TimerPost>) {
    if !view.present {
        return (true, None);
    }
    match call {
        TimerCall::Change => {
            if view.song_live && t.b != 1 {
                return (false, None);
            }
            (true, Some(TimerPost::Request(t.a)))
        }
        TimerCall::Dj => (true, Some(TimerPost::Dj(t.a, t.b))),
        TimerCall::Retry => {
            if view.dj_speaking {
                return (false, None);
            }
            timers.start(2000, crate::timer::Call::Music(TimerCall::Change), 1, 1);
            let dj_slot = timers.start_at(1500, crate::timer::Call::Music(TimerCall::Dj), 3, 0);
            (true, Some(TimerPost::Retry { dj_slot }))
        }
        TimerCall::TransportZone => (true, Some(TimerPost::TransportZone)),
    }
}
use crate::timer::Call;

/// `+0x6284`'s marker for "no event named" (`music_set_next_event` stores
/// an event kind; the sound object's constructor `0x284990` and the
/// requests store 0x17).
const NO_EVENT: i32 = 0x17;

/// The music's state on the sound object.
#[derive(Debug, Clone)]
pub struct Music {
    pub songs: Vec<SongConfig>,
    maps: HashMap<usize, Map>,
    pub playlist: Playlist,
    /// `+0x518` (the player's `+0x400`): the full list, `[SSX Mix]`, which
    /// radio mode 0 takes back.
    full: u64,
    pub setup: Setup,
    /// `+0x3EC` the ADDTOFE count, `+0x3F0` the current index.
    add_to_fe: usize,
    pub current: usize,
    /// `+0x62A4` the last race's song.
    last_race_song: usize,
    song: Option<Song>,
    /// `+0x418` cues allowed (set by a song's start), `+0x41C` the last.
    cues_on: bool,
    /// `+0x6294`: the replay's music started (`music_replay_start`): the
    /// race music allowed while a replay plays; `+0x6298`: a replay began
    /// over a song taking cues, which its end cues.
    pub replay_music: bool,
    /// `sound_game_blocked` (`0x288808`): a replay plays back (the
    /// GameModule's replay in states 1–9), set by the caller each tick.
    /// The race music doesn't start then (unless [`Music::replay_music`])
    /// and the air's dip is off.
    pub blocked: bool,
    /// `+0x6098`: the character's own playlist, as
    /// `music_set_custom_playlist` and the radio modes last gave it.
    custom: u64,
    pub replay_cue: bool,
    last_cue: i32,
    /// `+0x627C` (set by the world's load): Go cues 0, else 0x25.
    go_cue_zero: bool,
    /// A Big Challenge's music: `+0x5FD0` its end's kind (the challenge
    /// record's `+0x22`), `+0x5FD4` its cue sent, `+0x5FD8` begun (its
    /// screen's Yes); either flag holds the sections off
    /// ([`Music::section_enter`]).
    challenge_kind: i32,
    challenge_on: bool,
    challenge_begun: bool,
    /// `+0x6288`, `+0x628C` the intensity ramp and its frame count; the
    /// focused rider's level class.
    ramp_on: bool,
    ramp: i32,
    pub level_class: usize,
    intensity: Option<u8>,
    /// `+0x6270` armed, `+0x6264`/`+0x6268` the last region, `+0x629C`
    /// the last zone cue; `+0x623C` the section, `+0x6240` its exit,
    /// `+0x62A0` its owner.
    armed: bool,
    region: (i32, i32),
    zone_cue: i32,
    section: i32,
    section_exit: i32,
    owner: i32,
    /// Big air: `DAT_004a2fb4` this frame, `DAT_004a2fb8` the last; `+0x6244`
    /// the air time latched, `+0x6248` the elapsed, `+0x624C` the dip's
    /// end; `+0x60A0` the loops' scalar.
    air: bool,
    air_last: bool,
    air_time: f32,
    air_elapsed: f32,
    air_end: f32,
    loop_scalar: f32,
    /// The wind (`+0x5830` its scalar, `+0x5834` started).
    pub wind: f32,
    pub wind_on: bool,
    /// `+0x5FB4` paused (`audio_pause`; its `voices_pause_all` holds the
    /// shared timers, [`Timers::held`]).
    paused: bool,
    /// `+0x6274`/`+0x6278` a request pending and its kind
    /// (`music_request_tick`); `+0x6284` the event a request names
    /// ([`NO_EVENT`] none).
    request: Option<i32>,
    next_event: i32,
    /// `+0x5790`: 1 from the constructor (`dj_banter` sets 1 when it finds
    /// 0, `gamestate_start_side_begin` 0 for a World Circuit back-country
    /// event); a music zone's DJ timer is kind 0 while it is 0, else 1.
    /// The DJ's state, kept by the speech (`crate::speech::Dj::banter_mark`)
    /// and copied here by the platform as the speech last left it.
    pub dj_banter_mark: i32,
    /// Channel 0's segment is the DJ's (`speech_is_riders(10)`
    /// `0x2A0DE8`), as the platform last saw the speech.
    pub dj_speaking: bool,
    /// The DJ timers that ran out, (kind, value) (`+0x1C`, `+0x20`), for
    /// the speech's `dj_timer_fired` (`0x28E270`).
    pub dj_timers: Vec<(i32, i32)>,
    /// `+0x579C` + 4 × event: the events never started (the backend's
    /// `player_event_new`, `0x145D38`, taken at `audio_race_enter` outside
    /// split screen), set by the platform as the race enters.
    pub first_visit: [bool; 23],
    /// `+0x5818`: a transport zone ridden into within the last 30 s
    /// ([`Music::transport_zone`]).
    pub transport_mark: bool,
    /// The DJ's welcome asked of the speech by the transport's departure
    /// (`dj_line_20e5(0, 1)`, `speech_resolve_now`, `+0x6258` and
    /// `+0x5754` set), for the platform to pass on.
    pub dj_welcome: bool,
    /// The speech's stream stopped (`speech_stop`) by the transport's
    /// departure into `pktrans`, for the platform to pass on.
    pub dj_stop_stream: bool,
    /// `+0x6258`: set with the transport's welcome, cleared by the
    /// departure and `music_request_new_song`; the speech's first banter
    /// waits on it ([`crate::speech::Dj::hold`]), the platform copying it.
    pub dj_hold: bool,
    /// The DJ's flags a music zone raised (13, 14–17: `music_zone`'s
    /// `+0x5750`, `+0x5758`/`+0x5740` with `+0x575C`), for the platform to
    /// pass on ([`crate::speech::Speech::dj_zone`]).
    pub dj_zones: Vec<i32>,
    /// Back to the mountain (`music_game_event(20)`): the event it named
    /// (`+0x6284` into `+0x5814`) and whether the welcome came with it
    /// (`+0x5754`), for [`crate::speech::Speech::dj_to_mountain`].
    pub dj_mountain: Option<(i32, bool)>,
    /// The speech's `+0x6254` (back on the mountain) and `+0x578C` (World
    /// Circuit's back-country intro), as the platform last saw them, for
    /// `music_game_event(19, 1)` ([`Music::event_end`]).
    pub dj_mountain_mark: bool,
    pub dj_bc_intro: bool,
    /// `music_game_event(19, 1)`'s welcome in free ride (`dj_line_20e5(0,
    /// 1)`, `speech_resolve_now`, `+0x574C` set), for the platform to pass
    /// on.
    pub dj_end_welcome: bool,
    /// `music_request_new_song`'s DJ marks cleared (`+0x577C`, `+0x578C`),
    /// for the platform to pass on.
    pub dj_marks_cleared: bool,
    /// The songs started (`music_play_named`, `0x28F1A0`, which then sends
    /// the HUD its message 5 while the music category is audible), by
    /// index, for the platform to pass on.
    pub started: Vec<usize>,
    /// What the frame's code asked for, for the log.
    pub log: Vec<String>,
    /// The front end's last music screen (`fe_music_screen`'s `+0x6290`).
    pub fe_screen: i32,
}

impl Music {
    /// The music from `MUSIC.INF`, `PLAYLIST.INF`'s `[SSX Mix]` and the
    /// songs' maps (by song index).
    pub fn new(music_inf: &[Section], playlist_inf: &[Section], maps: HashMap<usize, Map>, setup: Setup) -> Self {
        let songs = load_songs(music_inf);
        let playlist = Playlist::load(playlist_inf, "SSX Mix", &songs);
        let add_to_fe = songs.iter().filter(|s| s.add_to_fe).count();
        Music {
            full: playlist.mask,
            songs,
            maps,
            playlist,
            setup,
            add_to_fe,
            current: 0,
            last_race_song: usize::MAX,
            song: None,
            cues_on: false,
            replay_music: false,
            blocked: false,
            custom: 0,
            replay_cue: false,
            last_cue: -1,
            go_cue_zero: true,
            challenge_kind: 0,
            challenge_on: false,
            challenge_begun: false,
            ramp_on: false,
            ramp: 0,
            level_class: 0,
            intensity: None,
            armed: true,
            region: (-1, -1),
            zone_cue: -1,
            section: 0,
            section_exit: 0,
            owner: -1,
            air: false,
            air_last: false,
            air_time: 0.0,
            air_elapsed: 0.0,
            air_end: 0.0,
            loop_scalar: 0.0,
            wind: 0.0,
            wind_on: false,
            paused: false,
            request: None,
            next_event: NO_EVENT,
            dj_banter_mark: 1,
            dj_speaking: false,
            dj_timers: Vec::new(),
            first_visit: [false; 23],
            transport_mark: false,
            dj_welcome: false,
            dj_stop_stream: false,
            dj_hold: false,
            dj_zones: Vec::new(),
            dj_mountain: None,
            dj_mountain_mark: false,
            dj_bc_intro: false,
            dj_end_welcome: false,
            dj_marks_cleared: false,
            started: Vec::new(),
            log: Vec::new(),
            fe_screen: 10,
        }
    }

    /// The song playing (its index), if any.
    pub fn song(&self) -> Option<usize> {
        self.song.as_ref().map(|s| s.index)
    }

    /// `music_current_sedvalue` (`0x2B4630`): the SEDVALUE (the DJ's name
    /// for it) of the playlist's current song (`+0x3F0`), which is the one
    /// playing once it has started, and the next one once
    /// `music_change_song` has picked it.
    pub fn sed_value(&self) -> i32 {
        self.songs.get(self.current).map_or(-1, |s| s.sed_value)
    }

    /// The intensity sent last (0–127).
    pub fn intensity(&self) -> Option<u8> {
        self.intensity
    }

    /// `playlist_next` (`0x2B3FE0`): the next song in the playlist,
    /// wrapping; by category, the next that also carries it, when the
    /// playlist has any.
    fn playlist_next(&mut self, by_category: bool, c: usize) {
        let n = self.songs.len();
        if n == 0 || self.playlist.mask == 0 {
            return;
        }
        let in_list = |i: usize| self.playlist.mask >> i & 1 != 0;
        let by_category = by_category && self.playlist.category_counts[c] != 0;
        loop {
            self.current = if self.current + 1 >= n { 0 } else { self.current + 1 };
            if in_list(self.current) && (!by_category || self.songs[self.current].categories[c]) {
                return;
            }
        }
    }

    /// `music_pick_race_song` (`0x28D1B0`): a random start among the
    /// ADDTOFE songs, then 1 to 11 steps by the event's category; landing
    /// on the last race's song costs one more step, then one ignoring the
    /// category. `draw` is the sound object's generator (`0x2ADC88`:
    /// `rand_clock`).
    pub fn pick_race_song(&mut self, draw: &mut dyn FnMut() -> u32) {
        let last = self.last_race_song;
        self.current = ((draw() & 0x7FFF) as usize * self.add_to_fe) / 0x7FFF;
        let steps = ((draw() & 0x7FFF) * 10) / 0x7FFF + 1;
        let c = self.setup.category();
        for _ in 0..steps {
            self.playlist_next(true, c);
        }
        if last == self.current {
            self.playlist_next(true, c);
            if last == self.current {
                self.playlist_next(false, 0);
            }
        }
    }

    /// `music_start_race` (`0x28CCC0`); in radio modes 0, 1 and 3: the
    /// section and its owner cleared; an event past kind 16, unless `keep`
    /// or `flag` is set or the event type is 6–11, gets its peak's hub song
    /// ([`Music::hub_song`]); any other the playlist's current song at the
    /// music category's scalar, remembered as the last race's, then the cue
    /// (0x24 when `flag` and the event is past kind 16) and the intensity
    /// ramp from 0.
    pub fn start_race(&mut self, cue: i32, keep: bool, flag: bool, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.start_race_peak(cue, keep, flag, -1, draw, out);
    }

    /// `music_start_race` with its peak argument: −1 (every caller but
    /// `music_peak_check` and `music_zone_ambience`) the event's.
    fn start_race_peak(&mut self, cue: i32, keep: bool, flag: bool, peak: i32, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        // Nothing while a replay plays, unless its music was started.
        if self.blocked && !self.replay_music {
            return;
        }
        // Radio mode 2: the peak's ambience (`Peak1Amb`–`Peak3Amb`, mix 8,
        // tag 0x65–0x67, no volume by the tick, intensity 127).
        if self.setup.radio_mode == 2 {
            let peak = if peak == -1 { crate::speech::event_peak(self.setup.event_kind) } else { peak as u32 };
            self.start_ambient(peak, draw, out);
            return;
        }
        self.owner = -1;
        self.section = 0;
        self.section_exit = 0;
        let past_16 = self.setup.event_kind > 16;
        if past_16 && !keep && !flag && !self.game_mode_6_11() {
            self.hub_song(crate::speech::event_peak(self.setup.event_kind), draw, out);
            return;
        }
        let index = self.current;
        self.play(index, draw, out);
        self.last_race_song = self.current;
        let cue = if flag && past_16 { 0x24 } else { cue };
        self.cue(cue);
        self.ramp = 0;
    }

    /// `music_start_race`'s radio mode 2 with a peak (−1 there takes the
    /// event's): that peak's ambience.
    fn start_ambient(&mut self, peak: u32, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        let (name, tag) = match peak {
            1 => ("Peak1Amb", 0x65),
            2 => ("Peak2Amb", 0x66),
            _ => ("Peak3Amb", 0x67),
        };
        self.play_named(name, draw, out);
        if let Some(s) = self.song.as_mut() {
            s.tag = tag;
            s.category = cat::AMBIENT;
            s.tick_volume = false;
        }
        self.set_intensity(127);
    }

    /// `music_zone_ambience` (`0x289720`, radio mode 2, for the focused
    /// rider): the Ambience layer's value under it: −1 and 33 nothing; 31
    /// Peak 1's ambience (`music_start_race` with peak 1) unless tag 0x65
    /// plays, 32 Peak 2's unless 0x66; any other a cue to the song
    /// (`music_cue`, the player's `+0x24`).
    pub fn zone_ambience(&mut self, value: i32, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        let tag = self.song.as_ref().map_or(-1, |s| s.tag);
        match value {
            -1 | 33 => {}
            31 if tag != 0x65 => self.start_ambient(1, draw, out),
            32 if tag != 0x66 => self.start_ambient(2, draw, out),
            31 | 32 => {}
            n => self.cue(n),
        }
    }

    /// A peak's hub song (`Peak1`, `Peak2`, `Peak3` by the peak 1, 2 or
    /// else), as `music_start_race` and `music_request_tick` start it: at
    /// the music category's scalar, tagged with its number, cue 12,
    /// intensity 127.
    fn hub_song(&mut self, peak: u32, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        let (name, tag) = match peak {
            1 => ("Peak1", 1),
            2 => ("Peak2", 2),
            _ => ("Peak3", 3),
        };
        self.play_named(name, draw, out);
        if let Some(s) = self.song.as_mut() {
            s.tag = tag;
        }
        self.cue(12);
        self.set_intensity(127);
    }

    /// `music_play_named` with a name (`music_start_song_frame`
    /// `0x2B3560`): the song of that name, searched from the last, becomes
    /// the current one and plays. (The game's search ends at −1 for a name
    /// it lacks; every name the game asks for is in `MUSIC.INF`.)
    fn play_named(&mut self, name: &str, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        if let Some(i) = self.songs.iter().rposition(|s| s.name == name) {
            self.current = i;
            self.play(i, draw, out);
        }
    }

    /// [`Self::play_named`] with the last argument 1 (`music_play_named`'s
    /// `t0`, `song_create`'s ninth): the map read at once
    /// (`music_read_map` `0x2B4748` reads it without waiting,
    /// `music_map_ready` `0x2B47C8` says yes) and `song_tick` run inside
    /// `song_create` (`0x2B1978`), so the streams are open before the
    /// caller's cue and pause: they reach the song, not its early slot.
    /// `audio_fe_enter`'s `charsel`, `music_start_side`'s and the
    /// departure's `pktrans` start so (`0x285E84`, `0x28CABC`, `0x28EB58`).
    fn play_named_now(&mut self, name: &str, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.play_named(name, draw, out);
        self.open_song();
    }

    /// `music_start_song_frame` (`0x2B3560`): the old song stopped, the new
    /// one created; its streams open on the next tick.
    fn play(&mut self, index: usize, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.stop(out);
        let Some(cfg) = self.songs.get(index) else { return };
        self.log.push(format!("song {} ({})", cfg.name, cfg.path_data));
        self.song = Some(Song { index, engine: None, level: 127, tick_volume: true, fading: false, early: -1, loops: false, tag: -1, category: cat::MUSIC });
        // `song_loop_bank_load` (`0x2B4100`): a song with LOOPDATA picks
        // one (`song_pick_loop` `0x2B21E8`: the sound object's draw `divu`
        // the LOOPDATA count). Every song has at most one, so the pick is 0,
        // but the draw is taken.
        if cfg.loop_data.is_some() {
            draw();
        }
        self.cues_on = true;
        self.last_cue = -1;
        out.start_song(index);
        self.started.push(index);
    }

    /// `audio_fe_enter` (`0x285CD8`)'s music: `charsel` played
    /// (`music_play_named(…, "charsel", 0xC, cat 1's scalar, 1)`), its tag
    /// 0x12D (`music_set_tag`), the last screen 10 (`+0x6290`).
    pub fn fe_enter(&mut self, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.play_named_now("charsel", draw, out);
        if let Some(s) = self.song.as_mut() {
            s.tag = 0x12D;
        }
        self.fe_screen = 10;
    }

    /// `fe_music_screen` (`0x28EE68`), from a front-end state's setup: a
    /// screen other than the last sends its cue (`music_cue`, the listener's
    /// `+0x24`): 0 the title's, 0 while no cue has been sent (`+0x534`, the
    /// player's last cue, −1) and 9 after; 2 and 9 cue 2; 1 and 3–8 their
    /// own number; another none.
    pub fn fe_screen(&mut self, screen: i32) {
        if screen == self.fe_screen {
            return;
        }
        self.fe_screen = screen;
        let cue = match screen {
            0 if self.last_cue == -1 => 0,
            0 => 9,
            2 | 9 => 2,
            1..=8 => screen,
            _ => return,
        };
        self.cue(cue);
    }

    /// `music_preview` (`0x2B46A0`, the radio's Square in the front end):
    /// a song with a PREVIEW sends it as an event (`music_event`, the
    /// listener's `+0x1C`).
    pub fn preview(&mut self, song: usize) {
        if let Some(p) = self.songs.get(song).map(|s| s.preview).filter(|&p| p >= 0) {
            self.event(p);
        }
    }

    /// `audio_fe_leave` (`0x285F28`)'s music: with the radio off (mode 2,
    /// `+0x608C` or the mode kept at the enter, `+0x6090`) the song stopped
    /// (`music_stop`), else faded out over 1 s (`music_fade_out`).
    pub fn fe_leave(&mut self, radio_off: bool, out: &mut dyn Output) {
        if radio_off {
            self.stop(out);
        } else {
            self.fade_out(1.0, out);
        }
    }

    /// One audio frame in the front end (`audio_tick` with no GameModule,
    /// audio state 1): the song's tick (in `audio_tick_systems`), then the
    /// mix's fades and ramps.
    pub fn fe_frame(&mut self, mix: &mut Mix, out: &mut dyn Output) {
        self.song_tick(mix, out);
        mix.tick();
    }

    /// `audio_race_leave` (`0x2867A8`)'s music: the song stopped (every
    /// timer is cleared too, `0x2ADAC8`: the caller's [`Timers::clear`]);
    /// the requests go at the next enter.
    pub fn race_leave(&mut self, out: &mut dyn Output) {
        self.stop(out);
        self.dj_timers.clear();
    }

    /// `music_stop` (`0x2B37E8`). (Its three timer cancels name the
    /// player's own timers, `0x2B4468`, `0x2B4268` and `0x2B44E8`, which
    /// nothing starts: `0x2B4198` and `0x2B4200` have no callers.)
    pub fn stop(&mut self, out: &mut dyn Output) {
        if self.song.take().is_some() {
            out.stop_song();
        }
    }

    /// `music_replay_start` (`0x28EF28`, `game_start_replay`'s, not quiet
    /// and not the results' loop): with no song taking cues (`+0x530`) or
    /// the finish camera's `chartune` (tag 0xC9) playing, in a radio mode
    /// that takes cues a forced request of kind 3 in 10 ms (the race music
    /// with cue 0x24; over `chartune` the song it remembered, `+0x62AC`,
    /// which the port's finish never plays), and the replay's music on
    /// (`+0x6294`); else the song playing goes on (`+0x6298`).
    pub fn replay_start(&mut self, timers: &mut Timers) {
        self.replay_music = false;
        self.replay_cue = false;
        if !self.cues_on || self.song.as_ref().is_some_and(|s| s.tag == 0xC9) {
            if self.setup.allows_cues() {
                Self::timer_sound(timers, 10, TimerCall::Change, 3, 1);
            }
            self.replay_music = true;
        } else {
            self.replay_cue = true;
        }
    }

    /// The replay's music stopped (`0x28EFE8`, from `replay_stop`): its own
    /// song stopped (`music_stop`), or the one it played over cued 0x24
    /// (the listener's `+0x24`, `music_cue`).
    pub fn replay_stop(&mut self, out: &mut dyn Output) {
        if self.replay_music {
            self.stop(out);
        } else if self.replay_cue {
            self.cue(0x24);
        }
        self.replay_cue = false;
        self.replay_music = false;
    }

    /// `music_cue` → `music_cue_once` (`0x2B38E8`): sent when cues are on
    /// and it isn't the last one sent.
    pub fn cue(&mut self, n: i32) {
        if self.cues_on && n != self.last_cue {
            self.event(n);
            self.last_cue = n;
        }
    }

    /// `music_event` (`0x28F050`): the event to the song (`music_send_event`
    /// `0x2B38B0` → `song_event` `0x2B1DF0`: held until the streams open);
    /// for a playlist song 10, 11 or 18 (its ending) also turn the cues
    /// off, after event 8 if the last frame was in big air.
    pub fn event(&mut self, n: i32) {
        if self.cues_on
            && let Some(s) = self.song.as_mut()
        {
            self.log.push(format!("event {n}"));
            match s.engine.as_mut() {
                Some(e) => {
                    let _ = e.post(n);
                }
                None if s.early == -1 => s.early = n,
                None => {}
            }
        }
        if self.song.as_ref().is_some_and(|s| s.tag == -1) && matches!(n, 10 | 11 | 18) {
            if self.air_last {
                self.event(8);
            }
            self.cues_on = false;
        }
    }

    /// `audio_race_enter` (`0x286510`)'s music: a race song picked and
    /// started with cue 0 (0x24 outside World Circuit); the zone state
    /// reset (`+0x6264`, `+0x6268` −1, armed); the requests cleared
    /// (`+0x6274`); the intensity ramp's mode cleared (`+0x6288`).
    pub fn race_enter(&mut self, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.pick_race_song(draw);
        let cue = if self.setup.setup_mode == 0 { 0 } else { 0x24 };
        self.start_race(cue, false, false, draw, out);
        self.request = None;
        self.region = (-1, -1);
        self.armed = true;
        self.ramp_on = false;
        self.zone_cue = -1;
    }

    /// `music_session_start` (`0x286FD0`, the challenge's screen before the
    /// run chosen)'s music: in the challenge kinds (`[0x535610]` 5 and 6)
    /// with no song taking cues (`+0x530`, the player's `+0x418`) a race
    /// song picked and started (`music_start_race(0, 0, −1, 0)`), else cue
    /// 0 to the one playing (the listener's `+0x24`, `music_cue`). Whether
    /// it acted (the kinds), which the DJ's part after it reads.
    pub fn session_start(&mut self, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) -> bool {
        if !(5..=6).contains(&self.setup.game_mode) {
            return false;
        }
        if self.cues_on {
            self.cue(0);
        } else {
            self.pick_race_song(draw);
            self.start_race(0, false, false, draw, out);
        }
        true
    }

    /// `sound_countdown` (`0x29C148`)'s music: at count 3 a hub or the
    /// finish camera's song fades out over 2 s; at count 1, with no song
    /// taking cues or one of those, a race song starts paused. Only when
    /// Go's cue would be 0 (`+0x627C`).
    pub fn countdown(&mut self, count: i32, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        let tag = self.song.as_ref().map_or(-1, |s| s.tag);
        let special = tag == 0xC9 || (1..=3).contains(&tag);
        if count == 3 && special && self.go_cue_zero {
            self.fade_out(2.0, out);
        }
        if count == 1 && (!self.cues_on || special) && self.go_cue_zero {
            self.pick_race_song(draw);
            self.start_race(0, false, false, draw, out);
            self.set_paused(true, out);
        }
    }

    /// `sound_go` (`0x29C4D8`)'s music: resumed, the zone cue forgotten
    /// (`music_cue_reset` `0x28DC30`: −1), then cue 0, or the first time (`+0x627C`
    /// clear) cue 0x25.
    pub fn go(&mut self, out: &mut dyn Output) {
        self.set_paused(false, out);
        self.zone_cue = -1;
        if self.go_cue_zero {
            self.cue(0);
        } else {
            self.go_cue_zero = true;
            self.cue(0x25);
        }
    }

    /// `music_set_custom_playlist` (`0x28BFF8`, the radio's Back): a new
    /// list kept (`+0x6098`) and, in radio modes 1 and 3, made the
    /// playlist; then in those modes, in a race, over a song taking cues
    /// that isn't a hub's (tags 1–3), when the current song is out of the
    /// list or tagged 0x12D, a race song picked and started.
    pub fn set_custom_playlist(&mut self, custom: u64, in_race: bool, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        let modes = matches!(self.setup.radio_mode, 1 | 3);
        if self.custom != custom {
            self.custom = custom;
            if !modes {
                return;
            }
            self.playlist.set_mask(custom, &self.songs, self.add_to_fe);
        } else if !modes {
            return;
        }
        let tag = self.song.as_ref().map_or(-1, |s| s.tag);
        if !in_race || !self.cues_on || (1..=3).contains(&tag) {
            return;
        }
        if self.playlist.mask >> self.current & 1 != 0 && tag != 0x12D {
            return;
        }
        self.pick_race_song(draw);
        self.start_race(0, false, false, draw, out);
    }

    /// The radio's Square on an owned song in a race (`fe_radio_answer`
    /// `0x197808`): the playlist's current song (the sound object's
    /// `+0x508`) made `song`, and `music_start_race(…, 0, 0, −1, 1)`.
    pub fn play_chosen(&mut self, song: usize, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.current = song;
        self.start_race(0, false, true, draw, out);
    }

    /// `audio_rider_finish` (`0x286BC8`) for the focused rider: cue 10
    /// (0x24 in game modes 2 and 3 with heats to go, which also clears
    /// `+0x627C`), when the radio mode allows cues.
    pub fn rider_finish(&mut self, heats_to_go: bool) {
        if !self.setup.allows_cues() {
            return;
        }
        if (2..=3).contains(&self.setup.game_mode) && heats_to_go {
            self.cue(0x24);
            self.go_cue_zero = false;
        } else {
            self.cue(10);
        }
    }

    /// `music_intensity_restart` (`0x28EE30`): from every race music start,
    /// a crash of the focused rider (`crowd_crash_reaction`) and its reset
    /// to the course (`0x299F48`).
    pub fn intensity_restart(&mut self) {
        self.ramp = 0;
    }

    /// `music_fade_out` (`0x2B3A70`) → `song_fade_out` (`0x2B2140`).
    pub fn fade_out(&mut self, secs: f32, out: &mut dyn Output) {
        if let Some(s) = self.song.as_mut() {
            s.fading = true;
            out.fade_main(secs);
        }
    }

    /// `music_pause` / `music_resume` (`0x2B3798`, `0x2B37C0`).
    pub fn set_paused(&mut self, on: bool, out: &mut dyn Output) {
        if let Some(e) = self.song.as_mut().and_then(|s| s.engine.as_mut()) {
            e.set_paused(on);
        }
        out.set_paused(on);
    }

    /// The audio's own pause (`+0x5FB4`, `audio_pause`): the intensity
    /// holds (the timers' hold, `voices_pause_all` `0x29CB50` setting the
    /// timer object's `+0x94`, is [`Timers::held`]).
    pub fn set_audio_paused(&mut self, on: bool) {
        self.paused = on;
    }

    /// One audio frame in a race (`audio_tick` `0x285920`, audio state 6):
    /// the song's tick (in `audio_tick_systems`), the mix's ramps
    /// (`mix_option_ramp_tick`), then the big air, the intensity and the
    /// requests. `draw` is the sound object's generator.
    pub fn frame(&mut self, focus: &Focus, mix: &mut Mix, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.song_tick(mix, out);
        mix.tick();
        self.air_tick(focus, mix, out);
        if !self.paused {
            self.intensity_tick(out);
        }
        self.request_tick(draw, out);
    }

    /// `music_request_tick` (`0x28DE28`), with a request pending: kind 0
    /// the hub song of the named event's peak (`+0x6284`; with none named,
    /// the current event's), kind 2 for a named event of kind 14–16 a new
    /// race song with cue 0x24 (`keep` set), for another its peak's hub
    /// song (nothing with none named); each then leaves none named. Kind 3
    /// the race music with cue 0x24, kind 4 with cue 0 in any radio mode,
    /// the rest with cue 0. All but kind 4 only in a radio mode that takes
    /// cues. The request is gone either way.
    fn request_tick(&mut self, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        let Some(kind) = self.request else { return };
        self.log.push(format!("request {kind}"));
        let cues = self.setup.allows_cues();
        match kind {
            0 if cues => {
                let event = std::mem::replace(&mut self.next_event, NO_EVENT);
                let kind = if event == NO_EVENT { self.setup.event_kind } else { event as u32 };
                self.hub_song(crate::speech::event_peak(kind), draw, out);
            }
            2 if cues && self.next_event != NO_EVENT => {
                let event = std::mem::replace(&mut self.next_event, NO_EVENT);
                if (14..=16).contains(&event) {
                    self.pick_race_song(draw);
                    self.start_race(0x24, true, false, draw, out);
                } else {
                    self.hub_song(crate::speech::event_peak(event as u32), draw, out);
                }
            }
            4 => self.start_race(0, false, false, draw, out),
            0 | 2 => {}
            3 if cues => self.start_race(0x24, false, false, draw, out),
            _ if cues => self.start_race(0, false, false, draw, out),
            _ => {}
        }
        self.request = None;
    }

    /// `music_set_next_event` (`0x28F280`, the transport map's Yes): the
    /// event named (`+0x6284`); when it is the event the race setup holds
    /// (`current`), a new song asked for ([`Self::request_new_song`]).
    pub fn set_next_event(&mut self, event: i32, current: i32, timers: &mut Timers, draw: &mut dyn FnMut() -> u32) {
        self.next_event = event;
        if event == current {
            self.request_new_song(timers, draw);
        }
    }

    /// `music_request_new_song` (`0x28ECB8`): the DJ's marks cleared
    /// (`+0x6258`; the speech's `+0x577C` and `+0x578C` through
    /// [`Music::dj_marks_cleared`]), the zone
    /// cue forgotten (`music_cue_reset`), a race song picked and, in 10 ms,
    /// a forced request of kind 2.
    fn request_new_song(&mut self, timers: &mut Timers, draw: &mut dyn FnMut() -> u32) {
        self.dj_hold = false;
        self.dj_marks_cleared = true;
        self.zone_cue = -1;
        self.pick_race_song(draw);
        Self::timer_sound(timers, 10, TimerCall::Change, 2, 1);
    }

    /// `music_game_event(20, 1)` (`0x28E5E8`, from `nis_queue_transport`
    /// `0x27A588`): back to the mountain. The zone cue forgotten, the
    /// music's timers (change, DJ, retry) cancelled. In a radio mode
    /// without cues: `music_peak_check` for the event named, then cue 30.
    /// Otherwise, outside game mode 4 in a race or slope style (by the
    /// event or game modes 0, 5 and 1, 6: `0x2A3DA0`, `0x2A3E10`) with two
    /// riders or more, a song picked and a forced request of kind 3 in 10
    /// ms instead; else, with an event named, a song picked and a forced
    /// request of kind 2 in 10 ms (which plays it, or the named event's
    /// peak's hub song, [`Self::request_tick`]). Go's cue from now on 0
    /// (`+0x627C`). With cues, an event of the back country's (14–16)
    /// never started (`+0x579C`, [`Music::first_visit`]) instead takes
    /// `pktrans` ([`Self::transport_song`]), with no welcome; otherwise,
    /// with the event named not NewRace's (`0x2A4440`) and not the DJ
    /// speaking after a transport zone (`0x2A4760`), the DJ's welcome
    /// ([`Music::dj_welcome`]). The riders' loops it stops (the zone loop,
    /// rider 0's tumble loops, the trick loop) are the platform's.
    pub fn to_mountain(&mut self, riders: usize, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.dj_hold = false;
        self.dj_mountain = Some((self.next_event, false));
        (self.dj_mountain_mark, self.dj_bc_intro) = (true, false);
        self.zone_cue = -1;
        timers.cancel(|c| matches!(c, Call::Music(TimerCall::Change | TimerCall::Dj | TimerCall::Retry)));
        if !self.setup.allows_cues() {
            self.peak_check(self.next_event, draw, out);
            self.cue(0x1E);
        } else {
            let mut named = true;
            let race_like = matches!(self.setup.event_kind, 0..=4) || matches!(self.setup.game_mode, 0 | 5);
            let slope_like = matches!(self.setup.event_kind, 5..=7) || matches!(self.setup.game_mode, 1 | 6);
            if self.setup.game_mode != 4 && (race_like || slope_like) && riders >= 2 {
                named = false;
                self.pick_race_song(draw);
                Self::timer_sound(timers, 10, TimerCall::Change, 3, 1);
            }
            let event = self.next_event;
            if event != NO_EVENT && (14..=16).contains(&event) && self.first_visit.get(event as usize) == Some(&true) {
                if !self.transport_mark || !self.dj_speaking {
                    self.dj_stop_stream = true;
                }
                self.transport_song(event, draw, out);
            } else {
                if named && event != NO_EVENT {
                    self.pick_race_song(draw);
                    Self::timer_sound(timers, 10, TimerCall::Change, 2, 1);
                }
                // `0x2A4440`: the event named (`+0x5814`) set and not the
                // race setup's (its event record's id, the setup's event
                // here); `0x2A4760`: the transport mark and the DJ speaking.
                let current = self.setup.event_kind as i32;
                if event != NO_EVENT && event != current && !(self.transport_mark && self.dj_speaking) {
                    self.dj_welcome = true;
                    self.dj_hold = true;
                    self.dj_mountain = Some((event, true));
                }
            }
        }
        self.go_cue_zero = true;
    }

    /// `music_game_event` (`0x28E5E8(sound, kind, flag)`): 19 with the flag
    /// while Go's cue is 0 (`+0x627C`) an event's end
    /// ([`Self::event_end`], from `music_mountain_event_end` as a
    /// cinematic stops); 20 with the flag back to the mountain
    /// ([`Self::to_mountain`]), without it nothing; 21–25, in the radio
    /// modes with cues, a race song picked, the song faded out over 1 s
    /// and in 3 s a forced request of kind 3; any other the cue of that
    /// number (the listener's `+0x24`). The cue lists' music events
    /// (`cues_keys` `0x280610`) come with no flag.
    pub fn game_event(&mut self, kind: i32, flag: bool, riders: usize, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.log.push(format!("game event {kind} ({flag})"));
        match kind {
            19 if flag && self.go_cue_zero => self.event_end(timers, draw, out),
            20 if flag => self.to_mountain(riders, timers, draw, out),
            20 => {}
            21..=25 => {
                if self.setup.allows_cues() {
                    self.pick_race_song(draw);
                    self.fade_out(1.0, out);
                    Self::timer_sound(timers, 3000, TimerCall::Change, 3, 1);
                }
            }
            _ => self.cue(kind),
        }
    }

    /// `cue_speech(0)`'s music (`0x2A1700`, a cue list's audio command 0,
    /// after the PA's intro): with no song taking cues (`+0x530`), a race
    /// song picked and a forced request of kind 3 in 10 ms.
    pub fn cue_speech_song(&mut self, timers: &mut Timers, draw: &mut dyn FnMut() -> u32) {
        if !self.cues_on {
            self.pick_race_song(draw);
            Self::timer_sound(timers, 10, TimerCall::Change, 3, 1);
        }
    }

    /// `music_mountain_event_end` (`0x28E5B0`, from `nis_stop` `0x27BCB8`
    /// as a cinematic stops): with the mark `+0x6254` set (the speech's,
    /// [`Self::dj_mountain_mark`]), `music_game_event(19, 1)`; the mark is
    /// then cleared (by the platform). Whether it acted.
    pub fn mountain_event_end(&mut self, riders: usize, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) -> bool {
        if !self.dj_mountain_mark {
            return false;
        }
        self.game_event(19, true, riders, timers, draw, out);
        self.dj_mountain_mark = false;
        true
    }

    /// `music_game_event(19, 1)` (`0x28E5E8`–`0x28E8E0`), on NewRace's
    /// event. Outside the back country (14–16) and without the
    /// back-country intro's mark (`+0x578C`): in free ride (17–21) with
    /// `+0x6258` clear the DJ's welcome (`dj_line_20e5(0, 1)`, resolved at
    /// once) and a banter flagged (`+0x574C`). In the back country without
    /// the mark: in the radio modes with cues outside game modes 5 and 6,
    /// the DJ's timer at once, kind 5 with `+0x6258` set else 4, with the
    /// current song's SEDVALUE, then cue 0. With the mark (either place),
    /// in the radio modes with cues: the song faded out over 2 s with the
    /// DJ off (`+0x62B8`); on peak 1, when the zone cue changes to 11
    /// (`music_cue_changed`), a forced request of kind 0 in 3 s and the
    /// DJ's timer of kind 0 in 2.5 s; on the other peaks the zone cue
    /// forgotten, a race song picked, a forced request of kind 1 in 2 s
    /// and the DJ's timer of kind 7 in 1.5 s. `+0x6258` cleared on every
    /// way out.
    fn event_end(&mut self, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        let event = self.setup.event_kind;
        if !self.dj_bc_intro {
            if !(14..=16).contains(&event) {
                if (17..=21).contains(&event) && !self.dj_hold {
                    self.dj_end_welcome = true;
                }
            } else if self.setup.allows_cues() && !(5..=6).contains(&self.setup.game_mode) {
                let kind = if self.dj_hold { 5 } else { 4 };
                Self::timer_sound(timers, 0, TimerCall::Dj, kind, self.sed_value());
                self.cue(0);
            }
            self.dj_hold = false;
            return;
        }
        if self.setup.allows_cues() {
            if !self.setup.dj {
                self.fade_out(2.0, out);
            }
            if crate::speech::event_peak(event) == 1 {
                if self.zone_cue_changed(11) {
                    Self::timer_sound(timers, 3000, TimerCall::Change, 0, 1);
                    Self::timer_sound(timers, 2500, TimerCall::Dj, 0, 0);
                }
            } else {
                self.zone_cue = -1;
                self.pick_race_song(draw);
                Self::timer_sound(timers, 2000, TimerCall::Change, 1, 1);
                Self::timer_sound(timers, 1500, TimerCall::Dj, 7, 0);
            }
        }
        self.dj_hold = false;
    }

    /// The back country's first visit at the transport's departure
    /// (`music_game_event(20, 1)`, `0x28EB38`–`0x28EBD8`): `pktrans`
    /// (`0x4A2FC0`) played at the music's scalar, its streams open at once
    /// ([`Self::play_named_now`]; the 0xC beside the name is `song_create`'s
    /// `+0x34`, which only `song_destruct` reads, not a cue), tagged 0x191
    /// (`music_set_tag`), cue 2 on peak 2 else 3 (by `event`'s peak),
    /// intensity 127, paused (`music_pause`).
    fn transport_song(&mut self, event: i32, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.play_named_now("pktrans", draw, out);
        if let Some(s) = self.song.as_mut() {
            s.tag = 0x191;
        }
        self.cue(if crate::speech::event_peak(event as u32) == 2 { 2 } else { 3 });
        self.set_intensity(127);
        self.set_paused(true, out);
    }

    /// `music_start_side` (`0x28CA70`, World Circuit's start sequence's
    /// first phase for event 14 the first time): `pktrans` (`0x4A2FC0`)
    /// played at the music's scalar, its streams open at once (as the
    /// departure's, [`Self::transport_song`]), tagged 0x191
    /// (`music_set_tag`), cue 1 (`pktrans`'s map has events 1–3 only),
    /// intensity 127. (The sequence pauses it after, `music_pause`, and
    /// state 10's enter resumes it, `music_resume`.)
    pub fn start_side(&mut self, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.play_named_now("pktrans", draw, out);
        if let Some(s) = self.song.as_mut() {
            s.tag = 0x191;
        }
        self.cue(1);
        self.set_intensity(127);
    }

    /// `speech_stop_for_pktrans` (`0x2A4890`, state 10's enter after its
    /// `music_resume`): the speech's stream stopped (`speech_stop`) when the
    /// song's tag (`music_get_tag`) is `pktrans`'s, 0x191.
    pub fn stop_for_pktrans(&mut self) {
        if self.song.as_ref().is_some_and(|s| s.tag == 0x191) {
            self.dj_stop_stream = true;
        }
    }

    /// `0x2A4710` (native 68's mode 3, a person in a transport zone):
    /// `+0x5818` set and a 30 s timer (record `0x4A3088`) whose call
    /// (`0x2A4790`) clears it.
    pub fn transport_zone(&mut self, timers: &mut Timers) {
        self.transport_mark = true;
        Self::timer_sound(timers, 30_000, TimerCall::TransportZone, 0, 0);
    }

    /// `music_peak_check` (`0x28D2C8`): with an event named, the race
    /// music started for `event`'s peak (`music_start_race(0, 0, peak, 0)`)
    /// unless the song's tag is that peak's ambience (0x65–0x67). Only the
    /// ambience reads the peak passed; the rest of the start reads the
    /// race's own event, as the game's reads NewRace's.
    fn peak_check(&mut self, event: i32, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        if self.next_event == NO_EVENT {
            return;
        }
        let peak = crate::speech::event_peak(event as u32);
        let tag = match peak {
            1 => 0x65,
            2 => 0x66,
            _ => 0x67,
        };
        if self.song.as_ref().map_or(-1, |s| s.tag) != tag {
            self.start_race_peak(0, false, false, peak as i32, draw, out);
        }
    }

    /// `song_tick` (`0x2B1F08`) and `0x2B4348`: once the data is in (the
    /// tick after the start), the streams open (the main one, lookahead
    /// 500 ms; with a loop bank the loops', 10 ms) and an early cue is
    /// sent; then each frame the main voice's volume: the level byte × 0.01
    /// × Pathlevel × the category's scalar × the music trim (1), unless
    /// fading or an ambient song.
    /// `song_tick`'s first part once the map is in: PATH's main stream
    /// (and the loop stream with LOOPDATA) opened, the early cue sent.
    fn open_song(&mut self) {
        let Some(s) = self.song.as_mut() else { return };
        if s.engine.is_some() {
            return;
        }
        let cfg = &self.songs[s.index];
        let Some(map) = self.maps.get(&s.index) else { return };
        let mut e = Engine::new(map.clone());
        e.open(0, 500);
        if cfg.loop_data.is_some() {
            e.open(1, 10);
        }
        if let Some(v) = self.intensity {
            e.set_control(0, v);
        }
        if s.early != -1 {
            let _ = e.post(s.early);
            s.early = -1;
        }
        s.engine = Some(e);
    }

    fn song_tick(&mut self, mix: &Mix, out: &mut dyn Output) {
        let Some(s) = self.song.as_ref() else { return };
        if s.engine.is_none() {
            if !self.maps.contains_key(&s.index) {
                return;
            }
            self.open_song();
        } else if !s.fading && s.tick_volume {
            let cfg = &self.songs[s.index];
            let v = f32::from(s.level) * 0.01 * cfg.path_level as f32 * mix.scalar(s.category) * crate::mix::RACE_TRIMS[cat::MUSIC];
            out.set_main_volume(v.clamp(0.0, 127.0) as u8);
        }
        if let Some(s) = self.song.as_mut()
            && self.songs[s.index].loop_data.is_some()
        {
            s.loops = true;
        }
    }

    /// `music_set_intensity` (`0x2B3950` → `song_set_intensity`): PATH's
    /// control value on the main stream.
    fn set_intensity(&mut self, v: u8) {
        self.intensity = Some(v);
        if let Some(e) = self.song.as_mut().and_then(|s| s.engine.as_mut()) {
            e.set_control(0, v);
        }
    }

    /// `music_intensity_tick` (`0x28ED28`): a hub song 127; otherwise
    /// count / N × 127 (count before this frame's step), the count climbing
    /// to N = 800, 1000 or 1200 frames by the focused rider's level class.
    fn intensity_tick(&mut self, _out: &mut dyn Output) {
        let tag = self.song.as_ref().map_or(-1, |s| s.tag);
        if (1..=3).contains(&tag) {
            self.set_intensity(127);
            return;
        }
        if !self.ramp_on {
            self.ramp_on = true;
            self.ramp = 0;
        }
        let n = INTENSITY_FRAMES[self.level_class.min(2)];
        let f = (self.ramp as f32 / n as f32).clamp(0.0, 1.0);
        self.ramp = (self.ramp + 1).min(n);
        self.set_intensity((f * 127.0) as u8);
    }

    /// `music_air_tick` (`0x28C5F0`): with more than 2 s of predicted air
    /// the wind rises as the song dips; past [`LOOPS_AIR`], when the song
    /// allows it, its level falls toward f = clamp((1 − T × 0.4213) × 127,
    /// 20, 127) and the loops come in (event 7 on the first frame) as the
    /// time passes toward the dip's end; back on the snow the wind stops,
    /// event 8 takes the loops out, and the level returns to 127.
    fn air_tick(&mut self, focus: &Focus, mix: &Mix, out: &mut dyn Output) {
        let answered = matches!(focus.predictor, 1 | 3);
        let t = if focus.air && answered {
            if self.air {
                self.air_time
            } else {
                self.air_elapsed = 0.0;
                self.air_time = focus.landing;
                focus.landing
            }
        } else if focus.air && self.air {
            self.air_time
        } else {
            0.0
        };
        self.loop_scalar = mix.scalar(cat::MUSIC);
        self.air_last = self.air;
        self.air = false;
        let s = self.song.as_ref();
        let dips = LOOPS_AIR < t
            && s.is_none_or(|s| self.songs[s.index].duck_to_loops)
            && !matches!(self.setup.event_kind, 8..=10)
            && self.setup.game_mode != 2
            && !matches!(self.setup.event_kind, 11..=13)
            && self.section == 0;
        // A replay playing back counts as on the snow.
        if self.blocked || t <= 2.0 {
            if self.air_last {
                self.wind_on = false;
                self.log.push("wind stop".into());
                if self.song.as_ref().is_some_and(|s| s.loops) {
                    if self.setup.allows_cues() {
                        self.event(8);
                    }
                    if let Some(s) = self.song.as_mut() {
                        s.loops = false;
                    }
                }
            }
            self.set_level(127);
            self.set_loop_master((self.loop_scalar * 100.0) as i32, out);
            return;
        }
        self.air = true;
        let elapsed = self.air_elapsed.max(focus.now);
        self.air_elapsed = elapsed;
        let end = if !self.air_last {
            self.air_end = elapsed + ((focus.apex - focus.now) * 0.5).max(0.5);
            self.air_end
        } else {
            self.air_end
        };
        let f = ((1.0 - t * DIP * 0.5) * 127.0).clamp(20.0, 127.0);
        if elapsed < end {
            let g = (127.0 - elapsed / end * 107.0).min(127.0);
            if dips {
                let g = g.max(20.0) as i32 as i8 as i32;
                self.loop_scalar = (127 - (g - 20)) as f32 * mix.scalar(cat::MUSIC) * BY_127;
                self.set_loop_master((self.loop_scalar * 100.0) as i32, out);
            }
            let h = (127.0 - (127.0 - f) * (elapsed / end)).min(127.0).max(f) as i32 as i8 as i32;
            self.wind = (127 - h) as f32 * BY_127;
            if dips {
                self.set_level(h as u8);
            }
        } else {
            self.wind = (127.0 - f) * BY_127;
            if dips {
                self.set_level(f as i32 as u8);
                self.loop_scalar = mix.scalar(cat::MUSIC);
                self.set_loop_master((self.loop_scalar * 100.0) as i32, out);
            }
        }
        self.wind *= mix.scalar(cat::EFFECTS);
        if !self.air_last {
            self.wind_on = true;
            self.log.push(format!("wind start, air {t:.2} s"));
            if dips && self.song.as_ref().is_some_and(|s| s.loops) && self.setup.allows_cues() {
                self.event(7);
            }
        }
    }

    /// `music_set_air_byte` (`0x2B39C0`): the song's level byte.
    fn set_level(&mut self, v: u8) {
        if let Some(s) = self.song.as_mut() {
            s.level = v;
        }
    }

    /// `music_set_volume` (`0x2B3A38` → `song_set_volume`): PATH's master
    /// on the loop stream (0–100).
    fn set_loop_master(&mut self, v: i32, out: &mut dyn Output) {
        if let Some(e) = self.song.as_mut().and_then(|s| s.engine.as_mut())
            && e.is_open(1)
        {
            e.set_master(1, v as i8 as u8, out);
        }
    }

    /// PATH's service at `now` ms.
    pub fn service(&mut self, now: u32, pass: Pass, out: &mut dyn Output) {
        if let Some(e) = self.song.as_mut().and_then(|s| s.engine.as_mut()) {
            e.service(now, pass, out);
        }
    }

    /// The node the main stream last queued, −1 with none or the stream
    /// closed (`song_path_status` `0x2B2278`: `path_status`'s node, `+0x36`).
    pub fn node(&self) -> i32 {
        self.song.as_ref().and_then(|s| s.engine.as_ref()).map_or(-1, |e| e.node(0))
    }

    /// `music_zone` (`0x28D6B0`), from the focused rider's tick with the
    /// WorldPainter's music record under it (kind A, value B; −1, −1 off
    /// the map), when the radio mode allows cues. A = 0: B is a cue (0
    /// starts the race music if none takes cues; 11 the song's ending and,
    /// 2 s later, the hub song (in event types 6–11 a song change), 18 in
    /// game mode 4 a song change; 13–17 set the DJ's flags, 42 an event in
    /// a new region); A = 1 / 2 a section's entry and exit; A = −1
    /// releases a section. `draw` is the sound object's generator.
    pub fn zone(&mut self, a: i32, b: i32, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        if !self.setup.allows_cues() {
            return;
        }
        let new_region = self.region != (a, b);
        let mut remember = true;
        match a {
            -1 => {
                if (1..=2).contains(&self.region.0) {
                    remember = self.section_release();
                }
                self.armed = true;
            }
            1 => self.section_enter(b),
            2 => self.section_exit(b),
            0 => match b {
                0 if !self.cues_on => self.start_race(0, false, false, draw, out),
                11 if !self.game_mode_6_11() => {
                    // The ending, and in 2 s a request for the hub song
                    // (kind 0), at once with the DJ on, else once the song
                    // has stopped; in a new region the DJ's welcome 1.5 s
                    // on.
                    if self.armed && self.zone_cue_changed(11) {
                        self.cue(11);
                        Self::timer_sound(timers, 2000, TimerCall::Change, 0, i32::from(self.setup.dj));
                        if new_region {
                            let kind = if self.dj_banter_mark == 0 { 0 } else { 1 };
                            Self::timer_sound(timers, 1500, TimerCall::Dj, kind, 0);
                        }
                        self.armed = false;
                    }
                }
                11 | 18 => {
                    let ok = b == 11 || (self.setup.game_mode == 4 && !self.game_mode_6_11());
                    if ok && self.armed && self.zone_cue_changed(b) {
                        if new_region {
                            self.change_song(false, timers, draw, out);
                        }
                        self.armed = false;
                    }
                }
                13 => {
                    if self.zone_cue_changed(13) {
                        if new_region && !self.game_mode_6_11() {
                            self.dj_zones.push(13);
                        }
                        self.cue(13);
                    }
                }
                14..=17 => {
                    if self.zone_cue_changed(b) && new_region && !self.game_mode_6_11() {
                        self.dj_zones.push(b);
                    }
                }
                42 => {
                    if new_region {
                        self.event(42);
                    }
                }
                _ => self.cue(b),
            },
            _ => {}
        }
        if remember {
            self.region = (a, b);
        }
    }

    /// `game_mode_is_6_11` (`0x2A3FF0`): the event type `[0x535612]`.
    fn game_mode_6_11(&self) -> bool {
        (6..=11).contains(&self.setup.event_type)
    }

    /// `timer_sound` (`0x2AD9C8`) with one of the music's calls: a timer
    /// due in `delay` ms in the shared table's first free slot (none when
    /// all are taken).
    fn timer_sound(timers: &mut Timers, delay: i32, call: TimerCall, a: i32, b: i32) {
        timers.start(delay, Call::Music(call), a, b);
    }

    /// A music timer due in one of the driver's passes (`Timers::pass`,
    /// `sound_timers_tick` `0x2AB610`): its call made; true ends the
    /// timer, false runs it again after its delay. Its calls may start
    /// timers in the table.
    pub fn timer_call(&mut self, call: TimerCall, t: &Timer, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) -> bool {
        match call {
            TimerCall::Change => self.change_timer(t),
            TimerCall::Dj => {
                self.log.push(format!("DJ timer {} ({})", t.a, t.b));
                self.dj_timers.push((t.a, t.b));
                true
            }
            TimerCall::Retry => self.change_song(true, timers, draw, out),
            TimerCall::TransportZone => {
                self.transport_mark = false;
                true
            }
        }
    }

    /// What a music timer's call made on the library's thread
    /// ([`timer_call`]) left the music, taken up at its thread's next tick:
    /// the request, the DJ's timer handed to the speech, the transport
    /// zone's mark; the retry's song change (`music_change_song` past its
    /// DJ test: the fade with the DJ off, cue 18, the next race song, and
    /// its SEDVALUE into the DJ timer the call started).
    pub fn timer_post(&mut self, post: TimerPost, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        match post {
            TimerPost::Request(kind) => self.request = Some(kind),
            TimerPost::Dj(a, b) => {
                self.log.push(format!("DJ timer {a} ({b})"));
                self.dj_timers.push((a, b));
            }
            TimerPost::TransportZone => self.transport_mark = false,
            TimerPost::Retry { dj_slot } => {
                self.log.push("change song".into());
                if !self.setup.dj {
                    self.fade_out(2.0, out);
                }
                self.cue(18);
                self.pick_race_song(draw);
                let sed = self.sed_value();
                if let Some(slot) = dj_slot {
                    timers.set_b(slot, Call::Music(TimerCall::Dj), sed);
                }
            }
        }
    }

    /// The view the library's thread takes of the music for its timer
    /// calls ([`timer_call`]).
    pub fn timer_view(&self) -> TimerView {
        TimerView { present: true, song_live: self.song.is_some() && self.node() != -1, dj_speaking: self.dj_speaking }
    }

    /// `music_change_timer` (`0x28DDB0`): with no song, or the song's main
    /// stream stopped (`song_path_status` `0x2B2278`: its node, −1 once
    /// PATH has queued the stop or with the stream closed), or when forced
    /// (`+0x20` = 1), the request of kind `+0x1C` is posted and the timer
    /// ends; otherwise it looks again after its delay.
    fn change_timer(&mut self, t: &Timer) -> bool {
        if self.song.is_some() && self.node() != -1 && t.b != 1 {
            return false;
        }
        self.request = Some(t.a);
        true
    }

    /// `music_change_song` (`0x28DC40`): unless the DJ is speaking (then,
    /// unless this is the retry, a retry in 100 ms, `music_change_retry`,
    /// which calls this again until it goes through): with the DJ off the
    /// song fades out over 2 s; cue 18 (the ending); the next race song
    /// picked; in 2 s a request for the race music (kind 1, forced); in
    /// 1.5 s the DJ's timer of kind 3 with the new song's SEDVALUE (the
    /// welcome and the song's announcement). Whether it went through.
    pub fn change_song(&mut self, retry: bool, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) -> bool {
        if self.dj_speaking {
            if !retry {
                Self::timer_sound(timers, 100, TimerCall::Retry, 0, 0);
            }
            return false;
        }
        self.log.push("change song".into());
        if !self.setup.dj {
            self.fade_out(2.0, out);
        }
        self.cue(18);
        self.pick_race_song(draw);
        Self::timer_sound(timers, 2000, TimerCall::Change, 1, 1);
        let sed = self.sed_value();
        Self::timer_sound(timers, 1500, TimerCall::Dj, 3, sed);
        true
    }

    /// `music_next_song` (`0x28F808`, the session overlay's Yes): in the
    /// radio modes with cues, the three music timers cancelled; then, when
    /// a hub song (tag 1–3), the transport's (`pktrans`, tag 0x191) or no
    /// song taking cues plays: the zone cue 18 noted, the song stopped, a
    /// race song picked and started (cue 0), and in 3 s the DJ's timer of
    /// kind 4 with its SEDVALUE. Whether it changed the song (then the
    /// sound object's `+0x5828` is set, for the resume).
    pub fn next_song(&mut self, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) -> bool {
        if !self.setup.allows_cues() {
            return false;
        }
        timers.cancel(|c| matches!(c, Call::Music(TimerCall::Change | TimerCall::Dj | TimerCall::Retry)));
        let tag = self.song.as_ref().map_or(-1, |s| s.tag);
        if !((1..=3).contains(&tag) || tag == 0x191 || !self.cues_on) {
            return false;
        }
        self.log.push("next song".into());
        self.zone_cue_changed(0x12);
        self.stop(out);
        self.pick_race_song(draw);
        self.start_race(0, false, false, draw, out);
        let sed = self.sed_value();
        Self::timer_sound(timers, 3000, TimerCall::Dj, 4, sed);
        true
    }

    /// `music_set_radio_mode` (`0x28BCA0`, the audio options' choice):
    /// nothing when it is the mode already. 0 the full list again and the
    /// DJ by the options (`options_set_dj`); in a race, over an ambient
    /// song (tags 0x65–0x67) taking cues, a race song picked and started.
    /// 1 and 3 the character's own list (`custom`, `+0x6098`) and the DJ by
    /// the options; with a list, in a race, over a song taking cues that
    /// isn't a hub's (tags 1–3), when the current song left the list or is
    /// tagged 0x12D, a race song picked and started. 2 the DJ off; in a
    /// race, unless an ambient song plays, `music_start_race` (the peak's
    /// ambience) and `+0x5FD0`, `+0x5FD4` cleared. (The DJ's level itself
    /// is the mix's, [`crate::mix::Mix::apply_options`] with the mode.)
    pub fn set_radio_mode(&mut self, mode: u32, custom: u64, dj: bool, in_race: bool, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        if self.setup.radio_mode == mode {
            return;
        }
        self.setup.radio_mode = mode;
        let tag = self.song.as_ref().map_or(-1, |s| s.tag);
        let ambient = (0x65..=0x67).contains(&tag);
        match mode {
            0 => {
                let full = self.full;
                self.playlist.set_mask(full, &self.songs, self.add_to_fe);
                self.setup.dj = dj;
                if in_race && self.cues_on && ambient {
                    self.pick_race_song(draw);
                    self.start_race(0, false, false, draw, out);
                }
            }
            1 | 3 => {
                self.custom = custom;
                self.playlist.set_mask(custom, &self.songs, self.add_to_fe);
                self.setup.dj = dj;
                if custom == 0 || !in_race || !self.cues_on || (1..=3).contains(&tag) {
                    return;
                }
                if self.playlist.mask >> self.current & 1 != 0 && tag != 0x12D {
                    return;
                }
                self.pick_race_song(draw);
                self.start_race(0, false, false, draw, out);
            }
            2 => {
                self.setup.dj = false;
                if in_race && !ambient {
                    self.start_race(0, false, false, draw, out);
                    self.challenge_kind = 0;
                    self.challenge_on = false;
                }
            }
            _ => {}
        }
    }

    /// `music_challenge_begin` (`0x29D3F8`, a Big Challenge's start or
    /// retry chosen on its screens): `+0x5FD8` set.
    pub fn challenge_begin(&mut self) {
        self.challenge_begun = true;
    }

    /// `music_challenge_end` (`0x29D408`, the mission started or restarted:
    /// `challenge_end`, `wscript_mission_query`'s kind 3), with the
    /// challenge's kind (`big_challenge_music` `0x154810`: the record's
    /// `+0x22`). `+0x5FD8` cleared; the tumble and trick loops stopped (the
    /// platform's, after); with the song's loop flag (`+0x4C`) event 8 when
    /// cues are allowed and the flag cleared. Unless radio mode 2: on a hub
    /// song (tags 1–3) the three music timers cancelled, the zone cue 0x12
    /// (`music_cue_changed`) and a race song picked and started
    /// (`music_start_race(0, 0, −1, 0)`); otherwise the kind kept
    /// (`+0x5FD0`) and, once the song's loop bank is handed over
    /// (`song_loop_bank_tick`, which sets the flag again), its cue (0x21 for
    /// 1, 0x22 for 2, 0x26 for 3, −1 else) with `+0x5FD4` set; the flag
    /// cleared.
    pub fn challenge_end(&mut self, kind: i32, timers: &mut Timers, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        self.challenge_begun = false;
        if self.song.as_ref().is_some_and(|s| s.loops) {
            if self.setup.allows_cues() {
                self.event(8);
            }
            if let Some(s) = self.song.as_mut() {
                s.loops = false;
            }
        }
        if self.setup.radio_mode == 2 {
            return;
        }
        let tag = self.song.as_ref().map_or(-1, |s| s.tag);
        if (1..=3).contains(&tag) {
            timers.cancel(|c| matches!(c, Call::Music(TimerCall::Change | TimerCall::Dj | TimerCall::Retry)));
            self.zone_cue_changed(0x12);
            self.pick_race_song(draw);
            self.start_race(0, false, false, draw, out);
            return;
        }
        self.challenge_kind = kind;
        let cue = match kind {
            1 => 0x21,
            2 => 0x22,
            3 => 0x26,
            _ => -1,
        };
        // `song_loop_bank_tick`: the flag set for a song, and whether its
        // loop bank is handed to PATH (the loops' stream open).
        let handed = match self.song.as_mut() {
            Some(s) => {
                s.loops = true;
                s.engine.is_some() && self.songs[s.index].loop_data.is_some()
            }
            None => false,
        };
        if handed {
            self.cue(cue);
            self.challenge_on = true;
        }
        if let Some(s) = self.song.as_mut() {
            s.loops = false;
        }
    }

    /// `music_challenge_fail` (`0x29D8D8(n)`: 0 a mission failed by its
    /// script, 1 from `challenge_end`'s stop or abort): with the challenge's
    /// cue sent (`+0x5FD4`), for 0 `fe_sound(14)`, the tumble and trick
    /// loops stopped, cue 0x27, and `+0x5FD4`, `+0x5FD0` cleared. Whether
    /// it acted (the platform plays the sound and stops the loops).
    pub fn challenge_fail(&mut self) -> bool {
        if !self.challenge_on {
            return false;
        }
        self.cue(0x27);
        self.challenge_on = false;
        self.challenge_kind = 0;
        true
    }

    /// `sound_mission_success` (`0x29D608`)'s music: with the challenge's
    /// cue sent, cue 0x27 and `+0x5FD0`, `+0x5FD4` cleared. (Its sound,
    /// MAIN 109, and the announcer's `arcade_level_line(1)` are the
    /// platform's.)
    pub fn mission_success(&mut self) {
        if self.challenge_on {
            self.cue(0x27);
            self.challenge_kind = 0;
            self.challenge_on = false;
        }
    }

    /// `music_cue_changed` (`0x28DC18`).
    fn zone_cue_changed(&mut self, n: i32) -> bool {
        let old = self.zone_cue;
        self.zone_cue = n;
        old != n
    }

    /// `music_section_enter` (`0x28D358`) for the focused rider (player
    /// 0): a new section ends the old (its cue + 1) and starts with its
    /// cue; one owner at a time.
    fn section_enter(&mut self, n: i32) {
        if self.challenge_on || self.challenge_begun || self.section == n {
            return;
        }
        if self.owner == -1 {
            self.owner = 0;
        } else if self.owner != 0 {
            return;
        }
        if self.section != 0 {
            let end = self.section + 1;
            self.cue(end);
        }
        self.section = n;
        self.section_exit = 0;
        self.cue(n);
    }

    /// `music_section_exit` (`0x28D468`): the active section is only marked
    /// left; another releases.
    fn section_exit(&mut self, n: i32) {
        if self.section_exit == n || self.owner != 0 {
            return;
        }
        if self.section == n {
            self.section_exit = n;
        } else {
            self.section_release();
        }
    }

    /// `music_section_release` (`0x28D500`): the owner lets go and the
    /// section ends (its cue + 1).
    fn section_release(&mut self) -> bool {
        if self.owner != 0 {
            return false;
        }
        self.owner = -1;
        if self.section != 0 {
            let end = self.section + 1;
            self.cue(end);
            self.section_exit = 0;
            self.section = 0;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::{Platform, Queue};

    #[test]
    fn level_classes() {
        assert_eq!([1, 3, 4, 7, 8, 10].map(level_class), [0, 0, 1, 1, 2, 2]);
    }

    #[derive(Default)]
    struct Out {
        started: Vec<usize>,
        volume: u8,
        paused: bool,
        loop_volume: u8,
    }

    impl Platform for Out {
        fn time_queued(&self, _: usize) -> i32 {
            0
        }
        fn position(&self, _: usize) -> (f32, f32) {
            (0.0, 0.0)
        }
        fn queue(&mut self, _: usize, _: Queue) -> i32 {
            0
        }
        fn play(&mut self, _: usize) {}
        fn flush(&mut self, _: usize) {}
        fn set_volume(&mut self, slot: usize, v: u8) {
            if slot == 1 {
                self.loop_volume = v;
            }
        }
        fn volume(&self, _: usize) -> u8 {
            127
        }
        fn pause(&mut self, _: usize, _: bool) {}
    }

    impl Output for Out {
        fn start_song(&mut self, song: usize) {
            self.started.push(song);
        }
        fn stop_song(&mut self) {}
        fn set_main_volume(&mut self, v: u8) {
            self.volume = v;
        }
        fn fade_main(&mut self, _: f32) {}
        fn set_paused(&mut self, on: bool) {
            self.paused = on;
        }
    }

    fn inf_text() -> (Vec<Section>, Vec<Section>) {
        let music = "[GLOBAL]\nBASEPATH = \"x\"\n[Deep]\nADDTOFE = 1\nPATHDATA = \"deepend.mpf\"\nLOOPDATA = \"deloops0.mus\"\nPathlevel = 80\nCATEGORY = 1\nCATEGORY = 0\n[Night]\nADDTOFE = 1\nPATHDATA = \"allnight.mpf\"\nPathlevel = 80\nCATEGORY = 3\n[Go]\nADDTOFE = 1\nPATHDATA = \"go.mpf\"\nCATEGORY = 0\nSEDVALUE = 7\n[Good]\nADDTOFE = 1\nPATHDATA = \"good.mpf\"\n[charsel]\nPATHDATA = \"charsel.mpf\"\n[Peak1]\nPATHDATA = \"spokehub.mpf\"\nDUCKTOLOOPS = 0\n";
        let playlist = "[SSX Mix]\nSONG = \"Deep\"\nSONG = \"Night\"\nSONG = \"Go\"\nSONG = \"Good\"\n";
        (inf::parse(music), inf::parse(playlist))
    }

    fn music() -> Music {
        let (m, p) = inf_text();
        Music::new(&m, &p, HashMap::new(), Setup::default())
    }

    #[test]
    fn songs_and_playlist() {
        let m = music();
        assert_eq!(m.songs.len(), 6);
        assert_eq!((m.songs[0].path_level, m.songs[0].categories), (80, [true, true, false, false, false]));
        assert_eq!(m.songs[2].path_level, 100);
        // "Go" is the first name containing "Go", not "Good".
        assert_eq!(m.playlist.mask, 0b1111);
        assert_eq!(m.playlist.category_counts, [2, 1, 0, 1, 0]);
        assert_eq!(m.add_to_fe, 4);
    }

    /// The pick: draws 0x4000 (start at 4 × 0x4000 / 0x7FFF = 2) and 0
    /// (one step): from Go, the next race-category song wraps to Deep.
    #[test]
    fn the_race_song_pick() {
        let mut m = music();
        let mut draws = [0x4000u32, 0].into_iter();
        m.pick_race_song(&mut || draws.next().unwrap());
        assert_eq!(m.current, 0);
        // The same song again costs a step: Go.
        m.last_race_song = 0;
        let mut draws = [0x4000u32, 0].into_iter();
        m.pick_race_song(&mut || draws.next().unwrap());
        assert_eq!(m.current, 2);
    }

    /// Quick Play starts with cue 0x24 (held until the streams open); Go
    /// sends 0 (`+0x627C` set by the world's load); the finish 10, after
    /// which cues are off.
    #[test]
    fn the_races_cues() {
        let mut m = music();
        let mut out = Out::default();
        let mut draws = [0u32, 0].into_iter();
        m.race_enter(&mut || draws.next().unwrap(), &mut out);
        assert_eq!(out.started, vec![2]);
        assert_eq!(m.song.as_ref().unwrap().early, 0x24);
        m.go(&mut out);
        assert_eq!(m.last_cue, 0);
        m.rider_finish(false);
        assert_eq!((m.last_cue, m.cues_on), (10, false));
        m.cue(9);
        assert_eq!(m.last_cue, 10);
    }

    /// The front end: `charsel` (tag 0x12D); the title's screen 0 cues 0
    /// while nothing was sent, 9 after; a screen again sends nothing; 2
    /// and 9 cue 2; leaving fades the song unless the radio is off.
    #[test]
    fn the_front_ends_screens() {
        let mut m = music();
        let mut out = Out::default();
        m.fe_enter(&mut || 0, &mut out);
        assert_eq!((out.started.clone(), m.song.as_ref().map(|s| s.tag)), (vec![4], Some(0x12D)));
        m.fe_screen(0);
        assert_eq!(m.last_cue, 0);
        m.fe_screen(1);
        m.fe_screen(1);
        assert_eq!(m.last_cue, 1);
        m.fe_screen(9);
        assert_eq!(m.last_cue, 2);
        m.fe_screen(0);
        assert_eq!(m.last_cue, 9);
        m.fe_screen(12);
        assert_eq!((m.last_cue, m.fe_screen), (9, 12));
        // A song without a PREVIEW sends nothing.
        m.preview(0);
        assert!(m.log.iter().all(|l| l != "event -1"));
        m.fe_leave(false, &mut out);
        assert!(m.song.as_ref().is_some_and(|s| s.fading));
        m.fe_leave(true, &mut out);
        assert!(m.song.is_none());
    }

    /// The ramp: 800 frames to 127 at level class 0, restarted by a crash.
    #[test]
    fn the_intensity_ramp() {
        let mut m = music();
        let mut out = Out::default();
        for _ in 0..400 {
            m.intensity_tick(&mut out);
        }
        assert_eq!(m.intensity, Some(63));
        for _ in 0..500 {
            m.intensity_tick(&mut out);
        }
        assert_eq!(m.intensity, Some(127));
        m.intensity_restart();
        m.intensity_tick(&mut out);
        assert_eq!(m.intensity, Some(0));
    }

    /// The main voice: 127 × 0.01 × 80 × the music scalar (10/11).
    #[test]
    fn the_song_volume() {
        let mut m = music();
        let mut out = Out::default();
        m.play(0, &mut || 0, &mut out);
        m.maps.insert(0, Map::default());
        let mix = Mix::default();
        m.song_tick(&mix, &mut out);
        m.song_tick(&mix, &mut out);
        assert_eq!(out.volume, 92);
    }

    /// Sections: entering 1 cues 1; the exit only marks it; a −1 region
    /// releases it with cue 2.
    #[test]
    fn music_sections() {
        let mut m = music();
        let mut out = Out::default();
        let mut timers = Timers::default();
        m.play(0, &mut || 0, &mut out);
        m.zone(1, 1, &mut timers, &mut || 0, &mut out);
        assert_eq!((m.section, m.last_cue), (1, 1));
        m.zone(2, 1, &mut timers, &mut || 0, &mut out);
        assert_eq!((m.section, m.section_exit), (1, 1));
        m.zone(-1, 0, &mut timers, &mut || 0, &mut out);
        assert_eq!((m.section, m.last_cue, m.owner), (0, 2, -1));
        m.zone(0, 9, &mut timers, &mut || 0, &mut out);
        assert_eq!(m.last_cue, 9);
    }

    /// Big air past 4 s: the level dips toward f and the wind rises; event
    /// 7 on the first frame; back down, event 8 and the level back.
    #[test]
    fn big_air() {
        let mut m = music();
        let mut out = Out::default();
        m.play(0, &mut || 0, &mut out);
        m.maps.insert(0, Map::default());
        let mix = Mix::default();
        m.song_tick(&mix, &mut out);
        m.song_tick(&mix, &mut out);
        let mut f = Focus { air: true, predictor: 1, landing: 5.0, now: 0.1, apex: 2.1 };
        m.air_tick(&f, &mix, &mut out);
        assert!(m.wind_on && m.log.iter().any(|l| l == "event 7"));
        // The dip ends at 0.1 + 1.0: level f = 127 × (1 − 5 × 0.42126) → 20.
        f.now = 1.2;
        m.air_tick(&f, &mix, &mut out);
        assert_eq!(m.song.as_ref().unwrap().level, 20);
        f.air = false;
        m.air_tick(&f, &mix, &mut out);
        assert!(!m.wind_on && m.log.iter().any(|l| l == "event 8"));
        assert_eq!(m.song.as_ref().unwrap().level, 127);
    }

    /// The driver's passes over the shared table, the music's calls made.
    pub(super) fn passes(m: &mut Music, timers: &mut Timers, n: usize, draw: &mut dyn FnMut() -> u32, out: &mut dyn Output) {
        for _ in 0..n {
            timers.pass(|table, t| match t.call {
                Call::Music(c) => m.timer_call(c, t, table, draw, out),
                Call::Sound(_) | Call::PlaceLine => true,
            });
        }
    }

    fn ticks(m: &mut Music, timers: &mut Timers, n: usize, out: &mut Out) {
        passes(m, timers, n, &mut || 0, out);
    }

    fn calls(timers: &Timers) -> Vec<(TimerCall, i32, i32, i32)> {
        timers.running().filter_map(|t| match t.call {
            Call::Music(c) => Some((c, t.left, t.a, t.b)),
            Call::Sound(_) | Call::PlaceLine => None,
        }).collect()
    }

    /// A music zone of value 11 entered from another region: the ending
    /// (cue 11, which ends the song's cues), the DJ's welcome after 1.5 s
    /// (timer kind 1, the constructor's `+0x5790`), and after 2 s (forced:
    /// the DJ is on) the request for the hub song, which the next audio
    /// frame starts: Peak1 for a race event, tag 1, cue 12, intensity 127.
    /// The Ambience layer's values: −1 and 33 nothing, others a cue.
    #[test]
    fn the_ambience_zone_cues_the_song() {
        let mut m = music();
        let mut out = Out::default();
        m.start_race(0, false, false, &mut || 0, &mut out);
        m.zone_ambience(-1, &mut || 0, &mut out);
        m.zone_ambience(33, &mut || 0, &mut out);
        assert_eq!(m.last_cue, 0);
        m.zone_ambience(26, &mut || 0, &mut out);
        assert_eq!(m.last_cue, 26);
    }

    /// `sound_game_blocked`: while a replay plays the race music doesn't
    /// start, unless the replay's own music was started.
    #[test]
    fn a_replay_blocks_the_race_music() {
        let mut m = music();
        let mut out = Out::default();
        m.blocked = true;
        m.start_race(0, false, false, &mut || 0, &mut out);
        assert!(m.song.is_none());
        m.replay_music = true;
        m.start_race(0, false, false, &mut || 0, &mut out);
        assert!(m.song.is_some());
    }

    /// `music_peak_check` passes only the peak: the start reads the race's
    /// own event, so a race (kind 3) named a peak-1 event past 16 still
    /// starts the playlist's song, not the hub's.
    #[test]
    fn the_peak_check_passes_the_peak_alone() {
        let mut m = music();
        let mut out = Out::default();
        m.setup.event_kind = 3;
        m.start_race(0, false, false, &mut || 0, &mut out);
        m.next_event = 17;
        m.peak_check(17, &mut || 0, &mut out);
        assert_eq!(m.setup.event_kind, 3);
        assert!(m.song.as_ref().is_some_and(|s| !(1..=3).contains(&s.tag)));
    }

    #[test]
    fn zone_11_goes_to_the_hub_song() {
        let mut m = music();
        let mut out = Out::default();
        let mut timers = Timers::default();
        m.start_race(0, false, false, &mut || 0, &mut out);
        m.zone(-1, 0, &mut timers, &mut || 0, &mut out);
        m.zone(0, 11, &mut timers, &mut || 0, &mut out);
        assert_eq!((m.last_cue, m.cues_on, m.armed), (11, false, false));
        assert_eq!(calls(&timers), vec![(TimerCall::Change, 2000, 0, 1), (TimerCall::Dj, 1500, 1, 0)]);
        // Disarmed: staying in the zone does nothing more.
        m.zone(0, 11, &mut timers, &mut || 0, &mut out);
        assert_eq!(timers.running().count(), 2);
        ticks(&mut m, &mut timers, 149, &mut out);
        assert!(m.dj_timers.is_empty());
        ticks(&mut m, &mut timers, 1, &mut out);
        assert_eq!(m.dj_timers, vec![(1, 0)]);
        ticks(&mut m, &mut timers, 49, &mut out);
        assert_eq!(m.request, None);
        ticks(&mut m, &mut timers, 1, &mut out);
        assert_eq!((m.request, timers.running().count()), (Some(0), 0));
        m.frame(&Focus::default(), &mut Mix::default(), &mut || 0, &mut out);
        let s = m.song.as_ref().unwrap();
        assert_eq!((m.songs[s.index].name.as_str(), s.tag, s.early), ("Peak1", 1, 12));
        assert_eq!((m.request, m.intensity), (None, Some(127)));
        assert_eq!(m.current, 5);
    }

    /// With the DJ off the zone's change timer isn't forced: it would wait
    /// for a playing song to stop (the disc's test has that); with none it
    /// posts when due. Held while the audio is paused.
    #[test]
    fn the_change_timer() {
        let mut m = music();
        m.setup.dj = false;
        let mut out = Out::default();
        let mut timers = Timers::default();
        m.zone(0, 11, &mut timers, &mut || 0, &mut out);
        assert_eq!(timers.running().next().map(|t| t.b), Some(0));
        timers.held = true;
        ticks(&mut m, &mut timers, 300, &mut out);
        assert_eq!(m.request, None);
        timers.held = false;
        ticks(&mut m, &mut timers, 200, &mut out);
        assert_eq!(m.request, Some(0));
    }

    /// `music_change_song` while the DJ speaks: a retry every 100 ms
    /// until it's quiet; then cue 18 (the ending), the next song picked
    /// (Go, as in the pick's test), the DJ's song announcement after 1.5 s
    /// with Go's SEDVALUE and, 2 s on, the race music starting it with
    /// cue 0. The retry's timers land in later slots, so they count down
    /// in the tick that starts them.
    #[test]
    fn a_song_change() {
        let mut m = music();
        let mut out = Out::default();
        let mut timers = Timers::default();
        m.start_race(0, false, false, &mut || 0, &mut out);
        m.dj_speaking = true;
        assert!(!m.change_song(false, &mut timers, &mut || 0, &mut out));
        ticks(&mut m, &mut timers, 30, &mut out);
        let t: Vec<_> = calls(&timers).into_iter().map(|(c, left, _, _)| (c, left)).collect();
        assert_eq!(t, vec![(TimerCall::Retry, 100)]);
        m.dj_speaking = false;
        let mut draws = [0x4000u32, 0].into_iter();
        passes(&mut m, &mut timers, 10, &mut || draws.next().unwrap(), &mut out);
        assert_eq!((m.last_cue, m.cues_on, m.current), (18, false, 2));
        assert_eq!(calls(&timers), vec![(TimerCall::Change, 1990, 1, 1), (TimerCall::Dj, 1490, 3, 7)]);
        ticks(&mut m, &mut timers, 198, &mut out);
        assert_eq!((m.request, m.dj_timers.clone()), (None, vec![(3, 7)]));
        ticks(&mut m, &mut timers, 1, &mut out);
        assert_eq!((m.request, m.dj_timers.clone()), (Some(1), vec![(3, 7)]));
        m.frame(&Focus::default(), &mut Mix::default(), &mut || 0, &mut out);
        assert_eq!((m.song(), m.last_race_song, m.last_cue), (Some(2), 2, 0));
    }

    /// The other requests: none but kind 4 in a radio mode that takes no
    /// cues; kind 4 the race music with cue 0, kind 3 with 0x24; kind 2
    /// with an event of kind 14–16 named, a race song with cue 0x24, with
    /// another its peak's hub song.
    #[test]
    fn requests() {
        let mut m = music();
        let mut out = Out::default();
        m.setup.radio_mode = 2;
        for kind in [0, 1, 3] {
            m.request = Some(kind);
            m.request_tick(&mut || 0, &mut out);
            assert_eq!((m.request, m.song()), (None, None));
        }
        m.setup.radio_mode = 0;
        m.request = Some(4);
        m.request_tick(&mut || 0, &mut out);
        assert_eq!((m.song(), m.last_cue), (Some(0), 0));
        m.request = Some(3);
        m.request_tick(&mut || 0, &mut out);
        assert_eq!(m.last_cue, 0x24);
        m.next_event = 15;
        m.request = Some(2);
        m.request_tick(&mut || 0, &mut out);
        assert_eq!((m.song.as_ref().unwrap().tag, m.next_event), (-1, NO_EVENT));
        m.next_event = 5;
        m.request = Some(2);
        m.request_tick(&mut || 0, &mut out);
        assert_eq!(m.song.as_ref().unwrap().tag, 1);
        // Nothing named: kind 2 does nothing.
        m.request = Some(2);
        m.request_tick(&mut || 0, &mut out);
        assert_eq!((m.request, m.song.as_ref().unwrap().tag), (None, 1));
    }

    /// The transport: the map names the event (another than the one
    /// raced: nothing asked yet); the departure's game event 20 cancels the
    /// zone's timers and, alone in free ride (game mode 4), asks 10 ms on
    /// for the named event's music (forced, kind 2): a station's peak's hub
    /// song. The event raced named again asks for a new song at once.
    #[test]
    fn the_transport_names_the_next_event() {
        let mut m = music();
        let mut out = Out::default();
        let mut timers = Timers::default();
        (m.setup.setup_mode, m.setup.game_mode, m.setup.event_kind) = (0, 4, 17);
        m.start_race(0, true, false, &mut || 0, &mut out);
        m.zone(0, 11, &mut timers, &mut || 0, &mut out);
        m.set_next_event(18, 17, &mut timers, &mut || 0);
        assert_eq!((m.next_event, timers.running().count()), (18, 2));
        m.to_mountain(1, &mut timers, &mut || 0, &mut out);
        assert_eq!(calls(&timers), vec![(TimerCall::Change, 10, 2, 1)]);
        assert!(m.go_cue_zero);
        ticks(&mut m, &mut timers, 1, &mut out);
        assert_eq!(m.request, Some(2));
        m.request_tick(&mut || 0, &mut out);
        let s = m.song.as_ref().unwrap();
        assert_eq!((m.songs[s.index].name.as_str(), m.next_event), ("Peak1", NO_EVENT));
        m.set_next_event(17, 17, &mut timers, &mut || 0);
        assert_eq!(calls(&timers), vec![(TimerCall::Change, 10, 2, 1)]);
    }

    /// The departure's DJ: to another event the welcome (`0x2A4440`),
    /// unless a transport zone's mark is up and the DJ speaks
    /// (`0x2A4760`); to a back-country event never started `pktrans`,
    /// paused, with no welcome.
    #[test]
    fn the_departure_welcomes_or_plays_pktrans() {
        let (mut inf, p) = inf_text();
        inf.extend(inf::parse("[pktrans]
PATHDATA = \"pktrans.mpf\"
").into_iter().filter(|s| s.name == "pktrans"));
        let mut m = Music::new(&inf, &p, HashMap::new(), Setup::default());
        let mut out = Out::default();
        let mut timers = Timers::default();
        (m.setup.setup_mode, m.setup.game_mode, m.setup.event_kind) = (0, 4, 17);
        m.set_next_event(0, 17, &mut timers, &mut || 0);
        m.to_mountain(1, &mut timers, &mut || 0, &mut out);
        assert!(m.dj_welcome && m.dj_hold);
        // The mark for 30 s, and the DJ speaking: no welcome.
        m.dj_welcome = false;
        m.transport_zone(&mut timers);
        m.dj_speaking = true;
        m.set_next_event(0, 17, &mut timers, &mut || 0);
        m.to_mountain(1, &mut timers, &mut || 0, &mut out);
        assert!(!m.dj_welcome && !m.dj_hold && m.transport_mark);
        // The back country's first visit.
        m.dj_speaking = false;
        m.first_visit[14] = true;
        m.set_next_event(14, 17, &mut timers, &mut || 0);
        m.to_mountain(1, &mut timers, &mut || 0, &mut out);
        let s = m.song.as_ref().unwrap();
        assert_eq!((m.songs[s.index].name.as_str(), s.tag, m.dj_welcome, m.dj_stop_stream), ("pktrans", 0x191, false, true));
    }

    /// The start side's `pktrans` (`music_start_side` `0x28CA70`): its
    /// streams open at once, so its cue 1 reaches PATH rather than the
    /// early slot (nothing kept there); state 10's enter's
    /// `speech_stop_for_pktrans` stops the speech for it, not for another.
    #[test]
    fn the_start_side_opens_pktrans_at_once() {
        let (mut inf, p) = inf_text();
        inf.extend(inf::parse("[pktrans]
PATHDATA = \"pktrans.mpf\"
").into_iter().filter(|s| s.name == "pktrans"));
        let mut m = Music::new(&inf, &p, HashMap::new(), Setup::default());
        let i = m.songs.iter().position(|s| s.name == "pktrans").unwrap();
        m.maps.insert(i, Map::default());
        let mut out = Out::default();
        m.stop_for_pktrans();
        assert!(!m.dj_stop_stream);
        m.start_side(&mut || 0, &mut out);
        let s = m.song.as_ref().unwrap();
        assert_eq!((s.index, s.tag, s.engine.is_some(), s.early, m.last_cue), (i, 0x191, true, -1, 1));
        m.stop_for_pktrans();
        assert!(m.dj_stop_stream);
    }

    /// The cue lists' events (no flag): 19 and other numbers cue
    /// themselves, 20 nothing, 21–25 a new song after a 1 s fade (a forced
    /// kind-3 request in 3 s).
    #[test]
    fn the_cue_lists_game_events() {
        let mut m = music();
        let mut out = Out::default();
        let mut timers = Timers::default();
        m.start_race(0, true, false, &mut || 0, &mut out);
        m.game_event(19, false, 1, &mut timers, &mut || 0, &mut out);
        m.game_event(20, false, 1, &mut timers, &mut || 0, &mut out);
        assert_eq!((m.last_cue, timers.running().count()), (19, 0));
        m.game_event(5, false, 1, &mut timers, &mut || 0, &mut out);
        assert_eq!(m.last_cue, 5);
        m.game_event(22, false, 1, &mut timers, &mut || 0, &mut out);
        assert_eq!(calls(&timers), vec![(TimerCall::Change, 3000, 3, 1)]);
        assert!(m.song.as_ref().unwrap().fading);
    }

    /// An event's end (`music_mountain_event_end` as a cinematic stops):
    /// only with the mountain's mark, which it clears; in free ride the
    /// welcome; in the back country the DJ's timer of kind 4 at once and
    /// cue 0; with the intro's mark on peak 1 the change in 3 s and the
    /// DJ's kind 0 in 2.5 s, elsewhere a new song's in 2 s and kind 7 in
    /// 1.5 s.
    #[test]
    fn an_events_end() {
        let mut m = music();
        let mut out = Out::default();
        let mut timers = Timers::default();
        (m.setup.setup_mode, m.setup.game_mode, m.setup.event_kind) = (0, 4, 17);
        m.start_race(0, true, false, &mut || 0, &mut out);
        assert!(!m.mountain_event_end(1, &mut timers, &mut || 0, &mut out));
        m.dj_mountain_mark = true;
        assert!(m.mountain_event_end(1, &mut timers, &mut || 0, &mut out));
        assert!(m.dj_end_welcome && !m.dj_mountain_mark && timers.running().count() == 0);
        m.setup.event_kind = 14;
        m.dj_mountain_mark = true;
        m.mountain_event_end(1, &mut timers, &mut || 0, &mut out);
        assert_eq!(calls(&timers), vec![(TimerCall::Dj, 0, 4, m.sed_value())]);
        assert_eq!(m.last_cue, 0);
        timers.clear();
        (m.dj_mountain_mark, m.dj_bc_intro) = (true, true);
        m.mountain_event_end(1, &mut timers, &mut || 0, &mut out);
        assert_eq!(calls(&timers), vec![(TimerCall::Change, 3000, 0, 1), (TimerCall::Dj, 2500, 0, 0)]);
        timers.clear();
        m.setup.event_kind = 15;
        m.dj_mountain_mark = true;
        m.mountain_event_end(1, &mut timers, &mut || 0, &mut out);
        assert_eq!(calls(&timers), vec![(TimerCall::Change, 2000, 1, 1), (TimerCall::Dj, 1500, 7, 0)]);
    }
}

/// A race's music on the disc's own songs (skipped without
/// `SSX3_EXTRACTED`, the extracted dump's root).
#[cfg(test)]
mod disc_tests {
    use super::tests::passes;
    use super::*;
    use crate::path::{Platform, Queue};

    /// Plays the main stream's segments back to back on PATH's clock.
    #[derive(Default)]
    struct Deck {
        now: u32,
        /// (entry, ms, start) per queued segment; a held one has no start.
        queue: Vec<(usize, u32, Option<u32>)>,
        played: Vec<(usize, u32)>,
        song: Option<usize>,
    }

    impl Deck {
        fn advance(&mut self, now: u32) {
            self.now = now;
            while let Some(&(_, ms, Some(at))) = self.queue.first() {
                if at + ms > now {
                    break;
                }
                self.queue.remove(0);
                if let Some(next) = self.queue.first_mut()
                    && next.2.is_none()
                {
                    next.2 = Some(at + ms);
                    self.played.push((next.0, at + ms));
                }
            }
        }
    }

    impl Platform for Deck {
        fn time_queued(&self, slot: usize) -> i32 {
            if slot != 0 {
                return 0;
            }
            self.queue.iter().map(|&(_, ms, at)| at.map_or(ms as i32, |at| (at + ms) as i32 - self.now as i32)).sum()
        }
        fn position(&self, slot: usize) -> (f32, f32) {
            match self.queue.first() {
                Some(&(_, ms, Some(at))) if slot == 0 => ((self.now - at) as f32, (at + ms - self.now) as f32),
                _ => (0.0, 0.0),
            }
        }
        fn queue(&mut self, slot: usize, q: Queue) -> i32 {
            if slot == 0 {
                let start = (!q.immediate && self.queue.is_empty()).then_some(self.now);
                if start.is_some() {
                    self.played.push((q.sample, self.now));
                }
                self.queue.push((q.sample, q.ms, start));
            }
            0
        }
        fn play(&mut self, slot: usize) {
            if slot == 0
                && let Some(f) = self.queue.first_mut()
                && f.2.is_none()
            {
                f.2 = Some(self.now);
                self.played.push((f.0, self.now));
            }
        }
        fn flush(&mut self, slot: usize) {
            if slot == 0 {
                self.queue.clear();
            }
        }
        fn set_volume(&mut self, _: usize, _: u8) {}
        fn volume(&self, _: usize) -> u8 {
            127
        }
        fn pause(&mut self, _: usize, _: bool) {}
    }

    impl Output for Deck {
        fn start_song(&mut self, song: usize) {
            self.queue.clear();
            self.song = Some(song);
        }
        fn stop_song(&mut self) {
            self.queue.clear();
        }
        fn set_main_volume(&mut self, _: u8) {}
        fn fade_main(&mut self, _: f32) {}
        fn set_paused(&mut self, _: bool) {}
    }

    fn load() -> Option<Music> {
        let root = std::path::PathBuf::from(std::env::var_os("SSX3_EXTRACTED")?);
        let read = |n: &str| inf::parse(&String::from_utf8_lossy(&std::fs::read(root.join("DATA/CONFIG").join(n)).ok()?)).into();
        let (music_inf, playlist_inf): (Option<Vec<Section>>, Option<Vec<Section>>) = (read("MUSIC.INF"), read("PLAYLIST.INF"));
        let (music_inf, playlist_inf) = (music_inf?, playlist_inf?);
        let songs = load_songs(&music_inf);
        let mut maps = HashMap::new();
        for (i, s) in songs.iter().enumerate() {
            for d in ["DATA/AUDIO/MUSIC.BIG/data/audio", "DATA/AUDIO/MUSIC2.BIG/data/audio"] {
                if let Ok(b) = std::fs::read(root.join(d).join(&s.path_data)) {
                    maps.insert(i, ssx3_formats::path_map::parse(&b).unwrap());
                }
            }
        }
        Some(Music::new(&music_inf, &playlist_inf, maps, Setup::default()))
    }

    /// Go in Quick Play: the pre-race loop (event 0x24: go.mpf's node 439,
    /// segments 61 on) from the race's enter, the song's intro (event 0:
    /// node 3, segment 86 on) once Go has been heard; the segments
    /// back to back, choices by the climbing intensity; the finish's cue 10
    /// takes it to its ending (node 379).
    #[test]
    fn go_in_a_quick_play_race() {
        let Some(mut m) = load() else { return };
        assert_eq!(m.songs.len(), 45);
        assert_eq!(m.playlist.mask.count_ones(), 35);
        let go = m.songs.iter().position(|s| s.name == "Go").unwrap();
        let mut d = Deck::default();
        let mut mix = Mix::default();
        // Draws that land on Go: start 0, then (r × 10 / 0x7FFF + 1) steps.
        m.current = 0;
        m.last_race_song = usize::MAX;
        m.start_race(0x24, false, false, &mut || 0, &mut d);
        m.current = go;
        m.start_race(0x24, false, false, &mut || 0, &mut d);
        assert_eq!(d.song, Some(go));
        let focus = Focus::default();
        let mut frames = 0.0;
        for tick in 1..60 * 90 {
            let now = 1000 + tick * 1000 / 60;
            d.advance(now);
            if tick == 180 {
                m.go(&mut d);
            }
            if tick == 60 * 80 {
                m.rider_finish(false);
            }
            if tick % 5 == 0 {
                m.service(now, Pass::Main, &mut d);
            }
            m.service(now, Pass::Driver, &mut d);
            frames += 50.0 / 60.0;
            while frames >= 1.0 {
                frames -= 1.0;
                m.frame(&focus, &mut mix, &mut || 0, &mut d);
            }
        }
        let segs: Vec<usize> = d.played.iter().map(|p| p.0).collect();
        assert_eq!(&segs[..2], &[61, 62], "{segs:?}");
        // After Go (3 s) the intro follows the segment playing.
        let intro = segs.iter().position(|&s| s == 86).unwrap();
        assert!(intro <= 3, "{segs:?}");
        assert_eq!(&segs[intro..intro + 3], &[86, 87, 88]);
        // Gapless.
        assert!(d.played.windows(2).all(|w| w[1].1 - w[0].1 >= 1776 && w[1].1 - w[0].1 <= 1778), "{:?}", d.played);
        assert_eq!(m.intensity(), Some(127));
        assert!(m.log.iter().any(|l| l == "event 10"));
    }

    /// Go's ending from a music zone of value 11 with the DJ off: the
    /// change timer looks every 2 s until PATH has queued the main
    /// stream's stop, then the next audio frame starts the hub song
    /// (`Peak1`, cue 12). (Zoned 20 s in, Go queues the stop 4.5 s later
    /// and the third look, at 6 s, posts the request.)
    #[test]
    fn zone_11_waits_for_the_ending() {
        let Some(mut m) = load() else { return };
        m.setup.dj = false;
        let go = m.songs.iter().position(|s| s.name == "Go").unwrap();
        let hub = m.songs.iter().position(|s| s.name == "Peak1").unwrap();
        let mut d = Deck::default();
        let mut mix = Mix::default();
        m.current = go;
        m.start_race(0, false, false, &mut || 0, &mut d);
        let focus = Focus::default();
        let (mut frames, mut timer_ticks) = (0.0, 0);
        let mut timers = Timers::default();
        let zone_at = 60 * 20;
        let (mut stop, mut hub_at) = (None, None);
        for tick in 1..60 * 180 {
            let now = 1000 + tick * 1000 / 60;
            d.advance(now);
            if tick >= zone_at {
                m.zone(0, 11, &mut timers, &mut || 0, &mut d);
            }
            if tick % 5 == 0 {
                m.service(now, Pass::Main, &mut d);
            }
            m.service(now, Pass::Driver, &mut d);
            while timer_ticks < tick * 100 / 60 {
                timer_ticks += 1;
                passes(&mut m, &mut timers, 1, &mut || 0, &mut d);
            }
            if tick > zone_at && stop.is_none() && m.song() == Some(go) && m.node() == -1 {
                stop = Some(tick);
            }
            frames += 50.0 / 60.0;
            while frames >= 1.0 {
                frames -= 1.0;
                m.frame(&focus, &mut mix, &mut || 0, &mut d);
            }
            if hub_at.is_none() && m.song() == Some(hub) {
                hub_at = Some(tick);
                break;
            }
        }
        let (stop, hub_at) = (stop.expect("the ending stops"), hub_at.expect("the hub song"));
        assert!(stop > zone_at + 120, "{stop}");
        // The timer looks at 2 s, 4 s, … after the zone: the first look
        // after the stop posts the request.
        let looks = (hub_at - zone_at) as f32 / 120.0;
        assert!(hub_at - stop <= 122 && (looks - looks.round()).abs() < 0.05, "{stop} {hub_at}");
        assert!(m.log.iter().any(|l| l == "event 11") && m.log.ends_with(&["song Peak1 (spokehub.mpf)".to_string(), "event 12".to_string()]), "{:?}", &m.log[m.log.len() - 4..]);
    }
}
