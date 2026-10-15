//! The terrain's tessellation as the camera moves ([`ssx3_formats::world::mesh`];
//! `patch_lod_begin` `0x22C1A0`, `patch_lod_submit` `0x22C400`,
//! `bezier_man_flush` `0x38AEC0`): each frame every patch near the camera
//! takes the game's count of vertices along each edge ([`Lod::of`]), and the
//! terrain cells (`crate::world`'s, one mesh each) whose patches' counts
//! changed are tessellated again. The rest of the terrain, every edge at 4,
//! stays as it was built. The riders' shadows redraw patches at the counts
//! chosen here (`crate::render::shadow`), so their depths are the terrain's own.
//!
//! **The frame's lists** ([`ssx3_fx::patch_lists`]): the view drawn is
//! walked down the patches' octree as `world_draw_view_cull` (`0x22ADC8`)
//! walks it, each patch it keeps filed into the Bézier manager's four lists
//! (`bezier_man_submit` `0x38ACE0`) with their limits. A patch past its
//! list's limit, or dropped by an occluder, isn't drawn: its bit is set in
//! the terrain materials' `hidden` buffer and the vertex shader folds its
//! triangles to a point. The rest of what the walk leaves out is out of the
//! view, which the GPU's clipping leaves out as well. The sparkles
//! (`crate::fx::sparkle`) and the shadow pass (`crate::render::shadow`) take their
//! patches from the lists.
//!
//! **The `fine-terrain` mod** (`docs/mods.md`) acts at one seam, where a
//! patch's counts are chosen ([`tessellate`]): the game's choice scaled
//! near the camera ([`ssx3_mods::fine_terrain`]). Its finer patches are
//! tessellated once while they keep their counts ([`FineCache`]), the
//! cells built from them as from the game's grids. With the mod off the
//! counts, the cells and the cache are as without it.

use std::collections::HashMap;

use bevy::asset::{AssetEventSystems, RenderAssetUsages};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use ssx3_formats::world::mesh::{self, LOD_FAR, LOD_NEAR, Lod, MeshData};
use ssx3_formats::world::patch::Patch;
use ssx3_fx::octree::Octree;
use ssx3_fx::patch_lists::{self, Lists};
use ssx3_mods::far_detail::FarDetail;
use ssx3_mods::fine_terrain::{self, FineTerrain};

use crate::world::to_bevy;

pub struct TessPlugin;

impl Plugin for TessPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (file_lists.after(crate::render::in_view::InViewSet), retessellate)
                .in_set(TessSet)
                .after(bevy::transform::TransformSystems::Propagate)
                .before(AssetEventSystems)
                .in_set(crate::mode::RaceSystems),
        );
    }
}

/// The terrain's tessellation for this frame: systems that draw patches
/// as the terrain does run after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TessSet;

/// A terrain cell: its mesh, its patches (indices into the world's
/// patches, as [`crate::fx::trail::Terrain`] holds them), whether its group
/// carries the environment pass's normals, and its patches finer than
/// 4 × 4 when it was last built.
pub(crate) struct Cell {
    pub mesh: Handle<Mesh>,
    pub patches: Vec<usize>,
    pub normals: bool,
    built: Vec<(usize, Lod)>,
    /// Split screen: the cell's copy's mesh, which the second view draws
    /// at the counts its own eye chooses, and its patches finer than 4 × 4.
    copy: Option<(Handle<Mesh>, Built)>,
}

impl Cell {
    pub fn new(mesh: Handle<Mesh>, patches: Vec<usize>, normals: bool) -> Self {
        Cell { mesh, patches, normals, built: Vec::new(), copy: None }
    }
}

/// A cell's patches finer than 4 × 4 as its mesh was last built.
type Built = Vec<(usize, Lod)>;

/// The counts one view's eye chose: its eye, the patches finer than 4 × 4,
/// the cells last built with one.
#[derive(Default)]
struct Counts {
    eye: Option<[f32; 3]>,
    /// The `fine-terrain` mod's settings the counts were chosen with.
    fine: Option<FineTerrain>,
    /// The `far-detail` mod's.
    far: Option<FarDetail>,
    lods: HashMap<usize, Lod>,
    active: Vec<usize>,
}

/// The `fine-terrain` mod's patches tessellated at their finer counts, by
/// patch, counts and whether with normals: those the views draw now (a
/// patch's entry goes when its counts change), so that a cell built again
/// copies them rather than tessellating them again. Empty with the mod off.
#[derive(Default)]
pub(crate) struct FineCache(HashMap<(usize, Lod, bool), MeshData>);

