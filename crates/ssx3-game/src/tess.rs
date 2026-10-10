//! The terrain's tessellation as the camera moves ([`ssx3_formats::world::mesh`];
//! `patch_lod_begin` `0x22C1A0`, `patch_lod_submit` `0x22C400`,
//! `bezier_man_flush` `0x38AEC0`): each frame every patch near the camera
//! takes the game's count of vertices along each edge ([`Lod::of`]), and the
//! terrain cells (`crate::world`'s, one mesh each) whose patches' counts
//! changed are tessellated again. The rest of the terrain, every edge at 4,
//! stays as it was built. The riders' shadows redraw patches at the counts
//! chosen here (`crate::shadow`), so their depths are the terrain's own.

use std::collections::HashMap;

use bevy::asset::{AssetEventSystems, RenderAssetUsages};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use ssx3_formats::world::mesh::{self, LOD_FAR, LOD_NEAR, Lod, MeshData};
use ssx3_formats::world::patch::Patch;

use crate::world::to_bevy;

pub struct TessPlugin;

impl Plugin for TessPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, retessellate.in_set(TessSet).after(bevy::transform::TransformSystems::Propagate).before(AssetEventSystems).in_set(crate::mode::RaceSystems));
    }
}

/// The terrain's tessellation for this frame: systems that draw patches
/// as the terrain does run after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TessSet;

/// A terrain cell: its mesh, its patches (indices into the world's
/// patches, as [`crate::trail::Terrain`] holds them), whether its group
/// carries the environment pass's normals, and its patches finer than
/// 4 × 4 when it was last built.
pub(crate) struct Cell {
    pub mesh: Handle<Mesh>,
    pub patches: Vec<usize>,
    pub normals: bool,
    built: Vec<(usize, Lod)>,
}

impl Cell {
    pub fn new(mesh: Handle<Mesh>, patches: Vec<usize>, normals: bool) -> Self {
        Cell { mesh, patches, normals, built: Vec::new() }
    }
}

/// The terrain's cells and this frame's tessellation.
#[derive(Resource, Default)]
pub(crate) struct TerrainTess {
    cells: Vec<Cell>,
    /// Each patch's cell, by patch index (`u32::MAX`: none).
    cell_of: Vec<u32>,
    /// The patches by the squares of the ground ([`SQUARE`]) their boxes
    /// overlap.
    squares: HashMap<(i32, i32), Vec<u32>>,
    /// The eye this frame's counts were chosen from.
    eye: Option<[f32; 3]>,
    /// This frame's counts of every patch finer than 4 × 4.
    lods: HashMap<usize, Lod>,
    /// The cells last built with a patch finer than 4 × 4.
    active: Vec<usize>,
}

/// The side of the squares the patches are found by (cm): 50 m.
const SQUARE: f32 = 5000.0;

fn square(x: f32, y: f32) -> (i32, i32) {
    ((x / SQUARE).floor() as i32, (y / SQUARE).floor() as i32)
}

impl TerrainTess {
    /// The cells over `patches`, the world's patches in order.
    pub fn new<'a>(cells: Vec<Cell>, patches: impl ExactSizeIterator<Item = &'a Patch>) -> Self {
        let mut cell_of = vec![u32::MAX; patches.len()];
        for (c, cell) in cells.iter().enumerate() {
            for &k in &cell.patches {
                cell_of[k] = c as u32;
            }
        }
        let mut squares: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (k, p) in patches.enumerate() {
            let (lo, hi) = (square(p.bounds_min[0], p.bounds_min[1]), square(p.bounds_max[0], p.bounds_max[1]));
            for x in lo.0..=hi.0 {
                for y in lo.1..=hi.1 {
                    squares.entry((x, y)).or_default().push(k as u32);
                }
            }
        }
        TerrainTess { cells, cell_of, squares, ..default() }
    }

    /// Patch `k`'s tessellation this frame.
    pub fn lod(&self, k: usize) -> Lod {
        self.lods.get(&k).copied().unwrap_or(Lod::COARSEST)
    }
}

/// A terrain mesh in Bevy's axes: positions, the texture's and the
/// lightmap's coordinates, and with `normals` the environment pass's
/// input (∂P/∂u × ∂P/∂v normalised, as the game's cache builds it,
/// `0x374058`).
pub(crate) fn terrain_mesh(m: MeshData, normals: bool) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.iter().map(|&p| to_bevy(p).to_array()).collect::<Vec<_>>());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, m.lightmap_uvs);
    if normals {
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.iter().map(|n| [n[0], n[2], -n[1]]).collect::<Vec<_>>());
    }
    mesh.insert_indices(Indices::U32(m.indices));
    mesh
}

/// The camera's eye in game space (cm), as `patch_lod_begin` takes it from
/// the view matrix.
pub(crate) fn eye(camera: &GlobalTransform) -> [f32; 3] {
    let v = camera.translation();
    [v.x * 100.0, -v.z * 100.0, v.y * 100.0]
}

/// This frame's counts for the patches near the camera, and every cell
/// whose patches' counts differ from its mesh's built again.
fn retessellate(cameras: Query<&GlobalTransform, With<Camera3d>>, terrain: Option<Res<crate::trail::Terrain>>, tess: Option<ResMut<TerrainTess>>, mut meshes: ResMut<Assets<Mesh>>) {
    let (Some(terrain), Some(mut tess)) = (terrain, tess) else { return };
    let Some(eye) = cameras.iter().next().map(eye) else { return };
    if tess.eye == Some(eye) {
        return;
    }
    tess.eye = Some(eye);
    // How far across the ground a patch's box may lie and still have an
    // edge finer than 4: an edge gets 6 when its corners' squared distances
    // add up to at most near² + far², so one corner within that root
    // (153 m). A metre spare.
    let reach = (LOD_NEAR * LOD_NEAR + LOD_FAR * LOD_FAR).sqrt() + 100.0;
    let TerrainTess { cells, cell_of, squares, lods, active, .. } = &mut *tess;
    lods.clear();
    let mut touched = std::mem::take(active);
    let (lo, hi) = (square(eye[0] - reach, eye[1] - reach), square(eye[0] + reach, eye[1] + reach));
    for x in lo.0..=hi.0 {
        for y in lo.1..=hi.1 {
            for &k in squares.get(&(x, y)).into_iter().flatten() {
                let k = k as usize;
                let Some(p) = terrain.0.patch(k) else { continue };
                let lod = Lod::of(p, eye);
                if lod != Lod::COARSEST
                    && lods.insert(k, lod).is_none()
                    && let Some(&c) = cell_of.get(k).filter(|&&c| c != u32::MAX)
                {
                    touched.push(c as usize);
                }
            }
        }
    }
    touched.sort_unstable();
    touched.dedup();
    for c in touched {
        let cell = &mut cells[c];
        let finer: Vec<(usize, Lod)> = cell.patches.iter().filter_map(|&k| lods.get(&k).map(|&l| (k, l))).collect();
        if !finer.is_empty() {
            active.push(c);
        }
        if finer != cell.built {
            let lod = |k: usize| lods.get(&k).copied().unwrap_or(Lod::COARSEST);
            let m = mesh::tessellate(cell.patches.iter().filter_map(|&k| Some((terrain.0.patch(k)?, lod(k)))), cell.normals);
            let _ = meshes.insert(&cell.mesh, terrain_mesh(m, cell.normals));
            cell.built = finer;
        }
    }
}
