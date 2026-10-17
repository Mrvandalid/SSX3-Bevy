//! World Circuit's race events raced together (`docs/online.md`, *World
//! Circuit together*): the event's heats in sequence as the game runs them
//! (`gmhandler_heats_setup`: the qualifier, the semi-final, the final, the
//! first three of a heat going through), every player who is through in
//! the next heat, the game's AI riders filling the rest of the six slots.
//!
//! Two handlers, both the game's ([`RaceEvent`], handler 1 in World
//! Circuit's mode):
//!
//! - **the room's** ([`RoomEvent`], kept by the host): who rides each heat.
//!   Its seats are drawn as the game draws a solo player's
//!   (`gmhandler_seat_shuffle` from the race's generator, the first heat's
//!   slot 0 player as "the player"); after a heat, the first three by the
//!   heat's order go through, players and AI riders alike
//!   (`take_leaders`): the players through take the first slots, then the
//!   AI riders as the game seats the heat after the player (the semi-final:
//!   the qualifier's leaders, then its own three; the final: the event's
//!   rival, the semi-final's leaders, then its own two), six in all.
//! - **each player's own** ([`MyHeats`]), for its career: fed each heat's
//!   times with its own first (its slot's and slot 0's swapped), it decides
//!   exactly as a solo player's handler does: through or not, the race
//!   difficulty's drift, and once the final is run the event's place and
//!   result, which the career takes as a solo run's (`Career::heat_done`).

use ssx3_race::event::{Drift, RaceEvent, Seat};
use ssx3_rider::rand::Rand;

use crate::lobby::PeerKey;
use crate::msg::{HeatSpec, MAX_RACERS, RaceSpec};

/// The heats of a World Circuit race (the qualifier, the semi-final, the
/// final).
pub const HEATS: u8 = 3;
/// The first places of a heat that go through (`race_results`).
pub const THROUGH: usize = 3;

/// A slot as `gmhandler_seat_heat` makes it from a heat's seat value: a
/// character below 10 as itself, one of 10 and up an override worn over
/// the player's character.
fn slot_of(value: i32, seat: &Seat) -> (i32, i32) {
    if value < 10 { (value, 0) } else { (seat.character, value) }
}

/// The room's event ([module docs](self)).
#[derive(Debug, Clone)]
pub struct RoomEvent {
    /// The event (its index in the events table).
    pub event: u8,
    /// The heat being raced (1–3).
    pub heat: u8,
    /// The players in it, by slot.
    pub players: Vec<PeerKey>,
    /// The AI riders in the slots after them: character and override.
    pub ai: Vec<(i32, i32)>,
    /// The heats' seats as `gmhandler_seat_shuffle` dealt them.
    seats: [[i32; 6]; 3],
    seat: Seat,
    /// The AI's race difficulty (the host's career's).
    pub difficulty: Option<u8>,
}

impl RoomEvent {
    /// The event set up for its qualifier: the seats drawn from `rng` (the
    /// race's generator) for `seat`, the first heat's slot 0 player's.
    pub fn new(event: u8, players: Vec<PeerKey>, seat: Seat, rng: &mut Rand, difficulty: Option<u8>) -> RoomEvent {
        let mut h = RaceEvent::new(0);
        h.setup(&seat, rng);
        let n = players.len().min(MAX_RACERS);
        let ai = (1..6).map(|k| (h.characters[k], h.overrides[k])).take(MAX_RACERS - n).collect();
        RoomEvent { event, heat: 1, players, ai, seats: h.seats, seat, difficulty }
    }

    /// The heat's set-up as the race's start sends it.
    pub fn spec(&self) -> HeatSpec {
        HeatSpec {
            heat: self.heat,
            ai: self.ai.iter().map(|&(c, o)| (c as i8, o as i8)).collect(),
            difficulty: self.difficulty,
            deal: self.seats.map(|row| row.map(|c| c as i8)),
            seat: [self.seat.character as i8, self.seat.character_override as i8, self.seat.rival as i8],
        }
    }

    /// The room's handler taken over from a heat's start (`spec`, the
    /// heat's seats and set-up as the host sent them): what a new host
    /// goes on with when the host leaves during the event. None if `spec`
    /// isn't a World Circuit heat.
    pub fn of(event: u8, spec: &RaceSpec) -> Option<RoomEvent> {
        let c = spec.circuit.as_ref()?;
        let seat = Seat { character: i32::from(c.seat[0]), character_override: i32::from(c.seat[1]), rival: i32::from(c.seat[2]), difficulty: 1 };
        Some(RoomEvent {
            event,
            heat: c.heat,
            players: spec.seats.clone(),
            ai: c.ai.iter().map(|&(ch, o)| (i32::from(ch), i32::from(o))).collect(),
            seats: c.deal.map(|row| row.map(i32::from)),
            seat,
            difficulty: c.difficulty,
        })
    }

    /// A player who left and came back under a new peer id (`old` → `new`):
    /// its seat in the heats to come is its own again.
    pub fn rejoined(&mut self, old: PeerKey, new: PeerKey) -> bool {
        let mut found = false;
        for k in &mut self.players {
            if *k == old {
                (*k, found) = (new, true);
            }
        }
        found
    }

