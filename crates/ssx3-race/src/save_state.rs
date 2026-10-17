//! The save state a trace was ridden with (`docs/traces.md`, *The save
//! state*): what the race reads of the career and the set-up as it is set
//! up, which a trace's rows don't hold. `ssx3-probe trace` reads it once as
//! it attaches and writes it beside the trace (`<trace>.state.toml`); a
//! replay ([`crate::replay::Options::save`]) sets up its race from it. Every
//! field is optional: one a state doesn't hold is a new career's, as a
//! trace without a state replays.

use std::error::Error;
use std::path::{Path, PathBuf};

use ssx3_rider::rivals::{Relations, Rivalry};
use ssx3_rider::rules::Rules;

/// NewRace's set-up (`docs/code/backend.md`, *The race setup*): the event
/// (`+0x40`, the events table's index), the kind (`+0x48`: 0 race … 4 free
/// ride), the mode (`+0x49`: 0 World Circuit, 1 Quick Play, 2
/// Multiplayer) and the event type (`+0x4A`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Setup {
    pub event: i32,
    pub kind: u8,
    pub mode: u8,
    pub event_type: u8,
}

impl Setup {
    /// The mode bytes the scripts read (`0x535610`–`0x535612`).
    pub fn modes(&self) -> [i32; 3] {
        [i32::from(self.kind), i32::from(self.mode), i32::from(self.event_type)]
    }

    /// World Circuit's.
    pub fn world_circuit(&self) -> bool {
        self.mode == 0
    }
}

/// The save state ([module docs](self)).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SaveState {
    /// How it was made: `probe` (read from PCSX2 as the trace began) or a
    /// note on what was known when written by hand.
    pub source: Option<String>,
    /// The player's character, whose save record the per-character fields
    /// below come from.
    pub character: Option<usize>,
    /// The working set-up (`0x5355C8`), which the scripts' mode bytes and
    /// the AI's peak read.
    pub setup: Option<Setup>,
    /// The live set-up's event (`0x52FFF0`), which the collectables read
    /// (`mission_collectible_found`); the working one's when absent.
    pub live_event: Option<i32>,
    /// The player's seven stats (`0x534F38`, profile 0's row of the
    /// character).
    pub stats: Option<[u8; 7]>,
    /// The race and the freestyle difficulty (`newplayer_difficulty`: the
    /// record's `+0x280` and `+0x284`), which pick the AI's skills.
    pub difficulty_race: Option<u32>,
    pub difficulty_freestyle: Option<u32>,
    /// The record's flags (`+0x278`, 64 bits: the notices still to show,
    /// the career's progress).
    pub flags: Option<u64>,
    /// The collectables found: each event record's mask (`+0x008` + 12 ×
    /// record, 23 of them), which native 38 reads in World Circuit.
    pub collected: Option<Vec<u64>>,
    /// The rules' eight words (`0x5302B8`–`0x5302D4`).
    pub rules: Option<[u32; 8]>,
    /// The options word (`0x535010`).
    pub options: Option<u32>,
    /// The rivalries of the three banks (profile 0, profile 1, the AI
    /// riders'), as the set-up left them (after its `aggression_decay`).
    pub rivalries: Option<Relations>,
    /// The character's whole save record (`0x4A66A8` + character × 0xF88,
    /// profile 0), for what the replay doesn't read yet.
    pub record: Option<Vec<u8>>,
}

/// Where a trace's state sits: beside it, `<trace>.state.toml`.
pub fn path_beside(trace: &Path) -> PathBuf {
    trace.with_extension("state.toml")
}

impl SaveState {
    /// The state beside `trace`, if it has one.
    pub fn beside(trace: &Path) -> Result<Option<SaveState>, Box<dyn Error>> {
        let path = path_beside(trace);
        if !path.is_file() {
            return Ok(None);
        }
        Self::load(&path).map(Some)
    }

