//! A race: riders on the grid, a countdown, the start push, standings by
//! progress along the race line, finish times, and resets. PLAN.md §4,
//! Phase 4 steps 4 and 5.
//!
//! AI riders are the game's AI (`crate::ai`): they follow the location's AI
//! paths and its events. (With a player who didn't steer, the original's field
//! took 4:01–4:03 on Snow Jam against a record of 2:57, `docs/tuning/board.md`:
//! something in its AI holds back that isn't read yet.)


use glam::Vec3;

use ssx3_rider::board::{Board, Input, Tuning};
use ssx3_rider::collide::{CollisionWorld, RESET};
use crate::ai::Brain;
use crate::line::Course;
use crate::sim::DT;
use ssx3_rider::trick::{Landing, TrickInput, TrickTuning, Tricks};
use crate::ai;

/// The autopilot's input for racer `k` (T, `--auto`): the game's AI on
/// the rider's controls, which, like the AI, doesn't tap the recover
/// button, balances on a rail by its tilt, and resets the rider when its
/// air tricks ask (the reset returned with the input, as a player's pad
/// word carries `ResetPath`, so a replay records it).
pub fn pilot_input(p: &mut Brain, rand: &mut crate::rand::Rand, race: &Race, k: usize) -> (Input, TrickInput, bool) {
    let you = &race.racers[k];
    let (mut input, tricks) = p.input(&race.course.ai, &you.board, rand);
    input.boost &= you.board.crash.is_none();
    input.recover = false;
    if you.board.rail.is_some() {
        input.steer = you.board.ai_balance();
    }
    if you.board.gate.is_some() {
        input.tuck = 1.0;
    }
    if you.board.grounded {
        (input, tricks, false)
    } else {
        let (tricks, reset, steer) = ai_air(p, &you.board, &you.tricks, rand);
        if let Some(s) = steer {
            input.steer = s;
        }
        (input, tricks, reset)
    }
}

/// The AI's controller off the ground: in the fall state (4) `ai_fall`
/// (`0x10B590`), which plans the rotation afresh each step from the air
/// ahead; in the air state (5) `ai_air` (`0x10B250`), the spin and flip held
/// as planned and the grab ([`Brain::air_tricks`]). The flag is `ai_air`'s
/// `ResetPath`; the steer, the fall's (`CruiseTurn`, which leads the fall's
/// lean): under 0.5 s from the landing (or with none found yet) and no
/// rotation planned, `ai_fall` steers toward its target as riding does
/// (`0x10B6D8`–`0x10B724`: the aim, `ai_steer`, the pad's field).
pub fn ai_air(brain: &mut Brain, board: &Board, tricks: &Tricks, rand: &mut crate::rand::Rand) -> (TrickInput, bool, Option<f32>) {
    if board.fall.falling {
        let left = time_to_land(board).unwrap_or(0.0);
        brain.fall(left, rand);
        let steer = (left < 0.5 && brain.planned() == (0.0, 0.0)).then(|| brain.fall_steer(board));
        return (TrickInput::default(), false, steer);
    }
    let (t, reset) = brain.air_tricks(tricks, board, time_to_land(board), rand);
    (t, reset, None)
}

/// Layer 2's anim's category as the port plays it
/// (`anim_current_category(…, 2)`): the crash's clip's, an Uber grind's
/// (0x15), a grab's (0x12 its start, 0x13 a tweak, 0x14 an Uber), else the
/// air anim's; the riding anims' (none of them 0x14–0x1A) as 0.
fn body_layer_category(b: &Board, t: &Tricks) -> u8 {
    if let Some(c) = b.crash {
        c.clip().category
    } else if t.uber_grind.is_some() {
        0x15
    } else if let Some(a) = t.anim {
        match a.kind {
            ssx3_rider::trick::GrabKind::Start => 0x12,
            ssx3_rider::trick::GrabKind::Tweak => 0x13,
            ssx3_rider::trick::GrabKind::Uber => 0x14,
        }
    } else {
        t.air_anim.map_or(0, |a| a.category())
    }
}

/// Where a reset puts a rider at `pos` (`rider_path_update`, `0x112D58`,
/// in state 9): of the six open paths nearest ([`ai::paths_near_open`]),
/// any for a player (`human`: `Rider+0x874`, the movement object's
/// `+0x44`), else those it is short of their last 2 m on, the one with
/// the least sum of squared distances from the rider to its nearest point
/// and to its place point 796 cm on (`path_place_point`) becomes its path
/// (`current`, its path now, kept when it wins or none does); projected onto
/// that afresh, the place point there and the direction of the path's
/// segment at the distance placed (`0x26A5E0`). Returns the path and that
/// distance, the point and the direction.
fn reset_point(course: &Course, pos: Vec3, human: bool, current: usize) -> ((usize, f32), Vec3, Vec3) {
    let mut best = (1e37f32, current.min(course.ai.len().saturating_sub(1)));
    for i in ai::paths_near_open(&course.ai, pos, 6) {
        let p = &course.ai[i];
        let (s, at, _) = p.line.project_flat(pos, &mut None);
        if human || s <= p.line.length() - 200.0 {
            let aim = p.place_point(&mut (s + 796.0));
            let score = pos.distance_squared(at) + pos.distance_squared(aim);
            if score < best.0 {
                best = (score, i);
            }
        }
    }
    let p = &course.ai[best.1];
    let mut s = p.line.project_flat(pos, &mut None).0;
    let point = p.place_point(&mut s);
    ((best.1, s), point, p.line.segment_direction(s))
}

/// The indices of `keys`, largest key first, as the game's Shell sort
/// (`0x3E5F10`) orders them: Knuth's gaps (1, 4, 13, …, `0x450E18`) from
/// the largest below the count down to 1, each an insertion sort over that
/// stride moving an element up only past smaller keys.
fn shell_sort_desc(mut keys: Vec<i32>) -> Vec<usize> {
    let n = keys.len();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut gaps = vec![1usize];
    while *gaps.last().unwrap() * 3 + 1 < n {
        let g = *gaps.last().unwrap() * 3 + 1;
        gaps.push(g);
    }
    for &gap in gaps.iter().rev() {
        for i in gap..n {
            let (key, id) = (keys[i], idx[i]);
            let mut j = i;
            while j >= gap && key > keys[j - gap] {
                keys[j] = keys[j - gap];
                idx[j] = idx[j - gap];
                j -= gap;
            }
            keys[j] = key;
            idx[j] = id;
        }
    }
    idx
}

/// A racer's save bank (`rider_profile`, `0x14A0E0`): a player's profile
/// (0 here), else bank 2, the AI riders'.
fn bank(r: &Racer) -> usize {
    if matches!(r.control, Control::Player) { 0 } else { 2 }
}