impl FineCache {
    /// Appends patch `k` (`p`) at `lod` to `m`: from the cache if the
    /// counts are the mod's, else tessellated as the game's grids.
    pub fn append(&self, m: &mut MeshData, k: usize, p: &Patch, lod: Lod, normals: bool) {
        if !fine_terrain::is_fine(lod) {
            return mesh::tessellate_patch(m, p, lod, normals);
        }
        match self.0.get(&(k, lod, normals)) {
            Some(part) => append(m, part),
            None => fine_terrain::tessellate_patch(m, p, lod, normals),
        }
    }
}

/// `part`'s triangles after `m`'s.
fn append(m: &mut MeshData, part: &MeshData) {
    let base = m.positions.len() as u32;
    m.positions.extend_from_slice(&part.positions);
    m.normals.extend_from_slice(&part.normals);
    m.uvs.extend_from_slice(&part.uvs);
    m.lightmap_uvs.extend_from_slice(&part.lightmap_uvs);
    m.indices.extend(part.indices.iter().map(|i| i + base));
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
    /// The first view's counts this frame (the eye, the patches finer than
    /// 4 × 4, the cells built with one), and the second view's.
    counts: Counts,
    counts2: Counts,
    /// The `fine-terrain` mod's patches as tessellated.
    pub(crate) fine: FineCache,
    /// The patches by the octree's cells (each node's patch list, `+0x24`).
    tree: Octree<u32>,
    /// The streaming's change count the lists' order was last taken at.
    ordered: Option<u64>,
    /// This frame's lists.
    pub lists: Lists,
    /// Each patch's list this frame (`u8::MAX`: in none).
    listed: Vec<u8>,
    /// The terrain materials' `hidden` buffer, and the bits last put in it.
    hidden: Handle<ShaderBuffer>,
    bits: Vec<u32>,
    /// Split screen's second view (`crate::views`): its own lists and the
    /// `hidden` buffer of the terrain's copies it draws.
    pub(crate) second: Option<ViewLists>,
}

/// A second view's frame lists and the bits put in its `hidden` buffer.
pub(crate) struct ViewLists {
    pub lists: Lists,
    pub hidden: Handle<ShaderBuffer>,
    bits: Vec<u32>,
    /// Each patch's list this frame (`u8::MAX`: in none).
    listed: Vec<u8>,
}

impl ViewLists {
    pub fn new(hidden: Handle<ShaderBuffer>) -> Self {
        ViewLists { lists: Lists::default(), hidden, bits: Vec::new(), listed: Vec::new() }
    }
}

/// The side of the squares the patches are found by (cm): 50 m.
const SQUARE: f32 = 5000.0;

fn square(x: f32, y: f32) -> (i32, i32) {
    ((x / SQUARE).floor() as i32, (y / SQUARE).floor() as i32)
}

