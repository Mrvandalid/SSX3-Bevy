//! EA "shape" textures (`SHPS`, PS2). Spec: `docs/formats/ssh.md`.
//!
//! Decodes every image in a file to straight RGBA8. Covers the formats found on
//! the retail disc: 4-bit and 8-bit indexed, 32-bit, and RefPack-compressed 8-bit.

use crate::bytes::Reader;
use crate::{Result, bad, refpack};

const FORMAT: &str = "SSH";

/// Block types (the first byte of each block header).
mod block {
    pub const INDEXED4: u8 = 0x01;
    pub const INDEXED8: u8 = 0x02;
    pub const RGBA32: u8 = 0x05;
    pub const PALETTE: u8 = 0x21;
    pub const LONG_NAME: u8 = 0x70;
    pub const INDEXED8_REFPACK: u8 = 0x82;
}

/// Header flag: pixels (or palette entries) are in PS2 GS memory order.
const FLAG_SWIZZLED: u16 = 0x2000;

/// One decoded image.
#[derive(Debug, Clone)]
pub struct Image {
    /// The four-character name from the directory.
    pub short_name: String,
    /// The full name from the `0x70` block, when present.
    pub long_name: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Straight (not premultiplied) RGBA, row-major, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl Image {
    /// `long_name` if present, otherwise `short_name`.
    pub fn name(&self) -> &str {
        self.long_name.as_deref().unwrap_or(&self.short_name)
    }
}

/// Decodes every image in an `SHPS` file.
pub fn decode(data: &[u8]) -> Result<Vec<Image>> {
    let mut r = Reader::new(data, FORMAT);
    if &r.array::<4>()? != b"SHPS" {
        return Err(bad(FORMAT, "missing SHPS magic"));
    }
    let _size = r.u32_le()?;
    let count = r.u32_le()? as usize;
    let _version = r.array::<4>()?;
    if count > data.len() / 8 {
        return Err(bad(FORMAT, format!("{count} images cannot fit in {} bytes", data.len())));
    }
    let mut dir = Vec::with_capacity(count);
    for _ in 0..count {
        let name = String::from_utf8_lossy(&r.array::<4>()?).trim_end_matches('\0').to_string();
        dir.push((name, r.u32_le()? as usize));
    }
    dir.into_iter()
        .map(|(name, offset)| decode_image(data, offset, name).map_err(|e| bad(FORMAT, format!("image at {offset:#x}: {e}"))))
        .collect()
}

struct Block<'a> {
    /// Offset of the block header in the file.
    pos: usize,
    kind: u8,
    width: u16,
    height: u16,
    flags: u16,
    /// Everything after the 16-byte header up to the next block (or the end of the file).
    body: &'a [u8],
}

/// The chain of blocks for one image: pixels first, then palette, name and others.
fn blocks(data: &[u8], mut pos: usize) -> Result<Vec<Block<'_>>> {
    let mut out = Vec::new();
    loop {
        let mut r = Reader::new(data, FORMAT);
        r.seek(pos)?;
        let kind = r.u8()?;
        let next = r.u24_le()? as usize;
        let width = r.u16_le()?;
        let height = r.u16_le()?;
        r.bytes(4)?; // centre x, y
        let flags = r.u16_le()?;
        r.bytes(2)?;
        let end = if next == 0 { data.len() } else { pos + next };
        let body = data.get(pos + 16..end).ok_or_else(|| bad(FORMAT, format!("block at {pos:#x} overruns the file")))?;
        out.push(Block { pos, kind, width, height, flags, body });
        if next == 0 || out.len() > 16 {
            return Ok(out);
        }
        pos += next;
    }
}

