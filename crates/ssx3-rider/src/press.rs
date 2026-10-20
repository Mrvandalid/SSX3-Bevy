//! Board presses (`docs/code/presses.md`): the nose or tail pressed on the
//! snow or a rail (state 1), its depth, the pivots around the pressed end
//! (butters) that swap the press to the other end, letting go, the ollie out
//! with a full crouch's kick (`OllieHeld`, R3), and the crash for holding it
//! fully pressed for over a second. The right stick presses (its vertical)
//! and pivots. It steps in the state step, before the board's physics
//! (`Tricks::press_input`).

use std::f32::consts::{FRAC_1_PI, PI, TAU};

use crate::board::Board;
use crate::lean::Smoothed;

/// The press state's phase (its `+0x00`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Phase {
    /// 0: pressing in (`press_in`, `0x130228`).
    In,
    /// 1: held (`press_hold`, `0x1303E0`).
    Hold,
    /// 2: off the snow mid-pivot, the pivot settling in the air
    /// (`press_air`, `0x12FFF8`).
    Air,
    /// 3: letting go (`press_out`, `0x1304E0`).
    Out,
}

/// What a step of the press did, for the tricks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    None,
    /// Fully in: the press starts scoring (`trick_press_start`).
    Scoring,
    /// A pivot finished, half a turn round (`trick_press_pivot`): the
    /// piece's kind is the end it was pressing before (`trick+0x28`), π
    /// more spin.
    Pivoted(u8),
    /// The press let go: its piece ends (`0x119A38`).
    Ended,
    /// Held fully pressed too long: a crash with this anim.
    Crash(u16),
    /// The ollie out (`press_ollie`): the pivot ended (scored, as
    /// [`Event::Pivoted`], if past half way), and the board kicks a full
    /// crouch's ollie.
    Ollie(Option<u8>),
}

/// A press under way (`Tricks::press`; the board keeps its end in
/// `Board::press`, `Rider+0x330`: 1 nose, 2 tail).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Press {
    /// Its depth, hold and pivot are the rider's smoothed records
    /// (`Board::smooth`'s `press_depth`, `press_hold`, `press_pivot`,
    /// `+0x268`, `+0x274`, `+0x280`; the pivot 0 the nose end, ±1 the tail
    /// end): the press's step aims them and they move after the state step
    /// (`Board::smooth_press_stall`), carried from one press to the next.
    pub phase: Phase,
    /// The anim on the rider's top layer, and seconds into it (for the
    /// switch anims 0x17/0x1F, which play out).
    pub anim: u16,
    pub anim_time: f32,
    /// Seconds pressing, fully pressed, and let go (`+0x04`, `+0x08`, `+0x0C`).
    time: f32,
    full: f32,
    idle: f32,
    /// `OllieHeld` seen held while holding the press (`+0x10`): let go, the
    /// ollie out; meanwhile the pivot settles.
    ollie: bool,
    /// This step's `press_depth` asked for the rider's press line
    /// (`speech_press_line`): the hold over 0.8 and its aim above half way.
    pub line: bool,
}

impl Press {
    /// Starts a press (`rider_board_press`): the nose for a positive press,
    /// else the tail.
    pub fn start(board: &mut Board, nose: bool) -> Self {
        board.press = if nose { 1 } else { 2 };
        board.air.press = 0;
        board.states.press_entered = true;
        board.smooth.press_depth.aim(1.0, 2.0 / 60.0);
        Press { phase: Phase::In, anim: if nose { 0x18 } else { 0x20 }, anim_time: 0.0, time: 0.0, full: 0.0, idle: 0.0, ollie: false, line: false }
    }

