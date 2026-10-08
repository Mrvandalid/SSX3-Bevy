//! The stream index, `bam.sdb`: the world's 49 locations, its kd-tree and
//! its pages. Only the locations' names are read here; the layout is in
//! `docs/formats/sdb.md`.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "stream index";

/// The index's version (`world_sdb_find_locations` checks it).
const VERSION: u16 = 0x3800;

/// Each location's name (`+0x00`, 16 bytes, of the 0x58-byte records from
/// `+0x50`), by location index: the track numbers of `bam.ssb`'s blocks.
pub fn location_names(data: &[u8]) -> Result<Vec<String>> {
    let mut r = Reader::new(data, FORMAT);
    if r.u16_le()? != VERSION {
        return Err(bad(FORMAT, "not version 0x3800"));
    }
    r.seek(0x08)?;
    let count = r.u32_le()? as usize;
    if count > 0x100 {
        return Err(bad(FORMAT, format!("{count} locations")));
    }
    (0..count)
        .map(|i| {
            r.seek(0x50 + 0x58 * i)?;
            let raw = r.bytes(16)?;
            let len = raw.iter().position(|&c| c == 0).unwrap_or(16);
            Ok(String::from_utf8_lossy(&raw[..len]).into_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_by_location() {
        let mut d = vec![0u8; 0x50 + 0x58 * 2];
        d[0..2].copy_from_slice(&VERSION.to_le_bytes());
        d[8..12].copy_from_slice(&2u32.to_le_bytes());
        d[0x50..0x56].copy_from_slice(b"TRANSP");
        d[0xA8..0xAC].copy_from_slice(b"ASKY");
        assert_eq!(location_names(&d).unwrap(), ["TRANSP", "ASKY"]);
        d[1] = 0;
        assert!(location_names(&d).is_err());
    }
}
