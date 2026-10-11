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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    let d = exe.read(HEAT_TABLE, HEAT_RECORDS * 16)?;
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

/// The library's `qsort` (`0x418AE8`), the BSD one (Bentley and McIlroy's):
/// fewer than seven entries by insertion; else the pivot the middle entry
/// (with more than seven the median of the first, middle and last, each a
/// median of three itself past forty) swapped to the front, the rest split
/// three ways, the equal ones gathered at both ends and swapped into the
/// middle; with no swap in the split, insertion over the whole; then the
/// lower part sorted by recursion and the upper by the loop. Not stable:
/// the order of equal entries is this algorithm's.
pub fn qsort<T>(a: &mut [T], cmp: &impl Fn(&T, &T) -> std::cmp::Ordering) {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let mut a = a;
    loop {
        let n = a.len();
        if n < 7 {
            insertion(a, cmp);
            return;
        }
        let med3 = |a: &[T], x: usize, y: usize, z: usize| {
            if cmp(&a[x], &a[y]) == Less {
                if cmp(&a[y], &a[z]) == Less {
                    y
                } else if cmp(&a[x], &a[z]) == Less {
                    z
                } else {
                    x
                }
            } else if cmp(&a[y], &a[z]) == Greater {
                y
            } else if cmp(&a[x], &a[z]) == Less {
                x
            } else {
                z
            }
        };
        let mut pm = n / 2;
        if n > 7 {
            let (mut pl, mut pn) = (0, n - 1);
            if n > 40 {
                let d = n / 8;
                pl = med3(a, pl, pl + d, pl + 2 * d);
                pm = med3(a, pm - d, pm, pm + d);
                pn = med3(a, pn - 2 * d, pn - d, pn);
            }
            pm = med3(a, pl, pm, pn);
        }
        a.swap(0, pm);
        let (mut pa, mut pb) = (1isize, 1isize);
        let (mut pc, mut pd) = (n as isize - 1, n as isize - 1);
        let mut swapped = false;
        loop {
            while pb <= pc {
                let r = cmp(&a[pb as usize], &a[0]);
                if r == Greater {
                    break;
                }
                if r == Equal {
                    swapped = true;
                    a.swap(pa as usize, pb as usize);
                    pa += 1;
                }
                pb += 1;
            }
            while pb <= pc {
                let r = cmp(&a[pc as usize], &a[0]);
                if r == Less {
                    break;
                }
                if r == Equal {
                    swapped = true;
                    a.swap(pc as usize, pd as usize);
                    pd -= 1;
                }
                pc -= 1;
            }
            if pb > pc {
                break;
            }
            a.swap(pb as usize, pc as usize);
            swapped = true;
            pb += 1;
            pc -= 1;
        }
        if !swapped {
            insertion(a, cmp);
            return;
        }
        let n = n as isize;
        let r = pa.min(pb - pa);
        swap_runs(a, 0, (pb - r) as usize, r as usize);
        let r = (pd - pc).min(n - pd - 1);
        swap_runs(a, pb as usize, (n - r) as usize, r as usize);
        let low = (pb - pa) as usize;
        if low > 1 {
            qsort(&mut a[..low], cmp);
        }
        let high = (pd - pc) as usize;
        if high <= 1 {
            return;
        }
        a = &mut a[n as usize - high..];
    }
}

/// `qsort`'s insertion: each entry moved down past the ones above it.
fn insertion<T>(a: &mut [T], cmp: &impl Fn(&T, &T) -> std::cmp::Ordering) {
    for m in 1..a.len() {
        let mut l = m;
        while l > 0 && cmp(&a[l - 1], &a[l]) == std::cmp::Ordering::Greater {
            a.swap(l, l - 1);
            l -= 1;
        }
    }
}

/// `qsort`'s `vecswap`: `n` entries from `i` swapped with `n` from `j`.
fn swap_runs<T>(a: &mut [T], i: usize, j: usize, n: usize) {
    for k in 0..n {
        a.swap(i + k, j + k);
    }
}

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
#[derive(Debug, Clone, Copy)]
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
#[derive(Debug, Clone)]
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
        }
    }

    /// The AI riders on the course (state 1's enter: `+0x10` − `+0x14`).
    pub fn ai_on_course(&self) -> usize {
        (self.riders - self.drawn).max(0) as usize
    }

    /// The slots with a score (`+0x10` + 1: the player first).
    pub fn slots(&self) -> usize {
        (self.riders + 1).clamp(0, 10) as usize
    }

    fn rank(&mut self, n: usize) {
        (self.order, self.places) = rank(&self.results, n);
    }

    /// Handler 0's set-up (`0x238CF8`, each time the event is set up:
    /// `gamemode_init_handler`).
    pub fn setup(&mut self, table: &[HeatRecord], seat: &Seat, rng: &mut Rand) {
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
    /// through (the player's `+0x100`). World Circuit's difficulty drift
    /// (`newplayer_difficulty_up`/`_down`) isn't here.
    pub fn result(&mut self, k: usize, score: i32, dnf: bool, over: bool, still_riding: &[bool], projected: impl Fn(usize) -> i32) {
        let row = (self.heat - 1).clamp(0, 2) as usize;
        if k < 10 {
            self.rows[row][k] = if dnf { 0 } else { score };
            self.dnf[k] = dnf;
        }
        if !over {
            return;
        }
        let n = self.slots();
        let player = 0;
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
            }
            _ => {}
        }
        self.reward_place = Some(self.places[player]);
    }

    /// Rider `k`'s `+0x100`, kept for the player's.
    fn set_through(&mut self, k: usize, through: bool) {
        if k == 0 {
            self.through = Some(through);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<HeatRecord> {
        // Crow's Nest's three records, as the disc's executable holds them.
        vec![
            HeatRecord { event: 8, heat: 1, scores: [600, 420, 200, 120, 50], seconds: 60 },
            HeatRecord { event: 8, heat: 2, scores: [600, 420, 200, 120, 50], seconds: 60 },
            HeatRecord { event: 8, heat: 3, scores: [700, 520, 240, 140, 80], seconds: 60 },
        ]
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
}
