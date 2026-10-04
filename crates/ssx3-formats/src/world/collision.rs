//! Collision meshes (`.ssb` blocks of kind 12). Spec: `docs/formats/world.md` §9.
//!
//! A block holds one or more small triangle meshes in the model's own space
//! (cm, Z up): vertices as `(x, y, z, 1)`, triangles as three u8 indices, one
//! face normal per triangle, and a few bounding boxes.

use crate::bytes::Reader;
use crate::{Result, bad};

use super::patch::Vec3;

const FORMAT: &str = "collision";
const HEADER: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct Collision {
    /// The block's type word. Only type 1 (meshes) is parsed; others come back empty.
    pub kind: u16,
    pub meshes: Vec<Mesh>,
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<Vec3>,
    pub triangles: Vec<[u8; 3]>,
    /// One unit normal per triangle.
    pub normals: Vec<Vec3>,
    /// `(min, max)`: the boxes between the index and vertex arrays. How they
    /// split the mesh is not known yet.
    pub boxes: Vec<(Vec3, Vec3)>,
}

pub fn parse(data: &[u8]) -> Result<Collision> {
    let mut r = Reader::new(data, FORMAT);
    let kind = r.u16_le()?;
    let count = usize::from(r.u16_le()?);
    let meshes_at = r.u32_le()? as usize;
    if kind != 1 {
        return Ok(Collision { kind, meshes: Vec::new() });
    }
    if meshes_at != HEADER {
        return Err(bad(FORMAT, format!("mesh table at {meshes_at:#x}")));
    }
    let mut meshes = Vec::with_capacity(count);
    // Meshes are chained: each header follows the previous mesh's normals.
    let mut at = HEADER;
    for i in 0..count {
        r.seek(at)?;
        let triangle_count = usize::from(r.u16_le()?);
        let vertex_count = usize::from(r.u16_le()?);
        let (tri_at, box_at) = (at + r.u32_le()? as usize, at + r.u32_le()? as usize);
        let (vert_at, normal_at) = (at + r.u32_le()? as usize, at + r.u32_le()? as usize);
        if !(tri_at <= box_at && box_at <= vert_at && vert_at <= normal_at) {
            return Err(bad(FORMAT, format!("mesh {i} of {count}: offsets out of order: {tri_at:#x} {box_at:#x} {vert_at:#x} {normal_at:#x}, {triangle_count} triangles, {vertex_count} vertices, {} bytes", data.len())));
        }
        let mut m = Mesh::default();
        r.seek(tri_at)?;
        for _ in 0..triangle_count {
            let t = r.array::<3>()?;
            if t.iter().any(|&k| usize::from(k) >= vertex_count) {
                return Err(bad(FORMAT, format!("mesh {i}: index past {vertex_count} vertices")));
            }
            m.triangles.push(t);
        }
        r.seek(box_at)?;
        for _ in 0..(vert_at - box_at) / 24 {
            let lo = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
            m.boxes.push((lo, [r.f32_le()?, r.f32_le()?, r.f32_le()?]));
        }
        r.seek(vert_at)?;
        for _ in 0..vertex_count {
            m.vertices.push([r.f32_le()?, r.f32_le()?, r.f32_le()?]);
            r.f32_le()?;
        }
        r.seek(normal_at)?;
        for _ in 0..triangle_count {
            m.normals.push([r.f32_le()?, r.f32_le()?, r.f32_le()?]);
            r.f32_le()?;
        }
        at = r.pos();
        meshes.push(m);
    }
    Ok(Collision { kind, meshes })
}
