//! The trick events' handler (the `GameModeMan`'s handler 0, vtable
//! `0x47C9F0`; `docs/code/events.md`): who is on the course and whose
//! score is drawn from the table, the run's time limit, the AI's scores,
//! and the results as each rider finishes (`score_results`). Plain data:
//! the game crate keeps one per trick event and reads its results.

use crate::rand::Rand;

/// The kinds (the set-up's `+0x48`, `0x535610`; names at `0x43E3CC`).
pub mod kind {
    pub const RACE: u8 = 0;
    pub const SLOPE_STYLE: u8 = 1;
    pub const BIG_AIR: u8 = 2;
    pub const HALF_PIPE: u8 = 3;
    pub const FREE_RIDE: u8 = 4;
}

/// Whether a track path's finish event (type 1) finishes a rider
/// (`rider_track_event`, `0x10E5D8`): the kind byte (`0x535610`) a race or
/// a trick event (0–3), a challenge (5, 6) with the `GameModeMan`'s `+0x98`
/// (`heats_on`), the event record's id (its first word, the event's index)
/// 1 or 5–13, or the set-up's mode (`0x535611`) not World Circuit. So World
/// Circuit's free ride finishes at the line only on events 1 and 5–13: not
/// on the back country's (14–16), nor on events 0 and 2–4.
pub fn finishes_at_line(kind: u8, mode: u8, event: i32, heats_on: bool) -> bool {
    matches!(kind, 0..=3) || (matches!(kind, 5 | 6) && heats_on) || matches!(event, 1 | 5..=13) || mode != 0
}

/// The event types (the set-up's `+0x4A`, `0x535612`; `0x43E578`).
pub mod event_type {
    pub const RACE: u8 = 0;
    pub const SLOPE_STYLE: u8 = 1;
    pub const HALF_PIPE: u8 = 2;
    pub const BIG_AIR: u8 = 3;
}

/// A record of the trick events' table (`0x440738`, 30 of 16 bytes): the
/// event, the heat (1–3), the five AI riders' scores ÷ 100 (the best
/// first) and the run's time limit in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HeatRecord {
    pub event: i16,
    pub heat: i16,
    pub scores: [i16; 5],
    pub seconds: i16,
}

/// The table's address and its records.
pub const HEAT_TABLE: u32 = 0x440738;
pub const HEAT_RECORDS: usize = 30;

/// The table read from the executable.
pub fn heat_records(exe: &ssx3_formats::elf::Image) -> Option<Vec<HeatRecord>> {
    let d = exe.fixed(HEAT_TABLE, HEAT_RECORDS * 16)?;
    let h = |r: &[u8], i: usize| i16::from_le_bytes([r[2 * i], r[2 * i + 1]]);
    Some(d.chunks_exact(16).map(|r| HeatRecord { event: h(r, 0), heat: h(r, 1), scores: std::array::from_fn(|k| h(r, 2 + k)), seconds: h(r, 7) }).collect())
}

/// `newrace_event_time` (`0x1454F8`) outside the peak challenges: the
/// record of the event and heat (heat 0 read as 1)'s limit in seconds;
/// none without one (the game then tries the event at gp−0x1F34, which
/// the port hasn't, then answers 0xFFFF).
pub fn event_time(table: &[HeatRecord], event: i32, heat: i32) -> Option<u16> {
    let heat = if heat == 0 { 1 } else { heat };
    table.iter().find(|r| i32::from(r.event) == event && i32::from(r.heat) == heat).map(|r| r.seconds as u16)
}

/// `newrace_ai_score` (`0x1453D0`): AI rider `k`'s score (0 the best) in
/// `heat` (0 read as 1) of `event`: the table's value × 100 × a factor
/// (1 for the best rider; for the others 0.9 at difficulty 0, 1.2 at 2,
/// else 1), cut toward zero; then that plus that × (a draw of the race's
/// generator, unsigned, mod 200, less 100) × 0.0005, cut toward zero;
/// less its remainder by 20. −1 when the table has no record.
pub fn ai_score(table: &[HeatRecord], event: i32, heat: i32, k: usize, difficulty: i32, rng: &mut Rand) -> i32 {
    let heat = if heat == 0 { 1 } else { heat };
    let Some(r) = table.iter().find(|r| i32::from(r.event) == event && i32::from(r.heat) == heat) else { return -1 };
    let factor = match (difficulty, k) {
        (_, 0) => 1.0,
        (0, _) => 0.9,
        (2, _) => 1.2,
        _ => 1.0,
    };
    let base = (((i32::from(r.scores[k.min(4)]) * 100) as f32) * factor) as i32;
    let jitter = (rng.draw() % 200) as i32 - 100;
    let score = base + ((base.wrapping_mul(jitter)) as f32 * 0.0005) as i32;
    score - score % 20
}

/// `race_rng_shuffle` (`0x23C648`): 25 swaps of two entries, each drawn
/// from the race's generator mod n (unsigned), the first draw's then the
/// second's.
pub fn shuffle(list: &mut [i32], rng: &mut Rand) {
    let n = list.len() as u32;
    if n == 0 {
        return;
    }
    for _ in 0..25 {
        let a = rng.draw() % n;
        let b = rng.draw() % n;
        list.swap(a as usize, b as usize);
    }
}

/// `0x238A48`: the slots ranked by result, highest first (the order,
/// `0x536108`, then the places, `0x536130`, its inverse). The game sorts
/// with the library's `qsort` (`0x418AE8`, [`qsort`]) by `0x245B40`: −1
/// when the first slot's result is above the second's, compared unsigned,
/// 1 when below, 0 when equal; so equal results come out in `qsort`'s
/// order, which isn't the slots'. The places are then sorted by `0x245BD0`
/// (by the order's entry, all different).
pub fn rank(results: &[i32; 10], n: usize) -> ([usize; 10], [usize; 10]) {
    let mut order: [usize; 10] = std::array::from_fn(|i| i);
    qsort(&mut order[..n], &|&a, &b| (results[b] as u32).cmp(&(results[a] as u32)));
    let mut places: [usize; 10] = std::array::from_fn(|i| i);
    for (place, &slot) in order[..n].iter().enumerate() {
        places[slot] = place;
    }
    (order, places)
}

/// The library's `qsort` (`0x418AE8`), kept in `ssx3_formats` for the
/// draw's sorts too.
pub use ssx3_formats::qsort::qsort;

/// `rider_projected_score` (`0x122E50`): the score given a rider still on
/// the course when the final is decided, from its banked score
/// (`trick+0x198`), the course's length (`Rider+0x4D8`, `0x113130`) and its
/// distance to the finish (`+0x4D0`): s = the score + 1; the score so far
/// per cm ridden (the ridden distance at least 1) over the distance left
/// less 10 m (at least 0), cut toward zero, added to s.
pub fn projected_score(score: i32, length: f32, left: f32) -> i32 {
    let s = score.wrapping_add(1);
    let ridden = (length - left).max_or(1.0);
    let ahead = (left - 1000.0).max_or(0.0);
    s.wrapping_add((ahead * (s as f32 / ridden)) as i32)
}

/// The game's `if x < floor { x = floor }`: a NaN stays.
trait MaxOr {
    fn max_or(self, floor: f32) -> f32;
}

impl MaxOr for f32 {
    fn max_or(self, floor: f32) -> f32 {
        if self < floor { floor } else { self }
    }
}

/// What the set-up reads of the player and the event.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Seat {
    /// The player's character (`newplayer_character` of the first used
    /// slot) and its override (`0x147410`).
    pub character: i32,
    pub character_override: i32,
    /// The event's rival character (`location_rival`, `0x145750`).
    pub rival: i32,
    /// The freestyle difficulty (`newplayer_difficulty(0)`, `+0x284`).
    pub difficulty: i32,
}

