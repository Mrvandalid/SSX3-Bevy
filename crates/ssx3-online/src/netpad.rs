//! A player's pad for one tick of a race over the network: what its
//! machine's controller hands the rider (`ssx3_rider::board::Input`, the
//! tricks' `ssx3_rider::trick::TrickInput` and the reset button), carried
//! exactly (the analogue values as their bits), so each machine packs the
//! same pad words from it (`ssx3_rider::pad_word::pack`, by the rider's
//! state as the tick finds it). The game's own online races sync the pad
//! the same way, quantised once and the same on both consoles
//! (`inputsync_pack`, `docs/code/network.md`).
//!
//! [`NetPad::default`] is no pad at all ([`NetPad::present`] false): the
//! input GGRS gives for a player gone, and what a machine sends while its
//! rider is held (before the countdown), so nothing is mispredicted there.

use serde::{Deserialize, Serialize};
use ssx3_rider::board::Input;
use ssx3_rider::trick::TrickInput;

/// One tick's pad ([module docs](self)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct NetPad {
    /// The analogue values' bits: steer, tuck, brake, the charge's turn,
    /// spin, flip, the air's adjust (2), the press (2).
    pub analog: [u32; 10],
    /// The buttons ([`bits`]).
    pub bits: u32,
    pub grabs: u8,
    pub air_press: i8,
}

/// The buttons' bits in [`NetPad::bits`].
pub mod bits {
    pub const JUMP: u32 = 1;
    pub const JUMP_PRESSED_GIVEN: u32 = 1 << 1;
    pub const JUMP_PRESSED: u32 = 1 << 2;
    pub const CHARGE_TURN_GIVEN: u32 = 1 << 3;
    pub const BOOST: u32 = 1 << 4;
    pub const RECOVER: u32 = 1 << 5;
    pub const PLANT: u32 = 1 << 6;
    pub const TWEAK: u32 = 1 << 7;
    pub const OLLIE: u32 = 1 << 8;
    pub const ATTACK_GIVEN: u32 = 1 << 9;
    pub const ATTACK_LEFT: u32 = 1 << 10;
    pub const ATTACK_RIGHT: u32 = 1 << 11;
    pub const RESET: u32 = 1 << 12;
    /// A pad at all: a player's (not the default, not a player gone).
    pub const PRESENT: u32 = 1 << 15;
}

impl NetPad {
    /// The controls a player's controller made this tick.
    pub fn of(i: &Input, t: &TrickInput, reset: bool) -> NetPad {
        let f = |v: f32| v.to_bits();
        let b = |on: bool, bit: u32| if on { bit } else { 0 };
        let mut bits = bits::PRESENT | b(i.jump, bits::JUMP) | b(i.boost, bits::BOOST) | b(i.recover, bits::RECOVER) | b(i.plant, bits::PLANT) | b(t.tweak, bits::TWEAK) | b(t.ollie, bits::OLLIE) | b(reset, bits::RESET);
        if let Some(p) = i.jump_pressed {
            bits |= bits::JUMP_PRESSED_GIVEN | b(p, bits::JUMP_PRESSED);
        }
        if i.charge_turn.is_some() {
            bits |= bits::CHARGE_TURN_GIVEN;
        }
        if let Some([l, r]) = t.attack {
            bits |= bits::ATTACK_GIVEN | b(l, bits::ATTACK_LEFT) | b(r, bits::ATTACK_RIGHT);
        }
        NetPad {
            analog: [f(i.steer), f(i.tuck), f(i.brake), f(i.charge_turn.unwrap_or(0.0)), f(t.spin), f(t.flip), f(t.adjust[0]), f(t.adjust[1]), f(t.press[0]), f(t.press[1])],
            bits,
            grabs: t.grabs,
            air_press: t.air_press,
        }
    }

    /// A player's pad at all ([module docs](self)).
    pub fn present(&self) -> bool {
        self.bits & bits::PRESENT != 0
    }

    /// The controls back, exactly as given to [`NetPad::of`]; no pad, none
    /// pressed.
    pub fn controls(&self) -> (Input, TrickInput, bool) {
        let a = self.analog.map(f32::from_bits);
        let on = |bit: u32| self.bits & bit != 0;
        let input = Input {
            steer: a[0],
            tuck: a[1],
            brake: a[2],
            jump: on(bits::JUMP),
            jump_pressed: on(bits::JUMP_PRESSED_GIVEN).then(|| on(bits::JUMP_PRESSED)),
            charge_turn: on(bits::CHARGE_TURN_GIVEN).then_some(a[3]),
            boost: on(bits::BOOST),
            recover: on(bits::RECOVER),
            plant: on(bits::PLANT),
        };
        let tricks = TrickInput {
            spin: a[4],
            flip: a[5],
            adjust: [a[6], a[7]],
            grabs: self.grabs,
            tweak: on(bits::TWEAK),
            press: [a[8], a[9]],
            ollie: on(bits::OLLIE),
            air_press: self.air_press,
            attack: on(bits::ATTACK_GIVEN).then(|| [on(bits::ATTACK_LEFT), on(bits::ATTACK_RIGHT)]),
        };
        (input, tricks, on(bits::RESET))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_come_back_exactly() {
        let i = Input { steer: -0.734_21, tuck: 1.0, brake: 0.25, jump: true, jump_pressed: Some(false), charge_turn: Some(0.1), boost: true, recover: false, plant: true };
        let t = TrickInput { spin: 1.0, flip: -1.0, adjust: [0.3, -0.7], grabs: 5, tweak: true, press: [0.0, -0.5], ollie: true, air_press: -1, attack: Some([true, false]) };
        let p = NetPad::of(&i, &t, true);
        assert!(p.present());
        let (i2, t2, r) = p.controls();
        assert_eq!((i2, r), (i, true));
        assert_eq!((t2.spin, t2.flip, t2.adjust, t2.grabs, t2.tweak, t2.press, t2.ollie, t2.air_press, t2.attack), (t.spin, t.flip, t.adjust, t.grabs, t.tweak, t.press, t.ollie, t.air_press, t.attack));
        let d = Input::default();
        let (i3, t3, r3) = NetPad::of(&d, &TrickInput::default(), false).controls();
        assert_eq!((i3, r3, t3.attack, t3.grabs), (d, false, None, 0));
        assert!(!NetPad::default().present());
    }

    #[test]
    fn a_pad_survives_the_wire() {
        let p = NetPad::of(&Input { steer: 0.5, ..Default::default() }, &TrickInput { grabs: 3, ..Default::default() }, false);
        let bytes = bincode::serialize(&p).unwrap();
        assert_eq!(bincode::deserialize::<NetPad>(&bytes).unwrap(), p);
    }
}
