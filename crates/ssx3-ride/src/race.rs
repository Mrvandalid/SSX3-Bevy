//! A race: riders on the grid, a countdown, the start push, standings by
//! progress along the race line, finish times, and resets. PLAN.md §4,
//! Phase 4 steps 4 and 5.
//!
//! AI riders follow the race line in lanes of their own and rubber-band to
//! the player: far ahead they ease off, behind they boost. The original's AI
//! does this strongly: with a player who didn't steer, the field took 4:01–4:03
//! on Snow Jam against a record of 2:57 (`docs/tuning/board.md`).


use crate::board::{Board, Input, Tuning};
use crate::collide::{CollisionWorld, RESET};
use crate::line::{Autopilot, Course};
use crate::sim::DT;
use crate::trick::{Landing, TrickInput, TrickTuning, Tricks};

/// How an AI rider paces itself against the player.
#[derive(Debug, Clone, PartialEq)]
pub struct Pacing {
    /// Ahead of the player by more than this (cm), the rider brakes, harder
    /// the further ahead, up to `max_brake` at twice the distance.
    pub lead: f32,
    pub max_brake: f32,
    /// Behind the player by more than this (cm), the rider boosts.
    pub trail: f32,
}

impl Default for Pacing {
    fn default() -> Self {
        Pacing { lead: 3000.0, max_brake: 0.4, trail: 1000.0 }
    }
}

pub enum Control {
    /// Driven by the input passed to [`Race::step`].
    Player,
    Ai(Autopilot),
}

pub struct Racer {
    pub board: Board,
    pub control: Control,
    /// Progress along the race line (cm).
    pub progress: f32,
    /// Race time at the finish.
    pub finished: Option<f32>,
    pub resets: usize,
    pub tricks: Tricks,
    slow: f32,
    lost: f32,
    /// Where it last reset, and how many times in a row near there.
    last_reset: (f32, u32),
}

pub struct Race {
    pub course: Course,
    pub tuning: Tuning,
    pub trick_tuning: TrickTuning,
    pub pacing: Pacing,
    pub racers: Vec<Racer>,
    /// Seconds since the start; negative during the countdown.
    pub clock: f32,
}

/// What happened to whom during a step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RaceEvents {
    pub started: bool,
    /// Racer indices that crossed the finish.
    pub finished: Vec<usize>,
    /// Racer indices put back on the line.
    pub reset: Vec<usize>,
    /// Landings: racer index and how it went.
    pub landings: Vec<(usize, Landing)>,
}

/// Lanes for AI riders: sideways offsets from the race line (cm).
const LANES: [f32; 5] = [-250.0, 250.0, -500.0, 500.0, 0.0];

impl Race {
    /// `riders` racers on the grid (slot 0 is the player if `player`), with a
    /// countdown of `countdown` seconds. Without start slots, everyone starts
    /// at the line's start.
    pub fn new(world: &CollisionWorld, course: Course, tuning: Tuning, riders: usize, player: bool, countdown: f32) -> Self {
        let mut racers = Vec::with_capacity(riders);
        for k in 0..riders {
            let (pos, dir) = course.starts.get(k).copied().unwrap_or_else(|| (course.line.at(0.0), course.line.direction(0.0)));
            let board = Board::spawn_below(world, pos, dir, 50.0);
            let control = if player && k == 0 {
                Control::Player
            } else {
                let mut pilot = Autopilot::new(course.line.clone());
                pilot.offset = LANES[k % LANES.len()];
                Control::Ai(pilot)
            };
            racers.push(Racer { board, control, progress: 0.0, finished: None, resets: 0, tricks: Tricks::default(), slow: 0.0, lost: 0.0, last_reset: (f32::NEG_INFINITY, 0) });
        }
        Race { course, tuning, trick_tuning: TrickTuning::default(), pacing: Pacing::default(), racers, clock: -countdown }
    }

    /// The leader-relative pacing reference: the player, or racer 0.
    fn reference(&self) -> f32 {
        self.racers.iter().find(|r| matches!(r.control, Control::Player)).unwrap_or(&self.racers[0]).progress
    }

