//! The in-game cinematics, "NIS" (`docs/code/nis.md`): the script engine's
//! two players (`NISLists`, `+0x54C`), each a queue of situations played
//! one after another; a script running as a sequence of objects whose
//! tracks the game's objects read (`0x2742E8`–`0x274EC8`); the director that
//! cuts and blends between two script cameras (the player block's
//! `0x281220`, `0x2813C8`); the cameras themselves (`ScriptObjCam`, the
//! manual and target kinds, `cam_scriptman_compute`,
//! `cam_scripttarget_compute`); and the cue list (`0x280610`).
//!
//! Frames are the game's ticks: a sequence runs at 1 a tick (`0x274240`).
//! What the game must do in answer (the HUD shown or hidden, a screen
//! transition, the letterbox, a world script's handler) comes back as
//! [`Output`]s.

use std::sync::Arc;

use glam::{Vec3, Vec4};
use ssx3_formats::nis::{ActorExt, CameraExt, Filter, Script, Track, Transition};

use crate::camera::ScriptView;
use crate::rand::Rand;

/// Degrees to radians as the game has them (`gp−0x6544`, `gp−0x47A4`).
pub const DEG: f32 = 0.017453294;

/// A queue entry's flags (`+0x08`): bit 0 skippable (`0x276D88`), bit 1
/// passed over by a skip (`0x277178`), bit 3 looping (`0x2760B0`).
pub mod flags {
    pub const SKIPPABLE: u32 = 1;
    pub const PASSED_OVER: u32 = 2;
    /// The game may pause while it plays (`0x276DE8`).
    pub const PAUSABLE: u32 = 4;
    pub const LOOP: u32 = 8;
}

/// The intros a race asks for by the set-up's mode (`0x27A820` with 0: the
/// lists at `0x445088`, by `0x535611`), each a situation and its flags:
/// World Circuit the flyby (2), the approach (3) and the gate (5); Quick
/// Play and Multiplayer the riders at the gate (4) and the gate (5).
pub const INTROS: [&[(u32, u32)]; 3] = [&[(2, 0), (3, 3), (5, 0)], &[(4, 3), (5, 0)], &[(4, 3), (5, 0)]];

/// The first situation that is a movie (`nis_entry_is_movie`, `0x277B00`):
/// 0x1D–0x1F, the back country's (`ABC1`, `DBC2`, `EBC3`).
pub const FIRST_MOVIE: u32 = 0x1D;

/// An entry's script slot (`+0x0C`) once its movie is open on the video
/// player (`nis_player_find` writes 0 there).
const MOVIE_OPEN: usize = usize::MAX;

/// `nis_entry_is_movie` (`0x277B00`): a situation from 0x1D.
pub fn is_movie(situation: u32) -> bool {
    situation >= FIRST_MOVIE
}

/// A movie situation's record (`nis_movie_record`, `0x277B10`: 0x1C bytes
/// at `0x481D4C` + situation × 0x1C in the anamorphic screen mode, the
/// options word's bits 20–21 at 2, else `0x481DEC` + …). All three are
/// alike but for the path: `+0x04` the end transition's kind 1 (a plain
/// colour), `+0x08` its colour 1 (white), `+0x0C` its length 2.0 s (a fade
/// out alone, `0x2E4218`), `+0x10` 0x21 (not read by the player), and the
/// music cue sent as the entry is dropped (`0x2772C0`): `+0x14` 0 while it
/// still plays, `+0x18` −1 (none) once it has ended.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MovieRecord {
    #[serde(deserialize_with = "ssx3_formats::wire::static_str")]
    pub path: ssx3_formats::wire::Name,
    pub end_kind: u8,
    pub end_white: bool,
    pub end_secs: f32,
    pub cue_playing: i32,
    pub cue_ended: i32,
}

/// [`MovieRecord`] for `situation` (none outside 0x1D–0x1F): the `…ws`
/// cut unless the screen mode is anamorphic.
pub fn movie_record(situation: u32, anamorphic: bool) -> Option<MovieRecord> {
    let path = match (situation, anamorphic) {
        (0x1D, true) => "data/movies/ABC1.mpc",
        (0x1E, true) => "data/movies/DBC2.mpc",
        (0x1F, true) => "data/movies/EBC3.mpc",
        (0x1D, false) => "data/movies/ABC1ws.mpc",
        (0x1E, false) => "data/movies/DBC2ws.mpc",
        (0x1F, false) => "data/movies/EBC3ws.mpc",
        _ => return None,
    };
    Some(MovieRecord { path, end_kind: 1, end_white: true, end_secs: 2.0, cue_playing: 0, cue_ended: -1 })
}

/// The script engine's video player (`+0x500`, `0x283540`–`0x283908`): a
/// `MoviePlayer` open for a movie entry (`nis_video_open`, `0x283610`),
/// playing (`nis_video_play`, `0x2836D0`), paused by a count
/// (`0x2838A0`), and whether the letterbox was on as it began (`+0x14`,
/// put back at its close). The game plays the file and says when it has
/// ended ([`Video::ended`], the player's end status that `0x2838E0` reads).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Video {
    /// `+0x00`: the movie open, by its situation.
    pub open: Option<u32>,
    /// `+0x04`: playing.
    pub playing: bool,
    /// `+0x0C`: paused while above 0 (no `movie_player_tick`).
    pub pause: i32,
    /// `+0x14`.
    letterbox_was: bool,
    /// The movie has no frame left (`*MoviePlayer`), set by the game.
    pub ended: bool,
}

/// What the video player asks of the game.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum MovieCall {
    /// `nis_video_open`: the record's movie opened (a `MoviePlayer`, no
    /// separate audio).
    Open(#[serde(deserialize_with = "ssx3_formats::wire::static_str")] ssx3_formats::wire::Name),
    /// `nis_video_play`: `movie_player_play`; the game-state word pushed to
    /// kind 10 (`0xFFFFFFD7`: everything held but the script engine), the
    /// screen mode kept and set to 0 (4:3) while it plays, every voice
    /// paused (`voices_pause_all`).
    Play,
    /// `nis_video_close` (`0x283540`): the player destroyed; when it
    /// played, the game-state word popped, the voices resumed
    /// (`voices_resume_all`) and the screen mode put back.
    Close { played: bool },
}

/// What the engine has loaded: the scripts' counters (`scmaster.dat`), the
/// event's choice table (`scfilter<event>.dat`) and the scripts by index.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub counts: Vec<u32>,
    pub filter: Filter,
    pub scripts: Vec<Option<Arc<Script>>>,
    /// The scripts that come from their own `%08d.big`, which the game
    /// loads as each is wanted (`scriptengine_load_nis_big` `0x2794F0`,
    /// from `scriptdb_slot_new` `0x281EC8` for a script not registered)
    /// and lets go when its last slot is released (`scriptdb_release`
    /// `0x282268` → `scriptengine_slot_release_id` `0x2795B0`).
    pub own: std::collections::HashSet<usize>,
}

impl Library {
    /// A slot made for `script` at the engine's poll count `polls`
    /// (`scriptdb_slot_new` `0x281EC8`): a script from its own BIG is asked
    /// for and waits for a later poll to attach it (state 1); any other is
    /// registered already (state 2).
    pub fn asks(&self, script: Option<usize>, polls: u64) -> Option<u64> {
        script.filter(|s| self.own.contains(s)).map(|_| polls)
    }

    /// `nis_choose` (`0x27ADE8`): of the situation's candidates whose every
    /// nonzero cast mask meets its role's word, those with the lowest
    /// counter, one at random (`rand_clock` modulo their number, unsigned).
    /// The counter is the disc's plus `plays`, the starts since
    /// ([`Nis::plays`]).
    pub fn choose(&self, situation: u32, cast: &[u32; 21], plays: &[u32], clock: &mut Rand) -> Option<usize> {
        let list = self.filter.situations.get(situation as usize)?;
        let mut lowest = 0xFFFF;
        let mut picks = Vec::new();
        for c in list {
            let k = c.script as usize;
            let count = self.counts.get(k).copied().unwrap_or(0) + plays.get(k).copied().unwrap_or(0);
            if count > lowest {
                continue;
            }
            if c.cast.iter().zip(cast).any(|(&m, &w)| m != 0 && u32::from(m) & w == 0) {
                continue;
            }
            if count < lowest {
                lowest = count;
                picks.clear();
            }
            picks.push(c.script as usize);
        }
        if picks.is_empty() {
            return None;
        }
        let r = clock.draw();
        Some(picks[(r % picks.len() as u32) as usize])
    }

    fn script(&self, k: usize) -> Option<&Arc<Script>> {
        self.scripts.get(k)?.as_ref()
    }
}

/// The finish's podium by the last human's place among the first three
/// (`0x481800`): 9 the winner's (`win_ps_<rider>`), 7 second, 8 third, 6
/// none of them (`placeshow_ps`).
pub const PODIUM: [u32; 4] = [9, 7, 8, 6];

/// The 21 role words a choice tests (`nis_cast_masks`, `0x27BAE0`): the
/// race's (3–20), and roles 0–2 the character of the rider each cast entry
/// names among every rider (`+0x28`, roles 15–20 here), 0 for −1.
fn entry_roles(roles: &[u32; 21], cast: [i32; 3]) -> [u32; 21] {
    let mut out = *roles;
    for (r, c) in out.iter_mut().zip(cast) {
        *r = usize::try_from(c).ok().and_then(|c| roles.get(15 + c)).copied().unwrap_or(0);
    }
    out
}

/// What `nis_queue_finish` (`0x27A988`) reads as the finish starts.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct FinishCast {
    /// The game mode's kind (`0x535610`: 0 a race, 1–3 the trick events,
    /// 4 free ride) and the set-up's mode (`0x535611`: 0 World Circuit).
    pub kind: u8,
    pub mode: u8,
    /// The game mode's `+0x98` (the event has results) and the views
    /// (`+0x84` → `+0x10`): nothing unless set and one.
    pub results: bool,
    pub views: usize,
    /// The riders in the race (`+0x78`), the players' (`+0x40`), and by
    /// rider whether it is human (`+0x44` of its interface, `Rider+0x874`).
    pub racers: usize,
    pub players: Vec<usize>,
    pub human: Vec<bool>,
    /// The places by rider (`0x536130`) and the rider at each place
    /// (`0x536108`).
    pub places: Vec<usize>,
    pub order: Vec<usize>,
    /// Each rider's override (`rider_override`).
    pub overrides: Vec<i32>,
    /// The Big Challenge's intro when due (`0x146150` and
    /// `career_challenge_locked` both clear, the player's override not
    /// 10–20; [`challenge_intro_due`]): the rider cast in it, the first AI
    /// rider's (`+0x48`, else the others' `+0x5C`), or −1.
    pub challenge: Option<i32>,
}

/// Whether the finish queues the Big Challenge's intro, from the player's
/// character's flags (`+0x278`, [docs/code/backend.md]): not when
/// `0x146150` finds it shown already (a race's bit 3 + the peak, a trick
/// event's bit the peak; peaks past 2 never) nor when
/// `career_challenge_locked` (`0x1464D0`) finds the rival challenge shut
/// (a race's bit 6 + the peak, a trick event's 9 + the peak; past 2 open).
pub fn challenge_intro_due(flags: u64, peak: i32, race: bool) -> bool {
    let Ok(p) = u32::try_from(peak) else { return true };
    let shown = p <= 2 && flags >> (p + if race { 3 } else { 0 }) & 1 != 0;
    let locked = p <= 2 && flags >> (p + if race { 6 } else { 9 }) & 1 != 0;
    !shown && !locked
}

/// A situation queued on a player (`nis_player_queue`, `0x275BF8`; 0x1C
/// bytes): the situation, its flags, the script chosen for it (`+0x0C`)
/// and the three riders cast in roles 0–2.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub situation: u32,
    pub flags: u32,
    pub script: Option<usize>,
    pub cast: [i32; 3],
    /// Its script's own BIG asked for at this count of the engine's polls
    /// ([`Nis::poll_loads`]) and not attached yet: its slot in state 1.
    pub asked: Option<u64>,
}

/// A key event's flags (`0x2737D0`, `0x274110`): a clip started (1) or
/// ended (2), an interval started (4) or ended (8), an event fired (0x10).
mod fired {
    pub const CLIP_ON: u32 = 1;
    pub const CLIP_OFF: u32 = 2;
    pub const INTERVAL_ON: u32 = 4;
    pub const INTERVAL_OFF: u32 = 8;
    pub const EVENT: u32 = 0x10;
}

/// A live clip (kind 1, `0x273588`): its key and its time.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Clip {
    key: usize,
    time: f32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
enum TrackState {
    /// The key in use and the curve's value (`+0x14`, `+0x1C`).
    Curve { key: usize, value: f32 },
    /// The next key to fire, the live ones (newest first) and those begun
    /// at the last step.
    Clips { next: usize, live: Vec<Clip>, begun: Vec<usize> },
    Intervals { next: usize, live: Vec<usize> },
    /// The next key, the keys fired at the last time asked, and that time.
    Events { next: usize, fired: Vec<usize>, at: f32 },
}

impl TrackState {
    /// The track opened at frame 0 (each kind's `+0x0C`): a curve at its
    /// first key's start; keys at frame 0 fire.
    fn open(track: &Track, flags: &mut u32) -> TrackState {
        match track {
            Track::Curve(keys) => TrackState::Curve { key: 0, value: keys.first().map_or(0.0, |k| k.at(0.0)) },
            Track::Clips(keys) => {
                let mut s = TrackState::Clips { next: 0, live: Vec::new(), begun: Vec::new() };
                if !keys.is_empty() {
                    s.advance(track, 0.0, 0.0, flags);
                }
                s
            }
            Track::Intervals(_) => {
                let mut s = TrackState::Intervals { next: 0, live: Vec::new() };
                s.advance(track, 0.0, 0.0, flags);
                s
            }
            Track::Events(_) => {
                let mut s = TrackState::Events { next: 0, fired: Vec::new(), at: 0.0 };
                s.advance(track, 0.0, 0.0, flags);
                s
            }
        }
    }

    /// The track at frame `t`, `dt` after the last (each kind's `+0x1C`):
    /// a curve moves to its last key at or before `t` (`0x2723D0`); clips
    /// and intervals past their end go (2, 8), the clips' times run on, and
    /// keys whose start is at or before `t` begin (1, 4); events at or
    /// before `t` fire (0x10), the fired list kept while `t` is the same.
    fn advance(&mut self, track: &Track, t: f32, dt: f32, flags: &mut u32) {
        match (self, track) {
            (TrackState::Curve { key, value }, Track::Curve(keys)) => {
                while *key + 1 < keys.len() && f32::from(keys[*key + 1].time) <= t {
                    *key += 1;
                }
                if let Some(k) = keys.get(*key) {
                    *value = k.at(t - f32::from(k.time));
                }
            }
            (TrackState::Clips { next, live, begun }, Track::Clips(keys)) => {
                begun.clear();
                live.retain_mut(|c| {
                    if f32::from(keys[c.key].end) <= t {
                        *flags |= fired::CLIP_OFF;
                        false
                    } else {
                        c.time += keys[c.key].rate * dt;
                        true
                    }
                });
                while *next < keys.len() && t - f32::from(keys[*next].start) >= 0.0 {
                    *flags |= fired::CLIP_ON;
                    let k = &keys[*next];
                    live.insert(0, Clip { key: *next, time: k.time as f32 + (t - f32::from(k.start)) * k.rate });
                    begun.push(*next);
                    *next += 1;
                }
            }
            (TrackState::Intervals { next, live }, Track::Intervals(keys)) => {
                live.retain(|&k| {
                    let gone = f32::from(keys[k].end) <= t;
                    if gone {
                        *flags |= fired::INTERVAL_OFF;
                    }
                    !gone
                });
                while *next < keys.len() && t - f32::from(keys[*next].start) >= 0.0 {
                    *flags |= fired::INTERVAL_ON;
                    live.insert(0, *next);
                    *next += 1;
                }
            }
            (TrackState::Events { next, fired: list, at }, Track::Events(keys)) => {
                if *at != t {
                    list.clear();
                }
                while *next < keys.len() && f32::from(keys[*next].time) <= t {
                    *flags |= fired::EVENT;
                    list.push(*next);
                    *at = f32::from(keys[*next].time);
                    *next += 1;
                }
            }
            _ => {}
        }
    }

    fn value(&self) -> f32 {
        match self {
            TrackState::Curve { value, .. } => *value,
            _ => 0.0,
        }
    }
}

/// A sequence's state (`+0x20`): made, started, running, at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SeqState {
    None,
    Made,
    Started,
    Running,
    Ended,
}

/// A script playing (`0x2742E8`; 0x48 bytes): its time in frames, its
/// rate, its state, its objects' tracks.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Sequence {
    pub script: Arc<Script>,
    pub id: usize,
    pub time: f32,
    rate: f32,
    pub state: SeqState,
    /// `+0x2C`: held while above 0 (the player's pause, `0x282400`).
    hold: i32,
    looping: bool,
    objects: Vec<Option<Vec<TrackState>>>,
}

/// What one object's keys and tick asked of the game this step.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct ObjectStep {
    object: usize,
    flags: u32,
    begun: bool,
    /// The frames the step moved the sequence on (0 at its opening): the
    /// objects' ticks' dt (`+0x24`).
    dt: f32,
}

impl Sequence {
    fn new(script: Arc<Script>, id: usize, looping: bool) -> Self {
        let n = script.objects.len();
        Sequence { script, id, time: 0.0, rate: 1.0, state: SeqState::Made, hold: 0, looping, objects: vec![None; n] }
    }

    fn length(&self) -> f32 {
        self.script.length() as f32
    }

    /// A curve's value of an object (`0x273FF0` and the track's `+0x24`).
    pub fn value(&self, object: usize, track: usize) -> f32 {
        self.objects.get(object).and_then(|o| o.as_ref()).and_then(|t| t.get(track)).map_or(0.0, TrackState::value)
    }

    /// The newest live clip of an object's clip track: its key and time.
    fn live_clip(&self, object: usize, track: usize) -> Option<(usize, f32)> {
        match self.objects.get(object).and_then(|o| o.as_ref()).and_then(|t| t.get(track)) {
            Some(TrackState::Clips { live, .. }) => live.first().map(|c| (c.key, c.time)),
            _ => None,
        }
    }

    /// Whether the object's tracks are open (begun, not yet ended).
    fn open(&self, object: usize) -> bool {
        self.objects.get(object).is_some_and(Option::is_some)
    }

    /// The live intervals of an object's track, newest first.
    fn intervals(&self, object: usize, track: usize) -> &[usize] {
        match self.objects.get(object).and_then(|o| o.as_ref()).and_then(|t| t.get(track)) {
            Some(TrackState::Intervals { live, .. }) => live,
            _ => &[],
        }
    }

    /// The events an object's track fired at the time last asked.
    fn events(&self, object: usize, track: usize) -> &[usize] {
        match self.objects.get(object).and_then(|o| o.as_ref()).and_then(|t| t.get(track)) {
            Some(TrackState::Events { fired, .. }) => fired,
            _ => &[],
        }
    }

    /// One tick (`0x274B08`, through `0x274758`): the first opens every
    /// object at frame 0 (`0x2737D0`, `0x273A48`); then the time moves on by
    /// the rate (`0x274EC8`) and each object's tracks with it; once the
    /// time plus the rate reaches the length the sequence is at its end,
    /// and the tick after that evaluates the last frame and ends it
    /// (`0x274640`). Held, it waits.
    fn tick(&mut self) -> Vec<ObjectStep> {
        let mut steps = Vec::new();
        if self.state == SeqState::None || self.hold > 0 {
            return steps;
        }
        if self.state == SeqState::Made {
            self.state = SeqState::Started;
        }
        let len = self.length();
        if self.state != SeqState::Ended || self.time < len {
            let ended;
            if matches!(self.state, SeqState::Running | SeqState::Ended) {
                let t = if self.state == SeqState::Ended { len } else { self.time + self.rate };
                ended = len <= t;
                let t = if ended { len } else { t };
                let dt = t - self.time;
                self.time = t;
                for (k, o) in self.script.objects.iter().enumerate() {
                    let Some(states) = self.objects[k].as_mut() else { continue };
                    let mut flags = 0;
                    for (s, track) in states.iter_mut().zip(&o.tracks) {
                        s.advance(track, t, dt, &mut flags);
                    }
                    steps.push(ObjectStep { object: k, flags, begun: false, dt });
                }
            } else {
                ended = len == 0.0;
                for (k, o) in self.script.objects.iter().enumerate() {
                    let mut flags = 0;
                    self.objects[k] = Some(o.tracks.iter().map(|t| TrackState::open(t, &mut flags)).collect());
                    steps.push(ObjectStep { object: k, flags, begun: true, dt: 0.0 });
                }
                self.state = SeqState::Running;
            }
            if self.state != SeqState::Ended {
                if self.looping {
                    // A looping script starts its objects over at its end
                    // (`0x273C90`) and never ends (the transports' flights).
                    if ended {
                        self.time = 0.0;
                    }
                    return steps;
                }
                if self.time + self.rate < len {
                    return steps;
                }
                self.state = SeqState::Ended;
                return steps;
            }
        }
        self.end();
        steps
    }

    /// `0x274640`: every object closed, the state none.
    fn end(&mut self) {
        for o in &mut self.objects {
            *o = None;
        }
        self.state = SeqState::None;
        self.time = 0.0;
    }

    fn finished(&self) -> bool {
        self.state == SeqState::Ended
    }
}

/// A screen transition the engine started on the view (`transition_start`;
/// `docs/code/effects.md`, *Screen effects*): its clock (s, 1/60 a tick), its
/// fade in, hold and fade out (s) and its colour (white when 1, else black).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fade {
    pub t: f32,
    pub fade_in: f32,
    pub hold: f32,
    pub fade_out: f32,
    pub white: bool,
    /// `+0x40`: the pause count (`transition_pause` `0x2E4360`); the clock
    /// holds while it isn't 0.
    pub pauses: i32,
    /// `+0x4C`, `+0x50`: the wipes in and out (none: nothing drawn that
    /// way).
    pub wipes: [Option<Wipe>; 2],
}

/// A transition's wipe (`nis_wipe_make` `0x27A1C8`; effects-2.md, *The
/// wipes*): kinds 1 and 7 a plain colour (its alpha × the transition's
/// t), 2–5 a slide of the cover in from a side by (dx, dy), 6 an iris
/// closing on a centre on the 640 × 480 screen; 0 and 8 none.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Wipe {
    Plain,
    Slide { dx: i8, dy: i8 },
    Iris { centre: [f32; 2] },
}

