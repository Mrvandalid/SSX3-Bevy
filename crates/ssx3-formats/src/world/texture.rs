//! World textures and lightmaps (`.ssb` blocks of kind 9 and 10). Spec: `docs/formats/world.md`.
//!
//! A shape-style block with a 128-byte header (16 shape bytes, then GS register
//! data) and pixels from 0x80. Indexed formats have a palette block at the
//! next-block offset, with its colours also 0x80 into it.
//!
//! **Mipmaps:** the header word at +0x0C carries the count of levels after
//! the first in its top four bits (`0x37C400` hands it to `tex_register`
//! `0x366F08` as the TEX1's MXL); each level follows the last, half its
//! size, taking at least 256 bytes (`tex_register`'s sizes), swizzled as
//! the first is, with the same palette.

use crate::bytes::Reader;
use crate::{Result, bad, gs, ssh};

const FORMAT: &str = "world texture";
const DATA: usize = 0x80;

/// A decoded texture: straight RGBA8, row-major.
#[derive(Debug, Clone)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The mipmap levels after the first, each half the last's size.
    pub mips: Vec<Vec<u8>>,
}

/// The count of mipmap levels after the first (header +0x0C's top bits).
pub fn mip_count(block: &[u8]) -> usize {
    block.get(0x0C..0x10).map_or(0, |b| (u32::from_le_bytes([b[0], b[1], b[2], b[3]]) >> 28) as usize)
}

/// Decodes a texture for display: alpha scaled from the GS's 0–0x80 to
/// 0–255 when no pixel is above 0x80 (`ssh::scale_alpha`).
pub fn decode(block: &[u8]) -> Result<Texture> {
    decode_as(block, true)
}

/// Decodes a texture with its values as the GS reads them: alpha as
/// stored, 0x80 meaning 1.0 in the blend and the texture function
/// (`docs/code/render.md`, *Render states and the GS*).
pub fn decode_raw(block: &[u8]) -> Result<Texture> {
    decode_as(block, false)
}

fn decode_as(block: &[u8], scale: bool) -> Result<Texture> {
    let scale_alpha = |px: &mut [u8]| {
        if scale {
            ssh::scale_alpha(px);
        }
    };
    let mut r = Reader::new(block, FORMAT);
    let kind = r.u8()?;
    let next = r.u24_le()? as usize;
    let w = usize::from(r.u16_le()?);
    let h = usize::from(r.u16_le()?);
    let bits = match kind {
        0x01 => 4,
        0x02 => 8,
        0x05 => 32,
        other => return Err(bad(FORMAT, format!("unsupported format {other:#04x}"))),
    };
    let pal = match kind {
        0x01 | 0x02 => {
            let mut pal = palette(block, next, kind == 0x02)?;
            scale_alpha(pal.as_flattened_mut());
            Some(pal)
        }
        _ => None,
    };
    // One level at `at`, `w` × `h`.
    let level = |at: usize, w: usize, h: usize| -> Result<Vec<u8>> {
        let n = w * h;
        let src = block.get(at..at + (n * bits).div_ceil(8)).ok_or_else(|| bad(FORMAT, format!("{w}x{h} pixels overrun the block")))?;
        Ok(match (kind, &pal) {
            (0x01, Some(pal)) => {
                let indices = gs::unswizzle4(src, w, h).unwrap_or_else(|| (0..n).map(|i| (src[i / 2] >> (4 * (i % 2))) & 0x0F).collect());
                indices.iter().flat_map(|&i| pal[usize::from(i)]).collect()
            }
            (0x02, Some(pal)) => gs::unswizzle8(src, w, h).iter().flat_map(|&i| pal[usize::from(i)]).collect(),
            _ => {
                let mut out = src.to_vec();
                scale_alpha(&mut out);
                out
            }
        })
    };
    let rgba = level(DATA, w, h)?;
    // The levels after the first, each at least 256 bytes; one that runs
    // past the block (or into the palette) ends them.
    let size = |w: usize, h: usize| (w * h * bits / 8).max(0x100);
    let end = if pal.is_some() { next } else { block.len() };
    let mut mips = Vec::new();
    let mut at = DATA + size(w, h);
    for k in 1..=mip_count(block) {
        let (lw, lh) = ((w >> k).max(1), (h >> k).max(1));
        if at + size(lw, lh) > end {
            break;
        }
        mips.push(level(at, lw, lh)?);
        at += size(lw, lh);
    }
    Ok(Texture { width: w as u32, height: h as u32, rgba, mips })
}

