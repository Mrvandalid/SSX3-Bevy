//! Tricks on top of the board: spins, flips and grabs in the air, scored at
//! the landing, filling the adrenaline meter that boost drains. PLAN.md §4,
//! Phase 4 step 3.
//!
//! The controls follow the original's (`docs/tuning/board.md` §5): hold jump
//! to crouch and hold a D-pad direction with it to prepare a spin
//! (left/right), a flip (up for a front flip, down for a back flip) or both
//! (the diagonals). The D-pad is used for nothing else; the stick steers.
//! Keep the direction held through the takeoff and the rider turns from the
//! moment the board leaves the ground; a direction picked up only in the air
//! starts once the board has been up for [`TrickTuning::min_air`]. In the air
//! the shoulder buttons grab, alone or together, and Square tweaks the grab;
//! with a full meter a tweak is the grab's Uber, which takes
//! [`TrickTuning::uber_time`] to finish. Let go and the rider turns on to the
//! nearest clean landing, as generously as the original does.
//!
//! The scoring is the game's (`docs/code/tricks.md`): the grabs (which button
//! combination is which, from its control map), their points and rates, the
//! rotation counted as it turns, the milestones, the meter gaining the
//! jump's points / 10,000, and the repeat penalty. The rest is guessed: the
//! spin and flip rates, when a landing is clean, the Uber's length.
//!
//! Measured: a spin doesn't turn the physics. With the stick held from the
//! crouch through the air, the rider record's travel direction turned under
//! 2°/s (`docs/tuning/board.md`), so spins and flips only turn the drawn rider
//! and board.

use std::f32::consts::{PI, TAU};

use crate::board::{Board, Events};

#[derive(Debug, Clone, PartialEq)]
pub struct TrickTuning {
    /// Spin rate in the air (rad/s), and the flip rate.
    pub spin_rate: f32,
    pub flip_rate: f32,
    /// Without a prepared direction, the board must be up this long (s)
    /// before tricks start.
    pub min_air: f32,
    /// A landing within this angle (rad) of a half-turn of spin and of a whole
    /// flip is clean.
    pub clean_angle: f32,
    /// Seconds an Uber takes; landing sooner is a wipeout.
    pub uber_time: f32,
    /// Meter boost uses per second.
    pub boost_drain: f32,
    /// Meter lost per second all the time (`rider_meter_tick`, drain mode 1).
    pub meter_decay: f32,
    /// Speed kept after a wipeout.
    pub wipeout_keep: f32,
}

impl Default for TrickTuning {
    /// The meter's rates are the game's; the rest are guesses (module docs).
    fn default() -> Self {
        TrickTuning {
            spin_rate: 9.5,
            flip_rate: 6.5,
            min_air: 0.4,
            clean_angle: 0.55,
            uber_time: 1.2,
            // `rider_boost`: 0.0015068 of the meter per 60 Hz step.
            boost_drain: 0.090408,
            meter_decay: 0.005,
            wipeout_keep: 0.3,
        }
    }
}

/// The game's trick table (`0x530000`): (points when the trick starts,
/// points per second while it's held), by trick id: 3–17 the grabs, 19–33
/// the same grabs tweaked, 35–70 the Ubers.
const TRICKS: [(u32, u32); 71] = {
    let mut t = [(0, 0); 71];
    let grabs = [200, 200, 200, 200, 250, 250, 250, 300, 300, 300, 300, 350, 300, 300, 300];
    let mut i = 0;
    while i < 15 {
        t[3 + i] = (grabs[i], 400);
        t[19 + i] = (200, 500);
        i += 1;
    }
    let mut u = 35;
    while u < 71 {
        // In pairs: level-1, level-2 and level-3 Ubers.
        t[u] = ([1000, 2000, 2500][(u - 35) / 2 % 3], 3000);
        u += 1;
    }
    t
};

