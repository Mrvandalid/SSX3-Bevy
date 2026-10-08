//! EA PATH interactive music maps (`.mpf` starting `xDFP`). Spec:
//! `docs/formats/ea-audio.md`, *The map's layout*; how the engine plays
//! one: `docs/code/sound.md`, *PATH*.
//!
//! A map is a graph of nodes (segments, parts, loop nodes), the events the
//! game posts (its cues), routers, and a sample table whose entries locate
//! each segment's audio: in the song's `.mus` (track 0, the main stream) or
//! in its loop bank (track 1). `ssx3-extract audio` writes track 0's entry
//! `i` as `<map>.<i + 1>.wav`.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "xDFP";

/// A parsed map.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Map {
    /// The map byte (`+0x0C`): the instance id's selector (0 on the disc).
    pub map_byte: u8,
    pub sections: u8,
    pub nodes: Vec<Node>,
    pub events: Vec<Event>,
    /// Each router's (from, to) node pairs (none on the disc).
    pub routers: Vec<Vec<(u16, u16)>>,
    /// Each track's range of [`Map::samples`].
    pub tracks: Vec<std::ops::Range<usize>>,
    pub samples: Vec<Sample>,
}

/// A node: its four header words and branches (`path_walk`,
/// `path_choose_branch`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub words: [u32; 4],
    pub branches: Vec<Branch>,
}

/// A branch: taken when the control value lies in `min..=max`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Branch {
    pub min: i8,
    pub max: i8,
    pub target: i16,
}

/// A segment's audio (8 bytes): its offset in 128-byte units in the `.mus`
/// (for a bank, bank << 16 | first sample) and its length in ms.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sample {
    pub offset: u32,
    pub ms: u32,
}

/// An event: four header words, then its actions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Event {
    pub header: [u32; 4],
    pub actions: Vec<Action>,
}

/// An action (16 bytes): word 0 the stream slots (bits 0–23) and the
/// instance bits (24–31), word 1 a deadline, word 2 byte 1 the type, word 3
/// the argument.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Action(pub [u32; 4]);

impl Node {
    /// Above 0 a segment (sample entry kind − 1); 0 a part; −1 a loop node;
    /// −2 a random pick; −3 posts an event.
    pub fn kind(&self) -> i16 {
        self.words[0] as u16 as i16
    }
    /// The stream slot it plays on (word 0 bits 16–20).
    pub fn slot(&self) -> usize {
        (self.words[0] >> 16 & 0x1F) as usize
    }
    /// Its section (bits 21–26).
    pub fn section(&self) -> u32 {
        self.words[0] >> 21 & 0x3F
    }
    /// A loop node's count (bits 28–31, signed: 15 is −1, forever).
    pub fn loop_count(&self) -> i32 {
        (self.words[0] as i32) >> 28
    }
    /// The count's raw 4 bits.
    pub fn loop_bits(&self) -> u32 {
        self.words[0] >> 28
    }
    /// The router leaving it (word 1's low byte, 0 none).
    pub fn router(&self) -> u8 {
        self.words[1] as u8
    }
    /// A part choosing its next node at random (word 1 bits 17–19 = 1).
    pub fn random(&self) -> bool {
        self.words[1] & 0xE0000 == 0x20000
    }
    /// Bars and beats per bar (word 1 bits 20–23, 24–27).
    pub fn bars(&self) -> u32 {
        self.words[1] >> 20 & 0xF
    }
    pub fn beats(&self) -> u32 {
        self.words[1] >> 24 & 0xF
    }
    /// A part's sync mode (word 2 bits 8–9, as 0x100, 0x200, 0x300).
    pub fn sync(&self) -> u32 {
        self.words[2] & 0x300
    }
    /// A part's auto-fade (word 2 bits 10–14; 0 on the disc).
    pub fn auto_fade(&self) -> u32 {
        self.words[2] >> 10 & 0x1F
    }
    /// A segment's part node, or a part's id (word 2 bits 20–31).
    pub fn part(&self) -> u32 {
        self.words[2] >> 20
    }
    /// A segment replayed beat by beat (word 3 bit 1).
    pub fn replay(&self) -> bool {
        self.words[3] & 2 != 0
    }
    /// A −3 node's event (word 3 bits 2–13).
    pub fn event(&self) -> usize {
        (self.words[3] >> 2 & 0xFFF) as usize
    }
}

