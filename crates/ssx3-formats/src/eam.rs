//! EA's MIDI sequences (`.eam`, `MIDx`): the crowd's cheers, falls and
//! anticipation (`AUDIO.BIG`'s `data/audio/*.eam`, named by `CROWD.INF`).
//! Spec: `docs/formats/eam.md`.
//!
//! Read as the sound library's sequencer reads them (`0x3B9550` the play,
//! `0x3B9000` a step): after the magic, records of a wait, a status byte and
//! one or two data bytes. A record runs, then its wait (in the library's
//! 10 ms ticks) passes before the next; note offs and ons, controllers and
//! pitch bends take a second data byte, the rest one. A status of `0xF_`
//! with `0x2F` ends the sequence; the converter fills long waits with
//! `FF F8` records that do nothing.

use crate::{Result, bad};

/// The controllers the sequencer acts on (`0x3B8D30`); the others are read
/// and ignored.
pub mod control {
    /// The channel's volume (0–127): its notes' levels are it × the
    /// sequence's level / 128.
    pub const VOLUME: u8 = 7;
    /// The channel's pan (0–127, 64 the middle), as an azimuth added to its
    /// notes'.
    pub const PAN: u8 = 10;
    /// A loop's start: the record after this one.
    pub const LOOP_START: u8 = 20;
    /// A loop's end: back to the start this many times more (127 and up:
    /// for ever).
    pub const LOOP_END: u8 = 30;
}

/// What a record does (its status byte's high nibble; the low one is the
/// channel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `0x8_`: the note's release (its velocity byte is skipped).
    NoteOff { channel: u8, key: u8, velocity: u8 },
    /// `0x9_`: a note: the channel's program played at the key and velocity.
    NoteOn { channel: u8, key: u8, velocity: u8 },
    /// `0xB_`: a controller ([`control`]).
    Control { channel: u8, control: u8, value: u8 },
    /// `0xC_`: the channel's program, the patch (slot) of the play's bank
    /// its notes take.
    Program { channel: u8, program: u8 },
    /// `0xE_`: the channel's bend, the high seven bits of msb × 128 + lsb.
    Bend { channel: u8, lsb: u8, msb: u8 },
    /// `0xF_` with `0x2F`: the end, once the sequence's notes have ended.
    End,
    /// Anything else (`FF F8`, the fillers; `0xA_`, `0xD_` and data bytes
    /// where a status should be): one data byte, nothing done.
    Other { status: u8, data: u8 },
}

/// One record: what it does and the library ticks before the next runs (0:
/// the next runs in the same tick).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub kind: Kind,
    pub wait: u8,
}

/// A sequence: its records up to and including the end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Eam {
    pub records: Vec<Record>,
}

/// The magic the files start with (`0x7844494D` as a word); the play skips
/// it, or the eight bytes of an older header starting `MD`.
pub const MAGIC: &[u8; 4] = b"MIDx";

/// Parses a sequence: the records after the header up to the end record.
/// Data past the end (the files' trailing zero, the end's length byte as
/// in a standard MIDI file) isn't read.
pub fn parse(data: &[u8]) -> Result<Eam> {
    let mut at = if data.starts_with(MAGIC) {
        4
    } else if data.starts_with(b"MD") {
        8
    } else {
        0
    };
    let mut records = Vec::new();
    loop {
        let head = data.get(at..at + 3).ok_or_else(|| bad("MIDx", format!("no end record (at {at})")))?;
        let (wait, status, d1) = (head[0], head[1], head[2]);
        at += 3;
        let channel = status & 0x0F;
        let mut second = || -> Result<u8> {
            let v = *data.get(at).ok_or_else(|| bad("MIDx", "truncated record"))?;
            at += 1;
            Ok(v)
        };
        let kind = match status & 0xF0 {
            0x80 => Kind::NoteOff { channel, key: d1, velocity: second()? },
            0x90 => Kind::NoteOn { channel, key: d1, velocity: second()? },
            0xB0 => Kind::Control { channel, control: d1, value: second()? },
            0xC0 => Kind::Program { channel, program: d1 },
            0xE0 => Kind::Bend { channel, lsb: d1, msb: second()? },
            0xF0 if d1 == 0x2F => Kind::End,
            _ => Kind::Other { status, data: d1 },
        };
        records.push(Record { kind, wait });
        if kind == Kind::End {
            return Ok(Eam { records });
        }
    }
}

