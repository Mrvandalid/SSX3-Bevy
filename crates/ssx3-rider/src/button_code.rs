//! The button code (`docs/code/effects.md`, *The button code*): the
//! rider's state machine's last effect object (`+0xD20`, `fx_cheat_init`
//! `0x2F5F60`), which counts a human player's boost presses between rail
//! jumps. Entered (5, 1, 0, 4, 1, 0, 3, 1, 0), the rider is held at trick
//! level 11 with a full meter and its speed and heading pulled
//! ([`step`]).

use crate::board::Board;
use crate::trick::Tricks;

/// The actions the riding code reports (`fx_cheat_report_action`,
/// `0x2F67F0`, into the flags byte `+0x07`): a boost press (`rider_boost`
/// with its press argument), a rail jump (`rider_rail_jump` with its
/// press argument) and a jump to a target (every `rider_jump_to_target`).
pub const BOOST: u8 = 0x10;
pub const RAIL_JUMP: u8 = 0x20;
pub const JUMP_TO_TARGET: u8 = 0x40;

/// The presses counted between rail jumps (`0x445A30`).
const CODE: [u8; 9] = [5, 1, 0, 4, 1, 0, 3, 1, 0];

/// The object's four bytes (`+0x04`–`+0x07`), all 0 as it is made and as
/// the switch-off clears them (`0x2F6218`); `machine_reset`'s reset of it
/// (`0x2F6210`) is empty, so a reset, a placing or a cinematic keeps them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ButtonCode {
    /// `+0x04`: 0 entering, 1 entered, −1 locked by a wrong count.
    pub state: i8,
    /// `+0x05`: the place in [`CODE`]; `+0x06`: the presses counted since
    /// the last rail jump.
    index: u8,
    count: u8,
    /// `+0x07`: bit 0 an action read last tick, bit 1 the toggle a jump to
    /// a target flips once entered, bits 4–6 the actions reported.
    flags: u8,
}

impl ButtonCode {
    /// `fx_cheat_report_action` (`0x2F67F0`).
    pub fn report(&mut self, action: u8) {
        self.flags |= action;
    }

    /// Entered (`+0x04` 1).
    pub fn entered(&self) -> bool {
        self.state == 1
    }

    /// `fx_cheat_read_code` (`0x2F6638`): the actions reported since the
    /// last read taken and cleared (`0x2F6860`, `0x2F6850`). None: bit 0
    /// cleared. Some, with bit 0 already set (an action the tick before),
    /// nothing; else bit 0 set and, entering, a boost press counted, or a
    /// rail jump checking the count against the code's next (a wrong one
    /// locks it; the ninth right one enters it); locked, a jump to a
    /// target unlocks it (all four bytes 0); entered, a rail jump and a
    /// jump to a target together switch it off (`switch_off`, gp+0xAE8, to
    /// 8), else a jump to a target flips the toggle.
    fn read(&mut self, switch_off: &mut i32) {
        let bits = self.flags & 0x70;
        self.flags &= 0x8F;
        if bits == 0 {
            self.flags &= !1;
            return;
        }
        if self.flags & 1 != 0 {
            return;
        }
        self.flags |= 1;
        match self.state {
            0 => {
                if bits & BOOST != 0 {
                    self.count = self.count.wrapping_add(1);
                } else if bits & RAIL_JUMP != 0 {
                    // The table read by the signed index byte.
                    if CODE.get(usize::from(self.index)).is_none_or(|&c| c != self.count) {
                        self.state = -1;
                        return;
                    }
                    self.index += 1;
                    self.count = 0;
                    if self.index == 9 {
                        (self.index, self.state, self.count) = (0, 1, 0);
                    }
                }
            }
            -1 => {
                if bits & JUMP_TO_TARGET != 0 {
                    *self = ButtonCode::default();
                }
            }
            1 => {
                if bits == RAIL_JUMP | JUMP_TO_TARGET {
                    *switch_off = 8;
                } else if bits & JUMP_TO_TARGET != 0 {
                    self.flags ^= 2;
                }
            }
            _ => {}
        }
    }
}

/// Its forward in the ground's plane must be longer than this
/// (`gp−0x38A0`) and the speed above `gp−0x389C` for the heading's pull.
const FORWARD_MIN: f32 = 0.001;
const SPEED_MIN: f32 = 0.0001;

