//! The WorldPainter (`.ssb` blocks of kind 15), one per location: a 2D map
//! per setting type giving the record that applies at a point. Linked by
//! the game at `0x2BB318` (`wp_block_link`), looked up through its
//! quadtrees (`wp_quadtree_find`, `0x2C1A00`); the settings and their
//! queries are in `docs/code/worldpainter.md`.
//!
//! A block: u32 the version (0x10, else the game drops the block), u32 the
//! layer count, then a layer offset (from the block) per setting type in
//! order, −1 for none. A layer: the offset of its quadtree, the record
//! count and the offset of its records (both from the layer); a record is a
//! u32 type and the offset of its data (from the layer, −1 none). Each
//! record's data starts with a f32 rate, then the setting's values.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "world painter";

/// The setting types, by layer.
pub mod setting {
    pub const MUSIC: usize = 0;
    pub const MIX: usize = 1;
    pub const AMBIENCE: usize = 2;
    pub const SPEECH: usize = 3;
    pub const CAMERA: usize = 4;
    pub const FOG: usize = 5;
    pub const LIGHT_GLOW: usize = 6;
    pub const SCREEN_TINT: usize = 7;
    pub const SKY_BOX: usize = 8;
    pub const SUN: usize = 9;
    pub const SURFACE: usize = 10;
    pub const LIGHTING: usize = 11;
    pub const WEATHER: usize = 12;
    pub const DANGER: usize = 13;
}

/// Each type's record data, in bytes (the rate included).
const DATA_LEN: [usize; 14] = [12, 8, 8, 8, 8, 28, 32, 28, 8, 40, 8, 44, 80, 12];

/// A location's WorldPainter.
#[derive(Debug, Clone, Default)]
pub struct Painter {
    pub version: u32,
    /// By setting type; empty when the block isn't version 0x10 (the game
    /// drops it, and every query falls to its defaults).
    pub layers: Vec<Option<Layer>>,
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub tree: QuadTree,
    pub records: Vec<Record>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// The setting type it holds.
    pub kind: u32,
    /// Its data: the rate, then the values (`None` for an offset of −1).
    pub data: Option<Vec<u8>>,
}

impl Record {
    /// The rate word: ≥ 0 a snap once the query has moved that far, < 0 a
    /// blend by its negation (`wp_query_at`).
    pub fn rate(&self) -> Option<f32> {
        self.value(0)
    }

    /// The `i`th f32 of the data (0 the rate, 1 the first value).
    pub fn value(&self, i: usize) -> Option<f32> {
        let b = self.data.as_ref()?.get(i * 4..i * 4 + 4)?;
        Some(f32::from_le_bytes(b.try_into().ok()?))
    }

    /// The `i`th word of the data as an int (the Music, Mix, Ambience and
    /// Speech settings' values).
    pub fn int(&self, i: usize) -> Option<i32> {
        let b = self.data.as_ref()?.get(i * 4..i * 4 + 4)?;
        Some(i32::from_le_bytes(b.try_into().ok()?))
    }
}

/// A layer's map (a 0x28-byte header, then 8-byte nodes).
#[derive(Debug, Clone)]
pub struct QuadTree {
    /// Map units per cm, and the map's corner (x, y; cm).
    pub scale: f32,
    pub origin: [f32; 2],
    /// The root node (`+0x14`).
    pub root: u16,
    /// The record index off the map (the leaf at `+0x18`).
    pub outside: i32,
    /// Each node as four u16: a branch has bit 0 of the first set and its
    /// children's indices (× 2, bit 0 aside) in all four; a leaf holds its
    /// record index (−1 none) in the second u32.
    pub nodes: Vec<[u16; 4]>,
}

