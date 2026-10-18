//! The records: each event's five best runs, as the back end's Score
//! interface keeps them (`BEScoreInt`, id 8; `docs/code/backend.md`,
//! *Results and medals*). The library's first call copies the disc's
//! defaults (`0x43F728`) into the live table (`0x535618`, 26 rows of five
//! records of 20 bytes: the value, the character, a name of 12 bytes); a
//! human player's run is entered as it crosses the line (`score_submit`,
//! `0x154B28`), and the finish, the results' flow and the top times read
//! them back (`score_record_value` `0x1551A0`, `0x155200`, `0x155278`).
//!
//! The global save holds them (`save_settings_build` `0x1527C8`,
//! `save_global_load` `0x152C20`: 0xA28 bytes at `+0x288`), which
//! [`Records::to_bytes`] and [`Records::load_bytes`] write and read
//! (`ssx3-save`).

/// A record (20 bytes): `+0x00` the value (whole seconds in races and the
/// time challenges, else points), `+0x04` the character, `+0x08` the name.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub value: i32,
    pub character: u32,
    pub name: String,
}

/// `result_slot`'s answer for an event and type with no row (26).
pub const NO_ROW: usize = 26;

/// The default records (`0x43F728`, 0xA28 bytes) and `result_slot`'s table
/// (`0x459EF8`: for each event 0–16, two pairs of a type and its row).
const DEFAULTS: u32 = 0x43F728;
const SLOTS: u32 = 0x459EF8;

/// The table's size: 26 rows of five records of 20 bytes.
pub const BYTES: usize = 0xA28;

fn parse_rows(d: &[u8]) -> Vec<[Entry; 5]> {
    d.chunks_exact(100)
        .map(|row| {
            std::array::from_fn(|i| {
                let r = &row[20 * i..20 * i + 20];
                let word = |o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]);
                Entry { value: word(0) as i32, character: word(4), name: String::from_utf8_lossy(r[8..20].split(|&c| c == 0).next().unwrap_or(&[])).into_owned() }
            })
        })
        .collect()
}

/// A run's time in ticks to the whole seconds it's kept in (the float at
/// gp−0x6DEC, `0x49BC84`; `cvt.w.s`, truncated).
pub const TICK_SECONDS: f32 = 0.016666668;

/// What `score_submit` is told of a run and reads round it.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Run<'a> {
    /// The rider's profile (`rider_profile`, `0x14A0E0`): 0 or 1 a human
    /// player's (its slot's flag bit 0), 2 a rider without one (the AI).
    pub profile: u32,
    /// The rider's character (`rider_character`, `0x14A080`).
    pub character: u32,
    /// The rider's slot name (`0x147170`: the working slot's name,
    /// `0x5349E0` + rider × 0x1C, or `kT_MEMPlayerName` with rider + 1
    /// when it's empty).
    pub name: &'a str,
    /// The event's id (the events table's `+0x00`, `0x43D550` + event ×
    /// 100; 0x16 counts as 0) and type (`0x535612`).
    pub event: i32,
    pub event_type: u8,
    /// The event's kind (`0x52FFF8`): 0 race and 5 time challenge keep the
    /// lowest values, the rest the highest.
    pub kind: u8,
    /// The run's result (`0x536040` for the rider): its time in ticks, or
    /// its score.
    pub result: u32,
    /// The human players (`0x5355FC`).
    pub humans: u32,
    /// Any race rule or cheat set (`0x14F880(0)`: the words at `0x5302B8`,
    /// `0x5302BC`, `0x5302C0`, `0x5302D0`, `0x5302D4`, which the front
    /// end's main menu and rule screen clear): no records then.
    pub rules: bool,
}