impl Event {
    /// Its index (header word 3, low 16 bits).
    pub fn index(&self) -> u32 {
        self.header[3] & 0xFFFF
    }
}

impl Action {
    pub fn slots(&self) -> u32 {
        self.0[0] & 0xFF_FFFF
    }
    pub fn instance_bits(&self) -> u32 {
        self.0[0] >> 24
    }
    pub fn deadline(&self) -> u32 {
        self.0[1]
    }
    /// 1 condition, 2 wait, 3 wait for the beat, 4 branch, 5 pause, 6 fade,
    /// 7 channel level, 8 effect send, 9 level, 10 set register, 11 fade the
    /// channel level, 12 post event, 13–15 enable or disable, 16 fade the
    /// effect send.
    pub fn kind(&self) -> u8 {
        (self.0[2] >> 8) as u8
    }
    pub fn mode(&self) -> u32 {
        self.0[2]
    }
    pub fn arg(&self) -> u32 {
        self.0[3]
    }
}

impl Map {
    /// The track a sample-table entry belongs to.
    pub fn track_of(&self, sample: usize) -> Option<usize> {
        self.tracks.iter().position(|t| t.contains(&sample))
    }

    /// The node a segment kind's entry belongs to (`kind − 1`).
    pub fn sample(&self, kind: i16) -> Option<Sample> {
        usize::try_from(kind - 1).ok().and_then(|i| self.samples.get(i).copied())
    }
}