/// Handler 0 and the `GameModeMan` fields it keeps (gp−0x4A0).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TrickEvent {
    /// The set-up's mode (0 World Circuit, 1 Quick Play, 2 Multiplayer),
    /// event type, kind and event.
    pub mode: u8,
    pub event_type: u8,
    pub kind: u8,
    pub event: i32,
    /// `+0x00`: the heat (1–3).
    pub heat: i32,
    /// `+0x10`: the riders with a score (the slots after the player), and
    /// `+0x14` how many of them have only a drawn score; state 1 puts
    /// `+0x10` − `+0x14` AI riders on the course.
    pub riders: i32,
    pub drawn: i32,
    /// `+0x18`…, `+0x40`…: each slot's character and override.
    pub characters: [i32; 10],
    pub overrides: [i32; 10],
    /// `+0x6C`.
    pub location: i32,
    /// `+0x70`, `+0x74`: the next heat and the last.
    pub next: i32,
    pub last: i32,
    /// `+0x78`: the run's time limit in ticks; `+0x88` its timer running.
    pub limit: u32,
    pub timed: bool,
    /// `+0x7C`, `+0x8C`: a goal and its flag (cleared here).
    pub goal: i32,
    pub goal_on: bool,
    /// `+0x84`: a new event (seat the riders).
    pub fresh: bool,
    /// `+0x90`, `+0x94`.
    pub w90: i32,
    pub w94: i32,
    /// `+0x98`, `+0x9C`: heats continuing; the event done.
    pub heats_on: bool,
    pub done: bool,
    /// The handler's `+0x04`: each heat's row of scores by slot.
    pub rows: [[i32; 10]; 3],
    /// The results (`0x536040`), the order (`0x536108`), the places
    /// (`0x536130`) and the DNF marks (`0x5360A8`).
    pub results: [i32; 10],
    pub order: [usize; 10],
    pub places: [usize; 10],
    pub dnf: [bool; 10],
    /// The player's rider's `+0x100` as the results leave it (through to
    /// the next heat, or a medal), when they have run. (The game sets the
    /// finishing rider's: an AI rider's finish after the race is over
    /// decides again and sets its own, not the player's.)
    pub through: Option<bool>,
    /// The reward value given the player's rider (`Rider+0x2F8`): first
    /// or second place's (gp−0x5164, gp−0x5160), else 0; by place here.
    pub reward_place: Option<usize>,
    /// Multiplayer's trick events: handler 9 in handler 0's place, with
    /// the two players' characters and overrides (`newplayer_slot_character`
    /// and `0x1474C8` of slots 0 and 1).
    pub multiplayer: Option<[(i32, i32); 2]>,
    /// The intro's actors' characters (the riders' manager's `+0x20` and
    /// `+0x24`, which `riders_create_actors` `0x129FF8` gives the two
    /// actors): written by the set-up's heat 0 or 1 (`0x238CF8`) as the
    /// characters of the first two slots by the final's drawn scores
    /// (`GameModeMan+0x18`[`0x536108`[0]], [`0x53610C`]); 0 (Moby) until
    /// then, as `riders_reset` leaves them at the load.
    pub actors: [i32; 2],
}

impl TrickEvent {
    /// The handler chosen for an event (`gamemode_select` → handler 0;
    /// `gmhandler_reset`, `0x238B58`: the heat and `+0x70` 0, `+0x84` 1).
    pub fn new(mode: u8, kind: u8, event_type: u8, event: i32) -> Self {
        TrickEvent {
            mode,
            event_type,
            kind,
            event,
            heat: 0,
            riders: 0,
            drawn: 0,
            characters: [-1; 10],
            overrides: [0; 10],
            location: -1,
            next: 0,
            last: 0,
            limit: 0,
            timed: false,
            goal: 0,
            goal_on: false,
            fresh: true,
            w90: 0,
            w94: 0,
            heats_on: false,
            done: false,
            rows: [[0; 10]; 3],
            results: [0; 10],
            order: std::array::from_fn(|i| i),
            places: std::array::from_fn(|i| i),
            dnf: [false; 10],
            through: None,
            reward_place: None,
            multiplayer: None,
            actors: [0; 2],
        }
    }

    /// Multiplayer's trick event (`gamemode_select` → handler 9 in mode 2).
    pub fn multiplayer(kind: u8, event_type: u8, event: i32, players: [(i32, i32); 2]) -> Self {
        TrickEvent { multiplayer: Some(players), ..TrickEvent::new(2, kind, event_type, event) }
    }

    /// The AI riders on the course (state 1's enter: `+0x10` − `+0x14`).
    pub fn ai_on_course(&self) -> usize {
        (self.riders - self.drawn).max(0) as usize
    }

    /// The slots with a score (`+0x10` + 1: the player first; the two
    /// players in handler 9's, which ranks 2).
    pub fn slots(&self) -> usize {
        if self.multiplayer.is_some() {
            return 2;
        }
        (self.riders + 1).clamp(0, 10) as usize
    }

    fn rank(&mut self, n: usize) {
        (self.order, self.places) = rank(&self.results, n);
    }

    /// Handler 0's set-up (`0x238CF8`, each time the event is set up:
    /// `gamemode_init_handler`).
    pub fn setup(&mut self, table: &[HeatRecord], seat: &Seat, rng: &mut Rand) {
        if let Some(players) = self.multiplayer {
            self.mp_setup(table, players);
            return;
        }
        self.goal_on = false;
        self.goal = 0;
        if self.mode != 0 {
            self.riders = 5;
            self.drawn = if self.event_type == event_type::SLOPE_STYLE { 4 } else { 5 };
            self.location = -1;
            self.w90 = 0;
            self.w94 = i32::from(self.event_type == event_type::SLOPE_STYLE);
            // The handler's rows cleared, then its `+0x24` (the results).
            self.rows = [[0; 10]; 3];
            self.clear_results();
            if self.fresh {
                self.seat(seat, rng);
            }
            self.last = 3;
            self.next = 3;
            self.draw_scores(table, seat.difficulty, rng);
        }
        self.limit = u32::from(event_time(table, self.event, self.heat).unwrap_or(0xFFFF)) * 60;
        self.w94 = i32::from(self.event_type != event_type::HALF_PIPE);
        self.heat = self.next;
        let n = self.slots();
        match self.heat {
            2 => {
                self.done = false;
                self.last = 1;
                self.next = 1;
                self.heats_on = false;
                self.results[0] = 0;
                for i in 1..n {
                    self.results[i] = self.rows[0][i] + self.rows[1][i];
                }
                self.rank(n);
            }
            0 | 1 => {
                self.drawn = 5;
                self.location = -1;
                self.heat = 1;
                self.next = 1;
                self.last = 1;
                self.riders = 5;
                self.timed = true;
                self.w90 = 0;
                self.done = false;
                self.heats_on = false;
                // (`+0x80` cleared too, not kept here.)
                self.rows[0][0] = 0;
                self.rows[1][0] = 0;
                self.rows[2][0] = 0;
                if self.fresh {
                    self.rows = [[0; 10]; 3];
                    self.clear_results();
                    self.seat(seat, rng);
                    self.draw_scores(table, seat.difficulty, rng);
                }
                let n = self.slots();
                self.results[0] = 0;
                for i in 1..n {
                    self.results[i] = self.rows[2][i];
                }
                self.rank(n);
                // The final's two leaders become the actors' characters.
                self.actors = [self.characters[self.order[0]], self.characters[self.order[1]]];
                for i in 1..n {
                    self.results[i] = self.rows[0][i];
                }
                self.rank(n);
                self.fresh = false;
            }
            3 => {
                self.last = 3;
                self.timed = true;
                self.heats_on = true;
                self.next = 3;
                self.done = false;
                self.fresh = false;
                self.results[0] = 0;
                for i in 1..n {
                    self.results[i] = self.rows[2][i];
                }
                self.rank(n);
            }
            _ => {}
        }
    }

    /// Handler 9's set-up (`gmhandler_mptrick_setup`, `0x239C60`): `+0x68`
    /// and the location `+0x6C` −1, the timer on (`+0x88`), the last heat,
    /// the heat and the next 3, heats on (`+0x98`); `+0x80`, the new
    /// event's flag `+0x84`, `+0x90`, `+0x94`, the event done `+0x9C`, the
    /// riders `+0x10` and `+0x14`, the goal and its flag 0; the limit the
    /// event's time for heat 3 (`newrace_event_time`) × 60; the characters
    /// −1, the results cleared (the handler's `+0x24`); the two players'
    /// characters and overrides; its two checkpoint counters 0 (the race's,
    /// `Race::checkpoint_counts`).
    fn mp_setup(&mut self, table: &[HeatRecord], players: [(i32, i32); 2]) {
        self.location = -1;
        self.timed = true;
        self.last = 3;
        self.heats_on = true;
        self.heat = 3;
        self.next = 3;
        (self.fresh, self.w90, self.w94, self.done) = (false, 0, 0, false);
        (self.riders, self.drawn, self.goal, self.goal_on) = (0, 0, 0, false);
        self.limit = u32::from(event_time(table, self.event, 3).unwrap_or(0xFFFF)) * 60;
        self.characters = [-1; 10];
        self.clear_results();
        for (k, (c, o)) in players.into_iter().enumerate() {
            self.characters[k] = c;
            self.overrides[k] = o;
        }
    }

