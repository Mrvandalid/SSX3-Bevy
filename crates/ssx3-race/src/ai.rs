//! The game's AI rider, transcribed from its code (`docs/code/ai.md`). It
//! follows the location's AI paths: it aims at a point 796 cm ahead on its
//! path, chooses a new path at junctions, near a path's end and when it strays
//! more than 5 m, and turns path events into the same controls a player gives.
//! Jump events set the speed to approach at, where to crouch and what trick to
//! prepare; speed events cap its speed. Between them it rides tucked. Near
//! other riders it picks a rival to chase or take revenge on, and punches
//! and blocks (`docs/code/rivals.md`). Side events press the board.

use glam::Vec3;
use ssx3_formats::world::aip;

use ssx3_rider::board::{Board, Input};
use crate::line::Line;
use ssx3_rider::air::Rotation;
use ssx3_rider::trick::{grab_buttons, grab_markers, GrabKind, TrickInput, Tricks, L1, R1};

/// Another rider as the AI sees it (`Rider+0x00` rows): where it is, how it
/// moves, whether it's the player (`+0x874`), punching, or down.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rider {
    pub pos: Vec3,
    pub vel: Vec3,
    pub player: bool,
    pub punching: bool,
    pub down: bool,
    /// The AI path it is on (`Rider+0xAB8`; the player's tracked too).
    pub path: Option<usize>,
}

/// What the AI knows of the race around it: the riders by index (its own
/// `me`), its revenge target (`Rider+0xF8`, `riders_revenge`), and its
/// aggression against each rider (`ai_aggression(me, j)`, [`ssx3_rider::rivals::Relations`]).
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub me: usize,
    pub riders: &'a [Option<Rider>],
    pub hit_by: Option<usize>,
    pub aggression: [i8; 6],
    /// Its meter (`Rider+0x2F8`) and whether its trick level's timer runs
    /// (`+0x2F0`): cruising it boosts with the meter at 0.9 or more.
    pub meter: f32,
    pub level_timer: bool,
    /// Its rows for the other riders (`Rider+0x00`, [`ssx3_rider::glance::Row`]:
    /// the distance and bearing as `riders_rows_tick` last left them),
    /// which the rival search, the punches and the blocks read.
    pub rows: Option<&'a [ssx3_rider::glance::Row; 6]>,
    /// In the grind state (7: on a rail, or let go by it and waiting for
    /// the state's next step), its controller is `ai_grind`: the grind
    /// stance (`Rider+0x328`) and whether a rail spin's anim plays
    /// (category 14).
    pub grind: Option<(u8, bool)>,
}

/// `paths_near` (`0x26ACE0`, all paths, as `ai_choose_path` asks): first
/// every path whose box holds `p`, in order, then the rest by their box's
/// distance, nearest first (ties to the lower index); at most `max`.
fn paths_near(paths: &[AiPath], p: Vec3, max: usize) -> Vec<usize> {
    nearest_boxes(paths.len(), |i| paths[i].box_distance(p), max)
}

/// `paths_near` asking for open paths only (through `0x26ACC0`, as
/// `rider_path_update` does): a closed path (`+0x3C` 0) counts as 10³⁷ off,
/// and so does one already taken, so when the open ones run out the list is
/// filled with the lowest index again and again.
pub(crate) fn paths_near_open(paths: &[AiPath], p: Vec3, max: usize) -> Vec<usize> {
    let n = max.min(paths.len());
    let mut out = Vec::with_capacity(n);
    let mut d: Vec<f32> = Vec::with_capacity(paths.len());
    for q in paths {
        let i = d.len();
        d.push(if q.open { q.box_distance(p) } else { 1e37 });
        if d[i] == 0.0 {
            d[i] = 1e37;
            out.push(i);
            if out.len() == n {
                return out;
            }
        }
    }
    while out.len() < n {
        let i = (1..d.len()).fold(0, |b, i| if d[b] <= d[i] { b } else { i });
        out.push(i);
        d[i] = 1e37;
    }
    out
}

/// The order `paths_near` takes, of `n` paths by their box distances.
pub(crate) fn nearest_boxes(n: usize, distance: impl Fn(usize) -> f32, max: usize) -> Vec<usize> {
    let mut inside: Vec<usize> = (0..n).filter(|&i| distance(i) == 0.0).collect();
    let mut rest: Vec<(f32, usize)> = (0..n).filter(|&i| distance(i) > 0.0).map(|i| (distance(i), i)).collect();
    rest.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    inside.extend(rest.into_iter().map(|r| r.1));
    inside.truncate(max);
    inside
}

/// The heat (the event runner's `+0x00`, which `ai_init` reads). The port's
/// race is a Quick Play race, which the races' handler (`0x239FE0`) puts
/// straight into the final, heat 3, as it does every race outside World
/// Circuit (the set-up's mode byte `0x535611` not 0); World Circuit runs
/// heats 1 to 3.
const HEAT: u32 = 3;

/// An AI rider's lane class (`ai_path_class`, `0x10C450`) by its grid slot
/// and the heat: slots 1–2 class 1 in heats 1 and 2, else 2; slot 3 class 0
/// in heat 1, else 1; slot 4 class 0 in heats 1 and 2, else 1; others 0.
fn lane_class(slot: u32, heat: u32) -> u32 {
    match slot {
        1 | 2 => if heat <= 2 { 1 } else { 2 },
        3 => u32::from(heat != 1),
        4 => u32::from(heat > 2),
        _ => 0,
    }
}

/// The lane weight (`ai_path_weight`, `0x10D870`): class 0 needs the
/// path's lane flag b3, 1 b2, 2 b1, others (b3 = b2) = b1; then
/// (4 − b3 − b2 − b1) × 33.3 (`gp−0x7CE8`, 33.3 itself, not a third of
/// 100), and 0 for a path failing its lane.
fn lane_weight(class: u32, flags: u32) -> f32 {
    let (b3, b2, b1) = ((flags >> 3) & 1, (flags >> 2) & 1, (flags >> 1) & 1);
    let ok = match class {
        0 => b3 != 0,
        1 => b2 != 0,
        2 => b1 != 0,
        _ => (b3 == b2) == (b1 != 0),
    };
    if ok { (4 - b3 - b2 - b1) as f32 * 33.3 } else { 0.0 }
}

/// What an AI rider's preference reads besides the path: its lane class,
/// whether it may take special paths (`machine+0xE04`: slot 1 in the
/// final, `ai_init`), its speed, the probe 796 cm ahead, how many other AI
/// riders are on the path, and whether it's the path its revenge target is
/// on.
struct Preference {
    class: u32,
    special: bool,
    speed: f32,
    probe: Vec3,
    others: usize,
    revenge: bool,
}

/// An AI rider's preference for a path (`ai_path_score`, `0x10D410`):
/// 0 failing its lane or a special path (bit 0) for a rider not allowed
/// them, or by its speed class c
/// (20, 40 … 120 km/h for 1–6, else 0) a kind-0 path when faster than it or
/// a kind-3 path when slower; −1 with the probe more than 50 m off it (in x
/// and y); 100 for the revenge target's path; else max(0, 100 − 1.6×10⁻⁵
/// d²) / 4.4 + kind / 66 + the crowding (100 with no other AI rider on it,
/// 25 with one, 0 with more) / 4.4 + the lane weight / 22, + 100 / 4.4 on a
/// special path allowed, + with the random flag (`+0xE08`, [`Brain::random`])
/// `rand()` % 100 × 0.09090909, a random 0–9 drawn for each path that gets
/// this far.
fn path_score(path: &AiPath, p: &Preference, rand: Option<&mut crate::rand::Rand>) -> f32 {
    let flags = path.flags;
    let (c, k) = ((flags >> 7) & 7, (flags >> 4) & 7);
    let w = lane_weight(p.class, flags);
    if w <= 0.0 || (flags & 1 != 0 && !p.special) {
        return 0.0;
    }
    let limit = match c {
        1 => 20.0,
        2 => 40.0,
        3 => 60.0,
        4 => 80.0,
        5 => 100.0,
        6 => 120.0,
        _ => 0.0,
    };
    let kmh = p.speed * 0.036;
    if (k == 0 && kmh > limit) || (k == 3 && kmh < limit) {
        return 0.0;
    }
    let d = path.flat_distance(p.probe);
    if d > 5000.0 {
        return -1.0;
    }
    if p.revenge {
        return 100.0;
    }
    let crowd = match p.others {
        0 => 100.0,
        1 => 25.0,
        _ => 0.0,
    };
    let special = if flags & 1 != 0 { 22.727_272 } else { 0.0 };
    let random = rand.map_or(0.0, |r| (r.draw() % 100) as f32 * 0.090_909_09);
    // The kind's term as the game has it: k × ⅓ × 1/22; the seven terms
    // summed in order.
    (100.0 - d * d * 1.6e-5).max(0.0) * 0.227_272_73 + k as f32 * 0.333_333_34 * 0.045_454_547 + crowd * 0.227_272_73 + w / 22.0 + special + random
}

/// The grind state (7) for [`Around::grind`]: on a rail neither pressing
/// (1) nor crouching (2), or let go by it with the state's step still to
/// come ([`ssx3_rider::board::Rails::off`]); its grind stance, and whether a rail spin's
/// anim plays (`spinning` on the rail; off it, the spin the leave kept).
pub fn grind_state(board: &Board, spinning: bool) -> Option<(u8, bool)> {
    if board.crash.is_some() || board.finish.is_some() || board.reset.is_some() || board.anim.wobble.is_some() || board.stall.is_some() {
        return None;
    }
    if let Some(g) = board.rail {
        return (board.press == 0 && board.charge == 0.0 && !board.states.crouch_air).then_some((g.stance, spinning));
    }
    board.rails.off.filter(|_| !board.grounded && !board.states.crouch_air && !board.fall.falling).map(|(stance, spin)| (stance, spin.is_some()))
}