    /// The heat over, `order` its slots by place: the next heat seated
    /// (true), or the event over (the final run, or no player through).
    pub fn next(&mut self, order: &[usize]) -> bool {
        if self.heat >= HEATS {
            return false;
        }
        let n = self.players.len();
        let top = &order[..THROUGH.min(order.len())];
        let through: Vec<PeerKey> = top.iter().filter(|&&s| s < n).map(|&s| self.players[s]).collect();
        if through.is_empty() {
            return false;
        }
        // `take_leaders`: each AI leader's override if it has one, else its
        // character, seated again by `gmhandler_seat_heat`.
        let leaders = top.iter().filter(|&&s| s >= n).filter_map(|&s| self.ai.get(s - n)).map(|&(c, o)| slot_of(if o != 0 { o } else { c }, &self.seat));
        let seat = self.seat;
        let fresh = |row: usize, from: usize| self.seats[row][from..].iter().map(move |&c| slot_of(c, &seat)).collect::<Vec<_>>();
        let ai: Vec<(i32, i32)> = match self.heat {
            1 => leaders.chain(fresh(1, 3)).collect(),
            _ => std::iter::once((self.seat.rival, 0)).chain(leaders).chain(fresh(2, 4)).collect(),
        };
        self.ai = ai.into_iter().take(MAX_RACERS - through.len()).collect();
        self.players = through;
        self.heat += 1;
        true
    }
}

/// A heat's times by slot seen from slot `me`: its own first, slot 0's in
/// its place, the others where they are.
pub fn view(times: &[(i32, bool)], me: usize) -> Vec<(i32, bool)> {
    let mut v = times.to_vec();
    if me < v.len() {
        v.swap(0, me);
    }
    v
}

/// A player's own handler ([module docs](self)).
#[derive(Debug, Clone)]
pub struct MyHeats {
    pub handler: RaceEvent,
    seat: Seat,
    rng: Rand,
}

impl MyHeats {
    /// Set up for the qualifier (its seats aren't raced: the room's are).
    pub fn new(seat: Seat) -> MyHeats {
        let mut rng = Rand::seeded(1);
        let mut handler = RaceEvent::new(0);
        handler.setup(&seat, &mut rng);
        MyHeats { handler, seat, rng }
    }

    /// Set up for `heat` straight away: a player taking its seat back in a
    /// later heat after its game or its connection was lost (its handler
    /// gone with it). The handler's state that the heat's results read is
    /// the heat's own (the rows before it aren't read again), so this
    /// decides as the handler that ran the heats before would.
    pub fn at_heat(seat: Seat, heat: u8) -> MyHeats {
        let mut h = MyHeats::new(seat);
        if heat > 1 {
            h.handler.next = i32::from(heat.min(HEATS));
            h.handler.seated = [false, false];
            h.next_heat();
        }
        h
    }

    /// The heat being raced.
    pub fn heat(&self) -> i32 {
        self.handler.heat
    }

    /// A heat's results (`race_results`), `times` each slot's (ticks, DNF),
    /// `me` our slot: the race difficulty's drift.
    pub fn heat_over(&mut self, times: &[(i32, bool)], me: usize) -> Option<Drift> {
        self.handler.results(&view(times, me))
    }

    /// Through to another heat (not the final's end).
    pub fn through(&self) -> bool {
        self.handler.through == Some(true) && !self.handler.done
    }

    /// The next heat set up, as the game's next set-up does.
    pub fn next_heat(&mut self) {
        self.handler.setup(&self.seat, &mut self.rng);
    }

