//! The game's AI rider, transcribed from its code (`docs/code/ai.md`). It
//! follows the location's AI paths: it aims at a point 796 cm ahead on its
//! path, chooses a new path at junctions, near a path's end and when it strays
//! more than 5 m, and turns path events into the same controls a player gives.
//! Jump events set the speed to approach at, where to crouch and what trick to
//! prepare; speed events cap its speed. Between them it rides tucked. Near
//! other riders it picks a rival to chase or take revenge on, and punches
//! and blocks (`docs/code/rivals.md`). Not transcribed yet: side events.

use glam::Vec3;
use ssx3_formats::world::aip;

use crate::board::{flatten, Board, Input};
use crate::line::Line;
use crate::air::Rotation;
use crate::trick::{TrickInput, L1, R1};

/// Another rider as the AI sees it (`Rider+0x00` rows): where it is, how it
/// moves, whether it's the player (`+0x874`), punching, or down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rider {
    pub pos: Vec3,
    pub vel: Vec3,
    pub player: bool,
    pub punching: bool,
    pub down: bool,
}

/// What the AI knows of the race around it: the riders by index (its own
/// `me`), the race line's direction at it (`+0x4CC`) and its distance from
/// its line (`+0x4C8`), who last hit it, and whether it's the event's rival
/// (aggression 3 toward everyone).
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub me: usize,
    pub riders: &'a [Option<Rider>],
    pub line_dir: Vec3,
    pub off_line: f32,
    pub hit_by: Option<usize>,
    pub aggressive: bool,
}

impl Around<'_> {
    /// No one around.
    pub fn alone() -> Around<'static> {
        Around { me: 0, riders: &[], line_dir: Vec3::X, off_line: 0.0, hit_by: None, aggressive: false }
    }
}

/// The strategy besides the jump (`+0xF38`): cruise, chase, revenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Strategy {
    Cruise,
    Chase,
    Revenge,
}

/// An angle wrapped to ±π.
fn wrap(a: f32) -> f32 {
    a - ((a / std::f32::consts::TAU) + 0.5).floor() * std::f32::consts::TAU
}

/// The bearing of `d` in the ground plane (atan2(y, x)).
fn bearing(d: Vec3) -> f32 {
    d.y.atan2(d.x)
}

/// The events' runtime types: the file's types in this order (`0x26A0A0`).
const EVENT_TYPES: [i64; 21] = [-1, 0, 1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 100, 101, 102, 103, 110, 111, 112, 113, 300];
/// Runtime event types the AI reads.
pub const JUMP: u32 = 16;
pub const SPEED: u32 = 17;
/// Junctions: where the AI chooses its path again (`0x26A9B0`).
const JUNCTIONS: [u32; 2] = [18, 20];

/// The look-ahead along the path (cm).
const AHEAD: f32 = 796.0;
/// km/h to cm/s.
const KMH: f32 = 27.7778;
/// The AI's speed margin around its desired speed (cm/s; 5 km/h).
const MARGIN: f32 = 138.889;
/// Its skill (`machine+0xDF8`; 100 in a race).
const SKILL: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub kind: u32,
    pub value: u32,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone)]
pub struct AiPath {
    pub line: Line,
    pub events: Vec<Event>,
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
        Some(AiPath { line: Line::new(p.points.iter().map(|&q| Vec3::from(q)).collect()), events })
    }

    /// Events overlapping `[s0, s1]` (`0x26A7A8`).
    fn events_in(&self, s0: f32, s1: f32) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(move |e| e.start <= s1 && e.end >= s0)
    }
}

/// A jump being ridden at (`0x10BFA8`): the trick to prepare, and whether to
/// hold the crouch until near the event's end.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Jump {
    event: Event,
    spin: f32,
    flip: f32,
    hold_to_end: bool,
    planned: bool,
}

