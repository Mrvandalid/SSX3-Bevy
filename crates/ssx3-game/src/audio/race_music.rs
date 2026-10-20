//! The race's music (`ssx3_audio::music`, EA's PATH engine `ssx3_audio::path`)
//! played through a stream of our own: the game's platform layer
//! (`pathxSND`, `0x2ADCF0`–`0x2AF5D0`) as a deck of segments played back to
//! back for the main stream, and the loop bank's samples started one per
//! beat for the loops. The segments are the parts of each song's `.mus`,
//! at the offsets its map's sample table gives (`docs/formats/ea-audio.md`),
//! read through `ssx3_formats::data` and decoded (`ssx3_formats::ea_codec`)
//! as PATH queues them.
//!
//! Clocks: PATH's on the race's 60 Hz tick (its main pass every 5 ticks, the
//! driver's every tick); the sound object's one timer table
//! (`audio::SoundTimers`: the music's timers and the riding delays) on the
//! library's ticks, 100 for 94 of its service's wakes (93.75 a second), counted off the
//! game's (`ssx3_audio::timer::Clock`); the game's audio frame, which runs
//! per drawn frame, at 50 a second (PAL's display), counted off the same
//! ticks (`audio::AudioFrame`); the sound object's generator `rand_clock`'s
//! (`crate::rand_clock`);
//! the deck by the sound card. Without an audio output (`--screenshot`) the deck is
//! moved by the tick instead, so the choices can be logged
//! (`SSX3_SOUND_LOG`).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use crate::mode::RaceCommands;
use ssx3_audio::music::{Focus, Music, Output, Setup};
use ssx3_audio::path::{Pass, Platform, Queue};
use crate::audio::library::Post;
use ssx3_formats::ea_audio::Bank;
use ssx3_formats::path_map;
use ssx3_formats::world::painter::setting;
use ssx3_race::camera::Mode;

use crate::Args;
use crate::audio::{self, Audio, LEVEL, Mixer, Pcm, Voice};
use crate::ride::Ride;

/// A segment on the main stream: its samples (none when silent or not
/// decodable: then just its length) and whether its start is held.
struct Segment {
    pcm: Option<Arc<Pcm>>,
    frames: usize,
    rate: u32,
    held: bool,
}

impl Segment {
    /// Its format as the library's stream compares them (`sstream_service`:
    /// the codec, the rate and the channels; the decoded parts keep the
    /// last two, the codec being the same for every part).
    fn format(&self) -> (u32, usize) {
        (self.rate, self.pcm.as_ref().map_or(2, |p| p.channels()))
    }
}

/// A loop-bank sample playing: a bank stream's voice, one of the EE's
/// software voices (`pathx_queue` → the platform stream).
struct Shot {
    pcm: Arc<Pcm>,
    pos: f64,
    gain: f32,
}

/// The music's output: the main stream's queue and the loops' samples,
/// the EE's software voices the library's thread mixes
/// ([`crate::audio::library::EeStream`]).
#[derive(Default)]
pub struct Deck {
    /// The main stream's requests: the parts queued, those before
    /// [`Deck::cur`] mixed to their end but not yet posted played.
    main: VecDeque<Segment>,
    /// The part sounding, and the frames into it (its own rate; a
    /// multiple of 2⁻¹⁶, the voice's resampler's position).
    cur: usize,
    pos: f64,
    paused: bool,
    /// The main voice's gain, and its fade per sample of the EE mix.
    gain: f32,
    fade: f32,
    shots: Vec<Shot>,
    /// The format the main stream's voice plays in (none after a stop,
    /// which clears it).
    format: Option<(u32, usize)>,
    /// The samples the main voice's decoder has handed its resampler since
    /// the voice started, by the end of the last service pass, and where
    /// the front request and the part sounding start among them: the
    /// library's played count (`+0x14` of the request) as `pathx_position`
    /// reads it.
    known: u64,
    front_start: u64,
    cur_start: u64,
    /// `hi-fi-audio`: the part before the one sounding, its last samples.
    tail: crate::audio::library::Tail,
}

impl crate::audio::library::EeStream for Deck {
    /// A pass's block of the EE's mix (36 kHz): the main stream's voice
    /// ([`Deck::mix36`]) and the loops' voices, each stepped by its
    /// resampler (`eemix_resample` `0x3CB090`: by its rate × 4096 /
    /// 36,000, `voice_apply_rate`, interpolating).
    fn mix(&mut self, out: &mut [[f32; 2]; crate::audio::library::BLOCK]) {
        for (i, o) in out.iter_mut().enumerate() {
            let [l, r] = self.mix36(i == 0, None);
            o[0] += l;
            o[1] += r;
        }
    }

    /// `hi-fi-audio`: the same voices at the output's rate, through `k`.
    fn mix_fine(&mut self, out: &mut [[f32; 2]; crate::audio::library::PASS], k: &ssx3_mods::hi_fi_audio::Kernel) {
        for (i, o) in out.iter_mut().enumerate() {
            let [l, r] = self.mix36(i == 0, Some(k));
            o[0] += l;
            o[1] += r;
        }
    }
}

impl Deck {
    /// One sample of the EE's mix of the music's voices (36 kHz), `pass`
    /// at the first of a service pass's block.
    ///
    /// A part in another format than the main voice's (the first after a
    /// stop too: `sstream_service`, `0x3B6D28`, its state 2) waits for the
    /// voice to drain, the part before it played out, and starts on the
    /// library's next service pass, which restarts the voice in its format:
    /// the main stream silent until then. At each pass the library learns
    /// what its decoder handed over by the one before
    /// (`sstream_post_played` `0x3C6B60`, run after the mix): the
    /// resampler's reach and the four it keeps. A request ends when the
    /// played count reaches its total (`sstream_consumed` `0x3B6660`), so a
    /// part stays on the stream after its last sample is mixed, until the
    /// pass that posts it.
    ///
    /// With `hi-fi-audio`'s filter (`fine`), a sample of the output's
    /// 48 kHz instead: the voices step × [`crate::audio::library::FINE_STEP`]
    /// (the fade too) and are read through the filter.
    fn mix36(&mut self, pass: bool, fine: Option<&ssx3_mods::hi_fi_audio::Kernel>) -> [f32; 2] {
        let scale = if fine.is_some() { crate::audio::library::FINE_STEP } else { 1.0 };
        if self.paused {
            return [0.0; 2];
        }
        let next = self.main.get(self.cur).filter(|s| !s.held).map(Segment::format);
        if let Some(format) = next
            && self.format != Some(format)
        {
            if pass {
                // The voice restarted in the part's format: the parts
                // before it are over.
                self.main.drain(..self.cur);
                self.cur = 0;
                self.format = Some(format);
                self.known = 0;
                self.front_start = 0;
                self.cur_start = 0;
                self.pos = 0.0;
                self.tail.clear();
            }
        } else if pass && self.format.is_some() {
            self.known = self.cur_start + self.pos as u64 + 4;
            while self.cur > 0 && self.known >= self.front_start + self.main[0].frames as u64 {
                self.front_start += self.main[0].frames as u64;
                self.main.pop_front();
                self.cur -= 1;
            }
        }
        let waiting = next.is_some_and(|f| self.format != Some(f));
        let [mut l, mut r] = [0.0; 2];
        if let Some(seg) = self.main.get(self.cur).filter(|s| !s.held && !waiting) {
            let i = self.pos as usize;
            let step = ssx3_audio::eemix::step_frames(seg.rate, ssx3_audio::eemix::PITCH) * scale;
            if let Some(p) = &seg.pcm {
                let after = self.main.get(self.cur + 1).and_then(|s| s.pcm.as_ref());
                if let Some(k) = fine {
                    let [a, b] = k.sample(self.pos, step, |j| self.tap(j));
                    (l, r) = (a * self.gain, b * self.gain);
                } else {
                    let next = |c| if i + 1 < p.frames() { p.at(i + 1, c) } else { after.map_or(0.0, |q| q.at(0, c)) };
                    l = ssx3_audio::eemix::lerp(p.at(i, 0), next(0), self.pos) * self.gain;
                    r = ssx3_audio::eemix::lerp(p.at(i, 1), next(1), self.pos) * self.gain;
                }
            }
            self.pos += step;
            while let Some(seg) = self.main.get(self.cur) {
                if self.pos < seg.frames as f64 || seg.held {
                    break;
                }
                if fine.is_some()
                    && let Some(p) = &seg.pcm
                {
                    self.tail.take(p.frames(), |k| [p.at(k, 0), p.at(k, 1)]);
                }
                self.pos -= seg.frames as f64;
                self.cur_start += seg.frames as u64;
                self.cur += 1;
                if self.main.get(self.cur).is_some_and(|s| s.held) {
                    self.pos = 0.0;
                    self.tail.clear();
                }
            }
            if self.fade != 0.0 {
                self.gain = (self.gain + self.fade * scale as f32).max(0.0);
            }
        }
        for s in &mut self.shots {
            let i = s.pos as usize;
            let at = |k: usize, c| if k < s.pcm.frames() { s.pcm.at(k, c) } else { 0.0 };
            let step = ssx3_audio::eemix::step_frames(s.pcm.rate, ssx3_audio::eemix::PITCH) * scale;
            if let Some(k) = fine {
                let [a, b] = k.sample(s.pos, step, |j| usize::try_from(j).map_or([0.0; 2], |j| [at(j, 0), at(j, 1)]));
                l += a * s.gain;
                r += b * s.gain;
            } else {
                l += ssx3_audio::eemix::lerp(at(i, 0), at(i + 1, 0), s.pos) * s.gain;
                r += ssx3_audio::eemix::lerp(at(i, 1), at(i + 1, 1), s.pos) * s.gain;
            }
            s.pos += step;
        }
        self.shots.retain(|s| (s.pos as usize) < s.pcm.frames());
        [l, r]
    }