    /// The event decided (the final run): our place and result (ticks).
    pub fn done(&self) -> Option<(usize, i32)> {
        self.handler.done.then_some((self.handler.places[0], self.handler.results[0]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat() -> Seat {
        Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 }
    }

    /// Six slots' times, each slot's place as given (ticks: 3600 + 60 a
    /// place).
    fn times(places: [usize; 6]) -> Vec<(i32, bool)> {
        places.iter().map(|&p| (3600 + 60 * p as i32, false)).collect()
    }

    fn order(places: [usize; 6]) -> Vec<usize> {
        let mut o: Vec<usize> = (0..6).collect();
        o.sort_by_key(|&k| places[k]);
        o
    }

    /// One player: the room seats each heat exactly as the game's own
    /// handler seats a solo player's.
    #[test]
    fn alone_the_heats_are_the_games() {
        let (mut r1, mut r2) = (Rand::seeded(77), Rand::seeded(77));
        let mut room = RoomEvent::new(0, vec![1], seat(), &mut r1, None);
        let mut game = RaceEvent::new(0);
        game.setup(&seat(), &mut r2);
        let ai = |g: &RaceEvent| (1..6).map(|k| (g.characters[k], g.overrides[k])).collect::<Vec<_>>();
        assert_eq!(room.ai, ai(&game));
        for places in [[1, 0, 2, 3, 4, 5], [2, 3, 0, 1, 5, 4]] {
            game.results(&times(places));
            game.setup(&seat(), &mut r2);
            assert!(room.next(&order(places)));
            assert_eq!(room.ai, ai(&game), "heat {}", room.heat);
        }
        assert_eq!((room.heat, game.heat), (3, 3));
        assert_eq!(room.ai[0], (3, 0), "the final seats the rival first");
        assert!(!room.next(&order([0, 1, 2, 3, 4, 5])), "the final ends the event");
    }

    /// Two players: those in the first three go on, the AI leaders after
    /// them, six in all; none through ends the event.
    #[test]
    fn the_first_three_go_through() {
        let mut rng = Rand::seeded(5);
        let mut room = RoomEvent::new(0, vec![10, 20], seat(), &mut rng, Some(2));
        assert_eq!(room.ai.len(), 4);
        // Both through (first and third), an AI leader second.
        let leader = room.ai[1];
        assert!(room.next(&order([0, 2, 5, 1, 3, 4])));
        assert_eq!((room.heat, room.players.clone(), room.ai.len()), (2, vec![10, 20], 4));
        assert_eq!(room.ai[0], leader);
        // Only the second player through.
        assert!(room.next(&order([3, 0, 1, 2, 4, 5])));
        assert_eq!((room.heat, room.players.clone(), room.ai.len()), (3, vec![20], 5));
        assert_eq!(room.spec().difficulty, Some(2));
        let mut out = RoomEvent::new(0, vec![10, 20], seat(), &mut Rand::seeded(5), None);
        assert!(!out.next(&order([3, 4, 0, 1, 2, 5])), "no player through");
    }

    /// A player's handler: through each heat, the final's place and time;
    /// out of a heat, no more heats.
    #[test]
    fn a_players_handler_decides_as_a_solo_ones() {
        let mut me = MyHeats::new(seat());
        assert_eq!(me.heat(), 1);
        // Slot 2, second in the qualifier: the swap puts our time first.
        let t = times([0, 4, 1, 2, 3, 5]);
        assert_eq!(view(&t, 2)[0], t[2]);
        me.heat_over(&t, 2);
        assert!(me.through());
        me.next_heat();
        assert_eq!(me.heat(), 2);
        me.heat_over(&times([1, 2, 0, 3, 4, 5]), 2);
        me.next_heat();
        assert_eq!(me.heat(), 3);
        // The final: second.
        me.heat_over(&times([0, 2, 1, 3, 4, 5]), 2);
        assert!(!me.through());
        assert_eq!(me.done(), Some((1, 3660)));
        // Out of a qualifier: no further heat, a drift down.
        let mut out = MyHeats::new(seat());
        assert_eq!(out.heat_over(&times([0, 1, 2, 3, 4, 5]), 4), Some(Drift::Down));
        assert!(!out.through() && out.done().is_none());
    }

    /// The host leaving during an event: the next host takes the room's
    /// handler over from the heat's start, and seats the heats after it
    /// as the host would have.
    #[test]
    fn a_new_host_takes_the_room_over_from_the_heats_start() {
        let mut rng = Rand::seeded(9);
        let mut room = RoomEvent::new(1, vec![10, 20, 30], seat(), &mut rng, Some(1));
        let spec = |r: &RoomEvent| RaceSpec { seats: r.players.clone(), circuit: Some(r.spec()), ..Default::default() };
        let mut taken = RoomEvent::of(1, &spec(&room)).expect("a heat");
        assert_eq!(format!("{taken:?}"), format!("{room:?}"));
        let places = [0, 4, 1, 2, 3, 5];
        assert!(room.next(&order(places)));
        assert!(taken.next(&order(places)));
        assert_eq!(format!("{taken:?}"), format!("{room:?}"), "the semi-final seated alike");
        // A player through who came back under a new id keeps its seat.
        assert!(taken.rejoined(30, 31));
        assert_eq!(taken.players, vec![10, 31]);
        assert!(RoomEvent::of(1, &RaceSpec::default()).is_none());
    }

    /// A player taking its seat back in a later heat decides that heat as
    /// the handler that ran the heats before it.
    #[test]
    fn a_handler_set_up_at_a_later_heat_decides_as_one_that_ran_them() {
        for heat in [2u8, 3] {
            let mut ran = MyHeats::new(seat());
            for _ in 1..heat {
                ran.heat_over(&times([0, 1, 2, 3, 4, 5]), 0);
                ran.next_heat();
            }
            let mut back = MyHeats::at_heat(seat(), heat);
            assert_eq!((back.heat(), ran.heat()), (i32::from(heat), i32::from(heat)));
            for places in [[1, 0, 2, 3, 4, 5], [4, 0, 1, 2, 3, 5]] {
                let (mut a, mut b) = (ran.clone(), back.clone());
                let t = times(places);
                assert_eq!(a.heat_over(&t, 0), b.heat_over(&t, 0), "heat {heat} {places:?}");
                assert_eq!((a.through(), a.done()), (b.through(), b.done()));
            }
            back.heat_over(&times([0, 1, 2, 3, 4, 5]), 0);
            assert_eq!(back.done().is_some(), heat == 3);
        }
    }
}
