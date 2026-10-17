//! A race's state sent whole to a player taking its rider back
//! (`docs/online.md`, *Taking a rider back*): the snapshot of a confirmed
//! tick in its wire form (the simulation's structs as serde writes them
//! with `bincode`, `ssx3_formats::wire`; the game writes and reads it),
//! deflated behind a header that says what it is, then cut into parts for
//! the reliable channel ([`crate::msg::Message::StateChunk`]) and put
//! together again ([`Incoming`]).
//!
//! The header: the form's version ([`VERSION`]), the round, the tick, the
//! game's data hash (the course and the static world each machine loads
//! itself, [`crate::data_hash`]: they must be the same), the race's
//! checksum at that tick (`ssx3_race::checksum`: the state read back must
//! have it), and the length of the state written.

use crate::wire::{Reader, WireError, Writer};

/// The wire form's version: a change to any struct the snapshot holds
/// changes the bytes, so a build reads only its own (the protocol's
/// version, [`crate::msg::PROTOCOL`], and the data hash keep builds apart
/// anyway).
pub const VERSION: u16 = 1;

/// The bytes of a part ([`crate::msg::Message::StateChunk`]).
pub const CHUNK: usize = 16 * 1024;

/// The largest state read back (inflated).
const MOST: usize = 64 << 20;

/// What the state is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub version: u16,
    pub round: u32,
    pub tick: u32,
    pub data_hash: u64,
    pub checksum: u128,
    pub raw_len: u32,
}

/// The state written (`raw`) behind its header, deflated.
pub fn pack(h: &Header, raw: &[u8]) -> Vec<u8> {
    let mut w = Writer::default();
    w.u16(h.version);
    w.u32(h.round);
    w.u32(h.tick);
    w.u64(h.data_hash);
    w.u64(h.checksum as u64);
    w.u64((h.checksum >> 64) as u64);
    w.u32(raw.len() as u32);
    let mut out = w.0;
    out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(raw, 6));
    out
}

/// The header alone.
pub fn header(bytes: &[u8]) -> Result<Header, WireError> {
    let mut r = Reader::new(bytes);
    let version = r.u16()?;
    if version != VERSION {
        return Err(WireError::Bad("the state's version"));
    }
    let (round, tick, data_hash) = (r.u32()?, r.u32()?, r.u64()?);
    let checksum = u128::from(r.u64()?) | u128::from(r.u64()?) << 64;
    Ok(Header { version, round, tick, data_hash, checksum, raw_len: r.u32()? })
}

/// The header and the state written, inflated.
pub fn unpack(bytes: &[u8]) -> Result<(Header, Vec<u8>), WireError> {
    let h = header(bytes)?;
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(bytes.get(HEADER..).ok_or(WireError::Short)?, MOST).map_err(|_| WireError::Bad("the state doesn't inflate"))?;
    if raw.len() != h.raw_len as usize {
        return Err(WireError::Bad("the state's length"));
    }
    Ok((h, raw))
}

/// A state (the game's snapshot) written: `world`'s instance bins and
/// boxes the base its collision changes are written against
/// (`ssx3_rider::collide::wire_base`).
pub fn write<T: serde::Serialize>(value: &T, world: &ssx3_rider::collide::CollisionWorld) -> Result<Vec<u8>, String> {
    let mut raw = Vec::new();
    ssx3_rider::collide::wire_base(world, || ssx3_race::wire::write_scope(|| bincode::serialize_into(&mut raw, value))).map_err(|e| e.to_string())?;
    Ok(raw)
}

/// A state read back into this machine's race: `world` its collision
/// world, `link` what it shares with the course ([`ssx3_race::wire::Link`]).
pub fn read<T: serde::de::DeserializeOwned>(raw: &[u8], world: &ssx3_rider::collide::CollisionWorld, link: &ssx3_race::wire::Link) -> Result<T, String> {
    ssx3_rider::collide::wire_base(world, || link.scope(|| bincode::deserialize(raw))).map_err(|e| e.to_string())
}

/// The header's bytes.
const HEADER: usize = 2 + 4 + 4 + 8 + 16 + 4;

/// The parts of `bytes` to send: each one's offset and bytes.
pub fn parts(bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    bytes.chunks(CHUNK).enumerate().map(|(i, c)| ((i * CHUNK) as u32, c))
}

/// A state coming in part by part: the round's, of tick `tick`, `total`
/// bytes.
#[derive(Debug, Clone)]
pub struct Incoming {
    pub round: u32,
    pub tick: u32,
    pub total: u32,
    bytes: Vec<u8>,
    have: Vec<bool>,
    got: usize,
}

impl Incoming {
    pub fn new(round: u32, tick: u32, total: u32) -> Result<Incoming, WireError> {
        if total as usize > MOST {
            return Err(WireError::Bad("the state's size"));
        }
        let n = (total as usize).div_ceil(CHUNK);
        Ok(Incoming { round, tick, total, bytes: vec![0; total as usize], have: vec![false; n], got: 0 })
    }

    /// A part in (one already here is taken again, unchanged).
    pub fn add(&mut self, offset: u32, data: &[u8]) -> Result<(), WireError> {
        let at = offset as usize;
        let k = at / CHUNK;
        let end = (at + CHUNK).min(self.total as usize);
        if !at.is_multiple_of(CHUNK) || k >= self.have.len() || at + data.len() != end {
            return Err(WireError::Bad("a part of the state"));
        }
        self.bytes[at..end].copy_from_slice(data);
        if !std::mem::replace(&mut self.have[k], true) {
            self.got += data.len();
        }
        Ok(())
    }

    /// The bytes in so far.
    pub fn got(&self) -> usize {
        self.got
    }

    /// Every part in: the bytes.
    pub fn done(&self) -> Option<&[u8]> {
        self.have.iter().all(|&h| h).then_some(self.bytes.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_goes_over_in_parts_and_comes_back_the_same() {
        let raw: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8 ^ (i >> 9) as u8).collect();
        let h = Header { version: VERSION, round: 4, tick: 9_000, data_hash: 0xDEAD_BEEF, checksum: u128::MAX - 7, raw_len: raw.len() as u32 };
        let bytes = pack(&h, &raw);
        assert_eq!(header(&bytes), Ok(h));
        let mut parts: Vec<(u32, &[u8])> = parts(&bytes).collect();
        // Out of order, one twice.
        parts.reverse();
        parts.push(parts[0]);
        let mut inc = Incoming::new(4, 9_000, bytes.len() as u32).unwrap();
        for (i, (offset, data)) in parts.iter().enumerate() {
            assert!(inc.done().is_none() || i == parts.len() - 1);
            inc.add(*offset, data).unwrap();
        }
        assert_eq!(inc.got(), bytes.len());
        let (h2, back) = unpack(inc.done().unwrap()).unwrap();
        assert_eq!((h2, back), (h, raw));
    }

    #[test]
    fn another_version_or_a_bad_part_is_refused() {
        let h = Header { version: VERSION + 1, round: 1, tick: 2, data_hash: 3, checksum: 4, raw_len: 1 };
        assert!(unpack(&pack(&h, &[9])).is_err());
        let mut inc = Incoming::new(1, 2, (CHUNK + 10) as u32).unwrap();
        assert!(inc.add(5, &[0; 10]).is_err());
        assert!(inc.add(CHUNK as u32, &[0; 11]).is_err());
        assert!(inc.add(CHUNK as u32, &[0; 10]).is_ok());
        assert!(inc.done().is_none());
    }
}