    /// `hi-fi-audio`'s tap `j` of the main voice, counted from the part
    /// sounding's start: before it the part before's tail, past its end the
    /// parts after (as the voice's decoder hands them on), else silence.
    fn tap(&self, j: isize) -> [f32; 2] {
        if j < 0 {
            return self.tail.at(j);
        }
        let mut j = j as usize;
        for seg in self.main.range(self.cur..) {
            let Some(p) = &seg.pcm else { return [0.0; 2] };
            if j < p.frames() {
                return [p.at(j, 0), p.at(j, 1)];
            }
            j -= p.frames();
        }
        [0.0; 2]
    }

    /// The main stream stopped (`sstream_stop`): its parts dropped, the
    /// voice's format cleared.
    fn clear_main(&mut self) {
        self.main.clear();
        self.cur = 0;
        self.pos = 0.0;
        self.format = None;
        self.known = 0;
        self.front_start = 0;
        self.cur_start = 0;
        self.tail.clear();
    }

    /// The front request's samples played as the library counts them.
    fn played(&self) -> f64 {
        let front = self.main.front().map_or(0, |s| s.frames as u64);
        self.known.saturating_sub(self.front_start).min(front) as f64
    }

    /// The time left (ms) of everything on the main stream.
    fn time_queued(&self) -> f32 {
        let played = self.played();
        self.main.iter().enumerate().map(|(k, s)| (s.frames as f64 - if k == 0 { played } else { 0.0 }) as f32 / s.rate as f32 * 1000.0).sum()
    }

    /// The front request's elapsed time and time left (ms).
    fn position(&self) -> (f32, f32) {
        let played = self.played();
        match self.main.front().filter(|s| !s.held) {
            Some(s) => (played as f32 / s.rate as f32 * 1000.0, (s.frames as f64 - played) as f32 / s.rate as f32 * 1000.0),
            None => (0.0, 0.0),
        }
    }
}

/// Where a song's files are: its data file (`.mus`, its parts as `SCHl`
/// streams), each map entry's offset in it (128-byte units: the map's
/// sample table), its loop bank's samples by slot, and the parts decoded.
#[derive(Default)]
struct SongFiles {
    mus: Option<PathBuf>,
    offsets: Vec<u32>,
    loops: Vec<Option<Arc<Pcm>>>,
    cache: HashMap<usize, Arc<Pcm>>,
}

impl SongFiles {
    /// Map entry `entry`'s part, read from the data file block by block
    /// (`ea_audio::read_stream`: only its own bytes) and decoded.
    fn part(&self, entry: usize) -> Option<Arc<Pcm>> {
        let at = u64::from(*self.offsets.get(entry)?) * 128;
        let mut file = ssx3_formats::data::open(self.mus.as_ref()?).ok()?;
        let sound = ssx3_formats::ea_audio::read_stream(&mut file, at).and_then(|b| ssx3_formats::ea_codec::decode_schl(&b));
        match sound {
            Ok(s) => Pcm::from_sound(s, None).map(Arc::new),
            Err(e) => {
                warn!("music: entry {entry}: {e}");
                None
            }
        }
    }
}

/// The music's half of the sound object, as a resource.
#[derive(Resource)]
pub struct RaceMusic {
    music: Option<Music>,
    /// The songs (`MUSIC.INF`), which the platform reads as a song starts.
    songs: Vec<ssx3_audio::music::SongConfig>,
    deck: Arc<Mutex<Deck>>,
    files: SongFiles,
    /// Each song's folder (MUSIC.BIG or MUSIC2.BIG's) and name, by index.
    folders: HashMap<usize, (PathBuf, String)>,
    /// The PATH volume each slot was given (the platform's).
    volumes: [u8; 2],
    /// The last loop sample's end (ms on PATH's clock).
    shot_end: u32,
    /// The music audible (songs found and an output): without it nothing is read.
    audible: bool,
    /// Ticks since the race began (PATH's clock), the last audio frame
    /// taken.
    ticks: u64,
    frame_seen: u64,
    entered: bool,
    /// The local riders' crashes and resets last tick (a bit a rider), and
    /// whether yours finished.
    crashed: u32,
    resetting: u32,
    finished: bool,
    /// The music and mix queries' objects (`audio_race_enter`'s
    /// `wp_query_new`s: `wp_music_new` `0x2BC420` and `wp_mix_new`
    /// `0x2BC450` start every value at −1), which a record of another type
    /// leaves as they are.
    zone: (i32, i32),
    mix_zone: i32,
    /// The Ambience query's object (`+0x5FA0`), as the others.
    ambience: i32,
    /// The place-line timers run out (`rider_place_line_timer`), by rider.
    place_lines: Vec<i32>,
    wind: Option<Voice>,
    /// The songs started since the HUD last took them (its message 5).
    pub song_starts: Vec<ssx3_hud::song::Song>,
    /// What the game's flow asked of the music this tick ([`flow_tick`]; the
    /// transport's calls), in order.
    pub calls: Vec<MusicCall>,
    /// A replay plays back (`sound_game_blocked`), as the replay's tick
    /// last left it: [`ssx3_audio::music::Music::blocked`].
    pub blocked: bool,
    /// `music_session_start`'s music done in a challenge: its DJ part
    /// waits for the speech's next tick (`crate::audio::speech`).
    pub session_dj: bool,
    /// The riders' tick `music_session_start` kept (`+0x582C`), for the
    /// speech's next tick.
    pub session_tick: Option<i64>,
    /// `sound_mission_success`'s announcer (`arcade_level_line(1)`), for
    /// the speech's next tick.
    pub mission_line: bool,
    /// `gamestate_start_side_begin`'s DJ marks for a back-country event
    /// never started, for the speech's next tick.
    pub back_country_marks: bool,
    /// A cinematic playing at the last tick (the script engine's `+0x550`
    /// not 2), whose stop (`nis_stop` `0x27BCB8`) calls
    /// `music_mountain_event_end`.
    nis_playing: bool,
    /// `music_mountain_event_end` acted: the speech's `+0x6254` cleared in
    /// its next tick.
    pub mountain_end: bool,
}

