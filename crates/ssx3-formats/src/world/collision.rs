//! Collision hulls (`.ssb` blocks of kind 12). Spec: `docs/formats/world.md` §9.
//!
//! Type 1 holds one or more small triangle meshes in the model's own space
//! (cm, Z up): vertices as `(x, y, z, 1)`, triangles as three u8 indices, one
//! face normal per triangle, and a few bounding boxes. Type 3 holds sphere
//! trees, one per model object ([`SphereTree`]).

use crate::bytes::Reader;
use crate::{Result, bad};

use super::patch::Vec3;

const FORMAT: &str = "collision";
const HEADER: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct Collision {
    /// The block's type word: 1 meshes, 3 sphere trees; others come back empty.
    pub kind: u16,
    pub meshes: Vec<Mesh>,
    pub trees: Vec<SphereTree>,
}

/// A sphere tree (type 3, the `SphereTree` hulls): an octree of spheres
/// round one model object, with its mass properties. Level 0 is one sphere
/// at [`SphereTree::centre`]; a node at level k has up to eight children,
/// child i at the node's centre plus corner i (bit 2 x, bit 1 y, bit 0 z, a
/// clear bit −1) × level k + 1's offset. Nodes are numbered by level
/// strides (8^k): the root is 0, child i of node j at level k is
/// j + (i + 1) × 8^k. A node's mask has bit i set if child i exists; a mask
/// of 0 makes it a leaf (and the last level's are all leaves).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SphereTree {
    pub centre: Vec3,
    /// The centre of mass, in the object's space.
    pub com: Vec3,
    /// The inertia tensor and its inverse (row-major).
    pub inertia: [[f32; 3]; 3],
    pub inverse: [[f32; 3]; 3],
    pub levels: Vec<Level>,
    /// One per node, unpacked (`(8^(levels) − 1) / 7`).
    pub masks: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Level {
    pub radius: f32,
    /// How far a child's centre sits from its parent's along each axis.
    pub offset: f32,
    /// The node number step for this level's children (8^k).
    pub stride: u32,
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
    if kind == 3 {
        return trees(&mut r, count, meshes_at).map(|trees| Collision { kind, meshes: Vec::new(), trees });
    }
    if kind != 1 {
        return Ok(Collision { kind, meshes: Vec::new(), trees: Vec::new() });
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
    Ok(Collision { kind, meshes, trees: Vec::new() })
}

/// Type 3: `count` trees from `at` on, each a record (`+0x00` the padding
/// after its masks, `+0x04` their packed length, `+0x08` packed or not,
/// `+0x0C` the last level N, `+0x10` the centre, `+0x1C` the centre of
/// mass, `+0x28` the inertia, `+0x4C` its inverse, `+0x70` N + 1 levels of
/// 12 bytes) and its masks; then a two-word table and room for the
/// runtime's objects (0x140 bytes each), filled at load (`0x3A6838`).
fn trees(r: &mut Reader, count: usize, mut at: usize) -> Result<Vec<SphereTree>> {
    let mut trees = Vec::with_capacity(count);
    for i in 0..count {
        r.seek(at)?;
        let (pad, packed, compressed, last) = (r.u32_le()? as usize, r.u32_le()? as usize, r.u32_le()?, r.u32_le()? as usize);
        if last > 5 {
            return Err(bad(FORMAT, format!("tree {i}: {last} levels")));
        }
        let mut t = SphereTree { centre: vec3(r)?, com: vec3(r)?, ..SphereTree::default() };
        for m in [&mut t.inertia, &mut t.inverse] {
            for row in m.iter_mut() {
                *row = vec3(r)?;
            }
        }
        r.seek(at + 0x70)?;
        for _ in 0..=last {
            t.levels.push(Level { radius: r.f32_le()?, offset: r.f32_le()?, stride: r.u32_le()? });
        }
        let nodes = (8usize.pow(last as u32 + 1) - 1) / 7;
        let data = r.bytes(packed)?;
        t.masks = if compressed != 0 { unpack(data).ok_or_else(|| bad(FORMAT, format!("tree {i}: bad masks")))? } else { data.to_vec() };
        if t.masks.len() != nodes {
            return Err(bad(FORMAT, format!("tree {i}: {} masks for {nodes} nodes", t.masks.len())));
        }
        at = r.pos() + pad;
        trees.push(t);
    }
    Ok(trees)
}

fn vec3(r: &mut Reader) -> Result<Vec3> {
    Ok([r.f32_le()?, r.f32_le()?, r.f32_le()?])
}

/// The masks' run-length packing (`spheretree_masks`, `0x32D9F0` →
/// `0x32B0E8`): a signed count c, then −c bytes as they are for c < 0, or
/// one byte repeated c + 1 times for c > 0; 0 ends.
fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut k = 0;
    loop {
        let c = *data.get(k)? as i8;
        k += 1;
        match c {
            0 => return Some(out),
            c if c < 0 => {
                let n = usize::from(c.unsigned_abs());
                out.extend_from_slice(data.get(k..k + n)?);
                k += n;
            }
            c => {
                out.extend(std::iter::repeat_n(*data.get(k)?, c as usize + 1));
                k += 1;
            }
        }
    }
}
