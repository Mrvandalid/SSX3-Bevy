//! Sound triggers (`.ssb` blocks of kind 13), one block per location. Read
//! by the game at `wtrig_block_load` (`0x2B6830`); what they do is in
//! `docs/code/worldpainter.md`.
//!
//! A header (a zero byte, seven pad bytes, a float, the entry count), the
//! entries (24 bytes: two hashes, the octree's type word, the instance, the
//! data's offset in the block), then each entry's data: the impact infos
//! (one per part of the instance's model) and the volumes, each naming a
//! trigger info of `data/config/watrig.adl` ([`crate::watrig`]).

use crate::bytes::Reader;
use crate::{Result, bad};

use super::model::ObjectId;
use super::patch::Vec3;

const FORMAT: &str = "sound triggers";

#[derive(Debug, Clone)]
pub struct SoundTriggers {
    /// The float after the header byte (1.24; −1.0 on the empty blocks);
    /// no code seen reads it.
    pub value: f32,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// `+0x00`, `+0x04`: two hashes, unread (`+0x00` becomes the octree's
    /// link).
    pub hashes: [u32; 2],
    /// `+0x0C`: the instance (location, index), whose position the volumes
    /// are placed from; none for −1.
    pub instance: Option<ObjectId>,
    /// The info id each part of the instance's model plays when a rider
    /// touches it (0 none).
    pub impacts: Vec<u32>,
    pub volumes: Vec<Volume>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    /// The trigger info it plays.
    pub info: u32,
    /// From the instance's position (world axes, cm).
    pub offset: Vec3,
    pub shape: Shape,
}

/// The four volume types (`wtrig_test_volumes`, `0x2B7630`). The curves are
/// floats the game truncates to pick one of `wtrig_falloff`'s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Type 0.
    Sphere { radius: f32, curve: f32 },
    /// Type 1: three radii along an axis, the side (0, 0, 1) × axis and
    /// axis × side.
    Ellipsoid { radii: Vec3, axis: Vec3, curve: f32 },
    /// Type 2: within the radius and the angle about the direction.
    Cone { radius: f32, direction: Vec3, curve: f32, cos: f32, angle_curve: f32 },
    /// Type 3: a sphere whose weight doesn't fall off by the radius.
    FixedSphere { radius: f32 },
}

impl Volume {
    /// Its box about the instance (`wtrig_volume_bounds`): the offset ±
    /// the radius on each axis; an ellipsoid's ± the sum of its axes scaled
    /// by their radii, signs kept (the side (0, 0, 1) × axis normalised,
    /// up = axis × side).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let o = self.offset;
        let r = match self.shape {
            Shape::Sphere { radius, .. } | Shape::Cone { radius, .. } | Shape::FixedSphere { radius } => [radius; 3],
            Shape::Ellipsoid { radii, axis: a, .. } => {
                let side = [a[2] * 0.0 - a[1] * 1.0, a[0] * 1.0 - a[2] * 0.0, a[1] * 0.0 - a[0] * 0.0];
                let k = 1.0 / (side[0] * side[0] + side[1] * side[1] + side[2] * side[2]).sqrt();
                let s = [side[0] * k, side[1] * k, side[2] * k];
                let up = [a[1] * s[2] - a[2] * s[1], a[2] * s[0] - a[0] * s[2], a[0] * s[1] - a[1] * s[0]];
                std::array::from_fn(|i| a[i] * radii[0] + s[i] * radii[1] + up[i] * radii[2])
            }
        };
        (std::array::from_fn(|i| o[i] - r[i]), std::array::from_fn(|i| o[i] + r[i]))
    }
}

/// An entry's box in the world (`wtrig_bounds`, as `wtrig_insert` files it
/// in the octree): the union of its volumes' boxes, the low starting at
/// 10,000 and the high at −10,000 (gp−0x454C, gp−0x4548), so a box lying
/// past ±100 m on an axis is stretched back to it; then about the
/// instance's position `at`.
pub fn bounds_about(volumes: &[Volume], at: Vec3) -> (Vec3, Vec3) {
    let (mut lo, mut hi): (Vec3, Vec3) = ([10_000.0; 3], [-10_000.0; 3]);
    for v in volumes {
        let (a, b) = v.bounds();
        for i in 0..3 {
            if a[i] < lo[i] {
                lo[i] = a[i];
            }
            if hi[i] < b[i] {
                hi[i] = b[i];
            }
        }
    }
    (std::array::from_fn(|i| lo[i] + at[i]), std::array::from_fn(|i| hi[i] + at[i]))
}

