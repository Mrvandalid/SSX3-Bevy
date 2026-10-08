//! EA's speech data: the event database (`eventdat/Events.evt`) and the
//! speech banks' headers (`*.hdr`, one per `.dat` of voice lines). Spec:
//! `docs/formats/speech.md`; how the game's speech library uses them:
//! `docs/code/speech.md`.
//!
//! A line is asked for by an event id and up to twenty argument words. The
//! event holds rules, tried in a weighted random order; a rule whose
//! argument masks match names one part or more (a silence, then a rider's
//! line), each a header, and the header's lines whose attribute bytes fit
//! the part's columns are the candidates. A header's line `i` is the `i`-th
//! stream of its `.dat` (`ssx3-extract` writes it as `<name>.dat.<i:03>.asf`).

use crate::{Result, bad};

const EVT: &str = "speech events";
const HDR: &str = "speech header";

fn u8_at(d: &[u8], at: usize, format: &'static str) -> Result<u8> {
    d.get(at).copied().ok_or_else(|| bad(format, format!("read at {at:#x} past end ({:#x})", d.len())))
}

fn u16_at(d: &[u8], at: usize, format: &'static str) -> Result<u16> {
    Ok(u16::from_le_bytes([u8_at(d, at, format)?, u8_at(d, at + 1, format)?]))
}

fn u32_at(d: &[u8], at: usize, format: &'static str) -> Result<u32> {
    Ok(u32::from(u16_at(d, at, format)?) | u32::from(u16_at(d, at + 2, format)?) << 16)
}

/// Rounds up to a multiple of 4, as the library's `+ 3 & ~3`.
fn align4(n: usize) -> usize {
    (n + 3) & !3
}

/// The event database (`Events.evt`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventDb {
    /// `+8` and `+9`: the two bytes a request's handle must carry (bytes 3
    /// and 2 of `0x3D7B58(a, b, id)`; the game asks with 1 and 0).
    pub key: (u8, u8),
    pub events: Vec<Event>,
}

/// One event: what a request for its id may say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Event {
    pub id: u16,
    /// `+2`: how long (in the library's clock, 60 a second) a request may
    /// wait before it is dropped; 0 never.
    pub max_age: u16,
    /// `+4`: a request's priority (higher plays first; a full queue gives
    /// way to an equal or higher one).
    pub priority: u16,
    /// `+8`: at most this many in a row on a channel (0 any).
    pub repeat_limit: i8,
    /// `+9`: the chance a request is taken (percent).
    pub probability: u8,
    /// `+10`: bit 0 (unused on the disc), bit 2 the request survives a newer
    /// one being picked, bit 3 per-rule argument masks, bit 4 a follow-up
    /// list, bit 5 a follow-up request.
    pub flags: u8,
    /// The `+7` low nibble's 3-byte entries (questions put to a callback
    /// the game never sets; none on the disc).
    pub queries: Vec<[u8; 3]>,
    /// The `+7` high nibble's 3-byte entries: byte 1 is the argument whose
    /// word each rule's mask of the same index tests.
    pub conditions: Vec<[u8; 3]>,
    /// With flag bit 4: the event ids preferred next on the channel.
    pub follow_ups: Vec<u16>,
    pub rules: Vec<Rule>,
}

pub mod flag {
    /// The request outlives an older-than-picked purge (`0x3D78A8`).
    pub const KEEP: u8 = 0x04;
    pub const ARG_MASKS: u8 = 0x08;
    pub const FOLLOW_UPS: u8 = 0x10;
    pub const FOLLOW_UP: u8 = 0x20;
}

/// One way to say an event.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rule {
    /// `+0`: the weight's byte, `(b & 31) << 2 × (b >> 5)`.
    pub weight: u8,
    /// `+1`: the chance it is tried (percent).
    pub probability: u8,
    /// `+2`, `+3`: the query results this rule wants (mask and value).
    pub gate: (u8, u8),
    /// `+4` low two bits: when it applies by the channel's mode (0 always).
    pub mode: u8,
    /// `+5`: its flag words (set by a part's line, tested by a later part).
    pub vars: u8,
    /// One mask per event condition: the argument's word must share a bit
    /// with it (0 passes).
    pub masks: Vec<u32>,
    /// In the order they play.
    pub parts: Vec<Part>,
}

impl Rule {
    /// The weight: the low five bits × 4 to the top three.
    pub fn weight(&self) -> u32 {
        u32::from(self.weight & 31) << (2 * u32::from(self.weight >> 5))
    }
}

