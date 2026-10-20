//! The saves' contents (`docs/code/backend.md`, *The character save* and
//! *Saves*): a profile save, one player's ten characters' careers, and the
//! global save, the options, the records and the slots' flags. Both are
//! built as the game builds them for the memory card (`save_profile_build`
//! `0x1529C0`, `save_settings_build` `0x1527C8`) and read back as it reads
//! them (`save_profile_load` `0x152E50`, `save_global_load` `0x152C20`),
//! checksum included; a [`Card`] file holds them in place of the memory
//! card (PLAN.md Phase D).
//!
//! A profile is kept as the bank's bytes (`0x4A66A8` + profile × 0x9B50,
//! ten character records of 0xF88), with accessors for the fields the port
//! reads or writes. A new career fills what `charsave_reset` (`0x151670`)
//! writes, the outfits (`charsave_bolts_init`, from `BOLTPS2.DAT`:
//! [`CareerTables::with_outfits`]) and the trick assignments
//! (`bagt_defaults`) included.

use std::path::Path;

use ssx3_formats::rider::bolt::Bolt;
use ssx3_rider::rivals::Rivalry;

pub mod messages;
pub mod replay;
pub mod rewards;
pub use rewards::{Granted, RewardTables, Session};

/// A profile's bank: ten character records.
pub const BANK: usize = 0x9B50;
/// A character's record in the bank.
pub const RECORD: usize = 0xF88;

/// A character record's Mission part (`mission_save`): the event records
/// and the challenge words, `+0x004` to `+0x278`.
pub const MISSION: std::ops::Range<usize> = 0x004..0x278;
/// A profile save: the name (12), the bank, the slot's byte, the checksum
/// (`0x152C18`).
pub const PROFILE_SAVE: usize = 0x9B61;
/// The global save: the options (0x288), the records (0xA28), six slot
/// words, the checksum (`0x1529B8`).
pub const GLOBAL_SAVE: usize = 0xCCC;
/// The options block (`0x535298`).
pub const OPTIONS: usize = 0x288;
/// The checksum's seed, both saves.
pub const SEED: u16 = 0xFBEA;

/// `crc16_arc` (`0x3E5EB8`): CRC-16/ARC (the reflected 0x8005, the table
/// at `0x450C18`), from `seed`.
pub fn crc16(data: &[u8], seed: u16) -> u16 {
    let mut crc = seed;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
        }
    }
    crc
}

/// What a new career reads from the executable: each character's seven
/// default stats (`chardb_load`: `0x440B00` + character × 7, each + 5,
/// kept at `0x5302D9` + character × 15) and each big challenge's two flag
/// bytes (`0x43EA10`, 88 records of 36 bytes, `+0x1A` and `+0x1B`).
#[derive(Debug, Clone)]
pub struct CareerTables {
    pub stats: [[u8; 7]; 10],
    pub challenges: [(u8, u8); 88],
    /// Each character's outfit states on a new career
    /// ([`new_career_outfit`]), from `BOLTPS2.DAT` ([`Self::with_outfits`]);
    /// empty without it (the states then left zero).
    pub outfits: Vec<Vec<OutfitItem>>,
    /// The trick slots' counts (`0x45AAE4` + slot × 0x14, a u16; 15
    /// slots), which `bagt_defaults` turns into masks.
    pub trick_counts: [u16; 15],
}

impl CareerTables {
    pub fn read(exe: &ssx3_formats::elf::Image) -> Option<CareerTables> {
        let s = exe.fixed(0x440B00, 70)?;
        let c = exe.fixed(0x43EA10, 88 * 36)?;
        let t = exe.fixed(0x45AAE4, 15 * 0x14)?;
        Some(CareerTables {
            stats: std::array::from_fn(|k| std::array::from_fn(|i| s[7 * k + i].wrapping_add(5))),
            challenges: std::array::from_fn(|i| (c[36 * i + 0x1A], c[36 * i + 0x1B])),
            outfits: Vec::new(),
            trick_counts: std::array::from_fn(|k| u16::from_le_bytes([t[0x14 * k], t[0x14 * k + 1]])),
        })
    }

    /// The ten characters' new-career outfits from the outfit data.
    pub fn with_outfits(mut self, bolt: &Bolt) -> CareerTables {
        self.outfits = (0..10).map(|c| new_career_outfit(bolt, c)).collect();
        self
    }
}

/// A character's outfit states on a new career: `charsave_bolts_init`
/// (`0x151AF8`) lists the character's items in file order with no flags,
/// then `charsave_outfit_defaults` (`0x151428`) puts on each default
/// (`outfit_wear`, [`Bolt::wear`]), marks every worn item 0x26 more (0x20,
/// 0x04, 0x02), then goes through the items: a price of 0 owned (0x02), a
/// price of −1 owned and put on; when one was put on that way, every worn
/// item gets 0x06 and every other loses 0x04. (Moby starts in his "Sleekers"
/// that way; Mac's three "II" suits go on and come off again by the links
/// they set off, leaving his default suit.)
/// The items a character's record wears in a race, as `bolt_game_setup`
/// (`0x14D068`) sets them when the race's module loads: every item chosen
/// (0x04) worn too (0x10); for each of the character's hand matches
/// (`hands`, `(character, left, right)`) whose left item is chosen, the
/// right item worn. The ids in the record's order (`rider_outfit_items`
/// `0x11BBE8`). The PDA, which the same step puts on, the rider's set-up
/// adds (`ssx3-game`'s `rider::outfit`).
pub fn race_worn(hands: &[(u32, i16, i16)], character: u8, items: &[OutfitItem]) -> Vec<i16> {
    let mut flags: Vec<u16> = items.iter().map(|i| if i.flags & 0x04 != 0 { i.flags | 0x10 } else { i.flags }).collect();
    let chosen = |id: i16| items.iter().any(|i| i.id as i16 == id && i.flags & 0x04 != 0);
    for &(_, left, right) in hands.iter().filter(|h| h.0 == u32::from(character)) {
        if chosen(left)
            && let Some(k) = items.iter().position(|i| i.id as i16 == right)
        {
            flags[k] |= 0x10;
        }
    }
    items.iter().zip(&flags).filter(|(_, f)| **f & 0x10 != 0).map(|(i, _)| i.id as i16).collect()
}

pub fn new_career_outfit(bolt: &Bolt, character: u8) -> Vec<OutfitItem> {
    let items: Vec<&ssx3_formats::rider::bolt::Item> = bolt.items_of(character).collect();
    let mut flags = vec![0u16; items.len()];
    let mut worn: Vec<i16> = Vec::new();
    // `outfit_wear` changes only the worn bit (0x10).
    let sync = |flags: &mut [u16], worn: &[i16]| {
        for (f, item) in flags.iter_mut().zip(&items) {
            *f = if worn.contains(&item.id) { *f | 0x10 } else { *f & !0x10 };
        }
    };
    for id in bolt.defaults_of(character) {
        bolt.wear(character, id, true, &mut worn, 0);
    }
    sync(&mut flags, &worn);
    for f in flags.iter_mut().filter(|f| **f & 0x10 != 0) {
        *f |= 0x26;
    }
    let mut put_on = false;
    for (k, item) in items.iter().enumerate() {
        let cost = if item.price > 0 { i32::from(item.price) * 10 } else { i32::from(item.price) };
        if cost == 0 {
            flags[k] |= 2;
        } else if cost == -1 {
            flags[k] |= 2;
            bolt.wear(character, item.id, true, &mut worn, 0);
            sync(&mut flags, &worn);
            put_on = true;
        }
    }
    if put_on {
        for f in &mut flags {
            *f = if *f & 0x10 != 0 { *f | 6 } else { *f & !4 };
        }
    }
    items.iter().zip(flags).map(|(i, flags)| OutfitItem { id: i.id as u16, flags }).collect()
}

