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
//! the shoulder buttons grab, alone or together, and Circle tweaks the grab;
//! with a full meter a tweak is an Uber, which takes [`TrickTuning::uber_time`]
//! to finish. Let go and the rider turns on to the nearest clean landing, as
//! generously as the original does.
//!
//! Measured: a spin doesn't turn the physics. With the stick held from the
//! crouch through the air, the rider record's travel direction turned under
//! 2°/s (`docs/tuning/board.md`), so spins and flips only turn the drawn rider
//! and board. Everything in [`TrickTuning`] is a guess: the meter's address in
//! RAM wasn't pinned down.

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
    /// Points per half-turn of spin, per whole flip, per second of grab, extra
    /// per second of tweak, per extra grab in one jump, and for an Uber.
    pub spin_points: f32,
    pub flip_points: f32,
    pub grab_points: f32,
    pub tweak_points: f32,
    pub variety_points: f32,
    pub uber_points: f32,
    /// Points per second on a rail.
    pub rail_points: f32,
    /// Seconds an Uber takes; landing sooner is a wipeout.
    pub uber_time: f32,
    /// Meter gained per point (the meter runs 0 to 1).
    pub meter_per_point: f32,
    /// Meter boost uses per second.
    pub boost_drain: f32,
    /// Meter lost per second all the time (`rider_meter_tick`, drain mode 1).
    pub meter_decay: f32,
    /// Speed kept after a wipeout.
    pub wipeout_keep: f32,
}

