//! The NIS table (`.ssb` blocks of kind 18, one per location, 72 bytes;
//! `docs/formats/world.md` §2): the places the cinematics are set by. The
//! script engine keeps each by its section (`scriptengine_nis_block_attach`,
//! `0x278738`) and reads a mark by its index (`nis_mark_frame`, `0x27B830`;
//! `docs/code/nis.md`): 18 words, each a world instance as its location in
//! the low byte and its id above (the location's instance table, `+0x1C`,
//! by id), or −1 for none.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "NIS table";

/// The marks: `(location, instance id)` each, or none.
pub type Marks = Vec<Option<(u8, u32)>>;

pub fn parse(data: &[u8]) -> Result<Marks> {
    if !data.len().is_multiple_of(4) {
        return Err(bad(FORMAT, format!("{} bytes", data.len())));
    }
    let mut r = Reader::new(data, FORMAT);
    (0..data.len() / 4)
        .map(|_| {
            let w = r.u32_le()?;
            Ok((w != u32::MAX).then_some(((w & 0xFF) as u8, w >> 8)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_a_location_and_an_instance() {
        let mut d = Vec::new();
        d.extend_from_slice(&u32::MAX.to_le_bytes());
        d.extend_from_slice(&(8u32 | (0x123u32 << 8)).to_le_bytes());
        assert_eq!(parse(&d).unwrap(), vec![None, Some((8, 0x123))]);
    }
}