    /// Handler 9's results (`gmhandler_mptrick_results`, `0x239DA0`, its
    /// `+0x44`): rider `k`'s score (its statistics' `+0x9C`, the run
    /// score) or 0 and the DNF mark (`Rider+0x480`); once the race is over
    /// the event done (`+0x9C`, and `+0x84`), the two ranked by score, and
    /// a rider not first loses its `+0x100`.
    fn mp_result(&mut self, k: usize, score: i32, dnf: bool, over: bool) {
        if k < 10 {
            self.results[k] = if dnf { 0 } else { score };
            self.dnf[k] = dnf;
        }
        if !over {
            return;
        }
        self.done = true;
        self.fresh = true;
        self.rank(2);
        if self.places[k] > 0 {
            self.set_through(k, false);
        }
    }

    /// The handler's `+0x24` (`0x238C08`, the results cleared): the
    /// places to 9, the results to 0, the DNF marks.
    fn clear_results(&mut self) {
        self.results = [0; 10];
        self.places = [9; 10];
        self.dnf = [false; 10];
    }

    /// `0x239810`: the riders seated. The player in slot 0, the event's
    /// rival in slot 1 (outside World Circuit the shuffled list's last
    /// instead), the other characters, shuffled by the race's generator,
    /// from slot 2 on (at most eight), with no overrides.
    fn seat(&mut self, seat: &Seat, rng: &mut Rand) {
        let mut list: Vec<i32> = (0..10).filter(|&c| c != seat.character && c != seat.rival).collect();
        shuffle(&mut list, rng);
        self.characters[0] = seat.character;
        self.overrides[0] = seat.character_override;
        self.characters[1] = seat.rival;
        self.overrides[1] = 0;
        for (k, &c) in list.iter().enumerate().take(8) {
            self.characters[2 + k] = c;
            self.overrides[2 + k] = 0;
        }
        if self.mode != 0
            && let Some(&last) = list.last()
        {
            self.characters[1] = last;
        }
    }

    /// `0x239978`: the riders on the course (the player and the AI riders)
    /// cleared, places 5, 4… for now; each drawn rider's score for each
    /// heat (outside World Circuit heat 1's, copied to the others), in the
    /// slots after them; the results heat 1's; all ranked.
    fn draw_scores(&mut self, table: &[HeatRecord], difficulty: i32, rng: &mut Rand) {
        let on = (self.riders - self.drawn + 1).max(0) as usize;
        let drawn = self.drawn.max(0) as usize;
        for i in 0..on.min(10) {
            self.places[i] = 5usize.wrapping_sub(i);
            for row in &mut self.rows {
                row[i] = 0;
            }
            self.results[i] = self.rows[0][i];
        }
        for k in 0..drawn {
            let slot = on + k;
            if slot >= 10 {
                break;
            }
            for h in 0..3 {
                self.rows[h][slot] = if self.mode == 0 || h == 0 { ai_score(table, self.event, h as i32 + 1, k, difficulty, rng) } else { self.rows[0][slot] };
            }
            self.places[slot] = k;
            self.results[slot] = self.rows[0][slot];
        }
        self.rank(on + drawn);
    }

    /// `score_results` (`0x239108`, the handler's `+0x44`): rider `k`'s run
    /// at its finish: its score (`trick+0x198`) into the heat's row, or 0
    /// and the DNF mark when it didn't finish (`Rider+0x480`). Once the
    /// race is over (`over`) the heat is decided: heats 1 and 2 by the
    /// total so far, the final by its row (riders still on the course
    /// given `projected(k)`, `rider_projected_score`); the first three go
    /// through (the player's `+0x100`). In World Circuit (mode 0) the
    /// freestyle difficulty drifts by rider `k`'s place, whoever `k` is
    /// (`newplayer_difficulty_up`/`_down` with 0, which read profile 0):
    /// heat 2 up for first and down past third, the final up in the first
    /// three and down past them; heat 1 never. Returns that drift.
    pub fn result(&mut self, k: usize, score: i32, dnf: bool, over: bool, still_riding: &[bool], projected: impl Fn(usize) -> i32) -> Option<Drift> {
        if self.multiplayer.is_some() {
            self.mp_result(k, score, dnf, over);
            return None;
        }
        let row = (self.heat - 1).clamp(0, 2) as usize;
        if k < 10 {
            self.rows[row][k] = if dnf { 0 } else { score };
            self.dnf[k] = dnf;
        }
        if !over {
            return None;
        }
        let n = self.slots();
        let player = 0;
        let circuit = self.mode == 0;
        let mut drift = None;
        match self.heat {
            2 => {
                for i in 0..n {
                    self.results[i] = self.rows[1][i] + self.rows[0][i];
                }
                self.rank(n);
                for i in 0..n {
                    self.results[i] = self.rows[1][i];
                }
                self.last = self.next;
                self.next = if self.places[k] < 3 { 3 } else { 1 };
                self.set_through(k, self.places[k] < 3);
                if circuit && self.places[k] == 0 {
                    drift = Some(Drift::Up);
                } else if circuit && self.places[k] >= 3 {
                    drift = Some(Drift::Down);
                }
            }
            1 => {
                self.last = self.next;
                for i in 0..n {
                    self.results[i] = self.rows[0][i] + self.rows[1][i];
                }
                self.rank(n);
                self.next = if self.places[k] < 3 { 3 } else { self.heat + 1 };
                for i in 0..n {
                    self.results[i] = self.rows[0][i];
                }
                let through = self.places[k] < 3 || {
                    self.rank(n);
                    self.places[k] < 3
                };
                self.set_through(k, through);
            }
            3 => {
                self.done = true;
                for (j, &riding) in still_riding.iter().enumerate().take(10) {
                    if riding {
                        self.rows[2][j] = projected(j);
                    }
                }
                for i in 0..n {
                    self.results[i] = self.rows[2][i];
                }
                self.rank(n);
                self.last = self.next;
                let place = self.places[k];
                if self.mode != 0 || place > 2 {
                    self.next = 3;
                } else {
                    self.last = 0;
                    self.next = 0;
                }
                self.set_through(k, place <= 2);
                if circuit {
                    drift = Some(if place <= 2 { Drift::Up } else { Drift::Down });
                }
            }
            _ => {}
        }
        self.reward_place = Some(self.places[player]);
        drift
    }

    /// Rider `k`'s `+0x100`, kept for the player's.
    fn set_through(&mut self, k: usize, through: bool) {
        if k == 0 {
            self.through = Some(through);
        }
    }
}

/// `0x238AD0` on the results: the slots ranked by time, fastest first
/// (`qsort` by `0x245B88`, the results compared unsigned, ascending), then
/// the places, the order's inverse.
pub fn rank_times(results: &[i32; 10], n: usize) -> ([usize; 10], [usize; 10]) {
    let mut order: [usize; 10] = std::array::from_fn(|i| i);
    qsort(&mut order[..n], &|&a, &b| (results[a] as u32).cmp(&(results[b] as u32)));
    let mut places: [usize; 10] = std::array::from_fn(|i| i);
    for (place, &slot) in order[..n].iter().enumerate() {
        places[slot] = place;
    }
    (order, places)
}

/// A race's time for a rider that didn't finish (`race_results`: 360,000
/// ticks, with its DNF mark).
pub const DNF_TICKS: i32 = 360_000;

/// What a race's heat did to the player's race difficulty
/// (`newplayer_difficulty_up`/`_down` with 1, `+0x280`; World Circuit only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Drift {
    Up,
    Down,
}

