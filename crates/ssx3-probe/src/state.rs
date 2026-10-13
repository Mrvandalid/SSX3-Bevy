//! The save state a trace is ridden with (`docs/traces.md`, *The save
//! state*): what the race reads of the career and the set-up, read once as
//! `trace` attaches (reading only) and written beside the trace as
//! `<trace>.state.toml`, which `ssx3_ride::save_state` reads back.
//!
//! The addresses (`docs/code/backend.md`): NewRace's working set-up
//! `0x5355C8` and live `0x52FFB0` (0x4C bytes: the event `+0x40`, the kind,
//! mode and event type `+0x48`–`+0x4A`); the stats `0x534F38` [3 profiles]
//! [10 characters][7]; the rules' words `0x5302B8`–`0x5302D4`; the options
//! word `0x535010`; the three save banks at `0x4A66A8` (0x9B50 bytes each,
//! ten character records of 0xF88): a record's flags `+0x278`, the
//! difficulties `+0x280` (race) and `+0x284` (freestyle), the collectables
//! (23 event records of 12 bytes at `+0x004`, the mask at `+4`) and the
//! rivalries (`+0xBC1` + other × 3: relation, level, points).

use std::fmt::Write as _;

use crate::pine::{Pine, Result};

const SETUP: u32 = 0x005355c8;
const SETUP_LIVE: u32 = 0x0052ffb0;
const STATS: u32 = 0x00534f38;
const RULES: u32 = 0x005302b8;
const OPTIONS: u32 = 0x00535010;
const BANKS: u32 = 0x004a66a8;
const BANK: u32 = 0x9b50;
const RECORD: u32 = 0xf88;

/// EE memory to read from: PCSX2's, or a test's.
pub trait Memory {
    /// `len` bytes from `addr` (both multiples of 8).
    fn read(&mut self, addr: u32, len: usize) -> Result<Vec<u8>>;
}

impl Memory for Pine {
    fn read(&mut self, addr: u32, len: usize) -> Result<Vec<u8>> {
        Pine::read(self, addr, len)
    }
}

