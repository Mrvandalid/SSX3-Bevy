//! The world's lights (`.ssb` blocks of kind 6, 0x70 bytes each, 1,962 on
//! the disc: 1,213 spots, 651 points, one directional and one ambient per
//! location). Spec: `docs/formats/world.md` §8, *Lights*; read by the
//! riders' lighting (`lightset_add_world_light` `0x38A1F8`) and the real-time
//! lights' picking (`rtl_light_strength` `0x2F5A58`), `docs/code/render.md`.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "light";

/// The record's size.
pub const SIZE: usize = 0x70;

/// What a light is (`+0x10`).
pub mod kind {
    pub const DIRECTIONAL: i32 = 0;
    pub const SPOT: i32 = 1;
    pub const POINT: i32 = 2;
    pub const AMBIENT: i32 = 3;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Light {
    /// `+0x0C`: flags; with 0x100 the loader leaves the light out of the
    /// octree (`0x3AA7A0`), so nothing picks it (7 on the disc, spots and a
    /// point with negative intensities, −15 to −100).
    pub flags: u32,
    /// `+0x10`, [`kind`].
    pub kind: i32,
    /// `+0x14`: the strength at 1 m (1 cm for a light with no falloff).
    pub intensity: f32,
    /// `+0x18`: the weight its strength is picked by (0.29–1.0).
    pub priority: f32,
    /// `+0x1C`: the reach (cm); nothing beyond it.
    pub range: f32,
    /// `+0x20`: RGB, 0–1.
    pub colour: [f32; 3],
    /// `+0x2C`: the way a spot points (unit).
    pub direction: [f32; 3],
    /// `+0x38`: where it is (cm).
    pub position: [f32; 3],
    /// `+0x44`, `+0x50`: the box it reaches (min, max).
    pub bounds: [[f32; 3]; 2],
    /// `+0x5C`, `+0x60`: a spot's inner and outer cone, as cosines.
    pub inner: f32,
    pub outer: f32,
    /// `+0x64`: the distance falloff: 1 linear, 2 squared, 3 cubed (in
    /// 100 cm over the distance), else none.
    pub falloff: i8,
    /// `+0x65`: the power of the cone's cosine inside the inner cone.
    pub cone_power: i8,
}

pub fn parse(data: &[u8]) -> Result<Light> {
    if data.len() < SIZE {
        return Err(bad(FORMAT, format!("{} bytes", data.len())));
    }
    let mut r = Reader::new(data, FORMAT);
    r.seek(0x0C)?;
    let flags = r.u32_le()?;
    let kind = r.u32_le()? as i32;
    let intensity = r.f32_le()?;
    let priority = r.f32_le()?;
    let range = r.f32_le()?;
    let mut v3 = || -> Result<[f32; 3]> { Ok([r.f32_le()?, r.f32_le()?, r.f32_le()?]) };
    let colour = v3()?;
    let direction = v3()?;
    let position = v3()?;
    let bounds = [v3()?, v3()?];
    let inner = r.f32_le()?;
    let outer = r.f32_le()?;
    let falloff = r.u8()? as i8;
    let cone_power = r.u8()? as i8;
    Ok(Light { flags, kind, intensity, priority, range, colour, direction, position, bounds, inner, outer, falloff, cone_power })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_at_their_offsets() {
        let mut d = vec![0u8; SIZE];
        let put = |d: &mut Vec<u8>, at: usize, v: f32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        d[0x0C..0x10].copy_from_slice(&0x100u32.to_le_bytes());
        d[0x10..0x14].copy_from_slice(&1u32.to_le_bytes());
        put(&mut d, 0x14, 70.0);
        put(&mut d, 0x1C, 3010.0);
        put(&mut d, 0x34, -0.99);
        put(&mut d, 0x40, -228128.5);
        put(&mut d, 0x5C, 0.766);
        put(&mut d, 0x60, 0.5);
        d[0x64] = 2;
        d[0x65] = 0x14;
        let l = parse(&d).unwrap();
        assert_eq!(l.flags, 0x100);
        assert_eq!((l.kind, l.intensity, l.range, l.direction[2], l.position[2], l.inner, l.outer, l.falloff, l.cone_power), (kind::SPOT, 70.0, 3010.0, -0.99, -228128.5, 0.766, 0.5, 2, 20));
        assert!(parse(&d[..0x60]).is_err());
    }
}