fn decode_image(data: &[u8], offset: usize, short_name: String) -> Result<Image> {
    let chain = blocks(data, offset)?;
    let pixels = &chain[0];
    let (w, h) = (usize::from(pixels.width), usize::from(pixels.height));
    let n = w * h;
    let long_name = chain.iter().find(|b| b.kind == block::LONG_NAME).map(|b| {
        // The name starts inside the header, 4 bytes after the block start.
        let start = &data[b.pos + 4..];
        let len = start.iter().position(|&c| c == 0).unwrap_or(start.len());
        String::from_utf8_lossy(&start[..len]).into_owned()
    });
    let palette = || -> Result<[[u8; 4]; 256]> {
        let p = chain
            .iter()
            .find(|b| b.kind == block::PALETTE)
            .ok_or_else(|| bad(FORMAT, "indexed image without a palette"))?;
        Ok(read_palette(p))
    };
    let rgba: Vec<u8> = match pixels.kind {
        block::INDEXED4 => {
            let src = take(pixels.body, n.div_ceil(2))?;
            let pal = palette()?;
            (0..n).flat_map(|i| pal[usize::from((src[i / 2] >> (4 * (i % 2))) & 0x0F)]).collect()
        }
        block::INDEXED8 | block::INDEXED8_REFPACK => {
            let unpacked;
            let src = if pixels.kind == block::INDEXED8_REFPACK {
                unpacked = refpack::decompress(pixels.body)?;
                take(&unpacked, n)?
            } else {
                take(pixels.body, n)?
            };
            let indices = if pixels.flags & FLAG_SWIZZLED != 0 { unswizzle8(src, w, h) } else { src.to_vec() };
            let pal = palette()?;
            indices.iter().flat_map(|&i| pal[usize::from(i)]).collect()
        }
        block::RGBA32 => {
            let src = take(pixels.body, n * 4)?;
            let mut out = src.to_vec();
            scale_alpha(&mut out);
            out
        }
        other => return Err(bad(FORMAT, format!("unsupported pixel format {other:#04x}"))),
    };
    Ok(Image { short_name, long_name, width: w as u32, height: h as u32, rgba })
}

fn take(src: &[u8], n: usize) -> Result<&[u8]> {
    src.get(..n).ok_or_else(|| bad(FORMAT, format!("pixel data is {} bytes, expected {n}", src.len())))
}

/// Reads up to 256 RGBA entries; with the swizzle flag they are stored in the
/// GS's CSM1 order, which swaps entries 8–15 and 16–23 of every 32.
fn read_palette(p: &Block) -> [[u8; 4]; 256] {
    let count = (usize::from(p.width) * usize::from(p.height.max(1))).min(256).min(p.body.len() / 4);
    let mut stored = [[0u8; 4]; 256];
    for (i, c) in p.body.chunks_exact(4).take(count).enumerate() {
        stored[i] = [c[0], c[1], c[2], c[3]];
    }
    let mut pal = [[0u8; 4]; 256];
    for (i, slot) in pal.iter_mut().enumerate() {
        let src = if p.flags & FLAG_SWIZZLED != 0 { csm1(i) } else { i };
        *slot = stored[src];
    }
    // About a fifth of the character textures have every palette alpha at 0–2.
    // They are opaque in game (suits, boots), so the alpha can't be opacity there.
    if pal.iter().all(|c| c[3] <= 2) {
        pal.iter_mut().for_each(|c| c[3] = 255);
    } else {
        scale_alpha(pal.as_flattened_mut());
    }
    pal
}

/// Index swap for the CSM1 palette layout: bits 3 and 4 trade places.
fn csm1(i: usize) -> usize {
    (i & !0x18) | ((i & 0x08) << 1) | ((i & 0x10) >> 1)
}

/// PS2 alpha runs 0..=0x80. If every alpha in `rgba` is within that range, scale to 0..=255.
fn scale_alpha(rgba: &mut [u8]) {
    if rgba.chunks_exact(4).all(|px| px[3] <= 0x80) {
        for px in rgba.chunks_exact_mut(4) {
            px[3] = (u16::from(px[3]) * 255 / 0x80) as u8;
        }
    }
}