impl Wipe {
    /// Made by kind: an iris draws its centre at random
    /// (`wipe_iris_new_random` `0x2EBB48`: x then y, each `rand_clock`
    /// % 1000, unsigned, × 0.64000005 and × 0.48000002).
    pub fn make(kind: u8, clock: &mut Rand) -> Option<Wipe> {
        Some(match kind {
            1 | 7 => Wipe::Plain,
            2 => Wipe::Slide { dx: -1, dy: 0 },
            3 => Wipe::Slide { dx: 1, dy: 0 },
            4 => Wipe::Slide { dx: 0, dy: -1 },
            5 => Wipe::Slide { dx: 0, dy: 1 },
            6 => {
                let x = (clock.draw() % 1000) as f32 * 0.640_000_05;
                let y = (clock.draw() % 1000) as f32 * 0.480_000_02;
                Wipe::Iris { centre: [x, y] }
            }
            _ => return None,
        })
    }

    /// The transition's in wipe and, when there is one, its out wipe, made
    /// in that order (`nis_player_start`, `nis_player_end_transition`).
    fn pair(kind: u8, clock: &mut Rand) -> Option<[Option<Wipe>; 2]> {
        let w_in = Wipe::make(kind, clock)?;
        Some([Some(w_in), Wipe::make(kind, clock)])
    }
}

impl Fade {
    /// `transition_draw`'s alpha: t / in coming in, 1 through the hold,
    /// then 1 − (t − in − hold) / out.
    pub fn alpha(&self) -> f32 {
        let t = self.t;
        if t < self.fade_in {
            t / self.fade_in
        } else if t < self.fade_in + self.hold {
            1.0
        } else if self.fade_out > 0.0 {
            (1.0 - (t - self.fade_in - self.hold) / self.fade_out).max(0.0)
        } else {
            0.0
        }
    }

    pub fn done(&self) -> bool {
        self.t >= self.fade_in + self.hold + self.fade_out
    }

    /// The wipe drawn now: the in wipe through the fade in, the out wipe
    /// after it.
    pub fn wipe(&self) -> Option<Wipe> {
        self.wipes[usize::from(self.t >= self.fade_in)]
    }
}

/// The frames a transition's lengths are given in, to seconds
/// (`gp−0x480C`).
const FRAME: f32 = 1.0 / 60.0;

/// The view's transition as the director's script object
/// (`transition_obj_new` `0x2829F8`, data-2.md): `+0x08` its begin count
/// (`transition_script_start` raises it, `transition_script_stop` lowers
/// it; the director's blend lasts while it is above 0), `+0x18` the wipe's
/// kind (none: 9), `+0x28` its colour, `+0x24`, `+0x20`, `+0x1C` the in,
/// hold and out (s) and `+0x2C` its time (s).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
struct DirectorWipe {
    begins: i32,
    kind: Option<u8>,
    colour: u8,
    fade_in: f32,
    hold: f32,
    fade_out: f32,
    time: f32,
}

/// A director's interval as `director_cut` reads it: the camera number,
/// the slot, the start and length (frames), and its wipe's bytes: the kind
/// (0 a blend, 1–7 a wipe, 8 a plain cut), the colour (1 white, else
/// black), the hold and the in (frames, the i16s at `+0x02` and `+0x04`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct Cut {
    number: u32,
    slot: usize,
    start: f32,
    length: u32,
    kind: u8,
    colour: u8,
    hold: f32,
    fade_in: f32,
}

/// `transition_obj_tick`'s margin: the object stops its transition 0.01 s
/// before the end (`gp−0x4784`).
const WIPE_MARGIN: f32 = 0.01;

/// The renderer's screen window (`gfx+0x6B94`–`+0x6BA4`): its mode, the
/// picture's top and height as shares of the frame's height (the viewport
/// is clipped to them, `render_set_viewport` `0x3765B0`), and the scales
/// `render_set_projection` (`0x376798`) puts on the projection's x and y
/// while the mode is 0–2.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScreenWindow {
    pub mode: u32,
    pub top: f32,
    pub height: f32,
    pub scale: [f32; 2],
}

impl ScreenWindow {
    /// The window a screen mode sets (`0x377490`; the mode from the options
    /// word's bits 20–21 by `game_screen_apply`, `0x228C50`): mode 0 (4:3)
    /// the whole frame, scales 1; mode 1 (16:9) the band from 0.125 of the
    /// height, 0.75 of it high, x and y × 0.75; mode 2 (anamorphic) the
    /// whole frame, x × 0.75. A higher mode leaves the values as they were
    /// (taken as mode 0's).
    pub fn of_mode(mode: u32) -> ScreenWindow {
        match mode {
            1 => ScreenWindow { mode, top: 0.125, height: 0.75, scale: [0.75, 0.75] },
            2 => ScreenWindow { mode, top: 0.0, height: 1.0, scale: [0.75, 1.0] },
            _ => ScreenWindow { mode, top: 0.0, height: 1.0, scale: [1.0, 1.0] },
        }
    }

    /// The screen mode the options word asks for (`game_screen_apply`,
    /// `0x228C50`: bits 20–21, 3 as 0).
    pub fn mode_of_options(options: u32) -> u32 {
        match (options >> 20) & 3 {
            3 => 0,
            m => m,
        }
    }

    /// `t` of the way from this window to `to`, as `cutscene_trans_tick`
    /// (`0x2EA628`) eases the four floats, the mode kept.
    pub fn lerp(&self, to: &ScreenWindow, t: f32) -> ScreenWindow {
        let l = |a: f32, b: f32| a + (b - a) * t;
        ScreenWindow { mode: self.mode, top: l(self.top, to.top), height: l(self.height, to.height), scale: [l(self.scale[0], to.scale[0]), l(self.scale[1], to.scale[1])] }
    }
}

/// The letterbox (`cCutSceneTransitionMan`; effects-2.md, *Its small
/// methods*): how far in (0 none, 1 the bars' full height); its state
/// (`+0x10`: 0 off, 1 in, 2 easing back, 3 easing in), progress and
/// duration (s, `+0x14`, `+0x18`) and pause count (`+0x1C`).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Letterbox {
    pub amount: f32,
    state: u8,
    progress: f32,
    duration: f32,
    pauses: i32,
}

impl Letterbox {
    /// The screen window the letterbox eases to from `from`
    /// (`cutscene_trans_targets`, `0x2EA750`): from a window in mode 2
    /// (anamorphic), mode 2's whole frame with x × 0.75 and y × 0.63
    /// (`gp−0x39B0`); from any other, mode 1's band (its top at 0.125 of the
    /// screen, 0.75 high: `0x3765B0` clips the viewport to it) with x × 0.75
    /// and y × 0.63.
    pub fn target(from: &ScreenWindow) -> ScreenWindow {
        if from.mode == 2 {
            ScreenWindow { mode: 2, top: 0.0, height: 1.0, scale: [0.75, 0.63] }
        } else {
            ScreenWindow { mode: 1, top: 0.125, height: 0.75, scale: [0.75, 0.63] }
        }
    }

    /// The renderer's window as far in as the letterbox is, from the screen
    /// mode `mode`'s ([`ScreenWindow::of_mode`]; outside a cinematic in
    /// mode 0, (0, 0, 1, 1, 1), read from PCSX2): `cutscene_trans_tick`
    /// (`0x2EA628`) eases all four floats by the same fraction, keeping the
    /// start's mode till the end, and `render_set_projection` (`0x376798`)
    /// multiplies its x and y scales by the last two.
    pub fn window(&self, mode: u32) -> ScreenWindow {
        let from = ScreenWindow::of_mode(mode);
        if self.amount <= 0.0 {
            return from;
        }
        from.lerp(&Self::target(&from), self.amount)
    }

    /// Easing in (`cutscene_trans_start_out`, `0x2EA3E0`) for a `target`
    /// above 0, else back (`cutscene_trans_start_back`, `0x2EA4A8`), over
    /// `seconds`.
    fn ease(&mut self, target: f32, seconds: f32) {
        if target > 0.0 { self.start_out(seconds) } else { self.start_back(seconds) }
    }

    /// The progress kept at its share of the old duration, or turned round
    /// ((1 − p / old) × new) when the way changes.
    fn rescale(&mut self, seconds: f32, turn: bool) {
        let share = if self.duration != 0.0 { self.progress / self.duration } else { 0.0 };
        self.duration = seconds;
        self.progress = if turn { (1.0 - share) * seconds } else { share * seconds };
    }

    /// `cutscene_trans_start_out` (`0x2EA3E0`): from off, from where it is
    /// (the targets taken) with the progress 0; easing back, turned round;
    /// easing in, rescaled; in, nothing.
    fn start_out(&mut self, seconds: f32) {
        match self.state {
            1 => return,
            0 => (self.duration, self.progress) = (seconds, 0.0),
            2 => self.rescale(seconds, true),
            _ => self.rescale(seconds, false),
        }
        self.state = 3;
    }

    /// `cutscene_trans_start_back` (`0x2EA4A8`): from in, the progress 0;
    /// easing back, rescaled; easing in, turned round; off, nothing.
    fn start_back(&mut self, seconds: f32) {
        match self.state {
            0 => return,
            1 => (self.duration, self.progress) = (seconds, 0.0),
            3 => self.rescale(seconds, true),
            _ => self.rescale(seconds, false),
        }
        self.state = 2;
    }

    /// Off at once (`cutscene_trans_off`, `0x2EA548`).
    fn off(&mut self) {
        if self.state != 0 {
            (self.state, self.amount) = (0, 0.0);
        }
    }

    /// In at once (`cutscene_trans_on`, `0x2EA588`: the targets set from
    /// off, state 1).
    fn on(&mut self) {
        (self.state, self.amount) = (1, 1.0);
    }

    /// In or coming in (states 1 and 3) and not none.
    pub fn is_in(&self) -> bool {
        self.amount > 0.0 && matches!(self.state, 1 | 3)
    }

    /// `cutscene_trans_pause` (`0x2EA5E0`): while easing the count is
    /// cleared; at rest it goes up with `on`, down (not below 0) without.
    fn pause(&mut self, on: bool) {
        if matches!(self.state, 2 | 3) {
            self.pauses = 0;
        } else if on {
            self.pauses += 1;
        } else if self.pauses > 0 {
            self.pauses -= 1;
        }
    }

    /// `cutscene_trans_tick` (`0x2EA628`): unpaused and easing, the progress
    /// on by 1/60; past the duration in (`cutscene_trans_on`) or off
    /// (`cutscene_trans_off`), else the window that share of the way.
    fn tick(&mut self) {
        if self.pauses != 0 || !matches!(self.state, 2 | 3) {
            return;
        }
        self.progress += FRAME;
        if self.duration < self.progress {
            if self.state == 2 { self.off() } else { self.on() }
        } else {
            let f = self.progress / self.duration;
            self.amount = if self.state == 2 { 1.0 - f } else { f };
        }
    }
}

/// What the game must do for the engine.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Output {
    /// The HUD's message 0 (hide) or 1 (show), as a cinematic starts and
    /// stops (`0x2760B0`, `0x276590`).
    Hud(bool),
    /// A world script's handler by its name's hash (the cue list, `0x309B78`
    /// on the location's table).
    Handler(u32),
    /// A music event (`music_game_event`).
    Music(u32),
    /// An audio command of the cue list (`cue_speech`, `0x2A1700`; not
    /// 0x10, which marks `+0xF4`, nor 0x11).
    Audio(u32),
    /// A cue list's sound started into its voice `voice` (0–3, the key's
    /// slot; `cues_keys` `0x280610`): slot `slot` of `script`'s sound bank
    /// (`cues_sound` `0x280D28`), at `volume` (its key's first own byte,
    /// held to 0–127), the mix's category 4, with no place.
    CueSound { voice: usize, script: usize, slot: u32, volume: i32 },
    /// A cue list's voice stopped (`0x2AD318` with no fade) and forgotten.
    CueStop(usize),
    /// A cast rider's sound (`rider_anim_sounds` `0x125448`, its object's
    /// second clip track): slot `slot` of `script`'s sound bank
    /// (`rider_actor_sound` `0x280270`) into the rider's voice `voice`
    /// (`Rider+0xB08`, the key's slot; the one there before let go, not
    /// stopped), at `volume` (its key's first own byte, held to 0–127), the
    /// mix's category 4, following the rider's root (`+0x110`), never cut.
    ActorSound { script: usize, object: usize, voice: usize, slot: u32, volume: i32 },
    /// A cast rider's script line (`rider_script_sounds` `0x123E30`, its
    /// object's event track): `line` from 100 the line n − 100
    /// (`rider_script_line` `0x2A18B0`: 0 `rider_line_20d3`, 1
    /// `rider_line_20d4`) about the rider in the cast `role` (its key's
    /// first own byte, as an actor's role byte: `nis_cast_rider`), below
    /// it a place line (`rider_script_line_place` `0x2A1880`: 2
    /// `rider_place_line`); never 0x66.
    ActorLine { script: usize, object: usize, line: u32, role: u8 },
    /// A cast rider's voices stopped (no fade) but those in `keep` (the
    /// slots the live keys of its second clip track name).
    ActorKeep { script: usize, object: usize, keep: Vec<usize> },
    /// A script camera's last one gone: the chase controller back
    /// (`cam_script_deactivate`, then `cam_ctrl_restart`).
    ChaseBack,
    /// The video player's (a movie entry's).
    Movie(MovieCall),
    /// `music_cue(n)` (the music's listener `+0x24`, `0x28F0F0`): a movie
    /// entry dropped while it played ([`MovieRecord::cue_playing`]).
    MusicCue(i32),
}

/// One of the cue list's voices (`+0xBC` + 12 k: the voice, −1 none; its
/// stop asked; the sound it plays).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct CueVoice {
    held: bool,
    stop: bool,
    key: u32,
}

/// Where the script cameras are set (`0x279E00`): a mark of the event's
/// NIS table and the ground beneath it, from the game's world.
pub trait Places {
    /// Mark `index` of the race event's table (`nis_mark_frame`,
    /// `0x27B830`): its instance's place, pitch (asin of its forward's z)
    /// and yaw (its forward's heading).
    fn mark(&self, index: usize) -> Option<(Vec3, f32, f32)>;
    /// `world_segment_all` (`0x3364A0`): the height of the surface nearest
    /// `at.z` on the vertical through `at`, 1 km up and down.
    fn ground(&self, at: Vec3) -> Option<f32>;
    /// The start of the rider cast in `role` (`0x279C40`, then
    /// `nis_rider_start_frame` `0x27B478`): its grid slot's start record's
    /// place, pitch (the atan of its direction's z over its horizontal
    /// length) and yaw (the direction's heading).
    fn rider(&self, _role: usize) -> Option<(Vec3, f32, f32)> {
        None
    }
    /// The rider cast in `role` as it is now (`0x279C40`, then
    /// `nis_rider_frame_now` `0x27B670`): its root's place (the rider
    /// interface's `+0x2C`, `Rider+0x110`) and the pitch and yaw of its
    /// forward (`+0x1B0`), as [`start_frame`] takes a direction's.
    fn rider_now(&self, _role: usize) -> Option<(Vec3, f32, f32)> {
        None
    }
    /// Mark `index`'s instance's rows 0–2 (its rotation, `+0x10`–`+0x30`),
    /// which turn an offset from it (`nis_mark_frame`'s eighth argument).
    fn mark_rows(&self, _index: usize) -> Option<[Vec3; 3]> {
        None
    }
    /// Mark `index` of section 43's table (`TRANSP`, the transports' own
    /// marks; `0x27B830` with the table of `0x481FD0` by section 0x2B),
    /// as [`Places::mark`].
    fn transp_mark(&self, _index: usize) -> Option<(Vec3, f32, f32)> {
        None
    }
}

/// The podium's places about mark 0 (references 0x14–0x16; `0x4D3170`,
/// filled once by `nis_reference_frame`: x −20 each, y 0, −275 (gp−0x47FC)
/// and 275 (gp−0x47F8), z 340, 280 and 280), turned by the mark's rows.
pub const PODIUM_PLACES: [[f32; 3]; 3] = [[-20.0, 0.0, 340.0], [-20.0, -275.0, 280.0], [-20.0, 275.0, 280.0]];

/// A mark's place, pitch and yaw from its instance's stored rows (a pure
/// rotation, the place in the last; `nis_mark_frame`, `0x27B830`): the
/// pitch the asin of the forward row's z, the yaw its heading (±π/2 on
/// the y axis, 0 when it points straight up or down).
pub fn mark_frame(rows: [[f32; 4]; 4]) -> (Vec3, f32, f32) {
    let [x, y, z, _] = rows[0];
    let yaw = ssx3_rider::fpu::atan2(y, x);
    (Vec3::new(rows[3][0], rows[3][1], rows[3][2]), z.asin(), yaw)
}

/// The riders' manager's lists as the cast reads them: the players
/// (`+0x40`, count `+0x7C`), the AI riders (`+0x48`, `+0x80`) and the
/// actors (`+0x5C`, `+0x84`: `riders_create_actors`' riders, which only
/// act), in the riders' list (`+0x28`, count `+0x78`) in that order. The
/// default is a race's: you and five AI riders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cast {
    pub players: usize,
    pub ai: usize,
    pub actors: usize,
}

impl Default for Cast {
    fn default() -> Self {
        Cast { players: 1, ai: 5, actors: 0 }
    }
}

/// The rider cast in `role` (`nis_cast_rider` `0x279C40`, by the riders'
/// manager's lists `cast`), as its index in the riders' list: 3–4 the
/// players, 5–9 the AI riders then the actors, 10–14 the actors then the
/// AI riders, 15–20 every rider; none past a list's end. Roles 0–2 (the
/// queue entry's cast) are the engine's ([`Nis::cast`]).
pub fn cast_racer(role: usize, cast: Cast) -> Option<usize> {
    let Cast { players, ai, actors } = cast;
    match role {
        3..=4 => Some(role - 3).filter(|&i| i < players),
        5..=9 => Some(role - 5).filter(|&i| i < ai + actors).map(|i| players + i),
        10..=14 => Some(role - 10).filter(|&i| i < ai + actors).map(|i| if i < actors { players + ai + i } else { players + i - actors }),
        15..=20 => Some(role - 15).filter(|&i| i < players + ai + actors),
        _ => None,
    }
}

/// A rider's start as a reference (`nis_rider_start_frame`, `0x27B478`):
/// its grid slot's start record (`pathman_find_start(…, 1, slot)`) place,
/// the yaw its direction's heading (±π/2 on the y axis, 0 when it has no
/// horizontal part) and the pitch the atan of its z over its horizontal
/// length (±π/2 when it has none).
pub fn start_frame(place: Vec3, dir: Vec3) -> (Vec3, f32, f32) {
    // The game's inline atan2 (`fpu::atan2`), 0 for none.
    let heading = |x: f32, y: f32, none: f32| if x == 0.0 && y == 0.0 { none } else { ssx3_rider::fpu::atan2(y, x) };
    let yaw = heading(dir.x, dir.y, 0.0);
    let h = (dir.x * dir.x + dir.y * dir.y).sqrt();
    let pitch = heading(h, dir.z, 0.0);
    (place, pitch, yaw)
}

/// The race event's marks and the world under them.
pub struct WorldPlaces<'a> {
    /// Each mark's place, pitch and yaw ([`mark_frame`]), by index.
    pub marks: &'a [Option<(Vec3, f32, f32)>],
    /// Each mark's instance's rotation rows, by index.
    pub rows: &'a [Option<[Vec3; 3]>],
    pub world: &'a ssx3_rider::collide::CollisionWorld,
    /// Each racer's start ([`start_frame`]), by racer.
    pub starts: &'a [(Vec3, f32, f32)],
    /// Each racer as it is now: its root's place and its forward's pitch
    /// and yaw ([`start_frame`] of them), by racer.
    pub now: &'a [(Vec3, f32, f32)],
    /// Section 43's marks (`TRANSP`'s table), as `marks`.
    pub transp: &'a [Option<(Vec3, f32, f32)>],
    /// The riders' lists ([`cast_racer`]).
    pub cast: Cast,
}

impl Places for WorldPlaces<'_> {
    fn rider(&self, role: usize) -> Option<(Vec3, f32, f32)> {
        self.starts.get(cast_racer(role, self.cast)?).copied()
    }

    fn rider_now(&self, role: usize) -> Option<(Vec3, f32, f32)> {
        self.now.get(cast_racer(role, self.cast)?).copied()
    }

    fn mark(&self, index: usize) -> Option<(Vec3, f32, f32)> {
        *self.marks.get(index)?
    }

    fn mark_rows(&self, index: usize) -> Option<[Vec3; 3]> {
        *self.rows.get(index)?
    }

    fn transp_mark(&self, index: usize) -> Option<(Vec3, f32, f32)> {
        *self.transp.get(index)?
    }

    /// The solid surfaces on the vertical 1 km up and down (the terrain
    /// and the instances, `world_segment_all` `0x3364A0` through
    /// `octree_walk_column`), the nearest to `at.z`; at the same distance
    /// an instance's before a patch's, then the lower id (the instance's
    /// `+0x78`, the patch's `+0x150`: [`ssx3_rider::collide::CollisionWorld::pick_rank`]).
    fn ground(&self, at: Vec3) -> Option<f32> {
        let mut hits = Vec::new();
        self.world.raycast_all(at + Vec3::Z * 100_000.0, -Vec3::Z, 200_000.0, &mut hits);
        hits.iter().min_by(|a, b| (a.point.z - at.z).abs().total_cmp(&(b.point.z - at.z).abs()).then_with(|| self.world.pick_rank(a.tri).cmp(&self.world.pick_rank(b.tri)))).map(|h| h.point.z)
    }
}

/// A frame of the game's (rows, a point times it: `p · M`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    pub rows: [Vec4; 4],
}

impl Frame {
    pub const IDENTITY: Frame = Frame { rows: [Vec4::X, Vec4::Y, Vec4::Z, Vec4::W] };

    fn translation(p: Vec3) -> Frame {
        Frame { rows: [Vec4::X, Vec4::Y, Vec4::Z, p.extend(1.0)] }
    }

    /// The rotation `math_sincos(angle)` about `axis` gives (Rodrigues' rows,
    /// as the game builds them; a point times it turns by −angle).
    fn rotation(axis: Vec3, angle: f32) -> Frame {
        let (s, c) = angle.sin_cos();
        let t = 1.0 - c;
        let (x, y, z) = (axis.x, axis.y, axis.z);
        Frame {
            rows: [
                Vec4::new(t * x * x + c, t * y * x - s * z, t * z * x + s * y, 0.0),
                Vec4::new(t * x * y + s * z, t * y * y + c, t * z * y - s * x, 0.0),
                Vec4::new(t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0.0),
                Vec4::W,
            ],
        }
    }

    /// `self · m` (row by row: each of `self`'s rows times `m`).
    fn then(&self, m: &Frame) -> Frame {
        let r = |v: Vec4| m.rows[0] * v.x + m.rows[1] * v.y + m.rows[2] * v.z + m.rows[3] * v.w;
        Frame { rows: [r(self.rows[0]), r(self.rows[1]), r(self.rows[2]), r(self.rows[3])] }
    }

    pub fn point(&self, p: Vec3) -> Vec3 {
        (self.rows[0] * p.x + self.rows[1] * p.y + self.rows[2] * p.z + self.rows[3]).truncate()
    }
}

