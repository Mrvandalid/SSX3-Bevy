//! The rider's rotation in the air, as the game's air state turns it
//! (`state_air_input`, `0x133308`; `docs/code/tricks.md`, *Spins and flips*):
//! a press of the D-pad starts a spin by half turns or a flip by whole turns,
//! holding it on extends the rotation, letting go finishes it, and the stick
//! adds an adjustment of up to 100°. The prewind charged in the crouch
//! (`state_crouch_input`, `0x12E9B8`) starts the rotation at the takeoff,
//! faster the longer it was held.
//!
//! The rotation is drawn only (the physics doesn't turn); the landing bakes
//! the spin into the board's heading, as the air state's exit does
//! (`0x134CB0`).

use std::f32::consts::{FRAC_PI_4, PI, TAU};

use crate::lean::approach;
use crate::surface::STAT;

/// Spin and flip speeds (rad/s) of a rotation started in the air.
const SPIN_SPEED: f32 = 4.49966;
const FLIP_SPEED: f32 = 2.99977;
/// Each half turn of spin beyond a whole one, and each flip beyond the first,
/// slows the rotation by these, down to [`SLOWEST`].
const SPIN_SLOWING: f32 = 0.799952;
const FLIP_SLOWING: f32 = 0.639923;
const SLOWEST: f32 = 2.99956;
/// From the takeoff (`0x133128`): the prewind's size × this, at least
/// [`SPIN_SPEED`]; a flip turns at two thirds of it.
const PREWIND_SPEED: f32 = 7.00038;
const PREWIND_FLIP: f32 = 0.666667;
/// Pressing against the rotation slows it to this (rad/s), less with the stat.
const AGAINST: f32 = 2.00013;
/// Let go (and nothing else held), a rotation finishes at least this fast:
/// 7.5 rad/s near its end, 5 a whole turn away.
const FINISH_NEAR: f32 = 7.50027;
const FINISH_FAR: f32 = 4.99999;
/// A rotation has started once it's turned 5° from its start.
const STARTED: f32 = 0.0872665;
/// Holding the direction this long (s) adds a rotation on the other axis.
const ADD_AFTER: f32 = 0.2;
/// Let go this long (s), a rotation settles on the nearest whole step within 45°.
const SETTLE_AFTER: f32 = 0.3;
/// The stick's adjustment: up to 100° either way, a forward flip to 45°.
const ADJUST: f32 = 1.74533;
/// The stick's dead zone.
const STICK_DEAD: f32 = 0.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Started, within 5° of the start: let go now and it turns back.
    Starting,
    /// Turning; holding the direction on extends it.
    Turning,
    /// Let go: finishing on the target.
    Settling,
    /// No rotation under way.
    #[default]
    Idle,
}

/// The air controls: the D-pad's spin (right positive) and flip (up
/// positive, a front flip), and the stick's adjustment (`AirAdjRotLR`,
/// `AirAdjRotFB`), each −1 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AirControls {
    pub spin: f32,
    pub flip: f32,
    pub adjust: [f32; 2],
}

/// The air state's rotation; arrays are [spin, flip], angles in radians.
#[derive(Clone, Debug, Default)]
pub struct Rotation {
    pub phase: Phase,
    /// The rotation under way: its target (spin by half turns, flip by whole
    /// ones) and how far it has turned (state `+0x14`/`+0x10`, `+0x1C`/`+0x18`).
    target: [f32; 2],
    angle: [f32; 2],
    /// Turned this jump by the rotations (`+0x20`, `+0x24`); with the
    /// adjustment, the drawn rotation.
    turned: [f32; 2],
    /// The stick's adjustment (`+0x28`, `+0x2C`).
    pub adjust: [f32; 2],
    /// The rotation under way's whole turn with the adjustment's part, which
    /// the trick scores (`+0x30`, `+0x34`).
    pub piece: [f32; 2],
    /// Its speed (`+0x38`, `+0x3C`), and the rate it turns at this step
    /// (`Rider+0x2DC`, `+0x2E0`).
    speed: [f32; 2],
    pub rate: [f32; 2],
    /// How long each direction has been held, and how long since the D-pad
    /// was let go (`+0x48`, `+0x4C`, `+0x54`).
    held: [f32; 2],
    idle: f32,
    /// The state's sub-state (`+0x00`): after a prewound takeoff the stick
    /// drives the rotation as the D-pad does, until it's let go a while;
    /// grabbing; or neither. (The game's late spin, a button the control map
    /// never sets, isn't transcribed.)
    stick_turns: bool,
}