    /// The state in the file `path`.
    pub fn load(path: &Path) -> Result<SaveState, Box<dyn Error>> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?)
    }

    /// A state from its TOML.
    pub fn parse(text: &str) -> Result<SaveState, Box<dyn Error>> {
        let t: toml::Table = text.parse()?;
        let int = |k: &str| -> Result<Option<i64>, Box<dyn Error>> {
            match t.get(k) {
                None => Ok(None),
                Some(v) => Ok(Some(v.as_integer().ok_or_else(|| format!("{k}: not an integer"))?)),
            }
        };
        let ints = |k: &str| -> Result<Option<Vec<i64>>, Box<dyn Error>> {
            match t.get(k) {
                None => Ok(None),
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| format!("{k}: not an array"))?;
                    Ok(Some(a.iter().map(|x| x.as_integer().ok_or_else(|| format!("{k}: not integers"))).collect::<Result<_, _>>()?))
                }
            }
        };
        let string = |v: &toml::Value, k: &str| -> Result<String, Box<dyn Error>> { Ok(v.as_str().ok_or_else(|| format!("{k}: not a string"))?.to_string()) };
        let hex64 = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16);
        let setup = match (int("event")?, int("kind")?, int("mode")?, int("event_type")?) {
            (Some(event), Some(kind), Some(mode), Some(event_type)) => Some(Setup { event: event as i32, kind: kind as u8, mode: mode as u8, event_type: event_type as u8 }),
            (None, None, None, None) => None,
            _ => return Err("the set-up needs all of event, kind, mode and event_type".into()),
        };
        let stats = match ints("stats")? {
            None => None,
            Some(v) => Some(v.iter().map(|&s| s as u8).collect::<Vec<u8>>().try_into().map_err(|_| "stats: seven of them")?),
        };
        let rules = match ints("rules")? {
            None => None,
            Some(v) => Some(v.iter().map(|&s| s as u32).collect::<Vec<u32>>().try_into().map_err(|_| "rules: eight words")?),
        };
        let collected = match t.get("collected") {
            None => None,
            Some(v) => Some(v.as_array().ok_or("collected: not an array")?.iter().map(|x| Ok(hex64(&string(x, "collected")?)?)).collect::<Result<Vec<u64>, Box<dyn Error>>>()?),
        };
        let rivalries = match t.get("rivalries") {
            None => None,
            Some(v) => {
                let banks = v.as_array().ok_or("rivalries: not an array")?;
                if banks.len() != 3 {
                    return Err("rivalries: three banks".into());
                }
                let mut r = Relations::default();
                for (b, bank) in banks.iter().enumerate() {
                    let chars = bank.as_array().ok_or("rivalries: a bank is an array")?;
                    if chars.len() != 10 {
                        return Err("rivalries: ten characters a bank".into());
                    }
                    for (c, s) in chars.iter().enumerate() {
                        let bytes = from_hex(&string(s, "rivalries")?)?;
                        if bytes.len() != 30 {
                            return Err("rivalries: 30 bytes a character".into());
                        }
                        for (o, rec) in bytes.chunks_exact(3).enumerate() {
                            r.banks[b][c][o] = Rivalry { relation: rec[0] as i8, level: rec[1] as i8, points: rec[2] as i8 };
                        }
                    }
                }
                Some(r)
            }
        };
        Ok(SaveState {
            source: t.get("source").map(|v| string(v, "source")).transpose()?,
            character: int("character")?.map(|c| c as usize),
            setup,
            live_event: int("live_event")?.map(|e| e as i32),
            stats,
            difficulty_race: int("difficulty_race")?.map(|d| d as u32),
            difficulty_freestyle: int("difficulty_freestyle")?.map(|d| d as u32),
            flags: t.get("flags").map(|v| Ok::<_, Box<dyn Error>>(hex64(&string(v, "flags")?)?)).transpose()?,
            collected,
            rules,
            options: t.get("options").map(|v| Ok::<_, Box<dyn Error>>(hex64(&string(v, "options")?)? as u32)).transpose()?,
            rivalries,
            record: t.get("record").map(|v| from_hex(&string(v, "record")?)).transpose()?,
        })
    }

    /// The rules as the race reads them ([`Rules`]), from the eight words:
    /// player 0's record (word, starting points, head start), player 1's,
    /// the global flags, the Head Start.
    pub fn rules(&self) -> Option<Rules> {
        self.rules.map(|w| Rules { flags: w[0], hole: [w[1] as i32, w[4] as i32], ahead: [w[2] as i32, w[5] as i32], second: w[3], race: w[6], head_start: w[7] as i32 })
    }

    /// The AI's difficulty (`ai_init`'s `newplayer_difficulty`): the race's
    /// in a race (the set-up's kind 0, or no set-up), else the freestyle
    /// one.
    pub fn difficulty(&self) -> Option<u32> {
        if self.setup.is_none_or(|s| s.kind == 0) { self.difficulty_race } else { self.difficulty_freestyle }
    }

    /// What native 38 reads of the collectables found, with the live
    /// set-up's event.
    pub fn collected(&self) -> Option<ssx3_script::world::Collected> {
        let event = self.live_event.or(self.setup.map(|s| s.event))?;
        Some(ssx3_script::world::Collected { event, masks: self.collected.clone()? })
    }
}