/// The tricks' names (`0x43CD60`), by id.
const NAMES: [&str; 71] = [
    "", "Combo Grab", "", "Indy", "Method", "Mute", "Stalefish", "Nosegrab", "Tailgrab", "Stiffy", "Chicken Salad", "Lein", "Melancholy", "Seatbelt", "Shifty",
    "Spaghetti", "Stalemasky", "Swiss Cheese", "", "SINFUL Indy", "Method MADNESS", "MUTATION", "FILET O'Stalefish", "NOSEBLEED", "Tail WAG", "IFFY Stiffy",
    "RUBBER Chicken Salad", "MEAN Lein", "GLEEFUL Melancholy", "BUCKLED Seatbelt", "NIFTY Shifty", "MEATBALLED Spaghetti", "FRESH Stalemasky", "RIPE Swiss Cheese",
    "", "Springer", "Tricky Flicky", "G-Money", "Superman", "Smithereen", "Torpedo", "Extended Play", "Can Opener", "Mattrickulater", "Karolicker", "Judo",
    "dnL BOOST", "Reach Around", "Mahogany", "jib O", "Indian", "Hand in Hand", "Kort Martial", "Clean Sweep", "Counter Point", "Bar Hop", "SSXorcist",
    "dnL FlipIt", "Katana", "Amazing Spenco", "Jay Tear", "Morgan Grinder", "Slinger", "Svelton", "Lukeloo", "Big Unit", "Kickin A", "Madonna", "Vacation",
    "Footloose", "Trickitello",
];

/// The grab for a shoulder-button combination ([`L1`] … [`R2`] bits): the
/// game's control map (`DATA/CONFIG/INPUT.MAP`, Trick1–Trick15) orders them
/// L1, L2, R1, R2, L1+L2, L1+R1, L1+R2, L2+R1, L2+R2, R1+R2, L1+L2+R1,
/// L1+L2+R2, L1+R1+R2, L2+R1+R2, all four.
fn grab_index(buttons: u8) -> Option<usize> {
    const ORDER: [u8; 15] = [1, 2, 4, 8, 3, 5, 9, 6, 10, 12, 7, 11, 13, 14, 15];
    ORDER.iter().position(|&b| b == buttons & 15)
}

/// Each grab's trick id (`0x45AADC`, 20 bytes per grab): L1 Method, L2 Mute,
/// R1 Stalefish, R2 Indy, … all four Shifty. Tweaked, the id is 16 more.
const GRAB_TRICKS: [usize; 15] = [4, 5, 6, 3, 7, 12, 9, 11, 17, 8, 16, 13, 10, 15, 14];

/// A grab's first (level-1) Uber, if it has any (the grab records' Uber
/// lists: only Method, Mute, Stalefish, Indy, Nosegrab and Tailgrab have
/// them; which of its six the game picks depends on the rider and level).
fn uber_of(grab: usize) -> Option<usize> {
    match grab {
        0 => Some(47),
        1 => Some(53),
        2 => Some(35),
        3 => Some(41),
        4 => Some(65),
        9 => Some(59),
        _ => None,
    }
}

/// Milestones (`0x119210`): (threshold, bonus points).
const AIR_MILESTONES: [(f32, u32); 3] = [(6.0, 5000), (8.0, 5000), (10.0, 10000)];
const HOLD_MILESTONES: [(f32, u32); 3] = [(3.0, 4000), (6.0, 2000), (9.0, 1000)];
/// Along a rail (cm).
const RAIL_MILESTONES: [(f32, u32); 11] = [
    (10000.0, 1000), (12000.0, 3000), (14000.0, 5000), (16000.0, 7000), (18000.0, 9000), (20000.0, 12000), (22000.0, 16000), (24000.0, 20000), (26000.0, 30000),
    (28000.0, 40000), (30000.0, 50000),
];

/// The milestones `value` has passed since `next`, as bonus points.
fn milestones(value: f32, table: &[(f32, u32)], next: &mut usize) -> u32 {
    let mut bonus = 0;
    while let Some(&(at, points)) = table.get(*next) {
        if value < at {
            break;
        }
        bonus += points;
        *next += 1;
    }
    bonus
}

/// Points from the meter accumulator as the game rounds them (`0x117990`):
/// × 10,000, to the nearest point, down to a multiple of 10.
fn points_of(acc: f32) -> u32 {
    let p = (acc * 10_000.0 + 5.0).max(0.0) as u32;
    p - p % 10
}