/// A call of the game's flow on the music, made after the HUD's tick in
/// the same tick ([`flow_tick`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicCall {
    /// `music_set_next_event` (`0x28F280`, the transport map's Yes): the
    /// event chosen and the one the race setup holds.
    NextEvent { event: u8, current: u8 },
    /// `music_game_event(20, 1)` (`0x28E5E8`, the transport's departure):
    /// the riders raced.
    ToMountain { riders: usize },
    /// The race setup's event changed in place (`section_event_ready`): the
    /// event, its kind and type, as the music reads them (World Circuit).
    Event { event: u8, kind: u8, event_type: u8 },
    /// `music_session_start` (`0x286FD0`, the challenge's screen before
    /// the run chosen).
    SessionStart,
    /// `music_challenge_begin` (`0x29D3F8`, a Big Challenge's start or
    /// retry chosen).
    ChallengeBegin,
    /// `music_challenge_end` (`0x29D408`) with the challenge's music kind.
    ChallengeEnd { kind: i32 },
    /// `music_challenge_fail` (`0x29D8D8`; `fe_sound` for its argument 0).
    ChallengeFail { fe_sound: bool },
    /// `sound_mission_success` (`0x29D608`)'s music.
    MissionSuccess,
    /// `gamestate_start_side_begin` (`0x234E18`) for a World Circuit
    /// back-country event the player never started: the sound object's
    /// `+0x5790` = 0, `+0x6254` and `+0x578C` = 1 (the speech's).
    BackCountryIntro,
    /// Its tick's phase 0 for event 14: `music_start_side` (`0x28CA70`),
    /// then `music_pause`.
    StartSide,
    /// State 10's enter (`gamestate_start_enter` `0x235498`): `music_resume`
    /// then `speech_stop_for_pktrans` (`0x2A4890`).
    StartEnter,
    /// `music_replay_start` (`0x28EF28`) and its stop (`0x28EFE8`): a
    /// play-back with its cameras began, or ended.
    ReplayStart,
    ReplayStop,
    /// `music_cue` (the listener's `+0x24`): the cinematics' movie as it is
    /// dropped (`nis_player_pop`: its record's cue once ended, else 0).
    Cue(i32),
    /// `music_game_event(kind, 0)` (`0x28E5E8`): a cue list's music event
    /// (`cues_keys` `0x280610`, all but 0xFF).
    GameEvent(i32),
    /// `cue_speech(0)`'s music (`0x2A1700`): with no song taking cues
    /// (`+0x530`), a race song picked and a forced kind-3 request in
    /// 10 ms.
    CueSpeechSong,
}

/// The music's view of a World Circuit event (`newrace_event_record`'s id,
/// `[0x535610]` the kind, `[0x535612]` the type, the set-up's mode 0).
fn circuit_setup(s: &mut ssx3_audio::music::Setup, event: u8, kind: u8, event_type: u8) {
    (s.setup_mode, s.game_mode, s.event_kind, s.event_type) = (0, kind, u32::from(event), event_type);
}

/// The platform PATH and the music play through, for one call.
struct Io<'a> {
    deck: &'a mut Deck,
    files: &'a mut SongFiles,
    volumes: &'a mut [u8; 2],
    shot_end: &'a mut u32,
    now: u32,
    master: f32,
    folders: &'a HashMap<usize, (PathBuf, String)>,
    songs: &'a [ssx3_audio::music::SongConfig],
    audible: bool,
}

impl RaceMusic {
    /// The current song's SEDVALUE (`music_current_sedvalue`, the DJ's
    /// song announcement).
    pub fn sed_value(&self) -> i32 {
        self.music.as_ref().map_or(-1, Music::sed_value)
    }

    /// `music_next_song` (`0x28F808`, the session overlay's Yes) on the
    /// deck as it stands; whether it changed the song (`+0x5828`).
    /// (The deck is held before the timers' table, as everywhere: the
    /// library's lock is always taken last.)
    pub fn next_song(&mut self, timers: &audio::SoundTimers, draw: &mut dyn FnMut() -> u32, mixer: &Mixer) -> bool {
        let Some(music) = self.music.as_mut() else { return false };
        let deck = self.deck.clone();
        let mut deck = deck.lock().expect("deck");
        let now = (self.ticks * 1000 / 60) as u32 + 1000;
        let master = LEVEL * f32::from(mixer.0.master()) / 127.0;
        let mut io = Io { deck: &mut deck, files: &mut self.files, volumes: &mut self.volumes, shot_end: &mut self.shot_end, now, master, folders: &self.folders, songs: &self.songs, audible: self.audible };
        let changed = music.next_song(&mut timers.table(), draw, &mut io);
        for k in std::mem::take(&mut music.started) {
            if let (true, Some(s)) = (mixer.0.scalar(ssx3_audio::mix::cat::MUSIC) > 0.0, music.songs.get(k)) {
                self.song_starts.push(ssx3_hud::song::Song { title: s.title.clone(), artist: s.artist.clone(), album: s.album.clone() });
            }
        }
        changed
    }

    /// `music_set_radio_mode` (`0x28BCA0`) in the race, on the deck as it
    /// stands.
    pub fn set_radio_mode(&mut self, mode: u32, list: u64, dj: bool, draw: &mut dyn FnMut() -> u32, mixer: &Mixer) {
        let Some(music) = self.music.as_mut() else { return };
        let deck = self.deck.clone();
        let mut deck = deck.lock().expect("deck");
        let now = (self.ticks * 1000 / 60) as u32 + 1000;
        let master = LEVEL * f32::from(mixer.0.master()) / 127.0;
        let mut io = Io { deck: &mut deck, files: &mut self.files, volumes: &mut self.volumes, shot_end: &mut self.shot_end, now, master, folders: &self.folders, songs: &self.songs, audible: self.audible };
        music.set_radio_mode(mode, list, dj, true, draw, &mut io);
    }

    /// `music_set_custom_playlist` (`0x28BFF8`) in the race: the radio's
    /// Back.
    pub fn set_custom_playlist(&mut self, list: u64, draw: &mut dyn FnMut() -> u32, mixer: &Mixer) {
        let Some(music) = self.music.as_mut() else { return };
        let deck = self.deck.clone();
        let mut deck = deck.lock().expect("deck");
        let now = (self.ticks * 1000 / 60) as u32 + 1000;
        let master = LEVEL * f32::from(mixer.0.master()) / 127.0;
        let mut io = Io { deck: &mut deck, files: &mut self.files, volumes: &mut self.volumes, shot_end: &mut self.shot_end, now, master, folders: &self.folders, songs: &self.songs, audible: self.audible };
        music.set_custom_playlist(list, true, draw, &mut io);
    }

    /// The radio's Square on an owned song (`fe_radio_answer`): that song
    /// started (`Music::play_chosen`).
    pub fn play_chosen(&mut self, song: usize, draw: &mut dyn FnMut() -> u32, mixer: &Mixer) {
        let Some(music) = self.music.as_mut() else { return };
        let deck = self.deck.clone();
        let mut deck = deck.lock().expect("deck");
        let now = (self.ticks * 1000 / 60) as u32 + 1000;
        let master = LEVEL * f32::from(mixer.0.master()) / 127.0;
        let mut io = Io { deck: &mut deck, files: &mut self.files, volumes: &mut self.volumes, shot_end: &mut self.shot_end, now, master, folders: &self.folders, songs: &self.songs, audible: self.audible };
        music.play_chosen(song, draw, &mut io);
    }

    /// The songs the radio offers ([`front_end_songs`] from the race's
    /// `MUSIC.INF`).
    pub fn radio_songs(&self) -> Vec<ssx3_hud::radio::Song> {
        let n = self.songs.iter().filter(|s| s.add_to_fe).count();
        self.songs.iter().take(n).map(|s| ssx3_hud::radio::Song { title: s.title.clone(), artist: s.artist.clone() }).collect()
    }

    /// The playlist's current song (the sound object's `+0x508`), which
    /// the radio in a race shows as playing.
    pub fn current_song(&self) -> Option<usize> {
        self.music.as_ref().map(|m| m.current)
    }

    /// The DJ timers that ran out since last asked, (kind, value), for the
    /// speech's `dj_timer_fired`.
    pub fn take_dj_timers(&mut self) -> Vec<(i32, i32)> {
        self.music.as_mut().map(|m| std::mem::take(&mut m.dj_timers)).unwrap_or_default()
    }

    /// The riders whose place-line timers ran out since last asked.
    pub fn take_place_lines(&mut self) -> Vec<i32> {
        std::mem::take(&mut self.place_lines)
    }

    /// What the music asked of the speech since last taken: the stream
    /// stopped (`speech_stop`) and the DJ's welcome (`dj_line_20e5(0, 1)`
    /// with `speech_resolve_now`), the transport's departure's; and its
    /// `+0x6258` as it stands.
    pub fn take_dj_asks(&mut self) -> (bool, bool, bool) {
        self.music.as_mut().map_or((false, false, false), |m| (std::mem::take(&mut m.dj_stop_stream), std::mem::take(&mut m.dj_welcome), m.dj_hold))
    }

    /// `music_game_event(19, 1)`'s welcome in free ride and
    /// `music_request_new_song`'s DJ marks cleared, since last asked.
    pub fn take_dj_event_asks(&mut self) -> (bool, bool) {
        self.music.as_mut().map_or((false, false), |m| (std::mem::take(&mut m.dj_end_welcome), std::mem::take(&mut m.dj_marks_cleared)))
    }

    /// The DJ flags the music raised since last taken: the zones' values
    /// (13–17) and the return to the mountain (its event, its welcome).
    pub fn take_dj_flags(&mut self) -> (Vec<i32>, Option<(i32, bool)>) {
        self.music.as_mut().map(|m| (std::mem::take(&mut m.dj_zones), m.dj_mountain.take())).unwrap_or_default()
    }