impl QuadTree {
    /// The record index at (x, y) (`wp_quadtree_find`, `0x2C1A00`): u =
    /// (x − x₀) × scale and v likewise, truncated, must lie in 0–0x7FFF (else
    /// the outside leaf); from the root each branch takes the child by u's
    /// and v's top bits (u's bit 14 × 2 + v's), shifting both left, down to
    /// a leaf. `None` for a leaf with no record, or a node past the end.
    pub fn find(&self, x: f32, y: f32) -> Option<u32> {
        let u = ((x - self.origin[0]) * self.scale) as i32 as u32;
        let v = ((y - self.origin[1]) * self.scale) as i32 as u32;
        if u > 0x7FFF || v > 0x7FFF {
            return u32::try_from(self.outside).ok();
        }
        let (mut u, mut v) = (u, v);
        let mut node = self.nodes.get(usize::from(self.root))?;
        while node[0] & 1 != 0 {
            let child = ((u >> 14) << 1 | v >> 14) as usize;
            node = self.nodes.get(usize::from(node[child] >> 1))?;
            u = (u & 0x3FFF) << 1;
            v = (v & 0x3FFF) << 1;
        }
        let index = (u32::from(node[3]) << 16 | u32::from(node[2])) as i32;
        u32::try_from(index).ok()
    }
}

impl Layer {
    /// The record under (x, y) (`wp_layer_record`, `0x2C0738`).
    pub fn record(&self, x: f32, y: f32) -> Option<&Record> {
        self.records.get(self.tree.find(x, y)? as usize)
    }
}

impl Painter {
    /// The layer of a setting type, if the block has it.
    pub fn layer(&self, setting: usize) -> Option<&Layer> {
        self.layers.get(setting)?.as_ref()
    }

    /// The Lighting record under (x, y), if any.
    pub fn lighting_at(&self, x: f32, y: f32) -> Option<Lighting> {
        Lighting::parse(self.layer(setting::LIGHTING)?.record(x, y)?.data.as_deref()?)
    }
}

/// A Lighting record (type 11, 44 bytes; `wp_lighting_blend` `0x2BD2D0`):
/// its rate, four light-set names (8 bytes each, copied as they are) and two
/// floats (blended).
#[derive(Debug, Clone, PartialEq)]
pub struct Lighting {
    pub rate: f32,
    pub names: [String; 4],
    pub values: [f32; 2],
}

impl Lighting {
    fn parse(data: &[u8]) -> Option<Self> {
        let f = |at: usize| Some(f32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
        let name = |i: usize| -> Option<String> {
            let raw = data.get(4 + i * 8..12 + i * 8)?;
            let len = raw.iter().position(|&c| c == 0).unwrap_or(8);
            Some(String::from_utf8_lossy(&raw[..len]).into_owned())
        };
        Some(Lighting { rate: f(0)?, names: [name(0)?, name(1)?, name(2)?, name(3)?], values: [f(36)?, f(40)?] })
    }
}

pub fn parse(data: &[u8]) -> Result<Painter> {
    let mut r = Reader::new(data, FORMAT);
    let version = r.u32_le()?;
    if version != 0x10 {
        return Ok(Painter { version, layers: Vec::new() });
    }
    let count = r.u32_le()? as usize;
    if count > 64 {
        return Err(bad(FORMAT, format!("{count} layers")));
    }
    let offsets: Vec<u32> = (0..count).map(|_| r.u32_le()).collect::<Result<_>>()?;
    let layers = offsets.into_iter().map(|o| (o != u32::MAX).then(|| layer(data, o as usize)).transpose()).collect::<Result<_>>()?;
    Ok(Painter { version, layers })
}

fn layer(data: &[u8], at: usize) -> Result<Layer> {
    let mut r = Reader::new(data, FORMAT);
    r.seek(at)?;
    let tree_at = at + r.u32_le()? as usize;
    let count = r.u32_le()? as usize;
    let records_at = at + r.u32_le()? as usize;
    r.seek(tree_at)?;
    let scale = r.f32_le()?;
    let origin = [r.f32_le()?, r.f32_le()?];
    let nodes = r.u32_le()? as usize;
    r.seek(tree_at + 0x14)?;
    let root = r.u16_le()?;
    r.seek(tree_at + 0x1C)?;
    let outside = r.u32_le()? as i32;
    r.seek(tree_at + 0x28)?;
    if nodes * 8 > data.len() {
        return Err(bad(FORMAT, format!("{nodes} nodes")));
    }
    let nodes = (0..nodes).map(|_| Ok([r.u16_le()?, r.u16_le()?, r.u16_le()?, r.u16_le()?])).collect::<Result<_>>()?;
    r.seek(records_at)?;
    if count * 8 > data.len() {
        return Err(bad(FORMAT, format!("{count} records")));
    }
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let kind = r.u32_le()?;
        let offset = r.u32_le()?;
        let data = match offset {
            u32::MAX => None,
            o => {
                let len = DATA_LEN.get(kind as usize).copied().unwrap_or(4);
                let mut d = Reader::new(data, FORMAT);
                d.seek(at + o as usize)?;
                Some(d.bytes(len)?.to_vec())
            }
        };
        records.push(Record { kind, data });
    }
    Ok(Layer { tree: QuadTree { scale, origin, root, outside, nodes }, records })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map of one leaf, and one branch: off the map and within it.
    #[test]
    fn quadtree_walk() {
        let leaf = |i: i32| [0, 0, i as u16, (i >> 16) as u16];
        let one = QuadTree { scale: 0.5, origin: [100.0, 200.0], root: 0, outside: -1, nodes: vec![leaf(3)] };
        assert_eq!(one.find(100.0, 200.0), Some(3));
        assert_eq!(one.find(99.0, 200.0), Some(3), "−0.5 truncates to 0");
        assert_eq!(one.find(97.0, 200.0), None, "−1.5 is off the map");
        assert_eq!(one.find(100.0 + 0x8000 as f32 * 2.0, 200.0), None);
        // A branch over four leaves: x's top half picks 2 and 3, y's 1 and 3.
        let branch = [1 | 1 << 1, 2 << 1, 3 << 1, 4 << 1];
        let four = QuadTree { scale: 1.0, origin: [0.0, 0.0], root: 0, outside: 7, nodes: vec![branch, leaf(10), leaf(11), leaf(-1), leaf(13)] };
        assert_eq!(four.find(5.0, 5.0), Some(10));
        assert_eq!(four.find(5.0, 0x4000 as f32), Some(11));
        assert_eq!(four.find(0x4000 as f32, 5.0), None);
        assert_eq!(four.find(0x7FFF as f32, 0x7FFF as f32), Some(13));
        assert_eq!(four.find(-5.0, 5.0), Some(7));
    }

