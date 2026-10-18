//! EA audio block streams (`SCHl` … `SCEl`) and sound banks (`BNKl`). Spec:
//! `docs/formats/ea-audio.md`.
//!
//! Only the containers: where each stream starts and ends, and what a bank
//! holds in each slot. The samples are decoded by [`crate::ea_codec`].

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

/// The stream starting at `at` in `r` (an `SCHl` block), read block by
/// block up to the end of its `SCEl` (or the data's end): a music part from
/// its `.mus` without reading the whole file.
pub fn read_stream<R: std::io::Read + std::io::Seek>(r: &mut R, at: u64) -> Result<Vec<u8>> {
    r.seek(std::io::SeekFrom::Start(at))?;
    let mut out = Vec::new();
    loop {
        let mut head = [0u8; 8];
        if r.read_exact(&mut head).is_err() {
            break;
        }
        let size = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        if size < 8 || !head.starts_with(b"SC") {
            return Err(bad(FORMAT, format!("block {:?} of size {size} at {:#x}", String::from_utf8_lossy(&head[..4]), at + out.len() as u64)));
        }
        let start = out.len();
        out.extend_from_slice(&head);
        out.resize(start + size, 0);
        r.read_exact(&mut out[start + 8..])?;
        if &head[..4] == b"SCEl" {
            break;
        }
    }
    if !out.starts_with(b"SCHl") {
        return Err(bad(FORMAT, format!("no SCHl at {at:#x}")));
    }
    Ok(out)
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
    /// The regions the library reads ([`Region`]).
    pub regions: Vec<Region>,
}

/// One region of a patch as the EA sound library reads it into its patch
/// record (`0x3BA610`, from the voice start's caller `0x3BB0D8`): the tags
/// up to an `0xFE` (or the patch's end), each region starting from the
/// library's defaults. A play request plays every region whose ranges take
/// its velocity and key (the game's requests: 127 and 60). Values are the
/// tags' big-endian bytes sign-extended by their length, then cut to the
/// record's field. Tables (envelope, tremolo, vibrato) are at the tag's
/// value bytes plus its value. `docs/formats/ea-audio.md`, *Regions*.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// Tags 1-2 and 3-4: the velocities and keys it plays for (0-127).
    pub velocity: (i8, i8),
    pub key: (i8, i8),
    /// Tag 6 (`+0x0C`): its priority for a voice.
    pub priority: i8,
    /// Tag 7 (`+0x0D`): the key the sample sounds at its own rate (60); a
    /// request's key plays it (key - this) x 100 cents up.
    pub root_key: i8,
    /// Tag 8 (`+0x0E`): the envelope segment a MIDI note-off jumps to,
    /// its release (−1: none, the note keyed off).
    pub release: i8,
    /// Tag 9 (`+0x0F`): the envelope's segments (1).
    pub env_count: u8,
    /// Tag 0x0A (`+0x10`): the bend's range in semitones (0: a bend does
    /// nothing).
    pub bend_range: i8,
    /// Tag 0x0C (`+0x11`): its pan (64 the middle), and tag 0x0D's spread.
    pub pan: i8,
    pub pan_spread: i8,
    /// Tag 0x0E (`+0x14`): its volume (127), and tag 0x0F's spread.
    pub volume: i8,
    pub volume_spread: i8,
    /// Tag 0x10 (`+0x04`, cents) and tag 0x11's spread (`+0x06`).
    pub fine_tune: i16,
    pub pitch_spread: i16,
    /// Tag 0x19 (`+0x28`): the envelope, (ticks of 10 ms, level 0-127) per
    /// segment (a negative time: for ever); without one, 127 for ever
    /// (`0x44C180`). Tag 0x1C (`+0x1A`): the level it starts from (127).
    pub envelope: Vec<(i32, i32)>,
    pub env_start: i8,
    /// Tag 0x1D (`+0x2C`): a volume table stepped a tick at a time (tag
    /// 0x1E's entries, `+0x1B`), from a random entry below tag 0x1F's
    /// (`+0x1C`).
    pub tremolo: Vec<i8>,
    pub tremolo_start: u8,
    /// Tag 0x20 (`+0x30`): a pitch table stepped likewise (tag 0x21's
    /// entries, `+0x1D`; from a random one when tag 0x23 `+0x1E` is set), each
    /// entry's offset from 64 x tag 0x22 (`+0x54`) / 64 cents.
    pub vibrato: Vec<i8>,
    pub vibrato_depth: i16,
    pub vibrato_random: bool,
    /// The stream's tags (`0x80` on).
    pub stream: Stream,
}

