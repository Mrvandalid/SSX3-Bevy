//! The streamed world container (`.ssb`). Spec: `docs/formats/world.md`.
//!
//! The file is a run of 32 KB chunks, each a RefPack stream; a `CEND` chunk
//! closes a group. A group decompresses to a sequence of typed blocks.

use crate::bytes::Reader;
use crate::{Result, bad, refpack};

const FORMAT: &str = "SSB";

/// Block types, from SSX-Library's SSX 3 handler; checked against the retail world.
pub mod kind {
    pub const MATERIALS: u8 = 0;
    pub const PATCHES: u8 = 1;
    pub const MODELS: u8 = 2;
    pub const INSTANCES: u8 = 3;
    pub const PARTICLE_MODELS: u8 = 4;
    pub const PARTICLE_INSTANCES: u8 = 5;
    pub const LIGHTING: u8 = 6;
    pub const HALOS: u8 = 7;
    pub const SPLINES: u8 = 8;
    pub const TEXTURES: u8 = 9;
    pub const LIGHTMAPS: u8 = 10;
    pub const VIS_CURTAINS: u8 = 11;
    pub const COLLISION: u8 = 12;
    pub const SOUND_TRIGGERS: u8 = 13;
    pub const AI_PATHS: u8 = 14;
    pub const WORLD_PAINTER: u8 = 15;
    pub const SCRIPTS: u8 = 16;
    pub const CAMERA_TRIGGERS: u8 = 17;
    pub const NIS_TABLE: u8 = 18;
    pub const MISSIONS: u8 = 19;
    pub const AUDIO_BANK: u8 = 20;
    pub const RADAR: u8 = 21;
    pub const AVALANCHE: u8 = 22;

    pub fn name(kind: u8) -> &'static str {
        const NAMES: [&str; 23] = [
            "materials", "patches", "models", "instances", "particle models", "particle instances", "lighting",
            "halos", "splines", "textures", "lightmaps", "vis curtains", "collision", "sound triggers", "AI paths",
            "world painter", "scripts", "camera triggers", "NIS table", "missions", "audio bank", "radar",
            "avalanche",
        ];
        NAMES.get(usize::from(kind)).copied().unwrap_or("unknown")
    }
}

/// One typed block inside a group.
#[derive(Debug, Clone, Copy)]
pub struct Block<'a> {
    pub kind: u8,
    /// The "track" byte of the header; see `docs/formats/world.md`.
    pub track: u8,
    /// Resource id within the block kind.
    pub rid: u32,
    pub data: &'a [u8],
}

/// Decompresses the file into its groups, in file order.
pub fn groups(file: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    let mut r = Reader::new(file, FORMAT);
    while r.pos() + 8 <= file.len() {
        let at = r.pos();
        let tag = r.array::<4>()?;
        let size = r.u32_le()? as usize;
        if size < 8 {
            return Err(bad(FORMAT, format!("chunk at {at:#x} has size {size}")));
        }
        let body = r.bytes(size - 8)?;
        let data = refpack::decompress(body).map_err(|e| bad(FORMAT, format!("chunk at {at:#x}: {e}")))?;
        current.extend_from_slice(&data);
        match &tag {
            b"CBXS" => {}
            b"CEND" => out.push(std::mem::take(&mut current)),
            _ => return Err(bad(FORMAT, format!("unknown chunk tag {tag:02x?} at {at:#x}"))),
        }
    }
    if !current.is_empty() {
        return Err(bad(FORMAT, "file ends without a CEND chunk"));
    }
    Ok(out)
}

/// How many chunks the group starting at `offset` takes on disc, through
/// its `CEND`: what the world's reader paces a page's read by, one chunk at
/// a time (`stream_man_tick` `0x3A6BE8`, `docs/code/loading.md`).
pub fn group_chunks(file: &[u8], offset: usize) -> Result<u32> {
    let mut r = Reader::new(file, FORMAT);
    r.seek(offset)?;
    let mut chunks = 0;
    loop {
        let at = r.pos();
        let tag = r.array::<4>()?;
        let size = r.u32_le()? as usize;
        if size < 8 {
            return Err(bad(FORMAT, format!("chunk at {at:#x} has size {size}")));
        }
        r.seek(at + size)?;
        chunks += 1;
        match &tag {
            b"CEND" => return Ok(chunks),
            b"CBXS" => {}
            _ => return Err(bad(FORMAT, format!("unknown chunk tag {tag:02x?} at {at:#x}"))),
        }
    }
}

/// The blocks of one decompressed group.
pub fn blocks(group: &[u8]) -> Result<Vec<Block<'_>>> {
    let mut r = Reader::new(group, FORMAT);
    let mut out = Vec::new();
    while r.pos() < group.len() {
        let at = r.pos();
        let kind = r.u8()?;
        let size = r.u24_le()? as usize;
        let track = r.u8()?;
        let rid = r.u24_le()?;
        let data = r.bytes(size).map_err(|e| bad(FORMAT, format!("block {kind} at {at:#x}: {e}")))?;
        out.push(Block { kind, track, rid, data });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A RefPack stream that stores `data` as literals.
    fn stored(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x10, 0xFB, 0, 0, data.len() as u8];
        let mut chunks = data.chunks_exact(4);
        for c in &mut chunks {
            out.push(0xE0);
            out.extend_from_slice(c);
        }
        let rest = chunks.remainder();
        out.push(0xFC | rest.len() as u8);
        out.extend_from_slice(rest);
        out
    }

    fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let body = stored(data);
        let mut c = tag.to_vec();
        c.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
        c.extend_from_slice(&body);
        c
    }

    #[test]
    fn groups_and_blocks() {
        // Block: kind 8, size 2, track 3, rid 7, then 2 payload bytes; split over two chunks.
        let group = [8, 2, 0, 0, 3, 7, 0, 0, 0xAA, 0xBB];
        let file = [chunk(b"CBXS", &group[..4]), chunk(b"CEND", &group[4..])].concat();
        let gs = groups(&file).unwrap();
        assert_eq!(gs, [group.to_vec()]);
        let bs = blocks(&gs[0]).unwrap();
        assert_eq!((bs[0].kind, bs[0].track, bs[0].rid, bs[0].data), (8, 3, 7, &[0xAA, 0xBB][..]));
        // Two groups: two chunks, then one.
        let second = chunk(b"CEND", &[1, 2]);
        let both = [file.clone(), second].concat();
        assert_eq!((group_chunks(&both, 0).unwrap(), group_chunks(&both, file.len()).unwrap()), (2, 1));
        assert!(group_chunks(&file[..file.len() - 1], 0).is_err());
    }

    #[test]
    fn rejects_unterminated_and_overrun() {
        assert!(groups(&chunk(b"CBXS", &[1, 2, 3, 4])).is_err());
        assert!(blocks(&[1, 9, 0, 0, 0, 0, 0, 0, 1]).is_err());
    }
}
