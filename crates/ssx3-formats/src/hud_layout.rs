//! The HUD's static layout records in the executable (`docs/code/ui.md`,
//! *Layout records*): 169 records of 0x24 bytes at `0x4764F0` in a 640 × 480
//! space. Records 0–79 are the one-player layout, 80–159 the same elements
//! for split screen, 160–168 the race position's pieces (both layouts).

use crate::elf::Image;

/// Where the table starts in `SLES_516.97` (PAL 1.0).
pub const TABLE: u32 = 0x4764F0;
/// The records in the table.
pub const COUNT: usize = 169;
/// The split-screen layout's first record (`0x477030`).
pub const SPLIT: usize = 80;
const SIZE: usize = 0x24;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Record {
    /// The anchor point (`+0x00`, `+0x02`).
    pub x: i16,
    pub y: i16,
    /// The box (`+0x04`, `+0x06`); −1 takes the drawn thing's own size
    /// (`hudlayout_size`, `0x1E9268`).
    pub width: i16,
    pub height: i16,
    /// `+0x08`, `+0x0C`.
    pub scale: [f32; 2],
    /// `+0x10`–`+0x1C`: alpha, red, green, blue, 0 to 1.
    pub argb: [f32; 4],
    /// `+0x20`, `+0x21`: −1 left or top, 0 centre, 1 right or bottom.
    pub align: [i8; 2],
    /// `+0x22`: the render layer.
    pub layer: i8,
}

impl Record {
    pub fn parse(b: &[u8]) -> Option<Record> {
        let b = b.get(..SIZE)?;
        let i16_at = |o: usize| i16::from_le_bytes([b[o], b[o + 1]]);
        let f32_at = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some(Record {
            x: i16_at(0),
            y: i16_at(2),
            width: i16_at(4),
            height: i16_at(6),
            scale: [f32_at(8), f32_at(0xC)],
            argb: [f32_at(0x10), f32_at(0x14), f32_at(0x18), f32_at(0x1C)],
            align: [b[0x20] as i8, b[0x21] as i8],
            layer: b[0x22] as i8,
        })
    }
}

/// The whole table from the executable, or `None` if it isn't there.
pub fn records(exe: &Image) -> Option<Vec<Record>> {
    let bytes = exe.fixed(TABLE, COUNT * SIZE)?;
    bytes.chunks_exact(SIZE).map(Record::parse).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_record() {
        let mut b = Vec::new();
        for v in [320i16, 20, -1, 42] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in [1.3f32, 0.7, 1.0, 1.0, 0.8, 0.0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&[0xFF, 1, 10, 0]);
        let r = Record::parse(&b).unwrap();
        assert_eq!(r, Record { x: 320, y: 20, width: -1, height: 42, scale: [1.3, 0.7], argb: [1.0, 1.0, 0.8, 0.0], align: [-1, 1], layer: 10 });
        assert!(Record::parse(&b[..0x23]).is_none());
    }

    #[test]
    fn retail_table() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("SLES_516.97").unwrap().unwrap();
        let exe = Image::parse(&iso.read(&e).unwrap()).unwrap();
        let t = records(&exe).unwrap();
        assert_eq!(t.len(), COUNT);
        // The clock: top centre; the countdown's 1 in blue; the first place in gold.
        assert_eq!((t[26].x, t[26].y, t[26].align), (320, 20, [0, -1]));
        assert_eq!((t[9].width, t[9].height, t[9].argb[..2].to_vec()), (31, 50, vec![1.0, 0.0]));
        assert_eq!((t[160].width, t[160].height, t[160].argb), (26, 42, [1.0, 1.0, 0.8, 0.0]));
    }
}