impl Rotation {
    /// The rotation at the takeoff from the crouch's prewind (`0x133128`):
    /// with one, the rotation starts at once, its speed growing with it.
    pub fn takeoff(prewind: [f32; 2]) -> Self {
        let mut r = Rotation { speed: [SPIN_SPEED; 2], ..Rotation::default() };
        if prewind == [0.0; 2] {
            return r;
        }
        r.phase = Phase::Starting;
        r.stick_turns = true;
        let size = prewind[0].abs().max(prewind[1].abs());
        if prewind[0] != 0.0 {
            r.speed[0] = SPIN_SPEED.max(size * PREWIND_SPEED);
            r.rate[0] = r.speed[0];
        }
        if prewind[1] != 0.0 {
            r.speed[1] = SPIN_SPEED.max(size * PREWIND_SPEED) * PREWIND_FLIP;
            r.rate[1] = r.speed[1];
        }
        r.start(prewind);
        r
    }

    /// The drawn rotation: turned and adjusted. The game draws the spin about
    /// the board's up, clockwise from above for a positive one, and the flip
    /// about its side (`0x134DD0`).
    pub fn drawn(&self) -> [f32; 2] {
        [self.turned[0] + self.adjust[0], self.turned[1] + self.adjust[1]]
    }

    /// By axis, the time (s) to finish the step under way and to turn one
    /// more, at the rotation's speed with the stat (`0x135CB0`, `0x135DB0`;
    /// halved while `Rider+0x2EC` runs).
    pub fn times(&self) -> [(f32, f32); 2] {
        let fast = STAT * 0.500259 + 1.0;
        [(0, PI), (1, TAU)].map(|(i, step)| {
            let mut left = (self.angle[i] - self.target[i]).abs();
            if left > step {
                left -= step;
            }
            (left / self.speed[i] / fast, step / self.speed[i] / fast)
        })
    }

    /// A new rotation (`0x135B30`): a half turn of spin and a whole flip in
    /// the directions given, from wherever the adjustment had turned the rider.
    fn start(&mut self, direction: [f32; 2]) {
        for (i, step) in [(0, PI), (1, TAU)] {
            self.target[i] = if direction[i] > 0.0 {
                step
            } else if direction[i] < 0.0 {
                -step
            } else {
                0.0
            };
            self.angle[i] += self.adjust[i];
            self.turned[i] += self.adjust[i];
            self.adjust[i] = 0.0;
        }
    }

