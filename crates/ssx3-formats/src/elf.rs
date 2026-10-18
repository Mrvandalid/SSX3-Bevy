//! A PS2 executable (`SLES_516.97`): just enough ELF to read its memory
//! image by address (the program headers' file-backed segments).

use crate::bytes::Reader;
use crate::release::{Release, elf_crc};
use crate::{Result, bad};

const FORMAT: &str = "elf";

/// The file-backed segments of an ELF: `(address, bytes)`, and whether
/// each is executable (program header flag 1).
pub struct Image {
    segments: Vec<(u32, Vec<u8>)>,
    executable: Vec<bool>,
    /// The entry point.
    pub entry: u32,
    /// The section headers, where the file has them (`SLES_516.97` does:
    /// `.text`, `.vutext`, `.data`, `.rodata`, `.sdata`; no symbols).
    pub sections: Vec<Section>,
    /// The release of SSX 3 it is, by its CRC (`None`: another
    /// executable): what [`Image::fixed`] finds PAL 1.00 addresses through.
    pub release: Option<Release>,
}

/// A section header: its name, address, size and flags (`SHF_*`: 2
/// allocated, 4 executable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub addr: u32,
    pub size: u32,
    pub flags: u32,
    /// `SHT_NOBITS` (8): no bytes in the file (`.bss`).
    pub nobits: bool,
}

impl Section {
    pub const ALLOC: u32 = 2;
    pub const EXEC: u32 = 4;

    pub fn end(&self) -> u32 {
        self.addr + self.size
    }
}

impl Image {
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.get(..4) != Some(b"\x7fELF") {
            return Err(bad(FORMAT, "missing ELF magic"));
        }
        let mut r = Reader::new(data, FORMAT);
        r.seek(0x18)?;
        let entry = r.u32_le()?;
        let phoff = r.u32_le()? as usize;
        r.seek(0x2A)?;
        let phentsize = r.u16_le()? as usize;
        let phnum = r.u16_le()? as usize;
        let (mut segments, mut executable) = (Vec::new(), Vec::new());
        for k in 0..phnum {
            r.seek(phoff + k * phentsize)?;
            let _kind = r.u32_le()?;
            let offset = r.u32_le()? as usize;
            let addr = r.u32_le()?;
            let _paddr = r.u32_le()?;
            let filesz = r.u32_le()? as usize;
            let _memsz = r.u32_le()?;
            let flags = r.u32_le()?;
            if filesz == 0 {
                continue;
            }
            let bytes = data.get(offset..offset + filesz).ok_or_else(|| bad(FORMAT, format!("segment {k} past the end")))?;
            segments.push((addr, bytes.to_vec()));
            executable.push(flags & 1 != 0);
        }
        let sections = parse_sections(data).unwrap_or_default();
        let release = Release::from_crc(elf_crc(data));
        Ok(Image { segments, executable, entry, sections, release })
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

    /// A PAL 1.00 address (as `docs/code/` names them) in this executable:
    /// itself in PAL 1.00's or an executable the port doesn't know, else
    /// through the release's address map ([`Release::at`]).
    pub fn at(&self, pal: u32) -> Option<u32> {
        match self.release {
            Some(r) => r.at(pal),
            None => Some(pal),
        }
    }

    /// [`Image::read`] at a PAL 1.00 address ([`Image::at`]): a table or
    /// constant the port names by its address. `None` when the bytes don't
    /// all lie in one range of the map (code or data that changed). A
    /// pointer read from the image is this executable's own: follow it
    /// with [`Image::read`].
    pub fn fixed(&self, pal: u32, len: usize) -> Option<&[u8]> {
        let at = match self.release {
            Some(r) => r.at_range(pal, len)?,
            None => pal,
        };
        self.read(at, len)
    }

    /// [`Image::u32`] at a PAL 1.00 address.
    pub fn fixed_u32(&self, pal: u32) -> Option<u32> {
        self.fixed(pal, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Each segment's address and bytes.
    pub fn segments(&self) -> impl Iterator<Item = (u32, &[u8])> {
        self.segments.iter().map(|(a, b)| (*a, b.as_slice()))
    }

    /// The allocated sections holding the EE's code (executable, not the
    /// VU microcode of `.vutext`).
    pub fn code_sections(&self) -> impl Iterator<Item = &Section> {
        self.sections.iter().filter(|s| s.flags & (Section::ALLOC | Section::EXEC) == Section::ALLOC | Section::EXEC && s.name != ".vutext" && s.size > 0)
    }

    /// The allocated sections with data in the file and no code.
    pub fn data_sections(&self) -> impl Iterator<Item = &Section> {
        self.sections.iter().filter(|s| s.flags & Section::ALLOC != 0 && s.flags & Section::EXEC == 0 && !s.nobits && s.size > 0)
    }

    /// Each segment's address, bytes and whether it's executable.
    pub fn segments_flagged(&self) -> impl Iterator<Item = (u32, &[u8], bool)> {
        self.segments.iter().zip(&self.executable).map(|((a, b), &x)| (*a, b.as_slice(), x))
    }
}

/// The section headers (`e_shoff`, `e_shentsize`, `e_shnum`, `e_shstrndx`),
/// named from the string table.
fn parse_sections(data: &[u8]) -> Result<Vec<Section>> {
    let mut r = Reader::new(data, FORMAT);
    r.seek(0x20)?;
    let shoff = r.u32_le()? as usize;
    r.seek(0x2E)?;
    let shentsize = r.u16_le()? as usize;
    let shnum = r.u16_le()? as usize;
    let shstrndx = r.u16_le()? as usize;
    if shoff == 0 || shnum == 0 || shstrndx >= shnum {
        return Ok(Vec::new());
    }
    let mut raw = Vec::with_capacity(shnum);
    for k in 0..shnum {
        r.seek(shoff + k * shentsize)?;
        let name = r.u32_le()? as usize;
        let kind = r.u32_le()?;
        let flags = r.u32_le()?;
        let addr = r.u32_le()?;
        let offset = r.u32_le()? as usize;
        let size = r.u32_le()?;
        raw.push((name, kind, flags, addr, offset, size));
    }
    let strings = raw[shstrndx].4;
    Ok(raw
        .iter()
        .map(|&(name, kind, flags, addr, _, size)| {
            let start = strings + name;
            let bytes = data.get(start..).unwrap_or(&[]);
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            Section { name: String::from_utf8_lossy(&bytes[..end]).into_owned(), addr, size, flags, nobits: kind == 8 }
        })
        .collect())
}