/// `len` bytes from any `addr`, read in 8-byte-aligned blocks.
fn bytes(m: &mut impl Memory, addr: u32, len: usize) -> Result<Vec<u8>> {
    let start = addr & !7;
    let end = (addr as usize + len).next_multiple_of(8);
    let all = m.read(start, end - start as usize)?;
    let at = (addr - start) as usize;
    Ok(all[at..at + len].to_vec())
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::with_capacity(2 * b.len()), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// The state as TOML, read from `m` for the player's `character` (none:
/// only what isn't the character's).
pub fn read(m: &mut impl Memory, character: Option<usize>) -> Result<String> {
    let setup = bytes(m, SETUP, 0x4c)?;
    let live = bytes(m, SETUP_LIVE, 0x4c)?;
    let rules = bytes(m, RULES, 0x20)?;
    let options = word(&bytes(m, OPTIONS, 4)?, 0);
    let mut t = String::new();
    let mut line = |s: String| {
        t.push_str(&s);
        t.push('\n');
    };
    line("# The save state the race read, from PCSX2's memory as ssx3-probe attached (docs/traces.md, *The save state*).".into());
    line("source = \"probe\"".into());
    line("# NewRace's working set-up (0x5355C8): the event (+0x40), the kind, mode and event type (+0x48-+0x4A); the live set-up's event (0x52FFF0).".into());
    line(format!("event = {}", word(&setup, 0x40) as i32));
    line(format!("kind = {}", setup[0x48]));
    line(format!("mode = {}", setup[0x49]));
    line(format!("event_type = {}", setup[0x4a]));
    line(format!("live_event = {}", word(&live, 0x40) as i32));
    line("# The rules' words (0x5302B8-0x5302D4) and the options word (0x535010).".into());
    let words: Vec<String> = (0..8).map(|k| (word(&rules, 4 * k) as i32).to_string()).collect();
    line(format!("rules = [{}]", words.join(", ")));
    line(format!("options = \"{options:#x}\""));
    if let Some(c) = character.filter(|&c| c < 10) {
        let stats = bytes(m, STATS + 7 * c as u32, 7)?;
        let record = bytes(m, BANKS + RECORD * c as u32, RECORD as usize)?;
        let short = |at: usize| i16::from_le_bytes([record[at], record[at + 1]]);
        line("# The player's character, whose profile-0 save record (0x4A66A8 + character × 0xF88) the fields below read.".into());
        line(format!("character = {c}"));
        line("# Its stats (0x534F38, profile 0).".into());
        line(format!("stats = [{}]", stats.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")));
        line("# The difficulties (+0x280 race, +0x284 freestyle) and the flags (+0x278).".into());
        line(format!("difficulty_race = {}", short(0x280)));
        line(format!("difficulty_freestyle = {}", short(0x284)));
        line(format!("flags = \"{:#x}\"", u64::from(word(&record, 0x278)) | u64::from(word(&record, 0x27c)) << 32));
        line("# The collectables found, each event record's mask (+0x008 + 12 × record).".into());
        let masks: Vec<String> = (0..23).map(|e| format!("\"{:#x}\"", u64::from(word(&record, 8 + 12 * e)) | u64::from(word(&record, 12 + 12 * e)) << 32)).collect();
        line(format!("collected = [{}]", masks.join(", ")));
        line("# The whole record.".into());
        line(format!("record = \"{}\"", hex(&record)));
    }
    line("# The rivalries: per bank (profile 0, profile 1, the AI riders'), per character, its records about the ten (+0xBC1: relation, level, points).".into());
    line("rivalries = [".into());
    for b in 0..3u32 {
        let mut chars = Vec::new();
        for c in 0..10u32 {
            chars.push(format!("\"{}\"", hex(&bytes(m, BANKS + BANK * b + RECORD * c + 0xbc1, 30)?)));
        }
        line(format!("  [{}],", chars.join(", ")));
    }
    line("]".into());
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A memory of a few regions, zero elsewhere.
    struct Fake(Vec<(u32, Vec<u8>)>);

    impl Memory for Fake {
        fn read(&mut self, addr: u32, len: usize) -> Result<Vec<u8>> {
            assert!(addr.is_multiple_of(8) && len.is_multiple_of(8), "unaligned read");
            let mut out = vec![0; len];
            for (base, data) in &self.0 {
                for (i, b) in out.iter_mut().enumerate() {
                    let a = addr as usize + i;
                    if a >= *base as usize && a < *base as usize + data.len() {
                        *b = data[a - *base as usize];
                    }
                }
            }
            Ok(out)
        }
    }

    fn put(r: &mut Vec<(u32, Vec<u8>)>, addr: u32, b: &[u8]) {
        r.push((addr, b.to_vec()));
    }

    /// The fixture `ssx3_ride::save_state` reads back: Zoe (4) racing
    /// Intimidator (event 3) in World Circuit.
    #[test]
    fn writes_the_state() {
        let mut r = Vec::new();
        let mut setup = vec![0; 0x4c];
        setup[0x40] = 3;
        put(&mut r, SETUP, &setup);
        put(&mut r, SETUP_LIVE, &setup);
        put(&mut r, STATS + 7 * 4, &[25, 24, 23, 22, 21, 20, 19]);
        // Player 0's word 8 (Start Event Full Boost), the global flags 4
        // (Super AI), Head Start −2.
        put(&mut r, RULES, &8u32.to_le_bytes());
        put(&mut r, RULES + 24, &4u32.to_le_bytes());
        put(&mut r, RULES + 28, &(-2i32).to_le_bytes());
        put(&mut r, OPTIONS, &0x0040_00ffu32.to_le_bytes());
        let zoe = BANKS + RECORD * 4;
        put(&mut r, zoe + 0x278, &0x8000_0011_000f_ffc0u64.to_le_bytes());
        put(&mut r, zoe + 0x280, &[2, 0, 1, 0, 1, 0, 0, 0]);
        // Event record 3: members 2 and 63; record 4: member 0.
        put(&mut r, zoe + 8 + 12 * 3, &(1u64 << 2 | 1 << 63).to_le_bytes());
        put(&mut r, zoe + 8 + 12 * 4, &1u64.to_le_bytes());
        // A new career's neutral record everywhere but the AI bank's Elise
        // about Zoe: a rival at level 4, 21 points.
        for b in 0..3 {
            for c in 0..10 {
                put(&mut r, BANKS + BANK * b + RECORD * c + 0xbc1, &[1, 0, 0].repeat(10));
            }
        }
        put(&mut r, BANKS + BANK * 2 + RECORD * 6 + 0xbc1 + 3 * 4, &[3, 4, 21]);
        let text = read(&mut Fake(r), Some(4)).unwrap();
        let fixture = include_str!("../../ssx3-ride/tests/state_sample.toml");
        if std::env::var_os("STATE_SAMPLE").is_some_and(|v| v == "write") {
            std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../ssx3-ride/tests/state_sample.toml"), &text).unwrap();
            return;
        }
        assert_eq!(text, fixture.replace("\r\n", "\n"), "the state's text changed; rewrite the fixture with STATE_SAMPLE=write");
    }
}