impl Default for TrickTuning {
    /// Guesses; see the module docs.
    fn default() -> Self {
        TrickTuning {
            spin_rate: 9.5,
            flip_rate: 6.5,
            min_air: 0.4,
            clean_angle: 0.55,
            spin_points: 100.0,
            flip_points: 250.0,
            grab_points: 200.0,
            tweak_points: 200.0,
            variety_points: 150.0,
            uber_points: 1000.0,
            rail_points: 150.0,
            uber_time: 1.2,
            meter_per_point: 0.0015,
            // `rider_boost`: 0.0015068 of the meter per 60 Hz step.
            boost_drain: 0.090408,
            meter_decay: 0.005,
            wipeout_keep: 0.3,
        }
    }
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
    /// Circle: tweaks a grab, or with a full meter starts an Uber.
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
    /// Seconds of grab and of tweak this jump.
    pub grab: f32,
    pub tweak: f32,
    /// Bit `n` set: the button combination `n` was grabbed this jump.
    pub grabbed: u16,
    /// Seconds left of an Uber under way, and whether one ran this jump.
    pub uber: f32,
    pub ubered: bool,
    /// Rotation turned this jump, by axis (rad, signed).
    spun: f32,
    flipped: f32,
    /// Seconds on the current rail.
    pub rail: f32,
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
            let before = (self.spin, self.flip);
            self.spin = if active && held.0 != 0.0 { self.spin - held.0 * t.spin_rate * dt } else { settle(self.spin, PI, t.spin_rate * dt) };
            self.flip = if active && held.1 != 0.0 { self.flip + held.1 * t.flip_rate * dt } else { settle(self.flip, TAU, t.flip_rate * dt) };
            self.spun += self.spin - before.0;
            self.flipped += self.flip - before.1;
            let grabs = input.grabs & 15;
            if active && grabs != 0 {
                self.grab += dt;
                self.grabbed |= 1 << grabs;
                if input.tweak && !self.ubered && self.meter >= 1.0 {
                    self.ubered = true;
                    self.uber = t.uber_time;
                } else if input.tweak {
                    self.tweak += dt;
                }
            }
            self.uber = (self.uber - dt).max(0.0);
        }
        let mut landing = events.landed.map(|_| self.land(board, t));
        // A rail scores when it's left.
        let rail = if board.rail.is_some() { self.rail + dt } else { 0.0 };
        if board.rail.is_none() && self.rail > 0.0 {
            let points = (self.rail * t.rail_points).round() as u32;
            self.score += points;
            self.meter = (self.meter + points as f32 * t.meter_per_point).min(1.0);
            landing = Some(Landing::Clean(points, "Rail".into()));
        }
        if board.grounded {
            *self = Tricks { prep: self.prep, score: self.score, meter: self.meter, last: self.last.take(), rail, ..Tricks::default() };
        } else {
            self.rail = 0.0;
        }
        if landing.is_some() {
            self.last.clone_from(&landing);
        }
        landing
    }

    fn land(&mut self, board: &mut Board, t: &TrickTuning) -> Landing {
        let spin_error = (self.spin - (self.spin / PI).round() * PI).abs();
        let flip_error = (self.flip - (self.flip / TAU).round() * TAU).abs();
        if spin_error > t.clean_angle || flip_error > t.clean_angle || self.uber > 0.0 {
            board.vel *= t.wipeout_keep;
            // Off a rail, too.
            board.leave_rail();
            return Landing::Wipeout;
        }
        // Score what was turned, so turning back doesn't count twice.
        let half_turns = (self.spun.abs() / PI).round() as u32;
        let flips = (self.flipped.abs() / TAU).round() as u32;
        let points = half_turns as f32 * t.spin_points
            + flips as f32 * t.flip_points
            + self.grab * t.grab_points
            + self.tweak * t.tweak_points
            + self.grabbed.count_ones().saturating_sub(1) as f32 * t.variety_points
            + if self.ubered { t.uber_points } else { 0.0 };
        let points = points.round() as u32;
        self.score += points;
        self.meter = (self.meter + points as f32 * t.meter_per_point).min(1.0);
        Landing::Clean(points, self.name(half_turns * 180, flips))
    }

    /// "540", "Grab", "360 Backflip Tweaked Grab", "Uber 180", or "Air" for a
    /// plain jump. The game's own grab names aren't mapped to buttons yet.
    fn name(&self, degrees: u32, flips: u32) -> String {
        let mut parts = Vec::new();
        if self.ubered {
            parts.push("Uber".to_string());
        }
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
        if self.grab > 0.0 && !self.ubered {
            let grab = match (self.grabbed.count_ones() > 1, self.tweak > 0.0) {
                (true, _) => "Grab Combo",
                (false, true) => "Tweaked Grab",
                (false, false) => "Grab",
            };
            parts.push(grab.to_string());
        }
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
        assert_eq!(name, "180 Grab");
        assert!(points >= 100 && tricks.meter > 0.0, "{points} points, meter {}", tricks.meter);
    }

    #[test]
    fn letting_go_turns_on_to_a_clean_landing() {
        // 0.7 of a half-turn, then let go: the rider finishes the 180.
        let tt = TrickTuning::default();
        let (landing, _, _) = jump(Tricks::default(), RIGHT, |up| if up < 0.7 * PI / tt.spin_rate { RIGHT } else { TrickInput::default() });
        assert_eq!(landing, Landing::Clean(100, "180".into()));
    }

    #[test]
    fn a_flip_needs_preparing_in_the_crouch() {
        let tt = TrickTuning::default();
        let flip_time = TAU / tt.flip_rate;
        // Prepared: the flip starts at takeoff and there's time for a whole one.
        let (landing, _, _) = jump(Tricks::default(), DOWN, |up| if up < flip_time { DOWN } else { TrickInput::default() });
        assert_eq!(landing, Landing::Clean(250, "Backflip".into()));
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
        let tweak = TrickInput { grabs: L1 | R1, tweak: true, ..TrickInput::default() };
        // Not full: a tweaked grab.
        let (landing, _, _) = jump(Tricks { meter: 0.9, ..Tricks::default() }, TrickInput::default(), |_| tweak);
        let Landing::Clean(_, name) = landing else { panic!("{landing:?}") };
        assert_eq!(name, "Tweaked Grab");
        // Full, but an ollie is too short to finish one.
        let (landing, _, _) = jump(Tricks { meter: 1.0, ..Tricks::default() }, TrickInput::default(), |_| tweak);
        assert_eq!(landing, Landing::Wipeout);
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
