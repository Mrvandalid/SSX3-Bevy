//! Localised string tables (`LOCH`). Spec: `docs/formats/loc.md`.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "LOC";

#[derive(Debug, Clone, Default)]
pub struct Loc {
    /// Every string, in table order.
    pub strings: Vec<String>,
    /// `(hash, string index)` pairs from the `LOCT` table, sorted by hash as stored.
    /// The game looks strings up by their identifier's hash, the UI's
    /// `name_hash` (`crate::lui::name_hash`: `kT_OVRCMNReturn` is "Return").
    pub hashes: Vec<(u32, u32)>,
}

impl Loc {
    /// The string of an identifier's hash, by a binary search of the table.
    pub fn get(&self, hash: u32) -> Option<&str> {
        let i = self.hashes.binary_search_by_key(&hash, |&(h, _)| h).ok()?;
        self.strings.get(self.hashes[i].1 as usize).map(String::as_str)
    }
}

pub fn parse(data: &[u8]) -> Result<Loc> {
    let mut r = Reader::new(data, FORMAT);
    if &r.array::<4>()? != b"LOCH" {
        return Err(bad(FORMAT, "missing LOCH magic"));
    }
    let header_size = r.u32_le()? as usize;
    r.seek(16)?;
    let locl = r.u32_le()? as usize;

    let mut hashes = Vec::new();
    if data.get(header_size..header_size + 4) == Some(b"LOCT") {
        r.seek(header_size + 4)?;
        let table_header = r.u32_le()? as usize;
        r.seek(header_size + table_header)?;
        while r.pos() + 8 <= locl {
            hashes.push((r.u32_le()?, r.u32_le()?));
        }
    }

    r.seek(locl)?;
    if &r.array::<4>()? != b"LOCL" {
        return Err(bad(FORMAT, format!("no LOCL section at {locl:#x}")));
    }
    let _size = r.u32_le()?;
    let _unknown = r.u32_le()?;
    let count = r.u32_le()? as usize;
    if count > data.len() / 4 {
        return Err(bad(FORMAT, format!("{count} strings cannot fit in {} bytes", data.len())));
    }
    let offsets: Vec<usize> = (0..count).map(|_| r.u32_le().map(|o| o as usize)).collect::<Result<_>>()?;
    let strings = offsets.into_iter().map(|off| utf16z(data, locl + off)).collect::<Result<_>>()?;
    Ok(Loc { strings, hashes })
}

/// A NUL-terminated UTF-16LE string starting at `pos`.
fn utf16z(data: &[u8], pos: usize) -> Result<String> {
    let tail = data.get(pos..).ok_or_else(|| bad(FORMAT, format!("string offset {pos:#x} past end")))?;
    let units: Vec<u16> = tail.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16(&units).map_err(|_| bad(FORMAT, format!("string at {pos:#x} is not valid UTF-16")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(strings: &[&str], hashes: &[(u32, u32)]) -> Vec<u8> {
        let loct_len = 16 + 8 * hashes.len();
        let locl = 20 + loct_len;
        let mut out = b"LOCH".to_vec();
        for v in [20u32, 0, 1, locl as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(b"LOCT");
        for v in [16u32, 0, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for (h, i) in hashes {
            out.extend_from_slice(&h.to_le_bytes());
            out.extend_from_slice(&i.to_le_bytes());
        }
        let mut text = Vec::new();
        let mut offsets = Vec::new();
        let table_end = 16 + 4 * strings.len();
        for s in strings {
            offsets.push((table_end + text.len()) as u32);
            text.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
            text.extend_from_slice(&[0, 0, 0, 0]);
        }
        out.extend_from_slice(b"LOCL");
        for v in [(table_end + text.len()) as u32, 0, strings.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        offsets.iter().for_each(|o| out.extend_from_slice(&o.to_le_bytes()));
        out.extend_from_slice(&text);
        out
    }

    #[test]
    fn parses_synthetic_table() {
        let loc = parse(&build(&["Hello", "", "Größe ✓"], &[(7, 2), (9, 0)])).unwrap();
        assert_eq!(loc.strings, ["Hello", "", "Größe ✓"]);
        assert_eq!(loc.hashes, [(7, 2), (9, 0)]);
    }

    #[test]
    fn retail_tables_parse() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let locs: Vec<_> = iso.walk().unwrap().into_iter().filter(|e| e.path.ends_with(".LOC")).collect();
        assert_eq!(locs.len(), 20);
        for e in locs {
            let loc = parse(&iso.read(&e).unwrap()).unwrap_or_else(|err| panic!("{}: {err}", e.path));
            assert!(!loc.strings.is_empty(), "{}", e.path);
            assert!(loc.hashes.iter().all(|&(_, i)| (i as usize) < loc.strings.len()), "{}", e.path);
        }
    }
}