    /// One step. `grabbing` is a grab's anim playing, which keeps a new
    /// rotation from starting and the stick from adjusting. Returns whether
    /// a new rotation started (the trick counts it as a new piece).
    pub fn step(&mut self, c: &AirControls, grabbing: bool, dt: f32) -> bool {
        let tick = dt * 60.0;
        let mut input = [c.spin, c.flip];
        let mut stick = c.adjust;
        let mut started = false;
        if input != [0.0; 2] {
            self.stick_turns = false;
        }
        if self.stick_turns {
            if stick == [0.0; 2] && self.idle > SETTLE_AFTER {
                self.stick_turns = false;
            }
            for (d, v) in input.iter_mut().zip(stick) {
                if *d == 0.0 {
                    *d = v;
                }
            }
            stick = [0.0; 2];
        }
        if grabbing {
            stick = [0.0; 2];
        } else if self.phase == Phase::Idle && input != [0.0; 2] {
            input = snap8(input, 0.0);
            self.start(input);
            self.piece = [0.0; 2];
            self.speed = [SPIN_SPEED, FLIP_SPEED];
            self.rate = self.speed;
            self.phase = Phase::Starting;
            started = true;
        }

        match self.phase {
            Phase::Starting => {
                if self.target == [0.0; 2] {
                    input = [0.0; 2];
                    if self.angle == [0.0; 2] {
                        self.phase = Phase::Idle;
                    }
                } else if (self.angle[0] - self.target[0]).abs() >= PI - STARTED || (self.angle[1] - self.target[1]).abs() >= TAU - STARTED {
                    // Let go before it really started: it turns back.
                    if input == [0.0; 2] {
                        self.target = [0.0; 2];
                    }
                } else {
                    self.phase = Phase::Turning;
                }
            }
            Phase::Turning if input == [0.0; 2] => {
                // Let go: on to the target, or, once let go a while, to the
                // nearest whole step ahead within 45°.
                self.idle += dt;
                let mut nearest = self.target;
                for (i, step) in [(0, PI), (1, TAU)] {
                    if (nearest[i] - self.angle[i]).abs() > step {
                        nearest[i] += if nearest[i] < 0.0 { step } else { -step };
                    }
                }
                let within = if self.idle > SETTLE_AFTER {
                    self.target = nearest;
                    FRAC_PI_4
                } else {
                    0.0
                };
                if (nearest[0] - self.angle[0]).abs() <= within && (nearest[1] - self.angle[1]).abs() <= within {
                    self.phase = Phase::Settling;
                }
            }
            Phase::Turning => {
                // Held: near the target, the rotation extends by another step;
                // a direction held on the other axis adds a rotation there.
                self.idle = 0.0;
                for (held, d) in self.held.iter_mut().zip(input) {
                    *held = if d == 0.0 { 0.0 } else { *held + dt };
                }
                for (i, step, slowing) in [(0, PI, SPIN_SLOWING), (1, TAU, FLIP_SLOWING)] {
                    let t = self.target[i];
                    let after = if t == 0.0 { ADD_AFTER } else { 0.0 };
                    if (self.angle[i] - t).abs() <= FRAC_PI_4 && self.held[i] > after {
                        self.target[i] = if t != 0.0 {
                            t + step.copysign(t)
                        } else if input[i] >= 0.0 {
                            step
                        } else {
                            -step
                        };
                        if self.target[i].abs() > TAU {
                            self.speed[i] = (self.speed[i] * slowing).max(SLOWEST);
                        }
                    }
                }
            }
            Phase::Settling => {
                input = [0.0; 2];
                if self.angle == self.target {
                    self.angle = [0.0; 2];
                    self.target = [0.0; 2];
                    self.phase = Phase::Idle;
                } else if grabbing && self.angle[1] != self.target[1] && (self.angle[1] < 0.0 && stick[1] > 0.0 || self.angle[1] > 0.0 && stick[1] < 0.0) {
                    // The stick pushes the way the flip turns. (Not grabbing,
                    // the game checks here for a turn at a wall, `0x135BE0`.)
                    stick[1] = -stick[1];
                }
            }
            Phase::Idle => {}
        }

        // The rates: pressing against the rotation slows it; let go, it
        // finishes quicker, easing in over its last 45°. The rider's stat
        // speeds it up (× 2 more while `Rider+0x2EC` runs, which the port
        // doesn't have).
        let slow = 1.0 / (STAT * 0.349496 + 1.0);
        let fast = STAT * 0.500259 + 1.0;
        for i in 0..2 {
            let (t, a) = (self.target[i], self.angle[i]);
            self.rate[i] = if t == a {
                0.0
            } else if input[i] * t < 0.0 {
                self.speed[i].min(slow * AGAINST)
            } else {
                let mut rate = self.speed[i];
                if input[i] == 0.0 {
                    let left = (a - t).abs();
                    if input[1 - i] == 0.0 {
                        let x = left / TAU;
                        rate = rate.max(x * FINISH_FAR + (1.0 - x) * FINISH_NEAR);
                    }
                    let y = left / FRAC_PI_4;
                    if y <= 1.0 {
                        rate *= y * 0.8 + 0.2;
                    }
                }
                rate * fast
            };
        }

        // The stick's adjustment, then the rotation, each axis in turn. The
        // adjustment turns toward ±100° (or holds where it is), quickest far
        // from there, and carries the rotation with it.
        for v in &mut stick {
            if v.abs() < STICK_DEAD {
                *v = 0.0;
            }
        }
        for (i, push) in stick.into_iter().enumerate() {
            let before = self.angle[i];
            let goal = if push < 0.0 {
                -ADJUST
            } else if push > 0.0 {
                ADJUST
            } else {
                self.adjust[i]
            };
            let goal = if i == 1 && goal > 0.0 { goal.min(FRAC_PI_4) } else { goal };
            let near = ((goal - self.adjust[i]).abs() * 10.0 / ADJUST).clamp(0.1, 1.0);
            let adjust = approach(self.adjust[i], goal, (push.abs() * 0.5 + 0.5) * near * 0.05 * tick);
            let carried = self.angle[i] + adjust - self.adjust[i];
            if self.angle[i] < self.target[i] {
                self.angle[i] = carried.min(self.target[i]);
            } else if self.angle[i] > self.target[i] {
                self.angle[i] = carried.max(self.target[i]);
            }
            self.adjust[i] = adjust;
            let a = self.angle[i];
            self.angle[i] = approach(a, self.target[i], self.rate[i] * dt);
            self.turned[i] += self.angle[i] - a;
            self.piece[i] += self.angle[i] - before;
        }
        started
    }
}