/// A script camera's reference (`0x279E00` by the camera's byte `+0x20`):
/// its place, roll, pitch and yaw. `own` is the script header's byte
/// (`0x27BD98`, [`ssx3_formats::nis::Header::own`]): 0x1D and 0x1E then
/// take section 43's marks (the transports' flights).
pub fn reference(kind: u8, own: bool, places: &dyn Places) -> (Vec3, [f32; 3]) {
    let none = (Vec3::ZERO, [0.0; 3]);
    // A mark, and whether it goes to the ground, from z less `drop`.
    let (mark, ground, drop) = match kind {
        0x13 => (7, true, 0.0),
        0x17 => (0, true, 0.0),
        0x18 => (8, false, 0.0),
        0x19 => (1, true, 1000.0),
        0x1A..=0x1C => (kind as usize - 0x18, true, 0.0),
        0x1D | 0x1E => (kind as usize - 0x18, false, 0.0),
        0x1F => (9, true, 0.0),
        0x20 | 0x21 => (kind as usize - 0x16, false, 0.0),
        0x22..=0x24 => (kind as usize - 0x16, true, 0.0),
        0x25..=0x27 => (kind as usize - 0x16, false, 0.0),
        // The rider in role k + 2: its start (`0x27B478`), roll 0.
        0x01..=0x12 => {
            let Some((p, pitch, yaw)) = places.rider(kind as usize + 2) else { return none };
            return (p, [0.0, pitch, yaw]);
        }
        // A podium place: mark 0 moved by its offset turned by the mark's
        // rows (the VU0 product, w 0), as it is (not to the ground).
        0x14..=0x16 => {
            let Some((p, pitch, yaw)) = places.mark(0) else { return none };
            let o = PODIUM_PLACES[kind as usize - 0x14];
            let p = match places.mark_rows(0) {
                Some([x, y, z]) => p + x * o[0] + y * o[1] + z * o[2],
                None => p,
            };
            return (p, [0.0, pitch, yaw]);
        }
        // The rider in role k − 0x28 as it is now (`0x27B670`), roll 0:
        // Happiness's arrival's shot inside the plane (script 163's
        // subject camera, 0x2B: the player).
        0x28..=0x3C => {
            let Some((p, pitch, yaw)) = places.rider_now(kind as usize - 0x28) else { return none };
            return (p, [0.0, pitch, yaw]);
        }
        _ => return none,
    };
    let found = if own && matches!(kind, 0x1D | 0x1E) { places.transp_mark(mark) } else { places.mark(mark) };
    let Some((mut p, pitch, yaw)) = found else { return none };
    if ground {
        p.z -= drop;
        if let Some(z) = places.ground(p) {
            p.z = z;
        }
    }
    (p, [0.0, pitch, yaw])
}

/// A `ScriptObjCam` (`0x27D310`; two a player): the camera object it shows
/// (the sequence's object index), its weight (`+0x18`), its frame
/// (`+0x30`) and its roll, pitch and yaw (`+0x70`–`+0x78`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScriptCam {
    pub object: Option<usize>,
    pub weight: f32,
    pub frame: Frame,
    pub angles: [f32; 3],
    /// Its algorithm's jitter, made anew as it is activated.
    pub jitter: Jitter,
}

impl Default for ScriptCam {
    fn default() -> Self {
        ScriptCam { object: None, weight: 0.0, frame: Frame::IDENTITY, angles: [0.0; 3], jitter: Jitter::default() }
    }
}

/// A script camera's jitter (`cam_jitter_init` `0x160060`, at the
/// algorithm's `+0x74`, the subject's `+0x70`): two channels, the side and
/// up (`cam_jitter_step_xy` `0x160098`, `cam_jitter_offset` `0x160298`) and
/// the roll (`cam_jitter_step_roll` `0x1601A0`, `cam_jitter_roll`
/// `0x160460`), each a strength, its targets (old and new, in [−1, 1),
/// drawn from `rand_clock`), its time and its period. The offset is the
/// time's share of the period × the targets' change, so a sawtooth.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Jitter {
    /// `+0x00`–`+0x08` the old side, up and roll targets, `+0x0C`–`+0x14`
    /// the new.
    old: [f32; 3],
    new: [f32; 3],
    /// `+0x18`, `+0x1C` the strengths; `+0x20`, `+0x24` the times;
    /// `+0x28`, `+0x2C` the periods (side and up, roll).
    strength: [f32; 2],
    time: [f32; 2],
    period: [f32; 2],
}

impl Default for Jitter {
    /// `cam_jitter_init`: the periods 0.05 s, the times 1.05 (so the first
    /// step with a strength draws), the rest 0.
    fn default() -> Self {
        Jitter { old: [0.0; 3], new: [0.0; 3], strength: [0.0; 2], time: [1.05; 2], period: [0.05; 2] }
    }
}

/// A target from `rand_clock` (`0x317518`): its low 23 bits a float's
/// mantissa in [1, 2), less 1 and 0.5, doubled.
fn jitter_target(draw: &mut dyn FnMut() -> u32) -> f32 {
    let f = (f32::from_bits(draw() & 0x7F_FFFF | 0x3F80_0000) - 1.0) - 0.5;
    f + f
}

impl Jitter {
    /// `cam_jitter_step_xy`: the strength taken; at 0 the time and the
    /// targets 0; else past the period the new targets become the old and
    /// two are drawn (side, then up), the time 0; else the time on 1/60.
    pub fn step_xy(&mut self, strength: f32, draw: &mut dyn FnMut() -> u32) {
        self.strength[0] = strength;
        if strength == 0.0 {
            self.time[0] = 0.0;
            (self.old[0], self.old[1], self.new[0], self.new[1]) = (0.0, 0.0, 0.0, 0.0);
        } else if self.period[0] < self.time[0] {
            (self.old[0], self.old[1]) = (self.new[0], self.new[1]);
            self.new[0] = jitter_target(draw);
            self.new[1] = jitter_target(draw);
            self.time[0] = 0.0;
        } else {
            self.time[0] += 0.016_666_668;
        }
    }

    /// `cam_jitter_step_roll`: as the side and up's, but the new target is
    /// drawn again until it differs from the old by at least 0.5.
    pub fn step_roll(&mut self, strength: f32, draw: &mut dyn FnMut() -> u32) {
        self.strength[1] = strength;
        if strength == 0.0 {
            (self.old[2], self.time[1], self.new[2]) = (0.0, 0.0, 0.0);
        } else if self.period[1] < self.time[1] {
            self.old[2] = self.new[2];
            while (self.old[2] - self.new[2]).abs() < 0.5 {
                self.new[2] = jitter_target(draw);
            }
            self.time[1] = 0.0;
        } else {
            self.time[1] += 0.016_666_668;
        }
    }

    /// `cam_jitter_offset` for a camera of `yaw` and `pitch`: none at
    /// strength 0; else along the side (sin y, −cos y, 0) and along a ×
    /// the side, a = (cos p cos y, cos p sin y, −sin p), each by the time's
    /// share of the period × its targets' change, × the strength × 10 (cm).
    pub fn offset(&self, yaw: f32, pitch: f32) -> Vec3 {
        if self.strength[0] == 0.0 {
            return Vec3::ZERO;
        }
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let a = Vec3::new(cp * cy, cp * sy, -sp);
        let side = Vec3::new(sy, -cy, 0.0);
        let up = a.cross(side);
        let share = self.time[0] / self.period[0];
        let off = side * (share * (self.new[0] - self.old[0])) + up * (share * (self.new[1] - self.old[1]));
        off * (self.strength[0] * 10.0)
    }

    /// `cam_jitter_roll`: none at strength 0; else the strength × the
    /// time's share of the period × 0.007853982 × the targets' change.
    pub fn roll(&self) -> f32 {
        if self.strength[1] == 0.0 {
            return 0.0;
        }
        self.strength[1] * (self.time[1] / self.period[1]) * 0.007_853_982 * (self.new[2] - self.old[2])
    }
}

impl ScriptCam {
    /// Its frame as it is activated (`0x27D698`, types 0–2): the camera's
    /// own place and turn (yaw about Z, pitch about Y, roll about X, from
    /// its bytes, degrees), then its reference's (yaw, pitch, roll and
    /// place); the angles its own plus the reference's. `own` the
    /// script header's byte ([`reference`]).
    fn place(&mut self, ext: &CameraExt, own: bool, places: &dyn Places) {
        (self.frame, self.angles) = object_frame(ext.offset, ext.turn, ext.reference, own, places);
    }
}

/// An object's frame and angles from its own place and turn and its
/// reference (the cameras' `0x27D698`, the riders' `rider_actor_place`
/// `0x27F720`): the own place, turned by the yaw about Z, the pitch about Y
/// and the roll about X (degrees), then the reference's the same way; the
/// angles (roll, pitch, yaw) the own plus the reference's (`own_marks` the
/// script header's byte, [`reference`]).
pub fn object_frame(offset: [f32; 3], turn: [f32; 3], kind: u8, own_marks: bool, places: &dyn Places) -> (Frame, [f32; 3]) {
    let [yaw, pitch, roll] = turn.map(|a| a * DEG);
    let own = Frame::translation(Vec3::from(offset));
    let own = Frame::rotation(Vec3::Z, -yaw).then(&own);
    let own = Frame::rotation(Vec3::Y, pitch).then(&own);
    let own = Frame::rotation(Vec3::X, roll).then(&own);
    let (p, [r_roll, r_pitch, r_yaw]) = reference(kind, own_marks, places);
    let reff = Frame::translation(p);
    let reff = Frame::rotation(Vec3::Z, -r_yaw).then(&reff);
    let reff = Frame::rotation(Vec3::Y, r_pitch).then(&reff);
    let reff = Frame::rotation(Vec3::X, r_roll).then(&reff);
    (own.then(&reff), [roll + r_roll, pitch + r_pitch, yaw + r_yaw])
}

/// A rider cast in the playing script (type 5): what its object hands the
/// rider each step (`0x27C6D8`): its own bytes, the newest live clip of
/// its first clip track, and its six curves (tracks 3–8: a place x, y, z
/// in its frame and a roll, pitch and yaw, degrees).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Actor {
    /// The script (`scmaster.dat` index) and its object.
    pub script: usize,
    pub object: usize,
    pub ext: ActorExt,
    pub clip: Option<ActorClip>,
    pub values: [f32; 6],
    /// The script header's byte ([`reference`]).
    pub own: bool,
}

/// A live clip of an actor (`0x273588`'s record): the clip (the `value`-th
/// non-empty clip of the script's anim bank, `0x280248`), the frame it
/// starts at, its time (frames, run on at its rate), its rate, the blend's
/// frames (`word`) and its own bytes (`+0x00` the roots turned round, `+0x01`
/// the rider moved to the clip's root, `+0x02` moved on by its forward).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActorClip {
    pub value: u32,
    pub start: u16,
    pub time: f32,
    pub rate: f32,
    pub word: u32,
    pub extra: Vec<u8>,
}


/// What a subject camera looks at of its rider: the root (`+0x110`, the
/// interface's `+0x2C`, `0x1408F0`), the frame's forward (`+0x1B0`) and up
/// (`+0x1C0`), and the model's scale (`[+0x780]+0x140`, `+0x144`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Subject {
    pub root: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub scale: [f32; 2],
}

/// The camera kinds' compute from their ten curves `v` (`0x27BE18`,
/// `0x27C028`; the subject's nine), `subject` the rider a subject camera
/// looks at.
fn compute(kind: u8, ext: &CameraExt, cam: &ScriptCam, v: &[f32; 10], subject: Option<Subject>) -> Option<ScriptView> {
    let (eye, look, fov, roll) = match kind {
        // Manual (`cam_scriptman_compute`, `0x1695E0`): the eye and the
        // look-at in the camera's frame; the roll v6 degrees plus the
        // frame's, the field of view v7 degrees. (Its yaw and pitch, the
        // game's atan2 of the look-at from the eye, look the same way: the
        // port keeps the two points.)
        0 => {
            let eye = cam.frame.point(Vec3::new(v[0], v[1], v[2]));
            let look = cam.frame.point(Vec3::new(v[3], v[4], v[5]));
            (eye, look, v[7] * DEG, v[6] * DEG + cam.angles[0])
        }
        // Target (`cam_scripttarget_compute`, `0x169E20`): the look-at in
        // the frame, the eye v3 back from it along the pitch v4 and yaw v5
        // (degrees, the frame's added).
        1 => {
            let look = cam.frame.point(Vec3::new(v[0], v[1], v[2]));
            let pitch = v[4] * DEG + cam.angles[1];
            let yaw = v[5] * DEG + cam.angles[2];
            let (sy, cy) = yaw.sin_cos();
            let (sp, cp) = pitch.sin_cos();
            let eye = look - Vec3::new(cp * cy, cp * sy, sp) * v[3];
            (eye, look, v[7] * DEG, v[6] * DEG + cam.angles[0])
        }
        // Subject (`cam_scriptsubject_compute`, `0x16A580`): the eye v0–v2
        // in the frame; the look-at the rider's root moved along its
        // forward by v3 × the model's second scale and along its up by v4 ×
        // its first; the roll v5° plus the frame's, the field of view v6°,
        // the jitters v7 and v8.
        2 => {
            let s = subject?;
            let eye = cam.frame.point(Vec3::new(v[0], v[1], v[2]));
            let look = s.root + s.forward * (v[3] * s.scale[1]) + s.up * (v[4] * s.scale[0]);
            (eye, look, v[6] * DEG, v[5] * DEG + cam.angles[0])
        }
        // The algorithmic kind isn't ported (no cinematic the port plays
        // has it).
        _ => return None,
    };
    // The eye and quaternion (`cam_scriptman_eye_quat` `0x169898` and its
    // twins): the jitter's offset by the yaw and pitch of the look-at from
    // the eye, its roll added to the camera's.
    let d = look - eye;
    let (yaw, pitch) = (d.y.atan2(d.x), d.z.atan2(d.truncate().length()));
    let jitter = cam.jitter.offset(yaw, pitch);
    Some(ScriptView { eye, look, fov, near: ext.near, far: ext.far, weight: cam.weight, roll: roll + cam.jitter.roll(), jitter })
}

/// One of the two NIS players (`NISLists`, 0xCC bytes; `0x275A38`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Player {
    pub queue: Vec<Entry>,
    /// `+0xA4`: 0 idle, 1 loading, 2 loaded, 3 playing.
    pub state: u8,
    /// `+0xA8`: frozen at the end, the next not loaded.
    frozen: bool,
    /// `+0xAC`, `+0xB0`, `+0xB8`: the start's transition holds the script.
    start_held: bool,
    start_wait: bool,
    start_frames: i32,
    /// `+0xB4`: start once loaded (1 with the start's transition).
    autostart: u8,
    /// `+0xBC`: the next entry ready, if any.
    next: Option<usize>,
    /// `+0xC0`: the entry a skip ahead aims at (`0x2763F8`), from the
    /// first.
    skip_to: usize,
    /// `+0xC4`: paused while above 0.
    pause: i32,
    /// `+0xC8`: a skip under way.
    skip: i32,
    pub seq: Option<Sequence>,
}

/// The queue's room (`0x283980`, the entries popped at a stop).
const QUEUE: usize = 5;

/// The script engine's cinematics (`ScriptEngine`, gp−0x84C): its two
/// players, the one playing (`+0x550`, none 2), the skip's debounce
/// (`+0x554`), player 0's camera block (`+0x6D0`: its two script cameras,
/// the slots the director fills, `+0xDC`), the script controller's list
/// (newest first), and what it sets: gp+0xA88 (the cue lists: the snowfall
/// off) and gp+0xA84 (a cinematic plays: the WorldPainter by the race's
/// location).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Nis {
    pub players: [Player; 2],
    active: Option<usize>,
    debounce: i32,
    pub cams: [ScriptCam; 2],
    slots: [Option<usize>; 2],
    blending: bool,
    /// `+0xD8`: the view's transition as the director's script object.
    wipe: DirectorWipe,
    pub stack: Vec<usize>,
    pub snow_off: bool,
    /// The handlers the cue list's end calls (`+0x1C`…, count `+0xEC`).
    cue_ends: Vec<u32>,
    /// The cue list's four voices (`+0xBC`, 12 bytes each).
    cue_voices: [CueVoice; 4],
    /// Whether each still plays (`0x2AD278`), from the sound's length and
    /// the ticks since it started ([`crate::sound_clock`]): the voices as
    /// the simulation knows them, the same on every machine.
    pub cue_clock: crate::sound_clock::SoundClock,
    /// Audio command 0x10's mark (`+0xF4`): the cinematic moves on once
    /// speech channel 0 is free ([`Nis::cues_tick`]).
    cue_wait: bool,
    /// The script whose sound bank the cue list plays from (`+0xF8`, kept
    /// by `cues_begin`).
    cue_script: Option<usize>,
    pub playing: bool,
    pub fade: Option<Fade>,
    /// The view's transition object is another's, still running (a
    /// reset's, which replaced [`Nis::fade`]: `transition_start` puts one
    /// object on the view); set by the race each tick. A player waiting on
    /// its start transition reads the view's (`+0x44`), so it waits on that.
    #[serde(default)]
    pub view_other: bool,
    pub letterbox: Letterbox,
    pub out: Vec<Output>,
    /// Script cameras activated or let go so far: a cut for the drawing.
    pub cuts: u32,
    /// The video player (`+0x500`).
    pub video: Video,
    /// The options' screen mode is anamorphic (bits 20–21 at 2): which cut
    /// of a movie ([`movie_record`]).
    pub anamorphic: bool,
    /// What each script's counter (`scmaster.dat`, `+0x52C`) has risen by:
    /// `scriptengine_script_setup` (`0x279798`) raises it by one each time
    /// a sequence of the script starts (data-2.md, *The play counter*).
    pub plays: Vec<u32>,
    /// The engine's polls of its loads (`scriptengine_poll_loads`
    /// `0x278640`, one each GameModule tick before its state step).
    pub polls: u64,
    /// The riders' manager's lists the roles are cast from
    /// ([`cast_racer`]), as the race last set them.
    pub cast: Cast,
}

/// A sequence's tick; the one that starts it raises its script's counter
/// (`handler_seq_started` → `scriptdb_seq_started` →
/// `scriptengine_script_setup`).
fn seq_tick(s: &mut Sequence, plays: &mut Vec<u32>) -> Vec<ObjectStep> {
    if s.state == SeqState::Made && s.hold == 0 {
        if plays.len() <= s.id {
            plays.resize(s.id + 1, 0);
        }
        plays[s.id] += 1;
    }
    s.tick()
}

/// The video player's side of `self` for [`Nis::find`], borrowed apart
/// from the players.
macro_rules! vp {
    ($s:expr) => {
        Vp { video: &mut $s.video, out: &mut $s.out, anamorphic: $s.anamorphic, plays: &$s.plays, polls: $s.polls }
    };
}

/// What `nis_player_find` reaches beside its player: the video player, the
/// outputs and the screen mode.
struct Vp<'a> {
    video: &'a mut Video,
    out: &'a mut Vec<Output>,
    anamorphic: bool,
    plays: &'a [u32],
    polls: u64,
}

impl Nis {
    /// `0x278B78` (`nis_player_queue`): a situation at the queue's end, its
    /// script chosen later, or with `now` at once (`0x2794C8`); a playing
    /// player chooses it now if nothing is next. `cast` the riders in roles
    /// 0–2 (indices into every rider, −1 none).
    #[allow(clippy::too_many_arguments)]
    pub fn queue(&mut self, ch: usize, situation: u32, flags: u32, cast: [i32; 3], now: bool, lib: &Library, roles: &[u32; 21], clock: &mut Rand) {
        let p = &mut self.players[ch];
        if p.queue.len() >= QUEUE {
            return;
        }
        let script = if now { lib.choose(situation, &entry_roles(roles, cast), &self.plays, clock).filter(|&s| lib.script(s).is_some()) } else { None };
        let asked = lib.asks(script, self.polls);
        p.queue.push(Entry { situation, flags, script, cast, asked });
        if p.state != 0 && p.next.is_none() {
            let k = p.queue.len() - 1;
            p.next = Self::find(p, vp!(self), k, false, lib, roles, clock);
        }
    }

    /// `nis_queue_finish` (`0x27A988`): what the finish shows on channel 0
    /// (see [`FinishCast`]): World Circuit's podium when a human player
    /// placed in the top three (flags 1, the three placed riders cast), then
    /// the Big Challenge's intro (0x18 with flags 1, 0x19 with flags 3) when
    /// it is due. Whether the latter was queued (the caller then marks it
    /// shown, `0x146320`).
    pub fn queue_finish(&mut self, f: &FinishCast, lib: &Library, roles: &[u32; 21], clock: &mut Rand) -> bool {
        if f.kind == 4 || !f.results || f.views != 1 {
            return false;
        }
        let human_placed = f.mode == 0 && f.players.iter().any(|&k| f.places.get(k).is_some_and(|&p| p < 3));
        if human_placed {
            // The riders at places 1–3 (`0x536108`), each kept while it is
            // one of the race's (`+0x78`); the last human among them picks
            // the situation (`0x481800`: 9, 7, 8, and 6 for none).
            let mut cast = [-1i32; 3];
            let mut which = 3;
            for (k, c) in cast.iter_mut().enumerate() {
                if let Some(&r) = f.order.get(k).filter(|&&r| r < f.racers) {
                    *c = r as i32;
                    if f.human.get(r).copied().unwrap_or(false) {
                        which = k;
                    }
                }
            }
            let mut situation = PODIUM[which];
            // The winner's own (`win_ps_<rider>`), or the cheat's for an
            // override of 10–20 or 0x1C (`rider_override`).
            if which == 0 {
                situation = 9;
                let o = f.overrides.get(cast[0].max(0) as usize).copied().unwrap_or(0);
                if (10..=20).contains(&o) || o == 0x1C {
                    situation = 10;
                }
            }
            self.queue(0, situation, flags::SKIPPABLE, cast, false, lib, roles, clock);
        }
        if f.mode != 0 || f.kind > 3 {
            return false;
        }
        let Some(cast) = f.challenge else { return false };
        let cast = [cast, -1, -1];
        self.queue(0, 0x18, flags::SKIPPABLE, cast, false, lib, roles, clock);
        self.queue(0, 0x19, flags::SKIPPABLE | flags::PASSED_OVER, cast, false, lib, roles, clock);
        true
    }