impl Default for Region {
    /// The library's defaults (`0x3BA610`).
    fn default() -> Self {
        Region {
            velocity: (0, 127),
            key: (0, 127),
            priority: 0,
            root_key: 60,
            release: -1,
            env_count: 1,
            bend_range: 0,
            pan: 64,
            pan_spread: 0,
            volume: 127,
            volume_spread: 0,
            fine_tune: 0,
            pitch_spread: 0,
            envelope: vec![(i32::MAX, 127)],
            env_start: 127,
            tremolo: Vec::new(),
            tremolo_start: 0,
            vibrato: Vec::new(),
            vibrato_depth: 0,
            vibrato_random: false,
            stream: Stream::default(),
        }
    }
}

impl Region {
    /// Whether a request of `velocity` and `key` plays it (`0x3BB0D8`).
    pub fn plays(&self, velocity: i8, key: i8) -> bool {
        (self.velocity.0..=self.velocity.1).contains(&velocity) && (self.key.0..=self.key.1).contains(&key)
    }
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

    /// The bank `data` cut to one sound: region `region` of slot `slot`'s
    /// patch (its place in [`Patch::regions`]) as the whole patch of the only
    /// slot, its tag bytes as they are, the header's sizes and the sample
    /// data untouched (`0x88` counts from the bank's start). A decoder that
    /// gives a sound's first region only (vgmstream) gives that region's
    /// samples from it. The region's table tags point elsewhere once moved.
    pub fn region_bank(data: &[u8], slot: usize, region: usize) -> Result<Vec<u8>> {
        let bank = Bank::parse(data)?;
        if bank.slots.get(slot).is_none_or(Option::is_none) {
            return Err(bad("BNKl", format!("slot {slot} is empty")));
        }
        let word = 0x14 + 4 * slot;
        let patch = word + u32::from_le_bytes(data[word..word + 4].try_into().unwrap()) as usize;
        let (_, span) = regions(data, patch + 4)?.into_iter().nth(region).ok_or_else(|| bad("BNKl", format!("slot {slot} has no region {region}")))?;
        // The patch starts after the slot table, so the cut one, no longer
        // than the region with its terminator and the patch's four bytes,
        // ends where the region did: before the samples.
        if patch < 0x18 {
            return Err(bad("BNKl", "a patch inside the slot table"));
        }
        let mut cut = data[patch..patch + 4].to_vec();
        cut.extend_from_slice(&data[span]);
        cut.push(0xFF);
        let mut out = data.to_vec();
        out[6..8].copy_from_slice(&1u16.to_le_bytes());
        out[0x14..0x18].copy_from_slice(&4u32.to_le_bytes());
        out[0x18..0x18 + cut.len()].copy_from_slice(&cut);
        Ok(out)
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
        p.regions = regions(data, at + 4)?.into_iter().map(|(r, _)| r).collect();
        Ok(p)
    }

    /// Whether region `k` sounds other samples than the first region's,
    /// the only ones a decoder of the bank as such gives (vgmstream's
    /// subsong): a stream of its own.
    pub fn own_samples(&self, k: usize) -> bool {
        k > 0 && self.regions.get(k).zip(self.regions.first()).is_some_and(|(r, first)| r.stream != first.stream)
    }
}

/// A tag's value as the library reads it (`0x3C6E48`): big-endian,
/// sign-extended for lengths 1-3.
fn signed(bytes: &[u8]) -> i32 {
    let v = bytes.iter().fold(0u32, |v, &b| v << 8 | u32::from(b));
    match bytes.len() {
        1 => i32::from(v as u8 as i8),
        2 => i32::from(v as u16 as i16),
        3 => ((v << 8) as i32) >> 8,
        _ => v as i32,
    }
}