/// Parses a map (`path_load_map`, `0x3D1EA0`: `xDFP`, version 4).
pub fn parse(data: &[u8]) -> Result<Map> {
    let mut r = Reader::new(data, FORMAT);
    if r.array::<4>()? != *b"xDFP" {
        return Err(bad(FORMAT, "no xDFP magic"));
    }
    if r.u8()? != 4 {
        return Err(bad(FORMAT, "not version 4"));
    }
    r.seek(0x0C)?;
    let map_byte = r.u8()?;
    let (ntracks, sections, nevents, nrouters) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?);
    r.seek(0x12)?;
    let nnodes = usize::from(r.u16_le()?);
    r.seek(0x20)?;
    let offsets = (0..nnodes).map(|_| r.u16_le().map(|o| usize::from(o) * 4)).collect::<Result<Vec<_>>>()?;
    let mut nodes = Vec::with_capacity(nnodes);
    let mut end = 0x20 + 2 * nnodes;
    for &at in &offsets {
        r.seek(at)?;
        let words = [r.u32_le()?, r.u32_le()?, r.u32_le()?, r.u32_le()?];
        let n = (words[1] >> 12 & 0x1F) as usize;
        let mut branches = Vec::with_capacity(n);
        for _ in 0..n {
            let (min, max) = (r.u8()? as i8, r.u8()? as i8);
            branches.push(Branch { min, max, target: r.u16_le()? as i16 });
        }
        end = end.max(r.pos());
        nodes.push(Node { words, branches });
    }
    let events_at = end.next_multiple_of(4);
    r.seek(events_at)?;
    let event_offsets = (0..nevents).map(|_| r.u16_le().map(|o| usize::from(o) * 4)).collect::<Result<Vec<_>>>()?;
    let mut end = r.pos();
    let mut events = Vec::with_capacity(event_offsets.len());
    for &at in &event_offsets {
        r.seek(at)?;
        let header = [r.u32_le()?, r.u32_le()?, r.u32_le()?, r.u32_le()?];
        let n = (header[3] >> 16 & 0x3F) as usize;
        let actions = (0..n).map(|_| Ok(Action([r.u32_le()?, r.u32_le()?, r.u32_le()?, r.u32_le()?]))).collect::<Result<Vec<_>>>()?;
        end = end.max(r.pos());
        events.push(Event { header, actions });
    }
    r.seek(end.next_multiple_of(4))?;
    let router_offsets = (0..=usize::from(nrouters)).map(|_| r.u32_le().map(|o| o as usize * 4)).collect::<Result<Vec<_>>>()?;
    let mut routers = Vec::with_capacity(usize::from(nrouters));
    for w in router_offsets.windows(2) {
        r.seek(w[0])?;
        let pairs = (w[0]..w[1]).step_by(4).map(|_| r.u32_le().map(|v| ((v >> 16) as u16, v as u16))).collect::<Result<Vec<_>>>()?;
        routers.push(pairs);
    }
    let tracks_at = *router_offsets.last().expect("one offset at least");
    r.seek(tracks_at)?;
    let track_offsets = (0..=usize::from(ntracks)).map(|_| r.u32_le().map(|o| o as usize * 4)).collect::<Result<Vec<_>>>()?;
    let table = tracks_at + 4 * (usize::from(ntracks) + 1);
    let file_end = *track_offsets.last().expect("one offset at least");
    if file_end < table || file_end > data.len() || (file_end - table) % 8 != 0 {
        return Err(bad(FORMAT, format!("sample table {table:#x}..{file_end:#x} in {:#x} bytes", data.len())));
    }
    let tracks = track_offsets.windows(2).map(|w| (w[0].saturating_sub(table)) / 8..(w[1].saturating_sub(table)) / 8).collect();
    r.seek(table)?;
    let samples = (0..(file_end - table) / 8).map(|_| Ok(Sample { offset: r.u32_le()?, ms: r.u32_le()? })).collect::<Result<Vec<_>>>()?;
    Ok(Map { map_byte, sections, nodes, events, routers, tracks, samples })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-node map built by hand: a part leading to a one-branch segment.
    fn tiny() -> Vec<u8> {
        let mut d = vec![0u8; 0x24];
        d[..4].copy_from_slice(b"xDFP");
        d[4] = 4;
        d[0x0D] = 1; // tracks
        d[0x0F] = 1; // events
        d[0x12] = 2; // nodes
        d[0x20] = 0x24 / 4;
        d[0x22] = (0x24 + 20) as u8 / 4;
        // Node 0: a part, one branch 0..127 → 1.
        d.extend(0u32.to_le_bytes());
        d.extend((1u32 << 12).to_le_bytes());
        d.extend([0u8; 8]);
        d.extend([0, 127, 1, 0]);
        // Node 1: segment kind 1, bars 1, beats 4, one branch to itself.
        d.extend(1u32.to_le_bytes());
        d.extend((1u32 << 12 | 1 << 20 | 4 << 24).to_le_bytes());
        d.extend([0u8; 8]);
        d.extend([0, 127, 1, 0]);
        // Events: one offset, then the event: header, one wait action.
        let ev = d.len() + 4;
        d.extend(((ev / 4) as u16).to_le_bytes());
        d.extend([0, 0]);
        d.extend([0u8; 12]);
        d.extend((1u32 << 16).to_le_bytes());
        d.extend([0u8; 8]);
        d.extend((2u32 << 8).to_le_bytes());
        d.extend(3100u32.to_le_bytes());
        // Routers: one offset (where the tracks start).
        let tracks = d.len() + 4;
        d.extend(((tracks / 4) as u32).to_le_bytes());
        // Tracks: two offsets around one sample entry.
        let table = tracks + 8;
        d.extend(((table / 4) as u32).to_le_bytes());
        d.extend((((table + 8) / 4) as u32).to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend(1777u32.to_le_bytes());
        d
    }

    #[test]
    fn a_hand_built_map() {
        let m = parse(&tiny()).unwrap();
        assert_eq!(m.nodes.len(), 2);
        assert_eq!((m.nodes[0].kind(), m.nodes[0].branches[0].target), (0, 1));
        assert_eq!((m.nodes[1].kind(), m.nodes[1].bars(), m.nodes[1].beats()), (1, 1, 4));
        assert_eq!(m.events[0].actions[0].kind(), 2);
        assert_eq!(m.events[0].actions[0].arg(), 3100);
        assert_eq!((m.tracks.len(), m.tracks[0].clone(), m.samples.clone()), (1, 0..1, vec![Sample { offset: 0, ms: 1777 }]));
    }

    /// Every map in the extracted dump parses and ends at its last table
    /// (skipped without `SSX3_EXTRACTED`).
    #[test]
    fn extracted_maps_parse() {
        let Some(dir) = std::env::var_os("SSX3_EXTRACTED") else { return };
        let mut n = 0;
        for big in ["DATA/AUDIO/MUSIC.BIG/data/audio", "DATA/AUDIO/MUSIC2.BIG/data/audio"] {
            let Ok(files) = std::fs::read_dir(std::path::Path::new(&dir).join(big)) else { continue };
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().to_ascii_lowercase();
                if name.ends_with(".mpf") {
                    let m = parse(&std::fs::read(f.path()).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
                    assert!(!m.nodes.is_empty() && !m.tracks.is_empty(), "{name}");
                    n += 1;
                }
            }
        }
        assert_eq!(n, 45);
    }
}