/// `bagt_defaults` (`0x1505C8`, from `charsave_reset` on `+0xBE6`): the
/// trick assignments' first 15 records of 6 bytes (0x5A bytes cleared
/// first), bytes 0 and 1 of records 0–4 and 9 by the character (the
/// table below, read from its switch; 9 and up as the default), then for
/// each record k the words at `+2` and `+4` the low `counts[k]` bits set,
/// both with bits 0 and 1 cleared, the first also without bit `byte 1`.
pub fn trick_defaults(character: u8, counts: &[u16; 15]) -> [u8; 0x5A] {
    // (byte 0, byte 1) of records 0, 1, 2, 3, 4 and 9.
    const TABLE: [[(u8, u8); 6]; 10] = [
        [(1, 3), (0, 2), (0, 2), (1, 2), (0, 7), (1, 3)],
        [(0, 2), (0, 2), (1, 3), (0, 3), (1, 2), (0, 9)],
        [(1, 3), (1, 3), (0, 2), (0, 2), (0, 8), (1, 3)],
        [(1, 2), (0, 3), (0, 3), (1, 2), (0, 2), (1, 6)],
        [(1, 3), (1, 2), (0, 2), (1, 2), (1, 10), (1, 3)],
        [(0, 2), (0, 3), (0, 2), (0, 2), (0, 3), (1, 7)],
        [(0, 2), (0, 2), (1, 3), (0, 3), (1, 2), (0, 8)],
        [(1, 3), (1, 2), (0, 2), (1, 3), (0, 9), (0, 2)],
        [(1, 3), (1, 2), (0, 3), (1, 2), (0, 3), (0, 10)],
        [(0, 2), (1, 3), (0, 3), (1, 3), (1, 6), (1, 2)],
    ];
    let mut out = [0u8; 0x5A];
    for (&rec, &(a, b)) in [0usize, 1, 2, 3, 4, 9].iter().zip(&TABLE[usize::from(character).min(9)]) {
        out[6 * rec] = a;
        out[6 * rec + 1] = b;
    }
    for (k, &n) in counts.iter().enumerate() {
        let mask = (0..u32::from(n)).fold(0u32, |m, i| m | 1 << (i & 31)) as u16;
        let first = mask & 0xFFFC & !(1u32 << (out[6 * k + 1] & 31)) as u16;
        out[6 * k + 2..6 * k + 4].copy_from_slice(&first.to_le_bytes());
        out[6 * k + 4..6 * k + 6].copy_from_slice(&(mask & 0xFFFC).to_le_bytes());
    }
    out
}

/// `reward_meets` (`0x156AD0`): no medal (0xFF) meets nothing; anything
/// meets no medal held; else a better (smaller) one.
pub fn reward_meets(held: u8, medal: u8) -> bool {
    if medal == 0xFF {
        false
    } else if held == 0xFF {
        true
    } else {
        (medal as i8) < (held as i8)
    }
}

/// Where an event's result goes: the event (its record's first word, 0x16
/// read as 0), its type (`0x535612`), its result record (`result_slot`,
/// `0x14AB68`) and its peak (the record's `+0x54`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventAt {
    pub event: i32,
    pub event_type: u8,
    pub slot: usize,
    pub peak: usize,
}

/// The prize money and platinum targets read from the executable.
#[derive(Debug, Clone)]
pub struct Economy {
    /// `0x4401A0`: 17 records of the event and its prize ÷ 100 for
    /// platinum, gold, silver and bronze.
    prizes: Vec<(i32, [i32; 4])>,
    /// `0x440A80`: two shorts an event (`newrace_platinum_target`).
    targets: Vec<i16>,
}

impl Economy {
    pub fn read(exe: &ssx3_formats::elf::Image) -> Option<Economy> {
        let p = exe.fixed(0x4401A0, 17 * 20)?;
        let i = |d: &[u8], o: usize| i32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
        let prizes = p.chunks_exact(20).map(|r| (i(r, 0), std::array::from_fn(|k| i(r, 4 + 4 * k)))).collect();
        let t = exe.fixed(0x440A80, 0x60)?;
        let targets = t.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
        Some(Economy { prizes, targets })
    }

    /// `econ_prize` (`0x1510B0`) outside the peak challenges (types 6–11,
    /// `newrace_challenge_prize`, not read: 0): the table's prize × 100 for
    /// the event's record (the last that matches) and the medal; 0 for
    /// none.
    pub fn prize(&self, medal: u8, event: i32, event_type: u8) -> u32 {
        if (6..12).contains(&event_type) {
            return 0;
        }
        let mut prize = 0;
        for (e, p) in &self.prizes {
            if *e == event
                && let Some(v) = p.get(usize::from(medal))
            {
                prize = (v * 100) as u32;
            }
        }
        prize
    }

    /// `newrace_platinum_target` (`0x1456A0`): none for the peak challenges
    /// (types 6–11); events 0–13 the second short of the event's pair
    /// (`0x440A82` + event × 4), in seconds for a race (type 0), else × 100
    /// points; the back country (14 on) the same short for the rival time
    /// challenge (type 4) and `0x440A8E` + event × 4's × 100 for the rival
    /// points one (type 5), none for the rest.
    pub fn platinum_target(&self, event: i32, event_type: u8) -> Option<i32> {
        if (6..12).contains(&event_type) {
            return None;
        }
        let short = |base: usize| self.targets.get(base / 2 + 2 * event.max(0) as usize).map(|&s| i32::from(s));
        if event < 14 {
            if event_type != 0 { short(2).map(|s| s * 100) } else { short(2) }
        } else {
            match event_type {
                4 => short(2),
                5 => short(0xE).map(|s| s * 100),
                _ => None,
            }
        }
    }
}

/// A profile: its slot's name and byte `+0x11`, and its bank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// The slot's name (`0x535520` + profile × 0x1C, 12 bytes).
    pub name: String,
    /// The slot's byte `+0x11` (`0x535531` + profile × 0x1C), which the
    /// save keeps at `+0x9B5C` (not traced further).
    pub slot_byte: u8,
    /// The bank's 0x9B50 bytes.
    pub bank: Vec<u8>,
}