/// Handler 1, races in heats (vtable `0x47C988`, 0xD0 bytes;
/// `docs/code/gameflow.md`, *Seating*; `docs/code/race.md`, *Results*), and
/// the `GameModeMan` fields it keeps. Quick Play runs the final alone; World
/// Circuit runs a qualifier, a semi-final and the final, each of six riders,
/// the first three of a heat going through.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RaceEvent {
    /// The set-up's mode (`0x535611`: 0 World Circuit).
    pub mode: u8,
    /// `+0x00`: the heat (1–3); `+0x70`, `+0x74` the next and the last.
    pub heat: i32,
    pub next: i32,
    pub last: i32,
    /// `+0x10`, `+0x14`: the riders after the player and the humans among
    /// them (state 1's enter puts `+0x10` − `+0x14` AI riders on).
    pub riders: i32,
    pub humans: i32,
    /// `+0x18`…, `+0x40`…: each slot's character and override (10–16 are
    /// worn over a base character, the player's).
    pub characters: [i32; 10],
    pub overrides: [i32; 10],
    /// `+0x84`: a new event (seat the riders); `+0x98` heats continuing
    /// (the final); `+0x9C` the event done.
    pub fresh: bool,
    pub heats_on: bool,
    pub done: bool,
    /// The handler's `+0x08`, `+0x0C`: the semi-final's and the final's
    /// seats taken (a retry keeps them).
    pub seated: [bool; 2],
    /// `+0x10` + (heat − 1) × 0x18: each heat's six characters.
    pub seats: [[i32; 6]; 3],
    /// `+0x58` + (heat − 1) × 0x28: each heat's times by slot, in ticks.
    pub rows: [[i32; 10]; 3],
    /// The results (`0x536040`), the order (`0x536108`), the places
    /// (`0x536130`), the DNF marks (`0x5360A8`).
    pub results: [i32; 10],
    pub order: [usize; 10],
    pub places: [usize; 10],
    pub dnf: [bool; 10],
    /// The player's `+0x100` as the results leave it (through), once they
    /// have run.
    pub through: Option<bool>,
    /// The handler: 1 the races in heats, 5 the rival time challenge
    /// (vtable `0x47C780`: `gmhandler_rival_time_setup` `0x23B598`,
    /// `race_results_win` `0x23B7A0`; `docs/code/challenges.md`).
    pub handler: u8,
}

/// `memset(…, 9, …)` on a word: 0x09090909.
const NINES: i32 = 0x0909_0909;

/// A tick in seconds, as the time challenge's split takes the race's
/// ticks (gp−0x5154).
const SECONDS_PER_TICK: f32 = 0.016666668;

impl RaceEvent {
    /// The handler chosen (`gamemode_select` → handler 1; `gmhandler_reset`
    /// `0x238B58`: the heat and `+0x70` 0, `+0x84` 1).
    pub fn new(mode: u8) -> Self {
        RaceEvent {
            mode,
            heat: 0,
            next: 0,
            last: 0,
            riders: 0,
            humans: 0,
            characters: [-1; 10],
            overrides: [0; 10],
            fresh: true,
            heats_on: false,
            done: false,
            seated: [false; 2],
            seats: [[0; 6]; 3],
            rows: [[0; 10]; 3],
            results: [0; 10],
            order: std::array::from_fn(|i| i),
            places: std::array::from_fn(|i| i),
            dnf: [false; 10],
            through: None,
            handler: 1,
        }
    }

    /// The rival time challenge's handler chosen (`gamemode_select` with
    /// type 4 → handler 5, `gmhandler_reset`).
    pub fn rival_time(mode: u8) -> Self {
        RaceEvent { handler: 5, ..Self::new(mode) }
    }

    /// Handler 5's set-up (`gmhandler_rival_time_setup`, `0x23B598`), outside
    /// Multiplayer: one heat (`+0x00`, `+0x70`, `+0x74` 1), one rider after
    /// the player and no human among them (`+0x10` 1, `+0x14` 0),
    /// `+0x68`/`+0x6C` −1, `+0x78`–`+0x94` 0 (no time limit: `+0x88` 0),
    /// heats continuing (`+0x98` 1, so the back country's line finishes it)
    /// and not done; the results cleared (the handler's `+0x2C`); the
    /// characters all −1 but the player's slot (its character) and the next
    /// (the location's rival, `location_rival`, without an override).
    fn setup_rival(&mut self, seat: &Seat) {
        self.heat = 1;
        self.riders = 1;
        self.humans = 0;
        self.next = 1;
        self.last = 1;
        self.heats_on = true;
        self.done = false;
        self.through = None;
        self.clear_results();
        self.characters = [-1; 10];
        self.characters[0] = seat.character;
        self.characters[1] = seat.rival;
        self.overrides[1] = 0;
    }

    /// `race_results_win` (`0x23B7A0`) once the race is over (every human
    /// past the line): each slot's time (a rider out of time 360,000 ticks
    /// and its DNF mark; one still riding its projected time,
    /// `rider_projected_time`), the ten slots ranked (`0x238AD0` with 10),
    /// the event done (`+0x9C`); the player first and not out of time wins
    /// (`+0x100` through, `+0x84` a new event next, `+0x74` = `+0x70`,
    /// `+0x70` 0), else it isn't through and the next set-up runs the same
    /// heat. No drift.
    fn results_win(&mut self, times: &[(i32, bool)]) {
        let n = (self.riders + 1).clamp(0, 10) as usize;
        for (k, &(t, dnf)) in times.iter().enumerate().take(n) {
            self.results[k] = if dnf { DNF_TICKS } else { t };
            self.dnf[k] = dnf;
        }
        self.done = true;
        (self.order, self.places) = rank_times(&self.results, 10);
        if self.places[0] == 0 && !self.dnf[0] {
            self.through = Some(true);
            self.fresh = true;
            self.last = self.next;
            self.next = 0;
        } else {
            self.through = Some(false);
        }
    }

    /// The AI riders on the course.
    pub fn ai_on_course(&self) -> usize {
        (self.riders - self.humans).max(0) as usize
    }

    /// Handler 1's set-up (`gmhandler_heats_setup`, `0x239FE0`, each time
    /// the event is set up: `gamemode_init_handler`). The heat is the next
    /// (`+0x70`); outside World Circuit always the final, its seats taken
    /// anew when the handler's `+0x0C` is clear. Heat 2 seats the player
    /// and the qualifier's first three; the final the player, the event's
    /// rival and the semi-final's first three (World Circuit); heat 0 or 1
    /// starts the event, seating everyone when `+0x84` asks
    /// (`gmhandler_seat_shuffle`).
    pub fn setup(&mut self, seat: &Seat, rng: &mut Rand) {
        if self.handler == 5 {
            self.setup_rival(seat);
            return;
        }
        self.done = false;
        self.through = None;
        self.heat = self.next;
        if self.mode != 0 && self.heat != 3 {
            self.heat = 3;
            self.seated[1] = false;
        }
        match self.heat {
            2 => {
                self.humans = 0;
                self.riders = 5;
                self.heats_on = false;
                if !self.seated[0] {
                    self.seats[1][0] = seat.character;
                    self.take_leaders(1, 1);
                    self.seat_heat(seat);
                }
                self.last = 2;
                self.next = 2;
                self.results = [NINES; 10];
                self.places = [0; 10];
                self.rows[1] = [NINES; 10];
                self.fresh = false;
                self.seated = [true, false];
            }
            h if h < 3 => {
                if h < 0 {
                    return;
                }
                self.heats_on = false;
                self.riders = 5;
                self.heat = 1;
                self.humans = 0;
                if self.fresh {
                    self.seat_shuffle(seat, rng);
                    self.seat_heat(seat);
                }
                self.rows = [[NINES; 10]; 3];
                self.clear_results();
                self.next = 1;
                self.last = 1;
                self.fresh = false;
                self.seated = [false, false];
            }
            3 => {
                self.riders = 5;
                self.heats_on = true;
                self.humans = 0;
                if !self.seated[1] {
                    if self.mode == 0 {
                        self.seats[2][0] = seat.character;
                        self.seats[2][1] = seat.rival;
                        self.take_leaders(2, 2);
                        self.seat_heat(seat);
                    } else {
                        self.seat_shuffle(seat, rng);
                        self.heat = 1;
                        self.seat_heat(seat);
                        self.heat = 3;
                        self.rows = [[NINES; 10]; 3];
                        self.clear_results();
                    }
                }
                self.last = 3;
                self.next = 3;
                self.results = [NINES; 10];
                self.places = [9; 10];
                self.rows[2] = [NINES; 10];
                self.fresh = false;
                self.seated = [false, true];
            }
            _ => {}
        }
    }

    /// The last heat's first three by the order (`0x536108`), but the
    /// player's slot, each slot's override if it has one else its
    /// character, into heat `into`'s seats from `from`.
    fn take_leaders(&mut self, into: usize, from: usize) {
        let mut at = from;
        for &slot in &self.order[..3] {
            if slot == 0 || at >= 6 {
                continue;
            }
            self.seats[into][at] = if self.overrides[slot] != 0 { self.overrides[slot] } else { self.characters[slot] };
            at += 1;
        }
    }

    /// The handler's `+0x2C` (`0x238C80`): the places to 9, the times to
    /// 0x09090909, the DNF marks cleared.
    fn clear_results(&mut self) {
        self.results = [NINES; 10];
        self.places = [9; 10];
        self.dnf = [false; 10];
    }