    /// Native 68's mode 3 (a person in a transport zone, `0x2A4710`):
    /// the music's mark set for 30 s.
    pub fn transport_zone(&mut self, timers: &mut ssx3_audio::timer::Timers) {
        if let Some(m) = self.music.as_mut() {
            m.transport_zone(timers);
        }
    }
}

impl Platform for Io<'_> {
    fn time_queued(&self, slot: usize) -> i32 {
        match slot {
            0 => self.deck.time_queued() as i32,
            _ => self.shot_end.saturating_sub(self.now) as i32,
        }
    }
    fn position(&self, slot: usize) -> (f32, f32) {
        if slot == 0 { self.deck.position() } else { (0.0, 0.0) }
    }
    /// The main stream (opened by `song_tick` with a queue of 2) wants data
    /// with no request but the one sounding: a second, or a lone one held
    /// before its start, is a request in state 1. (Its segments are wholly
    /// in memory, so the sounding one's rest is always buffered.) The
    /// loops are bank streams: always.
    fn wants_data(&self, slot: usize) -> bool {
        slot != 0 || self.deck.main.len() < 2 && !self.deck.main.front().is_some_and(|s| s.held)
    }
    fn queue(&mut self, slot: usize, q: Queue) -> i32 {
        if audio::log_on() {
            info!("music: slot {slot} entry {} ({} ms){}", q.sample, q.ms, if q.immediate { ", held" } else { "" });
        }
        if slot == 0 {
            let pcm = if self.audible {
                match self.files.cache.get(&q.sample) {
                    Some(p) => Some(p.clone()),
                    None => {
                        let p = self.files.part(q.sample);
                        if let Some(p) = &p {
                            self.files.cache.insert(q.sample, p.clone());
                        }
                        p
                    }
                }
            } else {
                None
            };
            let (frames, rate) = pcm.as_ref().map_or((q.ms as usize * 32, 32_000), |p| (p.frames(), p.rate));
            self.deck.main.push_back(Segment { pcm, frames, rate, held: q.immediate });
            if let Some(v) = q.volume {
                self.set_volume(0, v);
            }
            return 0;
        }
        // A bank stream plays its sample at once at the queued volume
        // (`pathx_queue`: the bank's sample offset + beat − 1).
        let sample = (q.offset & 0xFFFF) as i32 + q.beat.max(0) - 1;
        let Some(pcm) = usize::try_from(sample).ok().and_then(|s| self.files.loops.get(s).cloned().flatten()) else { return 0 };
        let gain = f32::from(q.volume.unwrap_or(self.volumes[1])) / 127.0 * self.master;
        *self.shot_end = self.now + (pcm.frames() as u64 * 1000 / u64::from(pcm.rate.max(1))) as u32;
        self.deck.shots.push(Shot { pcm, pos: 0.0, gain });
        0
    }
    fn play(&mut self, slot: usize) {
        if slot == 0
            && let Some(s) = self.deck.main.get_mut(self.deck.cur)
        {
            s.held = false;
        }
    }
    fn flush(&mut self, slot: usize) {
        if slot == 0 {
            self.deck.clear_main();
        }
    }
    fn set_volume(&mut self, slot: usize, v: u8) {
        // `pathx_set_volume` does nothing unless an ambient song plays
        // (`+0x6280`): for the playlist's songs only remembered.
        if let Some(s) = self.volumes.get_mut(slot) {
            *s = v;
        }
    }
    fn volume(&self, slot: usize) -> u8 {
        self.volumes.get(slot).copied().unwrap_or(127)
    }
    fn pause(&mut self, slot: usize, on: bool) {
        if slot == 0 {
            self.deck.paused = on;
        }
    }
}

impl Output for Io<'_> {
    fn start_song(&mut self, song: usize) {
        self.deck.clear_main();
        self.deck.fade = 0.0;
        self.deck.shots.clear();
        *self.volumes = [127, 127];
        let Some((dir, map)) = self.folders.get(&song) else { return };
        let cfg = &self.songs[song];
        let loops = if self.audible { cfg.loop_data.as_ref().map(|l| load_loops(dir, l)).unwrap_or_default() } else { Vec::new() };
        let mus = find(dir, &cfg.mus_data);
        let offsets = ssx3_formats::data::read(dir.join(map)).ok().and_then(|d| path_map::parse(&d).ok()).map(|m| m.samples.iter().map(|s| s.offset).collect()).unwrap_or_default();
        *self.files = SongFiles { mus, offsets, loops, cache: HashMap::new() };
    }
    fn stop_song(&mut self) {
        self.deck.clear_main();
    }
    fn set_main_volume(&mut self, v: u8) {
        if self.deck.fade == 0.0 {
            self.deck.gain = f32::from(v) / 127.0 * self.master;
        }
    }
    fn fade_main(&mut self, secs: f32) {
        // Per sample of the EE's mix, where the main voice is mixed.
        self.deck.fade = -self.deck.gain / (secs.max(0.001) * ssx3_audio::eemix::MIX_RATE as f32);
    }
    fn set_paused(&mut self, on: bool) {
        self.deck.paused = on;
    }
}

/// A loop bank's samples by slot (`<name>.bnk` and its WAVs).
fn load_loops(dir: &Path, name: &str) -> Vec<Option<Arc<Pcm>>> {
    let Some(data) = find(dir, name).and_then(|p| ssx3_formats::data::read(p).ok()) else { return Vec::new() };
    let Ok(bank) = Bank::parse(&data) else { return Vec::new() };
    // Each slot's sound: its first region's samples, played through once.
    let first = |s: &Option<ssx3_formats::ea_audio::Patch>| {
        let r = s.as_ref()?.regions.first()?;
        Pcm::from_sound(ssx3_formats::ea_codec::decode_bank(&data, &r.stream).ok()?, None).map(Arc::new)
    };
    bank.slots.iter().map(first).collect()
}

/// A file in `dir` by name, whatever its case.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    ssx3_formats::data::read_dir(dir).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)).map(|e| e.path())
}

/// The sound object's music (`Music`), which the game makes at boot and
/// keeps through the front end and every race (its intensity, its loop
/// pick, its last race song …): held here between them, taken by the race's
/// load and the front end's enter and given back as they are left.
#[derive(Resource, Default)]
pub(crate) struct MusicObject(Option<Music>);

/// The race left: its music kept for the next front end or race.
fn keep_race_music(music: Option<ResMut<RaceMusic>>, mut kept: ResMut<MusicObject>) {
    if let Some(m) = music.and_then(|mut m| m.music.take()) {
        kept.0 = Some(m);
    }
}

pub struct RaceMusicPlugin;

impl Plugin for RaceMusicPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MusicObject>()
            .add_systems(crate::world::RaceLoadAudio, load)
            .add_systems(OnExit(crate::mode::AppState::Race), keep_race_music.before(crate::mode::leave_race))
            .add_systems(FixedUpdate, (tick.after(crate::audio::ride_sound::tick).before(crate::ui::hud::race_posts), flow_tick.after(crate::ui::hud::race_posts)))
            .add_systems(OnEnter(crate::mode::AppState::FrontEnd), fe_enter.after(crate::audio::fe_enter))
            .add_systems(OnExit(crate::mode::AppState::FrontEnd), fe_leave)
            .add_systems(Update, fe_tick.after(crate::ui::frontend::FrontendTick).run_if(in_state(crate::mode::AppState::FrontEnd)));
    }
}

/// The songs the front end's radio offers (`fe_radio_new`: the sound
/// object's `+0x504`, the music's ADDTOFE count, `+0x3EC`): `MUSIC.INF`'s
/// first that many songs' titles and artists.
pub fn front_end_songs(args: &Args) -> Vec<ssx3_hud::radio::Song> {
    let songs = ssx3_audio::music::load_songs(&audio::config(args, "MUSIC.INF"));
    let n = songs.iter().filter(|s| s.add_to_fe).count();
    songs.into_iter().take(n).map(|s| ssx3_hud::radio::Song { title: s.title, artist: s.artist }).collect()
}

