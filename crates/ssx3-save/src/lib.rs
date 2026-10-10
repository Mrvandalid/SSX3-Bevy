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
//! writes, but for the outfits (`charsave_bolts_init`) and the trick
//! assignments (`bagt_defaults`), left zero (`docs/deviations.md`, *The
//! save*).

use std::path::Path;

use ssx3_ride::rivals::Rivalry;

/// A profile's bank: ten character records.
pub const BANK: usize = 0x9B50;
/// A character's record in the bank.
pub const RECORD: usize = 0xF88;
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
}

impl CareerTables {
    pub fn read(exe: &ssx3_formats::elf::Image) -> Option<CareerTables> {
        let s = exe.read(0x440B00, 70)?;
        let c = exe.read(0x43EA10, 88 * 36)?;
        Some(CareerTables {
            stats: std::array::from_fn(|k| std::array::from_fn(|i| s[7 * k + i].wrapping_add(5))),
            challenges: std::array::from_fn(|i| (c[36 * i + 0x1A], c[36 * i + 0x1B])),
        })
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
        }
        let mut p = Profile { name: name.to_string(), slot_byte: 0, bank };
        // The rivalries (`charsave_reset_relations`, `FRIEND_RIVAL`).
        p.set_rivalries(&ssx3_ride::rivals::Relations::default().banks[0]);
        p
    }

    fn record(&self, c: usize) -> &[u8] {
        &self.bank[RECORD * c..RECORD * (c + 1)]
    }

    /// The rivalries (`+0xBC1` + other × 3 of each character's record:
    /// relation, level, points), as `ssx3_ride::rivals::Relations` keeps a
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

    /// A new career (`+0x000` set by `charsave_reset`): World Circuit then
    /// starts at Happiness, event 14 (`docs/code/frontend.md`).
    pub fn career_new(&self, c: usize) -> bool {
        word(self.record(c), 0x000) != 0
    }

    /// An event's collectibles found, a bit each (the 23 event records of 12
    /// bytes at `+0x004`, the mask at their `+4`; `mission_collectibles`
    /// `0x153778` counts a peak's).
    pub fn collectibles(&self, c: usize, event: usize) -> u64 {
        let r = self.record(c);
        u64::from(word(r, 0x008 + 12 * event)) | u64::from(word(r, 0x00C + 12 * event)) << 32
    }

    /// A big challenge's word (`+0x118` + challenge × 4, 88 of them): bit 0
    /// available, bit 1 set at a new career, bit 3 done, bit 4 from the
    /// challenge's table.
    pub fn big_challenge(&self, c: usize, challenge: usize) -> u32 {
        word(self.record(c), 0x118 + 4 * challenge)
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

    /// Adds to a character's money and its earnings (`econ_add_money`,
    /// `0x150B00`).
    pub fn add_money(&mut self, c: usize, amount: i32) {
        let (money, earned) = self.money(c);
        put(&mut self.bank[RECORD * c..], 0xAC4, money.wrapping_add(amount) as u32);
        put(&mut self.bank[RECORD * c..], 0xAC8, earned.wrapping_add(amount) as u32);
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
    /// The options block (`0x535298`, 0x288 bytes; the port reads none).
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

/// The memory card's stand-in: a file holding the global save and one
/// profile save, each as the game builds it. Its layout is the port's:
/// `SSX3CARD`, then each save as a length word (0 for none) and its bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Card {
    pub global: Option<Global>,
    pub profile: Option<Profile>,
}

const MAGIC: &[u8; 8] = b"SSX3CARD";

impl Card {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for save in [self.global.as_ref().map(Global::to_card), self.profile.as_ref().map(Profile::to_card)] {
            let save = save.unwrap_or_default();
            out.extend_from_slice(&(save.len() as u32).to_le_bytes());
            out.extend_from_slice(&save);
        }
        out
    }

    /// The card's saves; one that fails its checksum is left out, as the
    /// game refuses it.
    pub fn from_bytes(d: &[u8]) -> Option<Card> {
        let mut rest = d.strip_prefix(MAGIC.as_slice())?;
        let mut take = || -> Option<&[u8]> {
            let n = rest.get(..4).map(|w| word(w, 0) as usize)?;
            let save = rest.get(4..4 + n)?;
            rest = &rest[4 + n..];
            Some(save)
        };
        let global = take()?;
        let profile = take()?;
        Some(Card { global: Global::from_card(global), profile: Profile::from_card(profile) })
    }

    /// The card in the file at `path`; an empty card when there's none.
    pub fn load(path: &Path) -> std::io::Result<Card> {
        match std::fs::read(path) {
            Ok(d) => Card::from_bytes(&d).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not a card file")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Card::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> CareerTables {
        CareerTables { stats: [[5; 7]; 10], challenges: [(1, 0); 88] }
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

        let card = Card { global: Some(g), profile: Some(p) };
        assert_eq!(Card::from_bytes(&card.to_bytes()), Some(card));
        assert_eq!(Card::from_bytes(&Card::default().to_bytes()), Some(Card::default()));
    }
}