/// One header a rule plays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    /// `+0`: the header's id.
    pub header: u16,
    /// `+2`: the argument a kind 1 or 2 part reads.
    pub arg: u8,
    /// `+3`: 0 the header by id, 1 by id and the argument's low half as its
    /// sub-id, 2 by id with the argument as a set index.
    pub kind: i8,
    /// Up to four columns, one per header attribute byte.
    pub columns: Vec<Column>,
    /// The eight source bytes at `+8` as stored, which the header's mask
    /// test reads one per header column whatever the part's own count.
    pub sources: [u8; 8],
}

/// How a part picks among a header's lines by one attribute byte.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Column {
    /// `+8 + k`: 0 or 0xFE any line, 0xFF the value byte names a flag word
    /// (bit 7) or a global byte, else the argument whose word must hold the
    /// line's bit.
    pub source: u8,
    /// `+0x10 + k`.
    pub value: u8,
    /// `+0x14 + 4k`: the attribute values allowed (bit per value).
    pub mask: u32,
}

impl EventDb {
    /// Parses `Events.evt`: a 0x18-byte header (`+8`, `+9` the key, `+0x10`
    /// the event count), the events' offsets in words, then the events.
    pub fn parse(d: &[u8]) -> Result<Self> {
        let count = usize::from(u16_at(d, 0x10, EVT)?);
        let key = (u8_at(d, 8, EVT)?, u8_at(d, 9, EVT)?);
        let events = (0..count).map(|i| Event::parse(d, usize::from(u16_at(d, 0x18 + 2 * i, EVT)?) * 4)).collect::<Result<_>>()?;
        Ok(EventDb { key, events })
    }

    /// An event by id (`0x3D6C60`: the first with it).
    pub fn find(&self, id: u16) -> Option<usize> {
        self.events.iter().position(|e| e.id == id)
    }
}

impl Event {
    fn parse(d: &[u8], at: usize) -> Result<Self> {
        let rules = usize::from(u8_at(d, at + 6, EVT)?);
        let nibbles = u8_at(d, at + 7, EVT)?;
        let (queries, conditions) = (usize::from(nibbles & 15), usize::from(nibbles >> 4));
        if conditions >= 8 {
            return Err(bad(EVT, format!("event at {at:#x}: {conditions} conditions (a signed nibble)")));
        }
        let flags = u8_at(d, at + 10, EVT)?;
        let triples = |from: usize, n: usize| (0..n).map(|i| Ok([u8_at(d, from + 3 * i, EVT)?, u8_at(d, from + 3 * i + 1, EVT)?, u8_at(d, from + 3 * i + 2, EVT)?])).collect::<Result<Vec<_>>>();
        let q_at = at + 12 + align4(rules * 2);
        let c_at = q_at + align4(queries * 3);
        let mut tail = c_at + align4(conditions * 3);
        if flags & flag::ARG_MASKS != 0 {
            tail += align4(rules * 2 + 4);
        }
        let follow_ups = if flags & flag::FOLLOW_UPS != 0 {
            let n = usize::from(u8_at(d, tail, EVT)?);
            (0..n).map(|i| u16_at(d, tail + 2 + 2 * i, EVT)).collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        Ok(Event {
            id: u16_at(d, at, EVT)?,
            max_age: u16_at(d, at + 2, EVT)?,
            priority: u16_at(d, at + 4, EVT)?,
            repeat_limit: u8_at(d, at + 8, EVT)? as i8,
            probability: u8_at(d, at + 9, EVT)?,
            flags,
            queries: triples(q_at, queries)?,
            conditions: triples(c_at, conditions)?,
            follow_ups,
            rules: (0..rules).map(|r| Rule::parse(d, at + usize::from(u16_at(d, at + 12 + 2 * r, EVT)?) * 4)).collect::<Result<_>>()?,
        })
    }
}

impl Rule {
    fn parse(d: &[u8], at: usize) -> Result<Self> {
        let b4 = u8_at(d, at + 4, EVT)?;
        let parts = usize::from(b4 >> 2);
        let masks_at = at + 8 + align4(parts);
        let masks = (0..usize::from(u8_at(d, at + 6, EVT)?)).map(|i| u32_at(d, masks_at + 4 * i, EVT)).collect::<Result<_>>()?;
        let parts = (0..parts).map(|i| Part::parse(d, at + usize::from(u8_at(d, at + 8 + i, EVT)?) * 4)).collect::<Result<_>>()?;
        Ok(Rule {
            weight: u8_at(d, at, EVT)?,
            probability: u8_at(d, at + 1, EVT)?,
            gate: (u8_at(d, at + 2, EVT)?, u8_at(d, at + 3, EVT)?),
            mode: b4 & 3,
            vars: u8_at(d, at + 5, EVT)?,
            masks,
            parts,
        })
    }
}

impl Part {
    fn parse(d: &[u8], at: usize) -> Result<Self> {
        let n = u8_at(d, at + 4, EVT)? as i8;
        if !(0..5).contains(&n) {
            return Err(bad(EVT, format!("part at {at:#x}: {n} columns")));
        }
        let columns = (0..n as usize)
            .map(|k| Ok(Column { source: u8_at(d, at + 8 + k, EVT)?, value: u8_at(d, at + 0x10 + k, EVT)?, mask: u32_at(d, at + 0x14 + 4 * k, EVT)? }))
            .collect::<Result<_>>()?;
        let mut sources = [0u8; 8];
        for (k, s) in sources.iter_mut().enumerate() {
            *s = u8_at(d, at + 8 + k, EVT)?;
        }
        Ok(Part { header: u16_at(d, at, EVT)?, arg: u8_at(d, at + 2, EVT)?, kind: u8_at(d, at + 3, EVT)? as i8, columns, sources })
    }