    /// Lands into a press (`air_touchdown` `0x13A5D4`, `rider_catch_rail`
    /// `0x106D9C`: a touchdown or a rail caught with `Rider+0x330` set,
    /// outside the press and crouch states): state 1 from its entry
    /// (`0x12FC60`: phase 0, its times and the ollie flag cleared), with
    /// the landing anim 0x1A (the nose, clip 331) or 0x22 (the tail, 340);
    /// phase 0 presses in from there as the stick holds.
    pub fn land(board: &mut Board, side: u8) -> Self {
        board.press = side;
        board.air.press = 0;
        let anim = if side == 1 { 0x1A } else { 0x22 };
        Press { phase: Phase::In, anim, anim_time: 0.0, time: 0.0, full: 0.0, idle: 0.0, ollie: false, line: false }
    }

    /// Whether the rider may press now: on the snow or a rail (not across
    /// one), on the snow only moving forward.
    pub fn may_start(board: &Board) -> bool {
        if board.crash.is_some() || !board.grounded || board.press != 0 {
            return false;
        }
        match board.rail {
            Some(g) => g.stance <= 2,
            None => board.vel.dot(board.heading) >= 0.0,
        }
    }

    /// A pivot under way (its anims 0x1D, 0x1E, 0x25, 0x26).
    pub fn pivoting(&self) -> bool {
        matches!(self.anim, 0x1D | 0x1E | 0x25 | 0x26)
    }

    fn nose(board: &Board) -> bool {
        board.press == 1
    }

    /// A step of the press state (`state_press`): `stick` the right stick
    /// (pivot, press), `ollie` the `OllieHeld` button.
    pub fn step(&mut self, board: &mut Board, stick: [f32; 2], ollie: bool, dt: f32) -> Event {
        let ticks = dt * 60.0;
        self.line = false;
        // The anim's time, as the last step's anim update left it: at the
        // controller's rate it started at (the press's anims set none of
        // their own; nothing changes the controller's meanwhile).
        self.anim_time = crate::fpu::add(self.anim_time, crate::fpu::mul(board.anim.rate, dt));
        let [pivot_x, press_y] = stick;
        // The lean's (or on a rail the balance's) reach.
        board.press_lean = if board.rail.is_some() { 0.5 } else { (0.5 - board.smooth.press_pivot.value.abs()).abs() };
        match self.phase {
            Phase::In => {
                if press_y != 0.0 || pivot_x.abs() >= 0.5 {
                    board.smooth.press_hold.aim(0.5, ticks / 60.0);
                    board.smooth.press_depth.aim(1.0, 2.0 * ticks / 60.0);
                    if board.smooth.press_depth.value == 1.0 {
                        self.phase = Phase::Hold;
                        let nose = Self::nose(board);
                        self.set_anim(if nose { 0x1C } else { 0x24 });
                        board.smooth.press_pivot = Smoothed { value: if nose { 0.0 } else { 1.0 }, target: if nose { 0.0 } else { 1.0 }, rate: 0.0 };
                        return Event::Scoring;
                    }
                } else {
                    self.let_go(board);
                }
                Event::None
            }
            Phase::Hold => self.holding(board, stick, ollie, dt),
            // Settling off the snow runs as [`Press::air_step`]; back on the
            // snow (or a rail) unsettled, holding again (`0x1304D0`), the
            // pivot's anim and value where they got to.
            Phase::Air => {
                self.phase = Phase::Hold;
                Event::None
            }
            Phase::Out => {
                let releasing = matches!(self.anim, 0x19 | 0x21);
                if !releasing || board.smooth.press_depth.value <= 0.0 {
                    board.press = 0;
                    return Event::Ended;
                }
                // Pressed again meanwhile (past half way, the end being let
                // go): it presses in again.
                if (press_y < -0.5 && self.anim == 0x21) || (press_y > 0.5 && self.anim == 0x19) {
                    let nose = press_y > 0.0;
                    board.press = if nose { 1 } else { 2 };
                    self.set_anim(if nose { 0x18 } else { 0x20 });
                    board.smooth.press_depth.aim(1.0, 2.0 * ticks / 60.0);
                    self.phase = Phase::In;
                }
                Event::None
            }
        }
    }