/// Reads `MUSIC.INF`, `PLAYLIST.INF` and every song's map, and starts the
/// deck's stream.
fn load(mut commands: Commands, args: Res<Args>, library: Res<crate::audio::library::Library>, mut kept: ResMut<MusicObject>) {
    let (opened, songs, folders, audible) = open(&args);
    // The sound object's music lives from boot: the one the last front end
    // or race left, else a new one.
    let music = kept.0.take().or(opened);
    let deck = Arc::new(Mutex::new(Deck::default()));
    // The deck's voices into the EE mix, the last race's let go.
    library.set_stream(crate::audio::library::StreamKind::RaceMusic, Some(deck.clone() as crate::audio::library::Stream));
    commands.insert_race_resource(RaceMusic {
        music,
        songs,
        deck,
        files: SongFiles::default(),
        folders,
        volumes: [127, 127],
        shot_end: 0,
        audible,
        ticks: 0,
        frame_seen: 0,
        entered: false,
        crashed: 0,
        resetting: 0,
        finished: false,
        zone: (-1, -1),
        mix_zone: -1,
        ambience: -1,
        place_lines: Vec::new(),
        wind: None,
        song_starts: Vec::new(),
        calls: Vec::new(),
        blocked: false,
        session_dj: false,
        session_tick: None,
        mission_line: false,
        back_country_marks: false,
        nis_playing: false,
        mountain_end: false,
    });
}

/// The music (`MUSIC.INF`, `PLAYLIST.INF` and every song's map), its songs,
/// each song's folder and map name, and whether the music is audible.
#[allow(clippy::type_complexity)]
fn open(args: &Args) -> (Option<Music>, Vec<ssx3_audio::music::SongConfig>, HashMap<usize, (PathBuf, String)>, bool) {
    let extracted = audio::extracted(args).to_path_buf();
    let music_inf = audio::config(args, "MUSIC.INF");
    let playlist_inf = audio::config(args, "PLAYLIST.INF");
    let dirs = ["DATA/AUDIO/MUSIC.BIG/data/audio", "DATA/AUDIO/MUSIC2.BIG/data/audio"].map(|d| extracted.join(d));
    let songs = ssx3_audio::music::load_songs(&music_inf);
    let mut maps = HashMap::new();
    let mut folders = HashMap::new();
    for (i, s) in songs.iter().enumerate() {
        let Some(path) = dirs.iter().find_map(|d| find(d, &s.path_data)) else { continue };
        let Some(map) = ssx3_formats::data::read(&path).ok().and_then(|d| path_map::parse(&d).ok()) else { continue };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        folders.insert(i, (path.parent().map(Path::to_path_buf).unwrap_or_default(), name));
        maps.insert(i, map);
    }
    let audible = args.screenshot.is_none() && !folders.is_empty();
    let music = (!songs.is_empty()).then(|| Music::new(&music_inf, &playlist_inf, maps, Setup::default()));
    let songs = music.as_ref().map(|m| m.songs.clone()).unwrap_or_default();
    info!("music: {} songs, {} maps{}", songs.len(), folders.len(), if audible { "" } else { " (silent: no music or no output)" });
    (music, songs, folders, audible)
}

/// The front end's music (`audio_fe_enter` `0x285CD8` to `audio_fe_leave`
/// `0x285F28`): the sound object's player with `charsel`, cued by the
/// states' screens, on a deck of its own.
#[derive(Resource)]
pub struct FeMusic {
    music: Option<Music>,
    songs: Vec<ssx3_audio::music::SongConfig>,
    deck: Arc<Mutex<Deck>>,
    files: SongFiles,
    folders: HashMap<usize, (PathBuf, String)>,
    volumes: [u8; 2],
    shot_end: u32,
    audible: bool,
    /// PATH's clock: the front end's ticks since its enter, and the last
    /// of them run.
    ticks: u64,
    seen: u32,
    /// The music paused for a movie (`femodule_tick`'s, or the movie
    /// player's: `fe_movie_play` `0x1D2630` to `fe_movie_finish`
    /// `0x1D2680`).
    paused: bool,
    pub video: bool,
    /// The radio mode as the front end entered (`+0x6090`).
    radio_at_enter: u32,
}

/// `audio_fe_enter`'s music: `charsel` started, its tag 0x12D, the last
/// screen 10. (The last enter's deck, faded out as it left, let go.)
#[allow(clippy::too_many_arguments)]
fn fe_enter(mut commands: Commands, args: Res<Args>, library: Res<crate::audio::library::Library>, mut clock: ResMut<crate::rand_clock::RandClock>, mixer: Res<Mixer>, career: Res<crate::save::Career>, mut kept: ResMut<MusicObject>) {
    library.set_stream(crate::audio::library::StreamKind::FeMusic, None);
    let (opened, songs, folders, audible) = open(&args);
    let music = kept.0.take().or(opened);
    let Some(mut music) = music else {
        commands.remove_resource::<FeMusic>();
        return;
    };
    let deck = Arc::new(Mutex::new(Deck::default()));
    library.set_stream(crate::audio::library::StreamKind::FeMusic, Some(deck.clone() as crate::audio::library::Stream));
    let mut fe = FeMusic { music: None, songs, deck, files: SongFiles::default(), folders, volumes: [127, 127], shot_end: 0, audible, ticks: 0, seen: 0, paused: false, video: false, radio_at_enter: career.radio_mode };
    {
        let deck = fe.deck.clone();
        let mut deck = deck.lock().expect("deck");
        let mut io = fe.io(&mut deck, LEVEL * f32::from(mixer.0.master()) / 127.0);
        music.fe_enter(&mut || clock.draw(), &mut io);
    }
    fe.music = Some(music);
    commands.insert_resource(fe);
}

/// `audio_fe_leave`'s music: stopped with the radio off (mode 2, now or as
/// the front end entered), else
/// faded out over 1 s (the deck plays the fade out as the race loads).
fn fe_leave(fe: Option<ResMut<FeMusic>>, career: Res<crate::save::Career>, mixer: Res<Mixer>, mut kept: ResMut<MusicObject>) {
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    let deck = fe.deck.clone();
    let mut deck = deck.lock().expect("deck");
    let Some(mut music) = fe.music.take() else { return };
    let off = career.radio_mode == 2 || fe.radio_at_enter == 2;
    let mut io = fe.io(&mut deck, LEVEL * f32::from(mixer.0.master()) / 127.0);
    music.fe_leave(off, &mut io);
    // Kept for what comes next (the deck plays the fade out on its own).
    kept.0 = Some(music);
}

impl FeMusic {
    /// `music_preview` (`0x2B46A0`) on the song.
    pub fn preview(&mut self, song: usize) {
        if let Some(m) = self.music.as_mut() {
            m.preview(song);
        }
    }

    /// `music_event` (the listener's `+0x1C`, `0x28F050`).
    pub fn event(&mut self, n: i32) {
        if let Some(m) = self.music.as_mut() {
            m.event(n);
        }
    }

    fn io<'a>(&'a mut self, deck: &'a mut Deck, master: f32) -> Io<'a> {
        let now = (self.ticks * 1000 / 60) as u32 + 1000;
        Io { deck, files: &mut self.files, volumes: &mut self.volumes, shot_end: &mut self.shot_end, now, master, folders: &self.folders, songs: &self.songs, audible: self.audible }
    }
}

/// The front end's music each frame, after its tick: the movies' pause
/// (`femodule_tick`: paused as a movie starts, resumed once none is
/// pending), the screens' cues (`fe_music_screen`), PATH's service on the
/// front end's ticks, then the audio frame (the front end's draw calls
/// `audio_tick` once a drawn frame: the song's tick and the mix's ramps).
fn fe_tick(fe: Option<ResMut<crate::ui::frontend::Fe>>, music: Option<ResMut<FeMusic>>, mut mixer: ResMut<Mixer>) {
    let (Some(mut fe), Some(mut m)) = (fe, music) else { return };
    let m = &mut *m;
    let deck = m.deck.clone();
    let mut deck = deck.lock().expect("deck");
    let Some(mut music) = m.music.take() else { return };
    let master = LEVEL * f32::from(mixer.0.master()) / 127.0;
    let paused = fe.movie_covers() || m.video;
    if paused != m.paused {
        m.paused = paused;
        let mut io = m.io(&mut deck, master);
        music.set_paused(paused, &mut io);
    }
    for screen in fe.fe.take_music_screens() {
        music.fe_screen(screen);
    }
    let ticks = fe.ticks;
    while m.seen < ticks {
        m.seen += 1;
        m.ticks += 1;
        let main = m.ticks % 5 == 0;
        let mut io = m.io(&mut deck, master);
        if main {
            music.service(io.now, Pass::Main, &mut io);
        }
        music.service(io.now, Pass::Driver, &mut io);
    }
    let mut io = m.io(&mut deck, master);
    music.fe_frame(&mut mixer.0, &mut io);
    music.started.clear();
    if audio::log_on() {
        for l in music.log.drain(..) {
            info!("front end music: {l}");
        }
    } else {
        music.log.clear();
    }
    m.music = Some(music);
}

