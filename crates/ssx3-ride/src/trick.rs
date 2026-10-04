//! Tricks on top of the board: spins and grabs in the air, scored at the
//! landing, filling the adrenaline meter that boost drains. PLAN.md §4,
//! Phase 4 step 3 (first cut).
//!
//! Measured: a spin doesn't turn the physics. With the stick held from the
//! crouch through the air, the rider record's travel direction turned under
//! 2°/s (`docs/tuning/board.md`), so the spin here only turns the drawn rider
//! and board. Everything in [`TrickTuning`] is a guess: the meter's address in
//! RAM wasn't pinned down.

use crate::board::{Board, Events};

#[derive(Debug, Clone, PartialEq)]
pub struct TrickTuning {
    /// Spin rate in the air at full stick (rad/s).
    pub spin_rate: f32,
    /// The board must leave the ground for this long (s) before tricks count.
    pub min_air: f32,
    /// A landing within this angle (rad) of a half-turn is clean.
    pub clean_angle: f32,
    /// Points per half-turn, and per second of grab.
    pub spin_points: f32,
    pub grab_points: f32,
    /// Meter gained per point (the meter runs 0 to 1).
    pub meter_per_point: f32,
    /// Meter boost uses per second.
    pub boost_drain: f32,
    /// Speed kept after a wipeout.
    pub wipeout_keep: f32,
}

impl Default for TrickTuning {
    /// Guesses; see the module docs.
    fn default() -> Self {
        TrickTuning {
            spin_rate: 9.5,
            min_air: 0.4,
            clean_angle: 0.55,
            spin_points: 100.0,
            grab_points: 200.0,
            meter_per_point: 0.0015,
            boost_drain: 0.4,
            wipeout_keep: 0.3,
        }
    }
}

/// The trick controls for a step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TrickInput {
    /// −1 to 1: the stick in the air spins (right is clockwise from above).
    pub spin: f32,
    /// A grab button is held.
    pub grab: bool,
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
    /// Seconds of grab this jump.
    pub grab: f32,
    pub score: u32,
    /// 0 to 1.
    pub meter: f32,
    pub last: Option<Landing>,
}

impl Tricks {
    /// Follows the board through a step and returns how a landing went, if it
    /// landed. Call after [`Board::step`] with that step's events.
    pub fn step(&mut self, board: &mut Board, events: &Events, input: &TrickInput, t: &TrickTuning, dt: f32) -> Option<Landing> {
        if !board.grounded && board.air_time >= t.min_air {
            self.spin += -input.spin.clamp(-1.0, 1.0) * t.spin_rate * dt;
            if input.grab {
                self.grab += dt;
            }
        }
        let landing = events.landed.map(|_| {
            let half_turns = (self.spin / std::f32::consts::PI).round();
            let error = (self.spin - half_turns * std::f32::consts::PI).abs();
            if error > t.clean_angle {
                board.vel *= t.wipeout_keep;
                Landing::Wipeout
            } else {
                let points = (half_turns.abs() * t.spin_points + self.grab * t.grab_points).round() as u32;
                self.score += points;
                self.meter = (self.meter + points as f32 * t.meter_per_point).min(1.0);
                Landing::Clean(points, name(half_turns.abs() as u32 * 180, self.grab > 0.0))
            }
        });
        if board.grounded {
            self.spin = 0.0;
            self.grab = 0.0;
        }
        if landing.is_some() {
            self.last.clone_from(&landing);
        }
        landing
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

/// "540", "Grab", "360 Grab", or "Air" for a plain jump.
fn name(degrees: u32, grab: bool) -> String {
    match (degrees, grab) {
        (0, false) => "Air".into(),
        (0, true) => "Grab".into(),
        (d, false) => d.to_string(),
        (d, true) => format!("{d} Grab"),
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

    /// Jumps with a charged ollie, spinning for `spin_time` seconds, and returns the landing.
    fn jump(spin_time: f32, grab: bool) -> (Landing, Tricks, Board) {
        let (w, t, tt) = (flat(), Tuning::default(), TrickTuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        let mut tricks = Tricks::default();
        let dt = 1.0 / 60.0;
        let crouch = Input { jump: true, ..Input::default() };
        for _ in 0..60 {
            let ev = b.step(&crouch, &w, &t, dt);
            tricks.step(&mut b, &ev, &TrickInput::default(), &tt, dt);
        }
        let mut spun = 0.0;
        for _ in 0..600 {
            let ev = b.step(&Input::default(), &w, &t, dt);
            let spinning = !b.grounded && b.air_time >= tt.min_air && spun < spin_time;
            if spinning {
                spun += dt;
            }
            let input = TrickInput { spin: if spinning { 1.0 } else { 0.0 }, grab };
            if let Some(l) = tricks.step(&mut b, &ev, &input, &tt, dt) {
                return (l, tricks, b);
            }
        }
        panic!("never landed");
    }

    #[test]
    fn a_clean_spin_scores_and_fills_the_meter() {
        let tt = TrickTuning::default();
        // Exactly half a turn's worth of spinning.
        let (landing, tricks, _) = jump(std::f32::consts::PI / tt.spin_rate, true);
        let Landing::Clean(points, name) = landing else { panic!("{landing:?}") };
        assert_eq!(name, "180 Grab");
        assert!(points >= 100 && tricks.meter > 0.0, "{points} points, meter {}", tricks.meter);
    }

    #[test]
    fn landing_sideways_is_a_wipeout() {
        let tt = TrickTuning::default();
        let (landing, tricks, b) = jump(std::f32::consts::FRAC_PI_2 / tt.spin_rate, false);
        assert_eq!(landing, Landing::Wipeout);
        assert_eq!(tricks.score, 0);
        assert!(b.speed() < 1000.0, "kept {}", b.speed());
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