    /// Advances one step (`DT`). `player` and `tricks` drive the player's racer.
    /// Boost takes adrenaline, the AI's as well as the player's; the AI earns it by
    /// grabbing on big air and on rails.
    pub fn step(&mut self, world: &CollisionWorld, player: &Input, tricks: &TrickInput) -> RaceEvents {
        let mut ev = RaceEvents::default();
        let was_counting = self.clock < 0.0;
        self.clock += DT;
        if self.clock < 0.0 {
            return ev;
        }
        if was_counting {
            ev.started = true;
            for r in &mut self.racers {
                r.board.start(&self.tuning);
            }
        }
        let reference = self.reference();
        let finish = self.course.finish;
        for (k, r) in self.racers.iter_mut().enumerate() {
            let (input, trick_input) = match &mut r.control {
                Control::Player => {
                    let mut input = *player;
                    // Boost works on the ground; in the air the button tweaks grabs.
                    input.boost = input.boost && r.board.grounded && r.tricks.boost(&self.trick_tuning, DT);
                    (input, *tricks)
                }
                Control::Ai(pilot) => {
                    let mut input = pilot.input(&r.board);
                    if r.finished.is_none() {
                        let gap = r.progress - reference;
                        let p = &self.pacing;
                        if gap > p.lead {
                            input.brake = (p.max_brake * (gap - p.lead) / p.lead).min(p.max_brake);
                        }
                        // Boost to catch up, paid for from the meter like the player's.
                        input.boost = gap < -p.trail && r.board.grounded && r.tricks.boost(&self.trick_tuning, DT);
                    } else {
                        // Past the finish: coast to a stop.
                        input.brake = 1.0;
                    }
                    // Grab on any air long enough to count (a grab can't wipe out),
                    // each rider with its own shoulder button.
                    let grab = !r.board.grounded && r.board.air_time >= self.trick_tuning.min_air;
                    (input, TrickInput { grabs: if grab { 1 << (k % 4) } else { 0 }, ..TrickInput::default() })
                }
            };
            // The boost's strength is picked from the meter as the button goes down.
            r.board.boost = match (input.boost, r.board.boost) {
                (false, _) => 0.0,
                (true, 0.0) => crate::board::boost_strength(r.tricks.meter),
                (true, b) => b,
            };
            let events = r.board.step(&input, world, &self.tuning, DT);
            if let Some(landing) = r.tricks.step(&mut r.board, &events, &trick_input, &self.trick_tuning, DT) {
                ev.landings.push((k, landing));
            }
            r.progress = self.course.line.project(r.board.pos, r.progress, 5000.0);
            if r.finished.is_none() && r.progress >= finish {
                r.finished = Some(self.clock);
                ev.finished.push(k);
            }
            // Resets: a reset plane, 10 s in the air, stuck under 1.5 m/s for
            // 3 s, or 40 m off the line for 2 s.
            let b = &r.board;
            r.slow = if b.speed() < 150.0 && r.finished.is_none() { r.slow + DT } else { 0.0 };
            r.lost = if b.pos.distance(self.course.line.at(r.progress)) > 4000.0 { r.lost + DT } else { 0.0 };
            let touched = world.touches(b.pos + b.normal * 90.0, 50.0, RESET);
            if touched || b.air_time > 10.0 || r.slow > 3.0 || r.lost > 2.0 {
                // Further on each time it resets at the same place, so a gap
                // the race line can't clear doesn't hold it.
                let again = if (r.progress - r.last_reset.0).abs() < 5000.0 { r.last_reset.1 + 1 } else { 0 };
                r.last_reset = (r.progress, again);
                let s = (r.progress + 500.0 * (1 + again) as f32).min(self.course.line.length());
                r.board = crate::sim::place(world, &self.course.line, s, 1000.0);
                r.progress = s;
                if let Control::Ai(p) = &mut r.control {
                    p.s = s;
                }
                (r.slow, r.lost) = (0.0, 0.0);
                r.resets += 1;
                ev.reset.push(k);
            }
        }
        ev
    }

    /// Racer indices in race order: finishers by time, then by progress.
    pub fn standings(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.racers.len()).collect();
        order.sort_by(|&a, &b| {
            let (ra, rb) = (&self.racers[a], &self.racers[b]);
            match (ra.finished, rb.finished) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => rb.progress.total_cmp(&ra.progress),
            }
        });
        order
    }

    /// True once every racer has finished.
    pub fn over(&self) -> bool {
        self.racers.iter().all(|r| r.finished.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use crate::collide::Builder;
    use crate::line::Line;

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
        let course = Course { line, finish, starts: Vec::new(), checkpoints: Vec::new() };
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
}