impl TerrainTess {
    /// The cells over `patches`, the world's patches in order, with the
    /// terrain materials' `hidden` buffer ([`hidden_buffer`]). The octree
    /// takes the patches in that order, each at the head of its cell's list
    /// (`octree_insert` `0x3286E8`, from `chunkresolve_block_loaded` as each
    /// patch block arrives).
    pub fn new<'a>(roots: &ssx3_fx::octree::Roots, cells: Vec<Cell>, patches: impl ExactSizeIterator<Item = &'a Patch>, hidden: Handle<ShaderBuffer>) -> Self {
        let mut cell_of = vec![u32::MAX; patches.len()];
        for (c, cell) in cells.iter().enumerate() {
            for &k in &cell.patches {
                cell_of[k] = c as u32;
            }
        }
        let mut squares: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        let mut tree = Octree::with_roots(roots);
        let count = patches.len();
        for (k, p) in patches.enumerate() {
            tree.insert(Vec3::from(p.bounds_min), Vec3::from(p.bounds_max), k as u32);
            let (lo, hi) = (square(p.bounds_min[0], p.bounds_min[1]), square(p.bounds_max[0], p.bounds_max[1]));
            for x in lo.0..=hi.0 {
                for y in lo.1..=hi.1 {
                    squares.entry((x, y)).or_default().push(k as u32);
                }
            }
        }
        TerrainTess { cells, cell_of, squares, tree, listed: vec![u8::MAX; count], hidden, bits: vec![0; count.div_ceil(32).max(1)], ..default() }
    }

    /// Whether patch `k` is drawn from the 8 × 8 list or the mixed one this
    /// frame, the patches the shadow pass tests
    /// (`bezier_patch_shadow_mask` `0x38C558`).
    pub fn takes_shadows(&self, k: usize) -> bool {
        self.listed.get(k).is_some_and(|&l| l == 2 || l == 3)
    }

    /// Patch `k`'s tessellation this frame.
    pub fn lod(&self, k: usize) -> Lod {
        self.counts.lods.get(&k).copied().unwrap_or(Lod::COARSEST)
    }

    /// [`Self::takes_shadows`] in view `v` (1: split screen's second, by its
    /// own lists).
    pub fn takes_shadows_in(&self, v: usize, k: usize) -> bool {
        match (v, &self.second) {
            (0, _) => self.takes_shadows(k),
            (_, Some(s)) => s.listed.get(k).is_some_and(|&l| l == 2 || l == 3),
            _ => false,
        }
    }

    /// [`Self::lod`] in view `v` (1: by the second view's eye, as its
    /// copies of the cells are tessellated).
    pub fn lod_in(&self, v: usize, k: usize) -> Lod {
        if v == 0 { self.lod(k) } else { self.counts2.lods.get(&k).copied().unwrap_or(Lod::COARSEST) }
    }

    /// Gives the cell drawn with `mesh` its copy for the second view, `copy`
    /// (as the cell's mesh is now); whether there is such a cell.
    /// Gives the cell drawn with `mesh` its copy for the second view: a
    /// mesh of its own, built afresh from the patches (the cells' meshes
    /// live in the render world alone), at the coarsest counts until the
    /// second view's eye chooses its own. The copy's mesh, or none without
    /// such a cell.
    pub(crate) fn make_copy(&mut self, mesh: AssetId<Mesh>, terrain: &crate::fx::trail::Terrain, meshes: &mut Assets<Mesh>) -> Option<Handle<Mesh>> {
        let cell = self.cells.iter_mut().find(|c| c.mesh.id() == mesh)?;
        let (m, _) = cell_mesh(cell.patches.iter().filter_map(|&k| Some((k, terrain.0.patch(k)?, Lod::COARSEST))), cell.normals, &FineCache::default());
        let copy = meshes.add(m);
        cell.copy = Some((copy.clone(), Vec::new()));
        self.counts2.eye = None;
        Some(copy)
    }
}

/// The terrain materials' `hidden` buffer for `patches` patches, every bit
/// clear.
pub(crate) fn hidden_buffer(patches: usize) -> ShaderBuffer {
    ShaderBuffer::new(&vec![0_u8; patches.div_ceil(32).max(1) * 4], RenderAssetUsages::default())
}

/// A terrain cell's mesh: `patches` (index and patch) at their counts (the
/// `fine-terrain` mod's from `fine`), each vertex carrying its patch's
/// index ([`crate::render::gs::ATTRIBUTE_PATCH`]), and its vertex count.
pub(crate) fn cell_mesh<'a>(patches: impl IntoIterator<Item = (usize, &'a Patch, Lod)>, normals: bool, fine: &FineCache) -> (Mesh, usize) {
    let mut m = MeshData::default();
    let mut owner = Vec::new();
    for (k, p, lod) in patches {
        fine.append(&mut m, k, p, lod, normals);
        owner.resize(m.positions.len(), k as u32);
    }
    let n = m.positions.len();
    let mut out = terrain_mesh(m, normals);
    out.insert_attribute(crate::render::gs::ATTRIBUTE_PATCH, owner);
    (out, n)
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

/// This frame's counts for the patches near each view's camera, and every
/// cell whose patches' counts differ from its mesh's built again: the first
/// view's cells, and in split screen the second's copies by its own eye
/// (`patch_lod_begin` runs in each view's draw).
fn retessellate(
    cameras: Query<&GlobalTransform, crate::views::MainView>,
    second: Query<(&Camera, &GlobalTransform), With<crate::views::SecondView>>,
    terrain: Option<Res<crate::fx::trail::Terrain>>,
    tess: Option<ResMut<TerrainTess>>,
    args: Res<crate::Args>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(terrain), Some(mut tess)) = (terrain, tess) else { return };
    // The `fine-terrain` mod: the game's counts scaled near the camera.
    let fine = crate::mods::on(&args, crate::mods::Mod::FineTerrain).then(|| FineTerrain::of(&args.mod_options));
    // The `far-detail` mod: the game's distances scaled.
    let far = far_detail(&args);
    let TerrainTess { cells, cell_of, squares, counts, counts2, fine: cache, .. } = &mut *tess;
    let started = std::time::Instant::now();
    let mut built = 0;
    if let Some(eye) = cameras.iter().next().map(eye) {
        built += tessellate(&terrain, cells, cell_of, squares, counts, eye, fine, far, false, cache, &mut meshes);
    }
    if let Some(eye) = second.iter().find(|(c, _)| c.is_active).map(|(_, g)| eye(g))
        && cells.iter().any(|c| c.copy.is_some())
    {
        built += tessellate(&terrain, cells, cell_of, squares, counts2, eye, fine, far, true, cache, &mut meshes);
    }
    // The cache keeps the patches the views draw now.
    if built > 0 && !cache.0.is_empty() {
        cache.0.retain(|&(k, lod, _), _| counts.lods.get(&k) == Some(&lod) || counts2.lods.get(&k) == Some(&lod));
    }
    if built > 0 && std::env::var_os("SSX3_TESS").is_some() {
        let vertices: usize = cache.0.values().map(|m| m.positions.len()).sum();
        info!("terrain tessellation: {built} cells built, {} fine patches ({vertices} vertices) cached, {:.3} ms", cache.0.len(), started.elapsed().as_secs_f64() * 1000.0);
    }
}