    /// The transport's cinematic on channel 1 (`nis_queue_transport`,
    /// `0x27A588(engine, gondola, departure)`, from the transport state's
    /// phase 1): the helicopter's (0xC the departure, flags 1, chosen now;
    /// 0xD, chosen now; in the air 0xE alone, looping and chosen now, else
    /// 0xF looping) or the gondola's (0x12, chosen now; 0x13; 0x14 alone or
    /// 0x15, looping), readied and started at once without its start
    /// transition's fade in. (It also sets a flag of gp−0x854's `+0xF44`,
    /// which the port doesn't, and sends the music event 0x14, which the
    /// flow sends beside its call: `ssx3_hud::flow::Event::MusicToMountain`.) `players` is the
    /// players' count (`+0x7C`).
    #[allow(clippy::too_many_arguments)]
    pub fn queue_transport(&mut self, gondola: bool, departure: bool, players: usize, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) -> u8 {
        let none = [-1; 3];
        let alone = players == 1;
        if !gondola {
            if departure {
                self.queue(1, 0xC, flags::SKIPPABLE, none, true, lib, roles, clock);
            }
            self.queue(1, 0xD, 0, none, true, lib, roles, clock);
            if alone {
                self.queue(1, 0xE, flags::LOOP, none, true, lib, roles, clock);
            } else {
                self.queue(1, 0xF, flags::LOOP, none, false, lib, roles, clock);
            }
        } else {
            if departure {
                self.queue(1, 0x12, flags::SKIPPABLE, none, true, lib, roles, clock);
            }
            self.queue(1, 0x13, 0, none, false, lib, roles, clock);
            self.queue(1, if alone { 0x14 } else { 0x15 }, flags::LOOP, none, false, lib, roles, clock);
        }
        self.prepare(1, lib, roles, clock);
        self.start(1, false, true, lib, clock, places)
    }

    /// The racer in `role` for the script playing (`nis_cast_rider`,
    /// `0x279C40`): roles 0–2 the playing entry's cast (`0x27A390`: an index
    /// into every rider, −1 none), the others [`cast_racer`].
    pub fn cast(&self, role: usize) -> Option<usize> {
        if role < 3 {
            let ch = self.active.or_else(|| (0..2).find(|&c| self.players[c].seq.is_some()))?;
            let c = self.players[ch].queue.first()?.cast[role];
            return usize::try_from(c).ok();
        }
        cast_racer(role, self.cast)
    }

    /// `0x27A820`: the race's intro on channel 0 by `which` (0 the set-up's
    /// list by mode, 1 and 2 the gate alone, 3 the riders and the gate).
    pub fn queue_intro(&mut self, which: u32, mode: usize, lib: &Library, roles: &[u32; 21], clock: &mut Rand) {
        let list: &[(u32, u32)] = match which {
            0 => INTROS.get(mode).copied().unwrap_or(&[]),
            1 | 2 => &[(5, 0)],
            3 => &[(4, 3), (5, 0)],
            _ => &[],
        };
        for &(s, f) in list {
            self.queue(0, s, f, [-1; 3], false, lib, roles, clock);
        }
    }

    /// `nis_player_find` (`0x277178`): the first entry from `from` with a
    /// script (chosen and loaded now, `0x279250`); with `skipping`, entries
    /// passed over by a skip are passed. A movie entry is found as it is:
    /// with the video player free its movie is opened there
    /// (`nis_video_open`) and the entry marked loaded; with it busy, found
    /// unloaded.
    #[allow(clippy::too_many_arguments)]
    fn find(p: &mut Player, vp: Vp<'_>, from: usize, skipping: bool, lib: &Library, roles: &[u32; 21], clock: &mut Rand) -> Option<usize> {
        for k in from..p.queue.len() {
            let e = &mut p.queue[k];
            if skipping && e.flags & flags::PASSED_OVER != 0 {
                continue;
            }
            if e.script.is_some() {
                return Some(k);
            }
            if is_movie(e.situation) {
                if vp.video.open.is_none()
                    && let Some(r) = movie_record(e.situation, vp.anamorphic)
                {
                    *vp.video = Video { open: Some(e.situation), ..Video::default() };
                    vp.out.push(Output::Movie(MovieCall::Open(r.path)));
                    e.script = Some(MOVIE_OPEN);
                }
                return Some(k);
            }
            e.script = lib.choose(e.situation, &entry_roles(roles, e.cast), vp.plays, clock).filter(|&s| lib.script(s).is_some());
            e.asked = lib.asks(e.script, vp.polls);
            if e.script.is_some() {
                return Some(k);
            }
        }
        None
    }

    /// `scriptengine_poll_loads` (`0x278640`, early in each GameModule
    /// tick): the BIGs asked for before it attached (the port's reads take
    /// no time).
    pub fn poll_loads(&mut self) {
        self.polls += 1;
    }

    /// Whether an entry's script is in (its slot past state 1).
    fn attached(e: &Entry, polls: u64) -> bool {
        e.asked.is_none_or(|a| polls > a)
    }

    /// `nis_player_load_tick` (`0x2774A0`): a loading player (state 1)
    /// whose first entry's script is in is loaded (2).
    fn load_tick(p: &mut Player, polls: u64) {
        if p.state == 1 && p.queue.first().is_none_or(|e| Self::attached(e, polls)) {
            p.state = 2;
        }
    }

    /// `0x278C60` (`nis_player_prepare` `0x275F98` with 0): an idle player
    /// readies its first entry with a script (those before it dropped):
    /// loaded (2) when its script is registered, else loading (1) until
    /// its own BIG is in (a loading one is looked at again first).
    pub fn prepare(&mut self, ch: usize, lib: &Library, roles: &[u32; 21], clock: &mut Rand) -> u8 {
        let polls = self.polls;
        let p = &mut self.players[ch];
        Self::load_tick(p, polls);
        if p.state != 0 {
            return p.state;
        }
        p.autostart = 0;
        if p.queue.is_empty() {
            return 0;
        }
        let Some(k) = Self::find(p, vp!(self), 0, false, lib, roles, clock) else {
            self.stop(ch, true);
            return self.players[ch].state;
        };
        let p = &mut self.players[ch];
        p.queue.drain(..k);
        p.state = if Self::attached(&p.queue[0], polls) { 2 } else { 1 };
        p.next = Self::find(p, vp!(self), 1, false, lib, roles, clock);
        p.state
    }

    /// `0x278C90`: the player started (`0x2760B0`), the engine's playing
    /// one unless it doesn't (gp+0xA84 meanwhile).
    pub fn start(&mut self, ch: usize, with_transition: bool, now: bool, lib: &Library, clock: &mut Rand, places: &dyn Places) -> u8 {
        self.active = Some(ch);
        self.playing = true;
        let state = self.start_player(ch, with_transition, now, lib, clock, places);
        if state != 3 {
            self.active = None;
            self.playing = false;
        }
        state
    }

    /// `0x2760B0`: a loaded player plays: the HUD hidden (message 0), the
    /// first entry's script prepared; with `with_transition` its start
    /// transition (the header's `+0x08`), which holds the script for its
    /// fade in and hold; the letterbox in over the fade in (0.5 s with
    /// none); with `now` the script started.
    fn start_player(&mut self, ch: usize, with_transition: bool, now: bool, lib: &Library, clock: &mut Rand, places: &dyn Places) -> u8 {
        let polls = self.polls;
        let p = &mut self.players[ch];
        Self::load_tick(p, polls);
        if p.state != 2 {
            return p.state;
        }
        p.state = 3;
        self.out.push(Output::Hud(false));
        // A movie: the letterbox on at once (`0x2EA588`, a presenting
        // player's), then the video played; no start transition. (With
        // `now`, its first `movie_player_tick` at once, `0x2837C8`: the
        // game's ticks it with the engine's.)
        if p.queue.first().is_some_and(|e| is_movie(e.situation)) {
            self.letterbox.on();
            self.video_play();
            return 3;
        }
        let Some(script) = p.queue.first().and_then(|e| e.script) else { return 3 };
        let Some(s) = lib.script(script).cloned() else { return 3 };
        let looping = p.queue[0].flags & flags::LOOP != 0;
        let header = s.header.unwrap_or_default();
        p.seq = Some(Sequence::new(s, script, looping));
        // The view's transition stopped, then the start's.
        self.fade = None;
        // Without it, only the start transition's fade out.
        let tr = if with_transition { header.start } else { Transition { fade_in: 0, hold: 0, ..header.start } };
        let mut fade_in = 0.0;
        let mut now = now;
        p.start_frames = 0;
        // Kind 7 (the script's own fade from a captured frame, not drawn)
        // still sets the letterbox's ease by its fade in.
        if tr.lasts() && tr.kind == 7 {
            fade_in = f32::from(tr.fade_in) * FRAME;
        }
        if tr.lasts()
            && tr.kind != 7
            && let Some(wipes) = Wipe::pair(tr.kind, clock)
        {
            fade_in = f32::from(tr.fade_in) * FRAME;
            self.fade = Some(Fade { t: 0.0, fade_in, hold: f32::from(tr.hold) * FRAME, fade_out: f32::from(tr.fade_out) * FRAME, white: tr.colour == 1, pauses: 0, wipes });
            p.start_frames = i32::from(tr.fade_in) + i32::from(tr.hold);
            if p.start_frames > 0 {
                now = false;
                if let Some(q) = p.seq.as_mut() {
                    q.hold += 1;
                }
                p.start_held = true;
                p.start_wait = true;
            }
        }
        self.letterbox.ease(1.0, if fade_in > 0.0 { fade_in } else { 0.5 });
        if now {
            self.run_first_tick(ch, clock, places);
        }
        3
    }

    /// The engine's start of a sequence (`0x2787F8` → `0x282178`): its
    /// first tick at once.
    fn run_first_tick(&mut self, ch: usize, clock: &mut Rand, places: &dyn Places) {
        let steps = match self.players[ch].seq.as_mut() {
            Some(s) => seq_tick(s, &mut self.plays),
            None => return,
        };
        self.apply(ch, &steps, clock, places);
    }

    /// `0x278DC8` (`0x276590` with 1): a player stopped: its queue emptied,
    /// the letterbox off at once (playing), the HUD shown; the engine idle
    /// when it was the one playing (`0x27BCB8`).
    pub fn stop(&mut self, ch: usize, at_once: bool) {
        let p = &mut self.players[ch];
        if p.state == 3 {
            if at_once {
                self.letterbox.off();
                if p.start_wait {
                    self.fade = None;
                }
            }
            self.out.push(Output::Hud(true));
        }
        let had = p.seq.take().is_some();
        let n = self.players[ch].queue.len();
        self.pop(ch, n);
        let p = &mut self.players[ch];
        *p = Player::default();
        if had {
            self.release_cameras();
        }
        if self.active == Some(ch) {
            self.idle();
        }
    }

    /// `nis_player_pop` (`0x2772C0`): the first `n` entries dropped; a
    /// movie open among them closed (`nis_video_close`), first sending the
    /// music its record's cue for a movie still playing (none once ended).
    fn pop(&mut self, ch: usize, n: usize) {
        let n = n.min(self.players[ch].queue.len());
        let dropped: Vec<Entry> = self.players[ch].queue.drain(..n).collect();
        for e in dropped {
            if e.script != Some(MOVIE_OPEN) {
                continue;
            }
            if self.video.playing
                && let Some(r) = movie_record(e.situation, self.anamorphic)
            {
                let cue = if self.video.ended { r.cue_ended } else { r.cue_playing };
                if cue >= 0 {
                    self.out.push(Output::MusicCue(cue));
                }
            }
            self.video_close();
        }
    }

    /// A found next entry let go (`nis_player_skip`, `0x276C70`; the skip
    /// ahead's, `0x2763F8`): a script's released (the port keeps the
    /// library's), a movie open on the video player closed (its slot left
    /// marked, as the game leaves `+0x0C`).
    fn let_go(&mut self, ch: usize, k: usize) {
        if self.players[ch].queue.get(k).is_some_and(|e| e.script == Some(MOVIE_OPEN)) {
            self.video_close();
        } else if let Some(e) = self.players[ch].queue.get_mut(k) {
            e.script = None;
        }
    }

    /// `nis_video_play` (`0x2836D0`): an open movie not yet playing plays;
    /// whether the letterbox was on kept (the view's `+0x10` 1), then the
    /// letterbox off (`cutscene_trans_off`).
    fn video_play(&mut self) {
        if self.video.open.is_none() || self.video.playing {
            return;
        }
        self.video.playing = true;
        self.video.letterbox_was = self.letterbox.is_in();
        self.letterbox.off();
        self.out.push(Output::Movie(MovieCall::Play));
    }

    /// `nis_video_close` (`0x283540`): the player destroyed; one that
    /// played gives back the game-state word, the voices and the screen
    /// mode, and the letterbox on at once when it was on as it began.
    fn video_close(&mut self) {
        if self.video.open.is_none() {
            self.video = Video::default();
            return;
        }
        let played = self.video.playing;
        if played && self.video.letterbox_was {
            self.letterbox.on();
        }
        self.video = Video::default();
        self.out.push(Output::Movie(MovieCall::Close { played }));
    }

    /// `0x2838E0`: the movie open and playing has ended.
    fn video_ended(&self) -> bool {
        self.video.open.is_some() && self.video.playing && self.video.ended
    }

    /// The first entry of `ch` has played through: its sequence at its end,
    /// or its movie ended.
    fn first_finished(&self, ch: usize) -> bool {
        let p = &self.players[ch];
        if p.queue.first().is_some_and(|e| is_movie(e.situation)) {
            return self.video_ended();
        }
        p.seq.as_ref().is_some_and(Sequence::finished)
    }

    /// `0x27BCB8`: none playing, the skip's debounce cleared, gp+0xA84 0.
    fn idle(&mut self) {
        if self.active.take().is_some() {
            self.debounce = 0;
            self.playing = false;
        }
    }

    /// `nis_transport_arrive` (`0x27A718`): channel 1 moved on past the
    /// transport's departure, its transition and its flight, by the
    /// situation playing (0xC, 0x12 by three entries; 0xD, 0x13 by two;
    /// 0xE, 0x14 by one; otherwise none), the flight's end transition
    /// first (`0x278D98` → [`Self::skip_ahead`] with it); whether it moved.
    pub fn transport_arrive(&mut self, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) -> bool {
        let n = match self.situation(1, 0) {
            0xC | 0x12 => 3,
            0xD | 0x13 => 2,
            0xE | 0x14 => 1,
            _ => 0,
        };
        self.skip_ahead(1, n, true, lib, roles, clock, places);
        n != 0
    }

    /// `nis_player_skip_ahead` (`0x2763F8(player, n, with_end)`): the aim
    /// (`+0xC0`) moved on by `n` entries, no nearer than the next. Playing:
    /// a next before the aim is let go and the next found from the aim;
    /// frozen, nothing more; with `with_end` the script playing's end
    /// transition first (`0x2776A8`: while it runs the player waits, then
    /// moves on); then on to the next, or with none stopped. Not playing:
    /// the entries before the aim dropped and the player readied again
    /// (`0x275F98` with its `+0xB4`), or with none left stopped. Its state.
    #[allow(clippy::too_many_arguments)]
    pub fn skip_ahead(&mut self, ch: usize, n: usize, with_end: bool, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) -> u8 {
        let p = &mut self.players[ch];
        let mut aim = p.skip_to + n;
        if aim == p.skip_to {
            return p.state;
        }
        if let Some(next) = p.next {
            aim = aim.max(next);
        }
        if p.state == 3 {
            p.skip_to = aim;
            if let Some(next) = p.next.filter(|&next| next >= 1 && next < aim) {
                // The next's script let go (the port keeps the library's;
                // a movie's player closed), the absolute pause off, the
                // next found from the aim.
                self.let_go(ch, next);
                let p = &mut self.players[ch];
                p.next = None;
                if p.frozen {
                    p.frozen = false;
                    if let Some(s) = p.seq.as_mut() {
                        s.hold = (s.hold - 1).max(0);
                    }
                }
                p.next = Self::find(p, vp!(self), aim, false, lib, roles, clock);
            }
            if self.players[ch].frozen {
                return 3;
            }
            if with_end && self.end_transition(ch, clock) {
                return self.players[ch].state;
            }
            if self.players[ch].next.is_some() {
                self.advance_or_freeze(ch, lib, roles, clock, places);
                return self.players[ch].state;
            }
        } else {
            p.skip_to = 0;
            if aim < p.queue.len() {
                self.pop(ch, aim);
                let p = &mut self.players[ch];
                p.next = None;
                let was = p.state;
                p.state = 0;
                if was != 0 {
                    let autostart = p.autostart;
                    self.prepare(ch, lib, roles, clock);
                    self.players[ch].autostart = autostart;
                }
                return self.players[ch].state;
            }
        }
        self.stop(ch, true);
        self.players[ch].state
    }

    /// `nis_player_end_transition` (`0x2776A8`): unless one runs already,
    /// the view's transition stopped and the playing script's end
    /// transition (its header's) started: kinds 1–6 the view's transition
    /// with its wipes, the player waiting in + hold frames without holding
    /// its script (kind 7, the script's own fade, isn't drawn and doesn't
    /// wait); whether the player waits. One running: still waiting unless
    /// it holds the script (then stopped, and not).
    fn end_transition(&mut self, ch: usize, clock: &mut Rand) -> bool {
        let p = &mut self.players[ch];
        if p.start_wait {
            if !p.start_held {
                return true;
            }
            self.fade = None;
            return false;
        }
        // The view's transition stopped first, whatever follows.
        self.fade = None;
        // A movie's from its record: a fade out alone of its length
        // (`0x2E4218`: `transition_start(0, 0, length)` with its one wipe),
        // which the player doesn't wait on.
        if let Some(e) = p.queue.first().filter(|e| is_movie(e.situation)) {
            if let Some(r) = movie_record(e.situation, self.anamorphic).filter(|r| r.end_secs > 0.0 && r.end_kind != 7) {
                let wipe = Wipe::make(r.end_kind, clock);
                self.fade = Some(Fade { t: 0.0, fade_in: 0.0, hold: 0.0, fade_out: r.end_secs, white: r.end_white, pauses: 0, wipes: [None, wipe] });
                self.players[ch].start_frames = 0;
            }
            return self.players[ch].start_wait;
        }
        let Some(tr) = p.seq.as_ref().and_then(|s| s.script.header).map(|h| h.end) else { return false };
        if !tr.lasts() || tr.kind == 7 {
            return false;
        }
        let Some(wipes) = Wipe::pair(tr.kind, clock) else { return false };
        self.fade = Some(Fade { t: 0.0, fade_in: f32::from(tr.fade_in) * FRAME, hold: f32::from(tr.hold) * FRAME, fade_out: f32::from(tr.fade_out) * FRAME, white: tr.colour == 1, pauses: 0, wipes });
        let p = &mut self.players[ch];
        p.start_frames = i32::from(tr.fade_in) + i32::from(tr.hold);
        if p.start_frames > 0 {
            p.start_held = false;
            p.start_wait = true;
        }
        p.start_wait
    }

    /// `0x278B10`: the skip's debounce (`+0x554`) set (the finish's leave
    /// sets 1).
    pub fn set_skip_debounce(&mut self, n: i32) {
        self.debounce = n;
    }

    /// `0x278F48` (`0x276900`): 0 not playing, 1 playing, 2 held by the
    /// start's transition, 3 paused, 4 at its end with a next ready, 5 at
    /// its end with none.
    pub fn status(&self, ch: usize) -> u8 {
        let p = &self.players[ch];
        if p.state != 3 {
            return 0;
        }
        if p.pause != 0 {
            return 3;
        }
        let end = if p.next.is_some() { 4 } else { 5 };
        if p.skip != 0 {
            return end;
        }
        // By the first entry's flag 8 (`+0x08`, re-read 2026-10-17 from the
        // disassembly, `0x276950`): with it, 2 unless the start's
        // transition waits (`+0xB0`) at its last frame (`+0xB8`); without,
        // whether its script has finished (`0x282560`), whatever the
        // start's transition (the port read the wait for every entry, so a
        // podium at its start transition's fade out was "at its end" and
        // state 12 went on before it played).
        if p.queue.first().is_some_and(|e| e.flags & flags::LOOP != 0) {
            return if !p.start_wait || p.start_frames - 1 > 0 { 2 } else { end };
        }
        if self.first_finished(ch) { end } else { 1 }
    }

    /// The channel playing (`+0x550`, 2 for none): the speech's knock and
    /// pass lines say nothing while one is (`0x2A07A8`, `0x2A02CC`).
    pub fn playing(&self) -> Option<usize> {
        self.active
    }

    /// `0x278E70` (`nis_player_situation` `0x2766C0`): the situation of
    /// entry `k`, 28 (0x1C) for none or for any from 28 on (`slti`).
    pub fn situation(&self, ch: usize, k: usize) -> u32 {
        self.players[ch].queue.get(k).map_or(28, |e| e.situation.min(28))
    }

    /// `nis_player_frozen` (`0x276FC0`): the player playing (state 3) and
    /// frozen at its end, the next not loaded (`+0xA8`).
    pub fn frozen(&self, ch: usize) -> bool {
        let p = &self.players[ch];
        p.state == 3 && p.frozen
    }

    /// `0x278F00` (`nis_player_state` `0x2768C0`): the player's state
    /// (`+0xA4`), a loading one's looked at again first
    /// (`nis_player_load_tick`).
    pub fn load_state(&self, ch: usize) -> u8 {
        let p = &self.players[ch];
        if p.state == 1 && p.queue.first().is_none_or(|e| Self::attached(e, self.polls)) { 2 } else { p.state }
    }

    /// `0x278F70` (`0x2769D0`): the entries queued.
    pub fn count(&self, ch: usize) -> usize {
        self.players[ch].queue.len()
    }

    /// `0x278FC0`: the playing player waits on its start's transition.
    pub fn waiting(&self) -> bool {
        self.active.is_some_and(|ch| self.players[ch].start_wait)
    }

    /// `0x278D68` (`0x277930` counting): the player paused (`true`) or
    /// resumed; its script held while paused.
    pub fn pause(&mut self, ch: usize, on: bool) {
        let p = &mut self.players[ch];
        if p.state != 3 {
            return;
        }
        let was = p.pause;
        if on {
            p.pause += 1;
            if was != 0 || p.frozen {
                return;
            }
            if p.queue.first().is_some_and(|e| is_movie(e.situation)) {
                self.video_pause(true);
            } else if let Some(s) = p.seq.as_mut() {
                s.hold += 1;
            }
            self.present_pause(true);
        } else {
            if was < 1 {
                return;
            }
            p.pause -= 1;
            if p.pause != 0 || p.frozen {
                return;
            }
            if p.queue.first().is_some_and(|e| is_movie(e.situation)) {
                self.video_pause(false);
            } else if let Some(s) = p.seq.as_mut() {
                s.hold = (s.hold - 1).max(0);
            }
            self.present_pause(false);
        }
    }

    /// A presenting player's pause (`nis_player_pause` with `+0x04`): the
    /// letterbox's (`cutscene_trans_pause`) and the view's running
    /// transition's (`transition_pause` `0x2E4360`: up with `on`, down not
    /// below 0).
    fn present_pause(&mut self, on: bool) {
        self.letterbox.pause(on);
        if let Some(f) = self.fade.as_mut() {
            f.pauses = if on { f.pauses + 1 } else { (f.pauses - 1).max(0) };
        }
    }

    /// `0x2838A0`: a playing movie's pause count up or down.
    fn video_pause(&mut self, on: bool) {
        if self.video.open.is_none() || !self.video.playing {
            return;
        }
        if on {
            self.video.pause += 1;
        } else if self.video.pause != 0 {
            self.video.pause -= 1;
        }
    }