/// The shoulder buttons, as bits of [`TrickInput::grabs`].
pub const L1: u8 = 1;
pub const L2: u8 = 2;
pub const R1: u8 = 4;
pub const R2: u8 = 8;

/// The trick controls for a step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TrickInput {
    /// −1 to 1, the direction pad's left/right: spins (right is clockwise from
    /// above).
    pub spin: f32,
    /// −1 to 1, its up/down: up front-flips, down back-flips.
    pub flip: f32,
    /// The shoulder buttons held ([`L1`], [`L2`], [`R1`], [`R2`]).
    pub grabs: u8,
    /// Square: tweaks a grab, or with a full meter starts an Uber.
    pub tweak: bool,
}

/// How a landing went.
#[derive(Debug, Clone, PartialEq)]
pub enum Landing {
    /// Points scored, and the trick's name.
    Clean(u32, String),
    Wipeout,
}

#[derive(Debug, Clone, Default)]
pub struct Tricks {
    /// The drawn rider's rotation about the board's up axis from the travel
    /// direction (rad), while spinning.
    pub spin: f32,
    /// The drawn rider's rotation about the board's side axis (rad); positive
    /// is a front flip, nose down.
    pub flip: f32,
    /// The direction held in the crouch, (spin, flip), each −1, 0 or 1; and
    /// whether this jump started with one.
    pub prep: (f32, f32),
    pub prepped: bool,
    /// The trick being held (its id), and for how long (s).
    pub held: Option<usize>,
    held_for: f32,
    /// Every trick held this jump, by id (bits), and the last three, for the name.
    used: u128,
    order: Vec<usize>,
    /// Seconds left of an Uber under way, and whether one ran this jump.
    pub uber: f32,
    pub ubered: bool,
    /// Rotation turned this jump, by axis (rad, signed).
    spun: f32,
    flipped: f32,
    /// The game's trick accumulator (`trick+0x14`): the jump's points /
    /// 10,000, which the meter gains at a clean landing.
    pub acc: f32,
    /// Milestone bonus points this jump (`trick+0x84`), and the next of each.
    bonus: u32,
    air_next: usize,
    hold_next: usize,
    air: f32,
    /// Distance along the current rail (cm), and its next milestone.
    pub rail: f32,
    rail_next: usize,
    /// The last ten tricks landed, for the repeat penalty.
    history: std::collections::VecDeque<(i32, i32, u128)>,
    pub score: u32,
    /// 0 to 1.
    pub meter: f32,
    pub last: Option<Landing>,
}

/// −1, 0 or 1: the D-pad is digital.
fn digital(x: f32) -> f32 {
    if x > 0.5 {
        1.0
    } else if x < -0.5 {
        -1.0
    } else {
        0.0
    }
}

/// Moves `angle` towards the nearest multiple of `period` by at most `step`.
fn settle(angle: f32, period: f32, step: f32) -> f32 {
    let target = (angle / period).round() * period;
    angle + (target - angle).clamp(-step, step)
}

/// The meter accumulator per radian of spin and of flip (`0x119898`,
/// `0x1198D8`): 0.1 and 0.18 a whole turn, 1,000 and 1,800 points.
const SPIN_ACC: f32 = 0.015_915_5;
const FLIP_ACC: f32 = 0.028_647_9;
/// Per cm along a rail (`trick_tick`, `trick+0x24`): 50 points a metre.
const RAIL_ACC: f32 = 5e-5;