    /// `gmhandler_seat_shuffle` (`0x23A3C8`): two characters of 10–16 drawn
    /// (a = r % 7 + 10; b = r % 6 + 10, one more when at or past a), then
    /// the characters 0–9 but the player's and the rival's; the ten
    /// shuffled (`race_rng_shuffle`) and dealt: the qualifier's five after
    /// the player, the semi-final's last three, the final's last two.
    fn seat_shuffle(&mut self, seat: &Seat, rng: &mut Rand) {
        let a = (rng.draw() % 7 + 10) as i32;
        let mut b = (rng.draw() % 6 + 10) as i32;
        if b >= a {
            b += 1;
        }
        let mut list = vec![a, b];
        list.extend((0..10).filter(|&c| c != seat.character && c != seat.rival));
        list.truncate(10);
        shuffle(&mut list, rng);
        let at = |i: usize| list.get(i).copied().unwrap_or(-1);
        self.seats[0][0] = seat.character;
        for k in 0..5 {
            self.seats[0][1 + k] = at(k);
        }
        for k in 0..3 {
            self.seats[1][3 + k] = at(5 + k);
        }
        self.seats[2][4] = at(8);
        self.seats[2][5] = at(9);
    }

    /// `gmhandler_seat_heat` (`0x23A540`): the heat's six seats (heat at
    /// least 1) into the slots: a character below 10 as itself, with no
    /// override; one of 10 and up as the override over the player's
    /// character. The player's slot's override is its own (`0x147410`).
    fn seat_heat(&mut self, seat: &Seat) {
        let h = (self.heat.max(1) - 1).min(2) as usize;
        for k in 0..6 {
            let c = self.seats[h][k];
            if c < 10 {
                self.characters[k] = c;
                self.overrides[k] = 0;
            } else {
                self.characters[k] = seat.character;
                self.overrides[k] = c;
            }
        }
        self.overrides[0] = seat.character_override;
    }

    /// `race_results` (`0x23A638`) once the race is over, at the finish of
    /// the last human: each slot's time in ticks (finished or projected;
    /// [`DNF_TICKS`] with its mark for one that didn't finish) into the
    /// heat's row and the results, ranked (`0x238AD0`); then by the
    /// player's place: in the first three the next heat (the final won:
    /// `+0x84` and the final again), else this heat again with its seats
    /// kept; the final decides the event (`+0x9C`), and in World Circuit a
    /// final in the first three ends it (`+0x70` = 0: the next set-up seats
    /// a new one). World Circuit drifts the race difficulty: up for a win by
    /// more than 600, 300 or 180 ticks (qualifier, semi-final, final; the
    /// second slot's time less the player's, unsigned), down for a failed
    /// qualifier, fifth or sixth in the semi-final, last in the final.
    pub fn results(&mut self, times: &[(i32, bool)]) -> Option<Drift> {
        if self.handler == 5 {
            self.results_win(times);
            return None;
        }
        let row = (self.heat - 1).clamp(0, 2) as usize;
        let n = (self.riders + 1).clamp(0, 10) as usize;
        for (k, &(t, dnf)) in times.iter().enumerate().take(n) {
            self.rows[row][k] = if dnf { DNF_TICKS } else { t };
            self.dnf[k] = dnf;
        }
        for k in 0..n {
            self.results[k] = self.rows[row][k];
        }
        (self.order, self.places) = rank_times(&self.results, n);
        let place = self.places[0];
        self.last = self.next;
        let wc = self.mode == 0;
        let mut drift = None;
        if place < 3 {
            self.next = self.heat + 1;
            self.through = Some(true);
            if self.heat == 3 {
                self.fresh = true;
                self.next = 3;
            }
            if wc {
                let margin = self.results[1].wrapping_sub(self.results[0]) as u32;
                let wide = match self.heat {
                    h if h <= 1 => margin > 600,
                    2 => margin > 300,
                    _ => margin > 180,
                };
                if place == 0 && wide {
                    drift = Some(Drift::Up);
                }
                if self.heat != 3 {
                    return drift;
                }
                self.last = 0;
                self.next = 0;
            }
        } else {
            self.next = self.heat;
            self.seated = [true, true];
            self.through = Some(false);
            if wc {
                let down = match self.heat {
                    h if h <= 1 => true,
                    2 => place >= 4,
                    _ => place == 5,
                };
                if down {
                    drift = Some(Drift::Down);
                } else if self.heat != 3 {
                    return None;
                }
            }
        }
        if self.heat == 3 {
            self.done = true;
        }
        drift
    }
}

/// `score_medal_for_place` (`0x155398`): first place gold (1), second
/// silver (2), third bronze (3), else none (0xFF).
pub fn medal_for_place(place: usize) -> u8 {
    match place {
        0 => 1,
        1 => 2,
        2 => 3,
        _ => 0xFF,
    }
}

/// `score_event_finished` (`0x154F58`) for a player's rider in World
/// Circuit outside free ride: the place's medal (a rival challenge's,
/// types 4 and 5, gold for a win, else none), platinum (0) when the
/// result beats `platinum` (a time at or under its seconds × 60 in races
/// and rival time challenges, a score at or over it elsewhere). None
/// without a medal.
pub fn event_medal(place: usize, event_type: u8, result: i32, platinum: Option<i32>) -> Option<u8> {
    let mut medal = medal_for_place(place);
    if (4..6).contains(&event_type) {
        medal = if place == 0 { 1 } else { 0xFF };
    }
    if medal == 0xFF {
        return None;
    }
    if let Some(t) = platinum {
        let missed = if event_type == 0 || event_type == 4 { t * 60 < result } else { result < t };
        if !missed {
            medal = 0;
        }
    }
    Some(medal)
}

/// A record of the peak challenges' table (`0x440918`, 18 of 20 bytes, by
/// type 6–11 and tier: `docs/code/challenges.md`): `+0x00` the tier (1–3),
/// `+0x02` the type, `+0x04` the target (a time challenge's seconds, a points
/// challenge's points ÷ 100; `newrace_challenge_target` `0x1455D0`), `+0x06`
/// the time limit in seconds (`newrace_challenge_limit` `0x145600`; 0 for
/// the time challenges, whose limit is their target), `+0x08` four splits
/// (`0x145668`), `+0x12` the prize ÷ 100 (`0x145630`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChallengeRecord {
    pub event_type: u16,
    pub tier: u16,
    pub target: u16,
    pub limit: u16,
    /// `+0x08`…`+0x10`: the splits, a halfword each (seconds for the time
    /// challenges, points ÷ 100 for the points challenges; 0 none), as
    /// `newrace_challenge_split` (`0x145668`) reads them by the handler's
    /// count of stations passed.
    pub splits: [u16; 5],
    pub prize: u16,
}

impl ChallengeRecord {
    /// The record's halfwords in order, as the table lays them out.
    fn halfwords(&self) -> [u16; 10] {
        let s = self.splits;
        [self.event_type, self.tier, self.target, self.limit, s[0], s[1], s[2], s[3], s[4], self.prize]
    }
}

pub const CHALLENGE_TABLE: u32 = 0x440918;

/// The peak challenges' table from the executable.
pub fn challenge_records(exe: &ssx3_formats::elf::Image) -> Option<Vec<ChallengeRecord>> {
    let d = exe.fixed(CHALLENGE_TABLE, 18 * 20)?;
    let h = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]);
    Some((0..18).map(|k| {
        let o = 20 * k;
        ChallengeRecord { event_type: h(o), tier: h(o + 2), target: h(o + 4), limit: h(o + 6), splits: std::array::from_fn(|i| h(o + 8 + 2 * i)), prize: h(o + 0x12) }
    }).collect())
}

/// `newrace_challenge_split` (`0x145668`): the halfword (`lhu`) at
/// `+0x08` + 2 × `n` of the record for the type and tier, with nothing
/// holding `n` to the record (a sixth split reads its prize, a seventh the
/// next record); 0 past the table.
pub fn challenge_split(table: &[ChallengeRecord], event_type: u8, tier: usize, n: u16) -> u16 {
    let Some(record) = (i32::from(event_type) - 6).checked_mul(3).and_then(|r| usize::try_from(r).ok()).map(|r| r + tier) else { return 0 };
    let at = record * 10 + 4 + usize::from(n);
    table.get(at / 10).map_or(0, |r| r.halfwords()[at % 10])
}

/// What a peak challenge's handler shows as the run passes a station
/// (`gamemode_checkpoint`, the handler's `+0x34`): the time against the
/// split (message 0x2A, `trick_split_time` `0x1195A8`), or the score
/// against it (0x2B, `trick_split_points` `0x1195D8`), each for 5 s on
/// the first rider's trick object ([`ssx3_rider::trick::Split`]).
pub use ssx3_rider::trick::Split;