    fn set_anim(&mut self, anim: u16) {
        if anim != self.anim {
            self.anim = anim;
            self.anim_time = 0.0;
        }
    }

    /// Lets go: the depth aims at 0, the release anim (`press_out`).
    fn let_go(&mut self, board: &mut Board) {
        board.smooth.press_depth.aim(0.0, 2.0 / 60.0);
        self.phase = Phase::Out;
        self.set_anim(if board.press == 2 { 0x21 } else { 0x19 });
    }

    fn holding(&mut self, board: &mut Board, stick: [f32; 2], ollie: bool, dt: f32) -> Event {
        let ticks = dt * 60.0;
        let [pivot_x, press_y] = stick;
        // The switch anims play out (`press_switch`), back to the hold at
        // their end (end behaviour 9, in the anim update: the clip's length,
        // 14 or 15 frames, on the exact test); riding backwards, not
        // pivoting and without a ground spin, the stance switches and the
        // press changes ends.
        if matches!(self.anim, 0x17 | 0x1F) {
            let length = if self.anim == 0x17 { 14.0 / 30.0 } else { 15.0 / 30.0 };
            if self.anim_time < length {
                return Event::None;
            }
            self.set_anim(if board.press == 2 { 0x24 } else { 0x1C });
        }
        if !self.pivoting() && board.rail.is_none() && board.ground_spin == 0.0 && board.smooth.brake.value == 0.0 && board.vel.dot(board.heading) <= -111.111115 {
            // `rider_switch_stance` negates the pivot with the rest.
            board.turn_round();
            (board.smooth.press_pivot.value, board.smooth.press_pivot.target) = (-board.smooth.press_pivot.value, -board.smooth.press_pivot.target);
            if board.press == 1 {
                self.set_anim(0x17);
                board.press = 2;
            } else {
                self.set_anim(0x1F);
                board.press = 1;
            }
            return Event::None;
        }
        // The ollie out (`press_ollie`): `OllieHeld` held, then let go, ends
        // the pivot and the board kicks (the anim, 0x23 or 0x1B, by the
        // pivot before it ends).
        if ollie {
            self.ollie = true;
        }
        if self.ollie && !ollie {
            let tail = board.smooth.press_pivot.value.abs() > 0.5;
            let pivoted = match self.pivot_end(board) {
                Event::Pivoted(side) => Some(side),
                _ => None,
            };
            self.set_anim(if tail { 0x23 } else { 0x1B });
            return Event::Ollie(pivoted);
        }
        // The pivot (`press_pivot`); `OllieHeld` held stops it.
        let m = press_y.abs().max(pivot_x.abs());
        if m >= 0.1 && board.vel.dot(board.heading) >= 0.0 && !self.ollie {
            let x = if board.stance() { -pivot_x } else { pivot_x };
            // The stick's angle from the press axis, by the game's inline
            // atan2 (`fpu::atan2`).
            let theta = crate::fpu::atan2(x, press_y);
            let a = board.smooth.press_pivot.value * PI;
            let d = wrap(theta - a);
            if self.pivoting() || d.abs() < 0.47123894 {
                // Turned on by 2d a second, wrapped from the side it
                // crosses.
                let step = d * (1.0 / 60.0) * (2.0 * ticks);
                let to = if a < 0.0 && step > 0.0 {
                    wrap(a + step - TAU)
                } else if a > 0.0 && step < 0.0 {
                    wrap(a + step + TAU)
                } else {
                    wrap(a + step)
                };
                board.smooth.press_pivot.value = to * FRAC_1_PI;
            } else if board.smooth.press_pivot.value.abs() > 0.5 {
                board.smooth.press_pivot.value = if d > 0.0 { -0.85 } else { 0.85 };
            } else {
                board.smooth.press_pivot.value = if d < 0.0 { -0.15 } else { 0.15 };
            }
            board.smooth.press_pivot.aim(board.smooth.press_pivot.value, 0.0);
            let p = board.smooth.press_pivot.value;
            if (0.15..=0.85).contains(&p.abs()) {
                board.smooth.press_hold.aim(0.5, ticks / 60.0);
                let anim = match (board.press == 1, p > 0.0) {
                    (true, true) => 0x1D,
                    (true, false) => 0x1E,
                    (false, true) => 0x25,
                    (false, false) => 0x26,
                };
                if anim != self.anim {
                    if !self.pivoting() {
                        self.flip(board);
                    }
                    self.set_anim(anim);
                }
                return Event::None;
            }
        } else {
            // Settling to −1, 0 or 1 (`press_settle`).
            let p = board.smooth.press_pivot.value;
            let to = if p < -0.5 { -1.0 } else if p > 0.5 { 1.0 } else { 0.0 };
            board.smooth.press_pivot.aim(to, 0.025 * ticks);
            if p.abs() > 0.2 && p.abs() < 0.8 {
                return Event::None;
            }
            if m < 0.1 {
                self.idle = 1.0;
            }
        }
        let event = self.pivot_end(board);
        // The depth and the over-press crash (`press_depth`).
        if let Some(crash) = self.depth_step(board, stick, dt) {
            return Event::Crash(crash);
        }
        // Letting go (`press_release`): at rest over half a second, or
        // pushed the other way, the hold aims at 0 and under half way lets
        // go; at 0 it lets go whatever the stick.
        if press_y == 0.0 && pivot_x.abs() < 0.5 {
            self.idle = crate::fpu::add(self.idle, ticks * (1.0 / 60.0));
        } else {
            self.idle = 0.0;
        }
        let other_way = (board.press == 2 && press_y > 0.8) || (board.press == 1 && press_y < -0.8);
        if self.idle > 0.5 || other_way {
            board.smooth.press_hold.aim(0.0, 2.0 * ticks / 60.0);
            if board.smooth.press_hold.value < 0.5 {
                self.let_go(board);
                return event;
            }
        }
        if board.smooth.press_hold.value == 0.0 {
            self.let_go(board);
        }
        event
    }

