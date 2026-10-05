//! EA audio block streams (`SCHl` … `SCEl`) and sound banks (`BNKl`). Spec:
//! `docs/formats/ea-audio.md`.
//!
//! Only the containers: where each stream starts and ends, and what a bank
//! holds in each slot. Decoding the samples (EA-XA, MicroTalk, PS ADPCM) is
//! left to vgmstream.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "EA audio";

/// The byte ranges of every stream in `data`: each runs from an `SCHl` block
/// to the end of its `SCEl` block. Zero padding between streams is skipped.
pub fn split_streams(data: &[u8]) -> Result<Vec<Range<usize>>> {
    let mut streams = Vec::new();
    let mut pos = 0;
    loop {
        while data.get(pos) == Some(&0) {
            pos += 1;
        }
        if pos >= data.len() {
            return Ok(streams);
        }
        if data.get(pos..pos + 4) != Some(b"SCHl") {
            return Err(bad(FORMAT, format!("expected SCHl or padding at {pos:#x}")));
        }
        let start = pos;
        loop {
            let mut r = Reader::new(data, FORMAT);
            r.seek(pos)?;
            let tag = r.array::<4>()?;
            let size = r.u32_le()? as usize;
            if size < 8 || pos + size > data.len() {
                return Err(bad(FORMAT, format!("block {:?} at {pos:#x} has size {size}", String::from_utf8_lossy(&tag))));
            }
            pos += size;
            if &tag == b"SCEl" {
                break;
            }
        }
        streams.push(start..pos);
    }
}

/// A sound bank (`BNKl`): sounds by slot, the slot being what the game asks
/// for. `+0x04` u8 version (5), `+0x05` u8, `+0x06` u16 the slot count,
/// `+0x08` and `+0x0C` two u32 (sizes), `+0x10` a u32; then from `+0x14` a
/// u32 per slot, the offset of its patch from the slot's own word (0 for an
/// empty slot).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bank {
    pub slots: Vec<Option<Patch>>,
}

/// A slot's patch (`PT`): tagged values (a tag byte, a length byte and that
/// many big-endian bytes; `0xFC` padding, `0xFF` the end). Before the first
/// `0xFD` they describe the sound (`params`: `0x06` the priority and the like),
/// after each `0xFD` a stream (`0xFE` ends one).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Patch {
    pub params: BTreeMap<u8, u32>,
    pub streams: Vec<Stream>,
}

/// A stream's description: `0x82` channels (1 if absent), `0x84` the sample
/// rate, `0x85` the sample count, `0x86`/`0x87` the loop's first and last
/// sample, `0x88` where its data is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stream {
    pub tags: BTreeMap<u8, u32>,
}

impl Stream {
    pub fn channels(&self) -> u32 {
        self.tags.get(&0x82).copied().unwrap_or(1)
    }
    pub fn rate(&self) -> u32 {
        self.tags.get(&0x84).copied().unwrap_or(22050)
    }
    pub fn samples(&self) -> u32 {
        self.tags.get(&0x85).copied().unwrap_or(0)
    }
    /// The loop, if it has one: `[start, end)` in samples.
    pub fn looping(&self) -> Option<(u32, u32)> {
        Some((self.tags.get(&0x86).copied().unwrap_or(0), *self.tags.get(&0x87)? + 1))
    }
}

impl Bank {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data, "BNKl");
        if r.array::<4>()? != *b"BNKl" {
            return Err(bad("BNKl", "no BNKl magic"));
        }
        r.seek(6)?;
        let count = usize::from(r.u16_le()?);
        let mut slots = Vec::with_capacity(count);
        for k in 0..count {
            let at = 0x14 + 4 * k;
            r.seek(at)?;
            let offset = r.u32_le()? as usize;
            slots.push(if offset == 0 { None } else { Some(Patch::parse(data, at + offset)?) });
        }
        Ok(Bank { slots })
    }

    /// The 1-based number vgmstream gives a slot's sound (`x.bnk.<n>.wav`):
    /// its place among the slots that aren't empty.
    pub fn subsong(&self, slot: usize) -> Option<usize> {
        self.slots.get(slot)?.as_ref()?;
        Some(self.slots[..=slot].iter().filter(|s| s.is_some()).count())
    }
}

