//! A PS2 executable (`SLES_516.97`): just enough ELF to read its memory
//! image by address (the program headers' file-backed segments).

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "elf";

/// The file-backed segments of an ELF: `(address, bytes)`.
pub struct Image {
    segments: Vec<(u32, Vec<u8>)>,
}

impl Image {
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.get(..4) != Some(b"\x7fELF") {
            return Err(bad(FORMAT, "missing ELF magic"));
        }
        let mut r = Reader::new(data, FORMAT);
        r.seek(0x1C)?;
        let phoff = r.u32_le()? as usize;
        r.seek(0x2A)?;
        let phentsize = r.u16_le()? as usize;
        let phnum = r.u16_le()? as usize;
        let mut segments = Vec::new();
        for k in 0..phnum {
            r.seek(phoff + k * phentsize)?;
            let _kind = r.u32_le()?;
            let offset = r.u32_le()? as usize;
            let addr = r.u32_le()?;
            let _paddr = r.u32_le()?;
            let filesz = r.u32_le()? as usize;
            if filesz == 0 {
                continue;
            }
            let bytes = data.get(offset..offset + filesz).ok_or_else(|| bad(FORMAT, format!("segment {k} past the end")))?;
            segments.push((addr, bytes.to_vec()));
        }
        Ok(Image { segments })
    }

    /// The bytes at `addr`, if a segment holds all `len` of them.
    pub fn read(&self, addr: u32, len: usize) -> Option<&[u8]> {
        self.segments.iter().find_map(|(at, bytes)| {
            let start = addr.checked_sub(*at)? as usize;
            bytes.get(start..start.checked_add(len)?)
        })
    }

    pub fn u32(&self, addr: u32) -> Option<u32> {
        self.read(addr, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Each segment's address and bytes.
    pub fn segments(&self) -> impl Iterator<Item = (u32, &[u8])> {
        self.segments.iter().map(|(a, b)| (*a, b.as_slice()))
    }
}