/// Seconds until the board comes down as the AI reads them (`ai_air`,
/// `ai_fall`): the predictor's `+0x98` − `+0xA0` once it has found the
/// landing or given up (`+0xAC` 1 or 3); none while it searches.
fn time_to_land(board: &Board) -> Option<f32> {
    matches!(board.landing.predictor.status, 1 | 3).then(|| board.landing.predictor.time_left())
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Control {
    /// Driven by the input passed to [`Race::step`].
    Player,
    Ai(Box<Brain>),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Racer {
    pub board: Board,
    pub control: Control,
    /// What the rider plays (`ssx3_rider::anim`), picked and stepped after each
    /// step; its pose puts the board for the touchdown.
    pub anim: ssx3_rider::anim::Anim,
    /// Progress along the port's race line (cm), for the viewer's readouts
    /// and `ride-sim`.
    pub progress: f32,
    /// Its place on the race pieces as the game tracks it
    /// ([`crate::track`]): the distance to the finish, and the finish.
    pub tracking: crate::track::Tracking,
    /// Its place (`Rider+0xEC`, 0 first), as `rider_places` ranks it every
    /// 6th tick ([`Race::rank`]); its grid slot at the start
    /// (`race_set_ranking`).
    pub place: usize,
    /// The course's length along its pieces: the distance to the finish at
    /// the start (`Rider+0x4D8`, `riders_rows_reset`).
    pub length: f32,
    /// Race time at the finish.
    pub finished: Option<f32>,
    /// Out of time or given up (`Rider+0x480`, cleared by `rider_restart`).
    pub dnf: bool,
    pub resets: usize,
    pub tricks: Tricks,
    /// Its glances at the other riders ([`ssx3_rider::glance`]).
    pub glance: ssx3_rider::glance::Glance,
    /// In shade this tick (`Rider+0x3FC`): cleared as its tick begins
    /// (`rider_tick_begin`), set by script native 74 (the tunnel volume on
    /// location 30); the lighting's shade fade reads it.
    pub shade: bool,
    /// A teleport asked for (native 34): where to and facing which way.
    teleport_to: Option<(Vec3, Vec3)>,
    /// The player's AI path, tracked as the game tracks every rider's
    /// (`rider_path_update`, by the geometric score), which the AI's
    /// preference reads (a revenge on the player).
    track: Option<Box<Brain>>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Race {
    /// The course: what the race runs on, never changed as it runs (shared
    /// by its copies, a snapshot's too).
    #[serde(skip, default = "crate::wire::course")]
    pub course: std::sync::Arc<Course>,
    pub tuning: Tuning,
    pub trick_tuning: TrickTuning,
    /// The course's scripts run beside it (their reset planes' event 2
    /// resets the riders, native 27 kind 5): the race's name-based reset
    /// planes, for runs without scripts, then stand down.
    pub scripted: bool,
    pub racers: Vec<Racer>,
    /// Seconds since the start; negative during the countdown.
    pub clock: f32,
    /// Waiting at the gate: the countdown runs, the race not yet started.
    pub counting: bool,
    /// The GameModule in its racing state (4), as its state step last
    /// left it (the HUD's flow sets it); none without one (the tools),
    /// taken as past the countdown.
    pub game_racing: Option<bool>,
    /// The riders' tick (`game_tick`: the riders' manager's `+0x08`), 0 as
    /// the countdown starts.
    pub tick: i64,
    /// Each rider's rows for the others ([`ssx3_rider::glance::Row`]).
    pub rows: Vec<[ssx3_rider::glance::Row; 6]>,
    /// The event's rival character (`ssx3_rider::rivals::event_rival`): the AI
    /// rider who punches everyone.
    pub rival_character: Option<usize>,
    /// The characters' rivalries (`ssx3_rider::rivals::Relations`), decayed as
    /// the race was set up and tallied at each knock.
    pub relations: ssx3_rider::rivals::Relations,
    /// The animations (`ssx3_rider::anim::Library`); without them the riders'
    /// clips are still picked but not posed, and the touchdown tests the root.
    #[serde(skip, default = "crate::wire::anims")]
    pub anims: Option<std::sync::Arc<ssx3_rider::anim::Library>>,
    /// Per pair of racers (the lower index first), the ticks before they
    /// may bump again (`ssx3_rider::rivals::contact`), the first punch the second
    /// and the second the first (`ssx3_rider::rivals::punch_on`).
    cool: Vec<[u32; 3]>,
    /// The game's random numbers (`rand`, [`crate::rand`]): its state at
    /// the race's start is the boot state advanced by every draw since, so
    /// a trace sets it from the game's memory (`0x4FEA30`).
    pub rand: crate::rand::Rand,
    /// The button code's switch-off (gp+0xAE8, one for every rider):
    /// [`ssx3_rider::button_code`].
    pub code_switch_off: i32,
    /// When kept (`Some`), who drew from `rand` each step and where:
    /// (tick, racer, site, draws). For checking the order against a trace.
    #[serde(skip)]
    pub draws: Option<Vec<(i64, usize, &'static str, u32)>>,
    /// The location whose WorldPainter the queries ask (gp+0x788), from
    /// your rider's ground each step; a global, so a restart keeps it.
    pub painter: crate::camera::PainterLocation,
    /// gp+0xA84 as the effects' step reads it: while a NIS plays (set by
    /// `nis_play`, cleared by `nis_stop`; `ssx3_race::nis::Nis::playing`),
    /// the loaded event's location, which the game sets; else none.
    pub nis_location: Option<u8>,
    /// The results as `race_results` (`0x23A638`) takes them, once: at the
    /// finish of the human player that ends the race ([`Self::results`]
    /// then, the riders after it in the order not yet stepped that tick);
    /// none until then, and an AI rider finishing after keeps its
    /// projected time.
    pub taken: Option<Vec<(usize, f32, bool)>>,
    /// The race's rules (`ssx3_rider::rules`, the front end's rules screen):
    /// none, a race as the game's; [`Race::set_rules`].
    pub rules: ssx3_rider::rules::Rules,
    /// The event's time limit in ticks while its timer runs (the
    /// `GameModeMan`'s `+0x78` with `+0x88` set: a trick event's,
    /// `crate::event`); none for a race.
    pub time_limit: Option<u32>,
    /// Whether the track path's finish event finishes a rider
    /// (`crate::event::finishes_at_line`, `rider_track_event` `0x10E5D8`):
    /// a race's always; World Circuit's free ride only on some events.
    pub finish_line: bool,
    /// The event's type (the set-up's `+0x4A`, `0x535612`;
    /// `crate::event::event_type`): a slope style's timed checkpoints add
    /// to its time limit.
    pub event_type: u8,
    /// Multiplayer's handler 9: each player's checkpoints (`+0x04`, two
    /// halfwords), cleared by its set-up.
    pub checkpoint_counts: [u16; 2],
    /// What `rider_restart` reads of the game mode to choose where each
    /// rider starts ([`StartMode`]); the race's (the gate) unless the
    /// caller sets it.
    pub start: StartMode,
    /// The scripts' events posted outside a step (a restart's
    /// `wscript_post_reset`), handed on with the next step's
    /// ([`RaceEvents::scripts`]).
    pub posted: Vec<(usize, ssx3_script::world::ScriptEvent)>,
    /// The actors (the riders' manager's `+0x5C`, count `+0x84`:
    /// `riders_create_actors` `0x129FF8`'s riders, which only act in the
    /// intros) while they are off (`+0x8C` clear: neither ticked nor drawn,
    /// `riders_tick` `0x128AF0` and the draw `0x1291E0` gathering them only
    /// with it); on, they are the last [`Race::actors_on`] racers.
    pub actors: Vec<Racer>,
    pub actors_on: usize,
    /// The ticks the computer riders made anew still owe their set-up
    /// (`riders_setup_step` `0x1296F8`: one `rider_setup` step a tick for
    /// the first rider not set up, `riders_ready` `0x12A180` false till
    /// none is left): the caller's count for each rider it makes (its
    /// outfit's load list), taken a tick at a time by the race's states
    /// that wait on them.
    #[serde(default)]
    pub setup_ticks: u32,
    /// Riders of other machines one racer meets: the `online` mod's
    /// bumping (`docs/online.md`, *Bumping*), never the game's. Empty, as
    /// in every run without that mod, it does nothing.
    #[serde(skip)]
    pub foreign: Foreign,
}

/// The seam for the `online` mod's bumping ([`Race::foreign`]): the
/// other machines' riders racer `rider` contacts in its post-step, after
/// the race's own pairs (`ssx3_rider::rivals::contact_body`, `punch_body`),
/// and the knocks they sent it, taken there (`take_knock`). What happened
/// is left in [`RaceEvents::foreign`] for the mod to send.
#[derive(Clone, Debug, Default)]
pub struct Foreign {
    pub rider: usize,
    /// Each body with its key (the mod's), its bump's and our punch's
    /// cooldowns (kept by the mod between steps).
    pub bodies: Vec<(u128, ssx3_rider::rivals::Body, [u32; 2])>,
    /// Knocks to take: from whom, the impulse, its direction, a punch.
    pub incoming: Vec<(u128, f32, Vec3, bool)>,
}

/// What a step's [`Foreign`] contacts did: with whom, and the hit (our
/// knock, or a received one's: `theirs` none; the other's to send).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForeignKnock {
    pub with: u128,
    pub hit: ssx3_rider::rivals::ForeignHit,
}

/// What `rider_restart` (`0x11D390`) reads of the game mode to choose a
/// rider's start once `rider_paths_start` has put it on its grid slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StartMode {
    /// The kind byte (`0x535610`): 4 free ride, 5 and 6 the time and
    /// points challenges; the others start in the gate.
    pub kind: u8,
    /// World Circuit (the set-up's mode `0x535611` 0).
    pub world_circuit: bool,
    /// NewRace's event record's id (its first word, the event's index).
    pub event: i32,
    /// The player's career is new (`player_career_new`, the character
    /// record's `+0x000`): slot 0's, the only rider free ride has.
    pub career_new: bool,
}

/// Where `rider_restart` starts a rider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Start {
    /// The gate (state 6, physics mode 3).
    Gate,
    /// On the path's start (`rider_reset_to_start(a, b)`: the start record
    /// of kind `b` and id `a`), riding off (`rider_reset_motion(0)`).
    Path { id: u32, kind: u8 },
    /// A new career's first drop: 2,999.9426 cm over its kind-2 start
    /// (`rider_place_above_start`), falling (state 4, physics mode 1).
    Above,
}

impl StartMode {
    /// `rider_restart`'s choice for the rider at `index` (`Rider+0x86C`).
    fn start(&self, index: u32) -> Start {
        let free_ride = self.kind == crate::event::kind::FREE_RIDE;
        if free_ride && self.career_new && self.world_circuit && self.event == 0xE {
            return Start::Above;
        }
        if !matches!(self.kind, 4..=6) {
            return Start::Gate;
        }
        // By the event: below 14 (a course) kind-2 record 1, the back
        // country (14–16) the rider's own kind-1 start, the stations
        // (17–21) kind-2 record 0, past them kind-2 record 1.
        match self.event {
            14..=16 => Start::Path { id: index, kind: 1 },
            17..=21 => Start::Path { id: 0, kind: 2 },
            _ => Start::Path { id: 1, kind: 2 },
        }
    }
}

/// Notes in the log, if kept, the draws a site made between two states.
fn note(log: &mut Option<Vec<(i64, usize, &'static str, u32)>>, tick: i64, racer: usize, site: &'static str, before: crate::rand::Rand, after: crate::rand::Rand) {
    let Some(log) = log else { return };
    if before.x != after.x {
        let mut r = before;
        let n = (1..=256).find(|_| {
            r.draw();
            r.x == after.x
        });
        log.push((tick, racer, site, n.unwrap_or(0)));
    }
}

/// What happened to whom during a step.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RaceEvents {
    pub started: bool,
    /// The countdown's beep this step (`sound_countdown`, `0x29C148`) and
    /// its count: 3 as the countdown begins (state 3's enter, `0x2349A8`,
    /// the countdown's first step), then from `gamestate_countdown_tick`
    /// (`0x234B40`) whenever the ticks to the start are a multiple of 60
    /// (count = ticks / 60): 2, 1, and 0 in the step of the go, after it.
    pub countdown: Option<u8>,
    /// Racer indices that crossed the finish.
    pub finished: Vec<usize>,
    /// Racer indices put back on the line.
    pub reset: Vec<usize>,
    /// Racer indices placed somewhere new this step (teleports, native 34):
    /// the game resets a human rider's camera then (`rider_place`).
    pub placed: Vec<usize>,
    /// Landings: racer index and how it went.
    pub landings: Vec<(usize, Landing)>,
    /// Instance parts touched (racer index), with the touch: each raises
    /// its instance's event 2 ([`crate::scripted::Scripts::touch_with`]).
    pub touches: Vec<(usize, ssx3_rider::collide::Source, ssx3_script::world::Touch)>,
    /// Each board step's own events (racer index), for the sounds; the
    /// contacts' impacts among them ([`ssx3_rider::board::Events::impact`]).
    pub steps: Vec<(usize, ssx3_rider::board::Events)>,
    /// Knocks between riders that took (bumps and punches).
    pub knocks: Vec<ssx3_rider::rivals::Knocked>,
    /// [`Race::foreign`]'s contacts this step (the `online` mod's; none
    /// without it).
    #[serde(skip)]
    pub foreign: Vec<ForeignKnock>,
    /// `aggression_tally`'s calls of `msg_aggression` (`0x1E2A50`): racer
    /// 0's record about a knocked rider risen a level, its character and
    /// points (sent in World Circuit, the caller's).
    pub aggression: Vec<(usize, i32)>,
    /// Places changed (`rider_places`): racer index, its place before and
    /// now (0 first).
    pub places: Vec<(usize, usize, usize)>,
    /// Reactions begun on layer 1 (racer index, kind; `rider_reaction`,
    /// whose kinds 1 and 2 speak).
    pub reactions: Vec<(usize, u8)>,
    /// Racers leaving the crash state on an even game tick
    /// (`state_crash_leave`, which speaks).
    pub crash_left: Vec<usize>,
    /// The riders' events for the world scripts' manager, in the order the
    /// step posts them (racer index; `docs/code/scripts.md`, *The events*):
    /// an ollie (`wscript_post_ollie` from `rider_ollie`, in the state's
    /// part of the physics), a trick named (`wscript_post_trick` from
    /// `trick_name_message`: a rail caught in the state step, a touchdown
    /// in the post-step, a stall's end in the tick), a landing
    /// (`wscript_post_landing`, at `air_touchdown`'s end after its tricks),
    /// a crash begun (`wscript_post_crash`, `state_crash_enter`), a reset
    /// (`wscript_post_reset`, `rider_reset_motion` at state 9's
    /// placement). The posters check no rider: every rider's are posted.
    pub scripts: Vec<(usize, ssx3_script::world::ScriptEvent)>,
}

/// The scripts' events a rider's step has made since `seen` (its tricks
/// named) and `crashed` (whether it was in a crash), into the step's list
/// ([`RaceEvents::scripts`]).
/// Each rider's AI path (`Rider+0xAB8`) and whether it is an AI rider's:
/// what `riders_on_path` and the revenge target's path read.
fn paths_now(racers: &[Racer]) -> Vec<Option<(usize, bool)>> {
    racers
        .iter()
        .map(|r| match &r.control {
            Control::Ai(brain) => Some((brain.path, true)),
            Control::Player => r.track.as_ref().map(|t| (t.path, false)),
        })
        .collect()
}

/// Phase 8's `rider_ai_path_update` (`0x1125C0`) for racer `k` on game
/// tick `tick`, at `pos` moving at `vel` (`+0x110`, `+0x1E0`): an AI
/// rider's path ([`ai::Brain::path_update`], drawing from `rand` with its
/// random flag), or the path the player's tracked on (the geometric
/// choice: nothing drawn). `on_path` holds the riders' paths as they stand,
/// the ones before `k` already moved on this tick, and takes `k`'s.
fn path_update(r: &mut Racer, k: usize, paths: &[ai::AiPath], on_path: &mut [Option<(usize, bool)>], (pos, vel): (Vec3, Vec3), tick: i64, rand: &mut crate::rand::Rand) {
    let others: Vec<usize> = on_path.iter().enumerate().filter(|&(j, p)| j != k && p.is_some_and(|p| p.1)).filter_map(|(_, p)| p.map(|p| p.0)).collect();
    let revenge = r.board.ai.hit_by.and_then(|j| on_path.get(j).copied().flatten()).map(|p| p.0);
    let past_finish = r.tracking.least <= 0.0;
    let (brain, ai) = match &mut r.control {
        Control::Ai(brain) => (Some(&mut **brain), true),
        Control::Player => (r.track.as_deref_mut(), false),
    };
    if let Some(b) = brain {
        (b.tick, b.past_finish) = (Some(tick), past_finish);
        b.path_update(paths, pos, vel, tick, others, revenge, ai.then_some(rand));
        if let Some(slot) = on_path.get_mut(k) {
            *slot = Some((b.path, ai));
        }
    }
}

fn post_scripts(ev: &mut RaceEvents, k: usize, r: &Racer, seen: &mut usize, crashed: &mut bool) {
    use ssx3_script::world::mission::trick_event;
    for d in r.tricks.named.iter().skip(*seen) {
        ev.scripts.push((k, trick_event(d.0)));
    }
    *seen = r.tricks.named.len();
    post_crash(ev, k, r, crashed);
}

/// `rider_ollie`'s posts (a jump, or a fall off the ground or a rail).
fn post_ollies(ev: &mut RaceEvents, k: usize, b: &mut Board) {
    for _ in 0..std::mem::take(&mut b.outbox.ollies) {
        ev.scripts.push((k, ssx3_script::world::mission::event(1)));
    }
}

fn post_crash(ev: &mut RaceEvents, k: usize, r: &Racer, crashed: &mut bool) {
    let now = r.board.crash.is_some();
    if now && !*crashed {
        ev.scripts.push((k, ssx3_script::world::mission::event(4)));
    }
    *crashed = now;
}

/// `ai_gate` (`0x10B790`): the AI's stick in the gate's state, by its grid
/// slot and the ticks to the start (180 − `game_tick`, negative once the
/// race is under way): slots 1–3 forward from 33 − 10 (slot − 1) ticks out,
/// else slots 1 and 2 back from 72 out; otherwise on every 20th tick a new
/// stick, a random number × 0.01 with a second draw its sign, kept in the
/// AI's desired speed (`+0xDF0`, [`Brain::desired`], which the riding then
/// reads until an event sets it) and packed into the pad's 6-bit field each
/// step, which in the EE's arithmetic (toward zero) mostly leaves it at
/// rest.
/// `race_go` (`0x12C028`), the gate's test that the race is under way for
/// this rider: its start delay (`Rider+0xB30`, whole seconds, the rules'
/// Head Start) at most the race's ticks since the start (`ticks`, 0 the
/// step it starts) × 1/60, truncated.
fn race_go(ticks: i64, delay: i32) -> bool {
    delay <= (ticks as f32 * 0.016_666_668) as i32
}

/// The gate's stick as the controls the port packs `GateAnticipate` from
/// (the crouch less the brake).
fn gate_input(stick: f32) -> Input {
    Input { tuck: stick.max(0.0), brake: (-stick).max(0.0), ..Input::default() }
}

fn ai_gate(slot: usize, to_start: i64, stick: &mut f32, rand: &mut crate::rand::Rand) -> f32 {
    let (t, k) = (to_start as f32, slot as f32);
    if slot <= 3 && t < 33.0 - (k - 1.0) * 10.0 {
        1.0
    } else if slot <= 2 && t < 72.0 {
        -1.0
    } else {
        if to_start.rem_euclid(20) == 0 {
            let v = ssx3_rider::fpu::mul(ssx3_rider::fpu::from_u32(rand.draw()), 0.01);
            *stick = if rand.draw() & 1 == 0 { -v } else { v };
        }
        *stick
    }
}

/// Where `rider_paths_start` (`0x112180`, with 1) puts the rider of grid
/// slot `k`: its start record (`pathman_find_start(…, 1, k)`, `0x26B308`,
/// else the first; the line's start for a course without any) moved along
/// its direction by 90 × the rider's size − 90 cm (`0x115B08`: back a
/// little for all but the biggest), and that direction.
pub fn start_point(course: &Course, k: usize, size: f32) -> (Vec3, Vec3) {
    let (pos, dir) = start_record(course, 1, k as u32);
    shifted(pos, dir, size)
}

/// A start record (`pathman_find_start(…, kind, id)`, `0x26B308`): of
/// kind 1 the grid slot's (else the first), of kind 2 [`Course::spot`]'s;
/// the line's start for a course without any.
fn start_record(course: &Course, kind: u8, id: u32) -> (Vec3, Vec3) {
    let line = || (course.line.at(0.0), course.line.direction(0.0));
    match kind {
        1 => course.starts.get(id as usize).or(course.starts.first()).copied().unwrap_or_else(line),
        _ => course.spot(id).unwrap_or_else(line),
    }
}

/// A start record's point moved along its direction by 90 × the rider's
/// size − 90 cm (`rider_start_shift`, `0x115B08`), and that direction.
fn shifted(pos: Vec3, dir: Vec3, size: f32) -> (Vec3, Vec3) {
    let shift = ssx3_rider::fpu::add(ssx3_rider::fpu::mul(size, 90.0), -90.0);
    let along = |i: usize| ssx3_rider::fpu::add(pos[i], ssx3_rider::fpu::mul(dir[i], shift));
    (Vec3::new(along(0), along(1), along(2)), dir)
}

/// `rider_place` (`height` over the ground at `point`, facing `dir`) for a
/// racer: a placed board keeping what `rider_place` leaves, the
/// character, stance, outfit, stats and who rides it, its index, the
/// ground's object and section, the button code and `+0x308`, the launch
/// direction and the tumble's "in the air".
fn replace_board(world: &CollisionWorld, r: &mut Racer, point: Vec3, dir: Vec3, height: f32) {
    let old = &r.board;
    let mut b = Board::placed(world, point, dir, height);
    (b.character, b.goofy, b.outfit_size, b.human, b.stats, b.index, b.ground.location, b.ground.section) = (old.character, old.goofy, old.outfit_size, old.human, old.stats, old.index, old.ground.location, old.ground.section);
    (b.boosts.code, b.boosts.lets_go, b.launch, b.tumble_mode.air) = (old.boosts.code, old.boosts.lets_go, old.launch, old.tumble_mode.air);
    r.board = b;
}

impl Racer {
    /// A doing on layer 1 (a grab's overlay started, the layer stopped):
    /// the clips' part ([`ssx3_rider::anim::Clips::layer1`]), and a punch or
    /// block there fading out with the rest ([`ssx3_rider::rivals::fade_layer1`]).
    fn layer1(&mut self, cmd: ssx3_rider::anim::Layer1) {
        self.anim.clips.layer1(cmd, self.board.fight.is_some());
        ssx3_rider::rivals::fade_layer1(&mut self.board, cmd.fade_time());
    }

    /// A reaction or glance started on layer 1: a punch or block fading
    /// out there fades on beneath it, over the shorter time.
    fn start_reaction(&mut self, reaction: ssx3_rider::anim::Reaction) {
        self.anim.clips.start_reaction(reaction);
        ssx3_rider::rivals::fade_layer1(&mut self.board, ssx3_rider::reaction::FADE_IN);
    }

    /// A racer as `rider_restart` (`0x11D390`) leaves its rider: placed on
    /// its grid slot (`rider_paths_start(1)`: `rider_place` with height 0 at
    /// [`start_point`], facing its direction, anim 5), and set up from there:
    /// its tracking on the race pieces from the slot's piece and its path
    /// (`+0xAB4`, `+0xAB8` and their projections), its place the slot
    /// (`race_set_ranking`), no finish, the tricks, anims and glances
    /// afresh (`trick_reset`, `anim_controller_reset`; `rider_place` clears
    /// the glance timer). What the rider keeps is `like`'s: the character,
    /// the stance (`+0x324` from the profile), the stats, the outfit's size
    /// and who rides it; an AI's controller keeps its own fields
    /// ([`Brain::restarted`]).
    fn at_start(world: &CollisionWorld, course: &Course, k: usize, like: &Board, control: Option<&Control>) -> Racer {
        let (point, dir) = start_point(course, k, like.size());
        let mut board = Board::placed(world, point, dir, 0.0);
        (board.character, board.goofy, board.outfit_size, board.human, board.stats) = (like.character, like.goofy, like.outfit_size, like.human, like.stats);
        // The ground's object and section (`+0x430`, `+0x434`) stay from the
        // last race: neither `rider_restart` nor `rider_place` clears them,
        // so a rider restarting on a course it has ridden pushes fully from
        // its first riding tick, where one from boot (49) pushes half.
        (board.ground.location, board.ground.section) = (like.ground.location, like.ground.section);
        // The machine's ground leave and touch ticks (`+0x14`, `+0x10`) and
        // the speed cap (`+0x2E4`) stay too: `rider_place` and the machine's
        // reset (`0x111890`) leave them and `rider_restart` clears neither
        // (it clears the boost pads' times, `+0x2E8`, `+0x2EC`, which a
        // placed board has at 0).
        (board.ground_mode.left_ground, board.ground_mode.touched, board.boosts.cap) = (like.ground_mode.left_ground, like.ground_mode.touched, like.boosts.cap);
        // So do the button code (`machine+0xD20`: `machine_reset`'s reset
        // of it, `0x2F6210`, is empty) and `+0x308`, the launch direction
        // (`+0x3C0`, written only by an ollie) and the tumble object's
        // "in the air" (its `+0x00`, which a board's launch reads before
        // the next tumble's entry): neither `rider_restart`, `rider_place`
        // nor `machine_reset` writes them.
        (board.boosts.code, board.boosts.lets_go, board.launch, board.tumble_mode.air) = (like.boosts.code, like.boosts.lets_go, like.launch, like.tumble_mode.air);
        // Its index in the race's list (`Rider+0x86C`): the players first.
        board.index = k as u32;
        // The AI path is the start record's (`rider_paths_start`), for the
        // players' tracking too.
        let path = course.start_path(k);
        let control = match control {
            Some(Control::Ai(brain)) => Control::Ai(Box::new(brain.restarted(&course.ai, &board, path))),
            Some(Control::Player) => Control::Player,
            None if board.human => Control::Player,
            None => Control::Ai(Box::new(Brain::at_start(&course.ai, &board, k as u32, path))),
        };
        let track = matches!(control, Control::Player).then(|| Box::new(Brain::at_start(&course.ai, &board, 0, path)));
        let piece = course.start_pieces.get(k).or(course.start_pieces.first()).copied().unwrap_or(0);
        let tracking = crate::track::Tracking::start(&course.pieces, piece, board.pos);
        let length = tracking.left;
        let tricks = Tricks::for_player(board.human);
        Racer { board, control, anim: ssx3_rider::anim::Anim::default(), progress: 0.0, tracking, place: k, length, finished: None, dnf: false, resets: 0, tricks, shade: false, teleport_to: None, glance: ssx3_rider::glance::Glance::default(), track }
    }
}

impl Race {
    /// `riders` racers on the grid (slot 0 is the player if `player`), with a
    /// countdown of `countdown` seconds, each placed on its slot as the game
    /// places it ([`Racer::at_start`]) with the first character's size;
    /// once the characters are chosen, [`Race::restart_riders`] places them
    /// again by their own sizes and [`Race::decay_rivalries`] decays their
    /// rivalries, as the set-up's leave does.
    pub fn new(world: &CollisionWorld, course: Course, tuning: Tuning, riders: usize, player: bool, countdown: f32) -> Self {
        Race::new_players(world, course, tuning, riders, usize::from(player), countdown)
    }

    /// [`Race::new`] with `players` human players in the first slots (the
    /// players first, `riders_create_players`, `0x1298E0`; two in
    /// Multiplayer, `docs/code/multiplayer.md`).
    pub fn new_players(world: &CollisionWorld, course: Course, tuning: Tuning, riders: usize, players: usize, countdown: f32) -> Self {
        let mut racers: Vec<Racer> = Vec::with_capacity(riders);
        for k in 0..riders {
            let mut like = Board::fresh(Vec3::ZERO, Vec3::X);
            like.human = k < players;
            racers.push(Racer::at_start(world, &course, k, &like, None));
        }
        // A new career's rivalries: `gamestate_setup_leave`'s
        // `aggression_decay` (outside World Circuit) is the caller's once the
        // characters are chosen ([`Race::decay_rivalries`]).
        let relations = ssx3_rider::rivals::Relations::default();
        Race { course: std::sync::Arc::new(course), tuning, trick_tuning: TrickTuning::default(), scripted: false, racers, clock: -countdown, counting: countdown > 0.0, game_racing: None, tick: 0, rows: (0..riders).map(|i| std::array::from_fn(|j| ssx3_rider::glance::Row { used: j != i && j < riders, ..Default::default() })).collect(), rival_character: None, relations, anims: None, cool: vec![[0; 3]; riders * riders.saturating_sub(1) / 2], rand: crate::rand::Rand::default(), code_switch_off: 0, draws: None, painter: Default::default(), nis_location: None, taken: None, rules: ssx3_rider::rules::Rules::default(), time_limit: None, finish_line: true, event_type: crate::event::event_type::RACE, checkpoint_counts: [0; 2], start: StartMode::default(), posted: Vec::new(), actors: Vec::new(), actors_on: 0, setup_ticks: 0, foreign: Foreign::default() }
    }

    /// `riders_restart(1)` (`0x1297C8`, through `riders_restart_in(3)`,
    /// `0x129768`: what `race_reset` and `gamestate_setup_leave` run, so
    /// every set-up and restart ends with it): the riders' tick 0 and every
    /// rider back through `rider_restart`, placed on its grid slot by its
    /// own size ([`Racer::at_start`]), keeping its character, stance and
    /// outfit, an AI rider its controller's fields. The game's set-up
    /// placing (`riders_setup_step`, `0x1296F8`, stepping `rider_setup` for
    /// the first rider not set up, whose last step is `rider_restart` too)
    /// only loads the riders; a restart finds them set up and goes on.
    pub fn restart_riders(&mut self, world: &CollisionWorld) {
        self.tick = 0;
        for k in 0..self.racers.len() {
            let old = &self.racers[k];
            let racer = Racer::at_start(world, &self.course, k, &old.board, Some(&old.control));
            self.racers[k] = racer;
            self.start_rider(world, k);
        }
        self.apply_rules();
    }

    /// The riders' paused step (`0x120ED8`), which poses each rider the
    /// riders' tick doesn't step (the game-state word's riders paused, or
    /// the race's flow holding them before the countdown): its anims at no
    /// time passed and its pose, so the gate's shot and the screen before
    /// the race show each rider at its slot in the gate's pose (anim 0 at
    /// the cleared rock, [`ssx3_rider::anim::Anim::gate_enter`]), its body
    /// placed by that pose rather than the bare placed frame's. `skip`:
    /// the racers a cinematic acts (posed by their clip).
    pub fn pose_held(&mut self, skip: impl Fn(usize) -> bool) {
        let anims = self.anims.clone();
        for (k, r) in self.racers.iter_mut().enumerate() {
            if !skip(k) {
                pose_racer(r, anims.as_deref(), 0.0, false);
            }
        }
    }

    /// `rider_restart` (`0x11D390`) of racer `k` alone (the transport's
    /// enter for the player): back on its grid slot ([`Racer::at_start`],
    /// keeping what the restart leaves), then started as the game mode
    /// has it.
    pub fn restart_rider(&mut self, world: &CollisionWorld, k: usize) {
        let Some(old) = self.racers.get(k) else { return };
        self.racers[k] = Racer::at_start(world, &self.course, k, &old.board, Some(&old.control));
        self.start_rider(world, k);
        self.apply_rules_to(|r| r.board.index as usize == k);
    }

    /// The end of `rider_restart` for racer `k`, just put on its grid slot
    /// ([`Racer::at_start`]): where the game mode starts it
    /// ([`StartMode`]).
    fn start_rider(&mut self, world: &CollisionWorld, k: usize) {
        match self.start.start(k as u32) {
            // `rider_restart` puts a race's rider in the gate (state 6),
            // whose entry plays anim 0 at once (the port's races without
            // a countdown, its tools' and tests', leave it on its slot).
            Start::Gate => {
                if self.counting {
                    let r = &mut self.racers[k];
                    r.anim.gate_enter(r.board.stance());
                }
            }
            // Free ride and the time and points challenges: on the
            // path's start, riding off.
            Start::Path { id, kind } => {
                let (point, dir) = start_record(&self.course, kind, id);
                self.reset_to_start(world, k, point, dir);
            }
            // A new career's first free ride at Happiness: dropped from
            // the air over its start.
            Start::Above => {
                let r = &mut self.racers[k];
                let (pos, dir) = start_record(&self.course, 2, k as u32);
                let (point, dir) = shifted(pos, dir, r.board.size());
                replace_board(world, r, point, dir, 2_999.942_6);
                // `rider_set_physics_mode(1)`, whose entry (`air_enter`,
                // `0x1399E0`) starts the landing search from the placed
                // rider at rest (`predictor_start`); the fall (state 4,
                // its entry's lead from the placed rider's lean and
                // crouch) and `trick_takeoff_end` on the trick object
                // `trick_reset` just emptied (nothing to pay). Without
                // the search's start the predictor searched from the
                // world's origin, found no ground within its 60 s and gave
                // up, and the checks reset the rider (kind 2) 1.5 s into
                // the drop.
                r.board.predict();
                r.board.enter_fall();
                r.anim.placed(ssx3_rider::anim::Motion::Clip { clip: 115, looping: false }, r.board.stance());
                pose_racer(r, self.anims.as_deref(), DT, true);
            }
        }
    }

    /// World Circuit's retry making its AI riders anew
    /// (`gamestate_retry_tick`'s phase 0, `0x235BA0`: `0x12B030` deletes
    /// the AI riders, `0x12B000` with two AI or more the actors, and
    /// `riders_create_ai`, `0x128958`, makes them again; phase 1 sets them
    /// up and `riders_restart(0)` restarts them): each AI racer a new rider
    /// on its slot ([`Racer::at_start`]) with its character, stance and
    /// outfit's size, a new controller (`ai_reset`, [`Brain::new`]) and a
    /// new rider's ground object and section (as one from boot), and the
    /// rules' AI fields set as it is made (`ai_apply_cheats`); its stats
    /// and skills (`ai_set_be_level`, `ai_init`) are the caller's to set
    /// again ([`Race::set_ai_stats`], [`Race::set_ai_skill`]). The players
    /// are left as they are.
    pub fn renew_ai(&mut self, world: &CollisionWorld) {
        for k in 0..self.racers.len() - self.actors_on {
            if !matches!(self.racers[k].control, Control::Ai(_)) {
                continue;
            }
            let old = &self.racers[k].board;
            let mut like = Board::fresh(Vec3::ZERO, Vec3::X);
            (like.character, like.goofy, like.outfit_size) = (old.character, old.goofy, old.outfit_size);
            self.racers[k] = Racer::at_start(world, &self.course, k, &like, None);
            self.start_rider(world, k);
        }
        self.apply_rules_to(|r| matches!(r.control, Control::Ai(_)));
    }

    /// The race's rules, as the riders' set-up reads them
    /// ([`Race::apply_rules`]).
    pub fn set_rules(&mut self, rules: ssx3_rider::rules::Rules) {
        self.rules = rules;
        self.apply_rules();
    }

    /// What the rules set in each rider (`rider_apply_cheats` for a player,
    /// `ai_apply_cheats` and `ai_init` for an AI rider, as the riders are
    /// made; the fields stay through a restart, whose `rider_meter_start`
    /// sets the meter from them): the meter's drain mode, start, mask and
    /// the Uber flags, the start delay ([`ssx3_rider::rules::Rules::rider`]),
    /// the points scale and the starting points ([`Tricks::set_base`]),
    /// No Knockdowns, and Super AI ([`ai::Brain::super_ai`]).
    fn apply_rules(&mut self) {
        self.apply_rules_to(|_| true);
    }

    /// [`Race::apply_rules`] for the racers `which` picks.
    fn apply_rules_to(&mut self, which: impl Fn(&Racer) -> bool) {
        let rules = self.rules;
        for (k, r) in self.racers.iter_mut().enumerate() {
            if !which(r) {
                continue;
            }
            // The players are the first racers, each its slot's record.
            let slot = matches!(r.control, Control::Player).then_some(k);
            r.tricks.rules = rules.rider_slot(slot);
            r.tricks.meter = r.tricks.rules.meter_start();
            // The player's starting points (`trick_set_base`, the word's
            // `+4`; 0 for an AI rider).
            r.tricks.set_base(r.tricks.rules.start_points);
            r.board.no_knockdowns = rules.no_knockdowns();
            r.board.recover_difficulty = r.tricks.rules.recover;
            r.board.stats.level = r.tricks.rules.level;
            if let Control::Ai(brain) = &mut r.control
                && rules.super_ai()
            {
                brain.super_ai();
            }
        }
    }

    /// Every AI rider's stats as `riders_create_ai` leaves them for an event
    /// on `peak` ([`ssx3_rider::stats::Stats::ai`]); a human's are its
    /// profile's, the caller's to set.
    pub fn set_ai_stats(&mut self, peak: u32) {
        for r in &mut self.racers {
            if matches!(r.control, Control::Ai(_)) {
                r.board.stats = ssx3_rider::stats::Stats::ai(peak);
            }
        }
    }

    /// Every AI rider's skills as `ai_init` sets them for a race at
    /// `difficulty` on the event at `event`, the set-up's kind `kind`
    /// ([`crate::ai::Brain::set_skill`]).
    pub fn set_ai_skill(&mut self, difficulty: u32, event: Option<usize>, kind: u8) {
        for r in &mut self.racers {
            if let Control::Ai(brain) = &mut r.control {
                brain.set_skill(difficulty, event, kind);
            }
        }
    }

    /// The race set up again on its grid, as a restart does (`0x230298`,
    /// and the retry, state 13: `race_reset`, the event's handler set up
    /// again, state 1; `docs/code/gameflow.md`), with a countdown of
    /// `countdown` seconds: the race made anew and its riders put back
    /// through `rider_restart` ([`Race::restart_riders`]), so each keeps its
    /// character, stance and outfit and an AI rider its controller (in
    /// Quick Play the handler seats the riders only at its first set-up,
    /// `0x239FE0`, so state 1's enter writes the same characters again). What
    /// else carries over is what the game keeps outside the riders: the
    /// course, the event's rival, the anims, the random numbers (passed on
    /// by the caller, after the scripts' start), and the rivalries as the
    /// knocks left them, decayed once more as the event is set up
    /// (`gamestate_setup_leave`'s `aggression_decay`, outside World
    /// Circuit).
    pub fn restarted(&self, world: &CollisionWorld, countdown: f32) -> Race {
        let players = self.racers.iter().take_while(|r| matches!(r.control, Control::Player)).count();
        let mut race = Race::new_players(world, Course::clone(&self.course), self.tuning.clone(), self.racers.len(), players, countdown);
        race.rules = self.rules;
        race.time_limit = self.time_limit;
        race.finish_line = self.finish_line;
        race.event_type = self.event_type;
        race.start = self.start;
        // Each rider is the one it was (the game's riders live on through
        // the reset): [`Racer::at_start`] keeps of it what `rider_restart`
        // and `rider_place` leave.
        for (r, old) in race.racers.iter_mut().zip(&self.racers) {
            r.board = old.board.clone();
            r.control = old.control.clone();
        }
        race.restart_riders(world);
        race.trick_tuning = self.trick_tuning.clone();
        race.rival_character = self.rival_character;
        race.anims = self.anims.clone();
        race.relations = self.relations.clone();
        race.decay_rivalries();
        race.rand = self.rand;
        race.code_switch_off = self.code_switch_off;
        race.painter = self.painter;
        race.nis_location = self.nis_location;
        race
    }

    /// The AI riders deleted (`riders_ai_delete` `0x12AE38`, through
    /// `0x12B030`: each AI rider's destructor, the list cleared and the
    /// manager's count less theirs): the players, first in the list, ride
    /// on as they are, their rows for the deleted riders unused and their
    /// pairs' cooldowns kept.
    pub fn delete_ai(&mut self) {
        let (n, m) = (self.racers.len(), self.racers.iter().take_while(|r| matches!(r.control, Control::Player)).count());
        if m == n {
            return;
        }
        let pair = |lo: usize, hi: usize, n: usize| lo * n - lo * (lo + 1) / 2 + (hi - lo - 1);
        let mut cool = vec![[0; 3]; m * m.saturating_sub(1) / 2];
        for lo in 0..m {
            for hi in lo + 1..m {
                cool[pair(lo, hi, m)] = self.cool[pair(lo, hi, n)];
            }
        }
        self.cool = cool;
        self.racers.truncate(m);
        self.actors_on = 0;
        self.rows.truncate(m);
        for row in &mut self.rows {
            for r in row.iter_mut().skip(m) {
                *r = ssx3_rider::glance::Row::default();
            }
        }
    }

    /// The racers' lists (the rows, the contact pairs) from `m` racers to
    /// `n`, the pairs among the first kept; the new racers' rows empty, as
    /// the others' rows for them.
    fn resize_lists(&mut self, m: usize, n: usize) {
        let pair = |lo: usize, hi: usize, n: usize| lo * n - lo * (lo + 1) / 2 + (hi - lo - 1);
        let mut cool = vec![[0; 3]; n * n.saturating_sub(1) / 2];
        for lo in 0..m.min(n) {
            for hi in lo + 1..m.min(n) {
                cool[pair(lo, hi, n)] = self.cool[pair(lo, hi, m)];
            }
        }
        self.cool = cool;
        self.rows.truncate(n);
        for row in &mut self.rows {
            for r in row.iter_mut().skip(m.min(n)) {
                *r = if n > m { ssx3_rider::glance::Row { used: true, ..Default::default() } } else { ssx3_rider::glance::Row::default() };
            }
            for r in row.iter_mut().skip(n) {
                *r = ssx3_rider::glance::Row::default();
            }
        }
        for k in self.rows.len()..n {
            self.rows.push(std::array::from_fn(|j| ssx3_rider::glance::Row { used: j != k && j < n, ..Default::default() }));
        }
    }

    /// The actors (`riders_create_actors`, `0x129FF8`, through `0x128998`
    /// with the count wanted, `+0x94`): the missing ones made after every
    /// rider (`+0x94` − `+0x84` of them), each an AI machine made as an
    /// actor (`machine_new_ai(…, 1, 1)`: `Rider+0x878` = 1, `ai_reset` and
    /// nothing of `ai_init`, `ai_set_be_level` or `ai_apply_cheats`) seated
    /// by `seat` (its index among the actors, `+0x84` as it is made, which
    /// picks its character word, and the board to give its character)
    /// and placed on its slot by its set-up's last step (`rider_restart`,
    /// [`Racer::at_start`]); made off (`+0x8C` 0, [`Race::actors`]).
    pub fn create_actors(&mut self, world: &CollisionWorld, wanted: usize, mut seat: impl FnMut(usize, &mut Board)) {
        let have = self.actors.len() + self.actors_on;
        let base = self.racers.len() + self.actors.len();
        for i in 0..wanted.saturating_sub(have) {
            let mut like = Board::fresh(Vec3::ZERO, Vec3::X);
            seat(have + i, &mut like);
            self.actors.push(Racer::at_start(world, &self.course, base + i, &like, None));
        }
    }

    /// The actors on (`+0x8C` = 1: state 1's phase 3, `gamestate_setup_tick`
    /// `0x234288`, with actors made): ticked and drawn again as the last
    /// racers, on their slots (phase 3's `riders_restart(0)` restarts them
    /// with the AI riders, `rider_iface_restarts` `0x140BC8` asking only
    /// that they aren't human).
    pub fn actors_show(&mut self, world: &CollisionWorld) {
        if self.actors.is_empty() {
            return;
        }
        let m = self.racers.len();
        let actors = std::mem::take(&mut self.actors);
        self.actors_on += actors.len();
        self.racers.extend(actors);
        self.resize_lists(m, self.racers.len());
        for k in m..self.racers.len() {
            let old = &self.racers[k];
            self.racers[k] = Racer::at_start(world, &self.course, k, &old.board, Some(&old.control));
            self.start_rider(world, k);
        }
    }

    /// The actors off (`+0x8C` = 0: state 1's leave `0x234628`, the
    /// countdown's and the race's enter): kept, but neither ticked nor
    /// drawn.
    pub fn actors_hide(&mut self) {
        if self.actors_on == 0 {
            return;
        }
        let n = self.racers.len();
        let m = n - self.actors_on;
        let mut off: Vec<Racer> = self.racers.drain(m..).collect();
        off.append(&mut self.actors);
        self.actors = off;
        self.actors_on = 0;
        self.resize_lists(n, m);
    }

    /// The actors deleted (`0x12B000`: `0x12AED0`, the list and its count
    /// emptied).
    pub fn delete_actors(&mut self) {
        self.actors_hide();
        self.actors.clear();
    }

    /// The riders' lists the cinematics cast from
    /// ([`crate::nis::cast_racer`]): the players, the AI riders and the
    /// actors, on or off.
    pub fn cast(&self) -> crate::nis::Cast {
        let players = self.racers.iter().take_while(|r| matches!(r.control, Control::Player)).count();
        let actors = self.actors_on + self.actors.len();
        crate::nis::Cast { players, ai: self.racers.len() - players - self.actors_on, actors }
    }

    /// Every rider's character in the riders' list (`+0x28`): the racers,
    /// then the actors off.
    pub fn characters(&self) -> Vec<usize> {
        self.racers.iter().chain(&self.actors).map(|r| r.board.character).collect()
    }

    /// AI riders made after the players (`riders_create_ai`, `0x128958`:
    /// the AI riders missing, each a new rider and controller on the slot
    /// after the last, `ai_reset`, `ai_init`, `ai_apply_cheats`), `count`
    /// of them, each seated by `seat` (its new-AI index and the board to
    /// give its character, stance and outfit's size), placed on its slot by
    /// `rider_restart` ([`Racer::at_start`], started as the game mode has
    /// it). Their rows and pairs start empty, as the players' rows for
    /// them; their stats and skills are the caller's
    /// ([`Race::set_ai_stats`], [`Race::set_ai_skill`]).
    pub fn create_ai(&mut self, world: &CollisionWorld, count: usize, mut seat: impl FnMut(usize, &mut Board)) {
        let m = self.racers.len();
        let n = m + count;
        if n == m {
            return;
        }
        let pair = |lo: usize, hi: usize, n: usize| lo * n - lo * (lo + 1) / 2 + (hi - lo - 1);
        let mut cool = vec![[0; 3]; n * (n - 1) / 2];
        for lo in 0..m {
            for hi in lo + 1..m {
                cool[pair(lo, hi, n)] = self.cool[pair(lo, hi, m)];
            }
        }
        self.cool = cool;
        for row in &mut self.rows {
            for r in row.iter_mut().take(n).skip(m) {
                *r = ssx3_rider::glance::Row { used: true, ..Default::default() };
            }
        }
        for i in 0..count {
            let k = m + i;
            let mut like = Board::fresh(Vec3::ZERO, Vec3::X);
            seat(i, &mut like);
            self.racers.push(Racer::at_start(world, &self.course, k, &like, None));
            self.rows.push(std::array::from_fn(|j| ssx3_rider::glance::Row { used: j != k && j < n, ..Default::default() }));
            self.start_rider(world, k);
        }
        self.apply_rules_to(|r| r.board.index as usize >= m);
    }

    /// `race_paths_load` (`0x12A340`, as a course location's path block
    /// comes in: the event change of a run streaming on): the path manager
    /// loaded again, here `course` for the old, and with the riders'
    /// manager there every rider's paths started again where it is
    /// (`rider_paths_start(rider, 0)`: its slot's race piece and AI path,
    /// projected from its place, not placed). The riders otherwise ride on
    /// untouched: the board, anims, tricks, the clock and the ticks.
    pub fn paths_load(&mut self, course: Course) {
        self.course = std::sync::Arc::new(course);
        let course = &self.course;
        for r in &mut self.racers {
            let k = r.board.index as usize;
            let piece = course.start_pieces.get(k).or(course.start_pieces.first()).copied().unwrap_or(0);
            r.tracking = crate::track::Tracking::start(&course.pieces, piece, r.board.pos);
            let path = course.start_path(k);
            if let Control::Ai(b) = &mut r.control {
                **b = b.paths_started(&course.ai, &r.board, path);
            }
            if let Some(t) = r.track.as_mut() {
                **t = t.paths_started(&course.ai, &r.board, path);
            }
        }
    }

    /// `aggression_decay` (`0x155EC8`) for the riders in the race: as an
    /// event is set up outside World Circuit, and in races once the
    /// players have stopped past the line (`gamestate_finish_tick`).
    /// Gives what `msg_aggression` is told ([`ssx3_rider::rivals::Relations::decay`]).
    pub fn decay_rivalries(&mut self) -> Vec<(usize, i32)> {
        self.relations.decay(&self.racers.iter().map(|r| (bank(r), r.board.character)).collect::<Vec<_>>())
    }

    /// A reset the world's scripts ask for (native 27 kind 5: a reset
    /// plane's touch; `rider_reset_to_path` kind 4): back on the path
    /// where the rider is.
    /// A teleport the world's scripts ask for (native 34, `rider_teleport`
    /// `0x123210`): to the matrix `m`'s place moved by the rider's slot
    /// offset in its frame (in metres along its x and y: slot 0 (2, 0), 1
    /// (1, 0), 2 (2, −2), 3 (2, 2), 4 (1, −2), 5 (2, 1)), facing its x axis;
    /// taken on the next step.
    pub fn teleport(&mut self, k: usize, m: glam::Mat4) {
        const SLOTS: [(f32, f32); 6] = [(2.0, 0.0), (1.0, 0.0), (2.0, -2.0), (2.0, 2.0), (1.0, -2.0), (2.0, 1.0)];
        if let Some(r) = self.racers.get_mut(k) {
            let (a, b) = SLOTS[k % 6];
            let (x, y) = (m.x_axis.truncate(), m.y_axis.truncate());
            r.teleport_to = Some((m.w_axis.truncate() + (x * a + y * b) * 100.0, x));
        }
    }

    /// A mission's respawn (native 64, `rider_respawn_at` `0x1234D0`): the
    /// rider at the matrix's place facing its x axis, taken on the next
    /// step (the gate state it waits in after isn't the port's).
    pub fn respawn_at(&mut self, k: usize, m: glam::Mat4) {
        if let Some(r) = self.racers.get_mut(k) {
            r.teleport_to = Some((m.w_axis.truncate(), m.x_axis.truncate()));
        }
    }

    /// The transport's placing (state 15, `gamestate_teleport_enter`):
    /// `rider_reset_to_start` (`0x11DE60`: `trick_reset_to_path(1)`, state
    /// 0, physics mode 0, `rider_place` with height 0 at `point` facing
    /// `dir`, anim 5), then `rider_reset_motion`: the rider riding off
    /// there at 833.3 cm/s, at once (outside the riders' tick). What the rider keeps is what
    /// `rider_place` leaves: the character, stance, outfit, stats and who
    /// rides it, its index, the ground's object and section.
    pub fn reset_to_start(&mut self, world: &CollisionWorld, k: usize, point: Vec3, dir: Vec3) {
        let anims = self.anims.clone();
        let Some(r) = self.racers.get_mut(k) else { return };
        replace_board(world, r, point, dir, 0.0);
        r.tricks.teleported();
        r.anim.placed(ssx3_rider::anim::clips::RIDE.0, r.board.stance());
        pose_racer(r, anims.as_deref(), DT, true);
        // `rider_reset_motion(0)`: layer 2's newest instance held (rate
        // 0), the velocity the forward × 833.3334 (`vmulbc`) with its z
        // 0, the machine reset (the placed board's), and the scripts'
        // reset event (`wscript_post_reset`), heard with the next step's.
        r.anim.clips.current.rate = 0.0;
        let v = ssx3_rider::fpu::scale3(r.board.heading, 833.3334);
        r.board.vel = Vec3::new(v.x, v.y, 0.0);
        self.posted.push((k, ssx3_script::world::mission::event(5)));
    }

    /// Phase 8's path update for every rider while the race's flow holds
    /// their own step (the set-up and the intro), on game tick `tick`
    /// (`rider_step_touch_and_tick` runs `rider_ai_path_update` for every
    /// rider, an actor too: [`path_update`]): an actor (`at[k]`) at its
    /// root and velocity (`+0x110`, `+0x1E0`, what `rider_actor_step`
    /// leaves), any other rider where it stands. In the set-up's kinds 1, 5
    /// and 6 an AI rider's choices draw `rand` ([`ai::Brain::random`]);
    /// `rider_restart` sets the paths again at the intro's end. Then
    /// phase 11's button code ([`ssx3_rider::button_code::step`]). Before
    /// them phase 1's `rider_speed_cap` (`rider_tick_begin`, for every
    /// rider), which a restart keeps: the cap eased at the gate before the
    /// countdown.
    pub fn held_tick(&mut self, at: &[Option<(Vec3, Vec3)>], tick: i64) {
        for r in &mut self.racers {
            r.board.speed_cap_tick(&self.tuning);
        }
        let mut on_path = paths_now(&self.racers);
        for (k, r) in self.racers.iter_mut().enumerate() {
            let place = at.get(k).copied().flatten().unwrap_or((r.board.pos, r.board.vel));
            path_update(r, k, &self.course.ai, &mut on_path, place, tick, &mut self.rand);
        }
        self.codes_step();
    }

    /// Racer `k`'s path projection taken again where it now stands
    /// ([`ai::Brain::taken_at`]): a replay's resync.
    pub fn path_taken(&mut self, k: usize) {
        let paths = &self.course.ai;
        if let Some(r) = self.racers.get_mut(k) {
            let pos = r.board.pos;
            match &mut r.control {
                Control::Ai(brain) => brain.taken_at(paths, pos),
                Control::Player => {
                    if let Some(t) = r.track.as_deref_mut() {
                        t.taken_at(paths, pos);
                    }
                }
            }
        }
    }

    pub fn script_reset(&mut self, k: usize) {
        if let Some(r) = self.racers.get_mut(k)
            && r.board.reset.is_none()
        {
            r.board.reset_to_path(4);
            r.tricks.wrong_way();
        }
    }

    /// [`Foreign`]'s contacts for racer `k`: each body's bump and our punch
    /// on it, then the knocks sent to us; a knock's crash is the crash's
    /// as the race's own knocks make one (its trick side, the scripts').
    fn foreign_contacts(&mut self, k: usize, ev: &mut RaceEvents, crashed: &mut bool) {
        let mut bodies = std::mem::take(&mut self.foreign.bodies);
        let r = &mut self.racers[k];
        for (with, body, cool) in &mut bodies {
            let [bump, punch] = cool;
            if let Some(hit) = ssx3_rider::rivals::contact_body(&mut r.board, body, bump, &mut self.rand) {
                ev.foreign.push(ForeignKnock { with: *with, hit });
            }
            if let Some(hit) = ssx3_rider::rivals::punch_body(&r.board, body, punch) {
                ev.foreign.push(ForeignKnock { with: *with, hit });
            }
        }
        self.foreign.bodies = bodies;
        for (with, impulse, dir, punch) in std::mem::take(&mut self.foreign.incoming) {
            let ours = ssx3_rider::rivals::take_knock(&mut r.board, impulse, dir, punch, &mut self.rand);
            ev.foreign.push(ForeignKnock { with, hit: ssx3_rider::rivals::ForeignHit { ours, theirs: None, punch } });
        }
        if ev.foreign.iter().any(|f| f.hit.ours == Some(true)) {
            r.tricks.knocked_crash();
            post_crash(ev, k, r, crashed);
        }
    }

    /// Advances one step (`DT`). `player` and `tricks` drive the player's racer.
    /// Boost takes adrenaline, the AI's as well as the player's; the AI earns it by
    /// grabbing on big air and on rails.
    pub fn step(&mut self, world: &CollisionWorld, player: &Input, tricks: &TrickInput) -> RaceEvents {
        self.step_players(world, &[(*player, *tricks)])
    }

    /// [`Race::step`] with each human player's input: `pads[k]` drives the
    /// player in slot k (the players come first; a player past the inputs
    /// given rides with none).
    pub fn step_players(&mut self, world: &CollisionWorld, pads: &[(Input, TrickInput)]) -> RaceEvents {
        self.step_words(world, &mut |k, state| pads.get(k).map_or([0, 0], |(i, t)| ssx3_rider::pad_word::pack(state, i, t, false)))
    }

    /// The rider state (`rider_state`) of racer `k`, which its pad words
    /// are packed by ([`ssx3_rider::pad_word`]).
    pub fn rider_state(&self, k: usize) -> u8 {
        let r = &self.racers[k];
        ssx3_rider::pad_word::rider_state(&r.board, r.tricks.uber_grind.is_some())
    }

    /// [`Race::step`] with each human player's controller: `players(k,
    /// state)` gives the pad words of the player in slot k for its rider's
    /// state (`player_make_input`, `0x127998`, then `replay_pad`), asked
    /// once a step as its controller runs; its state's step reads them
    /// ([`ssx3_rider::pad_word::unpack`]).
    pub fn step_words(&mut self, world: &CollisionWorld, players: &mut dyn FnMut(usize, u8) -> ssx3_rider::pad_word::Words) -> RaceEvents {
        let mut ev = RaceEvents::default();
        // The scripts' events posted since the last step (a restart's).
        ev.scripts.append(&mut self.posted);
        // The HUD's messages are the last step's, drained after it (only
        // the human player's trick object has the slots: `trick_message`
        // drops the others').
        // The snow puffs asked are this step's (`Outbox::puffs`); each
        // rider's tick begins by clearing its shade (`rider_tick_begin`
        // `0x120F20`), the touches after the step setting it again.
        for r in &mut self.racers {
            r.tricks.posts.clear();
            r.tricks.named.clear();
            r.board.outbox.puffs.clear();
            r.shade = false;
            // What the last step told objects, if no scripts took it.
            r.board.outbox.pushes.clear();
        }
        // The ticks to the start as the game counts them (180 − `game_tick`
        // in a step of the countdown: 180 the first, 0 the step the race
        // starts), from the clock before this step.
        let to_start = (-self.clock * 60.0).round() as i64;
        let was_counting = self.counting && to_start >= 0;
        if was_counting && to_start % 60 == 0 {
            ev.countdown = u8::try_from(to_start / 60).ok();
        }
        self.clock += DT;
        // The riders' tick this step, and the rows' upkeep every 6th
        // (`riders_rows_tick`): an aggression of 2 or more is the event's
        // rival's toward everyone (the save's relations aren't ported).
        let tick = self.tick;
        self.tick += 1;
        // Each rider's tick begins with its near set (`rider_tick_begin`):
        // gathered again in its last box one tick in three, staggered by its
        // index, the patches and instances its own queries meet.
        for r in &mut self.racers {
            r.board.tick_begin(world, tick);
        }
        // The riders' rows (`riders_rows_tick`, every 6th tick): `riders_tick`
        // runs it before any rider's controller (trace 5's glances agree).
        // First the places.
        if tick % 6 == 0 {
            ev.places = self.rank();
        }
        if tick % 6 == 0 && self.racers.len() > 1 {
            let pos: Vec<Vec3> = self.racers.iter().map(|r| r.board.pos).collect();
            let who: Vec<(usize, usize)> = self.racers.iter().map(|r| (bank(r), r.board.character)).collect();
            let (rival, relations) = (self.rival_character, &self.relations);
            ssx3_rider::glance::update_rows(&mut self.rows, &pos, |i, j| relations.aggression(who[i], who[j], rival) >= 2);
            // `riders_revenge` (`0x10F878`): each rider's revenge target the
            // last other rider against whom its aggression is 4.
            for i in 0..who.len() {
                let target = (0..who.len()).rev().find(|&j| j != i && relations.aggression(who[i], who[j], rival) == 4);
                self.racers[i].board.ai.hit_by = target;
            }
        }
        for (k, r) in self.racers.iter_mut().enumerate() {
            if let Some((point, dir)) = r.teleport_to.take() {
                r.board.teleport(world, point, dir);
                r.tricks.teleported();
                r.tricks.placed();
                r.anim.placed(ssx3_rider::anim::clips::RIDE.0, r.board.stance());
                pose_racer(r, self.anims.as_deref(), DT, true);
                ev.placed.push(k);
            }
        }
        if was_counting {
            // At the gate the riders rock on the stick ([`ai_gate`] for the
            // AI's).
            for (k, r) in self.racers.iter_mut().enumerate() {
                // The controllers write the gate's word (state 6:
                // `GateAnticipate`, bits 12–17), which its step reads.
                let state = ssx3_rider::pad_word::rider_state(&r.board, r.tricks.uber_grind.is_some());
                let words = match r.control {
                    Control::Player => players(k, state),
                    Control::Ai(ref mut brain) => {
                        let s = ai_gate(k, to_start, &mut brain.desired, &mut self.rand);
                        ssx3_rider::pad_word::pack(state, &gate_input(s), &TrickInput::default(), false)
                    }
                };
                let stick = if state == 6 { ssx3_rider::pad_word::gate_stick(words) } else { 0.0 };
                r.board.gate_wait(stick, DT);
            }
            // The step the race starts the riders still wait at the gate
            // (state 6's sub-state 0, `0x12C230`), which then sees the race
            // under way and takes the push; the rock rises from the next.
            if to_start == 0 {
                (ev.started, self.counting) = (true, false);
                for r in &mut self.racers {
                    if race_go(0, r.tricks.rules.start_delay) {
                        r.board.start();
                    }
                }
            }
            // Phase 8's path update, every rider's (`rider_ai_path_update`).
            let mut on_path = paths_now(&self.racers);
            for (k, r) in self.racers.iter_mut().enumerate() {
                let at = (r.board.pos, r.board.vel);
                path_update(r, k, &self.course.ai, &mut on_path, at, tick, &mut self.rand);
            }
            self.sections_step(world);
            self.codes_step();
            self.pose_all();
            self.choose_all();
            return ev;
        }
        // The riders as the AI sees them (`Rider+0x00` rows), their paths
        // as the last tick's phase 8 left them (and a chase's switch, seen
        // by the riders after it).
        let mut riders: Vec<Option<ai::Rider>> = self
            .racers
            .iter()
            .map(|r| {
                let path = match &r.control {
                    Control::Ai(brain) => Some(brain.path),
                    Control::Player => r.track.as_ref().map(|t| t.path),
                };
                Some(ai::Rider { pos: r.board.pos, vel: r.board.vel, player: matches!(r.control, Control::Player), punching: r.board.fight.is_some_and(|f| f.on_layer() && f.punching()), down: r.board.crash.is_some(), path })
            })
            .collect();
        let rival = self.rival_character;
        // Each rider's aggression against each (`ai_aggression(me, j)`).
        let who: Vec<(usize, usize)> = self.racers.iter().map(|r| (bank(r), r.board.character)).collect();
        let aggression: Vec<[i8; 6]> = (0..who.len()).map(|k| std::array::from_fn(|j| if j < who.len() { self.relations.aggression(who[k], who[j], rival) } else { 0 })).collect();
        let player_left = self.racers[0].tracking.left;
        // For the reactions: the finish times so far (places), and the
        // game tick's parity (`game_tick`, the riders' tick this step, as
        // `state_crash_leave` reads it).
        let finish_times: Vec<Option<f32>> = self.racers.iter().map(|r| r.finished).collect();
        let even_tick = tick % 2 == 0;
        // The game runs each phase of a rider's tick for every rider before
        // the next (`riders_tick`, `docs/code/main.md`). First the
        // controllers, every one reading the riders as they stood.
        let n = self.racers.len();
        // Where each rider's events for the scripts have got to this step.
        let mut named_seen = vec![0usize; n];
        let mut crashed: Vec<bool> = self.racers.iter().map(|r| r.board.crash.is_some()).collect();
        let mut inputs = Vec::with_capacity(n);
        // Each rider's rail catch, first in its state step.
        let mut catches = Vec::with_capacity(n);
        // The stick at the gate, for a rider held there by a start delay.
        let mut sticks = vec![0.0; n];
        // What the last rider's state step left on the stack where the next
        // one's `ai_grind` reads its hold flag (`Brain::stack_word`).
        let mut stack_word = 0.0f32;
        for (k, r) in self.racers.iter_mut().enumerate() {
            // `rider_boost` (`0x114130`) picks the strength from the meter
            // before that step's drain.
            let meter = r.tricks.meter;
            // The AI's rubber band against the player (rider 0): its time
            // scale eases toward the band's by 0.05/s (`0x120090`).
            if let Control::Ai(brain) = &r.control
                && k > 0
            {
                let target = ai::time_scale(brain.band(), r.tracking.left, player_left);
                r.board.time_scale = ssx3_rider::lean::approach(r.board.time_scale, target, 0.000_833_333_4);
            }
            let dt = DT * r.board.time_scale;
            // The rider's state as its controller finds it (`rider_state`):
            // the controller writes that state's fields and the state's
            // step reads them (`rider_tick_state`, `0x121068`).
            let state = ssx3_rider::pad_word::rider_state(&r.board, r.tricks.uber_grind.is_some());
            let on_rail = r.board.rail.is_some();
            let (input, trick_input) = match &mut r.control {
                Control::Player => {
                    let words = players(k, state);
                    let (player, tricks, reset) = ssx3_rider::pad_word::unpack(state, words, on_rail);
                    // `ResetPath`, which the state's step takes.
                    if reset && r.board.reset.is_none() {
                        r.board.reset_from_input();
                    }
                    if state == 6 {
                        sticks[k] = ssx3_rider::pad_word::gate_stick(words);
                    }
                    let uber = r.tricks.uber_grind.is_some();
                    let mut input = r.board.rider_rail_jump(player, uber);
                    // Boost works in the states that boost (in the air the
                    // button tweaks grabs; the Uber grind boosts each tick,
                    // `state_uber_grind`, off the rail too); down, the
                    // recover button is its own action ([`Input::recover`]).
                    let boosting = r.board.boosting() || r.tricks.uber_grind.is_some();
                    input.boost = input.boost && boosting && r.tricks.boost_free(&self.trick_tuning, DT, r.board.boosts.speed_boost > 0.0);
                    (input, tricks)
                }
                Control::Ai(brain) if r.board.gate.is_some() => {
                    // In the gate's state (6: pushing off, or back after a
                    // reset) the AI's controller is `ai_gate`, drawing its
                    // stick as at the gate; pushing off it isn't read, and
                    // back after a reset the port pushes forward at once.
                    brain.tick = Some(tick);
                    // Back after a reset the port pushes forward at once.
                    let s = if r.board.gate.is_some_and(|g| g.respawn.is_some()) { 1.0 } else { ai_gate(k, to_start, &mut brain.desired, &mut self.rand) };
                    let words = ssx3_rider::pad_word::pack(state, &gate_input(s), &TrickInput::default(), false);
                    sticks[k] = ssx3_rider::pad_word::gate_stick(words);
                    let (input, tricks, _) = ssx3_rider::pad_word::unpack(state, words, on_rail);
                    (input, tricks)
                }
                Control::Ai(brain) => {
                    // The game's AI (`crate::ai`); its boost is paid for from the meter.
                    let spinning = r.tricks.rail.is_some_and(|p| p.anim.is_some());
                    let grind = ai::grind_state(&r.board, spinning);
                    let around = ai::Around { me: k, riders: &riders, hit_by: r.board.ai.hit_by, aggression: aggression[k], meter: r.tricks.meter, level_timer: r.tricks.level_timer > 0.0, rows: Some(&self.rows[k]), grind };
                    (brain.tick, brain.past_finish, brain.stack_word) = (Some(tick), r.tracking.least <= 0.0, stack_word);
                    let before = self.rand;
                    let (mut input, mut trick_input) = brain.input_around(&self.course.ai, &r.board, &around, &mut self.rand);
                    note(&mut self.draws, tick, k, "ai", before, self.rand);
                    // A path the chase switched to (`ai_choose_path` from
                    // the controller), seen by the riders after it.
                    if let Some(Some(me)) = riders.get_mut(k) {
                        me.path = Some(brain.path);
                    }
                    // Its own reset (`ai_wants_reset`), from the riding
                    // controller (asked there, before its strategy) and the
                    // crash state's: `ResetPath`, which this step's state
                    // takes.
                    let reset = if r.board.crash.is_some() { brain.wants_reset(&r.board) } else { brain.reset_asked };
                    if reset && r.board.reset.is_none() {
                        r.board.reset_from_input();
                    }
                    let boosting = r.board.boosting() || r.tricks.uber_grind.is_some();
                    input.boost = input.boost && boosting && r.tricks.boost_free(&self.trick_tuning, DT, r.board.boosts.speed_boost > 0.0);
                    if r.finished.is_some() {
                        // Past the finish: coast to a stop.
                        input = Input { brake: 1.0, ..Input::default() };
                    }
                    // Off the ground its fall or air controller (the crash,
                    // grind, stall and reset states have their own or none,
                    // and the wobble none: `ai_make_input` has no controller
                    // for state 3, in the air or not); in the riding state's
                    // hand-over to the fall, the riding controller's
                    // ([`ssx3_rider::board::Fall::wait`]).
                    let b = &r.board;
                    if !b.grounded && b.fall.wait < 2 && !b.states.crouch_air && b.crash.is_none() && b.rail.is_none() && grind.is_none() && b.stall.is_none() && b.reset.is_none() && b.finish.is_none() && b.anim.wobble.is_none() {
                        let before = self.rand;
                        let (reset, steer);
                        (trick_input, reset, steer) = ai_air(brain, &r.board, &r.tricks, &mut self.rand);
                        if let Some(s) = steer {
                            input.steer = s;
                        }
                        note(&mut self.draws, tick, k, "air", before, self.rand);
                        // The air state takes its `ResetPath` (`state_air_input`).
                        if reset {
                            r.board.reset_from_input();
                        }
                    }
                    // Down, the AI's controller (`ai_crash_input`, `0x10B750`)
                    // gives only `ResetPath`: no boost, never the recover
                    // button.
                    if r.board.crash.is_some() {
                        (input.boost, input.recover) = (false, false);
                    }
                    // The words its controller wrote, as the state's step
                    // reads them.
                    let words = ssx3_rider::pad_word::pack(state, &input, &trick_input, false);
                    let (input, tricks, _) = ssx3_rider::pad_word::unpack(state, words, on_rail);
                    (input, tricks)
                }
            };
            // The direction the push heads along (`+0x4CC`) and whether the
            // rider is near its path (`+0x4C8`, `+0x498`), which the physics
            // reads: every rider's along its AI path, the player's tracked as
            // the AI's are. The game's `rider_ai_path_update` (`0x1125C0`)
            // sets them in the last tick's phase 8 ([`path_update`]).
            r.board.ai.near_path = match &r.control {
                Control::Ai(brain) => brain.near_path(&r.board),
                Control::Player => false,
            };
            r.board.ai.line_dir = Some(match (&r.control, &r.track) {
                (Control::Ai(brain), _) => brain.path_dir(),
                (Control::Player, Some(track)) => track.path_dir(),
                (Control::Player, None) => self.course.line.direction(r.progress),
            });
            r.board.ai.line_angle = Some(match (&r.control, &r.track) {
                (Control::Ai(brain), _) => brain.path_angle(),
                (Control::Player, Some(track)) => track.path_angle(),
                (Control::Player, None) => r.board.ai.line_dir.map_or(0.0, |d| ssx3_rider::fpu::atan2(d.y, d.x)),
            });
            // Its state step, after its controller as the game's state
            // machine has it: riding, pressing or grinding, the glances
            // (`0x115D48`), then riding the flourish's coin
            // (`state_ride_input`).
            let quantized = input;
            // The rail catch (`rider_catch_rail`), first in the riding,
            // crouch, press, wobble and air states' steps (after the finish
            // and the reset): caught, the step goes no further, so no
            // attack, reaction, glance, flourish or boost this tick
            // (`state_ride_input`, `state_press`, `state_air_input`). The
            // Uber grind catches with its own stance.
            r.board.anim.uber_grind = r.tricks.uber_grind.is_some();
            // The `rail-magnet` mod's catch, the players' (and with its
            // `ai` the AI's); without the mod, none. The mod's aim takes the race's gravity.
            r.board.magnet = ssx3_rider::board::RailMagnet::for_rider(self.tuning.rail_magnet, r.board.human).map(|m| ssx3_rider::board::RailMagnet { gravity: [self.tuning.gravity_rise, self.tuning.gravity_fall], ..m });
            // The `coyote-time` mod's late and early jumps, likewise.
            r.board.coyote = ssx3_rider::board::CoyoteTime::for_rider(self.tuning.coyote, r.board.human);
            let caught = r.board.state_catch(world, &quantized);
            // Likewise the grind state's step that starts an Uber grind
            // (`rail_uber_check`, before its boost, reaction and glances).
            let caught_now = r.board.states.caught_now || r.tricks.uber_starts(&r.board, &quantized, &trick_input);
            catches.push(caught);
            // Punches and blocks (`rider_attack`): late in the riding
            // state's input step, before its reaction and glances (not once
            // the jump hands over to the crouch or a press starts, which end
            // the step first), and first in the fall's own steps, with the
            // attack buttons while either has stayed held since the fall
            // began (its entry's flag, `state_fall`'s `+0x08`; the AI's fall
            // controller, `ai_fall`, writes none). Leaving the riding state
            // lets a held one go.
            let (left, right) = trick_input.attack_buttons();
            let b = &mut r.board;
            b.leave_riding(!b.finish_pending() && b.riding(&quantized) && !r.tricks.press_starts(b, &quantized, &trick_input));
            b.states.attacking = if caught_now {
                false
            } else if b.states.riding_state {
                ssx3_rider::rivals::attack(b, left, right)
            } else if b.fall.falling && b.fall.wait < 2 && !b.grounded {
                // With the flag down its return is ignored.
                let had = b.fall.attacks;
                let (left, right) = if matches!(r.control, Control::Player) { (left, right) } else { (false, false) };
                b.fall.attacks = had && (left || right);
                ssx3_rider::rivals::attack(b, left && had, right && had) && had
            } else {
                b.fall.attacks |= b.fall.falling && b.fall.wait == 2;
                false
            };
            // The riders after it in this tick's order see its punch as its
            // state step left it (their controllers run after it: `ai_block`).
            if let Some(Some(me)) = riders.get_mut(k) {
                me.punching = r.board.fight.is_some_and(|f| f.on_layer() && f.punching());
            }
            // A punch or block just started on layer 1 (`anim_start_clip`):
            // a reaction, glance or overlay there fades out beneath it over
            // its blend.
            if let Some(f) = r.board.fight.as_mut().filter(|f| f.age == 0.0 && f.seq == 0) {
                // At the front of layer 1's track.
                f.seq = r.anim.clips.next_layer1();
            }
            if !r.board.finish_pending() && r.board.fight.is_some_and(|f| f.age == 0.0) {
                r.anim.clips.fade_layer1(ssx3_rider::rivals::FIGHT_BLEND);
            }
            let before = self.rand;
            if !caught_now && let Some(kind) = ssx3_rider::anim::react(&mut r.anim, &r.board, &mut r.tricks, &mut self.rand) {
                // Started on layer 1: a punch or block fading out there
                // fades on beneath it.
                ssx3_rider::rivals::fade_layer1(&mut r.board, ssx3_rider::reaction::FADE_IN);
                ev.reactions.push((k, kind));
            }
            note(&mut self.draws, tick, k, "reaction", before, self.rand);
            // The finish's phase 2 waits for layer 1's id to clear (its
            // reaction played out), then phase 3, which plays no more
            // (`state_finish`).
            let busy = ssx3_rider::anim::layer1_busy(&r.anim.clips, &r.board);
            if let Some(f) = &mut r.board.finish
                && f.phase == 2
                && !busy
            {
                f.phase = 3;
            }
            r.glance.ride(!r.board.finish_pending() && r.board.riding(&quantized));
            // The riding state's lean argument (`$f21`, the stick within ±1,
            // ±0.5 while attacking) is what `rider_glances` saves at the
            // slot the next rider's `ai_grind` reads; the other states leave
            // 0 there (the traces: of 1,700 AI grind ticks with no jump
            // event, every word non-zero came after a riding rider, and
            // after one in the air, on a rail, crashed or resetting none).
            // The crouch's is 0 on every path (`state_crouch_input`: the
            // last save there is `rider_catch_rail`'s or
            // `rider_anim_by_prewind`'s of `$f23`, which nothing from
            // `riders_tick` down sets, or the takeoff sound's or turn
            // round's of `$s0`'s upper half; [rails.md]).
            stack_word = if r.board.glances(&quantized) && r.board.riding(&quantized) {
                let steer = quantized.steer.clamp(-1.0, 1.0);
                if r.board.states.attacking { steer.clamp(-0.5, 0.5) } else { steer }
            } else {
                0.0
            };
            // The Uber grind (state 12) doesn't look round: `rider_glances`' callers are states 0, 1 and 7.
            if !caught_now && r.board.glances(&quantized) && r.tricks.uber_grind.is_none() {
                let busy = ssx3_rider::anim::layer1_busy(&r.anim.clips, &r.board);
                let me = ssx3_rider::glance::Looker { heading: r.board.frame_forward(), stance: r.board.stance(), style: ssx3_rider::glance::style(r.board.character) };
                let before = self.rand;
                if let Some(g) = r.glance.step(&mut self.rows[k], me, tick, busy, &mut self.rand) {
                    r.start_reaction(ssx3_rider::anim::Reaction::new(g.clip, r.board.anim.rate, g.mask));
                }
                note(&mut self.draws, tick, k, "glance", before, self.rand);
            }
            if !caught_now && r.board.flourish_toss(&quantized) {
                let before = self.rand;
                let heads = self.rand.draw() & 1 == 0;
                note(&mut self.draws, tick, k, "flourish", before, self.rand);
                if heads {
                    r.board.flourish_by();
                }
            }
            // The boost's strength is picked from the meter as the button goes down.
            // No boost while resetting (state 9 has no controls) or down
            // (`state_crash` calls `rider_boost` with nothing held). The
            // riding state's hand-over to the fall returns before
            // `rider_boost`: the boost stays as it was.
            // The button code's reports from `rider_rail_jump` and
            // `rider_boost` with their press arguments (a human player's:
            // only a player's code steps): the riding, press and grind
            // states' jump press (their `rider_rail_jump`, which hands
            // over to the crouch, returning before `rider_boost`), then
            // their boost press (`WipeoutRecover`'s bit) and the wobble's
            // and Uber grind's on the snow; the gate (6) and the crash (8)
            // pass the state machine as the press (`state_gate`,
            // `state_crash`), so they report one every tick.
            if matches!(r.control, Control::Player) {
                use ssx3_rider::button_code::{BOOST, RAIL_JUMP};
                let free = !r.board.finish_pending() && !r.board.handing_to_fall() && r.board.reset.is_none() && !caught_now;
                let jumps = free && matches!(state, 0 | 1 | 7) && input.jump_pressed == Some(true);
                if jumps {
                    r.board.boosts.code.report(RAIL_JUMP);
                }
                let boost = match state {
                    6 | 8 => true,
                    0 | 1 | 7 | 0xC => free && !jumps && input.recover,
                    3 => free && r.board.grounded && input.recover,
                    _ => false,
                };
                if boost {
                    r.board.boosts.code.report(BOOST);
                }
            }
            if !caught_now && !r.board.finish_pending() && !r.board.handing_to_fall() {
                r.board.boosts.boost = match (input.boost && r.board.reset.is_none() && r.board.crash.is_none(), r.board.boosts.boost) {
                    (false, _) => 0.0,
                    (true, 0.0) => ssx3_rider::board::boost_strength(meter),
                    (true, b) => b,
                };
            }
            // As the states read them, through the pad's 6-bit fields.
            inputs.push((input, trick_input, dt));
        }
        // Then each rider's state and physics (`riders_tick`'s phases, each
        // for every rider before the next); every rider's anim time and pose
        // (`rider_pose`, with the anims chosen at the end of the last step
        // and again after the tricks' state step, as the game's state step
        // chooses them before the physics); then
        // each one's post-step (`phys_post_step`, `0x121750`): the air's
        // touchdown and body walls (`air_touchdown`), its instance contact
        // (`rider_instance_contact`: a touch for the scripts, the push out of
        // a solid object, `ssx3_rider::object`) and the riders against it
        // (`rider_contact`, each pair once a tick, every rider moved).
        let mut physics = Vec::with_capacity(n);
        // Each rider's state after its state step: one the physics or the
        // post-step takes out of the grind state has its leave
        // (`Board::grind_state_left`) at the tick's end.
        let mut states_after_input = vec![0u8; n];
        for (k, &(input, trick_input, dt)) in inputs.iter().enumerate() {
            let r = &mut self.racers[k];
            let phase = r.board.finish.map(|f| f.phase);
            // The press state, its start and the rail spins, in the state step.
            // The rail catch made first in its state step (above), and the
            // jump landed on to the rail there (`rider_catch_rail` calls
            // `rider_land_tricks`; the air state's exit turns the frame
            // before the rail's physics).
            let caught = catches[k];
            if caught.rail_caught.is_some() {
                let before = self.rand;
                r.tricks.catch_landing(&mut r.board, &caught, &mut self.rand);
                note(&mut self.draws, tick, k, "catch", before, self.rand);
            }
            if let Some(landing) = r.tricks.state_input(&mut r.board, &input, &trick_input, dt) {
                ev.landings.push((k, landing));
            }
            r.tricks.smooth_shares();
            states_after_input[k] = ssx3_rider::pad_word::rider_state(&r.board, r.tricks.uber_grind.is_some());
            post_scripts(&mut ev, k, r, &mut named_seen[k], &mut crashed[k]);
            // What it did to layer 1 (a grab's overlay, a stop), and to
            // layer 2 (the tweak's stop, before its anim's pick below).
            for cmd in std::mem::take(&mut r.tricks.layer1) {
                r.layer1(cmd);
            }
            if let Some(t) = r.tricks.layer2_stop.take() {
                r.anim.clips.stop = Some(t);
            }
            // An Uber grind's start and a rail spin set the controller's root
            // alone (`state_uber_grind_enter`, `rail_spin` `0x132060`): what
            // plays keeps its own, the anim they start takes the new one
            // ([`ssx3_rider::board::Anims::roots`]).
            for op in r.board.anim.roots.drain(..) {
                r.anim.clips.apply(op);
            }
            // The anims' picks again (`ssx3_rider::anim`), as the states make
            // them in the state step: after the tricks' part of it, before
            // the physics and the pose.
            // The gate's push off ended last tick: the riding state picks now.
            r.board.anim.gate_out = false;
            ssx3_rider::anim::choose_in_state_step(&mut r.anim, &r.board, &mut r.tricks, self.clock);
            ssx3_rider::anim::adopt_revival(&mut r.anim, &mut r.board, &mut r.tricks);
            // The tick's checks: the leg IK's weight by layer 2's anim.
            let category = body_layer_category(&r.board, &r.tricks);
            let ik = if (0x14..=0x1A).contains(&category) { 0.0 } else { 1.0 };
            r.board.posed.ik_weight = ssx3_rider::lean::approach(r.board.posed.ik_weight, ik, 0.05);
            let (skating, down, stalled) = (r.board.anim.skate.is_some(), r.board.crash.is_some(), r.board.stall.is_some());
            // An Uber grind's state (0xC) takes no jump: no crouch, no ollie
            // (`state_uber_grind`).
            let input = if r.tricks.uber_grind.is_some() { Input { jump: false, ..input } } else { input };
            // Held at the gate by a start delay (the rules' Head Start):
            // the wait's rock on the stick, then, its delay up, the push
            // off from the next step (`gate_wait`, `race_go`).
            let held = r.board.gate.is_some_and(|g| g.waiting());
            if held {
                r.board.gate_hold(sticks[k], dt);
            }
            let crash_anim = r.board.crash.map(|c| c.anim);
            let stall_anim = r.board.stall.map(|s| s.anim(&r.board)).map(|(id, clip, _)| (id, clip));
            let finish_of = |b: &Board| b.finish.map(|f| (f.phase, f.braking, f.turning.is_some()));
            let finish_was = finish_of(&r.board);
            let turning = r.board.anim.turning.is_some();
            r.board.boosts.trick_level = r.tricks.level;
            r.board.smooth.in_press = r.tricks.in_press_state();
            let mut events = r.board.step_physics(&input, world, &self.tuning, dt);
            // The meter's tick in the checks between the state step and the
            // physics (`rider_tick_checks` → `rider_meter_tick`): before the
            // post-step's touchdown gains.
            r.tricks.meter_tick(r.board.states.checked_airborne, r.board.gate.is_some(), &self.trick_tuning, dt);
            events.take_catch(&caught);
            // A jump in the state step enters the air state there, its
            // takeoff anim before the pose.
            let took_off = r.tricks.state_takeoff(&mut r.board, &events, &trick_input);
            post_ollies(&mut ev, k, &mut r.board);
            if held && race_go(-to_start, r.tricks.rules.start_delay) {
                r.board.start();
            }
            // State 9 places at its midpoint (`0x12F398`), before the
            // frozen mode's post-step and this tick's contacts.
            if events.placing {
                let kind = r.board.reset.map_or(0, |x| x.kind);
                let current = match (&r.control, &r.track) {
                    (Control::Ai(brain), _) => brain.path,
                    (Control::Player, Some(t)) => t.path,
                    (Control::Player, None) => 0,
                };
                let (on, point, dir) = reset_point(&self.course, r.board.pos, r.board.human, current);
                r.board.place_on_path(world, point, dir);
                // `state_reset` (0x12F398) asks `rider_place` for anim
                // 0x11F, whose first clip is 115 (kind 12).
                r.anim.placed(ssx3_rider::anim::Motion::Clip { clip: 115, looping: false }, r.board.stance());
                pose_racer(r, self.anims.as_deref(), DT, true);
                // `rider_reset_motion` (0x11DF18) holds the new instance,
                // leaving the controller's rate for future starts at one.
                r.anim.clips.current.rate = 0.0;
                r.progress = self.course.line.project(point, r.progress, 20_000.0);
                r.tricks.reset_to_path(kind);
                r.tricks.placed();
                if let Control::Ai(brain) = &mut r.control {
                    brain.respawned(&self.course.ai, &r.board, on);
                }
                if let Some(t) = &mut r.track {
                    t.respawned(&self.course.ai, &r.board, on);
                }
                r.resets += 1;
                ev.reset.push(k);
                ev.scripts.push((k, ssx3_script::world::mission::event(5)));
            }
            if events.reset_over {
                // `state_reset` restores this instance's +0x90 to one.
                r.anim.clips.current.rate = 1.0;
            }
            post_crash(&mut ev, k, r, &mut crashed[k]);
            physics.push((events, phase));
            // A stall's start (`state_stall_enter`) stops layers 1 and 0
            // over 0.33 s (gp−0x7568).
            // A stall entered, or its phase moved on to another anim (the
            // stall's state step, `state_stall_enter` and `stall_play_anim`
            // `0x132FB8`, in the port's physics step): this tick's pose
            // plays it.
            let stall_entered = !stalled && r.board.stall.is_some();
            // So too the finish state's entry and its phases' anims
            // (`rider_check_finished`, `state_finish`: the brake, anim 4).
            let finish_moved = finish_of(&r.board).is_some() && finish_of(&r.board) != finish_was;
            let stall_moved = stall_entered || r.board.stall.map(|s| s.anim(&r.board)).is_some_and(|(id, clip, _)| stall_anim != Some((id, clip)));
            if stall_entered {
                r.layer1(ssx3_rider::anim::Layer1::Stop(ssx3_rider::trick::AIR_EXIT_STOP));
            }
            // The skate starts in the riding state's step (`state_ride_input`,
            // in the port's physics step), its anim (0x16) with it, so this
            // tick's pose plays it: it plays out on the step the board's
            // skate ends, and goes straight on to riding (`anim_swap`). The
            // get-up hands over to riding in the crash state's step
            // (`crash_phase_get_up`), whose anim likewise plays from it.
            // Likewise a rail caught from the air in the state step (the
            // fall's catch): its catch anim starts there.
            let caught = r.board.anim.catch_anim.is_some_and(|(t, _)| t == 0.0);
            // The fall's end (`state_fall`, `0x12F730`, its state step):
            // with the lean, crouch and brake all 0, anim 0x11F (unless it or
            // a category-9 anim plays) and the air state, so this tick's pose
            // fades it in a step (det-d: the player at 969, rider 1 at 476).
            let fall_idle = events.fall_ended && !r.tricks.air_anim.is_some_and(|a| a.id == ssx3_rider::air::anim::IDLE || a.category() == 9);
            if fall_idle {
                r.tricks.air_anim = Some(ssx3_rider::air::AirPlay::new(ssx3_rider::air::anim::IDLE, r.board.anim.rate));
            }
            // A crash's phase moving on in the crash state's step
            // (`crash_phase_anim`'s tumble, `crash_phase_air`'s and
            // `crash_phase_ground`'s anims): this tick's pose fades it in a
            // step (det-d: the player's tumble 0x170 at 2134, 0.07 of it).
            let crash_moved = crash_anim.is_some() && r.board.crash.is_some() && r.board.crash.map(|c| c.anim) != crash_anim;
            // The roots' changes the state step made come before the anims
            // it starts (`rail_face` before `state_grind_enter`).
            for op in r.board.anim.roots.drain(..) {
                r.anim.clips.apply(op);
            }
            // The crouch entered (the riding or grind state's jump) starts
            // its anim in the state step likewise.
            let crouched = std::mem::take(&mut r.board.states.crouch_entered);
            // The turn round after riding switch (anim 0x15) starts in the
            // riding state's step (`rider_switch_if_backwards`) likewise.
            let turned = !turning && r.board.anim.turning.is_some();
            // A crash that ended in the reset to the path (`Outcome::Respawn`:
            // `crash_phase_respawn` `0x12D9D8` and the lost board's calls
            // `rider_reset_to_path` in its step, state 9, which picks no
            // anim): the crash's anim plays on until the placement (the
            // traces' bones hold still through state 9's first half; the
            // port's reset is set after the contacts, so its pick here had
            // seen neither and started the air's clip, the pose turning
            // as the meter filled; on the ground, `got_up` with it, riding).
            // Got up on the ground, the crash state's step plays riding,
            // anim 5 (`crash_phase_get_up`, `0x12D848`), whatever the
            // ground; the riding state picks from the next tick.
            let got_up_riding = down && r.board.crash.is_none() && events.got_up.is_some() && r.board.grounded && r.board.reset.is_none() && !events.respawn;
            if got_up_riding {
                let (ride, blend) = ssx3_rider::anim::clips::RIDE;
                r.anim.clips.start(ride, blend);
            } else if !skating && r.board.anim.skate.is_some() || down && r.board.crash.is_none() && !events.respawn || caught || fall_idle || crash_moved || crouched || turned || took_off || r.board.anim.gate_out || stall_moved || finish_moved {
                ssx3_rider::anim::choose_in_state_step(&mut r.anim, &r.board, &mut r.tricks, self.clock);
                ssx3_rider::anim::adopt_revival(&mut r.anim, &mut r.board, &mut r.tricks);
            }
            crash_move(r, self.anims.as_deref());
            // A crash the state step or the physics started (`rider_crash`:
            // the move first, then its anim played, `0x10F178`): this tick's
            // pose plays it.
            if !down && r.board.crash.is_some() {
                ssx3_rider::anim::choose_in_state_step(&mut r.anim, &r.board, &mut r.tricks, self.clock);
                ssx3_rider::anim::adopt_revival(&mut r.anim, &mut r.board, &mut r.tricks);
            }
            // Out of the riding state in the physics (a crash, a rail, the
            // ground left for the fall, which keeps it).
            let riding = r.board.riding(&input);
            r.board.leave_riding(riding);
        }
        self.pose_all();
        let mut stepped = Vec::with_capacity(n);
        for (k, (mut events, phase)) in physics.into_iter().enumerate() {
            let dt = inputs[k].2;
            let r = &mut self.racers[k];
            // The tumble's post-step begins with the lost board's collision
            // (`tumble_post`: `lost_board_collide`), whose kicks draw.
            if r.board.tumble_mode.post.is_some() {
                let before = self.rand;
                r.board.lost_board_collide(world, &mut self.rand);
                note(&mut self.draws, tick, k, "lost board", before, self.rand);
            }
            // The touchdown's tricks, before the walls and the contacts
            // (their draws among the tick's in the game's order: a crash's
            // move before the body's collision, `air_touchdown`).
            let before = self.rand;
            let touched = r.board.air_touchdown(world, &self.tuning, &mut events);
            if touched {
                r.tricks.touchdown_land(&mut r.board, &events, &mut self.rand);
                r.board.air_post_walls(world, &self.tuning, dt, &mut events);
            }
            r.board.ground_post_step(world, &self.tuning, &mut events);
            post_ollies(&mut ev, k, &mut r.board);
            if !touched {
                r.tricks.touchdown_land(&mut r.board, &events, &mut self.rand);
            }
            r.tricks.touchdown_walls(&mut r.board, &events, &mut self.rand);
            note(&mut self.draws, tick, k, "touchdown", before, self.rand);
            // `air_touchdown`: the tricks named, then its landing's post
            // at its end on the clean way (a crash's way leaves before it).
            let landed = events.landed.is_some() && r.board.crash.is_none();
            // The touchdown into the riding state (from the air or the fall;
            // the crouch state stays) enters it there (`state_ride_enter`):
            // the glances' timer cleared this tick, not at the next state
            // step.
            if landed && !r.board.states.crouch_air && r.board.riding(&Input::default()) {
                r.glance.ride(true);
            }
            post_scripts(&mut ev, k, r, &mut named_seen[k], &mut crashed[k]);
            if landed {
                ev.scripts.push((k, ssx3_script::world::mission::event(2)));
            }
            let (drawn_up, category) = (r.tricks.drawn_up(&r.board), r.tricks.body_category());
            let before = self.rand;
            let rail_mask = ssx3_rider::object::rail_contact_mask(r.tricks.uber_grind.as_ref().map(|u| u.which));
            let (touch, push) = ssx3_rider::object::contact(&mut r.board, world, &self.tuning, drawn_up, category, rail_mask, &mut events, &mut self.rand);
            // Each `rider_hit_wall` of the contact on its own hit, in order.
            for hit in std::mem::take(&mut events.wall_hits).into_iter().flatten() {
                r.tricks.object_wall(&mut r.board, &hit.events(), &mut self.rand);
            }
            note(&mut self.draws, tick, k, "object", before, self.rand);
            // The rail's post-step: the body after the instances
            // (`rail_body_collide`), its hit judged by `rider_hit_wall` on
            // its own, before the riders' contact.
            if r.board.rails.post.is_some() {
                let before = self.rand;
                if let Some(hit) = r.board.rail_body_collide(world) {
                    r.tricks.object_wall(&mut r.board, &hit, &mut self.rand);
                    events.keep_wall(&hit);
                }
                note(&mut self.draws, tick, k, "rail body", before, self.rand);
            }
            if let ssx3_rider::object::Push::Landed(speed) = push {
                events.object_landed = Some(speed);
            }
            // `rider_contact` walks the other riders in index order: the
            // pair's bump unless the other's post-step tested it this tick
            // (the riders before this one), then this rider's own punch on
            // the other, every rider (`0x107BDC`).
            for j in (0..n).filter(|&j| j != k) {
                let (lo_i, hi_i) = (k.min(j), k.max(j));
                let pair = lo_i * n - lo_i * (lo_i + 1) / 2 + (hi_i - lo_i - 1);
                let distance = self.rows[k][j].distance;
                let before = self.rand;
                let from = ev.knocks.len();
                let mut knocks = Vec::new();
                if j > k {
                    let (lo, hi) = self.racers.split_at_mut(j);
                    let p = ssx3_rider::rivals::Pair { a: &mut lo[k].board, b: &mut hi[0].board, ia: k, ib: j, cool: &mut self.cool[pair][0], distance };
                    knocks = ssx3_rider::rivals::contact(p, &mut self.rand);
                }
                let (attacker, victim) = if j > k {
                    let (lo, hi) = self.racers.split_at_mut(j);
                    (&lo[k].board, &mut hi[0].board)
                } else {
                    let (lo, hi) = self.racers.split_at_mut(k);
                    (&hi[0].board, &mut lo[j].board)
                };
                let slot = if k < j { 1 } else { 2 };
                knocks.extend(ssx3_rider::rivals::punch_on(attacker, victim, k, j, &mut self.cool[pair][slot], distance, &mut self.rand));
                // `rider_knock`'s rivalry events: the hitter's record about
                // the knocked rider (`aggression_tally`, by bump or punch,
                // wobble or crash).
                for kn in &knocks {
                    let hitter = (bank(&self.racers[kn.by]), self.racers[kn.by].board.character);
                    let kind = u8::from(kn.crashed) + 2 * u8::from(kn.punch);
                    let knocked = self.racers[kn.rider].board.character;
                    if let Some(points) = self.relations.tally(hitter, knocked, kind)
                        && kn.by == 0
                    {
                        ev.aggression.push((knocked, points));
                    }
                }
                ev.knocks.extend(knocks);
                note(&mut self.draws, tick, k, "contact", before, self.rand);
                // A punch that crashes (`rivalry_punch_crash`, `0x10E468`):
                // the puncher's knockdown message.
                let made: Vec<_> = ev.knocks[from..].to_vec();
                for kn in made {
                    if kn.punch && kn.crashed {
                        self.racers[kn.by].tricks.knockdown();
                    }
                    // A knock's crash is `rider_crash`'s too: its trick
                    // side (`trick_crash` with the knocker), and the crash
                    // posted to the scripts there and then
                    // (`state_crash_enter`), whichever rider it knocked.
                    if kn.crashed {
                        self.racers[kn.rider].tricks.knocked_crash();
                        post_crash(&mut ev, kn.rider, &self.racers[kn.rider], &mut crashed[kn.rider]);
                    }
                }
            }
            // The `online` mod's bumping (nothing without it): the other
            // machines' riders after the race's own, as `rider_contact`
            // meets another rider, then the knocks they sent.
            if k == self.foreign.rider && !(self.foreign.bodies.is_empty() && self.foreign.incoming.is_empty()) {
                self.foreign_contacts(k, &mut ev, &mut crashed[k]);
            }
            self.racers[k].board.post_step();
            crash_move(&mut self.racers[k], self.anims.as_deref());
            post_crash(&mut ev, k, &self.racers[k], &mut crashed[k]);
            // Out of the riding state in the post-step (a knock's wobble or
            // crash, a hard landing).
            let b = &mut self.racers[k].board;
            b.leave_riding(b.riding(&inputs[k].0));
            stepped.push((events, touch, phase));
        }
        for r in &mut self.racers {
            r.board.follow_pose();
        }
        // Then the touches and the tricks (`rider_step_touch_and_tick`), and
        // the race's own book-keeping. A human player's finish that ends the
        // race takes the results (`rider_finish` → `race_results`), the
        // riders after it in the order as they stood before this tick.
        let before: Vec<(Option<f32>, f32)> = if self.taken.is_none() { self.racers.iter().map(|r| (r.finished, r.tracking.left)).collect() } else { Vec::new() };
        let mut take_at = None;
        let players = self.racers.iter().filter(|r| matches!(r.control, Control::Player)).count();
        let mut on_path = paths_now(&self.racers);
        for (k, r) in self.racers.iter_mut().enumerate() {
            let (_, trick_input, dt) = inputs[k];
            let (events, touch, phase) = stepped[k];
            ev.steps.push((k, events));
            if events.finishing {
                r.tricks.finish();
            }
            // Leaving the crash state, the player reacts on even ticks
            // (`0x12E690`); settled past the finish (state 10, phase 2) every
            // rider does, by whether it's through to the next heat
            // (`Rider+0x100`: set to 1 at every restart, `rider_restart`
            // `0x11D390`; the race's results change the human player's alone,
            // 1 in the first three, so the AI riders always cheer).
            if events.got_up.is_some() && even_tick {
                if r.tricks.player {
                    r.tricks.ask(ssx3_rider::reaction::SHRUG);
                }
                ev.crash_left.push(k);
            }
            if phase.is_some_and(|p| p < 2) && r.board.finish.is_some_and(|f| f.phase >= 2) {
                let mine = r.finished.unwrap_or(f32::INFINITY);
                let place = finish_times.iter().enumerate().filter(|&(j, t)| t.is_some_and(|t| t < mine || (t == mine && j < k))).count();
                r.tricks.ask(if place < 3 || !r.tricks.player { ssx3_rider::reaction::CHEER } else { ssx3_rider::reaction::SHRUG });
            }
            // `rider_step_touch_and_tick`'s order: the race pieces
            // (`rider_track_update`), the AI path (`rider_ai_path_update`),
            // then the tricks (`trick_tick`).
            r.progress = self.course.line.project(r.board.pos, r.progress, 5000.0);
            let at_finish = r.tracking.update(&self.course.pieces, &self.course.checkpoint_times, r.board.pos, r.board.vel, tick);
            let before = self.rand;
            path_update(r, k, &self.course.ai, &mut on_path, (r.board.pos, r.board.vel), tick, &mut self.rand);
            note(&mut self.draws, tick, k, "path", before, self.rand);
            let before = self.rand;
            let landing = r.tricks.step(&mut r.board, &events, &trick_input, dt, &mut self.rand);
            note(&mut self.draws, tick, k, "tricks", before, self.rand);
            r.tricks.prewind.tick_end();
            // The air state's exit stops layer 1.
            for cmd in std::mem::take(&mut r.tricks.layer1) {
                r.layer1(cmd);
            }
            if let Some(landing) = landing {
                ev.landings.push((k, landing));
            }
            post_ollies(&mut ev, k, &mut r.board);
            post_scripts(&mut ev, k, r, &mut named_seen[k], &mut crashed[k]);
            // `rider_checkpoint` (`0x10E558`) for each timed checkpoint
            // passed: unless race rule 9 (No Checkpoints), in a slope style
            // (`0x535612` 1) `trick_checkpoint` (`0x1194C0`) for a human
            // player, asking the handler's `+0x34`. Handler 0's
            // (`0x2397C0`) adds the seconds × 60 to the time limit and says
            // no when it is still below the riders' tick (unsigned).
            // Multiplayer's, handler 9's (`0x239F48`, two players): the
            // slot's count of checkpoints + 1; no unless it is now strictly
            // above the other player's; then no when the limit is already
            // below the tick, else the limit + the seconds × 60. A yes
            // posts message 0x29 for 2.5 s with the seconds and the
            // announcer's line (`Tricks::checkpoint`). (`Rider+0xE8`,
            // the place at the checkpoint, has no reader in the port.)
            if self.event_type == crate::event::event_type::SLOPE_STYLE && !self.rules.no_checkpoints() && matches!(r.control, Control::Player) {
                for &seconds in &r.tracking.passed {
                    let pass = if players > 1 {
                        let n = &mut self.checkpoint_counts;
                        n[k.min(1)] = n[k.min(1)].wrapping_add(1);
                        (n[1 - k.min(1)] as i16) < (n[k.min(1)] as i16)
                            && match &mut self.time_limit {
                                Some(limit) if *limit < tick as u32 => false,
                                Some(limit) => {
                                    *limit = limit.wrapping_add(seconds.wrapping_mul(60));
                                    true
                                }
                                None => true,
                            }
                    } else {
                        match &mut self.time_limit {
                            Some(limit) => {
                                *limit = limit.wrapping_add(seconds.wrapping_mul(60));
                                *limit >= tick as u32
                            }
                            None => true,
                        }
                    };
                    if pass {
                        r.tricks.checkpoint(seconds);
                    }
                }
            }
            if at_finish && self.finish_line && r.finished.is_none() {
                r.finished = Some(self.clock);
                // `Rider+0x470`: the finish state comes at the next riding tick.
                r.board.finished = true;
                ev.finished.push(k);
                if matches!(r.control, Control::Player) {
                    take_at = Some(k);
                }
            }
            // `rider_time_limit` (`0x125228`, after the track's update in
            // `rider_step_touch_and_tick`): a human player still riding,
            // outside free ride, with the event's timer running and race
            // rule 9 (No Checkpoints) clear, is out of time once the
            // elapsed ticks pass the limit's whole seconds (the limit × 1/60
            // cut to an unsigned word, `0x4135E8`) × 60: DNF and finished
            // (`rider_finish`). (Its `arcade_level_line(2)` isn't here.)
            if r.finished.is_none()
                && matches!(r.control, Control::Player)
                && let Some(limit) = self.time_limit.filter(|_| !self.rules.no_checkpoints())
            {
                let seconds = ssx3_rider::fpu::mul(ssx3_rider::fpu::from_u32(limit), 0.016_666_668) as u32;
                if i64::from(seconds) * 60 < (self.clock * 60.0).round() as i64 {
                    r.dnf = true;
                    r.finished = Some(self.clock);
                    r.board.finished = true;
                    ev.finished.push(k);
                    take_at = Some(k);
                }
            }
            // Its other end: a human player marked out (`Rider+0x480`, the
            // Give Up dialog's `rider_mark_dnf`) is finished while the game
            // races (the GameModule's state 4; without one, past the
            // countdown).
            if r.finished.is_none() && matches!(r.control, Control::Player) && r.dnf && self.game_racing.unwrap_or(!self.counting) {
                r.finished = Some(self.clock);
                r.board.finished = true;
                ev.finished.push(k);
                take_at = Some(k);
            }
            let b = &r.board;
            // A reset hull (without the scripts, whose planes do it), or
            // ground whose patch flags have bit 1 (kind 1).
            let touched = (!self.scripted && world.touches(b.pos + b.normal * 90.0, 50.0, RESET)) || events.reset_ground;
            // Its touch fires the part's event 2 (`rider_step_touch_and_tick`).
            if let Some((src, record)) = touch {
                ev.touches.push((k, src, record));
            }
            // A crash that ends lying still goes back to the course where
            // the rider is (`rider_reset_to_path`, kind 2); a reset hull
            // sends it (kind 1); the AI's own asks (kind 0). The reset's
            // midpoint placement was handled before this tick's contacts.
            if r.board.reset.is_none() && events.respawn {
                r.board.reset_to_path(2);
            } else if touched && (r.board.reset.is_none() || events.reset_touchdown) {
                // A reset hull, or a material with flag 2 in the ground
                // post-step (kind 1; the touchdown's began it already):
                // "Wrong Way!".
                if r.board.reset.is_none() {
                    r.board.reset_to_path(1);
                }
                r.tricks.wrong_way();
            }
        }
        if let (Some(k), None) = (take_at, &self.taken)
            && self.racers.iter().all(|r| r.finished.is_some() || !matches!(r.control, Control::Player))
        {
            let taken = self.results_of(|j| if j <= k { (self.racers[j].finished, self.racers[j].tracking.left) } else { before[j] });
            // The results end by setting the first human player's meter
            // (`Rider+0x2F8`, `0x23AA54`) by the finishing rider's place:
            // 0.7 first (gp−0x515C), 0.35 second (gp−0x5158), else empty.
            // (A trick event's results, `score_results`, do the same by its
            // own places: `crate::event::TrickEvent::reward_place`.)
            if self.time_limit.is_none() {
                let place = taken.iter().position(|&(j, _, _)| j == k);
                let meter = match place {
                    Some(0) => 0.7,
                    Some(1) => 0.35,
                    _ => 0.0,
                };
                if let Some(r) = self.racers.iter_mut().find(|r| matches!(r.control, Control::Player)) {
                    r.tricks.meter = meter;
                }
            }
            self.taken = Some(taken);
        }
        // Phase 9's effects step for view 0, your rider (`fx_view_step`):
        // the WorldPainter's location from its ground, or while a NIS plays
        // the event's (`nis_location`).
        if let Some(r) = self.racers.first() {
            self.painter.step(self.nis_location, r.board.ground.patch.map(|(id, _, _)| id as u8));
        }
        self.sections_step(world);
        self.codes_step();
        // Reset completion only hands over to state 4; that state's input
        // chooses its next motion on the next tick (0x12F398).
        for (k, r) in self.racers.iter_mut().enumerate() {
            if let Some(&was) = states_after_input.get(k) {
                r.board.grind_state_left(was, r.tricks.uber_grind.is_some());
            }
            if !ev.steps.iter().any(|&(i, e)| i == k && e.reset_over) {
                ssx3_rider::anim::choose(&mut r.anim, &r.board, &mut r.tricks, self.clock);
                ssx3_rider::anim::adopt_revival(&mut r.anim, &mut r.board, &mut r.tricks);
            }
            if self.anims.is_some() {
                ssx3_rider::anim::note_landing(&r.anim, &mut r.board);
            }
        }
        ev
    }

    /// Phase 9 for every rider (`rider_tick_effects`, the countdown's
    /// ticks too): the ground's section from its location (`0x22E0D0` on
    /// `+0x430`'s low byte; location 0 stands for the game's −1, before
    /// any ground).
    fn sections_step(&mut self, world: &CollisionWorld) {
        for r in &mut self.racers {
            if r.board.ground.location != 0 {
                r.board.ground.section = world.section(r.board.ground.location);
            }
        }
    }

    /// Phase 11's button code for each human player's rider
    /// ([`ssx3_rider::button_code::step`]); an AI rider's does nothing.
    fn codes_step(&mut self) {
        for r in &mut self.racers {
            if matches!(r.control, Control::Player) {
                let mut code = r.board.boosts.code;
                ssx3_rider::button_code::step(&mut code, &mut r.board, &mut r.tricks, &mut self.code_switch_off);
                r.board.boosts.code = code;
            }
        }
    }

    /// The anims' picks for the next step (`ssx3_rider::anim`), after every step,
    /// the countdown's too, as the states choose them before the physics
    /// (racing, again after the tricks' state step).
    fn choose_all(&mut self) {
        for r in &mut self.racers {
            ssx3_rider::anim::choose(&mut r.anim, &r.board, &mut r.tricks, self.clock);
            ssx3_rider::anim::adopt_revival(&mut r.anim, &mut r.board, &mut r.tricks);
            if self.anims.is_some() {
                ssx3_rider::anim::note_landing(&r.anim, &mut r.board);
            }
        }
    }

    /// The anims' time and the pose (`rider_pose`, after the physics and
    /// before the post-step, whose touchdown and contacts read it): where
    /// the board root and the body's spheres now stand.
    fn pose_all(&mut self) {
        for r in &mut self.racers {
            if r.board.reset.is_some() {
                // `state_reset_enter` (0x12F230) holds layer 2 by its
                // playback rate (+0x90), not by its blend weight (+0x94).
                r.anim.clips.current.rate = 0.0;
            }
            // A punch's or block's time, and its layers for the pose.
            let dt = DT * r.board.time_scale;
            ssx3_rider::rivals::fight_advance(&mut r.board, dt);
            // The wobble's time, its driven clip's too; the rail catch's,
            // unless another anim has taken layer 2 since.
            r.board.wobble_advance(dt);
            let taken = r.tricks.press.is_some() || r.tricks.uber_grind.is_some() || r.board.charge > 0.0 || r.board.anim.rail_spin;
            r.board.catch_advance(dt, taken);
            if let (Some((t, _)), Some(g)) = (r.board.anim.catch_anim, r.board.rail) {
                r.anim.clips.set_driven_time(0x4_0000 | ssx3_rider::anim::catch_clip(g.stance) as u32, t);
            }
            if let Some((anim, t)) = r.board.anim.wobble {
                r.anim.clips.set_driven_time(0x8_0000 | ssx3_rider::rivals::wobble_clip(anim).0 as u32, t);
            }
            // The crash anim's, which the state step played on
            // (`Crash::step`): this tick's pose, and the sphere tree the
            // post-step's contacts test, take its new time.
            if let Some(cr) = r.board.crash {
                r.anim.clips.set_driven_time(0x3_0000 | u32::from(cr.anim), cr.time);
            }
            // An Uber grind's held pose is scrubbed by the grind blend as
            // the tick's smoothing left it (update kind 10).
            if let Some(u) = r.tricks.uber_grind {
                let (clip, t) = ssx3_rider::anim::uber_grind_clip(&u, r.board.smooth.grind_lean.value);
                r.anim.clips.set_driven_time(0x7_0000 | clip as u32, t);
            }
            // At the gate, anim 0 is held at the rock the state step left
            // (update kind 8, `anim_kind_gate_rock`, in the tick's pose).
            if let Some(g) = r.board.gate.filter(|g| g.respawn.is_none()) {
                r.anim.clips.set_driven_time(0x9_0020, ssx3_rider::anim::gate_rock_time(g.rock));
            }
            // Fading out after the gate, still at the rock the gate's state
            // left (`machine+0x2A0`, which nothing clears).
            r.anim.clips.set_fading_driven_time(0x9_0020, ssx3_rider::anim::gate_rock_time(r.board.anim.gate_rock));
            (r.anim.inputs.fight, r.anim.inputs.fight_faded) = ssx3_rider::rivals::fight_layers(r.board.fight);
            (r.anim.inputs.fight_mirror, r.anim.inputs.fight_faded_mirror) = ssx3_rider::rivals::fight_mirrors(r.board.fight);
            // A punch or block started past the attack's check (in the
            // physics step) takes its place on the track now.
            if let Some(f) = r.board.fight.as_mut().filter(|f| f.seq == 0) {
                f.seq = r.anim.clips.next_layer1();
            }
            r.anim.inputs.fight_seq = ssx3_rider::rivals::fight_seqs(r.board.fight);
            // The update kinds' blends (`rider_anim_update_kind` from
            // `anim_controller_tick`, in the pose) read the smoothed values
            // as this tick's smoothing left them, not the state step's.
            r.anim.inputs.tilt = r.board.smooth.lean.value;
            r.anim.inputs.anim = r.board.smooth.lean.anim;
            r.anim.inputs.brake = r.board.smooth.brake.value;
            r.anim.inputs.grind = r.board.smooth.grind_lean.value;
            r.anim.inputs.press = (2.0 * r.board.smooth.press_hold.value - 1.0).clamp(-1.0, 1.0);
            // A press's scrubbed clips (update kinds 13 and 14), playing or
            // fading out, read the records so too.
            let clips = &mut r.anim.clips;
            let current = (!clips.empty).then_some(&mut clips.current);
            for p in current.into_iter().chain(clips.fading.iter_mut().map(|f| &mut f.playing)).filter(|p| p.driven.is_some_and(|key| key >> 16 == 0x6)) {
                if let Some(t) = ssx3_rider::press::Press::scrub_time(p.clip, &r.board) {
                    p.time = t;
                }
            }
            r.tricks.pose_step(&mut r.board);
            if std::mem::take(&mut r.board.anim.left_in_state) {
                r.anim.absorb_left(&r.board);
            }
            pose_racer(r, self.anims.as_deref(), dt, false);
        }
    }

    /// `rider_places` (`0x10F998`) in a race (ranking mode 1, by distance:
    /// `race_set_ranking` from the set-up for event kinds 0 and 5): each
    /// rider's key is −(its distance to the finish + its place × 20 cm),
    /// truncated, so a rider must be 20 cm a place ahead to pass; sorted
    /// largest first by the game's Shell sort (`0x3E5F10`), each rider's
    /// place is where it lands. Returns the changes (racer, before, now).
    pub fn rank(&mut self) -> Vec<(usize, usize, usize)> {
        let keys: Vec<i32> = self.racers.iter().map(|r| -((r.tracking.left + (r.place as i32 * 20) as f32) as i32)).collect();
        let order = shell_sort_desc(keys);
        let mut changes = Vec::new();
        for (place, k) in order.into_iter().enumerate() {
            let r = &mut self.racers[k];
            if r.place != place {
                changes.push((k, r.place, place));
            }
            r.place = place;
        }
        changes
    }

    /// Racer indices in race order: finishers by time, then by the distance
    /// to the finish.
    pub fn standings(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.racers.len()).collect();
        order.sort_by(|&a, &b| {
            let (ra, rb) = (&self.racers[a], &self.racers[b]);
            match (ra.finished, rb.finished) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => ra.tracking.left.total_cmp(&rb.tracking.left),
            }
        });
        order
    }

    /// Racer `k` asks to go back to the path (the reset button, `ResetPath`:
    /// `rider_reset_to_path`, kind 0), placed where it has got to.
    pub fn reset(&mut self, k: usize) {
        let r = &mut self.racers[k];
        if r.board.reset.is_none() {
            r.board.reset_from_input();
        }
    }

    /// Racer `k`'s save bank and character, as the relations take them
    /// ([`ssx3_rider::rivals::Relations`]).
    pub fn who(&self, k: usize) -> (usize, usize) {
        (bank(&self.racers[k]), self.racers[k].board.character)
    }

    /// The results once the game counts the race over (`0x12A250`: every
    /// human player past the line; with none, every rider): each racer's
    /// time and whether it's projected, fastest first. A rider still racing
    /// is given (`0x122D78`) the ticks so far plus the distance left (whole
    /// ticks) at its average speed so far (the course's length less the
    /// distance left, over the ticks), or at (30 − its grid slot) cm a tick
    /// if that's faster (`race_results`, `0x23A638`, which then ranks them).
    pub fn results(&self) -> Option<Vec<(usize, f32, bool)>> {
        let players: Vec<&Racer> = self.racers.iter().filter(|r| matches!(r.control, Control::Player)).collect();
        let over = if players.is_empty() { self.over() } else { players.iter().all(|r| r.finished.is_some()) };
        if !over {
            return None;
        }
        Some(self.results_of(|k| (self.racers[k].finished, self.racers[k].tracking.left)))
    }

    /// The times ranked, with `state(k)` racer `k`'s finish time and
    /// distance to the finish (`+0x470`/`+0x478`, `+0x4D0`) as
    /// `race_results` reads them.
    fn results_of(&self, state: impl Fn(usize) -> (Option<f32>, f32)) -> Vec<(usize, f32, bool)> {
        let mut times: Vec<(usize, f32, bool)> = self
            .racers
            .iter()
            .enumerate()
            .map(|(k, r)| match state(k) {
                (Some(t), _) => (k, t, false),
                (None, left) => {
                    let elapsed = (self.clock * 60.0).round().max(1.0);
                    let mut speed = (r.length - left) / elapsed;
                    if speed < 30.0 - k as f32 {
                        speed = 30.0 - k as f32;
                    }
                    (k, (elapsed + (left / speed).trunc()) / 60.0, true)
                }
            })
            .collect();
        times.sort_by(|a, b| a.1.total_cmp(&b.1));
        times
    }

    /// True once every racer has finished.
    pub fn over(&self) -> bool {
        self.racers.iter().all(|r| r.finished.is_some())
    }
}