/// Each race tick, after the sounds: the race's enter, its music events,
/// the music zones, PATH's service and the timers ([`flow_tick`] makes the
/// flow's calls and the audio frame after the HUD's tick).
#[allow(clippy::too_many_arguments)]
pub(crate) fn tick(
    ride: Option<Res<Ride>>,
    rm: Option<ResMut<RaceMusic>>,
    speech: Option<Res<crate::audio::speech::RaceSpeech>>,
    mut mixer: ResMut<Mixer>,
    frame: Res<audio::AudioFrame>,
    mut timers: ResMut<audio::SoundTimers>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
    (career, setup): (Res<crate::save::Career>, Option<Res<crate::mode::RaceSetup>>),
) {
    let Some(ride) = ride else { return };
    let timers = &mut *timers;
    let Some(mut rm) = rm.filter(|rm| rm.music.is_some()) else {
        // Without the music's data the library's thread ends the music's
        // timers as they come due (`TimerView::present` false).
        timers.library().lock().core.take_posts().for_each(drop);
        return;
    };
    let rm = &mut *rm;
    let Some(music) = rm.music.as_mut() else { return };
    music.blocked = rm.blocked;
    let Some(you) = ride.yours() else { return };
    // Whether channel 0's segment is the DJ's (`speech_is_riders(10)`), as
    // the speech last played it.
    music.dj_speaking = speech.as_ref().is_some_and(|s| s.dj_speaking());
    // The DJ's first-banter mark (`+0x5790`), as the speech last left it.
    if let Some(mark) = speech.as_ref().and_then(|s| s.dj_banter_mark()) {
        music.dj_banter_mark = mark;
    }
    // The speech's `+0x6254` and `+0x578C`, which an event's end reads.
    if let Some((mountain, bc_intro)) = speech.as_ref().and_then(|s| s.dj_event_marks()) {
        (music.dj_mountain_mark, music.dj_bc_intro) = (mountain, bc_intro);
    }
    let deck = rm.deck.clone();
    let mut deck = deck.lock().expect("deck");
    // PATH's clock from the 60 Hz timer (count × 1000 / 60), which has run
    // since boot: never 0, which means "none" to a held start.
    let now = (rm.ticks * 1000 / 60) as u32 + 1000;
    let master = LEVEL * f32::from(mixer.0.master()) / 127.0;
    let mut io = Io { deck: &mut deck, files: &mut rm.files, volumes: &mut rm.volumes, shot_end: &mut rm.shot_end, now, master, folders: &rm.folders, songs: &rm.songs, audible: rm.audible };
    let mut draw = || clock.draw();
    // The race's enter (`audio_race_enter`): a song picked and started (a
    // new race, a new enter, after the last one's leave).
    if ride.is_added() {
        if rm.entered {
            music.race_leave(&mut io);
            timers.table().clear();
        }
        rm.entered = false;
        rm.finished = false;
        // The event's kind, id and type for the song's category, the cues
        // and the hub (`music_event_category`, `audio_rider_finish`).
        music.setup = ride.audio_setup();
        // World Circuit's event as the music reads it (a trick event's
        // handler gives its own).
        if ride.trick.is_none()
            && let Some(s) = setup.as_deref()
            && s.mode() == 0
            && let Some((event, kind, ty)) = s.event()
        {
            circuit_setup(&mut music.setup, event, kind, ty);
        }
        // The sound object's radio mode as the session left it (the music
        // is made anew for each race here, the game's lives on): its list
        // and DJ as `music_set_radio_mode` sets them, no song yet.
        if career.radio_mode != 0 {
            let list = career.character_radio(you.board.character).1;
            music.set_radio_mode(career.radio_mode, list, career.options >> 17 & 1 != 0, false, &mut draw, &mut io);
        }
        // `audio_race_enter`'s first-time flags (`+0x579C`, the backend's
        // `player_event_new` for each event, outside split screen): the
        // events the player's character never started.
        let done = career.events_done(you.board.character);
        music.first_visit = std::array::from_fn(|k| done & (1 << k) == 0);
    }
    if !rm.entered {
        rm.entered = true;
        music.race_enter(&mut draw, &mut io);
    }
    // The countdown's counts (`RaceEvents::countdown`), as `ride_sound`
    // hears them: Go, then the count 0 with it.
    if ride.last.started {
        music.go(&mut io);
    }
    if let Some(c) = ride.last.countdown {
        music.countdown(i32::from(c), &mut draw, &mut io);
    }
    // Your finish (`audio_rider_finish`), a crash begun
    // (`crowd_crash_reaction`) and a reset to the course (`0x299F48`).
    if ride.last.finished.contains(&0) && !rm.finished {
        rm.finished = true;
        music.rider_finish(ride.heats_to_go());
    }
    // The music's rider, `sound_focus_rider(−1)`: with two players the one
    // in the better place.
    let focus = ride.sound_focus(rm.blocked);
    let you = &ride.race.racers[focus];
    // A crash begun by any local human (`crowd_crash_reaction` `0x295F18`
    // restarts the ramp for the focus of the rider's own view, itself); a
    // reset of the focused rider (`sound_reset_to_path` `0x299F48`).
    let bits = |f: &dyn Fn(&ssx3_race::race::Racer) -> bool| ride.locals().filter(|&k| ride.race.racers.get(k).is_some_and(f)).fold(0u32, |m, k| m | 1 << (k & 31));
    let crashed = bits(&|r| r.board.crash.is_some());
    let resetting = bits(&|r| r.board.reset.is_some());
    if crashed & !rm.crashed != 0 || resetting & !rm.resetting & 1 << (focus & 31) != 0 {
        music.intensity_restart();
    }
    (rm.crashed, rm.resetting) = (crashed, resetting);
    // The music and mix zones under the focused rider (`music_zone_rider_tick`, the
    // rider's phase 10, `wp_query_at` with no blend: these records' rate 0
    // snaps every answer, so a restart of the queries changes nothing for
    // them): the WorldPainter gp+0x788's record of the query's type at your
    // (x, y); one of another type leaves the object as it was; no block, no
    // layer or no record, the defaults (−1). Both are asked and handed on
    // only in a radio mode that takes cues (`music_mode_allows_cues`).
    if music.setup.allows_cues() {
        let (x, y) = (you.board.pos.x, you.board.pos.y);
        let painter = ride.painters.get(&ride.race.painter.location);
        let under = |kind: usize| -> Option<Option<&ssx3_formats::world::painter::Record>> {
            let r = painter?.layer(kind)?.record(x, y)?;
            Some((r.kind as usize == kind).then_some(r))
        };
        rm.zone = match under(setting::MUSIC) {
            None => (-1, -1),
            Some(Some(r)) => (r.int(1).unwrap_or(-1), r.int(2).unwrap_or(-1)),
            Some(None) => rm.zone,
        };
        rm.mix_zone = match under(setting::MIX) {
            None => -1,
            Some(Some(r)) => r.int(1).unwrap_or(-1),
            Some(None) => rm.mix_zone,
        };
        music.zone(rm.zone.0, rm.zone.1, &mut timers.table(), &mut draw, &mut io);
        // `mix_apply` takes a negative index as 0.
        mixer.0.apply(rm.mix_zone);
    }
    // The Ambience layer, asked the same way, only in radio mode 2
    // (`music_ambient_mode` `0x289710`): `music_zone_ambience`.
    if music.setup.radio_mode == 2 {
        let (x, y) = (you.board.pos.x, you.board.pos.y);
        let painter = ride.painters.get(&ride.race.painter.location);
        rm.ambience = match painter.and_then(|p| p.layer(setting::AMBIENCE)).and_then(|l| l.record(x, y)) {
            None => -1,
            Some(r) if r.kind as usize == setting::AMBIENCE => r.int(1).unwrap_or(-1),
            Some(_) => rm.ambience,
        };
        music.zone_ambience(rm.ambience, &mut draw, &mut io);
    }
    // PATH's passes.
    rm.ticks += 1;
    let now = (rm.ticks * 1000 / 60) as u32 + 1000;
    io.now = now;
    if rm.ticks % 5 == 0 {
        music.service(now, Pass::Main, &mut io);
    }
    music.service(now, Pass::Driver, &mut io);
    // `audio_pause`'s `music_pause` (`0x2B3798`), and the audio's own
    // pause flag (the intensity's hold).
    if frame.change() == Some(audio::PauseChange::Pause) {
        music.set_paused(true, &mut io);
        music.set_audio_paused(true);
    }
    // What the shared timers' calls made on the library's thread since the
    // last tick (its passes, at their own moments: the riding one-shots
    // played there) left the music: its calls' effects taken up here, the
    // place lines handed on.
    let posts: Vec<Post> = timers.library().lock().core.take_posts().collect();
    for p in posts {
        match p {
            Post::Music(p) => music.timer_post(p, &mut timers.table(), &mut draw, &mut io),
            Post::PlaceLine(r) => rm.place_lines.push(r),
        }
    }
    publish_view(timers, music);
}

