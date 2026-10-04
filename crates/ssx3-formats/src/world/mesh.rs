//! Tessellates terrain patches into triangle meshes, one per texture.
//! Positions stay in game space (centimetres, Z up); converting is the caller's job.

use std::collections::BTreeMap;

use super::patch::{Patch, Vec3};

/// Triangles that share one texture.
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub texture: i16,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub lightmap_uvs: Vec<[f32; 2]>,
    /// The lightmap id per vertex, for callers that split by lightmap later.
    pub lightmaps: Vec<i16>,
    pub indices: Vec<u32>,
}

/// Samples every patch on an `(n + 1) × (n + 1)` grid and groups the triangles
/// by texture. Triangles wind counter-clockwise around `∂P/∂u × ∂P/∂v`.
pub fn tessellate<'a>(patches: impl IntoIterator<Item = &'a Patch>, n: usize) -> Vec<MeshData> {
    let n = n.max(1);
    let mut by_texture: BTreeMap<i16, MeshData> = BTreeMap::new();
    for p in patches {
        let m = by_texture.entry(p.texture).or_insert_with(|| MeshData { texture: p.texture, ..Default::default() });
        let base = m.positions.len() as u32;
        for j in 0..=n {
            for i in 0..=n {
                let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                m.positions.push(p.eval(u, v));
                m.normals.push(p.normal(u, v));
                m.uvs.push(p.uv(u, v));
                m.lightmap_uvs.push(p.lightmap_uv(u, v));
                m.lightmaps.push(p.lightmap);
            }
        }
        let row = n as u32 + 1;
        for j in 0..n as u32 {
            for i in 0..n as u32 {
                let a = base + j * row + i;
                let (b, c, d) = (a + 1, a + row + 1, a + row);
                m.indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
    }
    by_texture.into_values().collect()
}