fn word(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn put(d: &mut [u8], o: usize, v: u32) {
    d[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// The set-up `score_update_bests` reads: the event's id (the event
/// record's `+0x00`), the type (`0x52FFFA`) and the kind (`0x52FFF8`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BestsAt {
    pub event: u32,
    pub event_type: u8,
    pub kind: u8,
}

/// The levels' thresholds by slot (`0x440AD0`, three shorts each).
const BEST_LEVELS: [[i32; 3]; 8] = [[2500, 12000, 30000], [3, 5, 8], [5, 8, 9], [3, 6, 10], [5, 8, 10], [5, 8, 10], [1500, 5000, 10000], [10, 20, 100]];

/// `score_best_level` (`0x155400`): the level a value reaches in slot
/// `l` (3 at or past the third threshold, else 2 or 1 at or past the
/// second or first, else 0), kept at `+0xBB8` + l when higher.
fn best_level(r: &mut [u8], l: usize, v: i32) {
    let t = BEST_LEVELS[l];
    let level = if v >= t[2] {
        3
    } else if v >= t[1] {
        2
    } else if v >= t[0] {
        1
    } else {
        0
    };
    if (r[0xBB8 + l] as i8) < level {
        r[0xBB8 + l] = level as u8;
    }
}

fn name_bytes(name: &str) -> [u8; 12] {
    let mut out = [0; 12];
    let n = name.len().min(12);
    out[..n].copy_from_slice(&name.as_bytes()[..n]);
    out
}

fn name_of(d: &[u8]) -> String {
    String::from_utf8_lossy(d.split(|&c| c == 0).next().unwrap_or(&[])).into_owned()
}

impl Profile {
    /// A new career for every character (`chardb_load`'s `0x156828(bank,
    /// 1)` → `charsave_reset(record, character, 1)` on a cleared bank).
    pub fn new_career(name: &str, tables: &CareerTables) -> Profile {
        let mut bank = vec![0u8; BANK];
        for (c, r) in bank.chunks_exact_mut(RECORD).enumerate() {
            put(r, 0x000, 1);
            // The big challenges: bit 0 and bit 4 from the table, bit 1 set.
            for (i, &(a, b)) in tables.challenges.iter().enumerate() {
                put(r, 0x118 + 4 * i, u32::from(a & 1) | 2 | (u32::from(b & 1) << 4));
            }
            // The flags: bits 6–19 (the notices to show), then the high
            // word set to 0x11 (bits 32 and 36).
            put(r, 0x278, 0xF_FFC0);
            put(r, 0x27C, 0x11);
            // The two difficulties 1, their counters 0.
            r[0x280..0x288].copy_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0]);
            // The result records: not played, no medal (0xFF).
            for k in 0..26 {
                r[0xAD0 + 8 * k + 1] = 0xFF;
            }
            r[0xBC0] = c as u8;
            r[0xBDF..0xBE6].copy_from_slice(&tables.stats[c]);
            // The outfits (`charsave_bolts_init`): the count, the states,
            // the rest of the 0x20D empty (id 0xFFFF). The index by id
            // (`+0x288`) is a pointer the game rebuilds; kept 0.
            if let Some(items) = tables.outfits.get(c) {
                put(r, 0x28C, items.len() as u32);
                for k in 0..0x20D {
                    let s = items.get(k).copied().unwrap_or(OutfitItem { id: 0xFFFF, flags: 0 });
                    r[0x290 + 4 * k..0x294 + 4 * k].copy_from_slice(&[s.id.to_le_bytes(), s.flags.to_le_bytes()].concat());
                }
            }
            // The trick assignments (`bagt_defaults`).
            r[0xBE6..0xBE6 + 0x5A].copy_from_slice(&trick_defaults(c as u8, &tables.trick_counts));
        }
        let mut p = Profile { name: name.to_string(), slot_byte: 0, bank };
        // The rivalries (`charsave_reset_relations`, `FRIEND_RIVAL`).
        p.set_rivalries(&ssx3_rider::rivals::Relations::default().banks[0]);
        p
    }

    fn record(&self, c: usize) -> &[u8] {
        &self.bank[RECORD * c..RECORD * (c + 1)]
    }

    /// The rivalries (`+0xBC1` + other × 3 of each character's record:
    /// relation, level, points), as `ssx3_rider::rivals::Relations` keeps a
    /// bank's.
    pub fn rivalries(&self) -> [[Rivalry; 10]; 10] {
        std::array::from_fn(|c| {
            let r = self.record(c);
            std::array::from_fn(|o| {
                let b = &r[0xBC1 + 3 * o..];
                Rivalry { relation: b[0] as i8, level: b[1] as i8, points: b[2] as i8 }
            })
        })
    }

    pub fn set_rivalries(&mut self, bank: &[[Rivalry; 10]; 10]) {
        for (c, rs) in bank.iter().enumerate() {
            for (o, r) in rs.iter().enumerate() {
                let at = RECORD * c + 0xBC1 + 3 * o;
                self.bank[at..at + 3].copy_from_slice(&[r.relation as u8, r.level as u8, r.points as u8]);
            }
        }
    }

    /// A character's money (`+0xAC4`) and money earned in all (`+0xAC8`).
    pub fn money(&self, c: usize) -> (i32, i32) {
        (word(self.record(c), 0xAC4) as i32, word(self.record(c), 0xAC8) as i32)
    }

    /// A character's seven stats (`+0xBDF`).
    pub fn stats(&self, c: usize) -> [u8; 7] {
        std::array::from_fn(|i| self.record(c)[0xBDF + i])
    }

    /// A character's stats written back (`econ_buy_stat`, `0x150C90`, adds
    /// a point to one at a time; the lodge's Buy Attributes).
    pub fn set_stats(&mut self, c: usize, stats: [u8; 7]) {
        let at = RECORD * c + 0xBDF;
        self.bank[at..at + 7].copy_from_slice(&stats);
    }

    /// A character's money set, its earnings left (`econ_spend`,
    /// `0x150BB8`, takes from the money only: the shop's purchases).
    pub fn set_money(&mut self, c: usize, money: i32) {
        put(&mut self.bank[RECORD * c..], 0xAC4, money as u32);
    }

    /// The word at `+0x27C` (`charsave_last_place`, `0x146D98`): the
    /// character's last place, 0x11 on a new career.
    pub fn last_place_raw(&self, c: usize) -> u32 {
        word(self.record(c), 0x27C)
    }

    /// A character's events done, a bit per event (`+0xACC`).
    pub fn events_done(&self, c: usize) -> u32 {
        word(self.record(c), 0xACC)
    }

    /// A character's result record by slot (`charsave_result`, `+0xAD0` +
    /// slot × 8): played, best medal (0xFF none), golds or platinums, best
    /// value.
    pub fn result(&self, c: usize, slot: usize) -> (u8, u8, u8, u32) {
        let r = &self.record(c)[0xAD0 + 8 * slot..];
        (r[0], r[1], r[2], word(r, 4))
    }

    /// `charsave_set_best` (`0x1524D0`): the run's value as the result
    /// record's best (`+4`, unsigned) when there is a record (`slot` from
    /// `result_slot`, 26 none), the value isn't 0, and none is held or it
    /// beats it: lower in types 0, 4 and 6–8, higher in the others. True
    /// when kept (`score_submit` puts it at the Score's `+0x10` + profile × 4).
    pub fn set_best(&mut self, c: usize, slot: usize, event_type: u8, value: u32) -> bool {
        if slot >= 26 || value == 0 {
            return false;
        }
        let o = RECORD * c + 0xAD0 + 8 * slot + 4;
        let held = word(&self.bank, o);
        let lower = matches!(event_type, 0 | 4 | 6..=8);
        if held != 0 && !(if lower { value < held } else { held < value }) {
            return false;
        }
        put(&mut self.bank, o, value);
        true
    }

    /// A new career (`+0x000` set by `charsave_reset`): World Circuit then
    /// starts at Happiness, event 14 (`docs/code/frontend.md`).
    pub fn career_new(&self, c: usize) -> bool {
        word(self.record(c), 0x000) != 0
    }

    /// The new-career flag set or cleared (`player_set_career_new`,
    /// `0x145CB0`).
    pub fn set_career_new(&mut self, c: usize, new: bool) {
        put(&mut self.bank, RECORD * c, u32::from(new));
    }

    /// Where World Circuit starts the character (`fe_flow_next` from the
    /// character select): its last place, the word at `+0x27C`
    /// (`0x146D98`), or none on a new career (Happiness, event 14).
    pub fn last_place(&self, c: usize) -> Option<u32> {
        (!self.career_new(c)).then(|| word(self.record(c), 0x27C))
    }

    /// An event's collectibles found, a bit each (the 23 event records of 12
    /// bytes at `+0x004`, the mask at their `+4`; `mission_collectibles`
    /// `0x153778` counts a peak's).
    pub fn collectibles(&self, c: usize, event: usize) -> u64 {
        let r = self.record(c);
        u64::from(word(r, 0x008 + 12 * event)) | u64::from(word(r, 0x00C + 12 * event)) << 32
    }

    /// An event's count of collectibles found (`mission_event_found`
    /// `0x153590`: the signed count byte at `+0x004` + event × 12), none
    /// past the 23 records.
    pub fn collectible_count(&self, c: usize, event: usize) -> i32 {
        if event >= 23 {
            return 0;
        }
        i32::from(self.record(c)[0x004 + 12 * event] as i8)
    }

    /// A collectable found (`mission_collectible_set`, `0x153B70`, from
    /// `group_member_found`): bit `bit` of event record `record`'s mask
    /// (the record NewRace's event + the group's id), then the record's count
    /// byte (`+0x004` + record × 12) the bits set in its 64. Records past the
    /// 23 are left alone.
    pub fn collect(&mut self, c: usize, record: usize, bit: u32) {
        if record >= 23 || bit >= 64 {
            return;
        }
        let mask = self.collectibles(c, record) | 1 << bit;
        let at = RECORD * c + 0x004 + 12 * record;
        put(&mut self.bank, at + 4, mask as u32);
        put(&mut self.bank, at + 8, (mask >> 32) as u32);
        self.bank[at] = mask.count_ones() as u8;
    }

    /// Every event record's mask (the 23 at `+0x004`), for the scripts'
    /// collectables (`mission_collectible_found`, `0x153958`).
    pub fn collectible_masks(&self, c: usize) -> Vec<u64> {
        (0..23).map(|e| self.collectibles(c, e)).collect()
    }

    /// What the Mission interface writes of a character's record into a
    /// replay frame (`mission_save` `0x154858`, through `be_save`): the 23
    /// event records (0x114 bytes at `+0x004`) and the 88 challenge words
    /// (0x160 at `+0x118`).
    pub fn mission_record(&self, c: usize) -> Vec<u8> {
        self.record(c)[MISSION].to_vec()
    }

    /// Those bytes read back (`mission_load` `0x154908`, `be_load`).
    pub fn set_mission_record(&mut self, c: usize, bytes: &[u8]) {
        if bytes.len() == MISSION.len() {
            let at = RECORD * c;
            self.bank[at + MISSION.start..at + MISSION.end].copy_from_slice(bytes);
        }
    }

    /// A big challenge's word (`+0x118` + challenge × 4, 88 of them): bit 0
    /// available, bit 1 set at a new career, bit 3 done, bit 4 from the
    /// challenge's table.
    pub fn big_challenge(&self, c: usize, challenge: usize) -> u32 {
        word(self.record(c), 0x118 + 4 * challenge)
    }

    /// A big challenge's word written (the mission interface's bit
    /// setters, `0x154080`–`0x154240`); nothing past the 88.
    pub fn set_big_challenge(&mut self, c: usize, challenge: usize, w: u32) {
        if challenge < 88 {
            put(&mut self.bank[RECORD * c..], 0x118 + 4 * challenge, w);
        }
    }

    /// The 64 flag bits at `+0x278`: bits 6–19 the notices still to show
    /// (12 and 13 the peak 2 and 3 passes not yet given, `econ_set_flag`).
    pub fn flags(&self, c: usize) -> u64 {
        let r = self.record(c);
        u64::from(word(r, 0x278)) | u64::from(word(r, 0x27C)) << 32
    }

    /// A difficulty, 0–2, and its counter (`newplayer_difficulty`
    /// `0x147CB8`: `which` 0 the freestyle one, `+0x284`/`+0x286`; else
    /// `+0x280`/`+0x282`).
    pub fn difficulty(&self, c: usize, which: usize) -> (i16, i16) {
        let r = self.record(c);
        let o = if which == 0 { 0x284 } else { 0x280 };
        (i16::from_le_bytes([r[o], r[o + 1]]), i16::from_le_bytes([r[o + 2], r[o + 3]]))
    }

    /// The character's outfit items (`charsave_bolts_init` `0x151AF8`: the
    /// count at `+0x28C`, then up to 0x20D states of an item id and its
    /// flags at `+0x290`).
    pub fn outfit_items(&self, c: usize) -> Vec<OutfitItem> {
        let r = self.record(c);
        let n = (word(r, 0x28C) as usize).min(0x20D);
        (0..n)
            .map(|i| {
                let o = 0x290 + 4 * i;
                OutfitItem { id: u16::from_le_bytes([r[o], r[o + 1]]), flags: u16::from_le_bytes([r[o + 2], r[o + 3]]) }
            })
            .collect()
    }

    /// The character's outfit states written back (the outfit shop's
    /// `outfit_equip`, `outfit_commit` change them in place): the count at
    /// `+0x28C` and the states at `+0x290`, at most 0x20D.
    pub fn set_outfit_items(&mut self, c: usize, items: &[OutfitItem]) {
        let n = items.len().min(0x20D);
        let r = &mut self.bank[RECORD * c..RECORD * (c + 1)];
        put(r, 0x28C, n as u32);
        for (i, item) in items.iter().take(n).enumerate() {
            let o = 0x290 + 4 * i;
            r[o..o + 2].copy_from_slice(&item.id.to_le_bytes());
            r[o + 2..o + 4].copy_from_slice(&item.flags.to_le_bytes());
        }
    }

    /// The ids of the character's items worn (flag 0x10), in the record's
    /// order: what `rider_outfit_items` (`0x11BBE8`) gives the rider's
    /// set-up.
    pub fn worn(&self, c: usize) -> Vec<i16> {
        self.outfit_items(c).iter().filter(|i| i.worn()).map(|i| i.id as i16).collect()
    }

    /// The trick assignments' first 15 records (`+0xBE6`, 6 bytes each;
    /// `bagt_defaults` fills them on a new career).
    pub fn trick_assignments(&self, c: usize) -> &[u8] {
        &self.record(c)[0xBE6..0xBE6 + 0x5A]
    }

    /// The uber tricks' screen's changes committed (`bagt_commit`
    /// `0x14F9D0`): the 15 records written back.
    pub fn set_trick_assignments(&mut self, c: usize, records: &[u8; 0x5A]) {
        self.bank[RECORD * c + 0xBE6..RECORD * c + 0xBE6 + 0x5A].copy_from_slice(records);
    }

    /// One of the 64 flag bits at `+0x278` set or cleared (as
    /// `career_challenge_intro_set_shown`, `0x146320`, writes bits 0–5).
    pub fn set_flag(&mut self, c: usize, bit: u32, on: bool) {
        let mask = 1u64 << (bit & 63);
        let f = if on { self.flags(c) | mask } else { self.flags(c) & !mask };
        put(&mut self.bank[RECORD * c..], 0x278, f as u32);
        put(&mut self.bank[RECORD * c..], 0x27C, (f >> 32) as u32);
    }

    /// `econ_set_flag` (`0x150BF8`) for character `c`: a peak's pass given
    /// (`on`) or not, `which` 1 peak 2's (bit 12 of `+0x278` cleared when
    /// given), 2 peak 3's (bit 13); any other `which` changes nothing.
    pub fn econ_set_flag(&mut self, c: usize, which: u32, on: bool) {
        match which {
            1 => self.set_flag(c, 12, !on),
            2 => self.set_flag(c, 13, !on),
            _ => {}
        }
    }

    /// `charsave_set_event_done` (`0x1524A0`): an event's bit of `+0xACC`
    /// set or cleared.
    pub fn set_event_done(&mut self, c: usize, event: u32, done: bool) {
        let bit = 1u32 << (event & 31);
        let w = self.events_done(c);
        put(&mut self.bank[RECORD * c..], 0xACC, if done { w | bit } else { w & !bit });
    }

    /// Adds to a character's money and its earnings (`econ_add_money`,
    /// `0x150B00`).
    pub fn add_money(&mut self, c: usize, amount: i32) {
        let (money, earned) = self.money(c);
        put(&mut self.bank[RECORD * c..], 0xAC4, money.wrapping_add(amount) as u32);
        put(&mut self.bank[RECORD * c..], 0xAC8, earned.wrapping_add(amount) as u32);
    }

    /// `charsave_set_medal` (`0x152598`): a medal (0 platinum … 3 bronze)
    /// won at the event whose result record is `slot` (`result_slot`,
    /// `0x14AB68`; 26 none) of `event_type`, on `peak` (the event record's
    /// `+0x54`). Nothing for no medal (0xFF) or no record. The record
    /// played; a gold or platinum counted (`+2`); a held medal replaced only
    /// by a better one (true then); a first medal counted toward its peak,
    /// a race's at `+0xBA0` + peak × 8, a trick event's (types 1–3) at
    /// `+0xBA4` + peak × 8 (words), and kept (true).
    pub fn set_medal(&mut self, c: usize, slot: usize, event_type: u8, peak: usize, medal: u8) -> bool {
        if medal == 0xFF || slot >= 26 {
            return false;
        }
        let r = &mut self.bank[RECORD * c..RECORD * (c + 1)];
        let at = 0xAD0 + 8 * slot;
        r[at] = 1;
        if medal < 2 {
            let golds = u16::from_le_bytes([r[at + 2], r[at + 3]]).wrapping_add(1);
            r[at + 2..at + 4].copy_from_slice(&golds.to_le_bytes());
        }
        let held = r[at + 1];
        if held != 0xFF {
            if (medal as i8) < (held as i8) {
                r[at + 1] = medal;
                return true;
            }
            return false;
        }
        let count = match event_type {
            0 => Some(0xBA0),
            1..=3 => Some(0xBA4),
            _ => None,
        };
        if let Some(o) = count {
            let o = o + 8 * peak;
            put(r, o, word(r, o).wrapping_add(1));
        }
        r[at + 1] = medal;
        true
    }

    /// `newplayer_difficulty_up` (`0x147D20`): the counter of a difficulty
    /// (`which` 0 the freestyle one, `+0x284`/`+0x286`; else the race's,
    /// `+0x280`/`+0x282`) one up; at 2 the difficulty rises (to at most 2)
    /// and the counter goes back to 0.
    pub fn difficulty_up(&mut self, c: usize, which: usize) {
        let (mut d, n) = self.difficulty(c, which);
        let mut n = n.wrapping_add(1);
        if n > 1 {
            if d < 2 {
                d += 1;
            }
            n = 0;
        }
        self.set_difficulty(c, which, d, n);
    }

    /// `newplayer_difficulty_down` (`0x147E18`): the counter one down; at
    /// −2 the difficulty falls (to at least 0) and the counter goes back
    /// to 0.
    pub fn difficulty_down(&mut self, c: usize, which: usize) {
        let (mut d, n) = self.difficulty(c, which);
        let mut n = n.wrapping_sub(1);
        if n < -1 {
            if d > 0 {
                d -= 1;
            }
            n = 0;
        }
        self.set_difficulty(c, which, d, n);
    }

    fn set_difficulty(&mut self, c: usize, which: usize, d: i16, n: i16) {
        let o = RECORD * c + if which == 0 { 0x284 } else { 0x280 };
        self.bank[o..o + 2].copy_from_slice(&d.to_le_bytes());
        self.bank[o + 2..o + 4].copy_from_slice(&n.to_le_bytes());
    }

    /// `reward_event_result` (`0x159258`) as far as the port has it: the
    /// event's prize for the medal (`econ_prize`); a medal no better than
    /// the one held (`reward_meets`, `0x156AD0`) recorded and half the prize
    /// paid (the unsigned halving), a better one paid in full and recorded
    /// (`charsave_set_medal`); the money through `reward_pay_prize`
    /// (`0x159888`: the character's money and earnings). Returns the prize
    /// paid, which the Reward interface keeps at `+0x10` (and the medal at
    /// `+0x14`). The milestones (an event's first gold, a path done, the
    /// mountain mastered, the earnings goals), the path notices at `+0x278`
    /// and the PDA's messages (`0x1E1E18`, `0x1E1C58`, `0x1E23B8`) aren't
    /// here (`docs/deviations.md`, *The back end*).
    pub fn event_result(&mut self, c: usize, econ: &Economy, at: EventAt, medal: u8) -> u32 {
        let held = self.result(c, at.slot).1;
        let mut prize = econ.prize(medal, at.event, at.event_type);
        if !reward_meets(held, medal) {
            self.set_medal(c, at.slot, at.event_type, at.peak, medal);
            prize >>= 1;
            self.add_money(c, prize as i32);
        } else {
            self.add_money(c, prize as i32);
            self.set_medal(c, at.slot, at.event_type, at.peak, medal);
        }
        prize
    }

    /// A peak's medal counts (`+0xBA0` + peak × 8: its races, then its
    /// slope style, big air and half pipe), as the bytes stand.
    pub fn peak_medals(&self, c: usize, peak: usize) -> [u8; 8] {
        std::array::from_fn(|i| self.record(c)[0xBA0 + 8 * peak + i])
    }

    /// The eight career-best levels, 0–3 (`+0xBB8`, `score_best_level`).
    pub fn best_levels(&self, c: usize) -> [u8; 8] {
        std::array::from_fn(|i| self.record(c)[0xBB8 + i])
    }

    /// The ten career bests: value and event (`+0xDE4`, 8 bytes each).
    pub fn career_bests(&self, c: usize) -> [(u32, u32); 10] {
        let r = self.record(c);
        std::array::from_fn(|i| (word(r, 0xDE4 + 8 * i), word(r, 0xDE8 + 8 * i)))
    }

    /// `score_update_bests` (`0x155490`), World Circuit's (the caller
    /// checks the mode): character `c`'s ten bests (`+0xDE4` + i × 8: the
    /// value, then the event's id, 0x16 as 0) from the run's statistics,
    /// each taken when at or above the best held (signed), its level
    /// raised (`score_best_level`); in free ride (type 12) only the last
    /// two. 0 knockdowns (level 3), 1 Ubers, 2 Ubers at trick level 6 or
    /// more (5), 3 Uber grinds (4), 4 the best combo (7), 5–7 the longest
    /// stall, rail and air time rounded (`+ 0.5`, truncated; levels 1, 0,
    /// 2); 8 a race's time (whole seconds, above 0, with the set-up's type
    /// 0, the lower kept, 0 as none); 9 a trick event's score (above 0, in
    /// types 1–3 or kind 6; level 6 by the score ÷ 100). Then `+0xE34`, the
    /// best combo again. `time` and `score` −1 for none
    /// (`score_update_bests_wc`'s call).
    pub fn update_bests(&mut self, c: usize, s: &ssx3_rider::trick::RunStats, at: BestsAt, score: i32, time: i32) {
        let event = if at.event == 0x16 { 0 } else { at.event };
        let r = &mut self.bank[RECORD * c..RECORD * (c + 1)];
        let round = |v: f32| (v + 0.5) as i32;
        let start = if at.event_type == 12 { 8 } else { 0 };
        for i in start..10 {
            let o = 0xDE4 + 8 * i;
            let held = word(r, o) as i32;
            let (value, level) = match i {
                0 => (s.knockdowns as i32, Some(3)),
                1 => (s.uber_tricks as i32, None),
                2 => (s.high_ubers as i32, Some(5)),
                3 => (s.uber_grinds as i32, Some(4)),
                4 => (s.best_combo as i32, Some(7)),
                5 => (round(s.longest_stall), Some(1)),
                6 => (round(s.longest_rail), Some(0)),
                7 => (round(s.longest_air), Some(2)),
                8 => {
                    if time > 0 && at.event_type == 0 && (held == 0 || time <= held) {
                        put(r, o, time as u32);
                        put(r, o + 4, event);
                    }
                    continue;
                }
                _ => {
                    if score > 0 && ((1..=3).contains(&at.event_type) || at.kind == 6) && held <= score {
                        put(r, o, score as u32);
                        put(r, o + 4, event);
                        best_level(r, 6, score / 100);
                    }
                    continue;
                }
            };
            if held <= value {
                put(r, o, value as u32);
                put(r, o + 4, event);
                if let Some(l) = level {
                    best_level(r, l, value);
                }
            }
        }
        if word(r, 0xE34) as i32 <= s.best_combo as i32 {
            put(r, 0xE34, s.best_combo);
        }
    }

    /// The milestones granted, a bit each (`+0xF28`, 32;
    /// `reward_grant_milestone` `0x159D40`).
    pub fn milestones(&self, c: usize) -> u32 {
        word(self.record(c), 0xF28)
    }

    /// Whether item `i` of a kind of unlock is owned (`reward_pick_unowned`
    /// `0x1570F0`: bit `i % 8` of byte `i / 8` from the kind's offset).
    pub fn owns(&self, c: usize, kind: Unlock, i: usize) -> bool {
        self.record(c).get(kind.offset() + i / 8).is_some_and(|b| b >> (i % 8) & 1 != 0)
    }

    /// `save_profile_build` (`0x1529C0`): the name (12 bytes), the bank,
    /// the slot's byte at `+0x9B5C`, and at `+0x9B5D` (unaligned) the
    /// checksum of everything before it as a word.
    pub fn to_card(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(PROFILE_SAVE);
        out.extend_from_slice(&name_bytes(&self.name));
        out.extend_from_slice(&self.bank);
        out.push(self.slot_byte);
        let crc = crc16(&out, SEED);
        out.extend_from_slice(&u32::from(crc).to_le_bytes());
        out
    }

    /// `save_profile_load` (`0x152E50`): nothing unless the checksum
    /// matches. (The game keeps each record's outfit pointer, `+0x288`,
    /// across the copy and rebuilds the outfits, `0x151628`; the port has
    /// neither.)
    pub fn from_card(d: &[u8]) -> Option<Profile> {
        if d.len() != PROFILE_SAVE || u32::from(crc16(&d[..PROFILE_SAVE - 4], SEED)) != word(d, PROFILE_SAVE - 4) {
            return None;
        }
        Some(Profile { name: name_of(&d[..12]), slot_byte: d[12 + BANK], bank: d[12..12 + BANK].to_vec() })
    }
}

