//! World textures and lightmaps (`.ssb` blocks of kind 9 and 10). Spec: `docs/formats/world.md`.
//!
//! A shape-style block with a 128-byte header (16 shape bytes, then GS register
//! data) and pixels from 0x80. Indexed formats have a palette block at the
//! next-block offset, with its colours also 0x80 into it.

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
    let n = w * h;
    let pixels = |len: usize| block.get(DATA..DATA + len).ok_or_else(|| bad(FORMAT, format!("{w}x{h} pixels overrun the block")));
    let rgba = match kind {
        0x01 => {
            let src = pixels(n.div_ceil(2))?;
            let indices = gs::unswizzle4(src, w, h)
                .unwrap_or_else(|| (0..n).map(|i| (src[i / 2] >> (4 * (i % 2))) & 0x0F).collect());
            let mut pal = palette(block, next, false)?;
            scale_alpha(pal.as_flattened_mut());
            indices.iter().flat_map(|&i| pal[usize::from(i)]).collect()
        }
        0x02 => {
            let indices = gs::unswizzle8(pixels(n)?, w, h);
            let mut pal = palette(block, next, true)?;
            scale_alpha(pal.as_flattened_mut());
            indices.iter().flat_map(|&i| pal[usize::from(i)]).collect()
        }
        0x05 => {
            let mut out = pixels(n * 4)?.to_vec();
            scale_alpha(&mut out);
            out
        }
        other => return Err(bad(FORMAT, format!("unsupported format {other:#04x}"))),
    };
    Ok(Texture { width: w as u32, height: h as u32, rgba })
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
}