#[derive(Debug, Clone)]
pub struct Brain {
    /// The AI path followed (`Rider+0xAB8`), the distance along it now and
    /// last step, the nearest point, how far off it the rider is, and the target.
    pub path: usize,
    pub s: f32,
    s_prev: f32,
    nearest: Vec3,
    pub lateral: f32,
    pub target: Vec3,
    /// The jump approached (strategy "jump"), if any; otherwise it cruises.
    jump: Option<Jump>,
    /// The spin and flip prepared for the jump just taken.
    prepared: (f32, f32),
    frame: u32,
    rng: u32,
    /// The strategy, the rival (`+0xE70`) and whether it's a revenge, the
    /// frame of its last punch (`Rider+0xF4`), and a block's time left
    /// (`+0xF30`).
    strategy: Strategy,
    rival: Option<(usize, bool)>,
    last_punch: Option<u32>,
    block: (f32, bool),
}

impl Brain {
    /// An AI starting at `board`, on the best path for where it's heading.
    pub fn new(paths: &[AiPath], board: &Board, seed: u32) -> Self {
        let mut b = Brain {
            path: 0,
            s: 0.0,
            s_prev: 0.0,
            nearest: board.pos,
            lateral: 0.0,
            target: board.pos,
            jump: None,
            prepared: (0.0, 0.0),
            frame: 0,
            rng: seed.wrapping_mul(2_654_435_761) | 1,
            strategy: Strategy::Cruise,
            rival: None,
            last_punch: None,
            block: (0.0, false),
        };
        b.choose(paths, board, None);
        b
    }

    fn random_bit(&mut self) -> bool {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng & 1 == 1
    }

    /// Projects onto the path near the last place.
    fn project(&mut self, paths: &[AiPath], pos: Vec3) {
        let line = &paths[self.path].line;
        self.s = line.project(pos, self.s, 3000.0);
        self.nearest = line.at(self.s);
        self.lateral = pos.distance(self.nearest);
        self.target = line.at(self.s + AHEAD);
    }