impl Tricks {
    /// Follows the board through a step and returns how a landing went, if it
    /// landed. Call after [`Board::step`] with that step's events.
    pub fn step(&mut self, board: &mut Board, events: &Events, input: &TrickInput, t: &TrickTuning, dt: f32) -> Option<Landing> {
        let held = (digital(input.spin), digital(input.flip));
        // A full meter stays full (the game holds it at trick level 10).
        if self.meter < 1.0 {
            self.meter = (self.meter - t.meter_decay * dt).max(0.0);
        }
        if board.grounded {
            // A direction held while crouching (charging the ollie) is prepared.
            self.prep = if board.charge > 0.0 { held } else { (0.0, 0.0) };
        } else {
            if events.jumped || events.launched {
                self.prepped = self.prep != (0.0, 0.0);
            }
            let active = self.prepped || board.air_time >= t.min_air;
            let before = (self.spin, self.flip, self.spun.abs(), self.flipped.abs());
            self.spin = if active && held.0 != 0.0 { self.spin - held.0 * t.spin_rate * dt } else { settle(self.spin, PI, t.spin_rate * dt) };
            self.flip = if active && held.1 != 0.0 { self.flip + held.1 * t.flip_rate * dt } else { settle(self.flip, TAU, t.flip_rate * dt) };
            self.spun += self.spin - before.0;
            self.flipped += self.flip - before.1;
            // The game scores the rotation as it turns (back again unscores it).
            self.acc = (self.acc + (self.spun.abs() - before.2) * SPIN_ACC + (self.flipped.abs() - before.3) * FLIP_ACC).max(0.0);
            // Grabs (`0x1352A8`): a trick starts with its points; held, it
            // earns its rate; tweaked it's another trick; with a full meter a
            // tweak is the grab's Uber, if it has one.
            let grab = if active { grab_index(input.grabs) } else { None };
            let id = grab.map(|g| match (input.tweak, uber_of(g)) {
                (true, Some(uber)) if self.meter >= 1.0 || self.ubered => uber,
                (true, _) => GRAB_TRICKS[g] + 16,
                (false, _) => GRAB_TRICKS[g],
            });
            if id != self.held {
                if let Some(id) = id {
                    if id >= 35 && !self.ubered {
                        self.ubered = true;
                        self.uber = t.uber_time;
                    }
                    self.acc += TRICKS[id].0 as f32 * 1e-4;
                    self.used |= 1 << id;
                    self.order.push(id);
                }
                (self.held, self.held_for, self.hold_next) = (id, 0.0, 0);
            }
            if let Some(id) = self.held {
                self.acc += TRICKS[id].1 as f32 * 1e-4 * dt;
                self.held_for += dt;
                self.bonus += milestones(self.held_for, &HOLD_MILESTONES, &mut self.hold_next);
            }
            self.air += dt;
            self.bonus += milestones(self.air, &AIR_MILESTONES, &mut self.air_next);
            self.uber = (self.uber - dt).max(0.0);
        }
        let mut landing = events.landed.map(|_| self.land(board, t));
        // A rail scores by its length when it's left (`trick_tick`, the rail term).
        let (rail, rail_next, rail_bonus) = if board.rail.is_some() {
            let mut next = self.rail_next;
            let d = self.rail + board.speed() * dt;
            let b = milestones(d, &RAIL_MILESTONES, &mut next);
            (d, next, b)
        } else {
            (0.0, 0, 0)
        };
        self.bonus += rail_bonus;
        if board.rail.is_none() && self.rail > 0.0 {
            let acc = self.rail * RAIL_ACC;
            let points = points_of(acc) + std::mem::take(&mut self.bonus);
            self.score += points;
            self.meter = (self.meter + acc).min(1.0);
            landing = Some(Landing::Clean(points, "Rail".into()));
        }
        if board.grounded {
            let keep = (self.prep, self.score, self.meter, self.last.take(), std::mem::take(&mut self.history));
            *self = Tricks { prep: keep.0, score: keep.1, meter: keep.2, last: keep.3, history: keep.4, rail, rail_next, ..Tricks::default() };
        } else {
            (self.rail, self.rail_next) = (0.0, 0);
        }
        if landing.is_some() {
            self.last.clone_from(&landing);
        }
        landing
    }