/// The record of a peak challenge (types 6–11) at a tier index (0 bronze,
/// 1 silver, 2 gold): `(tier + (type − 6) × 3)`, as the getters index it.
pub fn challenge_record(table: &[ChallengeRecord], event_type: u8, tier: usize) -> Option<ChallengeRecord> {
    let k = usize::from(event_type).checked_sub(6)? * 3 + tier;
    table.get(k).copied()
}

/// The peak challenges' handlers (`docs/code/challenges.md`): 4 the Time
/// Challenges (types 6–8; `gmhandler_time_setup` `0x23B140`,
/// `gmhandler_time_results` `0x23B340`), 7 the Points Challenges (types
/// 9–11; `gmhandler_points_init` `0x23BFA8`, `gmhandler_points_results`
/// `0x23C1B0`), and 6 the rival points challenge (type 5;
/// `gmhandler_rival_points_setup` `0x23BA70`, `race_result_score`
/// `0x23BC90`). The player rides alone in the first two, against the
/// location's rival in the third.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChallengeEvent {
    pub handler: u8,
    pub event_type: u8,
    /// The handler's `+0x0A`: the tier ridden for (0 bronze, 1 silver,
    /// 2 gold), the one above the best medal held.
    pub tier: usize,
    /// The handler's `+0x08` (a halfword): the stations passed, which
    /// split comes next.
    pub split: u16,
    /// The handler's `+0x04`: a time challenge's limit (ticks), a points
    /// challenge's target (points).
    pub goal: i32,
    /// The `GameModeMan`'s `+0x68`, `+0x6C`: the challenge's two events
    /// (where it starts, the back country, and the event it ends at; −1 for
    /// the rival points challenge).
    pub locations: (i32, i32),
    /// `+0x78`, `+0x7C`: the time limit (ticks) and the target; `+0x88` a
    /// time limit kept, `+0x8C` (set for the points challenges: the HUD's
    /// "Goal: %d"); `+0x98` heats continuing (the line finishes the run:
    /// only the rival points challenge); `+0x10` the riders after the
    /// player.
    pub limit: i32,
    pub target: i32,
    pub timed: bool,
    pub goal_shown: bool,
    pub heats_on: bool,
    pub riders: i32,
    /// Each slot's character (−1 none).
    pub characters: [i32; 10],
    /// The results (`0x536040`), places (`0x536130`), DNF marks (`0x5360A8`);
    /// `+0x9C` the event done, `+0x84` a new one next, `+0x70` the next heat;
    /// the player's `+0x100`.
    pub results: [i32; 10],
    pub places: [usize; 10],
    pub dnf: [bool; 10],
    pub done: bool,
    pub fresh: bool,
    pub next: i32,
    pub through: Option<bool>,
}

impl ChallengeEvent {
    /// The handler for an event type (`gamemode_select`): 6–8 handler 4,
    /// 9–11 handler 7, 5 handler 6; none for the others.
    pub fn new(event_type: u8) -> Option<Self> {
        let handler = match event_type {
            5 => 6,
            6..=8 => 4,
            9..=11 => 7,
            _ => return None,
        };
        Some(ChallengeEvent {
            handler,
            event_type,
            tier: 0,
            split: 0,
            goal: 0,
            locations: (-1, -1),
            limit: 0,
            target: 0,
            timed: false,
            goal_shown: false,
            heats_on: false,
            riders: 0,
            characters: [-1; 10],
            results: [NINES; 10],
            places: [9; 10],
            dnf: [false; 10],
            done: false,
            fresh: true,
            next: 0,
            through: None,
        })
    }

    /// The set-up. `best` is the character's best medal for the challenge
    /// (`score_best_medal` of profile 0 for the type and the first location,
    /// 0xFF none); `rival_limit` the rival points challenge's run time in
    /// seconds (`newrace_event_time` with 1).
    ///
    /// Time (4): the locations by type (6: 14 and 0, 7: 15 and 3, 8: 16 and
    /// 4); the tier 2 for a gold or silver held, 1 for bronze, else 0 (the
    /// medal less 1 compared unsigned, so platinum counts as none); the
    /// limit the tier's target × 60 (`+0x78` and `+0x7C`), timed, no goal
    /// shown, no heats; the player alone. Points (7): the locations (9: 14
    /// and 5, 10: 15 and 6, 11: 16 and 4); the tier 2 for any medal below
    /// bronze (unsigned under 3), 1 for bronze, else 0; the target the
    /// tier's × 100 (`+0x7C`, the handler's `+0x04`), the limit its limit ×
    /// 60; timed and the goal shown. Rival points (6): one heat, the
    /// location's rival in slot 1, the limit `rival_limit` × 60, timed,
    /// heats continuing.
    pub fn setup(&mut self, table: &[ChallengeRecord], character: i32, rival: i32, best: u8, rival_limit: i32) {
        self.done = false;
        self.through = None;
        self.results = [NINES; 10];
        self.places = [9; 10];
        self.dnf = [false; 10];
        self.characters = [-1; 10];
        self.characters[0] = character;
        self.next = 1;
        self.split = 0;
        let rec = |t: usize| challenge_record(table, self.event_type, t).unwrap_or(ChallengeRecord { event_type: 0, tier: 0, target: 0, limit: 0, splits: [0; 5], prize: 0 });
        match self.handler {
            4 => {
                self.locations = match self.event_type {
                    6 => (14, 0),
                    7 => (15, 3),
                    _ => (16, 4),
                };
                self.tier = if (u32::from(best)).wrapping_sub(1) < 2 {
                    2
                } else if best == 3 {
                    1
                } else {
                    0
                };
                self.goal = i32::from(rec(self.tier).target) * 60;
                (self.limit, self.target) = (self.goal, self.goal);
                (self.timed, self.goal_shown, self.heats_on, self.riders) = (true, false, false, 0);
                self.next = 2;
            }
            7 => {
                self.locations = match self.event_type {
                    9 => (14, 5),
                    10 => (15, 6),
                    _ => (16, 4),
                };
                self.tier = if best < 3 {
                    2
                } else if best == 3 {
                    1
                } else {
                    0
                };
                self.goal = i32::from(rec(self.tier).target) * 100;
                self.target = self.goal;
                self.limit = i32::from(rec(self.tier).limit) * 60;
                (self.timed, self.goal_shown, self.heats_on, self.riders) = (true, true, false, 0);
                self.next = 2;
            }
            _ => {
                self.locations = (-1, -1);
                self.limit = rival_limit * 60;
                self.target = 0;
                self.characters[1] = rival;
                (self.timed, self.goal_shown, self.heats_on, self.riders) = (true, false, true, 1);
            }
        }
    }

    /// The results as the player finishes (handler 4's or 7's `+0x44`):
    /// out of time (`Rider+0x480`) a time challenge's 360,000 ticks, a
    /// points challenge's 0, the DNF mark, not through and the same tier
    /// next; else a time over the tier's limit (unsigned) or a score under
    /// its target (signed) fails likewise (`+0x70` 1, its place kept); one
    /// that makes it is
    /// through, a new event next (`+0x84`), and placed by the gold and
    /// silver targets (× 60, × 100): at or under gold's time (at or over its
    /// score) first, then silver's second, else third. Always done.
    pub fn result(&mut self, table: &[ChallengeRecord], value: i32, out_of_time: bool) {
        self.done = true;
        let target = |t: usize| i32::from(challenge_record(table, self.event_type, t).map_or(0, |r| r.target));
        if out_of_time {
            self.results[0] = if self.handler == 4 { DNF_TICKS } else { 0 };
            self.dnf[0] = true;
            self.through = Some(false);
            self.next = 1;
            return;
        }
        self.results[0] = value;
        self.dnf[0] = false;
        let place = if self.handler == 4 {
            if (self.goal as u32) < value as u32 {
                None
            } else if value as u32 <= (target(2) * 60) as u32 {
                Some(0)
            } else if value as u32 <= (target(1) * 60) as u32 {
                Some(1)
            } else {
                Some(2)
            }
        } else if value < self.target {
            None
        } else if value >= target(2) * 100 {
            Some(0)
        } else if value >= target(1) * 100 {
            Some(1)
        } else {
            Some(2)
        };
        match place {
            Some(p) => {
                self.places[0] = p;
                self.through = Some(true);
                self.fresh = true;
            }
            // The place left as it was (the time handler clears the DNF
            // mark there).
            None => {
                self.through = Some(false);
                self.next = 1;
            }
        }
    }