    /// Ended at once (`press_end_pivot`, `0x131348`, from a bump): the
    /// pivot settles (`press_settle`: aimed at −1, 0 or 1, no time passing)
    /// and a pivot under way ends ([`Press::pivot_end`]).
    pub fn end_pivot(&mut self, board: &mut Board) -> Event {
        let p = board.smooth.press_pivot.value;
        let to = if p < -0.5 { -1.0 } else if p > 0.5 { 1.0 } else { 0.0 };
        board.smooth.press_pivot.target = to;
        self.pivot_end(board)
    }

    /// A pivot ends (`press_pivot_end`): past half way it scores and the
    /// press is now the other end; short of it, it flips back.
    fn pivot_end(&mut self, board: &mut Board) -> Event {
        let (p, side) = (board.smooth.press_pivot.value.abs(), board.press);
        match self.anim {
            0x25 | 0x26 => {
                if p > 0.5 {
                    self.flip(board);
                    self.set_anim(0x24);
                    Event::None
                } else {
                    self.set_anim(0x1C);
                    board.press = 1;
                    Event::Pivoted(side)
                }
            }
            0x1D | 0x1E => {
                if p >= 0.5 {
                    self.set_anim(0x24);
                    board.press = 2;
                    Event::Pivoted(side)
                } else {
                    self.flip(board);
                    self.set_anim(0x1C);
                    Event::None
                }
            }
            _ => Event::None,
        }
    }

    /// `press_flip`: the stance flag toggles (the drawn rider turned round
    /// by it), grind stance 1 ↔ 2, the pivot negated.
    fn flip(&mut self, board: &mut Board) {
        board.switch = !board.switch;
        if let Some(g) = board.rail.as_mut() {
            g.stance = match g.stance {
                1 => 2,
                2 => 1,
                s => s,
            };
        }
        board.smooth.press_pivot.value = -board.smooth.press_pivot.value;
        board.smooth.press_pivot.target = -board.smooth.press_pivot.target;
    }

