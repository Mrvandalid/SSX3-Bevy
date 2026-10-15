//! The pad words (`docs/code/replays.md`, *The pad word*): each tick the
//! machine's controller (`machine+0xDE8` vtable `+0x0C`: the player's
//! `player_make_input` `0x127998`, the AI's `ai_make_input` `0x10A768`)
//! clears two words and writes **the fields of the rider's state**
//! (`rider_state`, `0x11FEE8`), and `rider_state_step` (`0x111728`) runs
//! that state with them: a state reads only its own fields. The replay
//! records and plays back the player's words (`replay_pad`, `0x26CEA0`).
//!
//! The port's riders keep their controls as [`Input`] and [`TrickInput`];
//! [`pack`] writes them as a state's word and [`unpack`] reads them back as
//! that state's step sees them, everything outside its fields cleared. A
//! value is (int)(v × 31) cut toward zero, its low six bits (two's
//! complement), read back × 1/31 ([`crate::fpu::pad_field`]).

use crate::board::{Board, Input};
use crate::trick::{L1, L2, R1, R2, TrickInput};

/// The two words (`+0x00`, `+0x04` of the controller's 16-byte input).
pub type Words = [u32; 2];

/// The rider's state (`machine+0xDE4`, `rider_state` `0x11FEE8`) as the
/// controllers switch on it, from the port's riding state (`uber`: in an
/// Uber grind, which the trick object keeps): 0 riding, 1 a board press, 2
/// crouching, 3 the wobble, 4 the fall, 5 the air, 6 the gate, 7 the grind
/// (on a rail, or let go by it with the state's step to come), 8 the crash,
/// 9 a reset, 10 the finish, 0xB a stall, 0xC an Uber grind.
pub fn rider_state(b: &Board, uber: bool) -> u8 {
    if b.gate.is_some() {
        6
    } else if b.reset.is_some() {
        9
    } else if b.crash.is_some() {
        8
    } else if b.finish.is_some() {
        10
    } else if b.stall.is_some() {
        0xB
    } else if uber {
        0xC
    } else if b.anim.wobble.is_some() {
        3
    } else if b.states.crouch_air {
        2
    } else if b.press != 0 {
        1
    } else if b.states.jump_held && (b.grounded || b.rail.is_some()) {
        2
    } else if b.rail.is_some() || b.rails.off.is_some() && !b.grounded && !b.fall.falling {
        7
    } else if b.fall.falling && b.fall.wait < 2 && !b.grounded {
        4
    } else if !b.grounded && !b.fall.falling {
        5
    } else {
        0
    }
}

/// A value's 6-bit field (`(int)(v × 31) & 0x3F`).
fn field(v: f32) -> u32 {
    (crate::fpu::mul(v, 31.0) as i32 as u32) & 0x3F
}

/// A 6-bit field read back (× 1/31, `gp−0x75F4`).
fn value(w: u32, at: u32) -> f32 {
    let f = (w >> at & 0x3F) as i32;
    crate::fpu::mul((if f >= 32 { f - 64 } else { f }) as f32, 0.032_258_064)
}

fn bit(on: bool, at: u32) -> u32 {
    u32::from(on) << at
}

/// The shoulder buttons of `Trick1`–`Trick15` (`data/config/input.map`),
/// in order: one, two, three and all four of L1, L2, R1, R2.
const GRABS: [u8; 15] = [L1, L2, R1, R2, L1 | L2, L1 | R1, L1 | R2, L2 | R1, L2 | R2, R1 | R2, L1 | L2 | R1, L1 | L2 | R2, L1 | R1 | R2, L2 | R1 | R2, L1 | L2 | R1 | R2];

/// `player_grab_index` (`0x1276F0`): the first `TrickN` true, 0–14, or −1.
fn grab_index(grabs: u8) -> u8 {
    GRABS.iter().position(|&g| g == grabs & 0xF).map_or(0xFF, |i| i as u8)
}

/// `0x127848`: the first of `UberGrind1`–`4` (L1, L2, R1, R2 alone) held,
/// 0–3, or −1.
fn uber_index(grabs: u8) -> u8 {
    [L1, L2, R1, R2].iter().position(|&g| g == grabs & 0xF).map_or(0xFF, |i| i as u8)
}

fn grabs_of(index: u8) -> u8 {
    GRABS.get(usize::from(index)).copied().unwrap_or(0)
}

fn uber_grabs(index: u8) -> u8 {
    [L1, L2, R1, R2].get(usize::from(index)).copied().unwrap_or(0)
}