    /// The handler's `+0x34` (`gamemode_checkpoint` `0x2383E8`, which
    /// state 10's leave calls for the challenge kinds 5 and 6 as each event
    /// the run streams into starts): for the peak challenges
    /// (`gmhandler_time_split` `0x23B4D0`, `gmhandler_points_split`
    /// `0x23C438`), only when the event loaded (NewRace's, `event`) is a
    /// station (17–21): the split of the tier for the stations passed
    /// (`challenge_split`), the count moved on; a time challenge's message
    /// the race's ticks (`elapsed`, the riders' manager's `+0x0C`) × 1/60
    /// truncated to whole seconds, less the split, a points challenge's
    /// the first rider's score (`score`, `trick+0x198`) less the split ×
    /// 100; none for a split of 0. The rival challenges' `+0x34` is the
    /// base's, which does nothing.
    pub fn checkpoint(&mut self, table: &[ChallengeRecord], event: i32, elapsed: i32, score: i32) -> Option<Split> {
        if !matches!(self.handler, 4 | 7) || !(17..=21).contains(&event) {
            return None;
        }
        let split = challenge_split(table, self.event_type, self.tier, self.split);
        self.split = self.split.wrapping_add(1);
        if self.handler == 4 {
            let seconds = (elapsed as f32 * SECONDS_PER_TICK) as i32;
            (split != 0).then_some(Split::Time(seconds - i32::from(split)))
        } else {
            let points = i32::from(split) * 100;
            (points != 0).then_some(Split::Points(score - points))
        }
    }

    /// The rival points challenge's results once the race is over
    /// (`race_result_score`): each slot's score (out of time 0 with its
    /// mark; a rider still riding its projected score), ranked highest first
    /// (`results_rank_scores` with 2), done; the player first and not out of
    /// time wins (through, `+0x84`, `+0x70` 0), else not through.
    pub fn rival_results(&mut self, scores: &[(i32, bool)]) {
        for (k, &(s, out)) in scores.iter().enumerate().take(2) {
            self.results[k] = if out { 0 } else { s };
            self.dnf[k] = out;
        }
        let (_, places) = rank(&self.results, 2);
        self.places = places;
        self.done = true;
        if self.places[0] == 0 && !self.dnf[0] {
            self.through = Some(true);
            self.fresh = true;
            self.next = 0;
        } else {
            self.through = Some(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rival time challenge: you and the rival, one heat; first wins
    /// (a new event next), second doesn't, out of time never.
    #[test]
    fn the_rival_time_challenge_is_won_first() {
        let seat = Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 };
        let mut e = RaceEvent::rival_time(0);
        e.setup(&seat, &mut Rand::default());
        assert_eq!((e.heat, e.riders, e.ai_on_course(), e.characters[..3].to_vec(), e.heats_on), (1, 1, 1, vec![4, 3, -1], true));
        assert_eq!(e.results(&[(9000, false), (9100, false)]), None);
        assert_eq!((e.places[0], e.through, e.done, e.next, e.last, e.fresh), (0, Some(true), true, 0, 1, true));
        e.setup(&seat, &mut Rand::default());
        e.results(&[(9200, false), (9100, false)]);
        assert_eq!((e.places[0], e.through, e.next), (1, Some(false), 1));
        e.results(&[(9000, true), (9100, false)]);
        assert_eq!((e.results[0], e.through), (DNF_TICKS, Some(false)));
    }

    fn challenges() -> Vec<ChallengeRecord> {
        let r = |tier: u16, ty: u16, target: u16, limit: u16| ChallengeRecord { event_type: ty, tier, target, limit, splits: [220, 508, 0, 0, 0], prize: 50 };
        let mut v = Vec::new();
        for ty in 6..12 {
            let (t, l) = if ty < 9 { ([800, 760, 670], 0) } else { ([1300, 3500, 7000], 720) };
            for (k, &target) in t.iter().enumerate() {
                v.push(r(k as u16 + 1, ty, target, l));
            }
        }
        v
    }

    /// The Time Challenge: the tier above the best medal; its target the
    /// limit; placed by the gold and silver targets.
    #[test]
    fn the_time_challenge_by_its_tiers() {
        let t = challenges();
        let mut e = ChallengeEvent::new(6).unwrap();
        e.setup(&t, 4, 3, 0xFF, 0);
        assert_eq!((e.handler, e.tier, e.limit, e.locations, e.heats_on, e.riders), (4, 0, 48_000, (14, 0), false, 0));
        e.result(&t, 45_000, false);
        assert_eq!((e.places[0], e.through), (1, Some(true)));
        e.result(&t, 46_000, false);
        assert_eq!(e.places[0], 2);
        e.result(&t, 48_001, false);
        assert_eq!((e.through, e.next), (Some(false), 1));
        e.setup(&t, 4, 3, 3, 0);
        assert_eq!((e.tier, e.limit), (1, 45_600));
        e.setup(&t, 4, 3, 2, 0);
        assert_eq!(e.tier, 2);
        // Platinum (0) counts as none here.
        e.setup(&t, 4, 3, 0, 0);
        assert_eq!(e.tier, 0);
        e.result(&t, 40_000, false);
        assert_eq!(e.places[0], 0);
        e.result(&t, 1, true);
        assert_eq!((e.results[0], e.dnf[0], e.through), (DNF_TICKS, true, Some(false)));
    }

    /// The splits: only at a station, the next split each time, the time
    /// in whole seconds against it; a split of 0 shows nothing but still
    /// counts; past the fifth the record's prize is read as one.
    #[test]
    fn a_time_challenge_splits_at_the_stations() {
        let t = challenges();
        let mut e = ChallengeEvent::new(6).unwrap();
        e.setup(&t, 4, 3, 0xFF, 0);
        assert_eq!(e.checkpoint(&t, 14, 9_000, 0), None);
        assert_eq!(e.split, 0);
        assert_eq!(e.checkpoint(&t, 18, 13_259, 0), Some(Split::Time(0)));
        assert_eq!(e.checkpoint(&t, 17, 30_000, 0), Some(Split::Time(-8)));
        assert_eq!((e.checkpoint(&t, 17, 30_000, 0), e.split), (None, 3));
        e.split = 5;
        assert_eq!(e.checkpoint(&t, 17, 6_000, 0), Some(Split::Time(50)));
        // The points challenge: the score against the split × 100; the
        // rival challenges none.
        let mut p = ChallengeEvent::new(9).unwrap();
        p.setup(&t, 4, 3, 0xFF, 0);
        assert_eq!(p.checkpoint(&t, 20, 0, 30_000), Some(Split::Points(8_000)));
        let mut r = ChallengeEvent::new(5).unwrap();
        r.setup(&t, 4, 3, 0xFF, 300);
        assert_eq!(r.checkpoint(&t, 20, 0, 30_000), None);
        assert_eq!(challenge_split(&t, 6, 2, 6), 7);
    }

    /// The Points Challenge: the target × 100 in its limit × 60 ticks.
    #[test]
    fn the_points_challenge_by_its_tiers() {
        let t = challenges();
        let mut e = ChallengeEvent::new(9).unwrap();
        e.setup(&t, 4, 3, 0xFF, 0);
        assert_eq!((e.handler, e.target, e.limit, e.locations, e.goal_shown), (7, 130_000, 43_200, (14, 5), true));
        e.result(&t, 400_000, false);
        assert_eq!((e.places[0], e.through), (1, Some(true)));
        e.result(&t, 129_999, false);
        assert_eq!(e.through, Some(false));
        e.setup(&t, 4, 3, 0, 0);
        assert_eq!(e.tier, 2);
        e.result(&t, 700_000, false);
        assert_eq!(e.places[0], 0);
    }

    /// The rival points challenge: you against the rival, highest score.
    #[test]
    fn the_rival_points_challenge() {
        let mut e = ChallengeEvent::new(5).unwrap();
        e.setup(&[], 4, 3, 0xFF, 300);
        assert_eq!((e.handler, e.limit, e.riders, e.characters[1], e.heats_on), (6, 18_000, 1, 3, true));
        e.rival_results(&[(50_000, false), (40_000, false)]);
        assert_eq!((e.places[0], e.through), (0, Some(true)));
        e.rival_results(&[(50_000, true), (40_000, false)]);
        assert_eq!((e.places[0], e.through), (1, Some(false)));
    }

    fn table() -> Vec<HeatRecord> {
        // Crow's Nest's three records, as the disc's executable holds them.
        vec![
            HeatRecord { event: 8, heat: 1, scores: [600, 420, 200, 120, 50], seconds: 60 },
            HeatRecord { event: 8, heat: 2, scores: [600, 420, 200, 120, 50], seconds: 60 },
            HeatRecord { event: 8, heat: 3, scores: [700, 520, 240, 140, 80], seconds: 60 },
        ]
    }

    /// Handler 9: the two players alone in the final, the heat's limit;
    /// each run its score or 0 with DNF; at the race's end ranked by score,
    /// the second losing its `+0x100`.
    #[test]
    fn multiplayer_trick_event() {
        let seat = Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 };
        let mut e = TrickEvent::multiplayer(2, 3, 8, [(4, 0), (7, 0)]);
        e.setup(&table(), &seat, &mut Rand::seeded(1));
        assert_eq!((e.heat, e.next, e.last, e.limit, e.timed, e.heats_on), (3, 3, 3, 3600, true, true));
        assert_eq!((e.ai_on_course(), e.slots()), (0, 2));
        assert_eq!(&e.characters[..3], &[4, 7, -1]);
        assert_eq!(e.result(1, 5_000, false, false, &[], |_| 0), None);
        assert!(!e.done);
        e.result(0, 9_000, true, true, &[], |_| 0);
        assert!(e.done);
        assert_eq!((e.results[0], e.dnf[0], e.places[0], e.places[1]), (0, true, 1, 0));
        assert_eq!(e.through, Some(false));
    }

    #[test]
    fn ai_scores_stay_within_five_percent_on_twenties() {
        let t = table();
        let mut rng = Rand::seeded(7);
        for k in 0..5 {
            let s = ai_score(&t, 8, 1, k, 1, &mut rng);
            let base = i32::from(t[0].scores[k]) * 100;
            assert_eq!(s % 20, 0);
            assert!((s - base).abs() <= base / 20 + 20, "{k}: {s} against {base}");
        }
        assert_eq!(ai_score(&t, 9, 1, 0, 1, &mut rng), -1);
    }

    #[test]
    fn quick_play_big_air_is_the_final_alone_on_the_course() {
        let t = table();
        let mut e = TrickEvent::new(1, kind::BIG_AIR, event_type::BIG_AIR, 8);
        let mut rng = Rand::seeded(1);
        e.setup(&t, &Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 }, &mut rng);
        assert_eq!((e.heat, e.ai_on_course(), e.slots()), (3, 0, 6));
        assert_eq!((e.limit, e.timed), (3600, true));
        // Every character but the player's in the slots after it, none
        // twice.
        let mut seated: Vec<i32> = e.characters[..6].to_vec();
        seated.sort();
        seated.dedup();
        assert_eq!(seated.len(), 6);
        assert!(!e.characters[1..6].contains(&4));
        // The player's run beats all but the best two.
        let second = e.rows[2][e.order[1]];
        e.result(0, second + 20, false, true, &[false], |_| 0);
        assert_eq!(e.places[0], 1);
        assert_eq!(e.results[0], second + 20);
        assert_eq!((e.done, e.through, e.next), (true, Some(true), 3));
        // Out of time: 0 and last.
        e.result(0, 99_999_999, true, true, &[false], |_| 0);
        assert_eq!((e.results[0], e.places[0], e.dnf[0]), (0, 5, true));
    }