/// The music as the library's thread decides its timers' calls on it
/// (`ssx3_audio::music::timer_call`), as this tick leaves it.
fn publish_view(timers: &audio::SoundTimers, music: &Music) {
    timers.library().lock().core.view = music.timer_view();
}

/// After the HUD's tick (`crate::ui::hud::tick`, the state step) and the
/// script engine's (`crate::ui::hud::engine`), before the world (`crate::ride`'s
/// race tick): the calls on the music made there, as the game's make them
/// before its world. Before the race's enter (its first tick, in [`tick`])
/// they wait for [`flow_tick`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn flow_calls(
    ride: Option<Res<Ride>>,
    rm: Option<ResMut<RaceMusic>>,
    mixer: ResMut<Mixer>,
    audio: Audio,
    frame: Res<audio::AudioFrame>,
    timers: ResMut<audio::SoundTimers>,
    clock: ResMut<crate::rand_clock::RandClock>,
    career: Res<crate::save::Career>,
    sounds: ResMut<crate::audio::ride_sound::RideSounds>,
) {
    if rm.as_ref().is_some_and(|rm| rm.entered) && ride.as_ref().is_some_and(|r| !r.is_added()) {
        flow_step(true, ride, rm, mixer, audio, frame, timers, clock, career, sounds);
    }
}

/// After the race's posts (`crate::ui::hud::race_posts`): the calls left (the
/// missions', and the flow's before the race's enter); a cinematic's stop (`nis_stop`, in the engine's tick);
/// then the audio frame, if the draw runs one after this tick, and what it
/// leaves (the big air's wind, the songs started).
#[allow(clippy::too_many_arguments)]
pub(crate) fn flow_tick(
    ride: Option<Res<Ride>>,
    rm: Option<ResMut<RaceMusic>>,
    mixer: ResMut<Mixer>,
    audio: Audio,
    frame: Res<audio::AudioFrame>,
    timers: ResMut<audio::SoundTimers>,
    clock: ResMut<crate::rand_clock::RandClock>,
    career: Res<crate::save::Career>,
    sounds: ResMut<crate::audio::ride_sound::RideSounds>,
) {
    flow_step(false, ride, rm, mixer, audio, frame, timers, clock, career, sounds);
}

/// [`flow_calls`] (`calls_only`) and [`flow_tick`].
#[allow(clippy::too_many_arguments)]
fn flow_step(
    calls_only: bool,
    ride: Option<Res<Ride>>,
    rm: Option<ResMut<RaceMusic>>,
    mut mixer: ResMut<Mixer>,
    mut audio: Audio,
    frame: Res<audio::AudioFrame>,
    mut timers: ResMut<audio::SoundTimers>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
    career: Res<crate::save::Career>,
    mut sounds: ResMut<crate::audio::ride_sound::RideSounds>,
) {
    let (Some(ride), Some(mut rm)) = (ride, rm.filter(|rm| rm.music.is_some())) else { return };
    let rm = &mut *rm;
    let Some(music) = rm.music.as_mut() else { return };
    music.blocked = rm.blocked;
    if ride.yours().is_none() {
        return;
    }
    let timers = &mut *timers;
    let deck = rm.deck.clone();
    let mut deck = deck.lock().expect("deck");
    let now = (rm.ticks * 1000 / 60) as u32 + 1000;
    let master = LEVEL * f32::from(mixer.0.master()) / 127.0;
    let mut io = Io { deck: &mut deck, files: &mut rm.files, volumes: &mut rm.volumes, shot_end: &mut rm.shot_end, now, master, folders: &rm.folders, songs: &rm.songs, audible: rm.audible };
    let mut draw = || clock.draw();
    // The flow's calls (the transport's).
    for c in std::mem::take(&mut rm.calls) {
        match c {
            MusicCall::NextEvent { event, current } => music.set_next_event(i32::from(event), i32::from(current), &mut timers.table(), &mut draw),
            MusicCall::ToMountain { riders } => music.to_mountain(riders, &mut timers.table(), &mut draw, &mut io),
            MusicCall::Event { event, kind, event_type } => circuit_setup(&mut music.setup, event, kind, event_type),
            MusicCall::SessionStart => {
                // First the riders' tick kept (`+0x582C`).
                rm.session_tick = Some(ride.race.tick);
                if music.session_start(&mut draw, &mut io) {
                    rm.session_dj = true;
                }
            }
            // The challenge's end stops the sound's first rider's tumble
            // loops and the trick loop (`sound_tumble_slide_stop`,
            // `sound_tumble_roll_stop`, `sound_trick_loop_stop`) before
            // its music; the failure, when it acts, plays `fe_sound(14)`
            // (MAIN 18, mix 5) for its 0 and stops them too.
            MusicCall::ChallengeBegin => music.challenge_begin(),
            MusicCall::ChallengeEnd { kind } => {
                sounds.departure_stops();
                music.challenge_end(kind, &mut timers.table(), &mut draw, &mut io);
            }
            MusicCall::ChallengeFail { fe_sound } => {
                if music.challenge_fail() {
                    if fe_sound {
                        audio.play_unplaced(audio::bank::MAIN, 18, &mixer, ssx3_audio::mix::cat::EFFECTS, 0, 127, 1.0);
                    }
                    sounds.departure_stops();
                }
            }
            MusicCall::MissionSuccess => music.mission_success(),
            MusicCall::BackCountryIntro => rm.back_country_marks = true,
            MusicCall::StartSide => {
                music.start_side(&mut draw, &mut io);
                music.set_paused(true, &mut io);
            }
            MusicCall::StartEnter => {
                music.set_paused(false, &mut io);
                music.stop_for_pktrans();
            }
            MusicCall::ReplayStart => music.replay_start(&mut timers.table()),
            MusicCall::ReplayStop => music.replay_stop(&mut io),
            MusicCall::Cue(n) => music.cue(n),
            MusicCall::CueSpeechSong => music.cue_speech_song(&mut timers.table(), &mut draw),
            MusicCall::GameEvent(kind) => music.game_event(kind, false, ride.race.racers.len(), &mut timers.table(), &mut draw, &mut io),
        }
    }
    if calls_only {
        return;
    }
    // A cinematic stopped (`nis_stop` `0x27BCB8`, in the race's last
    // tick): `music_mountain_event_end`, the speech's `+0x6254` cleared.
    let nis = ride.cine.nis.playing;
    if rm.nis_playing && !nis && music.mountain_event_end(ride.race.racers.len(), &mut timers.table(), &mut draw, &mut io) {
        rm.mountain_end = true;
    }
    rm.nis_playing = nis;
    // The audio frame, if one follows this tick; in it, after the music's
    // part, `audio_resume`'s `music_resume` (`0x2B37C0`).
    // `music_air_tick` and `music_intensity_tick` ask the focused rider
    // (`sound_focus_rider(−1)`: with two players the one in the better
    // place), the latter its class each frame (`sound_rider_level_class`:
    // its character's stats in the career).
    let you = &ride.race.racers[ride.sound_focus(rm.blocked)];
    let focus = focus(you);
    music.level_class = ssx3_audio::music::level_class(career.stats(you.board.character).average_level());
    if frame.take(&mut rm.frame_seen).is_some() {
        music.frame(&focus, &mut mixer.0, &mut draw, &mut io);
        if frame.change() == Some(audio::PauseChange::Resume) {
            music.set_paused(false, &mut io);
            music.set_audio_paused(false);
        }
    }
    // The wind of big air (`sound_wind_start`: MAIN 32, its own scalar).
    // Its level the scalar × 127, sent as the sound object sends one.
    let wind = audio::Gain { scalar: music.wind, master: mixer.0.master() };
    match (&rm.wind, music.wind_on) {
        (None, true) => rm.wind = audio.play(audio::bank::MAIN, 32, wind, 127, 0.0, 1.0),
        // Its level as the voice manager's tick sends it (none while paused).
        (Some(v), true) => {
            if frame.voices() {
                v.send(wind.level(127), 0.0);
            }
        }
        (Some(v), false) => {
            v.stop();
            rm.wind = None;
        }
        (None, false) => {}
    }
    if audio::log_on() {
        for l in music.log.drain(..) {
            info!("music: {l}");
        }
        if rm.ticks % 300 == 0 {
            info!("music: tick {} intensity {:?} node {} queued {:.0} ms", rm.ticks, music.intensity(), music.node(), io.deck.time_queued());
        }
    } else {
        music.log.clear();
    }
    // Each song started (`music_play_named`, `0x28F1A0`): the HUD's message
    // 5 while the music category's scalar (`sound_category_scalar`,
    // `0x287658`) is above 0, kept for the HUD's tick.
    for k in std::mem::take(&mut music.started) {
        if let (true, Some(s)) = (mixer.0.scalar(ssx3_audio::mix::cat::MUSIC) > 0.0, music.songs.get(k)) {
            rm.song_starts.push(ssx3_hud::song::Song { title: s.title.clone(), artist: s.artist.clone(), album: s.album.clone() });
        }
    }
    publish_view(timers, music);
}