/// The controls written as state `state`'s words (`player_make_input`'s
/// cases, the jump table at `0x457AA0`; the AI's controllers write the
/// same fields). `reset` is `ResetPath`. Where the port has one control for
/// two of the map's actions bound alike, it fills both: the stick's x
/// ([`Input::stick`]) for `PrewindTurn`, `RailBalance` and
/// `HandplantBalance`; the D-pad for `Spin`, `PrewindSpin` and `RailSpin`
/// and for `Flip` and `PrewindFlip`; Square pressed ([`Input::recover`])
/// for `WipeoutRecover` and `BoostPressed`. A control without the pad's
/// press (the AI's, which writes the press with the jump held) gives
/// `JumpPressed` as `JumpHeld`.
pub fn pack(state: u8, i: &Input, t: &TrickInput, reset: bool) -> Words {
    let pressed = i.jump_pressed.unwrap_or(i.jump);
    let (left, right) = t.attack_buttons();
    let r = bit(reset, 12);
    match state {
        0 => [
            r | bit(i.plant, 13) | bit(pressed, 14) | bit(i.jump, 15) | bit(i.recover, 16) | bit(i.boost, 17) | bit(left, 18) | bit(right, 19) | field(i.steer) << 20 | field(i.tuck) << 26,
            field(i.brake) | field(t.press[1]) << 6,
        ],
        1 => [
            r | bit(i.recover, 13) | bit(i.boost, 14) | bit(i.jump, 15) | bit(pressed, 16) | bit(t.ollie, 17) | field(i.steer) << 18 | field(i.stick()) << 24,
            field(t.press[1]) | field(t.press[0]) << 6,
        ],
        2 => [r | bit(i.jump, 13) | bit(i.boost, 14) | field(t.spin) << 15 | field(t.flip) << 21, field(i.stick()) | field(i.charge_turn.unwrap_or(0.0)) << 6],
        3 => [r | bit(i.recover, 13) | bit(i.boost, 14) | field(i.steer) << 15 | field(i.stick()) << 21, 0],
        4 => [r | bit(i.plant, 13) | bit(left, 14) | bit(right, 15) | u32::from(grab_index(t.grabs)) << 16 | field(i.steer) << 24, field(i.tuck)],
        5 => {
            let press = (i32::from(t.air_press) as u32) & 3;
            [
                r | bit(i.plant, 13) | bit(t.tweak, 14) | u32::from(grab_index(t.grabs)) << 16 | field(t.spin) << 24,
                field(t.flip) | field(t.adjust[1]) << 6 | field(t.adjust[0]) << 12 | press << 18,
            ]
        }
        6 => [field(i.tuck - i.brake) << 12, 0],
        7 => [
            r | bit(pressed, 13) | bit(i.jump, 14) | bit(i.recover, 15) | bit(i.boost, 16) | u32::from(uber_index(t.grabs)) << 17 | field(i.stick()) << 25,
            field(t.spin) | field(t.press[1]) << 6,
        ],
        8 => [r | bit(i.recover, 13), 0],
        10 => [field(i.steer) << 12, 0],
        0xB => [r | bit(i.plant, 13) | field(i.stick()) << 14, 0],
        0xC => [r | bit(i.recover, 13) | bit(i.boost, 14) | u32::from(uber_index(t.grabs)) << 15 | field(i.stick()) << 23, 0],
        _ => [0, 0],
    }
}

