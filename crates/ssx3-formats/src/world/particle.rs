//! The world's particle models and instances (`.ssb` blocks of kinds 4 and
//! 5, 141 of each on the disc, one model for each instance): the light
//! points, drawn by the type-7 objects' manager (`GameModule+0x18`,
//! `docs/code/effects-2.md`, *The light points*). At load an instance
//! (`0x3AA250`, the loader's `+0x8C`) resolves its model reference (`+0x64`:
//! the location in its low byte, the model's index above it, through the
//! location's table) and becomes an octree object of type 7 (`+0x08` = 7) by
//! its box (`+0x68`–`+0x7C`); a model (`chunkresolve_link_pmodel` `0x3AA118`)
//! has its list offset (`+0x08`) made a pointer. Spec:
//! `docs/formats/world.md` §8.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "particle";

/// An instance block's size.
pub const INSTANCE_SIZE: usize = 0x90;

/// A particle instance (kind 5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    /// `+0x10`–`+0x4C`: its matrix, rows (x, y, z, place; a point is
    /// x·row 0 + y·row 1 + z·row 2 + row 3).
    pub matrix: [[f32; 4]; 4],
    /// `+0x50`: its sphere (centre, radius; cm).
    pub sphere: [f32; 4],
    /// `+0x64`: its model, (location, index).
    pub model: (u8, u32),
    /// `+0x68`, `+0x74`: its box (cm).
    pub bounds: ([f32; 3], [f32; 3]),
}

/// A point of a particle model's group (0x1C bytes): its place in the
/// instance's space, its colour (0–1) and its size (cm, half the sprite's
/// side).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub pos: [f32; 3],
    pub colour: [f32; 3],
    pub size: f32,
}

/// A particle model (kind 4): `+0x04` its group count, `+0x08` the offset of
/// its groups' records (0x10 bytes, `+0x04` the group's offset); a group's
/// `+0x1C` its point count and `+0x20` the offset of its points from the
/// group. Every model on the disc has one group (13, 9, 29 or 19 points).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    pub groups: Vec<Vec<Point>>,
}

pub fn parse_instance(data: &[u8]) -> Result<Instance> {
    if data.len() < INSTANCE_SIZE {
        return Err(bad(FORMAT, format!("instance of {} bytes", data.len())));
    }
    let mut r = Reader::new(data, FORMAT);
    r.seek(0x10)?;
    let mut matrix = [[0.0; 4]; 4];
    for row in &mut matrix {
        for x in row.iter_mut() {
            *x = r.f32_le()?;
        }
    }
    let mut sphere = [0.0; 4];
    for x in &mut sphere {
        *x = r.f32_le()?;
    }
    r.seek(0x64)?;
    let m = r.u32_le()?;
    let mut b = [0.0; 6];
    for x in &mut b {
        *x = r.f32_le()?;
    }
    Ok(Instance { matrix, sphere, model: ((m & 0xFF) as u8, m >> 8), bounds: ([b[0], b[1], b[2]], [b[3], b[4], b[5]]) })
}

pub fn parse_model(data: &[u8]) -> Result<Model> {
    let word = |at: usize| -> Result<u32> {
        let mut r = Reader::new(data, FORMAT);
        r.seek(at)?;
        r.u32_le()
    };
    let count = word(4)? as usize;
    let list = word(8)? as usize;
    let mut groups = Vec::with_capacity(count.min(16));
    for k in 0..count {
        let group = word(list + 0x10 * k + 4)? as usize;
        let n = word(group + 0x1C)? as usize;
        let first = group + word(group + 0x20)? as usize;
        if n > 4096 {
            return Err(bad(FORMAT, format!("{n} points")));
        }
        let mut r = Reader::new(data, FORMAT);
        r.seek(first)?;
        let mut points = Vec::with_capacity(n);
        for _ in 0..n {
            let mut v = [0.0; 7];
            for x in &mut v {
                *x = r.f32_le()?;
            }
            points.push(Point { pos: [v[0], v[1], v[2]], colour: [v[3], v[4], v[5]], size: v[6] });
        }
        groups.push(points);
    }
    Ok(Model { groups })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_reads_its_group_of_points() {
        // One group record at 0x20 pointing at a group at 0x30 whose two
        // points start 0x24 after it.
        let mut d = vec![0u8; 0x54 + 2 * 0x1C];
        d[4..8].copy_from_slice(&1u32.to_le_bytes());
        d[8..12].copy_from_slice(&0x20u32.to_le_bytes());
        d[0x24..0x28].copy_from_slice(&0x30u32.to_le_bytes());
        d[0x4C..0x50].copy_from_slice(&2u32.to_le_bytes());
        d[0x50..0x54].copy_from_slice(&0x24u32.to_le_bytes());
        for (k, v) in [1.0f32, 2.0, 3.0, 0.5, 0.25, 0.125, 400.0].iter().enumerate() {
            d[0x54 + 4 * k..0x58 + 4 * k].copy_from_slice(&v.to_le_bytes());
        }
        let m = parse_model(&d).unwrap();
        assert_eq!(m.groups.len(), 1);
        assert_eq!(m.groups[0].len(), 2);
        assert_eq!(m.groups[0][0], Point { pos: [1.0, 2.0, 3.0], colour: [0.5, 0.25, 0.125], size: 400.0 });
        assert!(parse_model(&d[..0x60]).is_err());
    }

    #[test]
    fn an_instance_reads_its_matrix_model_and_box() {
        let mut d = vec![0u8; INSTANCE_SIZE];
        d[0x40..0x44].copy_from_slice(&31409.0f32.to_le_bytes());
        d[0x5C..0x60].copy_from_slice(&12766.0f32.to_le_bytes());
        d[0x64..0x68].copy_from_slice(&0x106u32.to_le_bytes());
        d[0x68..0x6C].copy_from_slice(&17279.0f32.to_le_bytes());
        d[0x7C..0x80].copy_from_slice(&46918.0f32.to_le_bytes());
        let i = parse_instance(&d).unwrap();
        assert_eq!(i.matrix[3][0], 31409.0);
        assert_eq!(i.sphere[3], 12766.0);
        assert_eq!(i.model, (6, 1));
        assert_eq!((i.bounds.0[0], i.bounds.1[2]), (17279.0, 46918.0));
        assert!(parse_instance(&d[..0x80]).is_err());
    }
}