    /// `0x112A50`: from a probe 796 cm ahead along the velocity, the path
    /// among the six nearest whose point 796 cm on lies nearest the probe and
    /// which is nearest the rider, skipping paths within 2 m of their end (and
    /// `exclude`, the path being left).
    fn choose(&mut self, paths: &[AiPath], board: &Board, exclude: Option<usize>) {
        let probe = board.pos + board.vel.normalize_or_zero() * AHEAD;
        let mut near: Vec<(f32, usize, f32)> = paths
            .iter()
            .enumerate()
            .filter(|&(i, _)| Some(i) != exclude)
            .map(|(i, p)| {
                let s = p.line.project(probe, 0.0, f32::MAX);
                (probe.distance_squared(p.line.at(s)), i, s)
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let best = near
            .iter()
            .take(6)
            .filter(|&&(_, i, s)| s <= paths[i].line.length() - 200.0)
            .map(|&(_, i, s)| {
                let line = &paths[i].line;
                (probe.distance_squared(line.at(s + AHEAD)) + board.pos.distance_squared(line.at(s)), i)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = best {
            self.path = i;
            self.s = paths[i].line.project(board.pos, 0.0, f32::MAX);
            self.s_prev = self.s;
            self.project(paths, board.pos);
        }
    }

    /// `0x1125C0`, each step: follow the path, choosing again near its end,
    /// at a junction, or once a second while more than 5 m off it.
    fn follow(&mut self, paths: &[AiPath], board: &Board) {
        self.s_prev = self.s;
        self.project(paths, board.pos);
        let p = &paths[self.path];
        if self.lateral > 500.0 && self.frame.is_multiple_of(60) {
            self.choose(paths, board, None);
        } else if self.s > p.line.length() - 200.0 {
            self.choose(paths, board, Some(self.path));
        } else if p.events_in(self.s_prev, self.s).any(|e| JUNCTIONS.contains(&e.kind)) {
            self.choose(paths, board, None);
        }
    }

    /// `0x100348`: the stick toward `point`, from the angle to it in the
    /// board's frame: 6.29 per radian, nothing under 0.02, at most 0.98.
    fn steer(board: &Board, point: Vec3) -> f32 {
        let up = if board.grounded { board.normal } else { Vec3::Z };
        let Some(d) = flatten(point - board.pos, up) else { return 0.0 };
        let fwd = board.heading;
        let right = fwd.cross(up);
        let angle = d.dot(right).atan2(d.dot(fwd));
        let k = angle.abs() * 6.2897;
        if k < 0.02 { 0.0 } else { k.min(0.98) * angle.signum() }
    }

    /// The spin planned for the last jump (`+0xE38`): on a rail the AI
    /// spins the other way.
    pub fn planned_spin(&self) -> f32 {
        self.prepared.0
    }

    /// The AI in the air (`0x10B250`): it holds the jump's prepared spin and
    /// flip on the D-pad all the way, letting go of each once another step
    /// wouldn't finish before the landing, `left` seconds away (`0x10B0E8`):
    /// it holds on while the step under way can finish (0.1 s to spare) and
    /// either one more can too or this one still needs 0.4 s. Letting go of
    /// the flip lets go of the spin as well.
    pub fn air(&mut self, rotation: &Rotation, left: f32) -> (f32, f32) {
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

    /// The AI's controls for this step (`0x10A768`, by the rider's state).
    fn random(&mut self) -> u32 {
        self.random_bit();
        self.rng
    }

    /// `ai_rival` (`0x10BD10`): the rival kept within 1,050 cm while within
    /// 600 cm of the line; with none, within 540 cm of the line, every 12
    /// frames, the rider within 700 cm with the least distance × (1 − cos
    /// bearing), or for the one who last hit it distance × (|cos| + 1).
    fn find_rival(&mut self, board: &Board, around: &Around) {
        if let Some((i, _)) = self.rival {
            let far = around.riders.get(i).copied().flatten().is_none_or(|r| r.pos.distance(board.pos) > 1050.0);
            if far || around.off_line > 600.0 {
                self.rival = None;
            }
        }
        if self.rival.is_some() || around.off_line >= 540.0 || !self.frame.is_multiple_of(12) {
            return;
        }
        let heading = bearing(board.heading);
        let mut best = 1e10;
        for (i, r) in around.riders.iter().enumerate() {
            let Some(r) = r.filter(|_| i != around.me) else { continue };
            let dist = r.pos.distance(board.pos);
            if dist > 700.0 {
                continue;
            }
            let revenge = around.hit_by == Some(i);
            let c = wrap(bearing(r.pos - board.pos) - heading).cos();
            let score = dist * if revenge { c.abs() + 1.0 } else { 1.0 - c };
            if score <= best {
                best = score;
                self.rival = Some((i, revenge));
            }
        }
    }

    /// `ai_attack` (`0x10DBF0`, every 6 frames): a rider within 200 cm
    /// between 30° and 150° to either side, if this one is aggressive toward
    /// it, and 2 s since its last punch: a punch its way (L1 left, R1 right).
    /// `ai_block` (`0x10DA10`): the player punching within 200 cm, a block
    /// for 2 s a quarter of the time.
    fn fight(&mut self, board: &Board, around: &Around, tricks: &mut TrickInput) {
        let heading = bearing(board.heading);
        let others = || around.riders.iter().enumerate().filter_map(|(i, r)| r.filter(|_| i != around.me)).filter(|r| r.pos.distance(board.pos) < 200.0);
        if self.frame.is_multiple_of(6) && around.aggressive && self.last_punch.is_none_or(|f| self.frame.wrapping_sub(f) > 120) {
            for r in others() {
                let d = wrap(heading - bearing(r.pos - board.pos));
                if d.abs() > std::f32::consts::FRAC_PI_6 && d.abs() < 2.617_99 {
                    tricks.grabs |= if d > 0.0 { R1 } else { L1 };
                    self.last_punch = Some(self.frame);
                    return;
                }
            }
        }
        if self.block.0 > 0.0 {
            self.block.0 -= 1.0 / 60.0;
        } else if self.frame.is_multiple_of(6) && others().any(|r| r.player && r.punching) {
            self.block = (2.0, self.random() % 100 < 25);
        } else {
            return;
        }
        if self.block.1 {
            tricks.grabs |= L1 | R1;
        }
    }

    pub fn input(&mut self, paths: &[AiPath], board: &Board) -> (Input, TrickInput) {
        self.input_around(paths, board, &Around::alone())
    }

    pub fn input_around(&mut self, paths: &[AiPath], board: &Board, around: &Around) -> (Input, TrickInput) {
        self.frame = self.frame.wrapping_add(1);
        let mut input = Input::default();
        let mut tricks = TrickInput::default();
        if paths.is_empty() {
            return (input, tricks);
        }
        self.follow(paths, board);
        if !board.grounded {
            // In the air, the tricks come from [`Brain::air`].
            return (input, tricks);
        }
        if board.charge == 0.0 {
            self.prepared = (0.0, 0.0);
        }
        let speed = board.speed();
        // `0x100610`: the target, pulled a tenth of the way back to the path.
        let aim = self.target + (self.nearest - board.pos) * 0.1;
        if board.charge > 0.0 {
            // Crouching (`0x10AA70`): hold while the jump lasts, aiming at its
            // end, with the trick prepared; let go to jump.
            let path = &paths[self.path];
            let hold = match self.jump {
                Some(j) if j.hold_to_end => {
                    let (a, b) = (path.line.at(j.event.start), path.line.at(j.event.end));
                    board.pos.distance(a) < a.distance(b) - 50.0
                }
                _ => path.events_in(self.s, self.s + 50.0).any(|e| e.kind == JUMP),
            };
            if hold {
                let end = path.events_in(self.s, self.s + 50.0).find(|e| e.kind == JUMP).map_or(aim, |e| path.line.at(e.end));
                input.steer = Self::steer(board, end - (self.nearest - board.pos) * 0.5);
                input.jump = true;
                if let Some(j) = self.jump {
                    tricks.spin = j.spin;
                    tricks.flip = j.flip;
                }
            } else {
                self.prepared = self.jump.take().map_or((0.0, 0.0), |j| (j.spin, j.flip));
            }
            return (input, tricks);
        }
        input.steer = Self::steer(board, aim);
        if board.crash.is_none() && board.rail.is_none() {
            self.fight(board, around, &mut tricks);
        }
        self.find_rival(board, around);
        let path = &paths[self.path];
        // The jump ahead (`0x10B980`): within 3 m, its approach speed and trick.
        let jump_ahead = path.events_in(self.s, self.s + 300.0).find(|e| e.kind == JUMP).copied();
        match (self.jump, jump_ahead) {
            (Some(mut j), Some(e)) => {
                // Strategy "jump" (`0x1009E0`).
                j.event = e;
                let desired = (e.value >> 4) as f32 * KMH;
                if e.start <= self.s && self.lateral < 10_000.0 && input.steer.abs() < 1.0 {
                    if !j.planned {
                        let (spin, flip) = (e.value >> 1 & 1 == 1, e.value & 1 == 1);
                        j.spin = if spin { if self.random_bit() { -1.0 } else { 1.0 } } else { 0.0 };
                        j.flip = if flip { if self.random_bit() { -1.0 } else { 1.0 } } else { 0.0 };
                        j.hold_to_end = e.value >> 3 & 1 == 1;
                        j.planned = true;
                    }
                    input.jump = true;
                } else if speed < desired - MARGIN {
                    Self::hurry(&mut input, speed);
                } else if speed > desired + MARGIN {
                    input.brake = 1.0;
                }
                self.jump = Some(j);
            }
            (_, jump) if self.strategy != Strategy::Cruise && jump.is_none() && self.rival.is_some() => {
                self.jump = None;
                self.rival_strategy(paths, board, around, &mut input);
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
                if let Some(e) = path.events_in(self.s, self.s + 600.0).find(|e| e.kind == SPEED) {
                    let (desired, started) = (e.value as f32 * KMH, e.start <= self.s);
                    if speed > desired + MARGIN {
                        if started {
                            input.brake = 1.0;
                        }
                    } else if speed < desired - MARGIN {
                        if started { Self::hurry(&mut input, speed) } else { Self::tuck(&mut input, speed) }
                    }
                } else {
                    Self::tuck(&mut input, speed);
                }
                if let Some(e) = jump {
                    // A jump event: the jump strategy, the rival let go.
                    self.jump = Some(Jump { event: e, spin: 0.0, flip: 0.0, hold_to_end: false, planned: false });
                    (self.rival, self.strategy) = (None, Strategy::Cruise);
                }
            }
        }
        (input, tricks)
    }

    /// Chasing (`ai_strategy_chase`, `0x100F88`) or taking revenge
    /// (`ai_strategy_revenge`, `0x100B90`) on the rival.
    fn rival_strategy(&mut self, paths: &[AiPath], board: &Board, around: &Around, input: &mut Input) {
        let Some((i, revenge)) = self.rival else { return };
        let Some(r) = around.riders.get(i).copied().flatten() else { return };
        let speed = board.speed();
        let theirs = r.vel.length();
        let off = wrap(bearing(r.pos - board.pos) - bearing(around.line_dir));
        let dist = r.pos.distance(board.pos);
        let aim = self.target + (self.nearest - board.pos) * 0.1;
        if !revenge {
            if off.abs() > std::f32::consts::FRAC_PI_2 {
                input.steer = Self::steer(board, aim);
                if speed < theirs { Self::hurry(input, speed) } else { Self::tuck(input, speed) }
            } else {
                let window = if dist == 0.0 { std::f32::consts::FRAC_PI_2 } else { (150.0 / dist).atan() };
                if off.abs() <= window && theirs < speed {
                    // Overtaking an AI rider: another path if they share it.
                    if !r.player {
                        self.choose(paths, board, None);
                        input.steer = Self::steer(board, self.target + (self.nearest - board.pos) * 0.1);
                        Self::tuck(input, speed);
                    } else {
                        input.steer = 0.0;
                    }
                } else {
                    input.steer = Self::steer(board, aim);
                    Self::tuck(input, speed);
                }
            }
            // A revenge found switches to it.
            if self.rival.is_some_and(|(_, r)| r) {
                self.strategy = Strategy::Revenge;
            }
        } else {
            if off.abs() > std::f32::consts::FRAC_PI_2 {
                input.steer = Self::steer(board, aim);
                if dist > 200.0 && theirs < speed {
                    input.brake = 1.0;
                }
            } else {
                // 300 cm ahead of the rival along its travel.
                let ahead = r.pos + r.vel.normalize_or_zero() * 300.0;
                if off.abs() < 0.872_665 {
                    if off.abs() >= 0.261_799 { Self::tuck(input, speed) } else { Self::hurry(input, speed) }
                } else if speed < theirs {
                    Self::tuck(input, speed);
                } else if theirs < speed {
                    input.brake = 1.0;
                }
                input.steer = Self::steer(board, ahead);
            }
            if self.rival.is_some_and(|(j, rev)| !rev && !around.riders.get(j).copied().flatten().is_some_and(|r| r.player)) {
                self.strategy = Strategy::Chase;
            }
        }
    }

    /// `0x10C0A8`: tuck, fully below 30 km/h, else at 0.97.
    fn tuck(input: &mut Input, speed: f32) {
        if SKILL >= 20.0 {
            input.tuck = if speed < 833.333 { 1.0 } else { 0.97 };
        }
    }

    /// `0x10C140`: tuck and boost.
    fn hurry(input: &mut Input, speed: f32) {
        input.tuck = if speed < 833.333 { 1.0 } else { 0.97 };
        input.boost = true;
    }
}