impl Around<'_> {
    /// No one around.
    pub fn alone() -> Around<'static> {
        Around { me: 0, riders: &[], hit_by: None, aggression: [0; 6], meter: 0.0, level_timer: false, rows: None, grind: None }
    }
}

/// The strategy besides the jump (`+0xF38`): cruise, chase, revenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Strategy {
    Cruise,
    Chase,
    Revenge,
}

/// An angle wrapped to ±π.
/// An angle wrapped to [−π, π) as the strategies take it in the EE's
/// arithmetic: a − ⌊a × 0.15915494 + 0.5⌋ × 6.2831855 (`mul.s`, `add.s`,
/// `cvt.w.s` less 1 when that rounded up, `mul.s`, `sub.s`; `gp−0x7FA8`,
/// `gp−0x7FA4`).
fn wrap_ee(a: f32) -> f32 {
    use ssx3_rider::fpu::{fadd, fsub, mul};
    let x = fadd(mul(a, 0.159_154_94), 0.5);
    let k = x as i32 as f32;
    let k = if x < k { fsub(k, 1.0) } else { k };
    fsub(a, mul(k, std::f32::consts::TAU))
}

fn wrap(a: f32) -> f32 {
    a - ((a / std::f32::consts::TAU) + 0.5).floor() * std::f32::consts::TAU
}

/// The AI's percentage rolls (`ai_sloppy`, `ai_may_uber`, `ai_may_tweak`,
/// `ai_may_grab`, `ai_block`): `rand()` % 100, unsigned (`divu`).
fn percent(rand: &mut crate::rand::Rand) -> f32 {
    (rand.draw() % 100) as f32
}

/// The bearing of `d` in the ground plane (atan2(y, x)).
fn bearing(d: Vec3) -> f32 {
    ssx3_rider::fpu::atan2(d.y, d.x)
}

/// The events' runtime types: the file's types in this order (`0x26A0A0`).
const EVENT_TYPES: [i64; 21] = [-1, 0, 1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 100, 101, 102, 103, 110, 111, 112, 113, 300];
/// Runtime event types the AI reads.
pub const JUMP: u32 = 16;
pub const SPEED: u32 = 17;
pub const SIDE: u32 = 19;
/// Junctions: where the AI chooses its path again (`0x26A9B0`).
const JUNCTIONS: [u32; 2] = [18, 20];