/// The anim advance and pose, also called synchronously by `rider_place`
/// (0x11D660) before its caller resumes. Placement uses one unscaled tick.
fn pose_racer(r: &mut Racer, anims: Option<&ssx3_rider::anim::Library>, dt: f32, placing: bool) {
    pose_rider(&mut r.board, &mut r.anim, anims, dt, placing);
}

/// A rider's anims stepped and posed (`anim_controller_tick` and
/// `rider_pose`): in the game's arithmetic ([`ssx3_rider::anim::Library::pose_exact`],
/// [`Board::take_pose`]), the roots' changes of the tick's state steps
/// taken first ([`ssx3_rider::board::Anims::roots`]); without the model the port's own
/// pose ([`ssx3_rider::pose::Skeleton::body`]). `placing`: `rider_place`'s
/// pose, in state 0xD.
pub fn pose_rider(board: &mut Board, anim: &mut ssx3_rider::anim::Anim, anims: Option<&ssx3_rider::anim::Library>, dt: f32, placing: bool) {
    for op in board.anim.roots.drain(..) {
        anim.clips.apply(op);
    }
    if let Some(lib) = anims {
        anim.advance(&lib.bank(), dt);
        if let Some(spheres) = lib.skeleton.as_ref().and_then(|s| s.spheres)
            && let Some(e) = lib.pose_exact(anim, board, placing)
        {
            let absorb = if placing { 0.0 } else { anim.body };
            board.take_pose(&e, &spheres, absorb);
            board.anim.held = anim.clips.held;
            return;
        }
        // The port's pose turns its frame with the stance flag, not the roots.
        anim.clips.follow_stance(false);
    }
    let stance = board.stance();
    let turned = move |v: Vec3| if stance { Vec3::new(-v.x, -v.y, v.z) } else { v };
    let bone = anims.map(|lib| {
        // With no instance writing the board's bones the model keeps them.
        turned(anim.board_root(lib).map_or_else(|| board.posed.bone.map_or(ssx3_rider::fpu::scale3(lib.rest(), board.size()), turned), |v| ssx3_rider::fpu::scale3(v, board.size())))
    });
    let body = anims.and_then(|lib| lib.body(anim, board));
    (board.posed.body, board.posed.hips, board.posed.board_rot) = (body.map(|b| b.spheres), body.map(|b| b.hips), body.map(|b| b.board));
    board.posed.tree = body.map(|b| b.spheres.map(|o| board.pos + o));
    board.posed.tree_at = board.pos;
    board.posed.hips_at = body.map(|b| (board.pos + b.hips.0, b.hips.1));
    board.posed.child_at = body.map(|b| (board.pos + b.bones.board_child.0, b.bones.board_child.1));
    (board.posed.model_rot, board.posed.model_at) = (body.map(|b| b.model), body.map(|b| board.pos + b.at));
    board.posed.drawn_up = body.map(|_| board.pose_up());
    board.crash_start.last_frame = body.map(|b| b.frame);
    board.posed.bones = body.map(|b| b.bones);
    if let Some(b) = body {
        anim.board_kept = Some(b.board_local);
    }
    board.posed.hips_pivot = body.map_or(Vec3::ZERO, |b| turned(b.pivot));
    board.pose_bone(bone);
    board.anim.held = anim.clips.held;
}