    /// `press_depth`: the hold follows the press stick, at a rate from the
    /// game's two curves; fully pressed for over a second, a crash.
    fn depth_step(&mut self, board: &mut Board, stick: [f32; 2], dt: f32) -> Option<u16> {
        let [pivot_x, press_y] = stick;
        // The timers summed as the EE sums them.
        self.time = crate::fpu::add(self.time, dt);
        self.full = if board.smooth.press_hold.value == 1.0 { crate::fpu::add(self.full, dt) } else { 0.0 };
        let push = if board.press == 2 { -press_y } else { press_y }.max(0.0);
        let target = if self.time <= 1.0 {
            push.min(self.time * 0.5 + 0.5)
        } else if push.max(pivot_x.abs()) > 0.5 {
            1.0
        } else {
            0.0
        };
        let crossing = (target <= 0.5 && board.smooth.press_hold.value > 0.5) || (target >= 0.5 && board.smooth.press_hold.value < 0.5);
        // Past the crossing's test, the line for a hold over 0.8 (as the
        // state step finds it, before this tick's smoothing).
        self.line = !crossing && board.smooth.press_hold.value > 0.8;
        let rate = if crossing {
            1.0
        } else {
            let h = board.smooth.press_hold.value;
            let blend = (self.time * 0.20000896).min(1.0);
            curve(&HOLD_RATE_EARLY, h) * (1.0 - blend) + curve(&HOLD_RATE_LATE, h) * blend
        };
        board.smooth.press_hold.aim(target, rate * dt);
        if self.full > 1.0 {
            Some(if board.press == 2 { 0x167 } else { 0x166 })
        } else {
            None
        }
    }
}

/// The hold's rate (/s) by the hold, early and late (`gp−0x1FDC`, `gp−0x1FD4`).
const HOLD_RATE_EARLY: [(f32, f32); 4] = [(0.0, 0.2), (0.4, 0.4), (0.6, 0.4), (1.0, 0.2)];
const HOLD_RATE_LATE: [(f32, f32); 4] = [(0.0, 0.3), (0.4, 1.2), (0.6, 1.2), (1.0, 0.3)];

fn curve(c: &[(f32, f32); 4], x: f32) -> f32 {
    crate::surface::Curve(*c).at(x)
}

/// An angle wrapped to ±π, as the game rounds it (by 1/2π, floored).
fn wrap(a: f32) -> f32 {
    a - (a * 0.159_154_94 + 0.5).floor() * TAU
}

/// A press anim's clip in `basic.afl` and how it plays: a clip at a time
/// (s; the in, out and pivot anims scrubbed by a value, the switches played
/// out), or three clips blended by a value (−1 to 1; the holds).
pub enum PressClip {
    At(usize, f32),
    Blend([usize; 3], f32),
}

impl Press {
    /// A step settling a pivot off the snow (`press_air`, phase 2): the
    /// pivot eases at 0.025 a tick to 0 in a tail pivot (0x25/0x26) or to
    /// ±1 in a nose pivot; settled (|p| ≤ 0.15, or ≥ 0.85) it scores, with
    /// the end it was pressing.
    pub fn air_step(&mut self, board: &mut Board, dt: f32) -> Event {
        let ticks = dt * 60.0;
        self.anim_time = crate::fpu::add(self.anim_time, crate::fpu::mul(board.anim.rate, dt));
        let p = board.smooth.press_pivot.value;
        let settled = if matches!(self.anim, 0x25 | 0x26) {
            board.smooth.press_pivot.aim(0.0, ticks * 0.025);
            p.abs() <= 0.15
        } else {
            board.smooth.press_pivot.aim(if p < 0.0 { -1.0 } else { 1.0 }, ticks * 0.025);
            p.abs() >= 0.85
        };
        if settled { Event::Pivoted(board.press) } else { Event::None }
    }