/// Undoes the GS PSMT8 swizzle (8-bit texels uploaded as 32-bit). Texels whose
/// swizzled position falls outside the data stay 0; that only happens for
/// sizes the GS can't tile, which the disc doesn't seem to use.
fn unswizzle8(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let block = (y & !0xF) * w + (x & !0xF) * 2;
            let swap = (((y + 2) >> 2) & 1) * 4;
            let row = (((y & !3) >> 1) + (y & 1)) & 7;
            let column = row * w * 2 + ((x + swap) & 7) * 4;
            let byte = ((y >> 1) & 1) + ((x >> 2) & 2);
            if let Some(&v) = src.get(block + column + byte) {
                out[y * w + x] = v;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: u8, next: u32, w: u16, h: u16, flags: u16) -> Vec<u8> {
        let mut b = vec![kind];
        b.extend_from_slice(&next.to_le_bytes()[..3]);
        for v in [w, h, 0, 0, flags, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b
    }

    fn shps(images: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let dir_len = 16 + 8 * images.len() + 8;
        let mut offsets = Vec::new();
        let mut body = Vec::new();
        for (_, img) in images {
            offsets.push(dir_len.next_multiple_of(16) + body.len());
            body.extend_from_slice(img);
        }
        let mut out = b"SHPS".to_vec();
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(images.len() as u32).to_le_bytes());
        out.extend_from_slice(b"G357");
        for ((name, _), off) in images.iter().zip(&offsets) {
            out.extend_from_slice(*name);
            out.extend_from_slice(&(*off as u32).to_le_bytes());
        }
        out.extend_from_slice(b"Buy ERTS");
        out.resize(dir_len.next_multiple_of(16), 0);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn decodes_indexed4_with_linear_palette() {
        // 2x1, indices 1 and 2 in one byte (low nibble first).
        let mut img = header(block::INDEXED4, 32, 2, 1, 0);
        img.push(0x21);
        img.resize(32, 0);
        img.extend(header(block::PALETTE, 0, 16, 1, 0));
        for i in 0..16u8 {
            img.extend_from_slice(&[i, i, i, 0x80]);
        }
        let out = decode(&shps(&[(b"tex0", img)])).unwrap();
        assert_eq!(out[0].short_name, "tex0");
        assert_eq!(out[0].rgba, [1, 1, 1, 255, 2, 2, 2, 255]);
    }

    #[test]
    fn decodes_rgba32_and_long_name() {
        let mut img = header(block::RGBA32, 32, 1, 1, 0);
        img.extend_from_slice(&[10, 20, 30, 0x40]);
        img.resize(32, 0);
        img.extend_from_slice(&[block::LONG_NAME, 0, 0, 0]);
        img.extend_from_slice(b"long_name\0");
        img.resize(48, 0);
        let out = decode(&shps(&[(b"abcd", img)])).unwrap();
        assert_eq!(out[0].rgba, [10, 20, 30, 127]);
        assert_eq!(out[0].name(), "long_name");
    }

    #[test]
    fn csm1_swaps_middle_groups() {
        assert_eq!(csm1(8), 16);
        assert_eq!(csm1(16), 8);
        assert_eq!(csm1(7), 7);
        assert_eq!(csm1(32 + 9), 32 + 17);
        assert_eq!(csm1(255), 255);
    }

    #[test]
    fn unswizzle8_is_a_permutation() {
        let (w, h) = (32, 16);
        let src: Vec<u8> = (0..w * h).map(|i| (i % 251) as u8).collect();
        let mut out = unswizzle8(&src, w, h);
        let mut sorted = src.clone();
        out.sort();
        sorted.sort();
        assert_eq!(out, sorted);
    }

    #[test]
    fn retail_textures_decode() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        for name in ["DATA/TEXTURES/BACKS.SSH", "DATA/TEXTURES/CRWD.SSH", "DATA/FONTS/MENU.SSH", "DATA/UI/FE_1.SSH"] {
            let Some(e) = iso.find(name).unwrap() else { continue };
            let images = decode(&iso.read(&e).unwrap()).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert!(!images.is_empty(), "{name}");
            for img in images {
                assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize, "{name}/{}", img.name());
            }
        }
    }
}
