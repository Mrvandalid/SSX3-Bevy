//! Multiplayer's race (`docs/code/multiplayer.md`): two human players on
//! one console, split screen, and four AI riders.
//!
//! Handler 8 (`gmhandler_mp_setup`, `0x23AB60`, the handler Multiplayer's
//! races, time and points challenges, free ride and missions run) sets the
//! `GameModeMan` for four AI riders (`+0x10` 4, `+0x14` 0: the AI on the
//! course are their difference, as in the other handlers), the final heat
//! alone (`+0x00` = `+0x70` = `+0x74` = 3), the two players' characters
//! from their slots (`newplayer_slot_character`), and, when the handler was
//! just chosen (`+0x84`), seats the rest ([`seat`]).

use crate::event::shuffle;
use crate::rand::Rand;

/// The human players, in slots 0 and 1.
pub const PLAYERS: usize = 2;
/// The AI riders (`GameModeMan+0x10` less `+0x14`), in slots 2–5.
pub const AI: usize = 4;
/// The riders in a Multiplayer race.
pub const RIDERS: usize = PLAYERS + AI;

/// `gmhandler_mp_seat` (`0x23AF80`): the characters 0–9 shuffled with the
/// race's generator (`race_rng_shuffle`, 10 entries), then every one that
/// is neither player's written to the next slot from 2 on (its override
/// cleared), so slots 2–9 hold the eight others in the shuffled order. The
/// slots' characters, the players' in 0 and 1.
pub fn seat(players: [i32; 2], rng: &mut Rand) -> [i32; 10] {
    let mut list: [i32; 10] = std::array::from_fn(|k| k as i32);
    shuffle(&mut list, rng);
    let mut slots = [-1; 10];
    slots[..2].copy_from_slice(&players);
    let mut next = 2;
    for c in list {
        if c != players[0] && c != players[1] && next < 10 {
            slots[next] = c;
            next += 1;
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_others_fill_the_slots_in_the_shuffled_order() {
        let mut rng = Rand::seeded(7);
        let slots = seat([3, 5], &mut rng);
        assert_eq!(&slots[..2], &[3, 5]);
        let mut rest: Vec<i32> = slots[2..].to_vec();
        assert!(!rest.contains(&3) && !rest.contains(&5));
        rest.sort_unstable();
        assert_eq!(rest, vec![0, 1, 2, 4, 6, 7, 8, 9]);
        // The same draws as the shuffle alone.
        let mut again = Rand::seeded(7);
        let mut list: [i32; 10] = std::array::from_fn(|k| k as i32);
        shuffle(&mut list, &mut again);
        let order: Vec<i32> = list.into_iter().filter(|&c| c != 3 && c != 5).collect();
        assert_eq!(&slots[2..], &order[..]);
    }

    #[test]
    fn the_same_character_for_both_players_leaves_nine() {
        let slots = seat([4, 4], &mut Rand::seeded(1));
        assert!(slots[2..].iter().all(|&c| c != 4 && c >= 0));
    }
}