    /// The source byte for header column `k` (`+8 + k`; the library reads
    /// it for each of the header's columns, past the part's own count).
    pub fn source(&self, k: usize) -> u8 {
        self.sources.get(k).copied().unwrap_or(0)
    }
}

/// A speech bank's header (`<name>.hdr`): its lines in the `.dat`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Header {
    /// `+0`, `+2`: the id the events name, and a sub-id (0xFFFF none).
    pub id: u16,
    pub sub: u16,
    /// `+4` bit 7: each line plays once (a bitmap of lines still allowed).
    pub once: bool,
    /// `+6`: how many recent lines it remembers (0 none).
    pub history: u8,
    /// `+7`: offsets count in 256 × (this + 1) bytes.
    pub unit_shift: u8,
    /// `+8`: the `.dat`'s size in units.
    pub size: u16,
    /// `+0xA`: kind 2's sets (none on the disc).
    pub sets: u16,
    pub lines: Vec<Line>,
    /// One mask per attribute column: a part whose column reads an
    /// argument needs the argument to share a bit with it.
    pub masks: Vec<u32>,
}

/// A line: where its stream starts, and its attribute bytes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub offset: u32,
    pub attrs: Vec<u8>,
}

impl Header {
    /// Parses a `.hdr`: `+4` the column count (low nibble), `+5` the line
    /// count, then from `+0xC` each line's offset (big-endian, in units)
    /// and its attribute bytes, the column masks at the next word, then
    /// the history (a cursor and `+6` bytes, 0xFF empty).
    pub fn parse(d: &[u8]) -> Result<Self> {
        let b4 = u8_at(d, 4, HDR)?;
        let (columns, lines) = (usize::from(b4 & 15), usize::from(u8_at(d, 5, HDR)?));
        let unit_shift = u8_at(d, 7, HDR)?;
        let unit = 256 * (u32::from(unit_shift) + 1);
        let stride = columns + 2;
        let lines = (0..lines)
            .map(|i| {
                let at = 0xC + i * stride;
                let hi = u8_at(d, at, HDR)?;
                if hi & 0x80 != 0 {
                    return Err(bad(HDR, format!("line {i}: a continued entry (bit 7 of its offset)")));
                }
                let offset = (u32::from(hi) << 8 | u32::from(u8_at(d, at + 1, HDR)?)) * unit;
                Ok(Line { offset, attrs: (0..columns).map(|k| u8_at(d, at + 2 + k, HDR)).collect::<Result<_>>()? })
            })
            .collect::<Result<Vec<_>>>()?;
        let masks_at = (lines.len() * stride + 0xF) & !3;
        Ok(Header {
            id: u16_at(d, 0, HDR)?,
            sub: u16_at(d, 2, HDR)?,
            once: b4 & 0x80 != 0,
            history: u8_at(d, 6, HDR)?,
            unit_shift,
            size: u16_at(d, 8, HDR)?,
            sets: u16_at(d, 0xA, HDR)?,
            masks: (0..columns).map(|k| u32_at(d, masks_at + 4 * k, HDR)).collect::<Result<_>>()?,
            lines,
        })
    }