impl Shape {
    /// Its size in words with the type, id and offset (the game's step).
    fn words(kind: u32) -> Option<usize> {
        match kind {
            0 => Some(7),
            1 | 2 => Some(12),
            3 => Some(6),
            _ => None,
        }
    }
}

fn vec3(r: &mut Reader) -> Result<Vec3> {
    Ok([r.f32_le()?, r.f32_le()?, r.f32_le()?])
}

fn volume(r: &mut Reader) -> Result<Volume> {
    let at = r.pos();
    let kind = r.u32_le()?;
    Shape::words(kind).ok_or_else(|| bad(FORMAT, format!("volume type {kind} at {at:#x}")))?;
    let info = r.u32_le()?;
    let offset = vec3(r)?;
    let shape = match kind {
        0 => Shape::Sphere { radius: r.f32_le()?, curve: r.f32_le()? },
        1 => Shape::Ellipsoid { radii: vec3(r)?, axis: vec3(r)?, curve: r.f32_le()? },
        2 => Shape::Cone { radius: r.f32_le()?, direction: vec3(r)?, curve: r.f32_le()?, cos: r.f32_le()?, angle_curve: r.f32_le()? },
        _ => Shape::FixedSphere { radius: r.f32_le()? },
    };
    Ok(Volume { info, offset, shape })
}

pub fn parse(data: &[u8]) -> Result<SoundTriggers> {
    let mut r = Reader::new(data, FORMAT);
    // `wtrig_block_load` refuses a block whose first byte isn't 0.
    let version = r.u8()?;
    if version != 0 {
        return Err(bad(FORMAT, format!("version {version}")));
    }
    r.bytes(7)?;
    let value = r.f32_le()?;
    let count = r.u32_le()? as usize;
    let mut entries = Vec::with_capacity(count);
    for k in 0..count {
        r.seek(16 + k * 24)?;
        let hashes = [r.u32_le()?, r.u32_le()?];
        let _kind = r.u32_le()?;
        let instance = match r.u32_le()? {
            u32::MAX => None,
            v => Some(((v & 0xFF) as u8, v >> 8)),
        };
        let offset = r.u32_le()? as usize;
        r.seek(offset)?;
        let n = r.u32_le()? as usize;
        let volumes = r.u32_le()? as usize;
        let impacts = (0..n).map(|_| r.u32_le()).collect::<Result<Vec<_>>>()?;
        let volumes = (0..volumes).map(|_| volume(&mut r)).collect::<Result<Vec<_>>>()?;
        entries.push(Entry { hashes, instance, impacts, volumes });
    }
    Ok(SoundTriggers { value, entries })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block() {
        let mut b = vec![0u8];
        b.extend([0xCC; 7]);
        b.extend(1.24f32.to_le_bytes());
        b.extend(1u32.to_le_bytes());
        // The entry: hashes, type, instance (location 8, index 531), offset 40.
        for w in [7u32, 9, 0, (531 << 8) | 8, 40] {
            b.extend(w.to_le_bytes());
        }
        b.extend([0u8; 4]);
        // Two parts, one volume: a sphere naming info 41.
        for w in [2u32, 1, 16, 0, 0, 41] {
            b.extend(w.to_le_bytes());
        }
        for f in [0.0f32, 50.0, 0.0, 5625.0, 2.0] {
            b.extend(f.to_le_bytes());
        }
        let t = parse(&b).unwrap();
        assert_eq!(t.entries.len(), 1);
        let e = &t.entries[0];
        assert_eq!((e.hashes, e.instance, e.impacts.as_slice()), ([7, 9], Some((8, 531)), &[16, 0][..]));
        assert_eq!(e.volumes, [Volume { info: 41, offset: [0.0, 50.0, 0.0], shape: Shape::Sphere { radius: 5625.0, curve: 2.0 } }]);
    }
}