    /// The video player's tick (`0x2837C8`, `scriptengine_tick` after the
    /// sequences): the movie open, playing and not paused takes its
    /// `movie_player_tick`. Whether the game's movie ticks this tick.
    pub fn video_ticks(&self) -> bool {
        self.video.open.is_some() && self.video.playing && self.video.pause == 0
    }

    /// A tick of the engine (`scriptengine_tick`, `0x278448`): the players
    /// (`0x2769F0`), the sequences (`0x281DD8`), the camera block
    /// (`0x280E28`), then the skip: while one plays and may be skipped, a
    /// press of `NISSkip` (control 0x6F, Cross) skips it (`0x276C70`)
    /// unless the debounce runs. The screen's transition and the letterbox
    /// are not the engine's: they tick in object group 3 (`screen_tick`).
    pub fn tick(&mut self, lib: &Library, roles: &[u32; 21], clock: &mut Rand, skip: bool, places: &dyn Places) {
        for ch in 0..2 {
            self.player_tick(ch, lib, roles, clock, places);
        }
        for ch in 0..2 {
            let steps = match self.players[ch].seq.as_mut() {
                Some(s) => seq_tick(s, &mut self.plays),
                None => continue,
            };
            self.apply(ch, &steps, clock, places);
            if self.players[ch].seq.as_ref().is_some_and(|s| s.state == SeqState::None) {
                self.players[ch].seq = None;
                self.release_cameras();
            }
        }
        if let Some(ch) = self.active {
            if self.may_skip(ch) && skip && self.debounce == 0 {
                self.skip(ch, lib, roles, clock, places);
            }
            if self.players[ch].state != 3 {
                self.idle();
            }
        }
        if self.debounce > 0 {
            self.debounce -= 1;
        }
    }

    /// The view's transition (`transition_tick`, `0x2E43F0`) and the
    /// letterbox (`cutscene_trans_tick`, `0x2EA628`): both objects of group
    /// 3, which `gamemodule_tick` runs in the world's step unless the
    /// game-state word has flag 4, whether or not the script engine runs
    /// (flag 8). So under the screen before the race (kind 1, `0xFFFFFFDB`)
    /// they go on while the cinematic stands still, and under the pause
    /// (kind 2) or a movie (kind 10, `0xFFFFFFD7`) they stop.
    pub fn screen_tick(&mut self) {
        if let Some(f) = self.fade.as_mut().filter(|f| f.pauses == 0) {
            f.t += FRAME;
            if f.done() {
                self.fade = None;
            }
        }
        self.letterbox.tick();
    }

    /// Whether the HUD shows "Press X to skip" (`hud_update`'s test of
    /// the playing channel, `+0x550` not 2, and `nis_skip_prompt`
    /// `0x279008`): the skip's debounce at 0, the player skippable
    /// (`0x276D88`) and not paused (status 3).
    pub fn skip_prompt(&self) -> bool {
        self.active.is_some_and(|ch| self.debounce == 0 && self.may_skip(ch) && self.status(ch) != 3)
    }

    /// `0x278AC8`: none playing (`+0x550` 2), or the playing channel's
    /// player not playing (state 3) or its first entry pausable
    /// (`0x276DE8`, flag 4). `0x231AA8` asks it before a pause offers its
    /// menu.
    pub fn pausable(&self) -> bool {
        self.active.is_none_or(|ch| {
            let p = &self.players[ch];
            p.state != 3 || p.queue.first().is_some_and(|e| e.flags & flags::PAUSABLE != 0)
        })
    }

    /// `0x276D88`: playing, the first entry skippable and not frozen.
    fn may_skip(&self, ch: usize) -> bool {
        let p = &self.players[ch];
        p.state == 3 && p.queue.first().is_some_and(|e| e.flags & flags::SKIPPABLE != 0) && !p.frozen
    }

    /// `0x276C70`: once, the next entry not passed over by a skip becomes
    /// the next, and the player moves on to it.
    fn skip(&mut self, ch: usize, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) {
        let p = &mut self.players[ch];
        if p.state != 3 || p.skip != 0 || p.queue.first().is_none_or(|e| e.flags & flags::SKIPPABLE == 0) {
            return;
        }
        p.skip = 1;
        // With no next, the search from 1 runs for its loading alone and
        // the player moves on as the skip's count runs out (re-read
        // 2026-10-11: its result isn't kept).
        let Some(next) = p.next else {
            Self::find(p, vp!(self), 1, true, lib, roles, clock);
            return;
        };
        let found = Self::find(p, vp!(self), next, true, lib, roles, clock);
        if found != Some(next) {
            self.let_go(ch, next);
            self.players[ch].next = found;
        }
        if found.is_some() {
            self.advance_or_freeze(ch, lib, roles, clock, places);
        }
    }

    /// `0x2769F0`: a loaded player set to start does; a playing one waits
    /// on its start's transition, then moves on once its script is at its
    /// end (`0x277528`).
    fn player_tick(&mut self, ch: usize, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) {
        let polls = self.polls;
        let p = &mut self.players[ch];
        Self::load_tick(p, polls);
        if p.state == 2 && p.autostart != 0 {
            let with = p.autostart == 1;
            p.autostart = 0;
            self.start_player(ch, with, false, lib, clock, places);
        }
        let p = &mut self.players[ch];
        if p.state != 3 || p.pause != 0 {
            return;
        }
        if p.start_wait {
            if p.start_frames != 0 {
                p.start_frames -= 1;
                if p.start_frames == 0 && p.start_held {
                    if let Some(s) = p.seq.as_mut() {
                        s.hold = (s.hold - 1).max(0);
                    }
                    p.start_held = false;
                    if p.queue.first().is_some_and(|e| is_movie(e.situation)) {
                        self.video_play();
                    } else if p.seq.as_ref().is_some_and(|s| s.state == SeqState::Made) {
                        self.run_first_tick(ch, clock, places);
                    }
                } else if p.start_frames == 0 {
                    // An end transition's wait over (`0x2776A8` holds no
                    // script): on at once.
                    self.advance_or_freeze(ch, lib, roles, clock, places);
                    return;
                }
            }
            let p = &mut self.players[ch];
            // The wait ends with the view's transition (`+0x44` of the
            // object it holds, whoever's: a reset's that replaced it too).
            if self.fade.is_none() && !self.view_other && p.start_frames == 0 {
                p.start_held = false;
                p.start_wait = false;
            }
        }
        let p = &mut self.players[ch];
        if p.frozen {
            // On once the next is in.
            if !p.next.and_then(|n| p.queue.get(n)).is_none_or(|e| Self::attached(e, polls)) {
                return;
            }
            p.frozen = false;
            if let Some(s) = p.seq.as_mut() {
                s.hold = (s.hold - 1).max(0);
            }
            self.advance(ch, lib, roles, clock, places);
            return;
        }
        if p.skip != 0 {
            p.skip -= 1;
            if p.skip == 0 {
                if p.start_wait {
                    self.fade = None;
                    let p = &mut self.players[ch];
                    p.start_held = false;
                    p.start_wait = false;
                    p.start_frames = 0;
                }
                self.advance_or_freeze(ch, lib, roles, clock, places);
            }
            return;
        }
        // A movie ended: its end transition, then on (`0x2838E0`).
        if p.queue.first().is_some_and(|e| is_movie(e.situation)) {
            if self.video_ended() {
                self.end_transition(ch, clock);
                self.advance_or_freeze(ch, lib, roles, clock, places);
            }
            return;
        }
        if p.seq.as_ref().is_some_and(Sequence::finished) {
            self.advance_or_freeze(ch, lib, roles, clock, places);
        }
    }

    /// `0x277528`: frozen while the next loads (`0x277408`: its slot in
    /// state 1, the player's absolute pause, its script held), else on
    /// (`0x277560`).
    fn advance_or_freeze(&mut self, ch: usize, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) {
        let polls = self.polls;
        let p = &mut self.players[ch];
        if !p.frozen && p.next.and_then(|n| p.queue.get(n)).is_some_and(|e| !Self::attached(e, polls)) {
            p.frozen = true;
            if let Some(s) = p.seq.as_mut() {
                s.hold += 1;
            }
        }
        if !self.players[ch].frozen {
            self.advance(ch, lib, roles, clock, places);
        }
    }

    /// `0x277560`: with no next the player stops (`0x276590` with 0) and
    /// the letterbox eases out over 0.5 s; else the entries before the next
    /// go and its script starts at once, the one after it readied.
    fn advance(&mut self, ch: usize, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) {
        let p = &mut self.players[ch];
        let Some(next) = p.next.filter(|&n| n >= 1) else {
            let seconds = if self.fade.is_some() && p.start_wait { self.fade.map_or(0.5, |f| f.fade_in + f.hold + f.fade_out - f.t) } else { 0.5 };
            self.stop(ch, false);
            self.letterbox.ease(0.0, seconds);
            return;
        };
        p.skip = 0;
        self.pop(ch, next);
        let p = &mut self.players[ch];
        p.skip_to = p.skip_to.saturating_sub(next);
        p.next = None;
        let had = p.seq.take().is_some();
        if had {
            self.release_cameras();
        }
        let p = &mut self.players[ch];
        if p.queue.first().is_some_and(|e| is_movie(e.situation)) {
            // A movie next: played (`nis_video_play`).
            if p.start_wait {
                p.start_held = true;
            }
            self.video_play();
        } else if let Some(s) = p.queue.first().and_then(|e| e.script).and_then(|k| lib.script(k).cloned().map(|s| (k, s))) {
            let looping = p.queue[0].flags & flags::LOOP != 0;
            p.seq = Some(Sequence::new(s.1, s.0, looping));
            if p.start_wait {
                p.start_held = true;
            }
            self.run_first_tick(ch, clock, places);
        }
        let p = &mut self.players[ch];
        p.next = Self::find(p, vp!(self), 1, false, lib, roles, clock);
    }

    /// The game's side of a sequence's step: the objects' key events and
    /// ticks, by type (`0x274110`'s calls on the bound objects).
    fn apply(&mut self, ch: usize, steps: &[ObjectStep], clock: &mut Rand, places: &dyn Places) {
        let Some(seq) = self.players[ch].seq.as_ref() else { return };
        let t = seq.time;
        let script = seq.script.clone();
        let mut has_director = false;
        let mut has_camera = false;
        for st in steps {
            let o = &script.objects[st.object];
            match o.kind {
                4 => {
                    has_director = true;
                    if st.flags & (fired::INTERVAL_ON | fired::INTERVAL_OFF) != 0 {
                        self.director_keys(ch, st.object, st.flags, clock, places);
                    }
                    self.director_tick(ch, st.object, t, st.dt);
                }
                7 => {
                    if st.begun {
                        self.cues_begin(ch);
                    }
                    if st.flags != 0 {
                        self.cues(ch, st.object, st.flags);
                    }
                }
                0..=3 => has_camera = true,
                5 => {
                    if st.flags & fired::EVENT != 0 {
                        self.actor_lines(ch, st.object);
                    }
                    if st.flags & (fired::CLIP_ON | fired::CLIP_OFF) != 0 {
                        self.actor_sounds(ch, st.object, st.flags, t);
                    }
                }
                _ => {}
            }
            let _ = st.begun;
        }
        // `0x280E28`: a sequence with cameras and no director shows camera
        // 0 in slot 0.
        if has_camera && !has_director && self.slots[0].is_none() {
            self.assign(ch, 0, Some(0), places);
        }
    }

    /// The director's live intervals, newest first: (camera number, slot,
    /// start, length, kind).
    fn live_cuts(&self, ch: usize, object: usize) -> Vec<Cut> {
        let Some(seq) = self.players[ch].seq.as_ref() else { return Vec::new() };
        let Some(Track::Intervals(keys)) = seq.script.objects[object].tracks.first() else { return Vec::new() };
        seq.intervals(object, 0).iter().map(|&k| {
            let key = &keys[k];
            let byte = |i: usize| key.extra.get(i).copied().unwrap_or(0);
            let half = |i: usize| f32::from(i16::from_le_bytes([byte(i), byte(i + 1)]));
            Cut {
                number: key.value,
                slot: usize::from(key.slot).min(1),
                start: f32::from(key.start),
                length: key.length,
                kind: byte(0),
                colour: byte(1),
                hold: half(2),
                fade_in: half(4),
            }
        }).collect()
    }

    /// The director's key events (`0x281220`): an interval begun cuts to
    /// it (`0x281990`); one ended with none left lets both slots go, else
    /// those no interval holds.
    fn director_keys(&mut self, ch: usize, object: usize, fl: u32, clock: &mut Rand, places: &dyn Places) {
        let live = self.live_cuts(ch, object);
        let t = self.players[ch].seq.as_ref().map_or(0.0, |s| s.time);
        if fl & fired::INTERVAL_ON != 0
            && let Some(&head) = live.first()
        {
            self.cut(ch, head, t, clock, places);
        }
        if fl & fired::INTERVAL_OFF != 0 {
            if live.is_empty() {
                self.wipe_stop();
                self.assign(ch, 0, None, places);
                self.assign(ch, 1, None, places);
            } else {
                let held: u32 = live.iter().fold(0, |m, c| m | 1 << c.slot);
                for slot in 0..2 {
                    if held & 1 << slot == 0 {
                        self.assign(ch, slot, None, places);
                    }
                }
            }
        }
    }

    /// `0x281990` (`director_cut`): the other slot's camera to weight 0
    /// (kinds below 7) or let go; the interval's camera into its slot. Kind
    /// 8 or no length: done. Else the director blends (`+0xE8`): kind 0 in
    /// its tick; kinds 1–6 through the view's transition with the wipe's
    /// bytes (`transition_obj_start`: `t` the frames since the interval
    /// began, in its i16 `+0x04`, the interval's length, hold its i16
    /// `+0x02`, the kind and colour its bytes 0 and 1); kind 7 through
    /// `trans_start` (the length, no hold, the colour the object's last).
    fn cut(&mut self, ch: usize, c: Cut, t: f32, clock: &mut Rand, places: &dyn Places) {
        let other = 1 - c.slot;
        if c.kind < 7 {
            if let Some(o) = self.slots[other] {
                self.cams[o].weight = 0.0;
            }
        } else {
            self.assign(ch, other, None, places);
        }
        self.assign(ch, c.slot, Some(c.number), places);
        self.blending = false;
        if c.kind == 8 || c.length == 0 {
            return;
        }
        self.blending = true;
        let since = t - c.start;
        let length = c.length as f32;
        match c.kind {
            0 => {}
            1..=6 => self.wipe_start(since, c.fade_in, length, c.hold, c.kind, c.colour, clock),
            _ => {
                let colour = self.wipe.colour;
                self.wipe_start(since, length, 0.0, 0.0, c.kind, colour, clock);
            }
        }
    }

    /// `transition_obj_start` (`0x282AF8`): a running wipe stopped
    /// (`transition_script_stop`); with kind 9, or `t` past `a + b + c`
    /// (frames, summed b + c + a as the code does), none; else the kind,
    /// colour and times (a the in, b the out, c the hold, each / 60) kept,
    /// the time 0, and `transition_script_start` (`0x2E48C0`): the begin
    /// count up, two wipes of the kind made (in, then out) and the view's
    /// transition started with them from 0. Kind 7 there starts a capture
    /// (`transition_start_capture`, the frozen frame), which the port
    /// doesn't draw (the object's timing kept).
    #[allow(clippy::too_many_arguments)]
    fn wipe_start(&mut self, t: f32, a: f32, b: f32, c: f32, kind: u8, colour: u8, clock: &mut Rand) {
        self.wipe_stop();
        if kind == 9 || b + c + a <= t {
            return;
        }
        self.wipe = DirectorWipe { begins: self.wipe.begins + 1, kind: Some(kind), colour, fade_in: a * FRAME, hold: c * FRAME, fade_out: b * FRAME, time: 0.0 };
        if kind == 7 {
            // One plain wipe (no draw from the clock) and the capture.
            self.fade = None;
            return;
        }
        let w_in = Wipe::make(kind, clock);
        let w_out = Wipe::make(kind, clock);
        let w = self.wipe;
        self.fade = Some(Fade { t: 0.0, fade_in: w.fade_in, hold: w.hold, fade_out: w.fade_out, white: colour == 1, pauses: 0, wipes: [w_in, w_out] });
    }

    /// `trans_start` with kind 9 (`0x282AD8` → `0x282AF8`): a running wipe's
    /// `transition_script_stop` (`0x2E4988`: the begin count down, the
    /// view's transition stopped), its kind none and its times 0.
    fn wipe_stop(&mut self) {
        if self.wipe.kind.is_some() {
            self.fade = None;
        }
        let begins = self.wipe.begins - i32::from(self.wipe.kind.is_some());
        self.wipe = DirectorWipe { begins, ..DirectorWipe::default() };
    }

    /// `transition_obj_tick` (`0x282A58`): a running wipe's time on by
    /// `dt` frames × 1/60 (gp−0x4788); once it reaches in + hold + out
    /// less 0.01 s, stopped.
    fn wipe_tick(&mut self, dt: f32) {
        if self.wipe.kind.is_none() {
            return;
        }
        let w = &mut self.wipe;
        w.time += dt * FRAME;
        if w.fade_out + w.hold + w.fade_in - WIPE_MARGIN <= w.time {
            self.wipe_stop();
        }
    }

    /// The director's tick (`0x2813C8`) while it blends, by the newest
    /// interval's kind: 0 moves its camera to (t − start) / length and the
    /// other to the rest, past its end its camera 1 and the blend over;
    /// 1–6 tick the wipe (the blend over once its begin count is 0) and
    /// show the other slot's camera alone until the interval's end
    /// (start + length), then the newest alone; 7 ticks the wipe, the
    /// blend over with it.
    fn director_tick(&mut self, ch: usize, object: usize, t: f32, dt: f32) {
        let live = self.live_cuts(ch, object);
        let Some(&c) = live.first() else { return };
        if !self.blending {
            return;
        }
        let (a, b) = (self.slots[c.slot], self.slots[1 - c.slot]);
        let end = (c.length + c.start as u32) as f32;
        match c.kind {
            0 => {
                let Some(b) = b else {
                    self.blending = false;
                    return;
                };
                let f = if end < t {
                    self.blending = false;
                    1.0
                } else {
                    (t - c.start) / c.length as f32
                };
                if let Some(a) = a {
                    self.cams[a].weight = f;
                }
                self.cams[b].weight = 1.0 - f;
            }
            1..=6 => {
                self.wipe_tick(dt);
                if self.wipe.begins < 1 {
                    self.blending = false;
                }
                let mut newest = 1.0;
                if let Some(b) = b {
                    if self.blending && t < end {
                        self.cams[b].weight = 1.0;
                        newest = 0.0;
                    } else {
                        self.cams[b].weight = 0.0;
                    }
                }
                if let Some(a) = a {
                    self.cams[a].weight = newest;
                }
            }
            7 => {
                self.wipe_tick(dt);
                if self.wipe.begins < 1 {
                    self.blending = false;
                }
            }
            _ => {}
        }
    }

    /// `0x2817F0`: a slot shows camera `number` (a free script camera taken
    /// for an empty slot), or none (number 9 too): its camera let go
    /// (`0x27D3B0` with 0, deactivated).
    fn assign(&mut self, ch: usize, slot: usize, number: Option<u32>, places: &dyn Places) {
        let number = number.filter(|&n| n != 9);
        let cam = match self.slots[slot] {
            Some(c) => c,
            None => {
                if number.is_none() {
                    return;
                }
                let Some(c) = (0..2).find(|&c| self.cams[c].object.is_none() && !self.slots.contains(&Some(c))) else { return };
                c
            }
        };
        let Some(number) = number else {
            self.deactivate(cam);
            self.slots[slot] = None;
            return;
        };
        let Some(seq) = self.players[ch].seq.as_ref() else { return };
        let found = seq.script.objects.iter().enumerate().find(|(_, o)| o.kind <= 3 && CameraExt::parse(&o.ext).is_some_and(|e| u32::from(e.number) == number));
        let Some((k, o)) = found else { return };
        if self.cams[cam].object != Some(k) {
            let ext = CameraExt::parse(&o.ext).expect("checked above");
            let own = seq.script.header.is_some_and(|h| h.own != 0);
            self.deactivate(cam);
            // `0x27D578`: weight 1, placed, pushed on the script controller.
            let c = &mut self.cams[cam];
            c.object = Some(k);
            c.weight = 1.0;
            c.jitter = Jitter::default();
            c.place(&ext, own, places);
            self.stack.insert(0, cam);
            self.cuts += 1;
        }
        self.slots[slot] = Some(cam);
    }

    /// `0x27D600`: the camera's algorithm off the script controller; with
    /// none left the chase controller is back.
    fn deactivate(&mut self, cam: usize) {
        if self.cams[cam].object.is_none() {
            return;
        }
        self.cams[cam] = ScriptCam::default();
        self.stack.retain(|&c| c != cam);
        self.cuts += 1;
        if self.stack.is_empty() {
            self.out.push(Output::ChaseBack);
        }
    }

    /// A sequence's objects ended: the camera block's (`0x281128`: both
    /// cameras let go) and the cue list's (`0x2804D8`).
    fn release_cameras(&mut self) {
        for c in 0..2 {
            self.deactivate(c);
        }
        self.slots = [None; 2];
        self.wipe_stop();
        self.blending = false;
        self.cues_end();
    }