fn from_hex(s: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    if !s.len().is_multiple_of(2) {
        return Err("odd hex".into());
    }
    (0..s.len()).step_by(2).map(|i| Ok(u8::from_str_radix(&s[i..i + 2], 16)?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The probe's state for a fake memory (`ssx3-probe`'s `state` tests
    /// write the same text), read back.
    #[test]
    fn reads_the_probes_state() {
        let s = SaveState::parse(include_str!("../tests/state_sample.toml")).unwrap();
        assert_eq!(s.source.as_deref(), Some("probe"));
        assert_eq!(s.character, Some(4));
        assert_eq!(s.setup, Some(Setup { event: 3, kind: 0, mode: 0, event_type: 0 }));
        assert_eq!(s.live_event, Some(3));
        assert_eq!(s.stats, Some([25, 24, 23, 22, 21, 20, 19]));
        assert_eq!((s.difficulty_race, s.difficulty_freestyle), (Some(2), Some(1)));
        assert_eq!(s.difficulty(), Some(2));
        assert_eq!(s.flags, Some(0x8000_0011_000F_FFC0));
        let c = s.collected().unwrap();
        assert_eq!((c.event, c.masks.len()), (3, 23));
        assert!(c.found(0, 2) && c.found(0, 63) && !c.found(0, 1) && c.found(1, 0));
        let rules = s.rules().unwrap();
        assert_eq!((rules.flags, rules.race, rules.head_start), (8, 4, -2));
        assert_eq!(s.options, Some(0x0040_00FF));
        let r = s.rivalries.unwrap();
        // The AI riders' bank: Elise's (6) record about Zoe (4).
        assert_eq!(r.banks[2][6][4], Rivalry { relation: 3, level: 4, points: 21 });
        assert_eq!(r.banks[0][4][3], Rivalry { relation: 1, level: 0, points: 0 });
        assert_eq!(s.record.as_ref().map(Vec::len), Some(0xF88));
    }

    /// A state holding only some fields leaves the rest a new career's.
    #[test]
    fn a_partial_state() {
        let s = SaveState::parse("source = \"by hand\"\ncharacter = 4\nstats = [25, 25, 25, 25, 25, 25, 25]\n").unwrap();
        assert_eq!(s.stats, Some([25; 7]));
        assert_eq!((s.setup, s.rivalries.is_none(), s.collected()), (None, true, None));
        assert!(SaveState::parse("event = 3\n").is_err());
    }
}