/// The records and what the last runs made of them.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Records {
    /// `0x535618`: 26 rows of five, the best first. Rows 0–5 the peak
    /// challenges (types 6–11), 6–11 the back country's rival challenges,
    /// 12–16 the races, 17–19 slope style, 20–22 big air, 23–25 half pipe.
    pub rows: Vec<[Entry; 5]>,
    /// `result_slot`'s table, events 0–16.
    slots: Vec<[(i32, u32); 2]>,
    /// The Score interface's `+0x18` and `+0x1C`: where each profile's last
    /// run went in its row (0 the best), −1 nowhere (both −1 from its
    /// creation, `0x1549B8`).
    pub rank: [i32; 2],
}

impl Default for Records {
    fn default() -> Self {
        Records { rows: Vec::new(), slots: Vec::new(), rank: [-1; 2] }
    }
}

impl Records {
    /// The records as a new game starts them (`be_library_init`,
    /// `0x149860`: the defaults copied to `0x535618`), with `result_slot`'s
    /// table.
    pub fn defaults(exe: &ssx3_formats::elf::Image) -> Option<Records> {
        let rows = parse_rows(exe.fixed(DEFAULTS, BYTES)?);
        let t = exe.fixed(SLOTS, 17 * 16)?;
        let word = |o: usize| u32::from_le_bytes([t[o], t[o + 1], t[o + 2], t[o + 3]]);
        let slots = (0..17).map(|e| [(word(16 * e) as i32, word(16 * e + 4)), (word(16 * e + 8) as i32, word(16 * e + 12))]).collect();
        Some(Records { rows, slots, rank: [-1; 2] })
    }