/// Your rider as the big-air code reads it: the landing predictor's status
/// and times (the landing's, now's and the highest point's).
fn focus(r: &ssx3_race::race::Racer) -> Focus {
    let b = &r.board;
    let p = &b.landing.predictor;
    Focus { air: b.physics_mode() == Mode::Air, predictor: p.status, landing: p.time, now: p.now, apex: p.apex }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stereo 32 kHz segment of `n` frames, each sample 1000.
    fn seg(n: usize, held: bool) -> Segment {
        let mut b = b"RIFF".to_vec();
        let data: Vec<u8> = (0..n * 2).flat_map(|_| 1000i16.to_le_bytes()).collect();
        b.extend(((36 + data.len()) as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 2, 0]);
        b.extend(32_000u32.to_le_bytes());
        b.extend((32_000u32 * 4).to_le_bytes());
        b.extend([4, 0, 16, 0]);
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        let pcm = Arc::new(Pcm::from_wav(&b, None).unwrap());
        Segment { frames: pcm.frames(), rate: pcm.rate, pcm: Some(pcm), held }
    }

    /// One service pass's block of the EE mix from the deck.
    fn block(d: &mut Deck) -> Vec<[f32; 2]> {
        let mut out = [[0.0; 2]; crate::audio::library::BLOCK];
        crate::audio::library::EeStream::mix(d, &mut out);
        out.to_vec()
    }

    /// Segments play back to back; a held one waits for its start; the
    /// time queued counts down with what the library posts played; no gap
    /// at the joins; a part leaves the queue with its post.
    #[test]
    fn the_deck_plays_back_to_back() {
        let mut d = Deck { gain: 1.0, ..Deck::default() };
        d.main.push_back(seg(3200, true));
        d.main.push_back(seg(3200, false));
        assert!((d.time_queued() - 200.0).abs() < 0.01);
        let out = block(&mut d);
        assert!((d.time_queued() - 200.0).abs() < 0.01, "held: nothing moves");
        assert!(out.iter().all(|s| *s == [0.0; 2]));
        d.main[0].held = false;
        // The first part starts the voice at the library's next pass: a
        // pass's block, 384 samples of the EE's mix, 341.25 of the part's
        // (58,240 / 65,536 a step), which the library learns at the next
        // pass with the resampler's four ahead.
        block(&mut d);
        assert_eq!(d.pos, 341.25);
        assert!((d.time_queued() - 200.0).abs() < 0.01, "not posted yet");
        block(&mut d);
        assert!((d.time_queued() - (200.0 - 345.0 / 32.0)).abs() < 1e-3, "{}", d.time_queued());
        // Fifteen blocks more: into the second segment, sounding throughout,
        // the first gone with the post of its last samples.
        let out: Vec<[f32; 2]> = (0..15).flat_map(|_| block(&mut d)).collect();
        assert_eq!(d.main.len(), 1);
        assert!(out.iter().all(|s| *s == [1000.0 / 32768.0; 2]));
        let (el, left) = d.position();
        assert!((d.time_queued() - 29.25).abs() < 1e-3, "{}", d.time_queued());
        assert!((el - 70.75).abs() < 1e-3 && (left - 29.25).abs() < 1e-3, "{el} {left}");
    }

    /// A part mixed to its end stays the stream's request (it wants no data
    /// yet) until the pass that posts its last samples played.
    #[test]
    fn a_part_ends_with_its_post() {
        let mut d = Deck { gain: 1.0, ..Deck::default() };
        d.main.extend([seg(400, false), seg(4000, false)]);
        // 768 samples at 0.8887: 682.5 of the parts', the first's 400 and
        // 282.5 of the second's; the pass between knew 345.
        block(&mut d);
        block(&mut d);
        assert_eq!((d.cur, d.main.len()), (1, 2));
        assert!(d.played() < 400.0);
        // The next pass posts 686.5: the first part is over.
        block(&mut d);
        assert_eq!((d.cur, d.main.len()), (0, 1));
    }

    /// With `hi-fi-audio`'s block (512 frames at the output's 48 kHz) the
    /// deck stands where the EE mix's block (384 at 36 kHz) leaves it at
    /// every pass, the parts posted alike; a constant part comes through at
    /// its level.
    #[test]
    fn hi_fi_keeps_the_passes_positions() {
        let k = ssx3_mods::hi_fi_audio::Kernel::new(32);
        let deck = || {
            let mut d = Deck { gain: 1.0, ..Deck::default() };
            d.main.extend([seg(400, false), seg(4000, false)]);
            d
        };
        let (mut a, mut b) = (deck(), deck());
        for pass in 0..6 {
            block(&mut a);
            let mut out = [[0.0; 2]; crate::audio::library::PASS];
            crate::audio::library::EeStream::mix_fine(&mut b, &mut out, &k);
            assert_eq!((a.pos, a.cur, a.main.len(), a.known), (b.pos, b.cur, b.main.len(), b.known), "pass {pass}");
            if pass >= 2 {
                assert!(out.iter().all(|s| (s[0] - 1000.0 / 32768.0).abs() < 1e-6), "pass {pass}");
            }
        }
    }

    /// A music excerpt through the library's service offline: the map
    /// select's first six parts (32 kHz, six channels) decoded from its
    /// `.mus` on the main stream, ten seconds of the output when the dump
    /// has them; each part checked against the WAV `ssx3-extract audio`
    /// writes (vgmstream's) when that is there. With `SSX3_RENDER` set to a folder it is written there
    /// (`music.wav`).
    #[test]
    fn a_music_excerpt_renders() {
        let root = std::env::var_os("SSX3_EXTRACTED").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        let dir = root.join("DATA/AUDIO/MUSIC.BIG/data/audio");
        let Some(map) = ssx3_formats::data::read(dir.join("mapsel.mpf")).ok().and_then(|d| path_map::parse(&d).ok()) else { return };
        let files = SongFiles { mus: Some(dir.join("mapsel.mus")), offsets: map.samples.iter().map(|s| s.offset).collect(), ..SongFiles::default() };
        let parts: Vec<Arc<Pcm>> = (0..6).filter_map(|k| files.part(k)).collect();
        if parts.len() < 6 {
            return;
        }
        for (k, p) in parts.iter().enumerate() {
            if let Some(w) = ssx3_formats::data::read(dir.join(format!("mapsel.mpf.{}.wav", k + 1))).ok().and_then(|b| Pcm::from_wav(&b, None)) {
                assert_eq!((p.channels(), p.rate, p.frames()), (w.channels(), w.rate, w.frames()), "part {k}");
                assert!((0..p.frames()).all(|i| (0..p.channels()).all(|c| p.at(i, c) == w.at(i, c))), "part {k}");
            }
        }
        let parts: Vec<Segment> = parts.into_iter().map(|p| Segment { frames: p.frames(), rate: p.rate, pcm: Some(p), held: false }).collect();
        let deck = Deck { gain: 1.0, main: parts.into(), ..Deck::default() };
        let lib = crate::audio::library::Library::default();
        lib.set_fine(std::env::var("SSX3_RENDER_FINE").ok().and_then(|t| t.parse().ok()));
        lib.set_stream(crate::audio::library::StreamKind::FeMusic, Some(Arc::new(Mutex::new(deck)) as crate::audio::library::Stream));
        let mut service = crate::audio::library::Service::offline(&lib);
        let out: Vec<f32> = (0..crate::audio::OUT_RATE * 10).flat_map(|_| service.frame()).collect();
        let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.05, "peak {peak}");
        if let Some(dir) = std::env::var_os("SSX3_RENDER").map(PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("music.wav"), crate::audio::tests::wav_stereo(&out)).unwrap();
        }
    }
}
