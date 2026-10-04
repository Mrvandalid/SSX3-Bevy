//! EA BIG archives (`BIGF` / `BIG4`). Spec: `docs/formats/big.md`.
//!
//! Archives reach 465 MB on the disc, so the index is parsed from the header
//! alone and members are read one at a time by offset.

use crate::bytes::Reader;
use crate::{Result, bad, refpack};

const FORMAT: &str = "BIG";

/// One member of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The name as stored, with `\` turned into `/`.
    pub name: String,
    pub offset: u32,
    pub size: u32,
}

/// The archive header and member list.
#[derive(Debug, Clone)]
pub struct Index {
    pub archive_size: u32,
    /// Bytes from the start of the archive to the end of the member list.
    pub header_size: u32,
    pub members: Vec<Member>,
}

/// The number of leading bytes [`parse_index`] needs, read from the first 16 bytes.
pub fn header_len(first16: &[u8]) -> Result<usize> {
    let mut r = Reader::new(first16, FORMAT);
    check_magic(&r.array()?)?;
    r.seek(12)?;
    Ok(r.u32_be()? as usize)
}

fn check_magic(magic: &[u8; 4]) -> Result<()> {
    match magic {
        b"BIGF" | b"BIG4" => Ok(()),
        _ => Err(bad(FORMAT, format!("bad magic {magic:02x?}"))),
    }
}

/// Parses the index from the archive's first [`header_len`] bytes (or more).
pub fn parse_index(header: &[u8]) -> Result<Index> {
    let mut r = Reader::new(header, FORMAT);
    check_magic(&r.array()?)?;
    let size_bytes: [u8; 4] = r.array()?;
    let count = r.u32_be()?;
    let header_size = r.u32_be()?;
    // Each member needs at least 9 bytes; reject absurd counts before allocating.
    if count as usize > header.len() / 9 {
        return Err(bad(FORMAT, format!("{count} members cannot fit in a {}-byte header", header.len())));
    }
    let mut members = Vec::with_capacity(count as usize);
    let mut end = u64::from(header_size);
    for _ in 0..count {
        let offset = r.u32_be()?;
        let size = r.u32_be()?;
        let name = r.cstr()?.replace('\\', "/");
        end = end.max(u64::from(offset) + u64::from(size));
        members.push(Member { name, offset, size });
    }
    // The archive size is little-endian in every archive on the disc but one:
    // the empty `MISSIONS/PLAYBACK.BIG` stores it big-endian. Take the smaller
    // reading that still covers the header and every member.
    let archive_size = [u32::from_le_bytes(size_bytes), u32::from_be_bytes(size_bytes)]
        .into_iter()
        .filter(|&s| u64::from(s) >= end)
        .min()
        .ok_or_else(|| bad(FORMAT, format!("members end at {end:#x}, past the archive size")))?;
    Ok(Index { archive_size, header_size, members })
}

/// A member's contents, decompressed if they are RefPack-compressed.
pub fn unpack(raw: Vec<u8>) -> Result<Vec<u8>> {
    if refpack::is_refpack(&raw) { refpack::decompress(&raw) } else { Ok(raw) }
}

/// Builds an archive in memory. Used by tests; the game never writes archives.
#[cfg(test)]
pub(crate) fn build(members: &[(&str, &[u8])]) -> Vec<u8> {
    let names_len: usize = members.iter().map(|(n, _)| 8 + n.len() + 1).sum();
    let header_size = 16 + names_len;
    let align = |x: usize| x.div_ceil(128) * 128;
    let mut offset = align(header_size);
    let mut index = Vec::new();
    let mut body = Vec::new();
    for (name, data) in members {
        index.extend_from_slice(&(offset as u32).to_be_bytes());
        index.extend_from_slice(&(data.len() as u32).to_be_bytes());
        index.extend_from_slice(name.as_bytes());
        index.push(0);
        body.resize(offset - align(header_size), 0);
        body.extend_from_slice(data);
        offset = align(align(header_size) + body.len());
    }
    let total = align(header_size) + body.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"BIGF");
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(members.len() as u32).to_be_bytes());
    out.extend_from_slice(&(header_size as u32).to_be_bytes());
    out.extend_from_slice(&index);
    out.resize(align(header_size), 0);
    out.extend_from_slice(&body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iso::Iso;

    #[test]
    fn round_trip_synthetic() {
        let packed = [0x10, 0xFB, 0, 0, 5, 0xE0, b'a', b'b', b'c', b'd', 0xFD, b'e'];
        let big = build(&[("data\\a.txt", b"hello"), ("b.bin", &packed)]);
        assert_eq!(header_len(&big[..16]).unwrap(), 16 + (8 + 11) + (8 + 6));
        let index = parse_index(&big).unwrap();
        assert_eq!(index.archive_size as usize, big.len());
        let names: Vec<_> = index.members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["data/a.txt", "b.bin"]);
        let get = |m: &Member| big[m.offset as usize..(m.offset + m.size) as usize].to_vec();
        assert_eq!(unpack(get(&index.members[0])).unwrap(), b"hello");
        assert_eq!(unpack(get(&index.members[1])).unwrap(), b"abcde");
    }

    #[test]
    fn rejects_overrun_and_bad_magic() {
        let mut big = build(&[("a", b"xyz")]);
        // First member's size, past both readings of the archive size.
        big[20..24].copy_from_slice(&0xFFFF_0000u32.to_be_bytes());
        assert!(parse_index(&big).is_err());
        assert!(header_len(b"BIGX\0\0\0\0\0\0\0\0\0\0\0\0").is_err());
    }

    /// Every BIG on the retail disc parses, and every compressed member decompresses.
    #[test]
    fn retail_archives_parse() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let bigs: Vec<_> = iso.walk().unwrap().into_iter().filter(|e| e.path.ends_with(".BIG")).collect();
        assert!(bigs.len() >= 30);
        for e in bigs {
            let first = iso.read_range(&e, 0, 16).unwrap();
            let header = iso.read_range(&e, 0, header_len(&first).unwrap()).unwrap();
            let index = parse_index(&header).unwrap_or_else(|err| panic!("{}: {err}", e.path));
            assert_eq!(index.archive_size, e.size, "{}", e.path);
            // Audio and movie archives are large and stored raw; check the rest.
            if e.path.starts_with("DATA/AUDIO") {
                continue;
            }
            for m in &index.members {
                let raw = iso.read_range(&e, m.offset.into(), m.size as usize).unwrap();
                unpack(raw).unwrap_or_else(|err| panic!("{}/{}: {err}", e.path, m.name));
            }
        }
    }
}