/// `fx_cheat_step` (`0x2F6240`, the rider's effects, phase 11), for a
/// human player's rider (the movement object's `+0x4C` 0; an AI rider's
/// does nothing): first, while the switch-off (gp+0xAE8, shared by every
/// rider) is above 1, the code cleared (`0x2F6218`) and the count taken
/// down; the code read. (In a network game, `0x534530`, the state is put
/// back to 0; the port has none.) Entered: trick level 11, `+0x308` the
/// toggle, the meter full, the trick level's, trick boost's and speed
/// boost's timers 60 s, the meter's drain off (mode 0). Else `+0x308` 1,
/// and at level 11 the level, meter and timers cleared and the drain
/// mode 1. Then at level 11 with a boost (`+0x2FC`) its speed is pulled
/// toward `+0x30C` (by `+0x314`, below it and moving) and its velocity
/// toward the board's forward (`+0x3A0`, by `+0x310`), in the VU0's
/// arithmetic.
pub fn step(code: &mut ButtonCode, b: &mut Board, tricks: &mut Tricks, switch_off: &mut i32) {
    use crate::fpu::{add3, fadd, fsub, mul, scale3, vlen, vrsqrt, dot3};
    if *switch_off > 1 {
        *code = ButtonCode::default();
        *switch_off -= 1;
    }
    code.read(switch_off);
    if code.entered() {
        tricks.level = 11;
        b.boosts.lets_go = code.flags & 2 != 0;
        tricks.meter = 1.0;
        tricks.level_timer = 60.0;
        b.boosts.trick_boost = 60.0;
        b.boosts.speed_boost = 60.0;
        tricks.rules.drain = crate::rules::drain::FULL;
    } else {
        b.boosts.lets_go = true;
        if tricks.level != 11 {
            return;
        }
        tricks.level = 0;
        tricks.meter = 0.0;
        tricks.level_timer = 0.0;
        b.boosts.trick_boost = 0.0;
        b.boosts.speed_boost = 0.0;
        tricks.rules.drain = crate::rules::drain::RACE;
    }
    if tricks.level != 11 || b.boosts.boost <= 0.0 {
        return;
    }
    let mut speed = vlen(b.vel);
    if speed < b.boosts.boost_cap && speed != 0.0 {
        let dir = scale3(b.vel, vrsqrt(dot3(b.vel, b.vel)));
        let to = fadd(mul(b.boosts.boost_cap, b.boosts.boost_pull), mul(speed, fsub(1.0, b.boosts.boost_pull)));
        b.vel = scale3(dir, to);
        speed = vlen(b.vel);
    }
    if b.boosts.heading_pull != 0.0 && vlen(b.ground.fwd) > FORWARD_MIN && speed > SPEED_MIN {
        let fwd = scale3(b.ground.fwd, vrsqrt(dot3(b.ground.fwd, b.ground.fwd)));
        let dir = scale3(b.vel, vrsqrt(dot3(b.vel, b.vel)));
        b.vel = add3(scale3(fwd, mul(speed, b.boosts.heading_pull)), scale3(dir, mul(speed, fsub(1.0, b.boosts.heading_pull))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(code: &mut ButtonCode, actions: &[u8]) {
        let mut off = 0;
        for &a in actions {
            code.report(a);
            code.read(&mut off);
            // A tick without an action between, so each counts.
            code.read(&mut off);
        }
    }

    #[test]
    fn the_code_enters_after_its_nine_counts() {
        let mut code = ButtonCode::default();
        let mut seq = Vec::new();
        for &n in &CODE {
            seq.extend(std::iter::repeat_n(BOOST, usize::from(n)));
            seq.push(RAIL_JUMP);
        }
        feed(&mut code, &seq[..seq.len() - 1]);
        assert!(!code.entered());
        feed(&mut code, &[RAIL_JUMP]);
        assert!(code.entered());
    }

    #[test]
    fn a_wrong_count_locks_until_a_jump_to_a_target() {
        let mut code = ButtonCode::default();
        feed(&mut code, &[BOOST, RAIL_JUMP]);
        assert_eq!(code.state, -1);
        feed(&mut code, &[BOOST, RAIL_JUMP]);
        assert_eq!(code.state, -1);
        feed(&mut code, &[JUMP_TO_TARGET]);
        assert_eq!(code, ButtonCode::default());
    }

    #[test]
    fn entered_it_holds_level_eleven_and_pulls_the_speed() {
        use crate::collide::Builder;
        use glam::Vec3;
        let mut bl = Builder::default();
        let h = 10_000.0;
        bl.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = bl.build(2000.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let mut tricks = Tricks::default();
        let mut code = ButtonCode { state: 1, ..ButtonCode::default() };
        let mut off = 0;
        (b.vel, b.boosts.boost) = (Vec3::X * 2000.0, 1.0);
        step(&mut code, &mut b, &mut tricks, &mut off);
        assert_eq!((tricks.level, tricks.meter, tricks.level_timer, b.boosts.lets_go), (11, 1.0, 60.0, false));
        // 4000 × 0.015 + 2000 × 0.985.
        assert!((b.vel.length() - 2030.0).abs() < 0.5, "{:?}", b.vel);
        // A jump to a target flips the toggle: `+0x308` 1 again.
        code.report(JUMP_TO_TARGET);
        step(&mut code, &mut b, &mut tricks, &mut off);
        assert!(b.boosts.lets_go);
        // A rail jump and a jump to a target together switch it off over
        // the next ticks, and the level goes.
        step(&mut code, &mut b, &mut tricks, &mut off);
        code.report(JUMP_TO_TARGET | RAIL_JUMP);
        step(&mut code, &mut b, &mut tricks, &mut off);
        assert_eq!(off, 8);
        step(&mut code, &mut b, &mut tricks, &mut off);
        assert_eq!((code.entered(), tricks.level, off), (false, 0, 7));
    }

    #[test]
    fn actions_on_running_ticks_count_once() {
        let mut code = ButtonCode::default();
        let mut off = 0;
        for _ in 0..3 {
            code.report(BOOST);
            code.read(&mut off);
        }
        assert_eq!(code.count, 1);
    }
}