/// The look-ahead along the path (cm).
const AHEAD: f32 = 796.0;
/// km/h to cm/s.
const KMH: f32 = 27.77778;
/// The AI's speed margin around its desired speed (cm/s; 5 km/h).
const MARGIN: f32 = 138.8889;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Event {
    pub kind: u32,
    pub value: u32,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AiPath {
    pub line: Line,
    pub events: Vec<Event>,
    /// The flags word (`+0x38`, header item 100; 46 when missing): a speed
    /// class (bits 7–9), a kind (bits 4–6), three lane flags (bits 3–1)
    /// and a special flag (bit 0), which the AI's preference reads
    /// ([`path_score`]).
    pub flags: u32,
    /// Open (`+0x3C`, header item 101; 1 when missing): only open paths are
    /// near for `rider_path_update` ([`paths_near_open`]).
    pub open: bool,
    /// The bounding box (`+0x1C`, `+0x28`), by which the paths near a
    /// point are found ([`paths_near`]).
    pub bounds: (Vec3, Vec3),
}

impl AiPath {
    pub fn new(p: &aip::Path) -> Option<Self> {
        if p.points.len() < 2 {
            return None;
        }
        let events = p
            .events
            .iter()
            .map(|&(t, value, start, end)| Event { kind: EVENT_TYPES.iter().position(|&k| k == i64::from(t as i32)).unwrap_or(0) as u32, value, start, end })
            .collect();
        let flags = p.items.iter().find(|i| i.0 == 100).map_or(46, |i| i.1);
        let open = p.items.iter().find(|i| i.0 == 101).is_none_or(|i| i.1 != 0);
        let bounds = (Vec3::from(p.bounds[0]), Vec3::from(p.bounds[1]));
        Some(AiPath { line: Line::from_steps(Vec3::from(p.points[0]), &p.steps), events, flags, open, bounds })
    }

    /// A path standing for a line alone (no AI paths): the default flags,
    /// the line's box.
    pub fn of_line(line: Line) -> Self {
        let bounds = line.points.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)));
        AiPath { line, events: Vec::new(), flags: 46, open: true, bounds }
    }

    /// `path_box_distance` (`0x26A6D8`): the largest of the three axis
    /// distances from `p` to the box, 0 inside.
    pub(crate) fn box_distance(&self, p: Vec3) -> f32 {
        let (lo, hi) = self.bounds;
        (lo - p).max(p - hi).max(Vec3::ZERO).max_element()
    }

    /// The distance from `p` to the path in x and y (`path_project` with
    /// `flat`: the nearest segment and the distance off it both in x and y).
    fn flat_distance(&self, p: Vec3) -> f32 {
        let q = p.truncate();
        self.line.points.windows(2).map(|w| {
            let (a, b) = (w[0].truncate(), w[1].truncate());
            let ab = b - a;
            let t = if ab.length_squared() > 0.0 { ((q - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            (a + ab * t).distance(q)
        }).fold(f32::MAX, f32::min)
    }

    /// Events overlapping `[s0, s1]` (`0x26A7A8`).
    pub(crate) fn events_in(&self, s0: f32, s1: f32) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(move |e| e.start <= s1 && e.end >= s0)
    }

    /// `path_place_point` (`0x269C40`): where to put a rider back at
    /// distance `d`. Both bounds start 50 cm on; over the events covering
    /// `d`, a jump (file type 110) raises the first to its end, a type-100
    /// event lowers the second to its start and a type-102 event raises it
    /// to its end; `d` becomes the first if the second came down to `d`,
    /// else the second, and the point there.
    pub(crate) fn place_point(&self, d: &mut f32) -> Vec3 {
        let (mut a, mut b) = (*d + 50.0, *d + 50.0);
        for e in self.events.iter().filter(|e| e.start <= *d && *d <= e.end) {
            match e.kind {
                16 => a = a.max(e.end),
                12 => b = b.min(e.start),
                14 => b = b.max(e.end),
                _ => {}
            }
        }
        *d = if b == *d { a } else { b };
        self.line.at(*d)
    }

    /// Whether a junction overlaps `[s0, s1]` (`path_junction_in`, `0x26A9B0`).
    pub(crate) fn junction_in(&self, s0: f32, s1: f32) -> bool {
        self.events_in(s0, s1).any(|e| JUNCTIONS.contains(&e.kind))
    }
}

/// The jump strategy (`+0xF38` 0, `0x1009E0`), riding at its event.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct Jump {
    event: Event,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Brain {
    /// The AI path followed (`Rider+0xAB8`), the distance along it now and
    /// last step, the nearest point, how far off it the rider is, and the target.
    pub path: usize,
    /// Its grid slot (1–5 for the race's AI riders, which choose paths by
    /// their preference; 0, the autopilot and the player's tracking, by
    /// the geometric score), and what it last knew of the other riders'
    /// paths: the other AI riders' and its revenge target's.
    slot: u32,
    others: Vec<usize>,
    revenge_path: Option<usize>,
    placed: bool,
    pub s: f32,
    s_prev: f32,
    /// The projection's cache (the step last found and its distance along:
    /// the "AI path intersect info", `Rider+0xABC`).
    cache: Option<(usize, f32)>,
    nearest: Vec3,
    pub lateral: f32,
    pub target: Vec3,
    /// The target as the path update copied it before choosing again
    /// (`+0x4B0`, `0x1125A8`), which the steering aims read (`0x100610`):
    /// on a tick that changes the path, the old path's.
    aim_target: Vec3,
    /// The path the last path update projected on before choosing, and
    /// its cache as it found it: what a replay's resync projects the aim
    /// on again ([`Brain::taken_at`]).
    aimed: Option<(usize, Option<(usize, f32)>)>,
    /// The jump approached (strategy "jump"), if any; otherwise it cruises.
    jump: Option<Jump>,
    /// The last jump event found's start and end points (`+0xE50`,
    /// `+0xE60`: `ai_jump_event` writes them whenever it finds one), and
    /// whether the last plan holds the crouch until near its end (`+0xE1C`,
    /// the event's bit 3: `ai_plan_jump`).
    jump_points: (Vec3, Vec3),
    hold_to_end: bool,
    /// The spin and flip prepared for the jump just taken.
    prepared: (f32, f32),
    /// Its own count of steps, and the race's game tick when the race gives
    /// it (`game_tick`, which the game's every-6, -12 and -60-tick checks
    /// read), and whether it has passed the finish (`+0x4D4` no longer
    /// positive: no more path choices).
    frame: u32,
    pub tick: Option<i64>,
    pub past_finish: bool,
    /// The strategy, the rival (`+0xE70`) and whether it's a revenge, the
    /// frame of its last punch (`Rider+0xF4`), and a block's time left
    /// (`+0xF30`).
    strategy: Strategy,
    rival: Option<(usize, bool)>,
    last_punch: Option<i64>,
    block: (f32, bool),
    /// Its skill (`+0xDF8`, 0–100) and trick skill (`+0xDFC`, 0–1), from its
    /// grid preset (`ai_set_skill`).
    pub skill: f32,
    pub trick_skill: f32,
    /// Set up with Super AI (`ai_init`, the rules' `0x5302D0` bit 2):
    /// [`Brain::super_ai`].
    pub super_ai: bool,
    /// The random flag (`machine+0xE08`, `ai_init`: the set-up's kind
    /// `0x535610` 1, 5 or 6, slope style and the challenges): its path
    /// preference adds a random 0–9 ([`path_score`]).
    pub random: bool,
    /// The grab in the air (`+0xE0C`) and whether it's tweaked (`+0xE28`) or
    /// an Uber (`+0xE24`); the time before the landing to let go (`+0xE2C`),
    /// the time left when it was chosen (`+0xE30`), the time left below
    /// which the next may be chosen (`+0xE34`); a sloppy jump (`+0xE14`:
    /// a grab at random, held), a fall's first air step (`+0xE18`), the
    /// hold flag (`+0xE20`); and how often each grab, tweak and Uber has been
    /// chosen (`+0xE7C`, `+0xEF4`, `+0xEB8`).
    grab: Option<usize>,
    tweak: bool,
    uber: bool,
    release: f32,
    chosen_at: f32,
    slack: f32,
    /// The steps in a row the air state has seen a landing more than 15 s
    /// off (`Rider+0x484`).
    far: u32,
    sloppy: bool,
    first: bool,
    hold: bool,
    /// The word `ai_grind` finds at its `sp+0x18` when `ai_jump_event`
    /// finds nothing (the hold flag's output it then leaves unwritten):
    /// what the rider before it in the tick's order left there in its
    /// state step, the riding state's lean argument (`state_ride_input`'s
    /// `$f21`, saved there by `rider_glances`' prologue), else 0 (set by
    /// [`crate::race`] before the controller runs).
    pub stack_word: f32,
    /// A rotation planned (`+0xE10`: the jump's event asked for a spin or a
    /// flip, or the fall chose one); without one the air leaves the D-pad's
    /// spin and flip as they are.
    plan: bool,
    used: [[u32; 15]; 3],
    /// The side event's counter (`+0xE40`): ticks of the first push left,
    /// −1 once on the second.
    side: i32,
    /// The desired speed (`+0xDF0`, cm/s): set by the speed and jump events
    /// found ahead (`ai_speed_event`, `ai_jump_event`), and left otherwise,
    /// so from the start it holds the gate's last stick ([`crate::race`]'s
    /// `ai_gate` keeps that here too); crouching, the AI boosts below it.
    pub(crate) desired: f32,
    /// Ticks tumbling or riding 10 m or more off its path (`+0xE74`,
    /// [`Brain::wants_reset`]).
    off_count: u32,
    /// Ticks with no rival facing more than 60° from its path's direction
    /// (`+0xE78`, [`Brain::wants_reset`]).
    facing_count: u32,
    /// The riding controller asked for `ResetPath` this tick
    /// (`ai_wants_reset`, first in `ai_ride`), which the riding state takes.
    pub reset_asked: bool,
}

/// The AI presets (`ai_set_skill`, `0x10C4F8`, the words `0x49AC9C`–
/// `0x49AD48`): by the difficulty `ai_init` reads (`newplayer_difficulty`,
/// 0–2; any other value takes 1's) and the grid slot 1–5, the skill and
/// the trick skill in hundredths (stored × 0.01).
const PRESETS: [[(f32, f32); 5]; 3] = [
    [(100.0, 83.893_08), (55.804_974, 64.643_68), (40.250_187, 60.004_498), (15.542_302, 52.004_955), (7.954_832, 35.020_264)],
    [(100.0, 86.915_4), (80.389_145, 79.599_84), (51.007_576, 68.901_24), (46.601_9, 56.843_075), (14.000_701, 42.441_044)],
    [(100.0, 100.0), (84.998_1, 82.682_49), (74.998_726, 70.822_38), (54.995_834, 59.944_065), (29.981_434, 46.998_77)],
];

/// The difficulty a race leaves the AI at without a career saying
/// otherwise (a new career's, `newplayer_difficulty` after a reset).
pub const DIFFICULTY: u32 = 1;

/// Slot `slot`'s skill and trick skill at `difficulty` (`ai_set_skill`).
fn preset(slot: u32, difficulty: u32) -> (f32, f32) {
    let row = if difficulty <= 2 { difficulty as usize } else { 1 };
    let (skill, tricks) = PRESETS[row][(slot as usize).clamp(1, 5) - 1];
    (skill, tricks * 0.01)
}

/// The rubber band (`ai_time_scale`, `0x10DEF0`): with `left` and `player_left`
/// the distances to the finish (`Rider+0x4D0`), for an AI with the band on
/// (`Rider+0xE4`, [`Brain::band`]) more than 500 m from the finish: in mode
/// 1 (every preset but the first) or 3, more than 500 m ahead of the
/// player its time runs at 0.909 × 500 m / the lead; in mode 2 (Super AI)
/// or 3, more than 500 m behind it, at 1.1 × (1 + the extra / 500 m);
/// otherwise 1. (The distances, `Rider+0xDC` and `+0xE0`, are −500 m and
/// 500 m: `riders_rows_tick` writes them every 6 ticks over `ai_init`'s.)
pub fn time_scale(mode: u32, left: f32, player_left: f32) -> f32 {
    if mode == 0 || left < 50_000.0 {
        return 1.0;
    }
    let lead = player_left - left;
    let (behind, ahead) = (-50_000.0, 50_000.0);
    if lead < behind && (2..=3).contains(&mode) {
        return ((lead - behind) / behind + 1.0) * 1.1;
    }
    if ahead < lead && (mode == 1 || mode == 3) { 0.909_090_9 / ((lead - ahead) / ahead + 1.0) } else { 1.0 }
}

impl Brain {
    /// Super AI (`ai_init`, `0x10C758`, with the rules' `0x5302D0` bit 2),
    /// over its slot's preset: skill 100, trick skill 1, special paths
    /// allowed (`+0xE04`), the rubber band in mode 2 (`Rider+0xE4`), and
    /// the lane class 2 for slots 1 and 2, else 1. (Its distances, ±100 cm
    /// at `Rider+0xDC`/`+0xE0`, are written over by the rows' upkeep; the
    /// event's raise of the trick skill is skipped, [`Brain::set_skill`].)
    pub fn super_ai(&mut self) {
        (self.skill, self.trick_skill, self.super_ai) = (100.0, 1.0, true);
    }

    /// Its skills as `ai_init` (`0x10C758`) sets them for a race: its slot's
    /// preset at `difficulty` (`ai_set_skill`, [`preset`]), then, unless
    /// with Super AI ([`Brain::super_ai`], which returns before it), the
    /// random flag by the set-up's kind `kind` ([`Brain::random`]), and the
    /// trick skill raised by the event (`newrace_event`, the set-up's index
    /// into the events table, [`ssx3_rider::stats::event_index`]): by a quarter
    /// for event 4, a tenth (`0x49AD54`) for 2 and 3, and at most 1.
    pub fn set_skill(&mut self, difficulty: u32, event: Option<usize>, kind: u8) {
        (self.skill, self.trick_skill) = preset(self.slot, difficulty);
        self.random = matches!(kind, 1 | 5 | 6);
        if self.super_ai {
            self.super_ai();
            return;
        }
        let raise = match event {
            Some(4) => 0.25,
            Some(2 | 3) => 0.1,
            _ => 0.0,
        };
        if raise != 0.0 {
            self.trick_skill += self.trick_skill * raise;
        }
        if self.trick_skill > 1.0 {
            self.trick_skill = 1.0;
        }
    }

    /// Its lane class (`machine+0xE00`): by its slot and the heat
    /// ([`lane_class`]), or Super AI's.
    fn lane_class(&self) -> u32 {
        match (self.super_ai, self.slot) {
            (true, 1 | 2) => 2,
            (true, _) => 1,
            (false, slot) => lane_class(slot, HEAT),
        }
    }

    /// Its rubber band's mode (`Rider+0xE4`, [`time_scale`]): 0 for slot
    /// 1, else 1; 2 with Super AI.
    pub fn band(&self) -> u32 {
        if self.super_ai {
            2
        } else {
            u32::from(self.slot > 1)
        }
    }

    /// An AI at `board`, on the best path for where it's heading
    /// ([`Brain::choose`]): a controller placed away from a start record
    /// (the port's autopilot, `ride-sim`'s, a replay seated mid-race).
    pub fn new(paths: &[AiPath], board: &Board, seed: u32) -> Self {
        Brain::at_start(paths, board, seed, None)
    }

    /// An AI starting at `board` on `path`, its start record's AI path
    /// (`rider_paths_start`, `0x112180`: `+0xAB8` the record's `+0x24`,
    /// projected flat from the rider's place with the cache cleared, the
    /// distance along `+0x4C4` and `+0x4C0`, the target 796 cm on; no
    /// choice). Without one (a course with no start records), the path is
    /// chosen as [`Brain::new`] chooses it.
    pub fn at_start(paths: &[AiPath], board: &Board, seed: u32, path: Option<usize>) -> Self {
        let mut b = Brain {
            path: 0,
            slot: seed,
            others: Vec::new(),
            revenge_path: None,
            placed: false,
            s: 0.0,
            s_prev: 0.0,
            cache: None,
            nearest: board.pos,
            lateral: 0.0,
            target: board.pos,
            aim_target: board.pos,
            aimed: None,
            jump: None,
            jump_points: (Vec3::ZERO, Vec3::ZERO),
            hold_to_end: false,
            prepared: (0.0, 0.0),
            frame: 0,
            tick: None,
            past_finish: false,
            strategy: Strategy::Cruise,
            rival: None,
            last_punch: None,
            block: (0.0, false),
            skill: preset(seed, DIFFICULTY).0,
            trick_skill: preset(seed, DIFFICULTY).1,
            super_ai: false,
            random: false,
            grab: None,
            tweak: false,
            uber: false,
            release: 0.0,
            chosen_at: 0.0,
            slack: 0.0,
            far: 0,
            sloppy: false,
            first: false,
            hold: false,
            stack_word: 0.0,
            plan: false,
            used: [[0; 15]; 3],
            side: 0,
            desired: 0.0,
            off_count: 0,
            facing_count: 0,
            reset_asked: false,
        };
        match path.filter(|&p| p < paths.len()) {
            Some(p) => {
                (b.path, b.placed, b.cache) = (p, true, None);
                b.project(paths, board.pos);
                b.s_prev = b.s;
            }
            None => b.choose(paths, board.pos, board.vel, None, None),
        }
        b
    }

    /// Back on the grid at `board` (`rider_restart`, `0x11D390`): the
    /// rider's path fields set from there as at the set-up
    /// (`rider_paths_start`, `0x112180`: the path, its cache, the distance
    /// along and to the finish, the nearest point and the target; the path
    /// the start record's, `path`: [`Brain::at_start`]), and the last punch's tick
    /// cleared (`Rider+0xF4`). The controller keeps the rest: `ai_reset`
    /// (`0x108E88`) runs only as the machine is made, so the desired speed,
    /// the skills, the air's grab, plan and flags, the prepared rotation,
    /// the side event's counter, the rival, the off-path count, the counts
    /// of each grab, the block and the strategy (`+0xDF0`–`+0xF38`) stay as
    /// the last race left them, and so does the far-landing count
    /// (`Rider+0x484`), which the restart doesn't clear.
    pub fn restarted(&self, paths: &[AiPath], board: &Board, path: Option<usize>) -> Brain {
        let fresh = Brain::at_start(paths, board, self.slot, path);
        Brain {
            path: fresh.path,
            placed: fresh.placed,
            s: fresh.s,
            s_prev: fresh.s_prev,
            cache: fresh.cache,
            nearest: fresh.nearest,
            lateral: fresh.lateral,
            target: fresh.target,
            aim_target: fresh.aim_target,
            aimed: None,
            frame: fresh.frame,
            tick: fresh.tick,
            past_finish: fresh.past_finish,
            last_punch: fresh.last_punch,
            ..self.clone()
        }
    }

    /// `rider_paths_start` with 0 (`0x112180`, from `race_paths_load`
    /// `0x12A340` as the race's path block loads again: an event change):
    /// the path fields set from where the rider is, as [`Brain::restarted`]
    /// sets them, without `rider_restart`'s own clearing of the last punch.
    pub fn paths_started(&self, paths: &[AiPath], board: &Board, path: Option<usize>) -> Brain {
        Brain { last_punch: self.last_punch, ..self.restarted(paths, board, path) }
    }

    /// Put back on the course on `path` at distance `s` (the reset's,
    /// `rider_path_update`: `race::reset_point`), its cache cleared. The
    /// rest of the controller is kept as it was: nothing in the game clears
    /// it at a reset (`ai_reset`, `0x108E88`, runs only as the machine is
    /// made).
    pub fn respawned(&mut self, paths: &[AiPath], board: &Board, (path, s): (usize, f32)) {
        if path < paths.len() {
            (self.path, self.placed, self.cache, self.aimed) = (path, true, None, None);
            self.project(paths, board.pos);
            (self.s, self.s_prev) = (s, s);
        }
    }

    /// The path's projection taken again at `pos`, as phase 8 would have
    /// left it there, without a choice: a replay's resync, which takes the
    /// game's place after the port's phase 8 ran at its own. The aim
    /// (`+0x4B0`) is projected on the path phase 8 projected on before it
    /// chose, from the cache it found: on a tick whose choice changed the
    /// path, the old path's, as [`Brain::path_update`] copies it; the new
    /// path is then projected afresh, as the choice does.
    pub fn taken_at(&mut self, paths: &[AiPath], pos: Vec3) {
        if self.path >= paths.len() {
            return;
        }
        match self.aimed {
            Some((path, cache)) if path != self.path && path < paths.len() => {
                let line = &paths[path].line;
                let (s, _, _) = line.project_flat(pos, &mut cache.clone());
                self.aim_target = line.at(ssx3_rider::fpu::fadd(s, AHEAD));
                self.cache = None;
                self.project(paths, pos);
                self.s_prev = self.s;
            }
            aimed => {
                if let Some((_, cache)) = aimed {
                    self.cache = cache;
                }
                self.project(paths, pos);
                self.aim_target = self.target;
            }
        }
    }

    /// Projects onto the path as the game does each tick (flat, from the
    /// cached step: [`crate::line::Line::project_flat`]): the distance
    /// along (`+0x4C4`), the nearest point (`+0x490`), the distance off it
    /// in x and y (`+0x4C8`), and the target 796 cm on (`+0x4A0`).
    fn project(&mut self, paths: &[AiPath], pos: Vec3) {
        let line = &paths[self.path].line;
        (self.s, self.nearest, self.lateral) = line.project_flat(pos, &mut self.cache);
        self.target = line.at(ssx3_rider::fpu::fadd(self.s, AHEAD));
    }

    /// `0x112A50`: from a probe 796 cm ahead along the velocity `vel`
    /// (from `pos`), the path among the six nearest whose point 796 cm on
    /// lies nearest the probe and which is nearest the rider, skipping paths
    /// within 2 m of their end (and `exclude`, the path being left). An AI
    /// rider scores them by its preference ([`path_score`], drawing from
    /// `rand` with the random flag; none given, nothing is drawn).
    fn choose(&mut self, paths: &[AiPath], pos: Vec3, vel: Vec3, exclude: Option<usize>, mut rand: Option<&mut crate::rand::Rand>) {
        let probe = pos + vel.normalize_or_zero() * AHEAD;
        let near: Vec<(usize, f32)> = paths_near(paths, probe, 6)
            .into_iter()
            .filter(|&i| Some(i) != exclude)
            .map(|i| (i, paths[i].line.project_flat(probe, &mut None).0))
            .filter(|&(i, s)| s <= paths[i].line.length() - 200.0)
            .collect();
        let best = if (1..=5).contains(&self.slot) {
            // An AI rider: the highest preference above −1 (the score of
            // a path more than 50 m off, which so never wins: with none
            // better the path stays), each path scored in turn.
            let mut best = (-1.0, None);
            for &(i, _) in &near {
                let pref = Preference { class: self.lane_class(), special: self.super_ai || (self.slot == 1 && HEAT == 3), speed: vel.length(), probe, others: self.others.iter().filter(|&&p| p == i).count(), revenge: self.revenge_path == Some(i) };
                let draw = if self.random { rand.as_deref_mut() } else { None };
                let score = path_score(&paths[i], &pref, draw);
                if score > best.0 {
                    best = (score, Some(i));
                }
            }
            best.1
        } else {
            near.iter()
                .map(|&(i, s)| {
                    let line = &paths[i].line;
                    (probe.distance_squared(line.at(s + AHEAD)) + pos.distance_squared(line.at(s)), i)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, i)| i)
        };
        // The current path's win is no change, by either score: no new
        // projection, the last tick's distance along kept. (Placed afresh,
        // the projection is needed whichever wins.)
        let same = best == Some(self.path) && exclude.is_none() && self.placed;
        if let Some(i) = best.filter(|_| !same) {
            self.placed = true;
            self.path = i;
            self.cache = None;
            self.project(paths, pos);
            self.s_prev = self.s;
        }
    }

    /// `rider_ai_path_update` (`0x1125C0`, phase 8, `rider_step_touch_and_tick`,
    /// for every rider, an actor too) on game tick `tick`, the rider at
    /// `pos` (`+0x110`) moving at `vel` (`+0x1E0`): the last distance along
    /// kept, projected again, the target copied for the steering, then,
    /// before the finish, a choice once a second while more than 5 m off
    /// the path, else near its end (another), else at a junction passed.
    /// The other AI riders' paths and the revenge target's (`riders_on_path`,
    /// `Rider+0xF0`/`+0xF8`) as they stand now: `others`, `revenge`.
    #[allow(clippy::too_many_arguments)]
    pub fn path_update(&mut self, paths: &[AiPath], pos: Vec3, vel: Vec3, tick: i64, others: Vec<usize>, revenge: Option<usize>, rand: Option<&mut crate::rand::Rand>) {
        if paths.is_empty() {
            return;
        }
        (self.others, self.revenge_path) = (others, revenge);
        self.s_prev = self.s;
        self.aimed = Some((self.path, self.cache));
        self.project(paths, pos);
        self.aim_target = self.target;
        let p = &paths[self.path];
        if self.past_finish {
        } else if self.lateral > 500.0 && tick.rem_euclid(60) == 0 {
            self.choose(paths, pos, vel, None, rand);
        } else if self.s > p.line.length() - 200.0 {
            self.choose(paths, pos, vel, Some(self.path), rand);
        } else if p.junction_in(self.s_prev, self.s) {
            self.choose(paths, pos, vel, None, rand);
        }
    }

    /// `0x100610`: the steering's target (`+0x4B0`) pulled a tenth of the
    /// way back to the path (the nearest point less the place).
    /// In the VU0's arithmetic (`vsub`, `vmulx` by 0.1, `vadd`).
    fn aim(&self, board: &Board) -> Vec3 {
        use ssx3_rider::fpu::{add3, scale3, sub3};
        add3(self.aim_target, scale3(sub3(self.nearest, board.pos), 0.1))
    }

    /// `ai_steer` (`0x100348`): the stick toward `point`, from the angle to
    /// it about the frame's up (`+0x1C0`; Z when that points down or
    /// level) from the velocity (the rider interface's `+0x14`, `+0x1E0`):
    /// the way to the point with its height dropped, then square to the
    /// up, against the velocity and velocity × up; 6.29 per radian,
    /// nothing under 0.02, at most 0.98.
    ///
    /// Op by op (`0x100348`–`0x100608`): the side vel × up (`vopmula`,
    /// `vopmsub`); the way to the point less its height, scaled by `vrsqrt`
    /// of its dot (`vmulq`), its part along the up taken off (`vmulx`,
    /// `vsub`) and scaled again; the angle `math_atan` of
    /// (way · side) ÷ (way · vel) (`div.s`), ± π behind, ±π/2 square; ×
    /// 6.2897024 (`mul.s`), none under 0.02, at most 0.98, its sign the
    /// angle's.
    fn steer(board: &Board, point: Vec3) -> f32 {
        use ssx3_rider::fpu::{atan2, cross3, dot3, mul, scale3, sub3, vrsqrt};
        let up = if board.up.z > 0.0 { board.up } else { Vec3::Z };
        let side = cross3(board.vel, up);
        let mut way = sub3(point, board.pos);
        way.z = 0.0;
        let way = scale3(way, vrsqrt(dot3(way, way)));
        let way = sub3(way, scale3(up, dot3(way, up)));
        let way = scale3(way, vrsqrt(dot3(way, way)));
        let angle = atan2(dot3(way, side), dot3(way, board.vel));
        let k = mul(angle.abs(), 6.289_702_4);
        if k < 0.02 {
            0.0
        } else {
            let k = if 0.98 < k { 0.98 } else { k };
            if angle < 0.0 { -k } else { k }
        }
    }

    /// The fields a trace records of the game's AI controller, as this
    /// brain has them (`+0xDF0`; `+0xE0C`… grab, plan, sloppy, first, hold,
    /// Uber, tweak; `+0xE2C`… lead, chosen at, slack; `+0xE38`, `+0xE3C`),
    /// by name, for comparing.
    pub fn recorded(&self) -> [(&'static str, f32); 13] {
        let b = |v: bool| f32::from(u8::from(v));
        [
            ("desired", self.desired),
            ("grab", self.grab.map_or(-1.0, |g| g as f32)),
            ("plan", b(self.plan)),
            ("sloppy", b(self.sloppy)),
            ("first", b(self.first)),
            ("hold", b(self.hold)),
            ("uber", b(self.uber)),
            ("tweak", b(self.tweak)),
            ("lead", self.release),
            ("chosen_at", self.chosen_at),
            ("slack", self.slack),
            ("spin", self.prepared.0),
            ("flip", self.prepared.1),
        ]
    }

    /// The game's fields as a trace recorded them ([`Brain::recorded`]'s
    /// order), to start from: AI controllers keep them from race to race.
    pub fn take_recorded(&mut self, g: &[f32; 13]) {
        let b = |v: f32| v != 0.0;
        self.desired = g[0];
        self.grab = (g[1] >= 0.0).then_some(g[1] as usize);
        (self.plan, self.sloppy, self.first, self.hold, self.uber, self.tweak) = (b(g[2]), b(g[3]), b(g[4]), b(g[5]), b(g[6]), b(g[7]));
        (self.release, self.chosen_at, self.slack) = (g[8], g[9], g[10]);
        self.prepared = (g[11], g[12]);
    }

    /// The AI in the air (`0x10B250`): it holds the jump's prepared spin and
    /// flip on the D-pad all the way, letting go of each once another step
    /// wouldn't finish before the landing, `left` seconds away (`0x10B0E8`):
    /// it holds on while the step under way can finish (0.1 s to spare) and
    /// either one more can too or this one still needs 0.4 s. Letting go of
    /// the flip lets go of the spin as well; with the hold flag, both go
    /// under 1 s.
    pub fn air(&mut self, rotation: &Rotation, left: f32) -> (f32, f32) {
        if self.hold && left < 1.0 {
            self.prepared = (0.0, 0.0);
            return self.prepared;
        }
        if !self.plan {
            return self.prepared;
        }
        let [spin, flip] = rotation.times();
        let keep = |(now, next): (f32, f32)| now <= left + 0.1 && (next <= left + 0.1 || now >= 0.4);
        if self.prepared.0 != 0.0 && !keep(spin) {
            self.prepared.0 = 0.0;
        }
        if self.prepared.1 != 0.0 && !keep(flip) {
            self.prepared = (0.0, 0.0);
        }
        self.prepared
    }

    /// The rotation planned (`+0xE38`, `+0xE3C`).
    pub fn planned(&self) -> (f32, f32) {
        self.prepared
    }

    /// The fall's steer (`ai_fall`, `0x10B6D8`): toward the target pulled a
    /// tenth of the way back to the path (`0x100610`), `ai_steer` negated
    /// into `CruiseTurn` ((int)(−steer × 31)): [`Brain::steer`] negated, as
    /// det-d's rider 2 shows (463–465, its fall leaning on into the turn).
    pub fn fall_steer(&self, board: &Board) -> f32 {
        -Self::steer(board, self.aim(board))
    }

    /// Off a lip without a jump event (`ai_fall`, `0x10B590`, state 4): no
    /// plan; a spin (either way) with more than 1 s of air, a flip with more
    /// than 3 s.
    pub fn fall(&mut self, left: f32, rand: &mut crate::rand::Rand) {
        (self.grab, self.sloppy, self.first, self.hold) = (None, false, true, false);
        let spin = if left > 1.0 { if rand.draw() & 1 == 1 { -1.0 } else { 1.0 } } else { 0.0 };
        let flip = if left > 3.0 { if rand.draw() & 1 == 1 { -1.0 } else { 1.0 } } else { 0.0 };
        self.prepared = (spin, flip);
        self.plan = spin != 0.0 || flip != 0.0;
    }

    /// The AI's tricks in the air (`ai_air`, `0x10B250`): the rotation
    /// ([`Brain::air`]) and the grab. A careful rider (a jump planned with
    /// the trick skill) chooses a grab once the landing is nearer than its
    /// slack (`ai_choose_grab`) and lets go early enough for the anim to be
    /// safe at the landing, or after 2 s; a sloppy one grabs at random,
    /// tweaked half the time, and holds on.
    pub fn air_tricks(&mut self, tricks: &Tricks, board: &Board, found: Option<f32>, rand: &mut crate::rand::Rand) -> (TrickInput, bool) {
        // The time to the landing (100 with none found yet); found more than
        // 15 s off for over 30 steps, `ResetPath` and nothing else.
        let left = found.unwrap_or(100.0);
        self.far = if found.is_some_and(|t| t > 15.0) { self.far + 1 } else { 0 };
        if self.far > 30 {
            self.far = 0;
            return (TrickInput::default(), true);
        }
        // A sloppy rider holds its rotation all the way.
        let (spin, flip) = if self.sloppy { self.prepared } else { self.air(&tricks.rotation, left) };
        if !self.sloppy {
            if self.slack <= 0.0 {
                self.slack = 15.0;
            }
            if self.first {
                (self.slack, self.first) = (left, false);
            } else {
                let mut chose = false;
                if self.grab.is_none() && left > 0.5 && left < self.slack && !tricks.anim.is_some_and(|a| a.kind == GrabKind::Uber) {
                    self.grab = self.choose_grab(left, tricks, board, rand);
                    chose = true;
                }
                if !chose {
                    if self.hold && left < 1.0 {
                        (self.tweak, self.grab) = (false, None);
                    } else if left <= self.release + 0.3 || (self.chosen_at - left > 2.0 && !self.uber) {
                        (self.tweak, self.grab, self.uber) = (false, None, false);
                    }
                }
            }
        } else if self.prepared.1 == 0.0 && self.grab.is_none() {
            self.grab = Some((rand.draw() % 15) as usize);
            if rand.draw() & 1 == 1 {
                self.tweak = true;
            }
        }
        // With the hold flag the stick's `AirAdjRotLR` is held at −1.
        let adjust = [if self.hold { -1.0 } else { 0.0 }, 0.0];
        (TrickInput { spin, flip, adjust, grabs: self.grab.map_or(0, grab_buttons), tweak: self.uber || self.tweak, ..TrickInput::default() }, false)
    }

    /// `ai_choose_grab` (`0x10CAD8`), with `left` seconds of air (more than
    /// 0.75): an Uber with the trick level's timer running (as often as the
    /// trick skill says), else a tweak (trick skill × 70 + 30 in 100), else a
    /// plain grab (× 40 + 60): the least chosen tweak or Uber whose anim is
    /// safe again in time, or a grab at random if its start is.
    fn choose_grab(&mut self, left: f32, tricks: &Tricks, board: &Board, rand: &mut crate::rand::Rand) -> Option<usize> {
        if (self.hold && left < 1.0) || left <= 0.75 || left == 100.0 {
            return None;
        }
        let (character, level, timer, rate) = (board.character, tricks.level, tricks.level_timer > 0.0, ssx3_rider::trick::grab_rate(&board.stats));
        // Ubers allowed (`Rider+0xB2C` bit 0; No Uber Tricks leaves an AI
        // rider's alone, `ai_apply_cheats`).
        let ubers = tricks.rules.uber & 1 != 0;
        let roll = |rand: &mut crate::rand::Rand, chance: f32| percent(rand) < chance;
        let pick = |b: &mut Self, kind: GrabKind, slot: usize, from: usize| -> Option<usize> {
            b.chosen_at = left;
            let mut best: Option<(usize, u32)> = None;
            for i in from..15 {
                if kind == GrabKind::Tweak && timer && ubers && grab_markers(i, GrabKind::Uber, character, level, rate).is_some() {
                    continue;
                }
                let (Some((m1, m2)), Some((s1, _))) = (grab_markers(i, kind, character, level, rate), grab_markers(i, GrabKind::Start, character, level, rate)) else { continue };
                if m2 + s1 < left && best.is_none_or(|(_, n)| b.used[slot][i] < n) {
                    best = Some((i, b.used[slot][i]));
                    (b.release, b.slack) = (m2 - m1, left - (m2 + s1));
                }
            }
            let (i, _) = best?;
            b.used[slot][i] += 1;
            Some(i)
        };
        // The Uber's roll (`ai_may_uber`: Ubers allowed, as in a race, and
        // the event not type 14) comes whatever the timer, which only its
        // pick (`ai_pick_uber`) asks for.
        if ubers
            && roll(rand, self.trick_skill * 100.0)
            && timer
            && let Some(i) = pick(self, GrabKind::Uber, 2, 0)
        {
            (self.uber, self.tweak) = (true, false);
            return Some(i);
        }
        if roll(rand, self.trick_skill * 70.0 + 30.0)
            && let Some(i) = pick(self, GrabKind::Tweak, 1, 1)
        {
            (self.uber, self.tweak) = (false, true);
            return Some(i);
        }
        if roll(rand, self.trick_skill * 40.0 + 60.0) {
            self.chosen_at = left;
            let i = (rand.draw() % 15) as usize;
            let (m1, m2) = grab_markers(i, GrabKind::Start, character, level, rate)?;
            if m2 <= left {
                (self.uber, self.tweak, self.release, self.slack) = (false, false, m2 - m1, left - m2);
                self.used[0][i] += 1;
                return Some(i);
            }
        }
        None
    }

    /// `ai_rival` (`0x10BD10`), from its rows: the rival kept within
    /// 1,050 cm while within 600 cm of its path; with none, within 540 cm of
    /// its path, every 12th game tick, the rider within 700 cm with the least
    /// distance × (1 − cos bearing), or for the one who last hit it
    /// distance × (|cos| + 1).
    fn find_rival(&mut self, board: &Board, around: &Around) {
        let Some(rows) = around.rows else { return };
        if let Some((i, _)) = self.rival
            && (rows[i].distance > 1050.0 || self.lateral > 600.0)
        {
            self.rival = None;
        }
        if self.rival.is_some() || self.lateral >= 540.0 || self.now().rem_euclid(12) != 0 {
            return;
        }
        let heading = bearing(board.frame_forward());
        let mut best = 1e10;
        for (i, row) in rows.iter().enumerate() {
            if !row.used || i == around.me || row.distance > 700.0 {
                continue;
            }
            let revenge = around.hit_by == Some(i);
            let c = wrap(row.bearing - heading).cos();
            let score = row.distance * if revenge { c.abs() + 1.0 } else { 1.0 - c };
            if score <= best {
                best = score;
                self.rival = Some((i, revenge));
            }
        }
    }

    /// `ai_attack` (`0x10DBF0`, every 6th game tick, from its rows): a
    /// rider within 200 cm between 30° and 150° to either side against whom
    /// its aggression is 3 or more (`ai_aggression(me, j)`), and 2 s since
    /// its last punch: a punch its way (L1 left, R1 right). `ai_block` (`0x10DA10`): the player punching
    /// within 200 cm, a block for 2 s a quarter of the time.
    fn fight(&mut self, board: &Board, around: &Around, tricks: &mut TrickInput, rand: &mut crate::rand::Rand) {
        let Some(rows) = around.rows else { return };
        let heading = bearing(board.frame_forward());
        let now = self.now();
        let near = || rows.iter().enumerate().filter(|&(i, row)| row.used && i != around.me && row.distance < 200.0);
        if now.rem_euclid(6) == 0 && self.last_punch.is_none_or(|f| now - f > 120) {
            for (i, row) in near() {
                let d = wrap(heading - row.bearing);
                if d.abs() > std::f32::consts::FRAC_PI_6 && d.abs() < 2.617_994 && around.aggression.get(i).is_some_and(|&a| a >= 3) {
                    tricks.grabs |= if d > 0.0 { R1 } else { L1 };
                    self.last_punch = Some(now);
                    return;
                }
            }
        }
        let punching = |i: usize| around.riders.get(i).copied().flatten().is_some_and(|r| r.player && r.punching);
        if self.block.0 > 0.0 {
            self.block.0 -= 1.0 / 60.0;
        } else if now.rem_euclid(6) == 0 && near().any(|(i, _)| punching(i)) {
            self.block = (2.0, percent(rand) < 25.0);
        } else {
            return;
        }
        if self.block.1 {
            tricks.grabs |= L1 | R1;
        }
    }

    /// The game tick its checks read: the race's, else its own count.
    fn now(&self) -> i64 {
        self.tick.unwrap_or(i64::from(self.frame))
    }

    /// The path update as the last tick's phase 8 left it, then the
    /// controls: a rider alone (the autopilot's, the tools').
    pub fn input(&mut self, paths: &[AiPath], board: &Board, rand: &mut crate::rand::Rand) -> (Input, TrickInput) {
        let around = Around { grind: grind_state(board, board.anim.rail_spin), ..Around::alone() };
        self.path_update(paths, board.pos, board.vel, self.now(), Vec::new(), None, Some(&mut *rand));
        self.input_around(paths, board, &around, rand)
    }

    /// The controls (`ai_make_input`), from the path as the last tick's
    /// phase 8 left it ([`Brain::path_update`]).
    pub fn input_around(&mut self, paths: &[AiPath], board: &Board, around: &Around, rand: &mut crate::rand::Rand) -> (Input, TrickInput) {
        self.frame = self.frame.wrapping_add(1);
        self.reset_asked = false;
        // Outside the air state the grab's slack is cleared, so each air
        // starts from 15 s (`ai_make_input`, `0x10A768`); wobbling (state 3)
        // in the air too.
        let in_air = !board.grounded && !board.fall.falling && !board.states.crouch_air && board.crash.is_none() && board.rail.is_none() && around.grind.is_none() && board.stall.is_none() && board.reset.is_none() && board.anim.wobble.is_none();
        if !in_air {
            self.slack = 0.0;
        }
        let mut input = Input::default();
        let mut tricks = TrickInput::default();
        if paths.is_empty() {
            return (input, tricks);
        }
        if let Some((stance, spinning)) = around.grind {
            return self.grind(paths, board, stance, spinning, rand);
        }
        if !board.grounded {
            // In the air, the tricks come from [`Brain::air`].
            return (input, tricks);
        }
        // The controller by the rider's state (`ai_make_input`): the crash's
        // (8, `0x10B750`) gives only `ResetPath` ([`Brain::wants_reset`],
        // which the race asks); the wobble (3), a reset (9), the finish (10)
        // and a stall (0xB) have none, the pad words left clear. (The
        // planned spin and flip, `+0xE38` and `+0xE3C`, stay as the last
        // plan or let-go left them.)
        if board.crash.is_some() || board.anim.wobble.is_some() || board.reset.is_some() || board.finish.is_some() || board.stall.is_some() {
            return (input, tricks);
        }
        let speed = board.speed();
        // `0x100610`: the target, pulled a tenth of the way back to the path.
        let aim = self.aim(board);
        if board.press != 0 {
            // A board press (state 1, `ai_press`, `0x10AD78`): it steers to
            // the target and, while a side event lies 50 cm ahead, holds the
            // press stick fully one way (back for a positive event, else
            // forward) and `RailBalance` at twice the side axis's z (within
            // ±1, beyond 0.1); with none it lets go of both. (The balance
            // is read only on a rail.)
            input.steer = Self::steer(board, aim);
            let path = &paths[self.path];
            if board.rail.is_some() {
                input.charge_turn = Some(0.0);
            }
            if let Some(e) = path.events_in(self.s_prev, self.s + 50.0).find(|e| e.kind == SIDE) {
                tricks.press[1] = if (e.value as i32) > 0 { -1.0 } else { 1.0 };
                if board.rail.is_some() {
                    input.charge_turn = Some(board.ai_balance());
                }
            }
            return (input, tricks);
        }
        if board.charge > 0.0 || board.states.crouch_air {
            // Crouching (`ai_crouch`, `0x10AA70`): the boost held below the
            // desired speed by the margin; with the hold-to-end flag the jump
            // held (nothing else) while short of the event's end by 50 cm;
            // otherwise held while a jump event overlaps the last step's
            // along to 50 cm ahead of this one, steering toward its end, and
            // the planned spin and flip on the D-pad, held or let go. Let go
            // to jump.
            let path = &paths[self.path];
            if board.speed() < self.desired - MARGIN {
                input.boost = true;
            }
            let hold = match self.hold_to_end {
                true => {
                    let (a, b) = self.jump_points;
                    board.pos.distance(a) < a.distance(b) - 50.0
                }
                false => {
                    let e = path.events_in(self.s_prev, self.s + 50.0).find(|e| e.kind == JUMP);
                    if let Some(e) = e {
                        input.steer = Self::steer(board, path.line.at(e.end) - (self.nearest - board.pos) * 0.5);
                    }
                    (tricks.spin, tricks.flip) = self.prepared;
                    e.is_some()
                }
            };
            if hold {
                input.jump = true;
            }
            // On a rail the crouch state aims the balance at the pad's word
            // 1 bits 6–11 (`state_crouch_input`, within ±0.5), which
            // `ai_crouch` leaves clear: its steer is word 1 bits 0–5, the
            // lean the state aims only off a rail.
            if board.rail.is_some() {
                input.charge_turn = Some(0.0);
            }
            // `ai_crouch` only releases the button. The jump strategy
            // (`+0xF38`, `0x1009E0`) survives the air and landing until
            // its next riding tick finds no jump event.
            return (input, tricks);
        }
        input.steer = Self::steer(board, aim);
        // The riding controller (`ai_ride`): its own reset first
        // (`ai_wants_reset`, its "no rival" the last tick's), the punches
        // and blocks, then the strategy.
        if board.riding(&Input::default()) {
            self.reset_asked = self.wants_reset(board);
        }
        if board.crash.is_none() && board.rail.is_none() {
            self.fight(board, around, &mut tricks, rand);
        }
        let path = &paths[self.path];
        // The jump ahead (`0x10B980`): within 3 m, its approach speed and trick.
        let jump_ahead = self.jump_event(path);
        // The chase and the revenge steer by the rival as the last tick
        // left it, then look for the jump and the rival (`0x101250`,
        // `0x101288`; `0x100E94`, `0x100ECC`), as the cruise does after
        // its controls (`0x100900`, `0x100938`); the jump strategy looks
        // for no rival.
        let rival_arm = self.jump.is_none() && self.strategy != Strategy::Cruise && self.rival.is_some();
        if !(rival_arm || self.jump.is_some() && jump_ahead.is_some()) {
            self.find_rival(board, around);
        }
        match (self.jump, jump_ahead) {
            (_, jump) if rival_arm => {
                self.rival_strategy(paths, board, around, &mut input, rand);
                if let Some(e) = jump {
                    // A jump event: the jump strategy, the rival let go.
                    self.desired = (e.value >> 4) as f32 * KMH;
                    self.jump = Some(Jump { event: e });
                    (self.rival, self.strategy) = (None, Strategy::Cruise);
                } else {
                    self.find_rival(board, around);
                    // No rival: the cruise; a revenge: the fourth; a plain
                    // rival other than the player: the chase.
                    self.strategy = match self.rival {
                        None => Strategy::Cruise,
                        Some((_, true)) => Strategy::Revenge,
                        Some((i, false)) if !around.riders.get(i).copied().flatten().is_some_and(|r| r.player) => Strategy::Chase,
                        Some(_) => self.strategy,
                    };
                }
            }
            (Some(mut j), Some(e)) => {
                // Strategy "jump" (`0x1009E0`).
                j.event = e;
                self.desired = (e.value >> 4) as f32 * KMH;
                let desired = self.desired;
                if e.start <= self.s && self.lateral < 10_000.0 && input.steer.abs() < 1.0 {
                    // Each such tick (the riding state hands over to the
                    // crouch on the press, so once unless it can't).
                    self.plan_jump(e, rand);
                    input.jump = true;
                } else if speed < desired - MARGIN {
                    Self::hurry(&mut input, speed);
                } else if speed > desired + MARGIN {
                    input.brake = 1.0;
                }
                self.jump = Some(j);
            }
            (_, jump) => {
                // Strategy "cruise" (`0x100680`): obey a speed event ahead,
                // otherwise ride tucked.
                self.jump = None;
                // A rival found: a revenge, or a chase unless it's the player.
                self.strategy = match self.rival {
                    Some((_, true)) => Strategy::Revenge,
                    Some((i, false)) if !around.riders.get(i).copied().flatten().is_some_and(|r| r.player) => Strategy::Chase,
                    _ => Strategy::Cruise,
                };
                if let Some(e) = path.events_in(self.s_prev, self.s + 600.0).find(|e| e.kind == SPEED) {
                    self.desired = e.value as f32 * KMH;
                    let (desired, started) = (self.desired, e.start <= self.s);
                    if speed > desired + MARGIN {
                        if started {
                            input.brake = 1.0;
                        }
                    } else if speed < desired - MARGIN {
                        if started { Self::hurry(&mut input, speed) } else { self.tuck(&mut input, speed) }
                    }
                } else if let Some(e) = path.events_in(self.s_prev, self.s + 50.0).find(|e| e.kind == SIDE) {
                    // A side event 50 cm ahead (`ai_side_event`): the press
                    // stick (`BoardPress`) one way for 60 ticks, then the
                    // other, its sign by the event's; no tuck meanwhile.
                    let way = if (e.value as i32) > 0 { -1.0 } else { 1.0 };
                    tricks.press[1] = match self.side {
                        0 => {
                            self.side = 60;
                            -way
                        }
                        n if n < 1 => way,
                        n => {
                            self.side = if n - 1 < 1 { -1 } else { n - 1 };
                            -way
                        }
                    };
                } else {
                    self.side = 0;
                    // A full meter with the trick level running: boost
                    // (skill above 50).
                    if around.meter >= 0.9 && around.level_timer && self.skill > 50.0 {
                        input.boost = true;
                    }
                    self.tuck(&mut input, speed);
                }
                if let Some(e) = jump {
                    // A jump event: the jump strategy, the rival let go;
                    // its speed the desired one.
                    self.desired = (e.value >> 4) as f32 * KMH;
                    self.jump = Some(Jump { event: e });
                    (self.rival, self.strategy) = (None, Strategy::Cruise);
                }
            }
        }
        (input, tricks)
    }

    /// Chasing (`ai_strategy_chase`, `0x100F88`) or taking revenge
    /// (`ai_strategy_revenge`, `0x100B90`) on the rival.
    fn rival_strategy(&mut self, paths: &[AiPath], board: &Board, around: &Around, input: &mut Input, rand: &mut crate::rand::Rand) {
        let Some((i, revenge)) = self.rival else { return };
        let Some(r) = around.riders.get(i).copied().flatten() else { return };
        // The speeds by the VU0 (`vsqrt` of the velocities' dot).
        let (speed, theirs) = (ssx3_rider::fpu::vlen(board.vel), ssx3_rider::fpu::vlen(r.vel));
        // The rival's row (`Rider+0x00`, 0x24 bytes a rider): its bearing
        // (`+0x0C`) against the path's direction (`+0x4CC`), wrapped by
        // `mul.s`/`cvt.w.s`/`sub.s` (`0x100FD8`–`0x101074`), and its
        // distance (`+0x08`), as `riders_rows_tick` left them (every sixth
        // tick); without rows, from the riders' places now.
        let (off, dist) = match around.rows {
            Some(rows) => (wrap_ee(ssx3_rider::fpu::fsub(rows[i].bearing, self.path_angle())), rows[i].distance),
            None => (wrap(bearing(r.pos - board.pos) - bearing(self.target - self.nearest)), r.pos.distance(board.pos)),
        };
        let aim = self.aim(board);
        // The quarter turn a float over π/2 (`gp−0x7FA0`, `gp−0x7FB4`).
        const QUARTER: f32 = 1.570_796_5;
        if !revenge {
            if off.abs() > QUARTER {
                input.steer = Self::steer(board, aim);
                if speed < theirs { Self::hurry(input, speed) } else { self.tuck(input, speed) }
            } else {
                let window = if dist == 0.0 { std::f32::consts::FRAC_PI_2 } else { ssx3_rider::fpu::atan(ssx3_rider::fpu::fdiv(150.0, dist)) };
                if off.abs() <= window && theirs < speed {
                    // Overtaking an AI rider: another path if they share it.
                    if !r.player {
                        if r.path == Some(self.path) {
                            // `ai_choose_path` from the controller: the
                            // others' paths as they stand now.
                            self.others = around.riders.iter().enumerate().filter(|&(i, r)| i != around.me && r.is_some_and(|r| !r.player)).filter_map(|(_, r)| r.and_then(|r| r.path)).collect();
                            self.revenge_path = around.hit_by.and_then(|i| around.riders.get(i).copied().flatten()).and_then(|r| r.path);
                            self.choose(paths, board.pos, board.vel, None, Some(rand));
                        }
                        input.steer = Self::steer(board, self.aim(board));
                        self.tuck(input, speed);
                    } else {
                        input.steer = 0.0;
                    }
                } else {
                    input.steer = Self::steer(board, aim);
                    self.tuck(input, speed);
                }
            }
        } else {
            if off.abs() > QUARTER {
                input.steer = Self::steer(board, aim);
                if dist > 200.0 && theirs < speed {
                    input.brake = 1.0;
                }
            } else {
                // 300 cm ahead of the rival along its travel.
                let ahead = r.pos + r.vel.normalize_or_zero() * 300.0;
                if off.abs() < 0.872_664_7 {
                    if off.abs() >= 0.261_799_42 { self.tuck(input, speed) } else { Self::hurry(input, speed) }
                } else if speed < theirs {
                    self.tuck(input, speed);
                } else if theirs < speed {
                    input.brake = 1.0;
                }
                input.steer = Self::steer(board, ahead);
            }
        }
    }

    /// The heading along its path (`Rider+0x4CC`, the push toward the
    /// path heads along it): level, from the nearest point to the target
    /// 796 cm on (`rider_ai_path_update`; +X when they coincide).
    pub fn path_dir(&self) -> Vec3 {
        (self.target - self.nearest).truncate().try_normalize().map_or(Vec3::X, |d| d.extend(0.0))
    }

    /// The direction from the nearest point to the target as the game keeps
    /// it (`+0x4CC`, `rider_ai_path_update` `0x11273C`): the angle of the
    /// step between them, in the EE's arithmetic.
    pub fn path_angle(&self) -> f32 {
        use ssx3_rider::fpu::{atan2, fsub};
        atan2(fsub(self.target.y, self.nearest.y), fsub(self.target.x, self.nearest.x))
    }

    /// Within 50 cm of its path (`+0x4C8`) and of the nearest point's height
    /// (`+0x498`): its body collision on the ground is skipped
    /// (`ground_body_collide`).
    pub fn near_path(&self, board: &Board) -> bool {
        self.lateral < 50.0 && (self.nearest.z - board.pos.z).abs() < 50.0
    }

    /// `ai_wants_reset` (`0x10D1A0`, from the riding and crash states'
    /// controls). First a counter (`+0xE78`) of the ticks facing more than
    /// 60° (1.0471977, `gp−0x7D00`) from its path's direction (`+0x4CC`
    /// less the bearing of the frame's forward `+0x1B0`, wrapped as the
    /// strategies wrap, `0x10D25C`–`0x10D2D4`), cleared with a rival
    /// (`+0xE70` ≥ 0); past 60 ticks it asks. Then by the physics mode a
    /// second counter (`+0xE74`) counts the ticks tumbling (mode 2, the
    /// facing's ask dropped), clears in the air (1, dropping it too; a
    /// flight past 30 s on the predictor's clock presses `ResetPath` at
    /// once), and otherwise counts while 10 m or more from its path
    /// (`+0x4C8`), clearing nearer and dropping the facing's ask: so the
    /// facing resets a rider only while 10 m or more off its path (the
    /// `bc1fl` at `0x10D350` jumps past `0x10D35C`'s `move s2, zero`).
    /// Past 222 ticks, or with the facing's ask: in the crash state (8) it
    /// asks whatever the rival, elsewhere only with no rival. (On a rail,
    /// mode 4, any facing count asks at once; neither state reaches it.)
    pub fn wants_reset(&mut self, board: &Board) -> bool {
        use crate::camera::Mode;
        use ssx3_rider::fpu::fsub;
        // The facing count (`+0xE78`), by the last tick's rival.
        let off = wrap_ee(fsub(self.path_angle(), bearing(board.frame_axes().1)));
        self.facing_count = if self.rival.is_none() && off.abs() > 1.047_197_7 { self.facing_count + 1 } else { 0 };
        let mut facing = self.facing_count > 60;
        match board.physics_mode() {
            Mode::Tumble => {
                self.off_count += 1;
                facing = false;
            }
            Mode::Air => {
                self.off_count = 0;
                if board.landing.predictor.now > 30.0 {
                    return true;
                }
                facing = false;
            }
            _ if self.lateral >= 1000.0 => self.off_count += 1,
            _ => {
                self.off_count = 0;
                facing = false;
            }
        }
        // In the crash state (8) at once, elsewhere only with no rival
        // (`+0xE70` < 0).
        (facing || self.off_count > 222) && (board.crash.is_some() || self.rival.is_none())
    }

    /// `0x10C0A8`: tuck, fully below 30 km/h, else at 0.97 (none with skill
    /// under 20).
    fn tuck(&self, input: &mut Input, speed: f32) {
        if self.skill >= 20.0 {
            input.tuck = if speed < 833.33344 { 1.0 } else { 0.97 };
        }
    }

    /// `0x10C140`: tuck and boost.
    fn hurry(input: &mut Input, speed: f32) {
        input.tuck = if speed < 833.33344 { 1.0 } else { 0.97 };
        input.boost = true;
    }

    /// `ai_jump_event` (`0x10B980`): the first jump event overlapping the
    /// last tick's distance along to 300 cm past this one's; found, its
    /// start and end points are kept (`+0xE50`, `+0xE60`).
    fn jump_event(&mut self, path: &AiPath) -> Option<Event> {
        let e = path.events_in(self.s_prev, self.s + 300.0).find(|e| e.kind == JUMP).copied()?;
        self.jump_points = (path.line.at(e.start), path.line.at(e.end));
        Some(e)
    }

    /// `ai_plan_jump` (`0x10BFA8`), the tick the jump is pressed: the sloppy
    /// roll (`ai_sloppy`: a roll at or above the trick skill), then with any
    /// trick both signs, a draw each (an odd one turns its way round), set
    /// or not; with none the spin and flip stay as they were. No grab, not
    /// a fall's first air step; the hold flag (`+0xE20`) is the event's bit
    /// 2, the hold to its end (`+0xE1C`) bit 3.
    fn plan_jump(&mut self, e: Event, rand: &mut crate::rand::Rand) {
        self.sloppy = self.trick_skill * 100.0 <= percent(rand);
        let (spin, flip) = (e.value >> 1 & 1 == 1, e.value & 1 == 1);
        let (mut s, mut f) = (f32::from(u8::from(spin)), f32::from(u8::from(flip)));
        if spin || flip {
            if rand.draw() & 1 == 1 {
                s = -s;
            }
            if rand.draw() & 1 == 1 {
                f = -f;
            }
            self.prepared = (s, f);
        }
        (self.grab, self.first) = (None, false);
        (self.plan, self.hold) = (spin || flip, e.value >> 2 & 1 == 1);
        self.hold_to_end = e.value >> 3 & 1 == 1;
    }

    /// The AI in the grind state (`ai_grind`, `0x10AED8`, state 7, on the
    /// rail or let go by it until the state's next step): its own controller,
    /// not the riding one (no strategy, rival, punches nor reset). The jump
    /// event ahead (its desired speed and points; the hold flag `+0xE20`
    /// its bit 2 when found): started, both jump bits and the plan.
    /// Otherwise `RailBalance` at twice the side axis's z (within ±1, beyond
    /// 0.1); in a stance other than 3 or 4 and with no rail spin playing,
    /// `RailSpin` the way opposite its planned spin (−1 for one at or above
    /// 0); and a started speed event with the speed below the desired one
    /// less the margin boosts. No trick button (its bits all ones).
    fn grind(&mut self, paths: &[AiPath], board: &Board, stance: u8, spinning: bool, rand: &mut crate::rand::Rand) -> (Input, TrickInput) {
        let (mut input, mut tricks) = (Input::default(), TrickInput::default());
        let path = &paths[self.path];
        let jump = self.jump_event(path);
        // The hold flag is written whether or not an event was found; not
        // found, from the stack word `ai_jump_event` left unwritten.
        match jump {
            Some(e) => {
                self.hold = e.value >> 2 & 1 == 1;
                self.desired = (e.value >> 4) as f32 * KMH;
            }
            None => self.hold = self.stack_word != 0.0,
        }
        if let Some(e) = jump.filter(|e| e.start <= self.s) {
            input.jump = true;
            self.plan_jump(e, rand);
            return (input, tricks);
        }
        input.steer = board.ai_balance();
        if !(3..=4).contains(&stance) && !spinning {
            tricks.spin = if self.prepared.0 >= 0.0 { -1.0 } else { 1.0 };
        }
        if let Some(e) = path.events_in(self.s_prev, self.s + 600.0).find(|e| e.kind == SPEED) {
            self.desired = e.value as f32 * KMH;
            if e.start <= self.s && board.speed() < self.desired - MARGIN {
                input.boost = true;
            }
        }
        (input, tricks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `rider_paths_start` puts the rider on its start record's path, not
    /// the one a choice would take from its place.
    #[test]
    fn the_start_is_on_the_records_path() {
        let board = Board::fresh(Vec3::new(0.0, 300.0, 0.0), Vec3::X);
        let near = AiPath::of_line(Line::new(vec![Vec3::new(0.0, 300.0, 0.0), Vec3::new(10000.0, 300.0, 0.0)]));
        let far = AiPath::of_line(Line::new(vec![Vec3::ZERO, Vec3::X * 10000.0]));
        let paths = vec![near, far];
        assert_eq!(Brain::new(&paths, &board, 0).path, 0);
        let b = Brain::at_start(&paths, &board, 0, Some(1));
        assert_eq!((b.path, b.s, b.s_prev, b.lateral), (1, 0.0, 0.0, 300.0));
        assert_eq!(b.target, Vec3::X * AHEAD);
        // No record: chosen.
        assert_eq!(Brain::at_start(&paths, &board, 0, None).path, 0);
    }

    #[test]
    fn released_crouch_keeps_jump_strategy_through_landing() {
        let mut board = Board::fresh(Vec3::ZERO, Vec3::X);
        board.grounded = true;
        board.charge = 1.0;
        let event = Event { kind: JUMP, value: 0, start: 100.0, end: 200.0 };
        let mut paths = vec![AiPath::of_line(Line::new(vec![Vec3::ZERO, Vec3::X * 1000.0]))];
        paths[0].events.push(event);
        let mut brain = Brain::new(&paths, &board, 0);
        brain.jump = Some(Jump { event });
        let mut rand = crate::rand::Rand::seeded(0);

        // No event within the crouch's 50 cm reach: release the button.
        assert!(!brain.input(&paths, &board, &mut rand).0.jump);
        assert!(brain.jump.is_some());

        // The first riding tick after landing must run the kept jump
        // strategy, which plans immediately when the event has started.
        board.charge = 0.0;
        board.pos = Vec3::X * event.start;
        assert!(brain.input(&paths, &board, &mut rand).0.jump);

        // The strategy returns to cruise only when its lookup fails.
        paths[0].events.clear();
        assert!(!brain.input(&paths, &board, &mut rand).0.jump);
        assert!(brain.jump.is_none());
    }

    /// `ai_steer` (`0x100348`) measures from the velocity, not the heading:
    /// a board facing +x but sliding along +y holds the stick at 0 toward
    /// a point ahead along +y (the height dropped), and steers fully
    /// toward one ahead along +x, which lies to its right (velocity × up
    /// is +x).
    #[test]
    fn the_ai_steers_from_its_velocity() {
        let mut board = Board::fresh(Vec3::ZERO, Vec3::X);
        (board.vel, board.up) = (Vec3::Y * 1000.0, Vec3::Z);
        assert_eq!(Brain::steer(&board, Vec3::new(0.0, 500.0, -300.0)), 0.0);
        assert_eq!(Brain::steer(&board, Vec3::new(500.0, 0.0, 0.0)), 0.98);
        // Standing still, no way to measure from: no stick.
        board.vel = Vec3::ZERO;
        assert_eq!(Brain::steer(&board, Vec3::new(500.0, 0.0, 0.0)), 0.0);
    }
}