    /// A landing (`trick_sequence_end`, `0x11A228`): clean, the meter gains
    /// the accumulator and the score its points (rounded down to tens) plus
    /// the milestones, both divided by one more than the times the same trick
    /// was landed among the last ten.
    fn land(&mut self, board: &mut Board, t: &TrickTuning) -> Landing {
        let spin_error = (self.spin - (self.spin / PI).round() * PI).abs();
        let flip_error = (self.flip - (self.flip / TAU).round() * TAU).abs();
        if spin_error > t.clean_angle || flip_error > t.clean_angle || self.uber > 0.0 {
            board.vel *= t.wipeout_keep;
            // Off a rail, too.
            board.leave_rail();
            return Landing::Wipeout;
        }
        let half_turns = (self.spun.abs() / PI).round() as i32;
        let flips = (self.flipped.abs() / TAU).round() as i32;
        let trick = (half_turns * self.spun.signum() as i32, flips * self.flipped.signum() as i32, self.used);
        let repeats = if trick == (0, 0, 0) { 0 } else { self.history.iter().filter(|&&h| h == trick).count() as u32 };
        self.history.push_back(trick);
        if self.history.len() > 10 {
            self.history.pop_front();
        }
        let points = points_of(self.acc) / (repeats + 1);
        let points = points - points % 10 + self.bonus;
        self.score += points;
        self.meter = (self.meter + self.acc / (repeats + 1) as f32).min(1.0);
        Landing::Clean(points, self.name(half_turns as u32 * 180, flips as u32))
    }

    /// The game's names: "540", "Backflip", "Indy", "SINFUL Indy", "Springer",
    /// joined, or "Air" for a plain jump; the last three grabs held.
    fn name(&self, degrees: u32, flips: u32) -> String {
        let mut parts = Vec::new();
        if degrees > 0 {
            parts.push(degrees.to_string());
        }
        if flips > 0 {
            let kind = if self.flipped > 0.0 { "Frontflip" } else { "Backflip" };
            parts.push(match flips {
                1 => kind.to_string(),
                2 => format!("Double {kind}"),
                3 => format!("Triple {kind}"),
                n => format!("{n}x {kind}"),
            });
        }
        let start = self.order.len().saturating_sub(3);
        parts.extend(self.order[start..].iter().map(|&id| NAMES[id].to_string()));
        if parts.is_empty() { "Air".into() } else { parts.join(" ") }
    }

