//! Pausing in the free ride together (`docs/online.md`, *Pausing in the
//! free ride*): the game's pause stops its riders' ticks, which would leave
//! our rider frozen in the others' view. In a room, riding free, a pause
//! (the pause menu, the online map, the settings overlay, photo mode) lets
//! the free ride tick on with our rider driven by [`paused_controls`]: the
//! brake held and nothing else, so it slows to a stop and stands as a
//! braking rider does. Our status says so ([`crate::msg::Message::Status`]'s
//! `paused`): the others mark its name tag, and nobody bumps it
//! ([`crate::bump::may_bump`]).

use ssx3_rider::board::Input;
use ssx3_rider::trick::TrickInput;

/// The controls of a paused rider: the brake fully on, no steering,
/// crouch, jump, boost, plant, trick or attack. Packed for the rider's
/// state (`ssx3_rider::pad_word::pack`) it is the brake alone while riding
/// (the state with a brake field) and nothing in the air, a grind, a
/// wobble or a crash (their states have none: the rider carries on as
/// with the pad let go, and brakes once it is riding again).
pub fn paused_controls() -> (Input, TrickInput) {
    (Input { brake: 1.0, ..Input::default() }, TrickInput::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_rider::pad_word::{pack, unpack};

    #[test]
    fn a_paused_rider_holds_the_brake_and_nothing_else() {
        let (i, t) = paused_controls();
        // Riding (state 0): the brake's field alone.
        let words = pack(0, &i, &t, false);
        assert_eq!(words[0], 0, "no button, steer or crouch");
        let (back, tricks, reset) = unpack(0, words, false);
        assert!((back.brake - 1.0).abs() < 1e-6, "the brake full on: {}", back.brake);
        assert_eq!((back.steer, back.tuck, back.jump, back.boost, back.plant), (0.0, 0.0, false, false, false));
        assert_eq!(tricks.press, [0.0; 2]);
        assert!(!reset);
        // In the air, on a rail, in a wobble, a fall or a crash: the pad
        // let go.
        let neutral = (Input::default(), TrickInput::default());
        for state in [3, 4, 5, 7, 8, 0xB, 0xC] {
            assert_eq!(pack(state, &i, &t, false), pack(state, &neutral.0, &neutral.1, false), "state {state}");
        }
    }
}