/// An outfit item's state in a character's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutfitItem {
    /// The item's id (0xFFFF: none).
    pub id: u16,
    /// 0x10 worn, 0x02 owned (`charsave_outfit_defaults` `0x151428`).
    pub flags: u16,
}

impl OutfitItem {
    pub fn owned(&self) -> bool {
        self.flags & 0x02 != 0
    }

    pub fn worn(&self) -> bool {
        self.flags & 0x10 != 0
    }
}

/// The kinds of unlocks `reward_pick_unowned` (`0x1570F0`) reads, by its
/// kind argument 3–7.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlock {
    /// 43, at `+0xF30`.
    Posters,
    /// 116, at `+0xF36`.
    Cards,
    /// 100, at `+0xF45`.
    Art,
    /// At `+0xF52`.
    Videos,
    /// 28, at `+0xF53`.
    Figures,
}

impl Unlock {
    fn offset(self) -> usize {
        match self {
            Unlock::Posters => 0xF30,
            Unlock::Cards => 0xF36,
            Unlock::Art => 0xF45,
            Unlock::Videos => 0xF52,
            Unlock::Figures => 0xF53,
        }
    }
}

/// The global save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Global {
    /// The options block (`0x535298`, 0x288 bytes): the working block at
    /// `0x535010` as last committed, the options word first.
    pub options: Vec<u8>,
    /// The records (`0x535618`, `ssx3_hud::records::Records::to_bytes`).
    pub records: Vec<u8>,
    /// Each of the six slots (`0x535520` + slot × 0x1C): bit 0 the slot's
    /// flag bit 1 (`+0x10`), bits 1–8 its byte `+0x13`; the bits above
    /// whatever the build's stack held (zero here).
    pub slots: [u32; 6],
}

