//! The world's halos (`.ssb` blocks of kind 7, 0x50 bytes each, 1,679 on
//! the disc): the points the light glows sit on (`docs/code/effects.md`,
//! *The sun, glows and lens flares*). At load (`0x3AA728`, the loader's
//! `+0xA4`) each becomes an octree object of type 8 (`+0x08` = 8), its two
//! visibilities (`+0x40`, `+0x44`, one per view) are zeroed and its box
//! (`+0x28`–`+0x3C`) rebuilt as the position ± the glow's size by kind
//! (`0x2E2510`: 180, 100, 350 cm); the world's draw hands the type-8 objects
//! of the cells in view to `LensFX`.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "halo";

/// The record's size.
pub const SIZE: usize = 0x50;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Halo {
    /// `+0x0C`: its kind in bits 4–6 (`& 0x70`: 0x10, 0x20 or 0x40; the
    /// disc has 861 of 0x10 and 818 of 0x20).
    pub flags: u32,
    /// `+0x10`: its colour (RGB, 0–1; the glow takes it normalised).
    pub colour: [f32; 3],
    /// `+0x1C`: where it is (cm).
    pub position: [f32; 3],
}

pub fn parse(data: &[u8]) -> Result<Halo> {
    if data.len() < SIZE {
        return Err(bad(FORMAT, format!("{} bytes", data.len())));
    }
    let mut r = Reader::new(data, FORMAT);
    r.seek(0x0C)?;
    let flags = r.u32_le()?;
    let mut v = [0.0; 6];
    for x in &mut v {
        *x = r.f32_le()?;
    }
    Ok(Halo { flags, colour: [v[0], v[1], v[2]], position: [v[3], v[4], v[5]] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_halo_reads_its_kind_colour_and_place() {
        // Location 8's first (its words from +0x0C).
        let mut d = vec![0u8; SIZE];
        d[0x0C..0x10].copy_from_slice(&0x20u32.to_le_bytes());
        for (k, v) in [0.16f32, 0.42527997, 0.8, -128566.0, 12143.372, -228314.55].iter().enumerate() {
            d[0x10 + 4 * k..0x14 + 4 * k].copy_from_slice(&v.to_le_bytes());
        }
        let h = parse(&d).unwrap();
        assert_eq!(h.flags & 0x70, 0x20);
        assert_eq!(h.colour, [0.16, 0.42527997, 0.8]);
        assert_eq!(h.position, [-128566.0, 12143.372, -228314.55]);
        assert!(parse(&d[..0x40]).is_err());
    }
}