    /// The anim into the air from this press (`press_air`): out of the
    /// nose or tail (0x1B, 0x23), or after a pivot settles the air idle.
    pub fn air_anim(&self, board: &Board) -> u16 {
        if self.pivoting() {
            crate::air::anim::IDLE
        } else if board.press == 2 {
            crate::air::anim::PRESS_TAIL
        } else {
            crate::air::anim::PRESS_NOSE
        }
    }

    /// A scrubbed press clip's time by the rider's records as they stand
    /// (update kinds 14 and 13, `0x104728`, `0x1047F0`: the in clips by the
    /// depth, the out clips by 1 − depth, the pivots by |p| or 1 − |p|),
    /// which an instance of one fading out still follows; `None` for the
    /// press's other clips.
    pub fn scrub_time(clip: usize, board: &Board) -> Option<f32> {
        let p = board.smooth.press_pivot.value.abs().clamp(0.0, 1.0);
        let d = board.smooth.press_depth.value.clamp(0.0, 1.0);
        let (frames, v) = match clip {
            327 => (19, d),
            336 => (23, d),
            333 => (24, 1.0 - d),
            342 => (15, 1.0 - d),
            334 | 335 => (27, p),
            343 | 344 => (27, 1.0 - p),
            _ => return None,
        };
        Some(v * f32::from(frames - 1_u16) / 30.0)
    }