impl Global {
    /// A global save of the records, the options and slots cleared.
    pub fn new(records: &ssx3_hud::records::Records) -> Global {
        Global { options: vec![0; OPTIONS], records: records.to_bytes(), slots: [0; 6] }
    }

    /// The options word (`0x535010`), the block's first word: the Option
    /// interface's commit (`0x14F2A8`) copies the 0x288 bytes from
    /// `0x535010` to `0x535298`, and its `+0x14` copies them back.
    pub fn options_word(&self) -> u32 {
        if self.options.len() >= 4 { word(&self.options, 0) } else { 0 }
    }

    pub fn set_options_word(&mut self, w: u32) {
        self.options.resize(OPTIONS, 0);
        put(&mut self.options, 0, w);
    }

    /// `save_settings_build` (`0x1527C8`).
    pub fn to_card(&self) -> Vec<u8> {
        let mut out = vec![0u8; GLOBAL_SAVE];
        let n = self.options.len().min(OPTIONS);
        out[..n].copy_from_slice(&self.options[..n]);
        let n = self.records.len().min(ssx3_hud::records::BYTES);
        out[OPTIONS..OPTIONS + n].copy_from_slice(&self.records[..n]);
        for (i, &s) in self.slots.iter().enumerate() {
            put(&mut out, 0xCB0 + 4 * i, s);
        }
        let crc = crc16(&out[..GLOBAL_SAVE - 4], SEED);
        put(&mut out, GLOBAL_SAVE - 4, u32::from(crc));
        out
    }