/// The table tags' places in a region, read once its counts are known.
#[derive(Default)]
struct Tables {
    envelope: Option<usize>,
    tremolo: Option<usize>,
    vibrato: Option<usize>,
}

impl Tables {
    /// The region's tables from the data: the envelope's segments as pairs
    /// of little-endian words, the others' entries as signed bytes.
    fn read(self, r: &mut Region, data: &[u8]) -> Result<()> {
        if let Some(at) = self.envelope {
            r.envelope = (0..usize::from(r.env_count))
                .map(|k| {
                    let e = data.get(at + 8 * k..at + 8 * k + 8).ok_or_else(|| bad("BNKl", "envelope off the end"))?;
                    Ok((i32::from_le_bytes(e[..4].try_into().unwrap()), i32::from_le_bytes(e[4..].try_into().unwrap())))
                })
                .collect::<Result<_>>()?;
        }
        for (at, table) in [(self.tremolo, &mut r.tremolo), (self.vibrato, &mut r.vibrato)] {
            if let Some(at) = at {
                let n = table.len();
                let bytes = data.get(at..at + n).ok_or_else(|| bad("BNKl", "table off the end"))?;
                *table = bytes.iter().map(|&b| b as i8).collect();
            } else {
                table.clear();
            }
        }
        Ok(())
    }
}