/// The palette block at `at`: 0x21, then its entry count at +4, colours at +0x80.
/// 8-bit palettes are stored in CSM1 order.
fn palette(block: &[u8], at: usize, csm1: bool) -> Result<[[u8; 4]; 256]> {
    let mut r = Reader::new(block, FORMAT);
    r.seek(at)?;
    if r.u8()? != 0x21 {
        return Err(bad(FORMAT, format!("no palette at {at:#x}")));
    }
    r.seek(at + 4)?;
    let count = usize::from(r.u16_le()?).min(256);
    let colours = block.get(at + DATA..).unwrap_or_default();
    let mut stored = [[0u8; 4]; 256];
    for (i, c) in colours.chunks_exact(4).take(count).enumerate() {
        stored[i] = [c[0], c[1], c[2], c[3]];
    }
    let mut pal = [[0u8; 4]; 256];
    for (i, slot) in pal.iter_mut().enumerate() {
        *slot = stored[if csm1 { gs::csm1(i) } else { i }];
    }
    Ok(pal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_rgba32_lightmap() {
        let mut block = vec![0u8; DATA];
        block[0] = 0x05;
        block[4] = 1; // 1x1
        block[6] = 1;
        block.extend_from_slice(&[10, 20, 30, 0x80]);
        let t = decode(&block).unwrap();
        assert_eq!((t.width, t.height, t.rgba.as_slice()), (1, 1, &[10, 20, 30, 255][..]));
    }

    #[test]
    fn decodes_linear_4bit_with_palette() {
        // 16x16 is below a GS block, so it is read linearly.
        let mut block = vec![0u8; DATA];
        block[0] = 0x01;
        block[4] = 16;
        block[6] = 16;
        block.extend(std::iter::repeat_n(0x21, 128)); // texel 0 = 1, texel 1 = 2, …
        let pal_at = block.len();
        block[1..4].copy_from_slice(&(pal_at as u32).to_le_bytes()[..3]);
        block.resize(pal_at + DATA, 0);
        block[pal_at] = 0x21;
        block[pal_at + 4] = 16;
        for i in 0..16u8 {
            block.extend_from_slice(&[i, 0, 0, 0x80]);
        }
        let t = decode(&block).unwrap();
        assert_eq!(&t.rgba[..8], &[1, 0, 0, 255, 2, 0, 0, 255]);
    }

    #[test]
    fn reads_the_mipmap_levels_after_the_first() {
        // 32-bit 16x16 with one level after it (8x8, 256 bytes).
        let mut block = vec![0u8; DATA];
        block[0] = 0x05;
        block[4] = 16;
        block[6] = 16;
        block[0x0C..0x10].copy_from_slice(&0x1000_0000u32.to_le_bytes());
        block.extend(std::iter::repeat_n(1, 16 * 16 * 4));
        block.extend(std::iter::repeat_n(2, 8 * 8 * 4));
        let t = decode_raw(&block).unwrap();
        assert_eq!((t.mips.len(), t.mips[0].len(), t.mips[0][0]), (1, 8 * 8 * 4, 2));
        // A count past the data stops at the last whole level.
        block[0x0C..0x10].copy_from_slice(&0x3000_0000u32.to_le_bytes());
        assert_eq!(decode_raw(&block).unwrap().mips.len(), 1);
    }
}