    /// The cue list's key events (`0x280610`; tracks: 0 handlers, 1 music
    /// events, 2 audio commands, 3 sounds, 4 intervals): an interval begun
    /// sets gp+0xA88 (the snowfall's counts 0), one ended clears it; each
    /// handler fired calls the location's script by its hash; each music
    /// event but 0xFF goes to the music; each audio command but 0x11; each
    /// sound begun.
    fn cues(&mut self, ch: usize, object: usize, fl: u32) {
        let Some(seq) = self.players[ch].seq.as_ref() else { return };
        let o = &seq.script.objects[object];
        let mut out = Vec::new();
        let mut ends = Vec::new();
        let mut wait = false;
        if fl & fired::EVENT != 0 {
            for (track, wrap) in [(0usize, Output::Handler as fn(u32) -> Output), (1, Output::Music), (2, Output::Audio)] {
                if let Some(Track::Events(keys)) = o.tracks.get(track) {
                    for &k in seq.events(object, track) {
                        let v = keys[k].value;
                        if (track == 1 && v == 0xFF) || (track == 2 && v == 0x11) {
                            continue;
                        }
                        if track == 2 && v == 0x10 {
                            wait = true;
                            continue;
                        }
                        out.push(wrap(v));
                        // A handler's own word names the one its end calls.
                        if let (0, Some(end)) = (track, keys[k].extra.get(..4)) {
                            let end = u32::from_le_bytes(end.try_into().expect("four bytes"));
                            if !self.cue_ends.contains(&end) {
                                ends.push(end);
                            }
                        }
                    }
                }
            }
        }
        self.cue_ends.extend(ends);
        if wait {
            self.cue_wait = true;
        }
        if fl & fired::INTERVAL_OFF != 0 {
            self.snow_off = false;
        }
        if fl & fired::INTERVAL_ON != 0 {
            self.snow_off = true;
        }
        // The sounds (track 3): with flag 2 every voice held is asked to
        // stop but those a live key's slot names; with flag 1 each key begun
        // this step (the live list from the newest while its start isn't
        // before t) starts into its slot's voice, unless that voice still
        // plays the same sound (one playing another is stopped first).
        if let (Some(Track::Clips(keys)), Some(Some(states))) = (o.tracks.get(3), seq.objects.get(object))
            && let Some(TrackState::Clips { live, begun, .. }) = states.get(3)
        {
            if fl & fired::CLIP_OFF != 0 {
                for v in self.cue_voices.iter_mut().filter(|v| v.held) {
                    v.stop = true;
                }
                for c in live {
                    if let Some(v) = self.cue_voices.get_mut(usize::from(keys[c.key].slot)) {
                        v.stop = false;
                    }
                }
            }
            if fl & fired::CLIP_ON != 0 {
                let script = self.cue_script.unwrap_or(seq.id);
                for &k in begun {
                    let key = &keys[k];
                    let voice = usize::from(key.slot);
                    let Some(v) = self.cue_voices.get_mut(voice) else { continue };
                    if v.held {
                        if v.key == key.value {
                            continue;
                        }
                        out.push(Output::CueStop(voice));
                    }
                    // Its first own byte (every sound key on the disc has
                    // one; the game reads through the pointer regardless).
                    let volume = key.extra.first().map_or(0, |&b| i32::from(b as i8)).clamp(0, 127);
                    out.push(Output::CueSound { voice, script, slot: key.value, volume });
                    *v = CueVoice { held: true, stop: false, key: key.value };
                }
            }
        }
        self.out.extend(out);
    }

    /// `rider_script_sounds` (`0x123E30`, the actor's key events, flag
    /// 0x10): each event fired on its event track (track 2) but 0x66.
    fn actor_lines(&mut self, ch: usize, object: usize) {
        let Some(seq) = self.players[ch].seq.as_ref() else { return };
        let Some(Track::Events(keys)) = seq.script.objects[object].tracks.get(2) else { return };
        let script = seq.id;
        let lines: Vec<Output> = seq
            .events(object, 2)
            .iter()
            .map(|&k| &keys[k])
            .filter(|k| k.value != 0x66)
            .map(|k| Output::ActorLine { script, object, line: k.value, role: k.extra.first().copied().unwrap_or(0) })
            .collect();
        self.out.extend(lines);
    }

    /// `rider_anim_sounds` (`0x125448`, from `rider_actor_tick` after the
    /// actor's step, for a rider the object drives): with flag 1, each live
    /// key of the second clip track from the newest while its start is t
    /// started as a sound; else with flag 2, the voices no live key's slot
    /// names stopped. (Its first step, forgetting the voices that ended, is
    /// the game side's.)
    fn actor_sounds(&mut self, ch: usize, object: usize, fl: u32, t: f32) {
        let Some(seq) = self.players[ch].seq.as_ref() else { return };
        let (Some(Track::Clips(keys)), Some(Some(states))) = (seq.script.objects[object].tracks.get(1), seq.objects.get(object)) else { return };
        let Some(TrackState::Clips { live, .. }) = states.get(1) else { return };
        let script = seq.id;
        if fl & fired::CLIP_ON != 0 {
            for c in live.iter().take_while(|c| f32::from(keys[c.key].start) == t) {
                let key = &keys[c.key];
                let volume = key.extra.first().map_or(0, |&b| i32::from(b as i8)).clamp(0, 127);
                self.out.push(Output::ActorSound { script, object, voice: usize::from(key.slot), slot: key.value, volume });
            }
        } else if fl & fired::CLIP_OFF != 0 {
            let keep = live.iter().map(|c| usize::from(keys[c.key].slot)).collect();
            self.out.push(Output::ActorKeep { script, object, keep });
        }
    }

    /// `cues_begin` (`0x280458`): the handlers, the marks and the voices
    /// forgotten (not stopped), the script's sound bank kept.
    fn cues_begin(&mut self, ch: usize) {
        self.cue_ends.clear();
        self.cue_wait = false;
        self.cue_voices = Default::default();
        self.cue_clock.forget_all();
        self.cue_script = self.players[ch].seq.as_ref().map(|s| s.id);
    }

    /// A cue voice's sound started ([`Output::CueSound`] played): its
    /// length, for [`Nis::cues_tick`]'s question whether it still plays
    /// (none: the sound isn't there, as a voice not found). Counted in a
    /// tick stepped again too, where nothing is heard.
    pub fn cue_started(&mut self, voice: usize, length: &crate::sound_clock::Length) {
        self.cue_clock.start(voice, length);
    }

    /// `cues_tick` (`0x280368`, from `scriptengine_tick` after the
    /// sequences, the video player and the camera blocks): each voice asked
    /// to stop is stopped and forgotten, one no longer playing (`0x2AD278`,
    /// [`Nis::cue_clock`]) forgotten; then, with audio command 0x10's mark,
    /// the mark cleared and, when speech channel 0 is free
    /// (`speech_channel_free`), the cinematic playing skipped ahead to its
    /// next entry with its end transition (`nis_skip_ahead(engine, +0x550,
    /// 1, 1)`).
    pub fn cues_tick(&mut self, speech_free: bool, lib: &Library, roles: &[u32; 21], clock: &mut Rand, places: &dyn Places) {
        for (k, v) in self.cue_voices.iter_mut().enumerate() {
            if !v.held {
                continue;
            }
            if v.stop {
                self.out.push(Output::CueStop(k));
            } else if self.cue_clock.playing(k) {
                continue;
            }
            *v = CueVoice::default();
            self.cue_clock.forget(k);
        }
        if std::mem::take(&mut self.cue_wait)
            && speech_free
            && let Some(ch) = self.active
        {
            self.skip_ahead(ch, 1, true, lib, roles, clock, places);
        }
    }

    /// The cue list's end (`0x2804D8`): the handlers its handlers named
    /// called (theirs not "NoScript"), its sounds stopped, gp+0xA88 cleared
    /// while it had an interval.
    fn cues_end(&mut self) {
        for end in std::mem::take(&mut self.cue_ends) {
            self.out.push(Output::Handler(end));
        }
        for (k, v) in self.cue_voices.iter_mut().enumerate() {
            if v.held {
                self.out.push(Output::CueStop(k));
            }
            *v = CueVoice::default();
        }
        self.cue_clock.forget_all();
        self.cue_wait = false;
        self.cue_script = None;
        self.snow_off = false;
    }

    /// The script cameras' views on the script controller, newest first
    /// (`cam_script_ctrl_update`, `0x1693D8`): each computed from its
    /// object's curves; a subject camera looks at the rider in its role
    /// (its byte `+0x22`, [`Nis::cast`]; else the race's first), as
    /// `subject` gives it by racer.
    pub fn views(&self, subject: &dyn Fn(usize) -> Option<Subject>) -> Vec<ScriptView> {
        let Some(ch) = self.active.or_else(|| (0..2).find(|&c| self.players[c].seq.is_some())) else { return Vec::new() };
        let Some(seq) = self.players[ch].seq.as_ref() else { return Vec::new() };
        self.stack
            .iter()
            .filter_map(|&c| {
                let cam = &self.cams[c];
                let k = cam.object?;
                let o = &seq.script.objects[k];
                let ext = CameraExt::parse(&o.ext)?;
                let mut v = [0.0f32; 10];
                for (i, x) in v.iter_mut().enumerate() {
                    *x = seq.value(k, i);
                }
                let s = if o.kind == 2 { subject(o.ext.get(0x22).and_then(|&r| self.cast(usize::from(r))).unwrap_or(0)) } else { None };
                compute(o.kind, &ext, cam, &v, s)
            })
            .collect()
    }

    /// The script controller's computes' jitter steps (`cam_jitter_step_xy`
    /// and `cam_jitter_step_roll` at the end of each kind's compute), for
    /// the cameras on it, newest first, before their views are taken
    /// ([`Nis::views`]): the strengths the manual and target kinds' v8 and
    /// v9, the subject's v7 and v8; the targets from `draw` (`rand_clock`).
    pub fn cams_tick(&mut self, draw: &mut dyn FnMut() -> u32) {
        let Some(ch) = self.active.or_else(|| (0..2).find(|&c| self.players[c].seq.is_some())) else { return };
        let Some(seq) = self.players[ch].seq.as_ref() else { return };
        for &c in &self.stack {
            let cam = &mut self.cams[c];
            let Some(k) = cam.object else { continue };
            let (xy, roll) = match seq.script.objects[k].kind {
                0 | 1 => (8, 9),
                2 => (7, 8),
                _ => continue,
            };
            cam.jitter.step_xy(seq.value(k, xy), draw);
            cam.jitter.step_roll(seq.value(k, roll), draw);
        }
    }

    /// The riders cast in the script playing, as their objects stand
    /// (type 5, begun and not ended).
    pub fn actors(&self) -> Vec<Actor> {
        let Some(ch) = self.active.or_else(|| (0..2).find(|&c| self.players[c].seq.is_some())) else { return Vec::new() };
        let Some(seq) = self.players[ch].seq.as_ref() else { return Vec::new() };
        seq.script
            .objects
            .iter()
            .enumerate()
            .filter(|(k, o)| o.kind == 5 && seq.open(*k))
            .filter_map(|(k, o)| {
                let ext = ActorExt::parse(&o.ext)?;
                let clip = match (seq.live_clip(k, 0), o.tracks.first()) {
                    (Some((key, time)), Some(Track::Clips(keys))) => keys.get(key).map(|c| ActorClip { value: c.value, start: c.start, time, rate: c.rate, word: c.word, extra: c.extra.clone() }),
                    _ => None,
                };
                let mut values = [0.0; 6];
                for (i, v) in values.iter_mut().enumerate() {
                    *v = seq.value(k, 3 + i);
                }
                Some(Actor { script: seq.id, object: k, ext, clip, values, own: seq.script.header.is_some_and(|h| h.own != 0) })
            })
            .collect()
    }
}

/// What a rider driven by a cinematic (`Rider+0xAC4`, set by
/// `rider_reset_for_run` `0x123640`) keeps for the riders' tick, which runs
/// for it through the intro: its velocity from the actor step
/// (`rider_actor_step` `0x124788`) and what its own ground probe
/// (`rider_interface_probe` `0x1242B0`, phase 1) finds. Its physics mode is
/// 3, which steps nothing; its anim and pose are the actor step's.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Interface {
    /// The actor's bytes `+0x04` (`Rider+0xAD0`) and `+0x07` (`+0xAFC`: the
    /// velocity from the hips' motion).
    pub own: bool,
    pub hips: bool,
    /// The board on the ground (`+0xB00`, 1 at the begin).
    pub ground: bool,
    /// The velocity (`+0x1E0`) and the speed the last probe saw (`+0xB04`).
    pub velocity: Vec3,
    pub speed: f32,
    /// The ground normal and the one before (`+0x370`, `+0x380`), the
    /// board's side in the ground's plane (`+0x3B0`), the ground point
    /// (`+0x460`) and its own velocity (`+0x3D0`), the board root's height
    /// over it (`+0x454`), the surface (`+0x438`).
    pub normal: Vec3,
    pub prev_normal: Vec3,
    pub side: Vec3,
    pub point: Vec3,
    pub ground_vel: Vec3,
    pub height: f32,
    pub surface: u16,
    /// The patch under it and the (s, t) there (`+0x430`, `+0xAAC`,
    /// `+0xAB0`), none off the terrain.
    pub patch: Option<(u32, f32, f32)>,
    /// The hips (or the root) where the last actor step left them.
    pub last: Option<Vec3>,
    /// The board sounds' readings the probe sets (`+0x750`–`+0x75C`,
    /// [`crate::sound::Feel`]), which the loops' callbacks read in place of
    /// the ground steps'.
    pub feel: crate::sound::Feel,
}

impl Interface {
    /// The begin (`rider_reset_for_run`): `+0xB00` set, `+0xAD0` and
    /// `+0xAFC` the actor's bytes 4 and 7 (`flags`, `ActorExt::flags`); the ground's values are what the
    /// rider had (`+0x370` and the rest aren't touched), the velocity
    /// cleared.
    pub fn begin(flags: [u8; 4], normal: Vec3, side: Vec3, point: Vec3, surface: u16, patch: Option<(u32, f32, f32)>) -> Self {
        Interface {
            own: flags[0] != 0,
            hips: flags[3] != 0,
            ground: true,
            velocity: Vec3::ZERO,
            speed: 0.0,
            normal,
            prev_normal: normal,
            side,
            point,
            ground_vel: Vec3::ZERO,
            height: 0.0,
            surface,
            patch,
            last: None,
            feel: crate::sound::Feel::default(),
        }
    }

    /// `+0xAC4` set, `+0xAD0` clear and `+0xAFC` set: the test the trail
    /// (`fx_trail_on_snow` `0x2E8510`, `fx_trail_section_due` `0x2E8418`)
    /// and the spray (`fx_spray_step` `0x2DF648`, `fx_spray_request_puff`
    /// `0x2E2108`) make of an interface-driven rider.
    pub fn marks(&self) -> bool {
        !self.own && self.hips
    }

    /// The actor step's velocity (`0x124788`): with `+0xAFC` the hips'
    /// motion over the step, else the root's (the place curves' change);
    /// `at` where this step left them, `dt` the step.
    pub fn moved(&mut self, at: Vec3, dt: f32) {
        if let Some(last) = self.last
            && dt > 0.0
        {
            self.velocity = (at - last) / dt;
        }
        self.last = Some(at);
    }