    /// Takes meter for a step of boost; false (no boost) when it's empty.
    pub fn boost(&mut self, t: &TrickTuning, dt: f32) -> bool {
        if self.meter <= 0.0 {
            return false;
        }
        self.meter = (self.meter - t.boost_drain * dt).max(0.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Input, Tuning};
    use crate::collide::Builder;
    use glam::Vec3;

    fn flat() -> crate::collide::CollisionWorld {
        let mut b = Builder::default();
        let h = 50_000.0;
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(5000.0)
    }

    /// A fully charged ollie on flat ground: `crouch` is held for the second of
    /// charging, then `air(seconds up)` each step until the landing.
    fn jump(tricks: Tricks, crouch: TrickInput, air: impl Fn(f32) -> TrickInput) -> (Landing, Tricks, Board) {
        let (w, t, tt) = (flat(), Tuning::default(), TrickTuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        let mut tricks = tricks;
        let dt = 1.0 / 60.0;
        let charge = Input { jump: true, ..Input::default() };
        for _ in 0..60 {
            let ev = b.step(&charge, &w, &t, dt);
            tricks.step(&mut b, &ev, &crouch, &tt, dt);
        }
        for _ in 0..600 {
            let ev = b.step(&Input::default(), &w, &t, dt);
            let input = if b.grounded { TrickInput::default() } else { air(b.air_time) };
            if let Some(l) = tricks.step(&mut b, &ev, &input, &tt, dt) {
                return (l, tricks, b);
            }
        }
        panic!("never landed");
    }

    const RIGHT: TrickInput = TrickInput { spin: 1.0, flip: 0.0, grabs: 0, tweak: false };
    const DOWN: TrickInput = TrickInput { spin: 0.0, flip: -1.0, grabs: 0, tweak: false };

    #[test]
    fn a_clean_spin_scores_and_fills_the_meter() {
        let tt = TrickTuning::default();
        // Half a turn's worth of spinning once tricks start, with a grab.
        let (landing, tricks, _) = jump(Tricks::default(), TrickInput::default(), |up| {
            let spin = if up < tt.min_air + PI / tt.spin_rate { 1.0 } else { 0.0 };
            TrickInput { spin, grabs: R1, ..TrickInput::default() }
        });
        let Landing::Clean(points, name) = landing else { panic!("{landing:?}") };
        // R1 is Stalefish; a 180 is worth 500, the grab 200 and 400 a second held.
        assert_eq!(name, "180 Stalefish");
        assert!(points >= 700, "{points} points");
        assert!((tricks.meter - points as f32 / 10_000.0).abs() < 0.002, "meter {}", tricks.meter);
    }

    #[test]
    fn letting_go_turns_on_to_a_clean_landing() {
        // 0.7 of a half-turn, then let go: the rider finishes the 180.
        let tt = TrickTuning::default();
        let (landing, _, _) = jump(Tricks::default(), RIGHT, |up| if up < 0.7 * PI / tt.spin_rate { RIGHT } else { TrickInput::default() });
        assert_eq!(landing, Landing::Clean(500, "180".into()));
    }

    #[test]
    fn a_flip_needs_preparing_in_the_crouch() {
        let tt = TrickTuning::default();
        let flip_time = TAU / tt.flip_rate;
        // Prepared: the flip starts at takeoff and there's time for a whole one.
        let (landing, _, _) = jump(Tricks::default(), DOWN, |up| if up < flip_time { DOWN } else { TrickInput::default() });
        assert_eq!(landing, Landing::Clean(1800, "Backflip".into()));
        // Picked up in the air, it starts too late and turns back.
        let (landing, _, _) = jump(Tricks::default(), TrickInput::default(), |_| DOWN);
        assert!(matches!(landing, Landing::Wipeout | Landing::Clean(0, _)), "{landing:?}");
    }

    #[test]
    fn landing_sideways_is_a_wipeout() {
        let (w, tt) = (flat(), TrickTuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        let mut tricks = Tricks { spin: std::f32::consts::FRAC_PI_2, spun: std::f32::consts::FRAC_PI_2, ..Tricks::default() };
        let ev = Events { landed: Some(300.0), ..Events::default() };
        assert_eq!(tricks.step(&mut b, &ev, &RIGHT, &tt, 1.0 / 60.0), Some(Landing::Wipeout));
        assert_eq!(tricks.score, 0);
        assert!(b.speed() < 1000.0, "kept {}", b.speed());
    }

    #[test]
    fn an_uber_needs_a_full_meter_and_big_air() {
        let tweak = TrickInput { grabs: R1, tweak: true, ..TrickInput::default() };
        // Not full: the tweaked grab.
        let (landing, _, _) = jump(Tricks { meter: 0.9, ..Tricks::default() }, TrickInput::default(), |_| tweak);
        let Landing::Clean(_, name) = landing else { panic!("{landing:?}") };
        assert_eq!(name, "FILET O'Stalefish");
        // Full, but an ollie is too short to finish one.
        let (landing, _, _) = jump(Tricks { meter: 1.0, ..Tricks::default() }, TrickInput::default(), |_| tweak);
        assert_eq!(landing, Landing::Wipeout);
    }

    #[test]
    fn the_same_trick_again_scores_less() {
        let mut tricks = Tricks::default();
        for expected in [500, 250, 160] {
            let (landing, after, _) = jump(tricks, RIGHT, |up| if up < 0.7 * PI / TrickTuning::default().spin_rate { RIGHT } else { TrickInput::default() });
            assert_eq!(landing, Landing::Clean(expected, "180".into()));
            tricks = after;
        }
    }

    #[test]
    fn milestones_pay_for_long_air() {
        let mut next = 0;
        assert_eq!(milestones(5.9, &AIR_MILESTONES, &mut next), 0);
        assert_eq!(milestones(8.1, &AIR_MILESTONES, &mut next), 10_000);
        assert_eq!(milestones(12.0, &AIR_MILESTONES, &mut next), 10_000);
        assert_eq!(grab_index(L1 | R2).map(|g| NAMES[GRAB_TRICKS[g]]), Some("Stiffy"));
    }

    #[test]
    fn boost_drains_the_meter() {
        let tt = TrickTuning::default();
        let mut tricks = Tricks { meter: 0.5, ..Tricks::default() };
        let mut boosted = 0;
        for _ in 0..600 {
            boosted += usize::from(tricks.boost(&tt, 1.0 / 60.0));
        }
        let expected = (0.5 / tt.boost_drain * 60.0).round() as usize;
        assert!(boosted.abs_diff(expected) <= 1, "{boosted} vs {expected}");
        assert_eq!(tricks.meter, 0.0);
    }
}