/// One view's counts from `eye` (with `fine`, the `fine-terrain` mod's),
/// its cells (or with `copies` their copies) built again where they
/// changed; how many were.
#[allow(clippy::too_many_arguments)]
fn tessellate(
    terrain: &crate::fx::trail::Terrain,
    cells: &mut [Cell],
    cell_of: &[u32],
    squares: &HashMap<(i32, i32), Vec<u32>>,
    counts: &mut Counts,
    eye: [f32; 3],
    fine: Option<FineTerrain>,
    far: Option<FarDetail>,
    copies: bool,
    cache: &mut FineCache,
    meshes: &mut Assets<Mesh>,
) -> usize {
    if counts.eye == Some(eye) && counts.fine == fine && counts.far == far {
        return 0;
    }
    counts.eye = Some(eye);
    counts.fine = fine;
    counts.far = far;
    // How far across the ground a patch's box may lie and still have an
    // edge finer than 4: an edge gets 6 when its corners' squared distances
    // add up to at most near² + far², so one corner within that root
    // (153 m). A metre spare. The mod's fade may reach farther.
    // The `far-detail` mod's seam: the manager's distances scaled.
    let (near, far_lod) = far.map_or((LOD_NEAR, LOD_FAR), |f| f.near_far());
    let reach = (near * near + far_lod * far_lod).sqrt().max(fine.map_or(0.0, |f| f.reach())) + 100.0;
    let Counts { lods, active, .. } = counts;
    lods.clear();
    let mut touched = std::mem::take(active);
    let (lo, hi) = (square(eye[0] - reach, eye[1] - reach), square(eye[0] + reach, eye[1] + reach));
    for x in lo.0..=hi.0 {
        for y in lo.1..=hi.1 {
            for &k in squares.get(&(x, y)).into_iter().flatten() {
                let k = k as usize;
                let Some(p) = terrain.0.patch(k) else { continue };
                let mut lod = far.map_or_else(|| Lod::of(p, eye), |f| f.lod(p, eye));
                // The mod's seam: the game's choice, scaled near the eye.
                if let Some(f) = fine {
                    lod = f.lod(p, lod, eye);
                }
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
    let mut built_count = 0;
    for c in touched {
        let cell = &mut cells[c];
        let finer: Vec<(usize, Lod)> = cell.patches.iter().filter_map(|&k| lods.get(&k).map(|&l| (k, l))).collect();
        if !finer.is_empty() {
            active.push(c);
        }
        let (mesh, built) = if copies {
            match cell.copy.as_mut() {
                Some((m, b)) => (&*m, b),
                None => continue,
            }
        } else {
            (&cell.mesh, &mut cell.built)
        };
        if finer != *built {
            // The mod's finer patches tessellated once, kept while their
            // counts last.
            for &(k, l) in &finer {
                if fine_terrain::is_fine(l)
                    && let Some(p) = terrain.0.patch(k)
                {
                    cache.0.entry((k, l, cell.normals)).or_insert_with(|| {
                        let mut m = MeshData::default();
                        fine_terrain::tessellate_patch(&mut m, p, l, cell.normals);
                        m
                    });
                }
            }
            let lod = |k: usize| lods.get(&k).copied().unwrap_or(Lod::COARSEST);
            let (m, _) = cell_mesh(cell.patches.iter().filter_map(|&k| Some((k, terrain.0.patch(k)?, lod(k)))), cell.normals, cache);
            let _ = meshes.insert(mesh, m);
            *built = finer;
            built_count += 1;
        }
    }
    built_count
}

/// The `hidden` buffer's bits for `lists` (`words` words): the patches
/// past their list's limit or behind an occluder.
fn hidden_bits(lists: &Lists, words: usize) -> Vec<u32> {
    let mut bits = vec![0_u32; words];
    for &k in lists.over.iter().chain(&lists.occluded) {
        bits[k as usize >> 5] |= 1 << (k & 31);
    }
    bits
}

/// The patch count's words in a `hidden` buffer.
pub(crate) fn hidden_words(tess: &TerrainTess) -> usize {
    tess.bits.len()
}

/// This frame's lists for the view drawn (`crate::render::in_view`'s, with its
/// occluders); the patches they leave out that the view would show go into
/// the terrain materials' `hidden` buffer when they change.
fn file_lists(
    terrain: Option<Res<crate::fx::trail::Terrain>>,
    tess: Option<ResMut<TerrainTess>>,
    view: Res<crate::render::in_view::ViewOccluders>,
    stream: Option<Res<crate::world::stream::WorldStream>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    args: Res<crate::Args>,
) {
    let (Some(terrain), Some(mut tess)) = (terrain, tess) else { return };
    let tess = &mut *tess;
    for f in tess.lists.lists.iter().flatten() {
        tess.listed[f.patch as usize] = u8::MAX;
    }
    let Some(v) = view.1 else {
        tess.lists = Lists::default();
        return;
    };
    let started = std::time::Instant::now();
    // The lists in the order the patch blocks arrived: each page's patches
    // inserted at the heads as its blocks come in (`chunkresolve_block_loaded`
    // `0x3AA9B8`), the last page's first, a page's own in file order (so
    // its last first). A page gone is no longer drawn, so its place in a
    // list doesn't matter.
    if let Some(s) = stream.as_ref() {
        let cache = &s.streaming.cache;
        if tess.ordered != Some(cache.changes()) {
            tess.ordered = Some(cache.changes());
            let patches = &terrain.0;
            tess.tree.order_lists_by(|&k| (patches.patch(k as usize).map_or(0, |p| cache.arrived(p.stream.1)), k));
        }
    }
    let drawn = |p: &Patch| stream.as_ref().is_none_or(|s| s.streaming.cache.patch_drawn(p.stream.0, p.stream.1));
    // The `far-detail` mod's seam: the counts at its distances, the
    // limits grown with them.
    let far = far_detail(&args);
    let file = |v: &ssx3_fx::view::View, o: &ssx3_fx::occluder::Occluders| match far {
        None => patch_lists::file(&tess.tree, |k| terrain.0.patch(k as usize), drawn, v, o),
        Some(f) => patch_lists::file_with(&tess.tree, |k| terrain.0.patch(k as usize), drawn, v, o, |p| f.lod(p, v.eye.to_array()), f.limits(patch_lists::LIMITS)),
    };
    tess.lists = file(&v, &view.0);
    // The second view's, filed for its own camera into its copies' buffer.
    let words = tess.bits.len();
    if let (Some(second), Some((o, v2))) = (tess.second.as_mut(), view.2.as_ref()) {
        second.lists = file(v2, o);
        second.listed.clear();
        second.listed.resize(tess.listed.len(), u8::MAX);
        for (l, list) in second.lists.lists.iter().enumerate() {
            for f in list {
                second.listed[f.patch as usize] = l as u8;
            }
        }
        let bits = hidden_bits(&second.lists, words);
        if bits != second.bits {
            if let Some(mut buffer) = buffers.get_mut(&second.hidden) {
                buffer.data = Some(bits.iter().flat_map(|b| b.to_le_bytes()).collect());
            }
            second.bits = bits;
        }
    }
    for (l, list) in tess.lists.lists.iter().enumerate() {
        for f in list {
            tess.listed[f.patch as usize] = l as u8;
        }
    }
    let bits = hidden_bits(&tess.lists, tess.bits.len());
    if bits != tess.bits {
        if let Some(mut buffer) = buffers.get_mut(&tess.hidden) {
            buffer.data = Some(bits.iter().flat_map(|b| b.to_le_bytes()).collect());
        }
        tess.bits = bits;
    }
    if std::env::var_os("SSX3_LISTS").is_some() {
        let n = tess.lists.offered;
        info!("terrain lists: offered {} {} {} {}, over {}, occluded {}, {:.3} ms", n[0], n[1], n[2], n[3], tess.lists.over.len(), tess.lists.occluded.len(), started.elapsed().as_secs_f64() * 1000.0);
    }
}

/// The `far-detail` mod's settings, when it's on.
pub(crate) fn far_detail(args: &crate::Args) -> Option<FarDetail> {
    crate::mods::on(args, crate::mods::Mod::FarDetail).then(|| FarDetail::of(&args.mod_options))
}