    /// The clip for the anim on the top layer (update kinds 13–15).
    pub fn clip(&self, board: &Board) -> PressClip {
        let (depth, hold, pivot) = (board.smooth.press_depth.value, board.smooth.press_hold.value, board.smooth.press_pivot.value);
        let p = pivot.abs().clamp(0.0, 1.0);
        let d = depth.clamp(0.0, 1.0);
        let scrub = |clip: usize, frames: u16, v: f32| PressClip::At(clip, v * f32::from(frames - 1) / 30.0);
        match self.anim {
            0x18 => scrub(327, 19, d),
            0x20 => scrub(336, 23, d),
            0x19 => scrub(333, 24, 1.0 - d),
            0x21 => scrub(342, 15, 1.0 - d),
            0x1C => PressClip::Blend([329, 328, 330], (2.0 * hold - 1.0).clamp(-1.0, 1.0)),
            0x24 => PressClip::Blend([339, 337, 338], (2.0 * hold - 1.0).clamp(-1.0, 1.0)),
            0x1D => scrub(334, 27, p),
            0x1E => scrub(335, 27, p),
            0x25 => scrub(343, 27, 1.0 - p),
            0x26 => scrub(344, 27, 1.0 - p),
            // Landed into (category 10, update kind 1: played once; pressed
            // in or let go before it ends).
            0x1A => PressClip::At(331, self.anim_time.min(24.0 / 30.0)),
            0x22 => PressClip::At(340, self.anim_time.min(21.0 / 30.0)),
            0x17 => PressClip::At(325, self.anim_time.min(14.0 / 30.0)),
            _ => PressClip::At(326, self.anim_time.min(15.0 / 30.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::Builder;
    use glam::Vec3;

    fn flat() -> crate::collide::CollisionWorld {
        let h = 100_000.0;
        let mut b = Builder::default();
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(2000.0)
    }

    /// A step of the press state, then the records' smoothing after it.
    fn tick(p: &mut Press, b: &mut Board, stick: [f32; 2], ollie: bool) -> Event {
        let e = p.step(b, stick, ollie, 1.0 / 60.0);
        b.smooth.in_press = true;
        b.smooth_press_stall();
        e
    }

    #[test]
    fn a_held_press_scores_and_letting_go_ends_it() {
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        assert!(Press::may_start(&b));
        let mut p = Press::start(&mut b, true);
        let mut events = Vec::new();
        for _ in 0..60 {
            events.push(tick(&mut p, &mut b, [0.0, 0.7], false));
        }
        assert!(events.contains(&Event::Scoring), "{p:?}");
        assert_eq!(p.phase, Phase::Hold);
        let mut ended = false;
        for _ in 0..240 {
            if tick(&mut p, &mut b, [0.0, 0.0], false) == Event::Ended {
                ended = true;
                break;
            }
        }
        assert!(ended && b.press == 0, "{p:?}");
    }

    #[test]
    fn a_press_started_soon_after_the_last_starts_from_its_remains() {
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut p = Press::start(&mut b, true);
        for _ in 0..40 {
            tick(&mut p, &mut b, [0.0, 0.7], false);
        }
        let (depth, hold) = (b.smooth.press_depth.value, b.smooth.press_hold.value);
        assert_eq!(depth, 1.0);
        // Left (`state_press_leave`): the hold at 0 at 1/60 a tick, the
        // depth at 0 at 1/30, moving on after the state.
        b.smooth.in_press = false;
        b.smooth_press_stall();
        let s = b.smooth.clone();
        assert_eq!((s.press_hold.target, s.press_depth.target, s.press_depth.rate), (0.0, 0.0, 1.0 / 30.0));
        assert!(s.press_hold.value < hold && s.press_depth.value < depth);
        b.press = 0;
        Press::start(&mut b, true);
        assert_eq!(b.smooth.press_depth.value, s.press_depth.value);
    }

    #[test]
    fn a_part_press_lets_go_once_its_hold_is_gone() {
        // After the first second a press stick short of half way aims the
        // hold at 0, and at 0 the press lets go though the stick is held.
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut p = Press::start(&mut b, true);
        let ended = (0..600).position(|_| tick(&mut p, &mut b, [0.0, 0.3], false) == Event::Ended);
        assert!(ended.is_some_and(|t| t > 60), "{ended:?} {p:?}");
    }

    #[test]
    fn the_ollie_button_held_and_let_go_ollies_out() {
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut p = Press::start(&mut b, true);
        for _ in 0..40 {
            tick(&mut p, &mut b, [0.0, 0.7], false);
        }
        assert_eq!(p.phase, Phase::Hold);
        assert_eq!(tick(&mut p, &mut b, [0.0, 0.7], true), Event::None);
        assert_eq!(tick(&mut p, &mut b, [0.0, 0.7], false), Event::Ollie(None));
        assert_eq!(p.anim, 0x1B);
    }

    #[test]
    fn a_tail_pivot_off_the_snow_settles_then_scores() {
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let mut p = Press::start(&mut b, false);
        (p.phase, p.anim) = (Phase::Air, 0x25);
        b.smooth.press_pivot = Smoothed { value: 0.6, target: 0.6, rate: 0.0 };
        // At 0.025 a tick from 0.6, past 0.15 on the 19th step's check.
        let at = (1..60).find(|_| { let e = p.air_step(&mut b, 1.0 / 60.0); b.smooth_press_stall(); e } == Event::Pivoted(2));
        assert_eq!(at, Some(20), "{p:?}");
    }

    #[test]
    fn holding_it_fully_pressed_crashes() {
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut p = Press::start(&mut b, false);
        let mut crash = None;
        for _ in 0..600 {
            if let Event::Crash(a) = tick(&mut p, &mut b, [0.0, -1.0], false) {
                crash = Some(a);
                break;
            }
        }
        assert_eq!(crash, Some(0x167));
    }

    #[test]
    fn a_pivot_half_way_round_presses_the_other_end() {
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut p = Press::start(&mut b, true);
        for _ in 0..40 {
            tick(&mut p, &mut b, [0.0, 0.5], false);
        }
        assert_eq!(p.phase, Phase::Hold);
        let flag = b.stance();
        // The stick swung round to the side and on to the back.
        let mut pivoted = false;
        for k in 0..240 {
            let a = (k as f32 / 60.0).min(1.0) * PI;
            if tick(&mut p, &mut b, [a.sin() * 0.9, a.cos() * 0.9], false) == Event::Pivoted(1) {
                pivoted = true;
                break;
            }
        }
        assert!(pivoted && b.press == 2, "{p:?}");
        assert_ne!(b.stance(), flag);
    }
}