    /// `save_global_load` (`0x152C20`): nothing unless the checksum
    /// matches.
    pub fn from_card(d: &[u8]) -> Option<Global> {
        if d.len() != GLOBAL_SAVE || u32::from(crc16(&d[..GLOBAL_SAVE - 4], SEED)) != word(d, GLOBAL_SAVE - 4) {
            return None;
        }
        Some(Global {
            options: d[..OPTIONS].to_vec(),
            records: d[OPTIONS..OPTIONS + ssx3_hud::records::BYTES].to_vec(),
            slots: std::array::from_fn(|i| word(d, 0xCB0 + 4 * i)),
        })
    }
}

/// The memory card's stand-in: a file holding the card's saves, each as the
/// game builds it: the global save (the settings, `BESLES-51697SET0001`)
/// and up to six profile saves (`GAM0001`–`GAM0006`; the manager's count
/// per kind, `+0xEC`: 4 replays, 6 profiles, 1 settings), with each profile
/// file's modification date as the card's directory keeps it (what the
/// start-up's load reads, [`Card::newest_profile`]). Beside them it keeps
/// the profile in memory (the career) and the file it was loaded from or
/// saved to, which [`Card::commit`] writes back. Its layout is the port's:
/// `SSX3CRD3`, then the global save and the six profile saves, each as a
/// length word (0 for none) and its bytes, each profile save followed by
/// its date ([`CardDate`], 8 bytes). (`SSX3CRD2` had no dates; `SSX3CARD`,
/// the first layout, held the global save and one profile, read as file
/// 0.)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Card {
    pub global: Option<Global>,
    /// The profile in memory: the career the game plays (the back end's
    /// bank 0), loaded from or saved to `files[slot]`.
    pub profile: Option<Profile>,
    /// The card's profile saves by file.
    pub files: [Option<Profile>; PROFILE_FILES],
    /// Each profile file's modification date (none: an older layout's).
    pub dates: [Option<CardDate>; PROFILE_FILES],
    /// The file the profile in memory belongs to.
    pub slot: usize,
    /// The card's replay files (`BESLES-51697-REP1`–`4`, 0x80000 bytes
    /// each: [`replay::ReplayFile`]) and their dates.
    pub replays: [Option<Vec<u8>>; replay::REPLAY_FILES],
    pub replay_dates: [Option<CardDate>; replay::REPLAY_FILES],
}

/// A file's modification date as the PS2's card directory holds it (the
/// device's record per file: `+0x213` the second, `+0x214` the minute,
/// `+0x215` the hour, `+0x216` the day, `+0x217` the month, `+0x218` the
/// year as a halfword). The port's clock is UTC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl CardDate {
    /// Now, from the system clock (UTC).
    pub fn now() -> CardDate {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        CardDate::from_unix(secs)
    }

    /// The civil date of `secs` since 1970 (UTC).
    pub fn from_unix(secs: u64) -> CardDate {
        let days = (secs / 86_400) as i64;
        let rem = secs % 86_400;
        // Days to a civil date (the proleptic Gregorian calendar, years
        // from March).
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as u16;
        CardDate { year, month, day, hour: (rem / 3600) as u8, minute: (rem / 60 % 60) as u8, second: (rem % 60) as u8 }
    }

    fn to_bytes(self) -> [u8; 8] {
        let y = self.year.to_le_bytes();
        [y[0], y[1], self.month, self.day, self.hour, self.minute, self.second, 0]
    }

    fn from_bytes(b: &[u8]) -> Option<CardDate> {
        let b = b.get(..8)?;
        Some(CardDate { year: u16::from_le_bytes([b[0], b[1]]), month: b[2], day: b[3], hour: b[4], minute: b[5], second: b[6] })
    }

    /// The device's comparison (`0x2C6220`): by year, month and day, then
    /// the time of day in seconds.
    fn key(self) -> (u16, u8, u8, u32) {
        (self.year, self.month, self.day, u32::from(self.hour) * 3600 + u32::from(self.minute) * 60 + u32::from(self.second))
    }
}

/// The profile saves a card holds (the manager's `+0xEC` for kind 1).
pub const PROFILE_FILES: usize = 6;

const MAGIC: &[u8; 8] = b"SSX3CARD";
const MAGIC2: &[u8; 8] = b"SSX3CRD2";
const MAGIC3: &[u8; 8] = b"SSX3CRD3";
/// The replay files after the profiles (a card file without them has none).
const REPLAYS: &[u8; 8] = b"SSX3REPL";

impl Card {
    /// The profile in memory written into its file, dated now.
    pub fn commit(&mut self) {
        self.commit_at(CardDate::now());
    }

    /// [`Card::commit`] at `date`.
    pub fn commit_at(&mut self, date: CardDate) {
        if let Some(p) = &self.profile {
            let slot = self.slot.min(PROFILE_FILES - 1);
            self.files[slot] = Some(p.clone());
            self.dates[slot] = Some(date);
        }
    }