impl Patch {
    fn parse(data: &[u8], at: usize) -> Result<Self> {
        if data.get(at..at + 2) != Some(b"PT") {
            return Err(bad("BNKl", format!("no PT patch at {at:#x}")));
        }
        let mut p = Patch::default();
        let mut stream: Option<Stream> = None;
        let mut pos = at + 4;
        loop {
            let tag = *data.get(pos).ok_or_else(|| bad("BNKl", format!("patch at {at:#x} runs off the end")))?;
            pos += 1;
            match tag {
                0xFF => break,
                0xFC => {}
                0xFD => p.streams.extend(stream.replace(Stream::default())),
                0xFE => p.streams.extend(stream.take()),
                _ => {
                    let n = usize::from(*data.get(pos).ok_or_else(|| bad("BNKl", "truncated tag"))?);
                    let bytes = data.get(pos + 1..pos + 1 + n).ok_or_else(|| bad("BNKl", "truncated tag"))?;
                    let v = bytes.iter().fold(0u32, |v, &b| v << 8 | u32::from(b));
                    pos += 1 + n;
                    match &mut stream {
                        Some(s) => s.tags.insert(tag, v),
                        None => p.params.insert(tag, v),
                    };
                }
            }
        }
        p.streams.extend(stream);
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = tag.to_vec();
        b.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
        b.extend_from_slice(body);
        b
    }

    fn stream(samples: &[u8]) -> Vec<u8> {
        [block(b"SCHl", b"PT\0\0"), block(b"SCCl", &[1, 0, 0, 0]), block(b"SCDl", samples), block(b"SCEl", &[])].concat()
    }

    #[test]
    fn splits_padded_streams() {
        let (a, b) = (stream(&[1, 2, 3]), stream(&[4; 9]));
        let data = [a.clone(), vec![0; 13], b.clone(), vec![0; 5]].concat();
        let ranges = split_streams(&data).unwrap();
        assert_eq!(ranges.len(), 2);
        assert_eq!(&data[ranges[0].clone()], &a[..]);
        assert_eq!(&data[ranges[1].clone()], &b[..]);
    }

    #[test]
    fn rejects_garbage_and_truncation() {
        assert!(split_streams(b"SCHl\x40\0\0\0").is_err());
        let mut data = stream(&[1]);
        data.push(0xAA);
        assert!(split_streams(&data).is_err());
    }

    /// Every bank in `AUDIO.BIG` parses; the world's MAIN bank has 124 slots,
    /// 42 of them sounds, slot 54 (the wall hit) its 13th; the board's first
    /// sound loops from sample 5 to 115,300.
    #[test]
    fn retail_banks_parse() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/AUDIO/AUDIO.BIG").unwrap().unwrap();
        let first = iso.read_range(&e, 0, 16).unwrap();
        let header = iso.read_range(&e, 0, crate::big::header_len(&first).unwrap()).unwrap();
        let index = crate::big::parse_index(&header).unwrap();
        let mut banks = 0;
        for m in index.members.iter().filter(|m| m.name.to_ascii_lowercase().ends_with(".bnk")) {
            let data = iso.read_range(&e, m.offset.into(), m.size as usize).unwrap();
            let b = Bank::parse(&data).unwrap_or_else(|err| panic!("{}: {err}", m.name));
            assert!(b.slots.iter().flatten().all(|p| !p.streams.is_empty() && p.streams[0].samples() > 0), "{}", m.name);
            if m.name.ends_with("zBxsfx.bnk") {
                assert_eq!((b.slots.len(), b.slots.iter().flatten().count(), b.subsong(54)), (124, 42, Some(13)));
            }
            if m.name.ends_with("zboard.bnk") {
                let s = &b.slots.iter().flatten().next().unwrap().streams[0];
                assert_eq!((s.rate(), s.looping()), (22050, Some((5, 115_300))));
            }
            banks += 1;
        }
        assert!(banks > 100, "{banks}");
    }

    /// Every speech file splits cleanly; the first one holds 30 streams.
    #[test]
    fn retail_speech_splits() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/AUDIO/SPEECH.BIG").unwrap().unwrap();
        let first = iso.read_range(&e, 0, 16).unwrap();
        let header = iso.read_range(&e, 0, crate::big::header_len(&first).unwrap()).unwrap();
        let index = crate::big::parse_index(&header).unwrap();
        let mut total = 0;
        for m in index.members.iter().filter(|m| m.name.ends_with(".dat")) {
            let data = iso.read_range(&e, m.offset.into(), m.size as usize).unwrap();
            let n = split_streams(&data).unwrap_or_else(|err| panic!("{}: {err}", m.name)).len();
            if m.name.ends_with("Aggression_Response_ari.dat") {
                assert_eq!(n, 30);
            }
            total += n;
        }
        assert!(total > 1000, "{total}");
    }
}