/// A crash just started (`rider_crash`): the rider's frame moved under its
/// crash anim's first frame, what plays kept in place
/// ([`Board::move_for_crash`]); without the anims, none.
fn crash_move(r: &mut Racer, anims: Option<&ssx3_rider::anim::Library>) {
    if r.board.crash_start.pending.take().is_none() {
        return;
    }
    let (Some(lib), Some(crash)) = (anims, r.board.crash) else { return };
    let Some(clip) = ssx3_rider::crash::clip(crash.anim) else { return };
    // The roots' changes so far (a crash across a rail turns them back
    // first, `rider_crash`).
    for op in r.board.anim.roots.drain(..) {
        r.anim.clips.apply(op);
    }
    // S as the game samples it, the stance's half turn in the roots as in
    // H.
    let s = if lib.model.is_none() {
        lib.root_at(clip.clip, 0.0, r.board.stance())
    } else {
        r.anim.clips.follow_stance(r.board.stance());
        r.anim.clips.mirror = r.board.stance();
        lib.part_root(&r.anim.clips, clip.clip, 0.0)
    };
    if let Some(keep) = s.and_then(|s| r.board.move_for_crash(s)) {
        r.anim.clips.transform_roots(keep);
        r.board.anim.held = r.anim.clips.held;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use ssx3_rider::collide::Builder;
    use crate::line::Line;

    #[test]
    fn rider_restart_starts_by_the_game_mode() {
        let m = |kind, world_circuit, event, career_new| StartMode { kind, world_circuit, event, career_new };
        // A race and the trick events: the gate.
        assert_eq!(m(0, true, 3, true).start(2), Start::Gate);
        assert_eq!(m(3, false, 14, true).start(0), Start::Gate);
        // Free ride and the two challenges: the path's start by the event.
        assert_eq!(m(4, true, 3, false).start(0), Start::Path { id: 1, kind: 2 });
        assert_eq!(m(5, true, 15, false).start(2), Start::Path { id: 2, kind: 1 });
        assert_eq!(m(6, false, 19, false).start(0), Start::Path { id: 0, kind: 2 });
        assert_eq!(m(4, true, 22, false).start(0), Start::Path { id: 1, kind: 2 });
        // A new career's free ride at Happiness (event 14) in World
        // Circuit: from the air; outside World Circuit, on the path.
        assert_eq!(m(4, true, 14, true).start(0), Start::Above);
        assert_eq!(m(4, false, 14, true).start(0), Start::Path { id: 0, kind: 1 });
        assert_eq!(m(5, true, 14, true).start(0), Start::Path { id: 0, kind: 1 });
    }

    #[test]
    fn a_restart_keeps_what_rider_place_and_rider_restart_leave() {
        let world = Builder::default().build(4000.0);
        let course = Course::from_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]), 9000.0);
        let mut race = Race::new(&world, course, Tuning::default(), 2, true, 0.0);
        let b = &mut race.racers[0].board;
        (b.launch, b.tumble_mode.air, b.boosts.lets_go, b.time_scale, b.kick) = (Vec3::Y, true, false, 1.1, 50.0);
        b.boosts.code.state = 1;
        race.restart_riders(&world);
        let b = &race.racers[0].board;
        // Kept: the launch direction, the tumble's "in the air", the button
        // code and `+0x308`; set: the time scale (`rider_place`), the kick
        // (`rider_restart`'s `+0x5A4`).
        assert_eq!((b.launch, b.tumble_mode.air, b.boosts.lets_go, b.boosts.code.state), (Vec3::Y, true, false, 1));
        assert_eq!((b.time_scale, b.kick), (1.0, 0.0));
    }

    #[test]
    fn ai_riders_deleted_and_made_anew_after_the_players() {
        let world = Builder::default().build(4000.0);
        let course = Course::from_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]), 9000.0);
        let mut race = Race::new(&world, course, Tuning::default(), 6, true, 0.0);
        race.delete_ai();
        assert_eq!((race.racers.len(), race.rows.len(), race.cool.len()), (1, 1, 0));
        race.create_ai(&world, 3, |i, b| b.character = i + 2);
        assert_eq!((race.racers.len(), race.rows.len(), race.cool.len()), (4, 4, 6));
        for (k, r) in race.racers.iter().enumerate().skip(1) {
            assert!(matches!(r.control, Control::Ai(_)));
            assert_eq!((r.board.index, r.board.character), (k as u32, k + 1));
        }
        assert!(race.rows[0][3].used && !race.rows[0][4].used && race.rows[3][0].used && !race.rows[3][3].used);
    }

    #[test]
    fn requested_reset_places_after_twenty_one_progress_steps() {
        let world = Builder::default().build(4000.0);
        let course = Course::from_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]), 9000.0);
        let mut race = Race::new(&world, course, Tuning::default(), 1, true, 0.0);
        race.reset(0);
        let ev = race.step(&world, &Input::default(), &TrickInput::default());
        assert!(ev.reset.is_empty());
        assert_eq!(race.racers[0].board.reset.unwrap().progress, 0.0);
        for tick in 1..=21 {
            let ev = race.step(&world, &Input::default(), &TrickInput::default());
            assert_eq!(ev.reset == vec![0], tick == 21, "{tick}");
        }
        assert_eq!(race.racers[0].resets, 1);
    }

    #[test]
    fn free_ride_starts_riding_off_or_dropped_from_the_air() {
        let mut builder = Builder::default();
        builder.add_mesh(&[Vec3::new(-10000.0, -10000.0, 0.0), Vec3::new(10000.0, -10000.0, 0.0), Vec3::new(10000.0, 10000.0, 0.0), Vec3::new(-10000.0, 10000.0, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = builder.build(4000.0);
        let mut course = Course::from_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]), 9000.0);
        course.spots = vec![(0, Vec3::new(500.0, 0.0, 0.0), Vec3::X), (1, Vec3::new(1000.0, 0.0, 0.0), Vec3::Y)];
        let mut race = Race::new(&w, course, Tuning::default(), 1, true, 0.0);
        // Free ride on a course: kind-2 record 1, riding off at 833.3 cm/s.
        race.start = StartMode { kind: 4, world_circuit: true, event: 3, career_new: false };
        race.restart_riders(&w);
        let b = &race.racers[0].board;
        assert!(b.grounded && (b.pos.x - 1000.0).abs() < 1.0);
        assert_eq!(b.vel, Vec3::new(ssx3_rider::fpu::scale3(b.heading, 833.3334).x, ssx3_rider::fpu::scale3(b.heading, 833.3334).y, 0.0));
        assert_eq!(race.racers[0].anim.clips.current.rate, 0.0);
        let ev = race.step(&w, &Input::default(), &TrickInput::default());
        assert_eq!(ev.scripts.first().map(|e| e.0), Some(0));
        // A new career's at Happiness: 2,999.9426 cm over kind-2 record 0,
        // falling, until it lands.
        race.start = StartMode { kind: 4, world_circuit: true, event: 14, career_new: true };
        race.restart_riders(&w);
        let b = &race.racers[0].board;
        assert!(!b.grounded && b.fall.falling && (b.pos.z - 2_999.942_6).abs() < 1.0);
        // Its landing searched for from where it was dropped (`air_enter`'s
        // `predictor_start`), found under it, and no reset on the way down.
        let at = b.pos;
        let landed = (0..600).any(|_| {
            race.step(&w, &Input::default(), &TrickInput::default());
            let b = &race.racers[0].board;
            assert!(b.reset.is_none());
            if b.landing.predictor.status == 1 {
                assert!((b.landing.predictor.point - Vec3::new(at.x, at.y, 0.0)).length() < 1.0, "{:?}", b.landing.predictor.point);
            }
            b.grounded
        });
        assert!(landed);
    }

    #[test]
    fn reset_placement_clears_animation_then_holds_and_resumes_the_new_instance() {
        let mut builder = Builder::default();
        builder.add_mesh(&[Vec3::new(-10000.0, -10000.0, 0.0), Vec3::new(10000.0, -10000.0, 0.0), Vec3::new(10000.0, 10000.0, 0.0), Vec3::new(-10000.0, 10000.0, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = builder.build(4000.0);
        let course = Course::from_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]), 9000.0);
        let mut race = Race::new(&w, course, Tuning::default(), 1, true, 0.0);
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        race.anims = ssx3_rider::anim::Library::load(&root.join("DATA/CHAR")).map(std::sync::Arc::new);
        let animated = race.anims.is_some();
        let r = &mut race.racers[0];
        r.board = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        r.anim.clips.start(ssx3_rider::anim::clips::SKATE.0, 0.23);
        r.anim.clips.overlays.push(ssx3_rider::anim::Overlay::new(64, 35, 1.0));
        r.anim.clips.root.offset = Vec3::X;
        r.board.reset_to_path(0);
        r.board.reset.as_mut().unwrap().progress = 0.49;
        race.step(&w, &Input::default(), &TrickInput::default());
        let c = &race.racers[0].anim.clips;
        assert_eq!((c.current.clip, c.current.rate, c.rate, c.weight), (115, 0.0, 1.0, 1.0));
        assert_eq!(c.current.time, if animated { DT } else { 0.0 });
        assert!(c.fading.is_empty() && c.overlays.is_empty());
        assert_eq!(c.root, ssx3_rider::anim::Root::IDENTITY);
        // A stuck check may re-enter reset after the completion state ran:
        // its historical event remains, but entry holds the instance again.
        race.racers[0].board.reset.as_mut().unwrap().progress = 0.99;
        race.racers[0].board.contacts.wall_count = 5.0;
        let ev = race.step(&w, &Input::default(), &TrickInput::default());
        assert!(ev.steps.iter().any(|&(k, e)| k == 0 && e.reset_over && e.respawn));
        assert!(race.racers[0].board.reset.is_some());
        assert_eq!(race.racers[0].anim.clips.current.rate, 0.0);
        assert_eq!(race.racers[0].anim.clips.current.time, if animated { DT } else { 0.0 });
        race.racers[0].board.contacts.wall_count = 0.0;
        race.racers[0].board.reset.as_mut().unwrap().progress = 0.99;
        let ev = race.step(&w, &Input::default(), &TrickInput::default());
        assert!(ev.steps.iter().any(|&(k, e)| k == 0 && e.reset_over));
        let c = &race.racers[0].anim.clips;
        assert_eq!((c.current.clip, c.current.rate), (115, 1.0));
        assert_eq!(c.current.time, if animated { ssx3_rider::fpu::add(DT, DT) } else { 0.0 });
        let ev = race.step(&w, &Input::default(), &TrickInput::default());
        assert!(ev.steps.iter().any(|&(k, e)| k == 0 && e.fall_ended));
        let c = &race.racers[0].anim.clips;
        assert_eq!((c.current.clip, c.current.driven), (115, Some(u32::from(ssx3_rider::air::anim::IDLE))));
        assert!(c.fading.is_empty());
        assert_eq!(c.current.time, if animated { ssx3_rider::fpu::add(ssx3_rider::fpu::add(DT, DT), DT) } else { 0.0 });
    }

    #[test]
    fn teleport_replaces_animation_tracks_with_a_fresh_riding_motion() {
        let mut builder = Builder::default();
        builder.add_mesh(&[Vec3::new(-10000.0, -10000.0, 0.0), Vec3::new(10000.0, -10000.0, 0.0), Vec3::new(10000.0, 10000.0, 0.0), Vec3::new(-10000.0, 10000.0, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = builder.build(4000.0);
        let course = Course::from_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]), 9000.0);
        let mut race = Race::new(&w, course, Tuning::default(), 1, true, 0.0);
        let r = &mut race.racers[0];
        r.anim.clips.start(ssx3_rider::anim::clips::SKATE.0, 0.23);
        r.anim.clips.overlays.push(ssx3_rider::anim::Overlay::new(64, 35, 1.0));
        r.anim.clips.root.offset = Vec3::X;
        r.teleport_to = Some((Vec3::X * 1000.0, Vec3::X));
        let ev = race.step(&w, &Input::default(), &TrickInput::default());
        assert_eq!(ev.placed, vec![0]);
        let c = &race.racers[0].anim.clips;
        assert_eq!(c.current.blend, Some(ssx3_rider::anim::clips::RIDE.0));
        assert_eq!((c.weight, c.fade_in, c.rate), (1.0, 0.0, 1.0));
        assert!(c.fading.is_empty() && c.overlays.is_empty());
        assert_eq!(c.root, ssx3_rider::anim::Root::IDENTITY);
    }

    #[test]
    fn reset_midpoint_places_before_rider_contacts() {
        let mut builder = Builder::default();
        builder.add_mesh(&[Vec3::new(-10000.0, -10000.0, 0.0), Vec3::new(10000.0, -10000.0, 0.0), Vec3::new(10000.0, 10000.0, 0.0), Vec3::new(-10000.0, 10000.0, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let world = builder.build(4000.0);
        let course = Course::from_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]), 9000.0);
        let mut race = Race::new(&world, course, Tuning::default(), 2, true, 0.0);
        let old = Vec3::new(1000.0, 1000.0, 0.0);
        let (_, point, dir) = reset_point(&race.course, old, true, 0);
        race.racers[0].board = Board::spawn(&world, old, dir);
        race.racers[0].board.pos = old;
        race.racers[0].board.reset_to_path(0);
        race.racers[0].board.reset.as_mut().unwrap().progress = 0.49;
        race.racers[0].board.contacts.wall_count = 5.0;
        race.racers[1].control = Control::Player;
        race.racers[1].board = Board::spawn(&world, point, dir);
        race.racers[1].board.pos = point + Vec3::new(0.0, 30.0, 200.0);
        race.racers[1].board.reset_to_path(2);
        let ev = race.step(&world, &Input::default(), &TrickInput::default());
        assert_eq!(ev.reset, vec![0]);
        assert!(race.racers[0].board.pos.y < point.y);
        assert!(race.racers[1].board.pos.y > point.y + 30.0);
        assert_eq!(race.cool[0][0], ssx3_rider::rivals::COOLDOWN);
        assert_eq!(race.racers[0].resets, 1);
        assert_eq!(race.racers[0].board.contacts.wall_count, 0.0);
        assert!(race.racers[0].board.reset.is_some_and(|r| r.kind == 0 && r.progress > 0.5));
    }

    #[test]
    fn finish_entry_precedes_attacks_and_riding_draws() {
        let mut builder = Builder::default();
        builder.add_mesh(&[Vec3::new(-10000.0, -10000.0, 0.0), Vec3::new(10000.0, -10000.0, 0.0), Vec3::new(10000.0, 10000.0, 0.0), Vec3::new(-10000.0, 10000.0, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = builder.build(4000.0);
        let line = Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]);
        for punching in [false, true] {
            let mut race = Race::new(&w, Course::from_line(line.clone(), 9000.0), Tuning::default(), 1, true, 0.0);
            let r = &mut race.racers[0];
            r.board = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            r.board.vel = Vec3::X * 1500.0;
            r.board.normal = Vec3::new(0.0, 0.8, 0.6);
            r.board.smooth.lean.anim = 1.0;
            assert!(r.board.flourish_toss(&Input::default()));
            if punching {
                assert!(ssx3_rider::rivals::attack(&mut r.board, true, false));
            }
            r.board.finished = true;
            r.tricks.ask(ssx3_rider::reaction::CHEER);
            race.draws = Some(Vec::new());
            let ev = race.step(&w, &Input::default(), &TrickInput { grabs: ssx3_rider::trick::L1, ..TrickInput::default() });
            assert!(ev.steps.iter().any(|&(k, e)| k == 0 && e.finishing));
            assert!(race.racers[0].board.finish.is_some());
            assert!(!race.racers[0].board.states.attacking);
            if !punching {
                assert!(race.racers[0].board.fight.is_none());
            }
            assert!(ev.reactions.is_empty());
            assert!(race.draws.as_ref().unwrap().iter().all(|&(_, _, site, _)| !matches!(site, "reaction" | "glance" | "flourish")));
        }
    }

    /// The countdown beeps as it begins (count 3, state 3's enter), at
    /// 120 and 60 ticks to the start (2, 1) and with the go (0,
    /// `gamestate_countdown_tick` `0x234B40`); a race without one none.
    #[test]
    fn the_countdown_beeps_four_times_the_last_with_the_go() {
        let mut b = Builder::default();
        let h = 100_000.0;
        b.add_mesh(&[Vec3::new(-h, 0.0, -h), Vec3::new(h, 0.0, -h), Vec3::new(h, 0.0, h), Vec3::new(-h, 0.0, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=20).map(|i| Vec3::new(0.0, 0.0, -(i as f32) * 500.0)).collect());
        for (countdown, want) in [(3.0, vec![(0, 3, false), (60, 2, false), (120, 1, false), (180, 0, true)]), (0.0, vec![])] {
            let mut race = Race::new(&w, Course::from_line(line.clone(), 9_000.0), Tuning::default(), 2, false, countdown);
            let beeps: Vec<(usize, u8, bool)> = (0..300).filter_map(|k| {
                let ev = race.step(&w, &Input::default(), &TrickInput::default());
                ev.countdown.map(|c| (k, c, ev.started))
            }).collect();
            assert_eq!(beeps, want);
        }
    }

    /// Six autopilot riders on a long straight 10° slope all finish, in an order.
    #[test]
    fn a_field_races_to_the_finish() {
        let (s, c) = 10f32.to_radians().sin_cos();
        let h = 200_000.0;
        let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
        let mut b = Builder::default();
        b.add_mesh(&[p(-h, -h), p(h, -h), p(h, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=200).map(|i| p(i as f32 * 500.0, 0.0)).collect());
        let finish = line.length() - 1000.0;
        let course = Course::from_line(line, finish);
        let mut race = Race::new(&w, course, Tuning::default(), 6, false, 3.0);
        let mut started = false;
        for _ in 0..60 * 200 {
            let ev = race.step(&w, &Input::default(), &TrickInput::default());
            started |= ev.started;
            if race.over() {
                break;
            }
        }
        assert!(started);
        assert!(race.over(), "not everyone finished: {:?}", race.racers.iter().map(|r| r.progress).collect::<Vec<_>>());
        let order = race.standings();
        let times: Vec<f32> = order.iter().map(|&k| race.racers[k].finished.unwrap()).collect();
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "{times:?}");
        // Rubber-banding keeps the field together.
        assert!(times[5] - times[0] < 20.0, "spread {:?}", times);
    }

    /// Each rider goes on its slot (the first slot's when it has none)
    /// moved along the slot's direction by 90 × its size − 90 cm, on the
    /// ground and facing that way; a restart puts every rider back so,
    /// keeping its character and outfit and an AI rider its controller.
    #[test]
    fn riders_are_placed_on_their_slots_by_their_size() {
        let mut b = Builder::default();
        b.add_mesh(&[Vec3::new(-1e5, -1e5, 0.0), Vec3::new(1e5, -1e5, 0.0), Vec3::new(1e5, 1e5, 0.0), Vec3::new(-1e5, 1e5, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=100).map(|i| Vec3::new(i as f32 * 1000.0, 0.0, 0.0)).collect());
        let mut course = Course::from_line(line, 100_000.0);
        course.starts = vec![(Vec3::new(1000.0, 0.0, 40.0), Vec3::X), (Vec3::new(1000.0, 300.0, 40.0), Vec3::Y)];
        assert_eq!(start_point(&course, 1, 1.0), (Vec3::new(1000.0, 300.0, 40.0), Vec3::Y));
        let mut race = Race::new(&w, course, Tuning::default(), 3, true, 0.0);
        // Sizes 0.7 (character 5), 1.0 (character 7) and an outfit's 0.5.
        race.racers[0].board.character = 5;
        race.racers[1].board.character = 7;
        race.racers[2].board.outfit_size = Some(0.5);
        if let Control::Ai(brain) = &mut race.racers[1].control {
            brain.desired = 123.0;
        }
        race.racers[1].finished = Some(5.0);
        race.tick = 50;
        race.restart_riders(&w);
        assert_eq!(race.tick, 0);
        let at = |race: &Race, k: usize| race.racers[k].board.pos;
        assert!(at(&race, 0).abs_diff_eq(Vec3::new(1000.0 - 27.0, 0.0, 0.0), 1e-2), "{}", at(&race, 0));
        assert!(at(&race, 1).abs_diff_eq(Vec3::new(1000.0, 300.0, 0.0), 1e-2), "{}", at(&race, 1));
        assert!(at(&race, 2).abs_diff_eq(Vec3::new(1000.0 - 45.0, 0.0, 0.0), 1e-2), "{}", at(&race, 2));
        assert!(race.racers[1].board.heading.abs_diff_eq(Vec3::Y, 1e-5) && race.racers[1].board.grounded);
        assert_eq!(race.racers[1].finished, None);
        let desired = |race: &Race| match &race.racers[1].control {
            Control::Ai(brain) => brain.desired,
            Control::Player => f32::NAN,
        };
        assert_eq!(desired(&race), 123.0);
        // The restart: the same places, the same riders.
        let again = race.restarted(&w, 0.0);
        assert_eq!((0..3).map(|k| at(&again, k)).collect::<Vec<_>>(), (0..3).map(|k| at(&race, k)).collect::<Vec<_>>());
        assert_eq!((again.racers[0].board.character, again.racers[2].board.outfit_size), (5, Some(0.5)));
        assert!(matches!(again.racers[0].control, Control::Player) && again.racers[0].board.human);
        assert_eq!(desired(&again), 123.0);
        // Without a countdown no gate; with one, every rider stands in the
        // gate's anim 0 from its restart (`state_gate_enter`), mirrored by
        // its stance, before any step runs.
        assert_ne!(again.racers[0].anim.clips.current.driven, Some(0x9_0020));
        race.racers[1].board.goofy = true;
        let counting = race.restarted(&w, 3.0);
        for r in &counting.racers {
            let c = &r.anim.clips;
            assert_eq!((c.current.driven, c.current.clip, c.current.time, c.weight), (Some(0x9_0020), 32, 0.0, 1.0));
            assert!(c.fading.is_empty());
            assert_eq!(c.current.mirror, r.board.stance());
        }
        assert!(counting.racers[1].anim.clips.current.mirror);
    }

    /// The places: 20 cm a place to pass, and the Shell sort's order.
    #[test]
    fn places_go_by_distance_with_a_margin() {
        assert_eq!(shell_sort_desc(vec![-5, 3, 9, 3, -1, 7]), vec![2, 5, 3, 1, 4, 0]);
        let mut b = Builder::default();
        b.add_mesh(&[Vec3::new(-1e5, -1e5, 0.0), Vec3::new(1e5, -1e5, 0.0), Vec3::new(1e5, 1e5, 0.0), Vec3::new(-1e5, 1e5, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=100).map(|i| Vec3::new(i as f32 * 1000.0, 0.0, 0.0)).collect());
        let mut race = Race::new(&w, Course::from_line(line, 100_000.0), Tuning::default(), 2, true, 0.0);
        // Rider 1, second, 10 cm ahead: not enough to pass.
        race.racers[0].tracking.left = 5_000.0;
        race.racers[1].tracking.left = 4_990.0;
        assert!(race.rank().is_empty());
        // 30 cm ahead passes.
        race.racers[1].tracking.left = 4_970.0;
        assert_eq!(race.rank(), vec![(1, 1, 0), (0, 0, 1)]);
    }

    /// Once the player is past the line the race is over: a rider still on
    /// the course gets the time so far plus the rest at its average speed,
    /// or at (30 − its slot) cm a tick if that's faster.
    #[test]
    fn the_race_ends_with_the_player_and_projects_the_rest() {
        let mut b = Builder::default();
        b.add_mesh(&[Vec3::new(-1e5, -1e5, 0.0), Vec3::new(1e5, -1e5, 0.0), Vec3::new(1e5, 1e5, 0.0), Vec3::new(-1e5, 1e5, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=100).map(|i| Vec3::new(i as f32 * 1000.0, 0.0, 0.0)).collect());
        let mut race = Race::new(&w, Course::from_line(line, 100_000.0), Tuning::default(), 3, true, 0.0);
        race.clock = 100.0;
        assert!(race.results().is_none());
        race.racers[0].finished = Some(90.0);
        race.racers[1].tracking.left = 50_000.0; // 500 cm/s so far: (30 − 1) cm a tick is faster
        race.racers[2].tracking.left = 1_000.0; // 990 cm/s: (30 − 2) cm a tick is faster
        let r = race.results().unwrap();
        assert_eq!(r[0], (0, 90.0, false));
        assert_eq!(r[1].0, 2);
        assert!((r[1].1 - (6000.0 + (1000.0f32 / 28.0).trunc()) / 60.0).abs() < 1e-3);
        assert!((r[2].1 - (6000.0 + (50_000.0f32 / 29.0).trunc()) / 60.0).abs() < 1e-3, "{r:?}");
    }
}