/// The patch's regions from its first tag (`0x3BA610` over the tag walker
/// `0x3C6ED8`: `0xFC` skipped, `0xFD` passed, `0xFE` ends a region, `0xFF`
/// the patch; a length byte of `0xFF` takes a 4-byte length), each with the
/// bytes it was read from (its terminator not included).
fn regions(data: &[u8], mut pos: usize) -> Result<Vec<(Region, Range<usize>)>> {
    let truncated = || bad("BNKl", "truncated tag");
    let mut out = Vec::new();
    let mut r = Region::default();
    let mut tables = Tables::default();
    let mut any = false;
    let mut start = pos;
    loop {
        let tag = *data.get(pos).ok_or_else(truncated)?;
        pos += 1;
        match tag {
            0xFC | 0xFD => continue,
            0xFE | 0xFF => {
                if any {
                    std::mem::take(&mut tables).read(&mut r, data)?;
                    out.push((std::mem::take(&mut r), start..pos - 1));
                }
                any = false;
                start = pos;
                if tag == 0xFF {
                    return Ok(out);
                }
                continue;
            }
            _ => {}
        }
        let mut n = usize::from(*data.get(pos).ok_or_else(truncated)?);
        pos += 1;
        if n == 0xFF {
            n = u32::from_be_bytes(data.get(pos..pos + 4).ok_or_else(truncated)?.try_into().unwrap()) as usize;
            pos += 4;
        }
        let bytes = data.get(pos..pos + n).ok_or_else(truncated)?;
        let at = pos;
        pos += n;
        any = true;
        let v = if n < 5 { signed(bytes) } else { 0 };
        let place = |v: i32| at.checked_add_signed(v as isize);
        match tag {
            1 => r.velocity.0 = v as i8,
            2 => r.velocity.1 = v as i8,
            3 => r.key.0 = v as i8,
            4 => r.key.1 = v as i8,
            6 => r.priority = v as i8,
            7 => r.root_key = v as i8,
            8 => r.release = v as i8,
            9 => r.env_count = v as u8,
            0x0A => r.bend_range = v as i8,
            0x0C => r.pan = v as i8,
            0x0D => r.pan_spread = v as i8,
            0x0E => r.volume = v as i8,
            0x0F => r.volume_spread = v as i8,
            0x10 => r.fine_tune = v as i16,
            0x11 => r.pitch_spread = v as i16,
            0x19 => tables.envelope = place(v),
            0x1C => r.env_start = v as i8,
            // The tables' lengths ride in their vectors until they're read.
            0x1D => tables.tremolo = place(v),
            0x1E => r.tremolo.resize(usize::from(v as u8), 0),
            0x1F => r.tremolo_start = v as u8,
            0x20 => tables.vibrato = place(v),
            0x21 => r.vibrato.resize(usize::from(v as u8), 0),
            0x22 => r.vibrato_depth = v as i16,
            0x23 => r.vibrato_random = v as u8 != 0,
            t if t >= 0x80 => {
                r.stream.tags.insert(t, bytes.iter().fold(0u32, |v, &b| v << 8 | u32::from(b)));
            }
            _ => {}
        }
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
    /// sound loops from sample 5 to 115,300; 53 regions sound samples of
    /// their own.
    #[test]
    fn retail_banks_parse() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/AUDIO/AUDIO.BIG").unwrap().unwrap();
        let first = iso.read_range(&e, 0, 16).unwrap();
        let header = iso.read_range(&e, 0, crate::big::header_len(&first).unwrap()).unwrap();
        let index = crate::big::parse_index(&header).unwrap();
        let (mut banks, mut own) = (0, 0);
        for m in index.members.iter().filter(|m| m.name.to_ascii_lowercase().ends_with(".bnk")) {
            let data = iso.read_range(&e, m.offset.into(), m.size as usize).unwrap();
            let b = Bank::parse(&data).unwrap_or_else(|err| panic!("{}: {err}", m.name));
            assert!(b.slots.iter().flatten().all(|p| !p.streams.is_empty() && p.streams[0].samples() > 0), "{}", m.name);
            // Each region on samples of its own cuts into a bank whose one
            // sound is its stream.
            for (slot, p) in b.slots.iter().enumerate() {
                for k in (0..p.as_ref().map_or(0, |p| p.regions.len())).filter(|&k| p.as_ref().unwrap().own_samples(k)) {
                    let one = Bank::parse(&Bank::region_bank(&data, slot, k).unwrap()).unwrap();
                    assert_eq!(one.slots.len(), 1);
                    assert_eq!(one.slots[0].as_ref().unwrap().streams[0], p.as_ref().unwrap().regions[k].stream, "{} slot {slot}", m.name);
                    own += 1;
                }
            }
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
        assert_eq!(own, 53, "regions on samples of their own");
    }

    /// A slot of two regions, each on samples of its own: cut to the second,
    /// the bank's one sound is that region, the samples where they were.
    #[test]
    fn cuts_a_region_into_a_bank_of_its_own() {
        // The patch at 0x18: a region at root key 72 on the 16 samples at
        // 0x40, then one at volume 60 on the 8 at 0x48.
        #[rustfmt::skip]
        let patch = [
            b'P', b'T', 5, 0,
            7, 1, 72, 0xFD, 0x85, 2, 0, 16, 0x88, 4, 0, 0, 0, 0x40, 0xFE,
            0x0E, 1, 60, 0xFD, 0x85, 1, 8, 0x88, 4, 0, 0, 0, 0x48, 0xFF,
        ];
        let mut data = b"BNKl\x05\x00".to_vec();
        data.extend(1u16.to_le_bytes());
        for word in [0x40u32, 16, 0, 4] {
            data.extend(word.to_le_bytes());
        }
        data.extend(patch);
        data.resize(0x40, 0);
        data.extend(0..16u8);
        let p = Bank::parse(&data).unwrap().slots[0].clone().unwrap();
        assert_eq!((p.regions.len(), p.regions[0].root_key, p.regions[1].volume), (2, 72, 60));
        assert!(!p.own_samples(0) && p.own_samples(1) && !p.own_samples(2));
        let cut = Bank::region_bank(&data, 0, 1).unwrap();
        let one = Bank::parse(&cut).unwrap();
        assert_eq!(one.slots.len(), 1);
        let q = one.slots[0].as_ref().unwrap();
        assert_eq!((&q.regions[..], &q.streams[..]), (&p.regions[1..], std::slice::from_ref(&p.regions[1].stream)));
        assert_eq!(cut[0x40..], data[0x40..]);
        assert!(Bank::region_bank(&data, 0, 2).is_err() && Bank::region_bank(&data, 1, 0).is_err());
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