    /// The newest profile file (the device's `+0x8C`, `0x2C6220`, with a
    /// card in the port: of the six files with a name and not corrupt, the
    /// one modified last, an earlier file kept on a tie; the port drops a
    /// corrupt one as it reads the card). A file without a date (an older
    /// layout's) counts as the oldest.
    pub fn newest_profile(&self) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, f) in self.files.iter().enumerate() {
            if f.is_none() {
                continue;
            }
            let key = self.dates[i].unwrap_or_default().key();
            if best.is_none_or(|b| self.dates[b].unwrap_or_default().key() < key) {
                best = Some(i);
            }
        }
        best
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC3.to_vec();
        let put = |out: &mut Vec<u8>, save: Option<Vec<u8>>| {
            let save = save.unwrap_or_default();
            out.extend_from_slice(&(save.len() as u32).to_le_bytes());
            out.extend_from_slice(&save);
        };
        put(&mut out, self.global.as_ref().map(Global::to_card));
        for (f, d) in self.files.iter().zip(&self.dates) {
            put(&mut out, f.as_ref().map(Profile::to_card));
            out.extend_from_slice(&d.unwrap_or_default().to_bytes());
        }
        if self.replays.iter().any(Option::is_some) {
            out.extend_from_slice(REPLAYS);
            for (f, d) in self.replays.iter().zip(&self.replay_dates) {
                put(&mut out, f.clone());
                out.extend_from_slice(&d.unwrap_or_default().to_bytes());
            }
        }
        out
    }

    /// The first replay file free, else none.
    pub fn free_replay(&self) -> Option<usize> {
        self.replays.iter().position(Option::is_none)
    }

    /// The card's saves; one that fails its checksum is left out, as the
    /// game refuses it. No profile is in memory: the start-up's load
    /// chooses it ([`Card::newest_profile`]).
    pub fn from_bytes(d: &[u8]) -> Option<Card> {
        let (mut rest, files, dated) = if let Some(r) = d.strip_prefix(MAGIC3.as_slice()) {
            (r, PROFILE_FILES, true)
        } else if let Some(r) = d.strip_prefix(MAGIC2.as_slice()) {
            (r, PROFILE_FILES, false)
        } else {
            (d.strip_prefix(MAGIC.as_slice())?, 1, false)
        };
        fn save<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
            let n = rest.get(..4).map(|w| word(w, 0) as usize)?;
            let s = rest.get(4..4 + n)?;
            *rest = &rest[4 + n..];
            Some(s)
        }
        let global = Global::from_card(save(&mut rest)?);
        let mut card = Card { global, ..Card::default() };
        for i in 0..files {
            card.files[i] = Profile::from_card(save(&mut rest)?);
            if dated {
                let date = CardDate::from_bytes(rest)?;
                rest = &rest[8..];
                card.dates[i] = Some(date).filter(|d| d.year != 0 && card.files[i].is_some());
            }
        }
        if let Some(mut r) = rest.strip_prefix(REPLAYS.as_slice()) {
            for i in 0..replay::REPLAY_FILES {
                let f = save(&mut r)?;
                card.replays[i] = Some(f.to_vec()).filter(|f| replay::ReplayFile::from_card(f).is_some());
                let date = CardDate::from_bytes(r)?;
                r = &r[8..];
                card.replay_dates[i] = Some(date).filter(|d| d.year != 0 && card.replays[i].is_some());
            }
        }
        Some(card)
    }

    /// The card in the file at `path`; an empty card when there's none.
    pub fn load(path: &Path) -> std::io::Result<Card> {
        match std::fs::read(path) {
            Ok(d) => Card::from_bytes(&d).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not a card file")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Card::default()),
            Err(e) => Err(e),
        }
    }

    /// The card written to `path`, whole or not at all: into a file beside
    /// it, then renamed over it, so a write cut short leaves the card as it
    /// was. The file it replaces is kept first as [`Card::backup_path`]
    /// (one generation), copied in the same way, so `path` is never absent.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let with = |suffix: &str| -> std::io::Result<std::path::PathBuf> {
            let mut name = path.file_name().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no file name"))?.to_os_string();
            name.push(suffix);
            Ok(path.with_file_name(name))
        };
        let temp = with(".tmp")?;
        if path.is_file() {
            let bak_temp = with(".bak.tmp")?;
            std::fs::copy(path, &bak_temp).and_then(|_| std::fs::rename(&bak_temp, Card::backup_path(path))).inspect_err(|_| {
                let _ = std::fs::remove_file(&bak_temp);
            })?;
        }
        std::fs::write(&temp, self.to_bytes()).and_then(|()| std::fs::rename(&temp, path)).inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
    }

    /// Where [`Card::save`] keeps the card it replaces: `<file>.bak`.
    pub fn backup_path(path: &Path) -> std::path::PathBuf {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".bak");
        path.with_file_name(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card written whole through the file beside it, which is gone after.
    #[test]
    fn save_replaces_the_file_whole() {
        let dir = std::env::temp_dir().join(format!("ssx3-save-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("card.bin");
        std::fs::write(&path, b"old").unwrap();
        let card = Card::default();
        card.save(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), card.to_bytes());
        assert!(!dir.join("card.bin.tmp").exists());
        assert!(Card::load(&path).is_ok());
        // The file replaced is kept as the backup, one generation.
        assert_eq!(std::fs::read(dir.join("card.bin.bak")).unwrap(), b"old");
        let mut newer = Card::default();
        newer.replays[0] = Some(vec![1, 2, 3]);
        newer.save(&path).unwrap();
        assert_ne!(newer.to_bytes(), card.to_bytes());
        assert_eq!(std::fs::read(dir.join("card.bin.bak")).unwrap(), card.to_bytes());
        assert_eq!(std::fs::read(&path).unwrap(), newer.to_bytes());
        assert!(!dir.join("card.bin.bak.tmp").exists());
        // A write that can't be made leaves an error, not a panic.
        assert!(card.save(&dir.join("missing").join("card.bin")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tables() -> CareerTables {
        CareerTables { stats: [[5; 7]; 10], challenges: [(1, 0); 88], outfits: Vec::new(), trick_counts: [0; 15] }
    }

    /// `score_update_bests`: the bests taken at or above the held, their
    /// levels by the thresholds; a race's time the lower; free ride only the
    /// last two; `charsave_set_best` by the type's direction.
    #[test]
    fn career_bests() {
        let mut p = Profile::new_career("A", &tables());
        let s = ssx3_rider::trick::RunStats { knockdowns: 6, uber_tricks: 2, best_combo: 12, longest_rail: 12_499.5, longest_air: 7.4, ..Default::default() };
        let race = BestsAt { event: 3, event_type: 0, kind: 0 };
        p.update_bests(1, &s, race, -1, 200);
        p.update_bests(1, &s, race, -1, 210);
        let b = p.career_bests(1);
        assert_eq!(b[0], (6, 3));
        assert_eq!(b[1], (2, 3));
        assert_eq!(b[4], (12, 3));
        assert_eq!(b[6].0, 12_500);
        assert_eq!(b[7].0, 7);
        assert_eq!(b[8], (200, 3));
        assert_eq!(b[9], (0, 0));
        // Rail 12,500 cm level 2, knockdowns 6 level 2, combo 12 level 1,
        // air 7 s level 1.
        assert_eq!(p.best_levels(1), [2, 0, 1, 2, 0, 0, 0, 1]);
        // Free ride (type 12): only the time and score; a trick score.
        let more = ssx3_rider::trick::RunStats { knockdowns: 9, ..s };
        p.update_bests(1, &more, BestsAt { event: 0x16, event_type: 12, kind: 4 }, 6000, -1);
        assert_eq!(p.career_bests(1)[0].0, 6);
        p.update_bests(1, &more, BestsAt { event: 5, event_type: 1, kind: 1 }, 6000, -1);
        assert_eq!(p.career_bests(1)[9], (6000, 5));
        assert_eq!(p.best_levels(1)[6], 0);
        p.update_bests(1, &more, BestsAt { event: 5, event_type: 1, kind: 1 }, 600_000, -1);
        assert_eq!(p.best_levels(1)[6], 2);
        // The event's best: a race's lower, a trick event's higher.
        assert!(p.set_best(1, 12, 0, 200));
        assert!(!p.set_best(1, 12, 0, 201));
        assert!(p.set_best(1, 12, 0, 190));
        assert!(p.set_best(1, 17, 1, 500));
        assert!(!p.set_best(1, 17, 1, 400));
        assert!(!p.set_best(1, 26, 1, 900));
    }

    /// The lodge's purchases: stats and money written, the earnings kept;
    /// a new career's last place 0x11.
    #[test]
    fn purchases() {
        let mut p = Profile::new_career("A", &tables());
        p.add_money(3, 5000);
        p.set_money(3, 4000);
        p.set_stats(3, [6, 5, 5, 7, 5, 5, 5]);
        assert_eq!((p.money(3), p.stats(3)[3], p.stats(2)[3]), ((4000, 5000), 7, 5));
        assert_eq!(p.last_place_raw(0), 0x11);
    }

    /// A collectable found sets its bit and the record's count; the
    /// explore goal moves on to the next tier as the count reaches it.
    #[test]
    fn the_earnings_pass_messages() {
        let mut p = Profile::new_career("A", &tables());
        let mut draw = || 0;
        p.mail_earnings_pass(2, [100, 200], 150, &mut draw);
        p.mail_earnings_pass(2, [100, 200], 150, &mut draw);
        assert_eq!(p.mailbox(2).entries.iter().map(|e| e.0).collect::<Vec<_>>(), [0xF7]);
        p.mail_earnings_pass(2, [100, 200], 200, &mut draw);
        assert_eq!(p.mailbox(2).entries.len(), 2);
    }

    #[test]
    fn the_aggression_messages() {
        let mut p = Profile::new_career("A", &tables());
        let mut draw = || 0;
        p.mail_aggression(2, 2, 30, &mut draw);
        p.mail_aggression(2, 3, 15, &mut draw);
        assert!(p.mailbox(2).entries.is_empty());
        p.mail_aggression(2, 3, 16, &mut draw);
        p.mail_aggression(2, 3, 16, &mut draw);
        assert_eq!(p.mailbox(2).entries.iter().map(|e| e.0 as usize).collect::<Vec<_>>(), [ssx3_hud::mail::first(0xF)]);
        assert!(p.mailbox(2).flag(0xF));
        p.mail_aggression(2, 3, 4, &mut draw);
        assert!(!p.mailbox(2).flag(0xF));
    }

    #[test]
    fn collectables_and_their_goals() {
        let mut p = Profile::new_career("A", &tables());
        p.collect(4, 3, 40);
        p.collect(4, 3, 2);
        p.collect(4, 3, 2);
        assert_eq!(p.collectibles(4, 3), 1 << 40 | 1 << 2);
        assert_eq!(p.record(4)[0x004 + 12 * 3], 2);
        let mut t = rewards::RewardTables {
            paths: [[[(-1, 0); 5]; 4]; 3],
            earnings: [1; 3],
            collectible_tiers: [[3, 2, 1, 0]; 3],
            challenge_tiers: [[3, 2, 1, 1]; 3],
            event_peaks: vec![0; 23],
            challenge_events: Vec::new(),
            collectible_totals: Vec::new(),
            item_counts: [0; 5],
            bolts: Vec::new(),
        };
        // Two found: tier 1 (2), the next tier's 3.
        assert_eq!(p.collectible_goal(4, &t, 0), 3);
        t.collectible_tiers[0] = [9, 8, 7, 6];
        // None reached: the lowest tier's 6.
        assert_eq!(p.collectible_goal(4, &t, 0), 6);
        let mut s = Session::default();
        p.explore_goals(4, &t, &mut s);
        assert_eq!((s.collectible_goals[0], s.challenge_goals[0]), (6, 1));
    }

    #[test]
    fn the_trick_assignments_by_character() {
        let mut counts = [0u16; 15];
        counts[0] = 5;
        counts[4] = 3;
        let t = trick_defaults(4, &counts);
        // Zoe: record 0 (1, 3), record 4 (1, 10), record 9 (1, 3).
        assert_eq!((t[0], t[1], t[24], t[25], t[54], t[55]), (1, 3, 1, 10, 1, 3));
        // Five bits, less bits 0 and 1, less bit 3 (byte 1) in the first.
        assert_eq!(u16::from_le_bytes([t[2], t[3]]), 0b10100);
        assert_eq!(u16::from_le_bytes([t[4], t[5]]), 0b11100);
        assert_eq!(u16::from_le_bytes([t[26], t[27]]), 0b100);
        // Characters past 8 take the default case.
        assert_eq!(trick_defaults(12, &counts)[..2], trick_defaults(9, &counts)[..2]);
    }

    #[test]
    fn the_checksum_is_crc16_arc() {
        // The table's first entries (`0x450C18`: 0, 0xC0C1, 0xC181, 0x0140).
        assert_eq!(crc16(&[1], 0), 0xC0C1);
        assert_eq!(crc16(&[2], 0), 0xC181);
        assert_eq!(crc16(&[3], 0), 0x0140);
        assert_eq!(crc16(b"123456789", 0), 0xBB3D);
    }

    #[test]
    fn medals_money_and_the_drifting_difficulty() {
        let mut p = Profile::new_career("PLAYER 1", &tables());
        let econ = Economy { prizes: vec![(0, [250, 100, 50, 25])], targets: vec![0, 150] };
        // Snow Jam (event 0, a race: record 12, peak 1): silver pays 5,000.
        let at = EventAt { event: 0, event_type: 0, slot: 12, peak: 0 };
        assert_eq!(econ.platinum_target(0, 0), Some(150));
        assert_eq!(p.event_result(4, &econ, at, 2), 5000);
        assert_eq!(p.money(4), (5000, 5000));
        assert_eq!(p.result(4, 12), (1, 2, 0, 0));
        assert_eq!(word(p.record(4), 0xBA0), 1);
        // Silver again pays half; gold in full, counted, kept.
        assert_eq!(p.event_result(4, &econ, at, 2), 2500);
        assert_eq!(p.event_result(4, &econ, at, 1), 10_000);
        assert_eq!(p.result(4, 12), (1, 1, 1, 0));
        assert_eq!(p.money(4).0, 17_500);
        assert_eq!(word(p.record(4), 0xBA0), 1);
        // The race's difficulty: two wins up, then two losses down.
        p.difficulty_up(4, 1);
        assert_eq!(p.difficulty(4, 1), (1, 1));
        p.difficulty_up(4, 1);
        assert_eq!(p.difficulty(4, 1), (2, 0));
        p.difficulty_down(4, 1);
        p.difficulty_down(4, 1);
        assert_eq!(p.difficulty(4, 1), (1, 0));
        assert_eq!(p.difficulty(4, 0), (1, 0));
    }

    #[test]
    fn a_new_career() {
        let p = Profile::new_career("PLAYER 1", &tables());
        let r = p.rivalries();
        // Moby: Mac his friend, Psymon his rival; Mac his own rival.
        assert_eq!(r[0][3], Rivalry { relation: 0, level: 0, points: 0 });
        assert_eq!(r[0][8], Rivalry { relation: 3, level: 2, points: 0 });
        assert_eq!(r[3][3], Rivalry { relation: 3, level: 2, points: 0 });
        assert_eq!(r[0][1], Rivalry { relation: 1, level: 0, points: 0 });
        assert_eq!(p.stats(4), [5; 7]);
        assert_eq!(p.money(9), (0, 0));
        assert_eq!(p.result(2, 25), (0, 0xFF, 0, 0));
        assert_eq!(word(p.record(1), 0x118), 3);
        assert!(p.career_new(0));
        assert_eq!(p.flags(0), 0x11_000F_FFC0);
        assert_eq!(p.difficulty(3, 0), (1, 0));
        assert_eq!(p.milestones(5), 0);
        assert!(!p.owns(5, Unlock::Cards, 115));
    }

    #[test]
    fn money_and_unlocks() {
        let mut p = Profile::new_career("PLAYER 1", &tables());
        p.add_money(2, 2500);
        p.add_money(2, 500);
        assert_eq!(p.money(2), (3000, 3000));
        p.bank[RECORD * 4 + 0xF36 + 1] = 0x04;
        assert!(p.owns(4, Unlock::Cards, 10));
        assert!(!p.owns(4, Unlock::Cards, 9));
        put(&mut p.bank[RECORD..], 0x28C, 1);
        p.bank[RECORD + 0x290..RECORD + 0x294].copy_from_slice(&[7, 0, 0x12, 0]);
        let items = p.outfit_items(1);
        assert_eq!(items, vec![OutfitItem { id: 7, flags: 0x12 }]);
        assert!(items[0].owned() && items[0].worn());
    }

    #[test]
    fn the_saves_round_trip_and_check_their_sums() {
        let mut p = Profile::new_career("MARCUS", &tables());
        p.bank[RECORD + 0xBC1 + 6] = 9;
        let d = p.to_card();
        assert_eq!(d.len(), PROFILE_SAVE);
        assert_eq!(Profile::from_card(&d), Some(p.clone()));
        let mut bad = d.clone();
        bad[100] ^= 1;
        assert_eq!(Profile::from_card(&bad), None);

        let g = Global { options: vec![7; OPTIONS], records: vec![3; ssx3_hud::records::BYTES], slots: [1, 2, 3, 4, 5, 6] };
        let d = g.to_card();
        assert_eq!(d.len(), GLOBAL_SAVE);
        assert_eq!(Global::from_card(&d), Some(g.clone()));

        let mut card = Card { global: Some(g), profile: Some(p.clone()), slot: 2, ..Card::default() };
        card.commit_at(CardDate::from_unix(1_760_000_000));
        assert_eq!(card.files[2], Some(p));
        // Read back with no profile in memory (the start-up's to choose).
        let back = Card::from_bytes(&card.to_bytes()).unwrap();
        assert_eq!(back, Card { profile: None, slot: 0, ..card.clone() });
        assert_eq!(Card::from_bytes(&Card::default().to_bytes()), Some(Card::default()));
    }

    /// A big challenge completed (`mission_completed`'s bit 3 and its
    /// money, `rider_mission_done`'s pay and `reward_challenge_done`) and
    /// saved: read back from the card, it is still done and paid for.
    #[test]
    fn a_big_challenge_done_survives_the_save() {
        let mut p = Profile::new_career("A", &tables());
        let t = rewards::RewardTables {
            paths: [[[(-1, 0); 5]; 4]; 3],
            earnings: [0; 3],
            collectible_tiers: [[0; 4]; 3],
            challenge_tiers: [[0; 4]; 3],
            event_peaks: vec![0; 23],
            challenge_events: vec![0; 88],
            collectible_totals: Vec::new(),
            item_counts: [0; 5],
            bolts: Vec::new(),
        };
        let (c, k) = (4, 0);
        let before = p.money(c);
        let w = p.big_challenge(c, k);
        p.set_big_challenge(c, k, w | 8);
        let mut s = Session::default();
        let slot = |_: i32, _: u8| 0usize;
        p.pay_prize(c, &t, &slot, 2000, &mut s, &mut || 0);
        p.challenge_done(c, &t, &slot, 0, &mut s, &mut || 0);
        let mut card = Card { profile: Some(p), slot: 0, ..Card::default() };
        card.commit_at(CardDate::from_unix(1_760_000_000));
        let back = Card::from_bytes(&card.to_bytes()).unwrap();
        let q = back.files[0].as_ref().unwrap();
        assert_eq!(q.big_challenge(c, k) & 8, 8);
        assert_eq!(q.money(c), (before.0 + 2000, before.1 + 2000));
    }

    #[test]
    fn the_newest_profile_is_the_last_saved_the_first_on_a_tie() {
        let p = Profile::new_career("A", &tables());
        let mut card = Card { profile: Some(p), ..Card::default() };
        assert_eq!(card.newest_profile(), None);
        for (slot, secs) in [(1, 1_760_000_000), (3, 1_760_000_100), (4, 1_760_000_100), (0, 1_700_000_000)] {
            card.slot = slot;
            card.commit_at(CardDate::from_unix(secs));
        }
        assert_eq!(card.newest_profile(), Some(3));
        assert_eq!(CardDate::from_unix(1_760_000_100), CardDate { year: 2025, month: 10, day: 9, hour: 8, minute: 55, second: 0 });
    }
}