/// The prewind (`Rider+0x2A4`, `+0x2B0`): while crouching, the D-pad's
/// spin and flip each aim at −1, 0 or 1 and close a twelfth of the gap per
/// 60 Hz step (`state_crouch_input`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Prewind(pub [f32; 2]);

impl Prewind {
    pub fn crouch(&mut self, spin: f32, flip: f32, dt: f32) {
        for (v, d) in self.0.iter_mut().zip([spin, flip]) {
            let target = if d < -0.2 {
                -1.0
            } else if d > 0.2 {
                1.0
            } else {
                0.0
            };
            *v = approach(*v, target, 5.0 * (target - *v).abs() * dt);
        }
    }

    /// At the jump: within 0.2 nothing, else snapped to the eight directions
    /// (`0x1158B8`); the air state's exit clears it.
    pub fn release(&mut self) -> [f32; 2] {
        snap8(std::mem::take(&mut self.0), 0.2)
    }
}

/// `0x1158B8`: each of (spin, flip) within `dead` of zero is zero; the pair
/// then points at the nearest of eight directions, keeping its length, each
/// held within ±1.
fn snap8(v: [f32; 2], dead: f32) -> [f32; 2] {
    let v = v.map(|x| if x.abs() <= dead { 0.0 } else { x });
    let len = v[0].hypot(v[1]);
    if len == 0.0 {
        return v;
    }
    let a = (v[1].atan2(v[0]) / FRAC_PI_4).round() * FRAC_PI_4;
    [a.cos(), a.sin()].map(|x| {
        let x = (x * len).clamp(-1.0, 1.0);
        if x.abs() < 0.001 { 0.0 } else { x }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Steps with `c` until `done` or `limit` seconds, returning the time taken.
    fn run(r: &mut Rotation, c: AirControls, limit: f32, done: impl Fn(&Rotation) -> bool) -> f32 {
        let mut t = 0.0;
        while t < limit && !done(r) {
            r.step(&c, false, DT);
            t += DT;
        }
        t
    }

    #[test]
    fn a_tap_turns_back_and_a_press_finishes_a_half_turn() {
        let right = AirControls { spin: 1.0, ..AirControls::default() };
        // Let go within the first 5°: back to the start.
        let mut r = Rotation::takeoff([0.0; 2]);
        r.step(&right, false, DT);
        run(&mut r, AirControls::default(), 2.0, |r| r.phase == Phase::Idle);
        assert_eq!(r.drawn()[0], 0.0);
        // Held a little longer: it finishes the 180.
        let mut r = Rotation::takeoff([0.0; 2]);
        run(&mut r, right, 0.2, |_| false);
        run(&mut r, AirControls::default(), 2.0, |r| r.phase == Phase::Idle);
        assert!((r.drawn()[0] - PI).abs() < 1e-4, "{:?}", r.drawn());
    }

    #[test]
    fn holding_on_extends_the_spin_and_a_long_one_slows() {
        let right = AirControls { spin: 1.0, ..AirControls::default() };
        let mut r = Rotation::takeoff([0.0; 2]);
        // At 4.5 rad/s × the stat, a 360 takes about 1.3 s.
        let t = run(&mut r, right, 3.0, |r| r.turned[0] >= TAU);
        assert!((1.25..1.45).contains(&t), "{t} s");
        let t = run(&mut r, right, 3.0, |r| r.turned[0] >= TAU + PI);
        assert!(t > PI / (SPIN_SPEED * 1.05), "the third half turn took {t} s");
        run(&mut r, AirControls::default(), 3.0, |r| r.phase == Phase::Idle);
        let half_turns = r.drawn()[0] / PI;
        assert!((half_turns - half_turns.round()).abs() < 1e-3 && half_turns >= 3.0, "{half_turns}");
    }

    #[test]
    fn a_full_prewind_starts_a_fast_flip_at_takeoff() {
        let mut p = Prewind::default();
        for _ in 0..60 {
            p.crouch(0.0, -1.0, DT);
        }
        let mut r = Rotation::takeoff(p.release());
        assert_eq!(p, Prewind::default());
        assert!(r.rate[1] > 4.6 && r.phase == Phase::Starting, "{:?}", r.rate);
        // Let go at once, it turns back; held through the takeoff (or the
        // stick held its way), it goes on.
        let mut back = r.clone();
        back.step(&AirControls::default(), false, DT);
        assert_eq!(back.target, [0.0; 2]);
        for _ in 0..3 {
            r.step(&AirControls { adjust: [0.0, -1.0], ..AirControls::default() }, false, DT);
        }
        let t = run(&mut r, AirControls::default(), 3.0, |r| r.phase == Phase::Idle);
        assert!((r.drawn()[1] + TAU).abs() < 1e-4 && t < 1.4, "{:?} after {t} s", r.drawn());
    }

    #[test]
    fn the_stick_adjusts_up_to_100_degrees_and_carries_the_spin() {
        let mut r = Rotation::takeoff([0.0; 2]);
        run(&mut r, AirControls { adjust: [1.0, 0.0], ..AirControls::default() }, 2.0, |_| false);
        assert!((r.adjust[0] - ADJUST).abs() < 1e-4, "{:?}", r.adjust);
        // A spin started from there counts the adjustment toward its half turn.
        r.step(&AirControls { spin: 1.0, ..AirControls::default() }, false, DT);
        run(&mut r, AirControls::default(), 2.0, |r| r.phase == Phase::Idle);
        assert!((r.drawn()[0] - PI).abs() < 1e-4, "{:?}", r.drawn());
        // Forward, a flip adjusts to 45° only.
        run(&mut r, AirControls { adjust: [0.0, 1.0], ..AirControls::default() }, 2.0, |_| false);
        assert!((r.adjust[1] - FRAC_PI_4).abs() < 1e-4, "{:?}", r.adjust);
    }

    #[test]
    fn snapping_keeps_eight_directions() {
        assert_eq!(snap8([0.1, 0.9], 0.2), [0.0, 0.9]);
        let d = snap8([0.7, 0.6], 0.0);
        assert!((d[0] - d[1]).abs() < 1e-6 && d[0] < 1.0, "{d:?}");
    }
}