    /// 49 blocks, 43 with layers; the camera layer on eight locations, its
    /// records a far plane of 160–300 m. Most of location 8 is at 300 m
    /// (record 1, blended in at 0.05) with a patch at 200 m (record 0, 0.1).
    #[test]
    fn retail_painters() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let files = super::super::Files::from_iso(&path).unwrap();
        let mut seen = std::collections::HashSet::new();
        let mut blocks = Vec::new();
        for g in super::super::ssb::groups(&files.ssb).unwrap() {
            for b in super::super::ssb::blocks(&g).unwrap() {
                if b.kind == super::super::ssb::kind::WORLD_PAINTER && seen.insert((b.track, b.rid)) {
                    blocks.push((b.track, parse(b.data).unwrap()));
                }
            }
        }
        assert_eq!((blocks.len(), blocks.iter().filter(|(_, p)| !p.layers.is_empty()).count()), (49, 43));
        let camera: Vec<_> = blocks.iter().filter_map(|(l, p)| Some((*l, p.layer(setting::CAMERA)?))).collect();
        assert_eq!(camera.iter().map(|(l, _)| *l).collect::<Vec<_>>(), [1, 8, 12, 18, 27, 32, 36, 42]);
        for (_, c) in &camera {
            assert!(c.records.iter().all(|r| r.kind == 4 && r.value(1).is_some_and(|f| (16_000.0..=30_000.0).contains(&f))));
        }
        let c = camera[1].1;
        assert_eq!(c.records.iter().map(|r| (r.rate(), r.value(1))).collect::<Vec<_>>(), [(Some(-0.1), Some(20_000.0)), (Some(-0.05), Some(30_000.0))]);
        assert_eq!((c.record(-239_550.0, 29_945.0).map(|r| r.value(1)), c.record(-317_613.0, -9_087.0).map(|r| r.value(1))), (Some(Some(20_000.0)), Some(Some(30_000.0))));
    }
}