/// State `state`'s step's view of its words: its fields, everything else
/// clear (`on_rail`: crouching on a rail the crouch reads `RailBalance`,
/// off one `PrewindTurn`). [`Input::charge_turn`] holds the state's own
/// stick field where it has one; the gate's `GateAnticipate` comes back as
/// the crouch (above 0) or the brake. The third value is `ResetPath`.
pub fn unpack(state: u8, w: Words, on_rail: bool) -> (Input, TrickInput, bool) {
    let [a, b] = w;
    let on = |at: u32| a >> at & 1 != 0;
    // A state without `JumpPressed` or the attacks has them clear.
    let mut i = Input { jump_pressed: Some(false), ..Input::default() };
    let mut t = TrickInput { attack: Some([false; 2]), ..TrickInput::default() };
    let reset = !matches!(state, 6 | 10) && on(12);
    match state {
        0 => {
            (i.plant, i.jump_pressed, i.jump, i.boost) = (on(13), Some(on(14)), on(15), on(17));
            t.attack = Some([on(18), on(19)]);
            (i.steer, i.tuck, i.brake) = (value(a, 20), value(a, 26), value(b, 0));
            t.press[1] = value(b, 6);
        }
        1 => {
            (i.boost, i.jump, i.jump_pressed, t.ollie) = (on(14), on(15), Some(on(16)), on(17));
            (i.steer, i.charge_turn) = (value(a, 18), Some(value(a, 24)));
            t.press = [value(b, 6), value(b, 0)];
        }
        2 => {
            (i.jump, i.boost) = (on(13), on(14));
            (t.spin, t.flip) = (value(a, 15), value(a, 21));
            i.charge_turn = Some(if on_rail { value(b, 6) } else { value(b, 0) });
        }
        3 => (i.boost, i.steer, i.charge_turn) = (on(14), value(a, 15), Some(value(a, 21))),
        4 => {
            i.plant = on(13);
            t.attack = Some([on(14), on(15)]);
            t.grabs = grabs_of((a >> 16) as u8);
            (i.steer, i.tuck) = (value(a, 24), value(b, 0));
        }
        5 => {
            (i.plant, t.tweak) = (on(13), on(14));
            t.grabs = grabs_of((a >> 16) as u8);
            (t.spin, t.flip, t.adjust) = (value(a, 24), value(b, 0), [value(b, 12), value(b, 6)]);
            t.air_press = ((b >> 18 & 3) as i8) << 6 >> 6;
        }
        6 => {
            let g = value(a, 12);
            (i.tuck, i.brake) = (g.max(0.0), (-g).max(0.0));
        }
        7 => {
            (i.jump_pressed, i.jump, i.boost) = (Some(on(13)), on(14), on(16));
            t.grabs = uber_grabs((a >> 17) as u8);
            i.charge_turn = Some(value(a, 25));
            (t.spin, t.press[1]) = (value(b, 0), value(b, 6));
        }
        8 => i.recover = on(13),
        10 => i.steer = value(a, 12),
        0xB => (i.plant, i.charge_turn) = (on(13), Some(value(a, 14))),
        0xC => {
            i.boost = on(14);
            t.grabs = uber_grabs((a >> 15) as u8);
            i.charge_turn = Some(value(a, 23));
        }
        _ => {}
    }
    (i, t, reset)
}

/// The gate's `GateAnticipate` (state 6, bits 12–17) as its step reads it.
pub fn gate_stick(w: Words) -> f32 {
    value(w[0], 12)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_the_pads() {
        for v in [-1.0, -0.73, -0.5, -0.01, 0.0, 0.2, 0.5, 0.999, 1.0] {
            let i = Input { steer: v, tuck: v.abs(), brake: v.abs(), ..Input::default() };
            let (u, _, _) = unpack(0, pack(0, &i, &TrickInput::default(), false), false);
            assert_eq!(u.steer, crate::fpu::pad_field(v));
            assert_eq!(u.tuck, crate::fpu::pad_field(v.abs()));
            assert_eq!(u.brake, crate::fpu::pad_field(v.abs()));
        }
    }

    #[test]
    fn grabs_by_index() {
        for g in 0..16u8 {
            let t = TrickInput { grabs: g, ..TrickInput::default() };
            let (_, u, _) = unpack(5, pack(5, &Input::default(), &t, false), false);
            assert_eq!(u.grabs, g);
            let (_, u, _) = unpack(7, pack(7, &Input::default(), &t, false), false);
            assert_eq!(u.grabs, if g.count_ones() == 1 { g } else { 0 });
        }
        // None held: −1, the byte all ones.
        assert_eq!(pack(5, &Input::default(), &TrickInput::default(), false)[0] >> 16 & 0xFF, 0xFF);
    }

    #[test]
    fn air_press_and_reset() {
        for p in [-1i8, 0, 1] {
            let t = TrickInput { air_press: p, ..TrickInput::default() };
            assert_eq!(unpack(5, pack(5, &Input::default(), &t, true), false).1.air_press, p);
        }
        assert!(unpack(0, pack(0, &Input::default(), &TrickInput::default(), true), false).2);
        // The gate's and the finish's words have no `ResetPath`.
        assert!(!unpack(6, pack(6, &Input::default(), &TrickInput::default(), true), false).2);
        let g = unpack(6, pack(6, &Input { tuck: 0.2, brake: 0.9, ..Input::default() }, &TrickInput::default(), false), false).0;
        assert_eq!(g.brake, -crate::fpu::pad_field(-0.7));
    }
}