    /// The table as the global save holds it (`0x535618`, 0xA28 bytes, the
    /// copy `save_settings_build` makes): each record's value and character
    /// as words, its name in 12 bytes (zero-padded, cut at 12).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = vec![0; BYTES];
        for (row, d) in self.rows.iter().zip(out.chunks_exact_mut(100)) {
            for (e, r) in row.iter().zip(d.chunks_exact_mut(20)) {
                r[0..4].copy_from_slice(&e.value.to_le_bytes());
                r[4..8].copy_from_slice(&e.character.to_le_bytes());
                let name = e.name.as_bytes();
                let n = name.len().min(12);
                r[8..8 + n].copy_from_slice(&name[..n]);
            }
        }
        out
    }

    /// `save_global_load`'s copy of a global save's records into the table
    /// (0xA28 bytes); `result_slot`'s table is kept. False when `d` is short.
    pub fn load_bytes(&mut self, d: &[u8]) -> bool {
        let Some(d) = d.get(..BYTES) else { return false };
        self.rows = parse_rows(d);
        true
    }

    /// `result_slot` (`0x14AB68`): an event's row by its type. Past event
    /// 16 none; the peak challenges (types 6–11) theirs, type − 6; else the
    /// event's pair whose type matches, or none.
    pub fn slot(&self, event: i32, event_type: u8) -> usize {
        if event > 0x10 {
            return NO_ROW;
        }
        let t = u32::from(event_type);
        if t.wrapping_sub(6) <= 2 || t.wrapping_sub(9) <= 2 {
            return (t - 6) as usize;
        }
        let Some(pairs) = usize::try_from(event).ok().and_then(|e| self.slots.get(e)) else { return NO_ROW };
        pairs.iter().find(|&&(ty, _)| ty == i32::from(event_type)).map_or(NO_ROW, |&(_, s)| s as usize)
    }

    /// `records_row` (`0x14AB20`): the event's row, none for slot 26.
    pub fn row(&self, event: i32, event_type: u8) -> Option<&[Entry; 5]> {
        self.rows.get(self.slot(event, event_type))
    }

    /// `score_record_value` (`0x1551A0`): the event's `i`th value, 0 with
    /// no row.
    pub fn value(&self, event: i32, event_type: u8, i: usize) -> i32 {
        self.row(event, event_type).map_or(0, |r| r[i].value)
    }

    /// `0x155278`: the event's `i`th name ("" with no row, gp−0x1EAC).
    pub fn name(&self, event: i32, event_type: u8, i: usize) -> &str {
        self.row(event, event_type).map_or("", |r| r[i].name.as_str())
    }

    /// `0x155200`: the event's `i`th character, whose first name it gives
    /// (`charDB`'s, `0x530390` + character × 0x88; "" with no row).
    pub fn character(&self, event: i32, event_type: u8, i: usize) -> Option<u32> {
        self.row(event, event_type).map(|r| r[i].character)
    }

    /// Whether a run just entered a row (the finish's `new_record`, the
    /// results' top times): `+0x18` or `+0x1C` ≥ 0.
    pub fn new_record(&self) -> bool {
        self.rank.iter().any(|&r| r >= 0)
    }

    /// `score_submit`'s records (`0x154B28`, from `rider_finish`'s
    /// `0x238230` as each rider crosses the line; nothing for a rider
    /// without a profile). The profile's rank is cleared; a race's or time
    /// challenge's ticks become whole seconds; then, records allowed
    /// (`0x155850`: no rule or cheat set), the run goes in above the first
    /// record it equals or beats (lower in those, higher elsewhere; the
    /// values compared unsigned), the rest moving down and the fifth
    /// dropped, with the rider's character and name, and the profile's
    /// rank is its place. With two humans the other's rank moves down when
    /// it's at or below that place, and goes (−1) past the fifth.
    ///
    /// Not here: the run's statistics kept (`+0x20` + profile × 0xB0) and
    /// the career bests (`score_update_bests`, `0x155490`) and the
    /// character's best (`charsave_set_best`), which count only in World
    /// Circuit.
    pub fn submit(&mut self, run: &Run) {
        let Ok(profile) = usize::try_from(run.profile) else { return };
        if profile >= 2 {
            return;
        }
        self.rank[profile] = -1;
        let event = if run.event == 0x16 { 0 } else { run.event };
        let lower = run.kind == 0 || run.kind == 5;
        let value = if lower { (run.result as f32 * TICK_SECONDS) as i32 } else { run.result as i32 };
        if run.rules {
            return;
        }
        let slot = self.slot(event, run.event_type);
        let Some(row) = self.rows.get_mut(slot) else { return };
        let Some(at) = row.iter().position(|r| if lower { (r.value as u32) >= (value as u32) } else { (value as u32) >= (r.value as u32) }) else { return };
        row[at..].rotate_right(1);
        row[at] = Entry { value, character: run.character, name: run.name.to_string() };
        self.rank[profile] = at as i32;
        if run.humans > 1 {
            let other = &mut self.rank[1 - profile];
            if at as i32 <= *other {
                *other += 1;
                if *other > 4 {
                    *other = -1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(value: i32, name: &str) -> Entry {
        Entry { value, character: 5, name: name.into() }
    }

    /// Snow Jam's row as the disc has it, and `result_slot`'s first pairs.
    fn snow_jam() -> Records {
        let mut rows = vec![std::array::from_fn(|_| Entry::default()); 26];
        rows[12] = [entry(177, "BOMBER"), entry(185, "TRICKY"), entry(191, "SIMON"), entry(204, "JAY"), entry(215, "BADBRAD")];
        rows[17] = [entry(340_000, "SINISA"), entry(280_000, "BRAD"), entry(200_000, "BASIL"), entry(115_000, "CHRIS"), entry(75_000, "RYAN")];
        let mut slots = vec![[(0, 12), (14, 26)]; 17];
        slots[5] = [(1, 17), (14, 26)];
        Records { rows, slots, rank: [-1; 2] }
    }

    #[test]
    fn the_table_goes_to_the_save_and_back() {
        let r = snow_jam();
        let d = r.to_bytes();
        assert_eq!(d.len(), BYTES);
        assert_eq!(&d[12 * 100..12 * 100 + 4], &177i32.to_le_bytes());
        let mut back = Records { rows: Vec::new(), ..snow_jam() };
        assert!(back.load_bytes(&d));
        assert_eq!(back.rows, r.rows);
        assert!(!back.load_bytes(&d[..100]));
    }

    fn race(ticks: u32) -> Run<'static> {
        Run { profile: 0, character: 4, name: "PLAYER 1", event: 0, event_type: 0, kind: 0, result: ticks, humans: 1, rules: false }
    }

    #[test]
    fn rows_by_event_and_type() {
        let r = snow_jam();
        assert_eq!((r.slot(0, 0), r.slot(4, 0), r.slot(5, 1), r.slot(5, 0)), (12, 12, 17, NO_ROW));
        // The peak challenges by their type; past event 16 nothing.
        assert_eq!((r.slot(0, 6), r.slot(14, 11), r.slot(17, 0)), (0, 5, NO_ROW));
        assert_eq!((r.value(0, 0, 0), r.value(0, 0, 4), r.value(17, 0, 0)), (177, 215, 0));
        assert_eq!((r.name(0, 0, 1), r.name(17, 0, 1), r.character(0, 0, 0)), ("TRICKY", "", Some(5)));
    }

    #[test]
    fn a_run_goes_above_the_first_record_it_equals_or_beats() {
        // 3:35 exactly (12,900 ticks: 215.00002 s, truncated) ties the
        // fifth and goes above it; the old fifth drops out.
        let mut r = snow_jam();
        r.submit(&race(12_900));
        assert_eq!(r.rank, [4, -1]);
        assert!(r.new_record());
        assert_eq!((r.value(0, 0, 4), r.name(0, 0, 4), r.character(0, 0, 4)), (215, "PLAYER 1", Some(4)));
        // 3:36 doesn't place, and clears the rank.
        r.submit(&race(12_960));
        assert_eq!(r.rank, [-1, -1]);
        assert!(!r.new_record());
        // 2:50 beats them all; the rest move down.
        r.submit(&race(10_200));
        assert_eq!(r.rank[0], 0);
        let row: Vec<i32> = r.rows[12].iter().map(|e| e.value).collect();
        assert_eq!(row, [170, 177, 185, 191, 204]);
    }

    #[test]
    fn nothing_without_a_profile_or_with_a_rule() {
        let mut r = snow_jam();
        r.submit(&Run { profile: 2, ..race(6_000) });
        assert_eq!((r.rank, r.value(0, 0, 0)), ([-1, -1], 177));
        r.rank = [3, -1];
        r.submit(&Run { rules: true, ..race(6_000) });
        assert_eq!((r.rank, r.value(0, 0, 0)), ([-1, -1], 177));
    }

    #[test]
    fn points_keep_the_highest_and_two_humans_share_the_row() {
        let mut r = snow_jam();
        let style = Run { event: 5, event_type: 1, kind: 1, result: 200_000, ..race(0) };
        r.submit(&style);
        // A tie goes above.
        assert_eq!((r.rank[0], r.value(5, 1, 2), r.value(5, 1, 3)), (2, 200_000, 200_000));
        // The second player beats the first: the first's rank moves down.
        r.submit(&Run { profile: 1, result: 300_000, humans: 2, ..style });
        assert_eq!(r.rank, [3, 1]);
        // And again, past the fifth: gone.
        r.rank = [4, -1];
        r.submit(&Run { profile: 1, result: 400_000, humans: 2, ..style });
        assert_eq!(r.rank, [-1, 0]);
    }

    #[test]
    fn retail_the_disc_s_records() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let exe = ssx3_formats::elf::Image::parse(&std::fs::read(root.join("SLES_516.97")).unwrap()).unwrap();
        let r = Records::defaults(&exe).unwrap();
        assert_eq!(r.rows.len(), 26);
        // Snow Jam's: 2:57 to 3:35; Metro-City's best 2:58; R&B's slope
        // style best 340,000.
        let snow: Vec<i32> = r.rows[12].iter().map(|e| e.value).collect();
        assert_eq!(snow, [177, 185, 191, 204, 215]);
        assert_eq!((r.name(0, 0, 0), r.character(0, 0, 0), r.value(1, 0, 0)), ("BOMBER", Some(5), 178));
        assert_eq!((r.slot(5, 1), r.value(5, 1, 0), r.slot(14, 4), r.slot(16, 5)), (17, 340_000, 6, 11));
    }
}
