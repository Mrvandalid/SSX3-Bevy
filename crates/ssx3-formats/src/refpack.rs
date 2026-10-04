//! RefPack (EA's LZ77 variant, also called QFS). Spec: `docs/formats/refpack.md`.

use crate::{Result, bad};

const FORMAT: &str = "RefPack";

/// True if `data` starts with a RefPack header (`10 FB`, `11 FB`, `90 FB` or `91 FB`).
pub fn is_refpack(data: &[u8]) -> bool {
    data.len() >= 5 && data[1] == 0xFB && data[0] & 0x7E == 0x10
}

/// Decompresses a whole RefPack stream, header included.
pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    if !is_refpack(data) {
        return Err(bad(FORMAT, "missing 10 FB header"));
    }
    let flags = data[0];
    let width = if flags & 0x80 != 0 { 4 } else { 3 };
    let read_size = |at: usize| -> Result<usize> {
        let b = data.get(at..at + width).ok_or_else(|| bad(FORMAT, "truncated header"))?;
        Ok(b.iter().fold(0usize, |acc, &x| acc << 8 | usize::from(x)))
    };
    // With flag bit 0 the header carries two sizes. Which one comes first is
    // not settled in the community notes, so accept the output if it matches either.
    let (sizes, mut pos) = if flags & 0x01 != 0 {
        ([read_size(2)?, read_size(2 + width)?], 2 + 2 * width)
    } else {
        let s = read_size(2)?;
        ([s, s], 2 + width)
    };
    let capacity = sizes[0].max(sizes[1]);
    let mut out: Vec<u8> = Vec::with_capacity(capacity);

    let byte = |pos: usize| data.get(pos).copied().ok_or_else(|| bad(FORMAT, format!("truncated at {pos:#x}")));
    loop {
        let b0 = byte(pos)?;
        let (literals, copy_len, copy_off, cmd_len) = match b0 {
            0x00..=0x7F => {
                let b1 = byte(pos + 1)?;
                let lit = usize::from(b0 & 0x03);
                let len = usize::from((b0 & 0x1C) >> 2) + 3;
                let off = (usize::from(b0 & 0x60) << 3 | usize::from(b1)) + 1;
                (lit, len, off, 2)
            }
            0x80..=0xBF => {
                let (b1, b2) = (byte(pos + 1)?, byte(pos + 2)?);
                let lit = usize::from(b1 >> 6);
                let len = usize::from(b0 & 0x3F) + 4;
                let off = (usize::from(b1 & 0x3F) << 8 | usize::from(b2)) + 1;
                (lit, len, off, 3)
            }
            0xC0..=0xDF => {
                let (b1, b2, b3) = (byte(pos + 1)?, byte(pos + 2)?, byte(pos + 3)?);
                let lit = usize::from(b0 & 0x03);
                let len = (usize::from(b0 & 0x0C) << 6 | usize::from(b3)) + 5;
                let off = (usize::from(b0 & 0x10) << 12 | usize::from(b1) << 8 | usize::from(b2)) + 1;
                (lit, len, off, 4)
            }
            0xE0..=0xFB => (usize::from(b0 & 0x1F) * 4 + 4, 0, 0, 1),
            0xFC..=0xFF => {
                let lit = usize::from(b0 & 0x03);
                let src = data.get(pos + 1..pos + 1 + lit).ok_or_else(|| bad(FORMAT, "truncated final literals"))?;
                out.extend_from_slice(src);
                break;
            }
        };
        pos += cmd_len;
        let src = data
            .get(pos..pos + literals)
            .ok_or_else(|| bad(FORMAT, format!("literal run overruns input at {pos:#x}")))?;
        out.extend_from_slice(src);
        pos += literals;
        if copy_len > 0 {
            if copy_off > out.len() {
                return Err(bad(FORMAT, format!("back-reference {copy_off} before start of output ({})", out.len())));
            }
            // Byte by byte: source and destination may overlap (run-length style copies).
            let start = out.len() - copy_off;
            for i in 0..copy_len {
                let b = out[start + i];
                out.push(b);
            }
        }
        if out.len() > capacity {
            return Err(bad(FORMAT, format!("output exceeds declared size {capacity}")));
        }
    }
    if !sizes.contains(&out.len()) {
        return Err(bad(FORMAT, format!("decompressed {} bytes, header says {:?}", out.len(), sizes)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_only() {
        // 10 FB, size 5; E0 = 4 literals; FD = stop with 1 literal.
        let data = [0x10, 0xFB, 0, 0, 5, 0xE0, b'a', b'b', b'c', b'd', 0xFD, b'e'];
        assert_eq!(decompress(&data).unwrap(), b"abcde");
    }

    #[test]
    fn short_copy_overlapping() {
        // "ab" then a 2-byte command: 2 literals "ab", copy 6 from offset 2 → "abababab".
        // b0 = 0oo ccc pp: offset-1 = 1 (high bits 0), len-3 = 3, lit = 2 → 0b0_00_011_10 = 0x0E, b1 = 0x01.
        let data = [0x10, 0xFB, 0, 0, 8, 0x0E, 0x01, b'a', b'b', 0xFC];
        assert_eq!(decompress(&data).unwrap(), b"abababab");
    }

    #[test]
    fn medium_and_long_copies() {
        // 4 literals "wxyz", then a 3-byte copy (len 4, off 4), then a 4-byte copy (len 5, off 8).
        let three = [0x80, 0x00, 0x03]; // len-4 = 0, lit 0, off-1 = 3
        let four = [0xC0, 0x00, 0x07, 0x00]; // lit 0, len-5 = 0, off-1 = 7
        let mut data = vec![0x10, 0xFB, 0, 0, 13, 0xE0, b'w', b'x', b'y', b'z'];
        data.extend_from_slice(&three);
        data.extend_from_slice(&four);
        data.push(0xFC);
        assert_eq!(decompress(&data).unwrap(), b"wxyzwxyzwxyzw");
    }

    #[test]
    fn rejects_bad_reference_and_size() {
        assert!(decompress(&[0x10, 0xFB, 0, 0, 3, 0x00, 0x05, 0xFC]).is_err());
        assert!(decompress(&[0x10, 0xFB, 0, 0, 9, 0xFD, b'e']).is_err());
        assert!(decompress(b"plain").is_err());
    }
}