    #[test]
    fn qsort_sorts_and_orders_ties_its_own_way() {
        // Sorted for every length, against the standard sort.
        let mut rng = Rand::seeded(3);
        for n in 0..60 {
            let mut v: Vec<u32> = (0..n).map(|_| rng.draw() % 5).collect();
            let mut w = v.clone();
            qsort(&mut v, &|a, b| a.cmp(b));
            w.sort();
            assert_eq!(v, w);
        }
        // Seven equal results: the split swaps them out of slot order.
        let r = [100; 10];
        let (order, _) = rank(&r, 7);
        assert_eq!(&order[..7], &[3, 1, 2, 0, 4, 5, 6]);
        // Six or fewer: insertion, slot order.
        let (order, _) = rank(&r, 6);
        assert_eq!(&order[..6], &[0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn projected_score_runs_the_rate_over_the_rest() {
        // 999 banked over 1000 cm ridden, 2000 cm left: 1000 + 1000 × 1.
        assert_eq!(projected_score(999, 3000.0, 2000.0), 2000);
        // Within 10 m of the finish, the score + 1.
        assert_eq!(projected_score(500, 3000.0, 900.0), 501);
        // Nothing ridden: the rate over 1 cm.
        assert_eq!(projected_score(0, 3000.0, 3000.0), 2001);
    }

    #[test]
    fn ranking_compares_unsigned_highest_first() {
        let mut r = [0; 10];
        r[..4].copy_from_slice(&[5, -1, 7, 0]);
        let (order, places) = rank(&r, 4);
        assert_eq!(&order[..4], &[1, 2, 0, 3]);
        assert_eq!(&places[..4], &[2, 0, 1, 3]);
    }

    /// Zoe (4) at Snow Jam, Mac (3) the rival.
    const ZOE: Seat = Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 };

    /// Six times in ticks, the player's `p`, the others 10,000 on.
    fn times(p: i32) -> Vec<(i32, bool)> {
        (0..6).map(|k| (if k == 0 { p } else { 10_000 + 100 * k }, false)).collect()
    }

    #[test]
    fn world_circuit_races_a_qualifier_a_semi_final_and_the_final() {
        let mut e = RaceEvent::new(0);
        let mut rng = Rand::seeded(11);
        e.setup(&ZOE, &mut rng);
        assert_eq!((e.heat, e.next, e.ai_on_course()), (1, 1, 5));
        // The qualifier: you and five drawn, two of them from 10–16, never
        // you or the rival; the rival waits for the final.
        let q = e.seats[0];
        assert_eq!(q[0], 4);
        assert!(q[1..].iter().all(|&c| c != 4 && c != 3 && (0..17).contains(&c)));
        let all: Vec<i32> = q[1..].iter().chain(&e.seats[1][3..]).chain(&e.seats[2][4..]).copied().collect();
        assert_eq!(all.iter().filter(|&&c| c >= 10).count(), 2);
        for (k, &c) in q.iter().enumerate().skip(1) {
            let expect = if c >= 10 { (4, c) } else { (c, 0) };
            assert_eq!((e.characters[k], e.overrides[k]), expect);
        }
        // Fourth: the qualifier again, its seats kept; the difficulty down.
        assert_eq!(e.results(&times(10_350)), Some(Drift::Down));
        assert_eq!((e.places[0], e.next, e.through, e.done), (3, 1, Some(false), false));
        e.setup(&ZOE, &mut rng);
        assert_eq!((e.heat, e.seats[0]), (1, q));
        // First, by 700 ticks: on to the semi-final, the difficulty up.
        assert_eq!(e.results(&times(9_400)), Some(Drift::Up));
        assert_eq!((e.next, e.through), (2, Some(true)));
        let (second, third) = (e.order[1], e.order[2]);
        e.setup(&ZOE, &mut rng);
        assert_eq!(e.heat, 2);
        let s = e.seats[1];
        assert_eq!(&s[..3], &[4, q[second], q[third]]);
        // Second in the semi-final: on to the final, no drift.
        assert_eq!(e.results(&times(10_150)), None);
        e.setup(&ZOE, &mut rng);
        assert_eq!((e.heat, e.heats_on, e.seats[2][1]), (3, true, 3));
        // Third in the final: done, a new event next time.
        assert_eq!(e.results(&times(10_250)), None);
        assert_eq!((e.done, e.next, e.places[0]), (true, 0, 2));
        assert_eq!(event_medal(2, 0, 10_250, Some(150)), Some(3));
        // Under 2:30 is platinum.
        assert_eq!(event_medal(0, 0, 8_999, Some(150)), Some(0));
        assert_eq!(event_medal(3, 0, 8_999, Some(150)), None);
    }

    #[test]
    fn quick_play_races_the_final_alone() {
        let mut e = RaceEvent::new(1);
        let mut rng = Rand::seeded(11);
        e.setup(&ZOE, &mut rng);
        assert_eq!((e.heat, e.next, e.heats_on), (3, 3, true));
        assert_eq!((e.characters[0], e.seats[0][0]), (4, 4));
        assert_eq!(e.results(&times(10_550)), None);
        assert!(e.done);
        // A retry keeps the seats.
        let seats = e.characters;
        e.setup(&ZOE, &mut rng);
        assert_eq!(e.characters, seats);
    }
}