impl Eam {
    /// The tick each record runs on, from 1 (the play's first tick), with
    /// no loops taken.
    pub fn ticks(&self) -> Vec<u32> {
        let mut t = 1;
        self.records
            .iter()
            .map(|r| {
                let at = t;
                t += u32::from(r.wait);
                at
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_waits() {
        // A program, the pan and volume in the next tick, a note held 300
        // ticks through a filler, its release, the end and its length byte.
        let data = [b"MIDx".as_slice(), &[1, 0xC0, 16, 0, 0xB0, 10, 64, 1, 0xB0, 7, 110, 255, 0x90, 60, 127, 45, 0xFF, 0xF8, 0, 0x80, 60, 0, 0, 0xF0, 0x2F, 0]].concat();
        let e = parse(&data).unwrap();
        let kinds: Vec<_> = e.records.iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Program { channel: 0, program: 16 },
                Kind::Control { channel: 0, control: control::PAN, value: 64 },
                Kind::Control { channel: 0, control: control::VOLUME, value: 110 },
                Kind::NoteOn { channel: 0, key: 60, velocity: 127 },
                Kind::Other { status: 0xFF, data: 0xF8 },
                Kind::NoteOff { channel: 0, key: 60, velocity: 0 },
                Kind::End,
            ]
        );
        assert_eq!(e.ticks(), [1, 2, 2, 3, 258, 303, 303]);
        assert!(parse(&data[..data.len() - 4]).is_err());
        // An `MD` header is eight bytes.
        assert_eq!(parse(&[b"MD\0\0\0\0\0\0".as_slice(), &[0, 0xFF, 0x2F]].concat()).unwrap().records.len(), 1);
    }

    /// The disc's nine sequences (`AUDIO.BIG`): each sets its program, holds
    /// its notes 2,000 ticks (20 s) and ends; the falls play patch 16, the
    /// anticipation 17 and the cheers 18 (`Crowd.bnk`), at keys 59–64.
    #[test]
    fn retail_sequences() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/AUDIO/AUDIO.BIG").unwrap().unwrap();
        let first = iso.read_range(&e, 0, 16).unwrap();
        let header = iso.read_range(&e, 0, crate::big::header_len(&first).unwrap()).unwrap();
        let index = crate::big::parse_index(&header).unwrap();
        let mut seen = 0;
        for m in index.members.iter().filter(|m| m.name.to_ascii_lowercase().ends_with(".eam")) {
            let data = iso.read_range(&e, m.offset.into(), m.size as usize).unwrap();
            let eam = parse(&data).unwrap_or_else(|err| panic!("{}: {err}", m.name));
            let name = m.name.rsplit(['/', '\\']).next().unwrap().to_ascii_lowercase();
            let program = if name.starts_with("ahh") { 16 } else if name.starts_with("anticipation") { 17 } else { 18 };
            assert_eq!(eam.records[0].kind, Kind::Program { channel: 0, program }, "{name}");
            assert_eq!(eam.records.last().unwrap().kind, Kind::End);
            let ticks = eam.ticks();
            let mut on = std::collections::HashMap::new();
            let mut notes = 0;
            for (r, t) in eam.records.iter().zip(&ticks) {
                match r.kind {
                    Kind::NoteOn { key, .. } => {
                        assert!((59..=64).contains(&key), "{name}");
                        on.insert(key, *t);
                        notes += 1;
                    }
                    Kind::NoteOff { key, .. } => assert_eq!(t - on[&key], 2000, "{name}"),
                    _ => {}
                }
            }
            assert!((1..=2).contains(&notes), "{name}");
            seen += 1;
        }
        assert_eq!(seen, 9);
    }
}