    /// `rider_interface_probe` (`0x1242B0`, from `rider_tick_begin` for a
    /// rider with `+0xAC4`), at the board root bone `at` (`+0x8A0`, the pose
    /// the last actor step left), the frame's forward `forward` (`+0x1B0`):
    /// a segment along the last normal from 100 cm below the point to 200
    /// above it (`0x32DBC8`, query kind 2, pick value 0.5), picked on the
    /// rider's near set (`world_segment_pick`: the hit nearest half way,
    /// 50 cm above the point). (The point is moved first along the side by
    /// 45 × the model's scale × the lean `+0x1F0`, which the begin cleared.)
    /// The normal before is kept; a patch's hit gives the patch and its
    /// (s, t), anything else none. No hit: off the ground, the normal Z,
    /// the ground still, the surface 0. A hit: a touchdown (`+0xAFC` set,
    /// off the ground before) asks for a puff (`rider_spray_puff`
    /// `0x111AA0`) as strong as the ground's own speed there; then on the
    /// ground, with the hit's surface, normal, point and the ground's
    /// velocity, and the height of the point over it along the new normal.
    /// Either way the side is the normal × the forward made square to it.
    /// The sounds' readings ([`Interface::feel`]): none off the ground; on
    /// it the speed's × 0.00072 (`+0x75C`), the speeding up since the last
    /// probe × 0.0036 in the brake's place (`+0x750`), both held to 1, the
    /// spring's press 0.3 (`+0x758`) and no lean (`+0x754`).
    pub fn probe(&mut self, world: &ssx3_rider::collide::CollisionWorld, near: &ssx3_rider::collide::NearSet, cache: &mut ssx3_rider::collide::PatchCache, at: Vec3, forward: Vec3) -> Option<ssx3_rider::board::PuffAsk> {
        let speed = self.velocity.length();
        let n = self.normal;
        let origin = at + n * -100.0;
        let mut hits = Vec::new();
        world.near_segment_hits(near, cache, origin, n, 300.0, &mut hits);
        let hit = world.pick_nearest(hits, |h| h.t, |h| h.tri, 150.0);
        self.prev_normal = self.normal;
        self.patch = hit.as_ref().filter(|h| h.t > 0.0).and_then(|h| world.patch_hit(h, origin, n)).map(|(id, u, v, _)| (id, u, v));
        let mut puff = None;
        match hit {
            None => {
                self.ground = false;
                self.normal = Vec3::Z;
                self.ground_vel = Vec3::ZERO;
                self.surface = 0;
                self.feel = crate::sound::Feel::default();
            }
            Some(h) => {
                let ground_vel = world.motion(h.tri, h.copy, h.point);
                if self.hips && !self.ground {
                    puff = Some(ssx3_rider::board::PuffAsk { strength: ground_vel.length(), place: h.point, normal: h.outward });
                }
                self.ground = true;
                self.surface = world.tris[h.tri as usize].surface;
                self.normal = h.outward;
                self.point = h.point;
                self.ground_vel = ground_vel;
                self.height = (at - h.point).dot(self.normal);
                let brake = if self.speed < speed { ((self.speed - speed) * -0.003_600_000_2).min(1.0) } else { 0.0 };
                self.feel = crate::sound::Feel { speed: (speed * 0.000_72).min(1.0), lean: 0.0, brake, press: 0.3 };
            }
        }
        let along = (forward - self.normal * forward.dot(self.normal)).normalize_or_zero();
        self.side = self.normal.cross(along);
        self.speed = speed;
        puff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game tick as the race runs it with no game state pushed: the
    /// screen's group 3, then the engine.
    fn step(nis: &mut Nis, lib: &Library, roles: &[u32; 21], clock: &mut Rand, skip: bool, places: &dyn Places) {
        nis.screen_tick();
        nis.tick(lib, roles, clock, skip, places);
    }
    use ssx3_formats::nis::{Candidate, CurveKey, Header, IntervalKey, Object};

    #[test]
    fn an_actors_probe_finds_the_snow_under_its_board_and_loses_it_off_the_edge() {
        let mut b = ssx3_rider::collide::Builder::default();
        let sq = [Vec3::new(-500.0, -500.0, 0.0), Vec3::new(500.0, -500.0, 0.0), Vec3::new(500.0, 500.0, 0.0), Vec3::new(-500.0, 500.0, 0.0)];
        b.add_mesh(&sq, None, [[0, 1, 2], [0, 2, 3]], 2, 8, 0);
        let world = b.build(1000.0);
        let mut board = ssx3_rider::board::Board::placed(&world, Vec3::new(0.0, 0.0, 10.0), Vec3::Y, 0.0);
        let mut i = Interface::begin([0, 1, 0, 1], Vec3::Z, Vec3::X, Vec3::ZERO, 0, None);
        assert!(i.marks() && i.ground);
        // The hips moving 1 cm a tick: 60 cm/s.
        i.moved(Vec3::new(0.0, 0.0, 100.0), 1.0 / 60.0);
        i.moved(Vec3::new(0.0, 1.0, 100.0), 1.0 / 60.0);
        assert!((i.velocity - Vec3::new(0.0, 60.0, 0.0)).length() < 0.01, "{:?}", i.velocity);
        // The board 5 cm over powder (surface 2): on it, 5 cm up, no puff
        // (still ground).
        let puff = i.probe(&world, &board.contacts.near, &mut board.contacts.segment_cache, Vec3::new(0.0, 0.0, 5.0), Vec3::Y);
        assert!(i.ground && i.surface == 2 && (i.height - 5.0).abs() < 0.01 && (i.point.z).abs() < 0.01, "{i:?}");
        assert!(puff.is_none());
        // The sounds' readings: the speed's, its rise from 0 in the brake's
        // place, the press 0.3, no lean.
        let s = i.velocity.length();
        assert_eq!(i.feel, crate::sound::Feel { speed: s * 0.000_72, lean: 0.0, brake: -(0.0 - s) * 0.003_600_000_2, press: 0.3 });
        // The side is the normal × the forward.
        assert!((i.side - Vec3::Z.cross(Vec3::Y)).length() < 1e-4);
        // Off the edge: no ground, the normal Z, surface 0.
        let _ = i.probe(&world, &board.contacts.near, &mut board.contacts.segment_cache, Vec3::new(5000.0, 0.0, 5.0), Vec3::Y);
        assert!(!i.ground && i.surface == 0 && i.normal == Vec3::Z && i.patch.is_none());
        assert_eq!(i.feel, crate::sound::Feel::default());
        // Back on: a touchdown asks a puff as strong as the ground moves (0).
        let puff = i.probe(&world, &board.contacts.near, &mut board.contacts.segment_cache, Vec3::new(0.0, 0.0, 5.0), Vec3::Y);
        assert!(i.ground && puff.is_some_and(|p| p.strength == 0.0));
    }

    struct Flat;

    impl Places for Flat {
        fn mark(&self, index: usize) -> Option<(Vec3, f32, f32)> {
            (index == 1).then_some((Vec3::new(1000.0, 2000.0, 3000.0), 0.0, std::f32::consts::FRAC_PI_2))
        }
        fn ground(&self, at: Vec3) -> Option<f32> {
            Some(at.z - 50.0)
        }
    }

    fn curve(v: f32) -> Track {
        Track::Curve(vec![CurveKey { time: 0, coeffs: [0.0, 0.0, 0.0, v] }])
    }

    fn camera_ext(number: u8) -> Vec<u8> {
        let mut e = Vec::new();
        for f in [5.0f32, 50000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] {
            e.extend_from_slice(&f.to_le_bytes());
        }
        e.extend_from_slice(&[0x19, number, 0, 0]);
        e
    }

    /// A manual camera numbered 2 looking from (0, 100, 50) in its frame
    /// toward its origin, cut in by a director for `len` frames.
    fn script(len: u32, start: Transition) -> Arc<Script> {
        let cam = Object { kind: 0, length: len, ext: camera_ext(2), tracks: [0.0, 100.0, 50.0, 0.0, 0.0, 0.0, 0.0, 40.0, 0.0, 0.0].map(curve).to_vec() };
        let cut = IntervalKey { slot: 0, start: 0, end: len as u16, value: 2, length: 0, extra: vec![8, 0, 0, 0, 0, 0, 0, 0] };
        let dir = Object { kind: 4, length: len, ext: vec![0, 0, 0, 0], tracks: vec![Track::Intervals(vec![cut])] };
        Arc::new(Script { hash: 0, header: Some(Header { start, ..Default::default() }), objects: vec![cam, dir] })
    }

    fn library() -> Library {
        let none = [0u16; 21];
        let mut filter = Filter { situations: vec![Vec::new(); 6] };
        filter.situations[4] = vec![Candidate { script: 0, cast: none }, Candidate { script: 1, cast: none }];
        filter.situations[5] = vec![Candidate { script: 2, cast: none }];
        let fade = Transition { kind: 1, colour: 0, fade_in: 0, hold: 0, fade_out: 60 };
        Library { counts: vec![0; 3], filter, scripts: vec![Some(script(10, fade)), Some(script(10, fade)), Some(script(4, Transition::default()))], ..Library::default() }
    }

    /// Mark 0 at (1000, 0, 0) turned a quarter left (its x the world's y).
    struct Podium;
    impl Places for Podium {
        fn mark(&self, index: usize) -> Option<(Vec3, f32, f32)> {
            (index == 0).then_some((Vec3::new(1000.0, 0.0, 0.0), 0.0, std::f32::consts::FRAC_PI_2))
        }
        fn mark_rows(&self, index: usize) -> Option<[Vec3; 3]> {
            (index == 0).then_some([Vec3::Y, -Vec3::X, Vec3::Z])
        }
        fn ground(&self, _: Vec3) -> Option<f32> {
            Some(0.0)
        }
    }

    #[test]
    fn the_podium_places_turn_with_mark_zero() {
        let (p, a) = reference(0x15, false, &Podium);
        // (−20, −275, 280) through the rows: −20 y, +275 x.
        assert!((p - Vec3::new(1275.0, -20.0, 280.0)).length() < 1e-3, "{p}");
        assert_eq!(a, [0.0, 0.0, std::f32::consts::FRAC_PI_2]);
    }

    /// A script from its own BIG is asked for as it is wanted: the player
    /// loads (1) until the engine's next poll attaches it; at the end of a
    /// script whose next is still loading the player freezes until it is
    /// in.
    #[test]
    fn an_own_big_loads_until_the_next_poll() {
        let mut lib = library();
        lib.own.insert(2);
        let roles = [0u32; 21];
        let mut clock = Rand::seeded(1);
        let mut nis = Nis::default();
        nis.queue(0, 5, 0, [-1; 3], false, &lib, &roles, &mut clock);
        assert_eq!(nis.prepare(0, &lib, &roles, &mut clock), 1);
        assert_eq!(nis.start(0, false, true, &lib, &mut clock, &Flat), 1);
        nis.poll_loads();
        assert_eq!(nis.load_state(0), 2);
        assert_eq!(nis.start(0, false, true, &lib, &mut clock, &Flat), 3);
        // A second, wanted now: its slot made as the player finds it next.
        nis.queue(0, 5, 0, [-1; 3], false, &lib, &roles, &mut clock);
        assert_eq!(nis.players[0].next, Some(1));
        for _ in 0..8 {
            nis.tick(&lib, &roles, &mut clock, false, &Flat);
        }
        assert!(nis.players[0].frozen && nis.players[0].queue.len() == 2);
        nis.poll_loads();
        nis.tick(&lib, &roles, &mut clock, false, &Flat);
        assert!(!nis.players[0].frozen && nis.players[0].queue.len() == 1);
    }

    #[test]
    fn the_finish_queues_the_winners_podium_with_the_placed_riders() {
        let none = [0u16; 21];
        let mut lib = library();
        lib.filter.situations.resize(26, Vec::new());
        // Situation 9 made for character 2 in role 0; 7 any.
        let mut winner = none;
        winner[0] = 1 << 2;
        lib.filter.situations[9] = vec![Candidate { script: 0, cast: winner }];
        lib.filter.situations[7] = vec![Candidate { script: 1, cast: none }];
        let mut roles = [0u32; 21];
        // Racers 0–2 are characters 4, 2 and 7.
        (roles[15], roles[16], roles[17]) = (1 << 4, 1 << 2, 1 << 7);
        let mut clock = Rand::seeded(3);
        let f = FinishCast { kind: 0, mode: 0, results: true, views: 1, racers: 3, players: vec![0], human: vec![true, false, false], places: vec![1, 0, 2], order: vec![1, 0, 2], overrides: vec![0; 3], challenge: None };
        let mut nis = Nis::default();
        assert!(!nis.queue_finish(&f, &lib, &roles, &mut clock));
        // You came second: `placeshow_2nd`, the three placed riders cast.
        assert_eq!(nis.players[0].queue[0].situation, 7);
        assert_eq!(nis.players[0].queue[0].cast, [1, 0, 2]);
        nis.prepare(0, &lib, &roles, &mut clock);
        nis.start(0, false, true, &lib, &mut clock, &Podium);
        assert_eq!((nis.cast(0), nis.cast(1), nis.cast(2)), (Some(1), Some(0), Some(2)));
        // You won: your own, chosen for your character in role 0.
        let won = FinishCast { places: vec![0, 1, 2], order: vec![0, 1, 2], ..f.clone() };
        let mut nis = Nis::default();
        nis.queue_finish(&won, &lib, &roles, &mut clock);
        assert_eq!(nis.players[0].queue[0].situation, 9);
        assert_eq!(nis.prepare(0, &lib, &roles, &mut clock), 0);
        let won = FinishCast { order: vec![1, 0, 2], places: vec![1, 0, 2], human: vec![false, true, false], players: vec![1], ..f.clone() };
        let mut nis = Nis::default();
        nis.queue_finish(&won, &lib, &roles, &mut clock);
        assert_eq!(nis.prepare(0, &lib, &roles, &mut clock), 2);
        // Two players (a final of the `online` mod): the last of them in
        // the top three picks the situation, here third; the cast is the
        // three placed riders, players and AI alike.
        let two = FinishCast { order: vec![1, 2, 0], places: vec![2, 0, 1], human: vec![true, true, false], players: vec![0, 1], ..f.clone() };
        let mut nis = Nis::default();
        nis.queue_finish(&two, &lib, &roles, &mut clock);
        assert_eq!((nis.players[0].queue[0].situation, nis.players[0].queue[0].cast), (8, [1, 2, 0]));
        // Quick Play, or out of the top three: nothing.
        let mut nis = Nis::default();
        nis.queue_finish(&FinishCast { mode: 1, ..f.clone() }, &lib, &roles, &mut clock);
        nis.queue_finish(&FinishCast { places: vec![3, 0, 1], ..f.clone() }, &lib, &roles, &mut clock);
        assert_eq!(nis.count(0), 0);
        // The Big Challenge's intro when due, after the podium.
        assert!(nis.queue_finish(&FinishCast { challenge: Some(2), ..f }, &lib, &roles, &mut clock));
        assert_eq!(nis.players[0].queue.iter().map(|e| (e.situation, e.flags, e.cast[0])).collect::<Vec<_>>(), [(7, 1, 1), (0x18, 1, 2), (0x19, 3, 2)]);
    }

    #[test]
    fn the_big_challenges_intro_waits_for_its_rival_challenge() {
        // A new career's flags (bits 6–19): every rival challenge shut.
        let new = 0xF_FFC0u64;
        assert!(!challenge_intro_due(new, 1, true));
        // Peak 1's rival time challenge open, its intro not shown.
        let open = new & !(1 << 7);
        assert!(challenge_intro_due(open, 1, true));
        assert!(!challenge_intro_due(open | 1 << 4, 1, true));
        assert!(!challenge_intro_due(open, 1, false));
        assert!(challenge_intro_due(new, 3, true));
    }

    #[test]
    fn a_subject_camera_looks_at_its_rider() {
        let ext = camera_ext(2);
        let cam = ScriptCam { object: Some(0), weight: 1.0, frame: Frame::IDENTITY, angles: [0.0; 3], jitter: Jitter::default() };
        let s = Subject { root: Vec3::new(10.0, 20.0, 30.0), forward: Vec3::Y, up: Vec3::Z, scale: [0.5, 2.0] };
        let v = [1.0, 2.0, 3.0, 10.0, 100.0, 0.0, 35.0, 0.0, 0.0, 0.0];
        let view = compute(2, &CameraExt::parse(&ext).unwrap(), &cam, &v, Some(s)).unwrap();
        assert_eq!(view.eye, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(view.look, Vec3::new(10.0, 40.0, 80.0));
        assert!((view.fov - 35.0 * DEG).abs() < 1e-6);
        assert!(compute(2, &CameraExt::parse(&ext).unwrap(), &cam, &v, None).is_none());
    }

    /// The jitter (`0x160060`–`0x160460`): the first step with a strength
    /// draws (its time starts past the period), then the time runs on a
    /// sixtieth a step until past 0.05 s; the offset and roll are the
    /// time's share of the period × the targets' change; the roll's target
    /// is drawn again until it moves by 0.5; a strength of 0 clears it.
    #[test]
    fn the_script_cameras_jitter_is_a_sawtooth() {
        // Mantissas giving targets 2m − 1: 0.5 (m 0.75), 0.75 (0.875); the
        // roll's 0.25 (0.625, within 0.5 of its old 0, so drawn again), −1
        // (0); later −0.75 (0.125, within 0.5 of −1) and 0.75.
        let target = |m: f32| (1.0 + m).to_bits() & 0x7F_FFFF;
        let mut draws = vec![target(0.75), target(0.875), target(0.625), target(0.0), target(0.125), target(0.875)].into_iter();
        let mut draw = || draws.next().unwrap();
        let mut j = Jitter::default();
        j.step_xy(2.0, &mut draw);
        j.step_roll(3.0, &mut draw);
        assert_eq!((j.new, j.time), ([0.5, 0.75, -1.0], [0.0, 0.0]));
        assert_eq!((j.offset(0.0, 0.0), j.roll()), (Vec3::ZERO, 0.0));
        j.step_xy(2.0, &mut || unreachable!());
        let share = 0.016_666_668 / 0.05;
        // Yaw 0, pitch 0: the side −Y, a × the side −Z.
        let off = j.offset(0.0, 0.0);
        assert!((off - Vec3::new(0.0, -share * 0.5, -share * 0.75) * 20.0).length() < 1e-5, "{off}");
        // The roll redraws until it has moved by 0.5.
        j.time[1] = 0.0625;
        j.step_roll(3.0, &mut draw);
        assert_eq!((j.old[2], j.new[2]), (-1.0, 0.75));
        j.time[1] = 0.025;
        assert!((j.roll() - 3.0 * 0.5 * 0.007_853_982 * 1.75).abs() < 1e-7);
        j.step_xy(0.0, &mut || unreachable!());
        assert_eq!((j.offset(1.0, 0.5), j.time[0]), (Vec3::ZERO, 0.0));
    }

    /// `cCutSceneTransitionMan`: started back while easing in, the
    /// progress turns round, so the bars go back from where they were; a
    /// pause taken at rest holds the next ease, one taken while easing is
    /// cleared.
    #[test]
    fn the_letterbox_turns_round_and_keeps_its_pauses() {
        let mut l = Letterbox::default();
        l.start_out(0.5);
        for _ in 0..15 {
            l.tick();
        }
        assert!((l.amount - 0.5).abs() < 1e-5);
        l.start_back(1.0);
        assert!((l.progress - 0.5).abs() < 1e-5);
        l.tick();
        assert!((l.amount - (0.5 - FRAME)).abs() < 1e-5);
        l.pause(true);
        assert_eq!(l.pauses, 0);
        for _ in 0..40 {
            l.tick();
        }
        assert_eq!((l.state, l.amount), (0, 0.0));
        l.pause(true);
        l.start_out(0.5);
        l.tick();
        assert_eq!(l.amount, 0.0);
        l.pause(false);
        l.tick();
        assert!(l.amount > 0.0);
    }

    /// `nis_wipe_make`: an iris draws its centre (x, then y) from the
    /// clock; a pair makes the in wipe, then the out; none for kind 0.
    #[test]
    fn an_iris_draws_its_centre_from_the_clock() {
        let mut clock = Rand::seeded(5);
        let mut copy = clock;
        let (x, y) = (copy.draw() % 1000, copy.draw() % 1000);
        let w = Wipe::make(6, &mut clock);
        assert_eq!(w, Some(Wipe::Iris { centre: [x as f32 * 0.640_000_05, y as f32 * 0.480_000_02] }));
        let pair = Wipe::pair(6, &mut clock).unwrap();
        assert!(pair.iter().all(|w| matches!(w, Some(Wipe::Iris { .. }))));
        assert_eq!(Wipe::make(3, &mut clock), Some(Wipe::Slide { dx: 1, dy: 0 }));
        assert!(Wipe::pair(0, &mut clock).is_none() && Wipe::pair(8, &mut clock).is_none());
        let mut rest = Rand::seeded(5);
        for _ in 0..6 {
            rest.draw();
        }
        assert_eq!(clock.draw(), rest.draw());
    }

    #[test]
    fn the_choice_takes_the_lowest_count_at_random_among_equals() {
        let mut lib = library();
        let mut clock = Rand::seeded(7);
        let roles = [0u32; 21];
        let picks: Vec<_> = (0..20).map(|_| lib.choose(4, &roles, &[], &mut clock).unwrap()).collect();
        assert!(picks.contains(&0) && picks.contains(&1));
        lib.counts[0] = 1;
        assert!((0..20).all(|_| lib.choose(4, &roles, &[], &mut clock) == Some(1)));
        // A cast mask only plays for its rider.
        lib.filter.situations[5][0].cast[0] = 1 << 3;
        assert_eq!(lib.choose(5, &roles, &[], &mut clock), None);
        let mut cast = roles;
        cast[0] = 1 << 3;
        assert_eq!(lib.choose(5, &cast, &[], &mut clock), Some(2));
    }

    /// A course's transports (`ARA1`'s filter): no departure (12), the
    /// helicopter's transition (13, 120 frames) and its flight (14, 600
    /// frames, looping), each ending with a black fade (in 30, out 30), and
    /// an arrival (16).
    fn transport_library() -> Library {
        let none = [0u16; 21];
        let mut filter = Filter { situations: vec![Vec::new(); 17] };
        filter.situations[13] = vec![Candidate { script: 0, cast: none }];
        filter.situations[14] = vec![Candidate { script: 1, cast: none }];
        filter.situations[16] = vec![Candidate { script: 2, cast: none }];
        let fade = Transition { kind: 1, colour: 0, fade_in: 0, hold: 0, fade_out: 60 };
        let end = Transition { kind: 1, colour: 0, fade_in: 30, hold: 0, fade_out: 30 };
        let with_end = |len, start| {
            let s = script(len, start);
            let mut s = (*s).clone();
            s.header = s.header.map(|h| Header { end, own: 1, ..h });
            Arc::new(s)
        };
        Library { counts: vec![0; 3], filter, scripts: vec![Some(with_end(120, fade)), Some(with_end(600, fade)), Some(script(50, fade))], ..Library::default() }
    }

    #[test]
    fn the_transport_flies_until_the_event_is_in_then_fades_out() {
        let lib = transport_library();
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        // The helicopter's departure: 0xC has no script on a course, so the
        // transition (0xD) plays at once, then the flight loops.
        assert_eq!(nis.queue_transport(false, true, 1, &lib, &roles, &mut clock, &Flat), 3);
        assert_eq!((nis.situation(1, 0), nis.count(1)), (0xD, 2));
        for _ in 0..121 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        // A looping entry (flag 8) reads 2 while it plays (`0x276900`).
        assert_eq!((nis.situation(1, 0), nis.status(1)), (0xE, 2));
        for _ in 0..1500 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert_eq!(nis.situation(1, 0), 0xE, "the flight loops");
        // The event in: the flight's end transition, 30 frames, then the
        // player stops (no arrival queued).
        assert!(nis.transport_arrive(&lib, &roles, &mut clock, &Flat));
        assert_eq!(nis.fade.map(|f| (f.fade_in, f.fade_out)), Some((0.5, 0.5)));
        assert_eq!(nis.status(1), 2);
        for _ in 0..29 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert_eq!(nis.status(1), 5);
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        assert_eq!(nis.status(1), 0);
        // With the arrival queued (the back country's, 0x10), the fade's end
        // goes on to it instead.
        let mut nis = Nis::default();
        nis.queue_transport(false, true, 1, &lib, &roles, &mut clock, &Flat);
        for _ in 0..121 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        nis.queue(1, 0x10, flags::SKIPPABLE | flags::PASSED_OVER, [-1; 3], false, &lib, &roles, &mut clock);
        assert!(nis.transport_arrive(&lib, &roles, &mut clock, &Flat));
        for _ in 0..30 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert_eq!(nis.situation(1, 0), 0x10);
        // Under the fade's second half the wait stays (status 5), then plays.
        for _ in 0..31 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert_eq!((nis.situation(1, 0), nis.status(1)), (0x10, 1));
    }

    /// A player waiting on its start transition reads the view's
    /// transition object (`0x2769F0`, `+0x44`): a reset's that replaced
    /// the cinematic's keeps it waiting until that one ends.
    #[test]
    fn a_start_wait_waits_on_the_reset_transition_that_replaced_it() {
        // The transition (13) with a start fade in of 10 frames.
        let mut lib = transport_library();
        let mut s = (**lib.scripts[0].as_ref().unwrap()).clone();
        s.header = s.header.map(|h| Header { start: Transition { kind: 1, colour: 0, fade_in: 10, hold: 0, fade_out: 10 }, ..h });
        lib.scripts[0] = Some(Arc::new(s));
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue(1, 0xD, 0, [-1; 3], false, &lib, &roles, &mut clock);
        nis.prepare(1, &lib, &roles, &mut clock);
        nis.start(1, true, false, &lib, &mut clock, &Flat);
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        assert!(nis.waiting() && nis.fade.is_some(), "{:?}", nis.fade);
        // The reset's transition replaces the cinematic's.
        nis.fade = None;
        nis.view_other = true;
        for _ in 0..10 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert!(nis.waiting());
        nis.view_other = false;
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        assert!(!nis.waiting());
    }

    #[test]
    fn a_flight_takes_its_camera_from_section_43s_marks() {
        struct Transp;
        impl Places for Transp {
            fn mark(&self, _: usize) -> Option<(Vec3, f32, f32)> {
                Some((Vec3::ZERO, 0.0, 0.0))
            }
            fn transp_mark(&self, index: usize) -> Option<(Vec3, f32, f32)> {
                (index == 5).then_some((Vec3::new(1.0, 2.0, 3.0), 0.0, 0.0))
            }
            fn ground(&self, _: Vec3) -> Option<f32> {
                None
            }
        }
        assert_eq!(reference(0x1D, true, &Transp).0, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(reference(0x1D, false, &Transp).0, Vec3::ZERO);
        assert_eq!(reference(0x1E, true, &Transp).0, Vec3::ZERO);
    }

    #[test]
    fn references_from_0x28_take_the_rider_as_it_is_now() {
        // Happiness's arrival's shot inside the plane: script 163's
        // subject camera at reference 0x2B, the player (role 3) where the
        // script has put it, not its start.
        struct Now;
        impl Places for Now {
            fn mark(&self, _: usize) -> Option<(Vec3, f32, f32)> {
                None
            }
            fn ground(&self, _: Vec3) -> Option<f32> {
                None
            }
            fn rider(&self, _: usize) -> Option<(Vec3, f32, f32)> {
                Some((Vec3::ZERO, 0.0, 0.0))
            }
            fn rider_now(&self, role: usize) -> Option<(Vec3, f32, f32)> {
                (role == 3).then_some((Vec3::new(1.0, 2.0, 3.0), 0.25, 0.5))
            }
        }
        assert_eq!(reference(0x2B, false, &Now), (Vec3::new(1.0, 2.0, 3.0), [0.0, 0.25, 0.5]));
        assert_eq!(reference(0x2C, false, &Now), (Vec3::ZERO, [0.0; 3]));
        assert_eq!(reference(0x3D, false, &Now), (Vec3::ZERO, [0.0; 3]));
    }

    #[test]
    fn the_cue_lists_sounds_play_in_their_slots_voices() {
        use ssx3_formats::nis::{ClipKey, EventKey};
        // A cue list with two sounds in slot 1 (bank slots 0, then 2 from
        // frame 3, at 0x40) and one in slot 2 (to frame 2), and audio
        // command 0x10 at frame 4, beside the camera script's objects.
        let sound = |slot, start, end, value, volume: u8| ClipKey { slot, start, end, value, time: 0, rate: 1.0, word: 0, extra: vec![volume, 0, 0, 0] };
        let events = |keys: Vec<EventKey>| Track::Events(keys);
        let cues = Object {
            kind: 7,
            length: 10,
            ext: Vec::new(),
            tracks: vec![events(Vec::new()), events(Vec::new()), events(vec![EventKey { time: 4, value: 0x10, extra: Vec::new() }]), Track::Clips(vec![sound(1, 0, 3, 0, 0x7F), sound(2, 0, 2, 5, 0xFF), sound(1, 3, 8, 2, 0x40)]), Track::Intervals(Vec::new())],
        };
        let mut lib = library();
        let mut with_cues = (*lib.scripts[0].clone().expect("script")).clone();
        with_cues.objects.push(cues);
        lib.scripts[0] = Some(Arc::new(with_cues));
        lib.scripts[1] = lib.scripts[0].clone();
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue_intro(0, 1, &lib, &roles, &mut clock);
        nis.prepare(0, &lib, &roles, &mut clock);
        nis.start(0, true, true, &lib, &mut clock, &Flat);
        let script = nis.players[0].seq.as_ref().map(|s| s.id).expect("playing");
        let sounds = |out: &[Output]| out.iter().filter(|o| matches!(o, Output::CueSound { .. } | Output::CueStop(_))).cloned().collect::<Vec<_>>();
        // Frame 0: both begin, the negative byte held to 0.
        assert_eq!(sounds(&nis.out), [Output::CueSound { voice: 1, script, slot: 0, volume: 127 }, Output::CueSound { voice: 2, script, slot: 5, volume: 0 }]);
        // Every sound looped: each plays until stopped.
        let looped = crate::sound_clock::Length(vec![crate::sound_clock::RegionLength { samples: None, env_ticks: None }]);
        let started = |nis: &mut Nis, out: &[Output]| {
            for o in out {
                if let Output::CueSound { voice, .. } = o {
                    nis.cue_started(*voice, &looped);
                }
            }
        };
        let out = std::mem::take(&mut nis.out);
        started(&mut nis, &out);
        let mut tick = |nis: &mut Nis, free: bool| {
            step(nis, &lib, &roles, &mut clock, false, &Flat);
            let out = sounds(&nis.out);
            started(nis, &out);
            nis.cues_tick(free, &lib, &roles, &mut clock, &Flat);
            sounds(&std::mem::take(&mut nis.out))
        };
        // Frames 1, 2: slot 2's key goes at 2, its voice asked to stop and
        // stopped in the same tick.
        assert_eq!(tick(&mut nis, false), []);
        assert_eq!(tick(&mut nis, false), [Output::CueStop(2)]);
        // Frame 3: slot 1's first goes as its second begins: stopped, then
        // the new one.
        let out = tick(&mut nis, false);
        assert_eq!(out, [Output::CueStop(1), Output::CueSound { voice: 1, script, slot: 2, volume: 0x40 }]);
        // A voice that ended by itself is forgotten without a stop.
        nis.cue_started(1, &crate::sound_clock::Length::default());
        assert_eq!(tick(&mut nis, false), []);
        assert_eq!(nis.situation(0, 0), 4);
    }

    /// A cue voice's end comes from its sound's length on the race's
    /// ticks: a key begun again with the same sound is passed over while
    /// the voice plays and started once it has ended, on the same tick
    /// whatever the audio heard (none at all here), and a tick stepped
    /// again from a snapshot (a rollback) counts the starts it makes.
    #[test]
    fn a_cue_voices_end_follows_its_length_and_survives_a_rollback() {
        use crate::sound_clock::{Length, RegionLength};
        use ssx3_formats::nis::ClipKey;
        // Slot 1 plays bank slot 4 from frame 0 to 3 and again from 3 (the
        // same sound) to 40.
        let sound = |start, end| ClipKey { slot: 1, start, end, value: 4, time: 0, rate: 1.0, word: 0, extra: vec![0x7F, 0, 0, 0] };
        let none = || Track::Events(Vec::new());
        let cues = Object { kind: 7, length: 60, ext: Vec::new(), tracks: vec![none(), none(), none(), Track::Clips(vec![sound(0, 3), sound(3, 40)]), Track::Intervals(Vec::new())] };
        let mut lib = library();
        let mut with_cues = (*lib.scripts[0].clone().expect("script")).clone();
        with_cues.objects.push(cues);
        lib.scripts[0] = Some(Arc::new(with_cues));
        lib.scripts[1] = lib.scripts[0].clone();
        let roles = [0u32; 21];
        // Each tick as the game steps it: the clock, the step, the starts
        // of the sounds it asked for, the cue list's tick.
        let tick = |nis: &mut Nis, clock: &mut Rand, length: &Length| {
            nis.cue_clock.tick(false);
            step(nis, &lib, &roles, clock, false, &Flat);
            let out = std::mem::take(&mut nis.out);
            for o in &out {
                if let Output::CueSound { voice, .. } = o {
                    nis.cue_started(*voice, length);
                }
            }
            nis.cues_tick(true, &lib, &roles, clock, &Flat);
            out.into_iter().chain(std::mem::take(&mut nis.out)).filter(|o| matches!(o, Output::CueSound { .. } | Output::CueStop(_))).collect::<Vec<_>>()
        };
        let run = |samples: u64, rollback: bool| {
            let length = Length(vec![RegionLength { samples: Some(samples), env_ticks: None }]);
            let mut clock = Rand::seeded(1);
            let mut nis = Nis::default();
            nis.queue_intro(0, 1, &lib, &roles, &mut clock);
            nis.prepare(0, &lib, &roles, &mut clock);
            nis.start(0, true, true, &lib, &mut clock, &Flat);
            for o in std::mem::take(&mut nis.out) {
                if let Output::CueSound { voice, .. } = o {
                    nis.cue_started(voice, &length);
                }
            }
            let mut seen = Vec::new();
            let mut t = 0;
            while t < 8 {
                if rollback && t == 2 {
                    // Ticks 2–4 predicted, then put back and stepped again.
                    let (saved, saved_clock) = (nis.clone(), clock);
                    for _ in 0..3 {
                        tick(&mut nis, &mut clock, &length);
                    }
                    (nis, clock) = (saved, saved_clock);
                }
                seen.push(tick(&mut nis, &mut clock, &length));
                t += 1;
            }
            seen
        };
        // A short sound (one tick's samples) has ended by frame 3: the key
        // begun again starts it again; a long one is still playing: passed
        // over.
        let short = run(800, false);
        let long = run(48_000, false);
        let starts = |seen: &[Vec<Output>]| seen.iter().position(|o| o.iter().any(|x| matches!(x, Output::CueSound { .. })));
        assert_eq!(starts(&short), Some(2), "{short:?}");
        assert!(matches!(short[2][..], [Output::CueSound { voice: 1, slot: 4, .. }]), "{short:?}");
        assert_eq!(starts(&long), None, "{long:?}");
        // A rollback changes nothing.
        assert_eq!(run(800, true), short);
        assert_eq!(run(48_000, true), long);
    }

    #[test]
    fn a_cast_riders_sounds_start_on_their_frame_and_stop_with_their_keys() {
        use ssx3_formats::nis::{ClipKey, EventKey};
        let sound = |slot, start, end, value| ClipKey { slot, start, end, value, time: 0, rate: 1.0, word: 0, extra: vec![0x50] };
        let rider = Object { kind: 5, length: 10, ext: vec![0; 0x20], tracks: vec![Track::Clips(Vec::new()), Track::Clips(vec![sound(0, 0, 4, 3), sound(1, 2, 8, 6)]), Track::Events(vec![EventKey { time: 1, value: 0x66, extra: vec![0] }, EventKey { time: 1, value: 101, extra: vec![3, 1, 0x32, 0] }])] };
        let mut lib = library();
        let mut with = (*lib.scripts[0].clone().expect("script")).clone();
        with.objects.push(rider);
        lib.scripts[0] = Some(Arc::new(with));
        lib.scripts[1] = lib.scripts[0].clone();
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue_intro(0, 1, &lib, &roles, &mut clock);
        nis.prepare(0, &lib, &roles, &mut clock);
        nis.start(0, true, true, &lib, &mut clock, &Flat);
        let script = nis.players[0].seq.as_ref().map(|s| s.id).expect("playing");
        let actor = |out: &[Output]| out.iter().filter(|o| matches!(o, Output::ActorSound { .. } | Output::ActorKeep { .. } | Output::ActorLine { .. })).cloned().collect::<Vec<_>>();
        assert_eq!(actor(&nis.out), [Output::ActorSound { script, object: 2, voice: 0, slot: 3, volume: 0x50 }]);
        let mut seen = Vec::new();
        for _ in 0..5 {
            nis.out.clear();
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
            seen.push(actor(&nis.out));
        }
        // Frame 1 the line (0x66 passed over); frame 2 the second sound
        // begins; frame 4 the first goes, slot 1 kept.
        assert_eq!(seen[0], [Output::ActorLine { script, object: 2, line: 101, role: 3 }]);
        assert_eq!(seen[1], [Output::ActorSound { script, object: 2, voice: 1, slot: 6, volume: 0x50 }]);
        assert_eq!(seen[3], [Output::ActorKeep { script, object: 2, keep: vec![1] }]);
    }

    #[test]
    fn a_cue_lists_command_0x10_moves_on_once_channel_0_is_free() {
        use ssx3_formats::nis::EventKey;
        let at = |time| Track::Events(vec![EventKey { time, value: 0x10, extra: Vec::new() }]);
        let none = || Track::Events(Vec::new());
        let cues = |time| Object { kind: 7, length: 10, ext: Vec::new(), tracks: vec![none(), none(), at(time), Track::Clips(Vec::new()), Track::Intervals(Vec::new())] };
        for (free, situation) in [(false, 4), (true, 5)] {
            let mut lib = library();
            let mut with_cues = (*lib.scripts[0].clone().expect("script")).clone();
            with_cues.objects.push(cues(2));
            lib.scripts[0] = Some(Arc::new(with_cues));
            lib.scripts[1] = lib.scripts[0].clone();
            let mut clock = Rand::seeded(1);
            let roles = [0u32; 21];
            let mut nis = Nis::default();
            nis.queue_intro(0, 1, &lib, &roles, &mut clock);
            nis.prepare(0, &lib, &roles, &mut clock);
            nis.start(0, true, true, &lib, &mut clock, &Flat);
            for _ in 0..2 {
                step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
                nis.cues_tick(free, &lib, &roles, &mut clock, &Flat);
            }
            // The mark is checked once, in the tick that set it.
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
            nis.cues_tick(true, &lib, &roles, &mut clock, &Flat);
            assert_eq!(nis.situation(0, 0), situation, "free {free}");
        }
    }

    #[test]
    fn the_intro_plays_its_scripts_in_turn_then_stops() {
        let lib = library();
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue_intro(0, 1, &lib, &roles, &mut clock);
        assert_eq!(nis.count(0), 2);
        assert_eq!(nis.prepare(0, &lib, &roles, &mut clock), 2);
        assert_eq!(nis.start(0, true, true, &lib, &mut clock, &Flat), 3);
        // Started: the HUD hidden, a fade from black over 1 s, the camera
        // cut in at once, placed by mark 1 on the ground below it.
        assert!(nis.out.contains(&Output::Hud(false)));
        assert_eq!(nis.fade.map(|f| (f.fade_out, f.white)), Some((1.0, false)));
        let v = nis.views(&|_| None);
        assert_eq!(v.len(), 1);
        // Mark 1 turned a quarter left: the frame's y is the world's −x.
        let eye = v[0].eye;
        assert!((eye - Vec3::new(1000.0 - 100.0, 2000.0, 3000.0 - 1000.0 - 50.0 + 50.0)).length() < 1e-2, "{eye}");
        assert!((v[0].fov - 40.0 * DEG).abs() < 1e-6);
        assert_eq!(nis.status(0), 1);
        assert_eq!(nis.situation(0, 0), 4);
        // Ten frames: at its end the tick after; then the gate's script.
        for _ in 0..9 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert_eq!(nis.status(0), 4);
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        assert_eq!((nis.situation(0, 0), nis.status(0)), (5, 1));
        assert_eq!(nis.views(&|_| None).len(), 1);
        // The gate can't be skipped; four frames on it stops: the letterbox
        // out, the HUD shown, the chase camera back.
        nis.out.clear();
        for _ in 0..6 {
            step(&mut nis, &lib, &roles, &mut clock, true, &Flat);
        }
        assert_eq!((nis.status(0), nis.load_state(0), nis.views(&|_| None).len()), (0, 0, 0));
        assert!(nis.out.contains(&Output::Hud(true)) && nis.out.contains(&Output::ChaseBack));
        assert!(!nis.playing);
    }

    /// A director's kind-1 cut (`director_cut`, `transition_obj_start`):
    /// the view's transition fades in over the wipe's in, holds, and fades
    /// out over the interval's length, the old camera shown alone until the
    /// interval's end; the director's object stops it 0.01 s early.
    #[test]
    fn a_kind_one_cut_wipes_between_the_cameras() {
        let cam = |n| Object { kind: 0, length: 60, ext: camera_ext(n), tracks: [0.0, 100.0, 50.0, 0.0, 0.0, 0.0, 0.0, 40.0, 0.0, 0.0].map(curve).to_vec() };
        let first = IntervalKey { slot: 0, start: 0, end: 60, value: 2, length: 0, extra: vec![8, 0, 0, 0, 0, 0, 0, 0] };
        // In 10 frames (`+0x04`), hold 5 (`+0x02`), white, over 20.
        let wipe = IntervalKey { slot: 1, start: 10, end: 60, value: 3, length: 20, extra: vec![1, 1, 5, 0, 10, 0, 0, 0] };
        let dir = Object { kind: 4, length: 60, ext: vec![0, 0, 0, 0], tracks: vec![Track::Intervals(vec![first, wipe])] };
        let script = Arc::new(Script { hash: 0, header: Some(Header::default()), objects: vec![cam(2), cam(3), dir] });
        let mut filter = Filter { situations: vec![Vec::new(); 5] };
        filter.situations[4] = vec![Candidate { script: 0, cast: [0; 21] }];
        let lib = Library { counts: vec![0], filter, scripts: vec![Some(script)], ..Library::default() };
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue_intro(0, 1, &lib, &roles, &mut clock);
        nis.prepare(0, &lib, &roles, &mut clock);
        nis.start(0, false, true, &lib, &mut clock, &Flat);
        let shown = |nis: &Nis| -> Vec<(usize, f32)> { nis.cams.iter().filter_map(|c| c.object.map(|o| (o, c.weight))).collect() };
        assert_eq!(shown(&nis), vec![(0, 1.0)]);
        while nis.players[0].seq.as_ref().is_some_and(|s| s.time < 10.0) {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        let f = nis.fade.expect("the wipe's transition");
        assert!(f.white && f.wipes == [Some(Wipe::Plain); 2]);
        assert_eq!((f.fade_in, f.hold, f.fade_out), (10.0 * FRAME, 5.0 * FRAME, 20.0 * FRAME));
        let mut w = shown(&nis);
        w.sort_by_key(|c| c.0);
        assert_eq!(w, vec![(0, 1.0), (1, 0.0)]);
        // At the interval's end (frame 30) the new camera alone.
        while nis.players[0].seq.as_ref().is_some_and(|s| s.time < 30.0) {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        let mut w = shown(&nis);
        w.sort_by_key(|c| c.0);
        assert_eq!(w, vec![(0, 0.0), (1, 1.0)]);
        // Its time, on from the cut's own tick, reaches 35 frames less
        // 0.01 s at frame 44: the object stops the transition then.
        while nis.players[0].seq.as_ref().is_some_and(|s| s.time < 44.0) {
            assert!(nis.fade.is_some());
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert!(nis.fade.is_none() && !nis.blending);
    }

    #[test]
    fn a_movie_entry_plays_on_the_video_player_then_the_next_script() {
        let lib = library();
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue(1, 0x1D, 3, [-1; 3], false, &lib, &roles, &mut clock);
        nis.queue(1, 5, 0, [-1; 3], false, &lib, &roles, &mut clock);
        // Readied: the movie opened (the `ws` cut outside the anamorphic
        // mode), the script after it chosen.
        assert_eq!(nis.prepare(1, &lib, &roles, &mut clock), 2);
        assert!(nis.out.contains(&Output::Movie(MovieCall::Open("data/movies/ABC1ws.mpc"))));
        assert_eq!(nis.start(1, true, false, &lib, &mut clock, &Flat), 3);
        assert!(nis.out.contains(&Output::Movie(MovieCall::Play)) && nis.video_ticks());
        assert_eq!(nis.letterbox.amount, 0.0);
        nis.out.clear();
        for _ in 0..5 {
            step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        }
        assert_eq!(nis.status(1), 1);
        // Its end: a white fade out of 2 s, the player closed (nothing for
        // the music), the letterbox back on, the next script playing.
        nis.video.ended = true;
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        assert_eq!(nis.fade.map(|f| (f.fade_in, f.fade_out, f.white)), Some((0.0, 2.0, true)));
        assert_eq!(nis.out, vec![Output::Movie(MovieCall::Close { played: true })]);
        assert_eq!(nis.letterbox.amount, 1.0);
        assert_eq!((nis.situation(1, 0), nis.status(1), nis.video.open), (5, 1, None));
    }

    #[test]
    fn skipping_a_movie_skips_what_a_skip_passes_over() {
        let lib = library();
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis { anamorphic: true, ..Nis::default() };
        nis.queue(1, 0x1E, 3, [-1; 3], false, &lib, &roles, &mut clock);
        nis.queue(1, 4, 3, [-1; 3], false, &lib, &roles, &mut clock);
        nis.prepare(1, &lib, &roles, &mut clock);
        assert!(nis.out.contains(&Output::Movie(MovieCall::Open("data/movies/DBC2.mpc"))));
        nis.start(1, true, false, &lib, &mut clock, &Flat);
        assert!(nis.skip_prompt());
        nis.out.clear();
        // Cross: the next passed over is let go, then the player stops a
        // tick on, the movie dropped while it played (music cue 0).
        step(&mut nis, &lib, &roles, &mut clock, true, &Flat);
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        assert_eq!((nis.load_state(1), nis.video.open), (0, None));
        assert!(nis.out.contains(&Output::MusicCue(0)) && nis.out.contains(&Output::Movie(MovieCall::Close { played: true })));
        assert!(!nis.playing);
    }

    #[test]
    fn a_skip_goes_on_to_the_gate() {
        let lib = library();
        let mut clock = Rand::seeded(3);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue_intro(0, 1, &lib, &roles, &mut clock);
        nis.prepare(0, &lib, &roles, &mut clock);
        nis.start(0, true, true, &lib, &mut clock, &Flat);
        step(&mut nis, &lib, &roles, &mut clock, true, &Flat);
        assert_eq!(nis.situation(0, 0), 5);
        assert_eq!(nis.views(&|_| None).len(), 1);
    }

    #[test]
    fn a_mark_faces_its_forward_row() {
        let rows = [[0.0, 1.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [5.0, 6.0, 7.0, 1.0]];
        let (p, pitch, yaw) = mark_frame(rows);
        assert_eq!((p, pitch, yaw), (Vec3::new(5.0, 6.0, 7.0), 0.0, std::f32::consts::FRAC_PI_2));
        let back = [[-1.0, -0.0, 0.0, 0.0], [0.0, -1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0; 4]];
        assert_eq!(mark_frame(back).2, -std::f32::consts::PI);
    }

    #[test]
    fn a_start_faces_its_direction() {
        let (p, pitch, yaw) = start_frame(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, -2.0, 0.0));
        assert_eq!((p, pitch, yaw), (Vec3::new(1.0, 2.0, 3.0), 0.0, -std::f32::consts::FRAC_PI_2));
        assert_eq!(start_frame(Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0)).1, -std::f32::consts::FRAC_PI_2);
        assert!((start_frame(Vec3::ZERO, Vec3::new(-1.0, 0.0, -1.0)).1 + std::f32::consts::FRAC_PI_4).abs() < 2e-5); // the game's atan series
        let race = Cast::default();
        assert_eq!(cast_racer(16, race), Some(1));
        assert_eq!(cast_racer(3, race), Some(0));
        assert_eq!(cast_racer(4, race), None);
        // A race's roles 10–14: no actors, so the AI riders.
        assert_eq!(cast_racer(10, race), Some(1));
        assert_eq!(cast_racer(14, race), Some(5));
        // A World Circuit half pipe: you and two actors (riders 1 and 2).
        let pipe = Cast { players: 1, ai: 0, actors: 2 };
        assert_eq!((cast_racer(5, pipe), cast_racer(6, pipe), cast_racer(7, pipe)), (Some(1), Some(2), None));
        assert_eq!((cast_racer(10, pipe), cast_racer(11, pipe), cast_racer(17, pipe)), (Some(1), Some(2), Some(2)));
        // A slope style: one AI rider, no actors.
        let slope = Cast { players: 1, ai: 1, actors: 0 };
        assert_eq!((cast_racer(10, slope), cast_racer(6, slope)), (Some(1), None));
        // AI riders and actors both: 5–9 the AI first, 10–14 the actors.
        let both = Cast { players: 1, ai: 1, actors: 2 };
        assert_eq!((cast_racer(5, both), cast_racer(6, both), cast_racer(10, both), cast_racer(12, both)), (Some(1), Some(2), Some(2), Some(1)));
    }

    /// A rider cast in role 15 (every rider's first), referenced to its own
    /// start (13), its clip 2 from frame 0 to 10.
    #[test]
    fn an_actor_plays_its_clip_from_its_start() {
        use ssx3_formats::nis::ClipKey;
        let mut ext = vec![16, 13, 0, 0, 0, 1, 0, 1];
        for f in [0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0] {
            ext.extend_from_slice(&f.to_le_bytes());
        }
        let clip = ClipKey { slot: 0, start: 0, end: 10, value: 2, time: 0, rate: 1.0, word: 0, extra: vec![0; 4] };
        let mut tracks = vec![Track::Clips(vec![clip]), Track::Clips(Vec::new()), Track::Events(Vec::new())];
        tracks.extend([0.0, 0.0, 30.0, 0.0, 0.0, 0.0].map(curve));
        let rider = Object { kind: 5, length: 10, ext, tracks };
        let s = Arc::new(Script { hash: 0, header: Some(Header::default()), objects: vec![rider] });
        let mut lib = library();
        lib.scripts[0] = Some(s.clone());
        lib.scripts[1] = Some(s);
        let mut clock = Rand::seeded(1);
        let roles = [0u32; 21];
        let mut nis = Nis::default();
        nis.queue_intro(0, 1, &lib, &roles, &mut clock);
        nis.prepare(0, &lib, &roles, &mut clock);
        nis.start(0, false, true, &lib, &mut clock, &Flat);
        // Its start raised its script's counter (`scriptengine_script_setup`).
        let started = nis.players[0].seq.as_ref().unwrap().id;
        assert_eq!((nis.plays[started], nis.plays.iter().sum::<u32>()), (1, 1));
        let a = nis.actors();
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].ext.role, a[0].ext.reference, a[0].ext.flags[3]), (16, 13, 1));
        assert_eq!(a[0].clip.as_ref().map(|c| (c.value, c.time)), Some((2, 0.0)));
        assert_eq!(a[0].values[2], 30.0);
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        step(&mut nis, &lib, &roles, &mut clock, false, &Flat);
        assert_eq!(nis.actors()[0].clip.as_ref().map(|c| c.time), Some(2.0));
        assert_eq!(nis.plays.iter().sum::<u32>(), 1);
        // Its reference: the start of the rider in role 15.
        struct Starts;
        impl Places for Starts {
            fn mark(&self, _: usize) -> Option<(Vec3, f32, f32)> {
                None
            }
            fn ground(&self, _: Vec3) -> Option<f32> {
                None
            }
            fn rider(&self, role: usize) -> Option<(Vec3, f32, f32)> {
                (role == 15).then_some((Vec3::new(100.0, 0.0, 0.0), 0.0, std::f32::consts::FRAC_PI_2))
            }
        }
        let (frame, angles) = object_frame([10.0, 0.0, 0.0], [0.0; 3], 13, false, &Starts);
        assert!((frame.point(Vec3::ZERO) - Vec3::new(100.0, 10.0, 0.0)).length() < 1e-4, "{:?}", frame.point(Vec3::ZERO));
        assert_eq!(angles[2], std::f32::consts::FRAC_PI_2);
    }

    #[test]
    fn a_frame_turns_then_moves() {
        let f = Frame::rotation(Vec3::Z, -std::f32::consts::FRAC_PI_2).then(&Frame::translation(Vec3::new(10.0, 0.0, 0.0)));
        // The x axis turned a quarter left is +y.
        assert!((f.point(Vec3::X) - Vec3::new(10.0, 1.0, 0.0)).length() < 1e-6);
    }

    /// The letterbox's window moves its bars and its projection's scales
    /// by one fraction, from the renderer's (0, 0, 1, 1, 1).
    #[test]
    fn letterbox_scales_follow_the_bars() {
        let mut l = Letterbox::default();
        assert_eq!(l.window(0), ScreenWindow::of_mode(0));
        l.ease(1.0, 0.5);
        for _ in 0..40 {
            l.tick();
        }
        let w = l.window(0);
        assert_eq!((w.top, w.height, w.scale), (0.125, 0.75, [0.75, 0.63]));
        l.amount = 0.5;
        let w = l.window(0);
        assert!((w.scale[1] - (1.0 + 0.63) * 0.5).abs() < 1e-6 && (w.height - (1.0 + 0.75) * 0.5).abs() < 1e-6 && (w.top - 0.0625).abs() < 1e-6);
    }

    /// The screen modes' windows (`0x377490`), and the letterbox's from
    /// each: from mode 1 the band stays and only y's scale moves; from
    /// mode 2 no band.
    #[test]
    fn the_letterbox_eases_from_the_screen_mode() {
        assert_eq!(ScreenWindow::mode_of_options(0x1208_0000), 0);
        assert_eq!(ScreenWindow::mode_of_options(0x1218_0000), 1);
        assert_eq!(ScreenWindow::mode_of_options(0x1228_0000), 2);
        assert_eq!(ScreenWindow::mode_of_options(0x1238_0000), 0);
        let l = Letterbox { amount: 1.0, ..Default::default() };
        let w = l.window(1);
        assert_eq!((w.top, w.height, w.scale), (0.125, 0.75, [0.75, 0.63]));
        let w = l.window(2);
        assert_eq!((w.top, w.height, w.scale), (0.0, 1.0, [0.75, 0.63]));
        let half = Letterbox { amount: 0.5, ..Default::default() }.window(1);
        assert_eq!((half.top, half.height, half.scale[0]), (0.125, 0.75, 0.75));
    }
}
