//! Bitmap fonts (`FNTS`). Spec: `docs/formats/sfn.md`.
//!
//! A glyph table plus one embedded 4-bit shape block holding the glyph atlas.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "SFN";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    pub code: u16,
    /// Rectangle in the atlas, in pixels.
    pub x: u16,
    pub y: u16,
    pub width: u8,
    pub height: u8,
    /// Pen advance after drawing the glyph.
    pub advance: u8,
    /// Offsets from the pen position to the rectangle's top-left corner.
    pub left: i8,
    pub top: i8,
}

#[derive(Debug, Clone)]
pub struct Font {
    /// The byte at 0x13; most likely the line height (not yet checked against glyph sizes).
    pub line_height: u8,
    /// The bytes at 0x10 and 0x11: an offset (x, y) the game adds, times the
    /// scale, to where a string is drawn (the font's `+0x18`, set by the
    /// loader `0x3912D8`, read by `0x391800`). 0 in the retail fonts.
    pub origin: [i8; 2],
    pub glyphs: Vec<Glyph>,
    /// `(left, right, adjustment)` kerning pairs, when the font has them.
    pub kerning: Vec<(u16, u16, i8)>,
    pub atlas_width: u32,
    pub atlas_height: u32,
    /// The atlas as coverage, one byte per pixel (0 = empty, 255 = full).
    pub coverage: Vec<u8>,
}

pub fn parse(data: &[u8]) -> Result<Font> {
    let mut r = Reader::new(data, FORMAT);
    if &r.array::<4>()? != b"FNTS" {
        return Err(bad(FORMAT, "missing FNTS magic"));
    }
    r.seek(0x0A)?;
    let count = r.u16_le()? as usize;
    r.seek(0x10)?;
    let origin = [r.u8()? as i8, r.u8()? as i8];
    r.u8()?;
    let line_height = r.u8()?;
    let glyph_table = r.u32_le()? as usize;
    let kerning_table = r.u32_le()? as usize;
    let atlas = r.u32_le()? as usize;

    r.seek(glyph_table)?;
    let mut glyphs = Vec::with_capacity(count.min(data.len() / 12));
    for _ in 0..count {
        let code = r.u16_le()?;
        let width = r.u8()?;
        let height = r.u8()?;
        let x = r.u16_le()?;
        let y = r.u16_le()?;
        let advance = r.u8()?;
        let left = r.u8()? as i8;
        let top = r.u8()? as i8;
        r.u8()?;
        glyphs.push(Glyph { code, x, y, width, height, advance, left, top });
    }

    let mut kerning = Vec::new();
    if kerning_table != 0 {
        r.seek(kerning_table)?;
        let pairs = r.u32_le()? as usize;
        for _ in 0..pairs.min(data.len() / 4) {
            let left = u16::from(r.u8()?);
            r.u8()?;
            let adjust = r.u8()? as i8;
            let right = u16::from(r.u8()?);
            kerning.push((left, right, adjust));
        }
    }

    // The atlas is a shape block: 4-bit, 16-byte header, optional grey palette after it.
    r.seek(atlas)?;
    if r.u8()? != 0x01 {
        return Err(bad(FORMAT, format!("atlas at {atlas:#x} is not a 4-bit block")));
    }
    r.u24_le()?;
    let w = r.u16_le()? as usize;
    let h = r.u16_le()? as usize;
    r.seek(atlas + 16)?;
    let packed = r.bytes((w * h).div_ceil(2))?;
    let coverage = (0..w * h).map(|i| ((packed[i / 2] >> (4 * (i % 2))) & 0x0F) * 17).collect();
    Ok(Font { line_height, origin, glyphs, kerning, atlas_width: w as u32, atlas_height: h as u32, coverage })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_font() {
        let mut d = b"FNTS".to_vec();
        d.resize(0x10, 0);
        d.extend_from_slice(&[0xFE, 3, 0]); // origin (-2, 3)
        d.push(12); // line height
        d.extend_from_slice(&0x20u32.to_le_bytes()); // glyph table
        d.extend_from_slice(&0u32.to_le_bytes()); // no kerning
        d.extend_from_slice(&0x30u32.to_le_bytes()); // atlas
        d[0x0A] = 1;
        d.resize(0x20, 0);
        d.extend_from_slice(&[b'A', 0, 2, 1, 0, 0, 0, 0, 3, 0xFF, 1, 0]);
        d.resize(0x30, 0);
        d.extend_from_slice(&[0x01, 0, 0, 0, 2, 0, 1, 0]);
        d.resize(0x40, 0);
        d.push(0xF0); // pixel 0 = 0, pixel 1 = 15
        let f = parse(&d).unwrap();
        assert_eq!(f.line_height, 12);
        assert_eq!(f.origin, [-2, 3]);
        assert_eq!(f.glyphs, [Glyph { code: 65, x: 0, y: 0, width: 2, height: 1, advance: 3, left: -1, top: 1 }]);
        assert_eq!(f.coverage, [0, 255]);
    }

    #[test]
    fn retail_fonts_parse() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        for name in ["FONT", "DEBUGFNT", "HUDFONT", "FEFONT"] {
            let e = iso.find(&format!("DATA/FONTS/{name}.SFN")).unwrap().unwrap();
            let f = parse(&iso.read(&e).unwrap()).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert!(f.glyphs.iter().any(|g| g.code == u16::from(b'A')), "{name}");
            for g in &f.glyphs {
                assert!(u32::from(g.x) + u32::from(g.width) <= f.atlas_width, "{name} {g:?}");
                assert!(u32::from(g.y) + u32::from(g.height) <= f.atlas_height, "{name} {g:?}");
            }
        }
    }
}