    /// The `.dat`'s size in bytes.
    pub fn dat_size(&self) -> u32 {
        u32::from(self.size) * 256 * (u32::from(self.unit_shift) + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A header with two columns and three lines, built by hand.
    #[test]
    fn a_header() {
        let mut d = vec![0x35, 0x22, 0xFF, 0xFF, 0x02, 3, 3, 0, 0x10, 0, 0, 0];
        for (off, a, b) in [(0u16, 1u8, 0u8), (0x20, 2, 1), (0x41, 0, 0)] {
            d.extend(off.to_be_bytes());
            d.extend([a, b]);
        }
        d.resize((3 * 4 + 0xF) & !3, 0);
        d.extend(7u32.to_le_bytes());
        d.extend(1u32.to_le_bytes());
        d.extend([0, 0xFF, 0xFF, 0xFF]);
        let h = Header::parse(&d).unwrap();
        assert_eq!((h.id, h.sub, h.history, h.once), (0x2235, 0xFFFF, 3, false));
        assert_eq!(h.lines.iter().map(|l| l.offset).collect::<Vec<_>>(), [0, 0x2000, 0x4100]);
        assert_eq!(h.lines[1].attrs, [2, 1]);
        assert_eq!(h.masks, [7, 1]);
        assert_eq!(h.dat_size(), 0x1000);
    }

    /// Every event and header on the disc parses, and uses only what the
    /// port's library follows (`SSX3_EXTRACTED`, the dump's root).
    #[test]
    fn the_discs_speech() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED") else { return };
        let char_dir = std::path::Path::new(&root).join("DATA/AUDIO/SPEECH.BIG/data/speech/char");
        let db = EventDb::parse(&std::fs::read(char_dir.join("headers.big/data/speech/char/eventdat/Events.evt")).unwrap()).unwrap();
        assert_eq!((db.key, db.events.len()), ((1, 0), 59));
        for e in &db.events {
            assert!(e.queries.is_empty() && e.flags & !(flag::KEEP | flag::FOLLOW_UPS) == 0, "{:#x}", e.id);
            for r in &e.rules {
                assert_eq!((r.gate, r.mode, r.vars, r.masks.len()), ((0, 0), 0, 0, e.conditions.len()));
                assert!(r.parts.iter().all(|p| p.kind == 0 && p.columns.iter().all(|c| !matches!(c.source, 0xFE | 0xFF))));
            }
        }
        let bump = &db.events[db.find(0x2077).unwrap()];
        assert_eq!((bump.max_age, bump.priority, bump.rules.len(), bump.conditions[0][1]), (200, 600, 10, 1));
        let mut headers = std::collections::HashMap::new();
        // The DJ's and PA's events have a rule per language, each naming
        // its language's headers (the others then missing).
        let languages = ["ENGLISH", "FRENCH", "GERMAN", "SPANISH"].map(|l| format!("{l}.BIG/data/speech/char/langhead.big"));
        for dir in std::iter::once("SPEECH.BIG/data/speech/char/headers.big").chain(languages.iter().map(String::as_str)) {
            let dir = std::path::Path::new(&root).join("DATA/AUDIO").join(dir).join("data/speech/char");
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                if e.path().extension().is_some_and(|x| x == "hdr") {
                    let h = Header::parse(&std::fs::read(e.path()).unwrap()).unwrap();
                    assert!(!h.once && h.sets == 0);
                    assert!(h.lines.len() < 128 && h.masks.len() <= 8);
                    headers.insert(h.id, h.masks.len());
                }
            }
        }
        assert_eq!(headers.len(), 294 + 4 * 29);
        // Each part's header is there, with at least the part's columns,
        // and the columns read arguments 1 to 19 or nothing.
        let missing: Vec<u16> = db.events.iter().flat_map(|e| &e.rules).flat_map(|r| &r.parts).map(|p| p.header).filter(|h| !headers.contains_key(h)).collect();
        assert!(missing.is_empty(), "{missing:x?}");
        for p in db.events.iter().flat_map(|e| &e.rules).flat_map(|r| &r.parts) {
            assert!(p.columns.len() <= headers[&p.header], "{:#x}", p.header);
            assert!(p.sources[..headers[&p.header]].iter().all(|&s| s < 20), "{:#x}", p.header);
        }
    }
}
