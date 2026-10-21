//! Collision geometry for riding: the terrain and the models' collision hulls
//! as one triangle soup, binned on a horizontal grid. Game space throughout:
//! centimetres, Z up.
//!
//! Every triangle is two-sided: hits and contacts report the normal facing the
//! query, since about 9% of the patches face down by their own orientation.
//! Sphere trees (collision kind 3: crash bags, collectables, air gates) sit
//! beside the triangles: contacts and touches meet them, rays don't.

use glam::{Mat4, UVec2, Vec2, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::Arc;

use crate::spheretree::{Placed, TreeHit};

use ssx3_formats::world::model::{Instance, ObjectId};
use ssx3_formats::world::script::{Part, Scripts};
use ssx3_formats::world::{World, names, patch::Patch};

use crate::rail::Rails;

pub mod exact;
mod near;
pub use near::{NearSet, PatchCache, rider_bounds};

/// Interpolate the vertex normals across the triangle (terrain); otherwise use the face normal.
pub const SMOOTH: u8 = 1;
/// From a model's collision hull (`.ssb` kind 12) rather than the terrain.
pub const HULL: u8 = 2;
/// A trigger volume the rider passes through (streaming, race state, backcountry).
pub const TRIGGER: u8 = 4;
/// A reset plane: touching it puts the rider back on the course.
pub const RESET: u8 = 8;
/// Touching it fires its instance's event 2 (part flag bit 1, the instance's
/// 0x2000 clear; `docs/code/scripts.md`, *Contact*).
pub const TOUCH: u8 = 16;
/// Its instance's collision is off for now (the scripts hid it:
/// [`CollisionWorld::set_off`]).
pub const OFF: u8 = 32;
/// Triangles the board collides with: everything but triggers, reset planes
/// and what is off.
/// An instance part without a tag: the world's queries (instances in mode 2,
/// `instance_query` `0x334350`) skip it, and only the rider's own contact
/// meets it (mode 1, `rider_instance_contact`, [`CollisionWorld::instance_hits`])
/// and the landing search again ([`CollisionWorld::raycast_all_instances`]).
pub const OBJECT: u8 = 128;
const NOT_SOLID: u8 = TRIGGER | RESET | OFF | OBJECT;
/// Its instance is posed elsewhere ([`CollisionWorld::set_pose`]): left out
/// of the grid's queries, tested where its object is now.
const MOVED: u8 = 64;

/// What a collision hull is for, from its name (`docs/formats/world.md` §9).
/// The instance entries' part flags say what is solid (a trigger's parts are
/// touch only), but not which touches reset the rider; the names are
/// consistent: `Reset_Plane`, `resetplane`, `Load`/`Unload`, `RaceRideState`,
/// `startmode`, `endmode`, `bcvolume`.
pub fn hull_role(name: &str) -> u8 {
    let n = name.to_ascii_lowercase();
    let base = n.split("_collidemodel").next().unwrap_or(&n);
    if base.contains("reset_plane") || base.contains("resetplane") {
        RESET
    } else if ["_load_", "_unload_", "ridestate", "startmode", "endmode", "volume"].iter().any(|k| base.contains(k)) {
        TRIGGER
    } else {
        0
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Tri {
    pub v: [u32; 3],
    /// For terrain, the patch's surface type (the low half of header word 2,
    /// `docs/formats/world.md` §4); 0 for hulls.
    pub surface: u16,
    pub flags: u8,
    pub location: u8,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Hit {
    /// Distance along the ray.
    pub t: f32,
    pub point: Vec3,
    /// Unit normal facing the ray's origin; interpolated on terrain.
    pub normal: Vec3,
    /// Unit face normal facing the ray's origin.
    pub face_normal: Vec3,
    /// Unit face normal on the triangle's outward side (terrain: du × dv,
    /// up on the snow; hulls: outward), whichever side the ray came from.
    pub outward: Vec3,
    pub tri: u32,
    /// Which of its instance's places it was met at: 0 the instance's own,
    /// k a MultiSplineModifier's copy k ([`CollisionWorld::set_poses`]).
    pub copy: u8,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Contact {
    /// The closest point of the triangle to the sphere's centre.
    pub point: Vec3,
    /// Unit vector from `point` towards the centre.
    pub normal: Vec3,
    pub depth: f32,
    /// The triangle, or past the last one a sphere tree (tree k is
    /// `tris.len() + k`); [`CollisionWorld::source`] and
    /// [`CollisionWorld::flags`] take either.
    pub tri: u32,
    /// Which of its instance's places it was met at ([`Hit::copy`]).
    pub copy: u8,
    /// The hit's object's velocity at the point (the hit's `+0x20`): zero
    /// until a query asks the object ([`CollisionWorld::motion`]).
    pub vel: Vec3,
}

impl Contact {
    pub fn new(point: Vec3, normal: Vec3, depth: f32, tri: u32) -> Self {
        Contact { point, normal, depth, tri, copy: 0, vel: Vec3::ZERO }
    }
}

/// Collects triangles, then bins them with [`Builder::build`].
#[derive(Default)]
pub struct Builder {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    tris: Vec<Tri>,
    sources: Vec<(u32, Source)>,
    sided: Vec<bool>,
    rests: Vec<Mat4>,
    locals: Vec<Option<Arc<exact::LocalMesh>>>,
    trees: Vec<Tree>,
    groups: Vec<u32>,
    patches: Vec<(u32, Patch)>,
    patch_grids: Vec<near::PatchGrid>,
    parts: HashMap<(ObjectId, u8), Body>,
}

/// An instance part's record as the rider's push reads it
/// (`rider_instance_push`, `0x1057B8`): its mass (1e30 on most solid parts;
/// 0 only bumps the rider) and its bounce (0–1).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Body {
    pub mass: f32,
    pub bounce: f32,
    /// Its triangles' flags as built ([`OBJECT`], [`TOUCH`], …).
    pub flags: u8,
    /// Its instance's flag 0x2000: the rider's contact makes no impact
    /// sound on it (nor a touch).
    pub quiet: bool,
}

/// A sphere tree an instance part placed: where it was built and is now,
/// and its flags ([`HULL`] and the rest, as a hull's triangles have).
#[derive(Debug, Clone)]
struct Tree {
    source: Source,
    placed: Placed,
    rest: Mat4,
    flags: u8,
    /// A model's own part as the rider's contact meets it: its box in the
    /// object's space (`ridertree_box`), in place of a tree.
    boxed: Option<(Vec3, Vec3)>,
    /// The box's bounding sphere in the world, where it's placed now.
    reach: (Vec3, f32),
}

impl Tree {
    fn place(&mut self, matrix: Mat4) {
        self.placed.matrix = matrix;
        if let Some((lo, hi)) = self.boxed {
            self.reach = (matrix.transform_point3((lo + hi) * 0.5), (hi - lo).length() * 0.5 * matrix.x_axis.truncate().length());
        }
    }
}

/// Where a hull triangle came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct Source {
    pub instance: ObjectId,
    /// The model object (the entry's part).
    pub part: u8,
    /// The collision block, for hulls (else the model's own mesh).
    pub block: Option<ObjectId>,
}

impl Builder {
    /// Adds a mesh. `normals`, if given, are per vertex and mark the triangles
    /// [`SMOOTH`]. Degenerate triangles are dropped.
    pub fn add_mesh(&mut self, positions: &[Vec3], normals: Option<&[Vec3]>, triangles: impl IntoIterator<Item = [u32; 3]>, surface: u16, location: u8, flags: u8) {
        self.add_mesh_kept(positions, normals, triangles, surface, location, flags);
    }

    /// [`Self::add_mesh`], returning the index among `triangles` of each
    /// triangle kept.
    fn add_mesh_kept(&mut self, positions: &[Vec3], normals: Option<&[Vec3]>, triangles: impl IntoIterator<Item = [u32; 3]>, surface: u16, location: u8, flags: u8) -> Vec<u32> {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(positions);
        match normals {
            Some(n) => self.normals.extend(n.iter().map(|n| n.normalize_or_zero())),
            None => self.normals.extend(std::iter::repeat_n(Vec3::ZERO, positions.len())),
        }
        let flags = flags | if normals.is_some() { SMOOTH } else { 0 };
        let mut kept = Vec::new();
        for (k, t) in triangles.into_iter().enumerate() {
            let [a, b, c] = t.map(|k| positions[k as usize]);
            if (b - a).cross(c - a).length_squared() > 1e-6 {
                self.tris.push(Tri { v: t.map(|k| base + k), surface, flags, location });
                kept.push(k as u32);
            }
        }
        kept
    }

    /// Marks the triangles added from now on as coming from `source`,
    /// placed by `rest` (object space to world).
    pub fn source(&mut self, source: Source, rest: Mat4) {
        self.sources.push((self.tris.len() as u32, source));
        self.sided.push(false);
        self.rests.push(rest);
        self.locals.push(None);
        self.group();
    }

    /// Marks the last source's triangles two-sided for the rider's sphere
    /// tree (its model object's mesh flag bit 0: `instance_query` asks
    /// `mesh_query` for the class's two-sided test, `0x32A4F0`).
    pub fn two_sided(&mut self) {
        if let Some(s) = self.sided.last_mut() {
            *s = true;
        }
    }

    /// Starts a group: the triangles added from now on are tested together,
    /// in order, the first hit counting (a patch's grid, `patch_segment_hit`
    /// `0x32B1A8`; an instance part's mesh). Patches and sources start one.
    pub fn group(&mut self) {
        self.groups.push(self.tris.len() as u32);
    }

    /// An untagged part's record ([`Body`]), as [`add_instance`] keeps it.
    pub fn body(&mut self, instance: ObjectId, part: u8, body: Body) {
        self.parts.insert((instance, part), body);
    }

    /// Adds a sphere tree for an instance part, placed by `matrix` (its
    /// object's space to world).
    pub fn add_tree(&mut self, source: Source, tree: Arc<ssx3_formats::world::collision::SphereTree>, matrix: Mat4, flags: u8) {
        self.trees.push(Tree { source, placed: Placed { tree, matrix }, rest: matrix, flags: flags | HULL, boxed: None, reach: (Vec3::ZERO, 0.0) });
    }

    /// Adds a model object's box (min, max in its space) for an instance's
    /// untagged part of the model's own collision, placed by `matrix`: the
    /// rider's contact meets the part as that box (`instance_query`, kind 2:
    /// the query's own test, the rider tree's `ridertree_box`).
    pub fn add_box(&mut self, source: Source, lo: Vec3, hi: Vec3, matrix: Mat4, flags: u8) {
        let placed = Placed { tree: Arc::new(ssx3_formats::world::collision::SphereTree::default()), matrix };
        let mut t = Tree { source, placed, rest: matrix, flags: flags | HULL, boxed: Some((lo, hi)), reach: (Vec3::ZERO, 0.0) };
        t.place(matrix);
        self.trees.push(t);
    }

    /// Bins the triangles on a grid of `cell`-sized squares (cm) in the XY plane.
    pub fn build(self, cell: f32) -> CollisionWorld {
        let Builder { positions, normals, tris, sources, sided, rests, locals, trees, mut groups, patches, patch_grids, parts } = self;
        groups.dedup();
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for p in &positions {
            lo = lo.min(p.truncate());
            hi = hi.max(p.truncate());
        }
        if tris.is_empty() {
            (lo, hi) = (Vec2::ZERO, Vec2::ZERO);
        }
        let nx = (((hi.x - lo.x) / cell).floor() as i32 + 1).max(1);
        let ny = (((hi.y - lo.y) / cell).floor() as i32 + 1).max(1);
        let mut grid = Grid { origin: lo, cell, nx, ny, start: vec![0; (nx * ny) as usize + 1], items: Vec::new() };
        let spans: Vec<_> = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.v.map(|k| positions[k as usize].truncate());
                grid.cells(a.min(b).min(c), a.max(b).max(c))
            })
            .collect();
        // Count, then fill (compressed rows).
        let mut counts = vec![0u32; (nx * ny) as usize];
        for &(x0, y0, x1, y1) in &spans {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    counts[(y * nx + x) as usize] += 1;
                }
            }
        }
        let mut total = 0u32;
        for (i, c) in counts.iter().enumerate() {
            grid.start[i] = total;
            total += c;
        }
        grid.start[(nx * ny) as usize] = total;
        grid.items = vec![0; total as usize];
        let mut fill = grid.start.clone();
        for (i, &(x0, y0, x1, y1)) in spans.iter().enumerate() {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let c = (y * nx + x) as usize;
                    grid.items[fill[c] as usize] = i as u32;
                    fill[c] += 1;
                }
            }
        }
        let mut by_instance: HashMap<ObjectId, Vec<usize>> = HashMap::new();
        let mut bounds = Vec::with_capacity(sources.len());
        for (k, (first, src)) in sources.iter().enumerate() {
            let end = sources.get(k + 1).map_or(tris.len() as u32, |n| n.0);
            by_instance.entry(src.instance).or_default().push(k);
            let points = || tris[*first as usize..end as usize].iter().flat_map(|t| t.v).map(|v| positions[v as usize]);
            let (lo, hi) = points().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
            let centre = (lo + hi) * 0.5;
            bounds.push((centre, points().map(|p| p.distance(centre)).fold(0.0, f32::max)));
        }
        let mut trees_by_instance: HashMap<ObjectId, Vec<usize>> = HashMap::new();
        let mut box_grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (k, t) in trees.iter().enumerate() {
            trees_by_instance.entry(t.source.instance).or_default().push(k);
            if t.boxed.is_some() {
                let (c, r) = t.reach;
                for cell in box_cells(c, r) {
                    box_grid.entry(cell).or_default().push(k as u32);
                }
            }
        }
        let patch_bins = near::patch_bins(&patches);
        CollisionWorld {
            positions,
            normals,
            tris,
            sources,
            sided,
            rests,
            locals,
            bounds,
            by_instance,
            moving: HashMap::new(),
            trees,
            trees_by_instance,
            box_grid,
            moved_boxes: Default::default(),
            groups,
            grid,
            patches,
            patch_grids,
            patch_bins,
            instance_bins: Default::default(),
            off: Default::default(),
            removals: 0,
            spline_tree: Default::default(),
            parts,
            boxes: Default::default(),
            rolling: Default::default(),
            static_boxes: Default::default(),
            gates: HashMap::new(),
            refiled: Default::default(),
            refilings: 0,
            motions: HashMap::new(),
            rails: Rails::default(),
            stalls: Rails::default(),
            sections: Vec::new(),
            absent: 0,
            inactive: 0,
            streamed: None,
            filed: 0,
            arrivals: (0..64).collect(),
            instance_rank: Default::default(),
            built: None,
            journal: Journal::default(),
        }
    }
}

struct Grid {
    origin: Vec2,
    cell: f32,
    nx: i32,
    ny: i32,
    /// `items[start[c]..start[c + 1]]` are the triangles touching cell `c`.
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    /// The cell range `(x0, y0, x1, y1)` covering a box, clamped to the grid.
    fn cells(&self, lo: Vec2, hi: Vec2) -> (i32, i32, i32, i32) {
        let ix = |x: f32| (((x - self.origin.x) / self.cell).floor() as i32).clamp(0, self.nx - 1);
        let iy = |y: f32| (((y - self.origin.y) / self.cell).floor() as i32).clamp(0, self.ny - 1);
        (ix(lo.x), iy(lo.y), ix(hi.x), iy(hi.y))
    }

    fn for_each(&self, lo: Vec2, hi: Vec2, mut f: impl FnMut(u32)) {
        let (x0, y0, x1, y1) = self.cells(lo, hi);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = (y * self.nx + x) as usize;
                for &t in &self.items[self.start[c] as usize..self.start[c + 1] as usize] {
                    f(t);
                }
            }
        }
    }
}

pub struct CollisionWorld {
    /// The hull triangles and sphere trees the race has changed so far
    /// ([`Journal`]), so a snapshot copies only those.
    journal: Journal,
    /// Each terrain patch and its grid's first vertex ([`add_patch`]), in
    /// vertex order: what [`CollisionWorld::on_surface`] refines hits on.
    patches: Vec<(u32, Patch)>,
    /// Per patch, its triangles ([`near::PatchGrid`]).
    patch_grids: Vec<near::PatchGrid>,
    /// The patches by their boxes, and the instances that collide by their
    /// boxes as placed, binned for gathering the riders' near sets
    /// ([`near::NEAR_CELL`] squares).
    patch_bins: HashMap<(i32, i32), Vec<u32>>,
    /// Set as the world is built ([`CollisionWorld::set_static_box`]):
    /// shared by the copies (a replay's keyframes) until changed.
    instance_bins: Arc<HashMap<(i32, i32), Vec<ObjectId>>>,
    /// The instances whose collision the scripts turned off
    /// ([`CollisionWorld::set_off`]).
    off: std::collections::HashSet<ObjectId>,
    /// How many objects have left the octree (its `+0xA0`,
    /// [`CollisionWorld::note_removal`]).
    removals: u32,
    /// The splines' segments as the loader files them in the octree's third
    /// list, each by its box ([`from_world`]): what a near set's splines
    /// are gathered from ([`near::NearSet::has_spline`]).
    spline_tree: ssx3_fx::octree::Octree<near::SplineSegment>,
    pub positions: Vec<Vec3>,
    /// Per vertex; zero where the triangles are not [`SMOOTH`].
    pub normals: Vec<Vec3>,
    pub tris: Vec<Tri>,
    /// `(first triangle, source)`, in triangle order, for hull triangles,
    /// and per source whether the rider's tree meets it two-sided
    /// ([`Builder::two_sided`]).
    sources: Vec<(u32, Source)>,
    sided: Vec<bool>,
    /// Per source: the matrix that placed its triangles, and a sphere round
    /// them.
    rests: Vec<Mat4>,
    /// Per source, its mesh as the game holds it, where the port has it
    /// (an instance's collision block mesh): what the rider's tree meets
    /// in the game's arithmetic ([`exact`]).
    locals: Vec<Option<Arc<exact::LocalMesh>>>,
    bounds: Vec<(Vec3, f32)>,
    /// Each instance's sources.
    by_instance: HashMap<ObjectId, Vec<usize>>,
    /// The instances posed elsewhere, by part.
    moving: HashMap<ObjectId, Vec<Moved>>,
    /// The sphere trees, and each instance's.
    trees: Vec<Tree>,
    /// Each location's section (`ssx3_formats::world::sections`, the
    /// records `0x441D68`), by location, from the stream index's names;
    /// empty without them ([`CollisionWorld::section`]).
    pub sections: Vec<u8>,
    trees_by_instance: HashMap<ObjectId, Vec<usize>>,
    /// The box parts by where they were built ([`BOX_CELL`] squares), and
    /// those posed elsewhere since, which every query looks at.
    box_grid: HashMap<(i32, i32), Vec<u32>>,
    moved_boxes: std::collections::BTreeSet<u32>,
    /// Where each group of triangles starts ([`Builder::group`]).
    groups: Vec<u32>,
    grid: Grid,
    /// The rails to grind (none unless set, as [`from_world`] does).
    pub rails: Rails,
    /// The stall spots (`crate::stall`), likewise.
    pub stalls: Rails,
    /// The untagged instance parts' records, by instance and part.
    parts: HashMap<(ObjectId, u8), Body>,
    /// The instances whose object takes the rider's query over with a box
    /// ([`CollisionWorld::set_query_box`]), its corners.
    boxes: std::collections::BTreeMap<ObjectId, (Vec3, Vec3)>,
    /// The instances whose object moves, as the rider's push asks it
    /// ([`CollisionWorld::set_rolling`]).
    rolling: std::collections::HashSet<ObjectId>,
    /// Each instance's box in the world as placed (its `+0x60`), and the
    /// box each posed instance's parts are met through
    /// ([`CollisionWorld::set_gate`]).
    static_boxes: Arc<HashMap<ObjectId, (Vec3, Vec3)>>,
    gates: HashMap<ObjectId, Gate>,
    /// The instances a modifier has moved to another cell of the octree
    /// (`octree_move` `0x328CA8`, from `wrapper_moving_bounds` `0x356378`):
    /// when, as the latest arrival then and the count of such moves, which
    /// put the entry at the head of its new cell's list
    /// ([`CollisionWorld::set_gate`]).
    refiled: std::collections::BTreeMap<ObjectId, (u64, u64)>,
    /// The moves so far ([`Self::refiled`]).
    refilings: u64,
    /// What each moving instance's object answers the motion query with
    /// (`+0x154`), kept by the scripts each tick
    /// ([`CollisionWorld::set_motion`]).
    motions: HashMap<ObjectId, ssx3_script::world::ObjectMotion>,
    /// The locations whose blocks aren't in memory, a bit each: what they
    /// filed has left the octree and the rail grid, so no query meets it
    /// ([`CollisionWorld::set_location`]).
    absent: u64,
    /// The locations not activated, a bit each: their patches lack flag
    /// 0x40, which the near set's queries ask for (`patch_taken`).
    inactive: u64,
    /// What each location files in the octree, for a world built of every
    /// location whose blocks come and go ([`from_world_streamed`]).
    streamed: Option<Arc<Streamed>>,
    /// The locations whose spline segments are in [`Self::spline_tree`]
    /// and whose boxes have grown its roots.
    filed: u64,
    /// When each location's blocks last arrived (`chunkresolve_block_loaded`
    /// `0x3AA9B8` files each block's patches and instances in entry order,
    /// each at the head of its node's lists, so the latest arrival's come
    /// first in a node: [`Self::set_arrival`]); by location index until
    /// told.
    arrivals: Vec<u64>,
    /// Each instance's place in its location's block (the world's list), the
    /// order its block files them in.
    instance_rank: Arc<HashMap<ObjectId, u32>>,
    /// The instances' bins and boxes as the race began
    /// ([`CollisionWorld::mark_built`]): what the wire form of a snapshot
    /// writes the race's changes to them against ([`wire_base`]).
    built: Option<(Arc<Bins>, Arc<Boxes>)>,
}

/// Per location, what its blocks file in the world's one octree: every box
/// (`ssx3_fx::octree::world_boxes_by_location`, which grow the roots), the
/// spline segments with their boxes, and how many objects leave the octree
/// when it goes (kinds 1, 3, 5, 6, 7 and 8, each counted by
/// `chunkresolve_block_unloaded` `0x3AAFE8` before `octree_remove`).
#[derive(Default)]
struct Streamed {
    boxes: Vec<Vec<(Vec3, Vec3)>>,
    segments: Vec<Vec<(Vec3, Vec3, near::SplineSegment)>>,
    objects: Vec<u32>,
}

/// The box a query must cross to meet a posed instance's parts, as
/// `instance_list_query` (`0x333F20`) tests it before its parts.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Gate {
    /// Flag 0x20 kept (posed by an AnimObject or AnimTeeter alone): its box
    /// as placed (`+0x60`–`+0x74`).
    Placed,
    /// Flag 0x40 (an object with a motion modifier): the object's moving
    /// bounds (`+0x164`/`+0x16C`), then each of a MultiSplineModifier's
    /// copies' own box (flag 0x20, its `+0x60` written at each move).
    Moving(Vec<(Vec3, Vec3)>),
}

/// A part of a posed instance: its triangles, from where they were built to
/// where they are now and back, and its sphere where it is now.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Moved {
    first: u32,
    end: u32,
    /// The copy whose place this is (0 the instance's own).
    copy: u8,
    to_now: Mat4,
    to_built: Mat4,
    centre: Vec3,
    radius: f32,
}

/// What a race changes in the collision world as it runs (the scripts'
/// hiding, posing, boxes, gates and motions, the rails they move or turn
/// off, the octree's removals): a replay's snapshot of it
/// (`ssx3_race::game_replay`; the game's own is its objects', `snapshot_save`
/// `0x26D540`), and an online race's every tick. Only what the race has
/// changed is copied: the triangles' flags and the trees' placings of the
/// instances it has touched so far ([`Journal`]), the rails it moves.
/// A snapshot goes back into the world it was taken from, or into another
/// built alike (another machine's, from the wire form): it names the
/// journal's ranges and trees it holds.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Dynamics {
    /// The flags of the journal's first triangle ranges (`ranges`), in its
    /// order.
    flags: Vec<u8>,
    ranges: Vec<(u32, u32)>,
    /// The placings of the journal's first trees (`tree_ids`), in its order.
    trees: Vec<(Mat4, u8, (Vec3, f32))>,
    tree_ids: Vec<u32>,
    #[serde(serialize_with = "based::bins_out", deserialize_with = "based::bins_in")]
    instance_bins: Arc<HashMap<(i32, i32), Vec<ObjectId>>>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    off: std::collections::HashSet<ObjectId>,
    removals: u32,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    moving: HashMap<ObjectId, Vec<Moved>>,
    moved_boxes: std::collections::BTreeSet<u32>,
    boxes: std::collections::BTreeMap<ObjectId, (Vec3, Vec3)>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    rolling: std::collections::HashSet<ObjectId>,
    #[serde(serialize_with = "based::boxes_out", deserialize_with = "based::boxes_in")]
    static_boxes: Arc<HashMap<ObjectId, (Vec3, Vec3)>>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    gates: HashMap<ObjectId, Gate>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    motions: HashMap<ObjectId, ssx3_script::world::ObjectMotion>,
    rails: crate::rail::RailsSaved,
    stalls: crate::rail::RailsSaved,
    /// The locations absent and not activated (a streamed world's).
    locations: (u64, u64),
    /// When each location last arrived ([`CollisionWorld::set_arrival`]).
    #[serde(default)]
    arrivals: Vec<u64>,
    /// The instances moved to other cells, and the moves so far
    /// ([`CollisionWorld::set_gate`]).
    #[serde(default)]
    refiled: (std::collections::BTreeMap<ObjectId, (u64, u64)>, u64),
}

/// The instances that collide, binned by their boxes as placed.
type Bins = HashMap<(i32, i32), Vec<ObjectId>>;
/// Each instance's box as placed.
type Boxes = HashMap<ObjectId, (Vec3, Vec3)>;

thread_local! {
    static WIRE_BASE: std::cell::RefCell<Option<(Arc<Bins>, Arc<Boxes>)>> = const { std::cell::RefCell::new(None) };
}

/// `f` (a snapshot written or read in its wire form, `ssx3_formats::wire`)
/// with `world`'s instance bins and boxes as the race began
/// ([`CollisionWorld::mark_built`]) as the base its [`Dynamics`] write
/// their changes to: the whole world's bins (2 MB) the same on every
/// machine, a race changes a few.
pub fn wire_base<R>(world: &CollisionWorld, f: impl FnOnce() -> R) -> R {
    let was = WIRE_BASE.with(|b| b.replace(world.built.clone()));
    let r = f();
    WIRE_BASE.with(|b| *b.borrow_mut() = was);
    r
}

/// A map written as its changes to the base's (each key's value, or none:
/// gone), in the keys' order; read back as the base's with them.
mod based {
    use std::collections::{BTreeMap, HashMap};
    use std::hash::Hash;
    use std::sync::Arc;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{Bins, Boxes, WIRE_BASE};

    fn out<K: Ord + Hash + Serialize, V: PartialEq + Serialize, S: Serializer>(m: &Arc<HashMap<K, V>>, base: Option<&Arc<HashMap<K, V>>>, s: S) -> Result<S::Ok, S::Error> {
        let mut changes: BTreeMap<&K, Option<&V>> = BTreeMap::new();
        match base {
            Some(b) if Arc::ptr_eq(b, m) => {}
            Some(b) => {
                changes.extend(m.iter().filter(|(k, v)| b.get(*k) != Some(*v)).map(|(k, v)| (k, Some(v))));
                changes.extend(b.keys().filter(|k| !m.contains_key(*k)).map(|k| (k, None)));
            }
            None => changes.extend(m.iter().map(|(k, v)| (k, Some(v)))),
        }
        changes.serialize(s)
    }

    fn back<'de, K: Ord + Hash + Clone + Deserialize<'de>, V: Clone + Deserialize<'de>, D: Deserializer<'de>>(base: Option<Arc<HashMap<K, V>>>, d: D) -> Result<Arc<HashMap<K, V>>, D::Error> {
        let changes = BTreeMap::<K, Option<V>>::deserialize(d)?;
        let mut m = base.unwrap_or_default();
        if !changes.is_empty() {
            let w = Arc::make_mut(&mut m);
            for (k, v) in changes {
                match v {
                    Some(v) => w.insert(k, v),
                    None => w.remove(&k),
                };
            }
        }
        Ok(m)
    }

    pub(super) fn bins_out<S: Serializer>(m: &Arc<Bins>, s: S) -> Result<S::Ok, S::Error> {
        WIRE_BASE.with(|b| out(m, b.borrow().as_ref().map(|b| &b.0), s))
    }

    pub(super) fn bins_in<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Bins>, D::Error> {
        back(WIRE_BASE.with(|b| b.borrow().as_ref().map(|b| b.0.clone())), d)
    }

    pub(super) fn boxes_out<S: Serializer>(m: &Arc<Boxes>, s: S) -> Result<S::Ok, S::Error> {
        WIRE_BASE.with(|b| out(m, b.borrow().as_ref().map(|b| &b.1), s))
    }

    pub(super) fn boxes_in<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Boxes>, D::Error> {
        back(WIRE_BASE.with(|b| b.borrow().as_ref().map(|b| b.1.clone())), d)
    }
}

/// The hull triangles' flags and the sphere trees' placings a race has
/// changed (posed, hidden: [`CollisionWorld::set_poses`],
/// [`CollisionWorld::clear_pose`], [`CollisionWorld::set_off`]), each as
/// it was before its first change: everything else stays as built, so a
/// snapshot ([`Dynamics`]) keeps these alone and a load puts any touched
/// since back as built. It only grows.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Journal {
    /// Triangle ranges (a source's), in the order first changed, and
    /// their flags as built, concatenated.
    ranges: Vec<(u32, u32)>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    seen: std::collections::HashSet<u32>,
    flags: Vec<u8>,
    /// Trees, likewise.
    trees: Vec<u32>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    trees_seen: std::collections::HashSet<u32>,
    tree_rests: Vec<(Mat4, u8, (Vec3, f32))>,
}

impl CollisionWorld {
    /// A triangle range about to change, in the journal.
    fn touch_tris(&mut self, (a, b): (u32, u32)) {
        if self.journal.seen.insert(a) {
            self.journal.ranges.push((a, b));
            self.journal.flags.extend(self.tris[a as usize..b as usize].iter().map(|t| t.flags));
        }
    }

    /// A tree about to change, in the journal.
    fn touch_tree(&mut self, k: usize) {
        if self.journal.trees_seen.insert(k as u32) {
            let t = &self.trees[k];
            self.journal.trees.push(k as u32);
            self.journal.tree_rests.push((t.placed.matrix, t.flags, t.reach));
        }
    }

    /// The instances' bins and boxes now kept as the race's start, the
    /// base of the wire form of its snapshots ([`wire_base`]): called as
    /// the race begins, the same on every machine.
    pub fn mark_built(&mut self) {
        self.built = Some((self.instance_bins.clone(), self.static_boxes.clone()));
    }

    /// What the race has changed so far ([`Dynamics`]).
    pub fn dynamics(&self) -> Dynamics {
        let mut d = Dynamics::default();
        self.dynamics_into(&mut d);
        d
    }

    /// [`Self::dynamics`] into `d`, its buffers reused.
    pub fn dynamics_into(&self, d: &mut Dynamics) {
        d.flags.clear();
        for &(a, b) in &self.journal.ranges {
            d.flags.extend(self.tris[a as usize..b as usize].iter().map(|t| t.flags));
        }
        d.ranges.clone_from(&self.journal.ranges);
        d.tree_ids.clone_from(&self.journal.trees);
        d.trees.clear();
        d.trees.extend(self.journal.trees.iter().map(|&k| {
            let t = &self.trees[k as usize];
            (t.placed.matrix, t.flags, t.reach)
        }));
        d.instance_bins.clone_from(&self.instance_bins);
        d.off.clone_from(&self.off);
        d.removals = self.removals;
        d.moving.clone_from(&self.moving);
        d.moved_boxes.clone_from(&self.moved_boxes);
        d.boxes.clone_from(&self.boxes);
        d.rolling.clone_from(&self.rolling);
        d.static_boxes.clone_from(&self.static_boxes);
        d.gates.clone_from(&self.gates);
        d.motions.clone_from(&self.motions);
        self.rails.saved_into(&mut d.rails);
        self.stalls.saved_into(&mut d.stalls);
        d.locations = (self.absent, self.inactive);
        d.arrivals.clone_from(&self.arrivals);
        d.refiled = (self.refiled.clone(), self.refilings);
    }

    /// Back as [`Self::dynamics`] took it: from this world, or from another
    /// built alike (another machine's, its journal in another order: what
    /// it touched is put in ours first).
    pub fn set_dynamics(&mut self, d: &Dynamics) {
        let j = &self.journal;
        let ours = d.ranges.len() <= j.ranges.len() && d.tree_ids.len() <= j.trees.len() && j.ranges[..d.ranges.len()] == d.ranges[..] && j.trees[..d.tree_ids.len()] == d.tree_ids[..];
        if !ours {
            let d = self.in_our_order(d);
            return self.set_dynamics(&d);
        }
        let mut at = 0;
        for (i, &(a, b)) in j.ranges.iter().enumerate() {
            let n = (b - a) as usize;
            let from = if i < d.ranges.len() { &d.flags[at..at + n] } else { &j.flags[at..at + n] };
            for (t, &f) in self.tris[a as usize..b as usize].iter_mut().zip(from) {
                t.flags = f;
            }
            at += n;
        }
        for (i, &k) in j.trees.iter().enumerate() {
            let (matrix, flags, reach) = d.trees.get(i).copied().unwrap_or(j.tree_rests[i]);
            let t = &mut self.trees[k as usize];
            (t.placed.matrix, t.flags, t.reach) = (matrix, flags, reach);
        }
        self.instance_bins.clone_from(&d.instance_bins);
        self.off.clone_from(&d.off);
        self.removals = d.removals;
        self.moving.clone_from(&d.moving);
        self.moved_boxes.clone_from(&d.moved_boxes);
        self.boxes.clone_from(&d.boxes);
        self.rolling.clone_from(&d.rolling);
        self.static_boxes.clone_from(&d.static_boxes);
        self.gates.clone_from(&d.gates);
        self.motions.clone_from(&d.motions);
        self.rails.load(&d.rails);
        self.stalls.load(&d.stalls);
        (self.absent, self.inactive) = d.locations;
        if d.arrivals.len() == self.arrivals.len() {
            self.arrivals.clone_from(&d.arrivals);
        }
        (self.refiled, self.refilings) = d.refiled.clone();
    }

    /// Another world's snapshot in this one's journal order: its ranges and
    /// trees journalled here (as built, if not yet), each of ours it lacks
    /// as built.
    fn in_our_order(&mut self, d: &Dynamics) -> Dynamics {
        for &r in &d.ranges {
            self.touch_tris(r);
        }
        for &k in &d.tree_ids {
            self.touch_tree(k as usize);
        }
        let j = &self.journal;
        let mut theirs: HashMap<u32, &[u8]> = HashMap::with_capacity(d.ranges.len());
        let mut at = 0;
        for &(a, b) in &d.ranges {
            let n = (b - a) as usize;
            theirs.insert(a, &d.flags[at..at + n]);
            at += n;
        }
        let trees: HashMap<u32, (Mat4, u8, (Vec3, f32))> = d.tree_ids.iter().copied().zip(d.trees.iter().copied()).collect();
        let mut out = Dynamics { ranges: j.ranges.clone(), tree_ids: j.trees.clone(), ..d.clone() };
        out.flags.clear();
        at = 0;
        for &(a, b) in &j.ranges {
            let n = (b - a) as usize;
            out.flags.extend_from_slice(theirs.get(&a).copied().unwrap_or(&j.flags[at..at + n]));
            at += n;
        }
        out.trees = j.trees.iter().enumerate().map(|(i, k)| trees.get(k).copied().unwrap_or(j.tree_rests[i])).collect();
        out
    }
}

impl CollisionWorld {
    /// A source's triangle range.
    fn range(&self, k: usize) -> (u32, u32) {
        (self.sources[k].0, self.sources.get(k + 1).map_or(self.tris.len() as u32, |n| n.0))
    }

    /// Whether the instance has any collision here.
    pub fn has_instance(&self, instance: ObjectId) -> bool {
        self.by_instance.contains_key(&instance) || self.trees_by_instance.contains_key(&instance)
    }

    /// A triangle's flags, or a sphere tree's (see [`Contact::tri`]).
    pub fn flags(&self, tri: u32) -> u8 {
        match (tri as usize).checked_sub(self.tris.len()) {
            None => self.tris[tri as usize].flags,
            Some(k) => match self.trees.get(k) {
                Some(t) => t.flags,
                None => self.source(tri).map_or(0, |s| self.body(s).flags),
            },
        }
    }

    /// An object that takes the rider's query over with a box (the
    /// MagnetModifier's moving bounds, its place ± the reach: `magnet_query`
    /// `0x357000`), or no longer: the rider's contact then meets that box
    /// in place of the instance's own parts, as part 0
    /// ([`Self::instance_hits`]).
    /// Whether an instance's object moves, as `rider_instance_push` asks it
    /// (its vtable `+0x74`, through a wrapper its motion modifier's
    /// `+0x44`): of the modifiers only the RollerModifier says so (a crash
    /// bag once kicked).
    pub fn set_rolling(&mut self, instance: ObjectId, rolling: bool) {
        if rolling {
            self.rolling.insert(instance);
        } else {
            self.rolling.remove(&instance);
        }
    }

    pub fn is_rolling(&self, instance: ObjectId) -> bool {
        self.rolling.contains(&instance)
    }

    /// An instance's box as placed (its `+0x60`, min and max): what the
    /// world's queries test it by first (flag 0x20), and gather it into the
    /// riders' near sets by ([`CollisionWorld::gather_near`]).
    pub fn set_static_box(&mut self, instance: ObjectId, lo: Vec3, hi: Vec3) {
        let has = self.has_instance(instance);
        let bins = Arc::make_mut(&mut self.instance_bins);
        if let Some((a, b)) = Arc::make_mut(&mut self.static_boxes).insert(instance, (lo, hi)) {
            for cell in near::cells(a, b) {
                if let Some(v) = bins.get_mut(&cell) {
                    v.retain(|&i| i != instance);
                }
            }
        }
        if has {
            for cell in near::cells(lo, hi) {
                bins.entry(cell).or_default().push(instance);
            }
        }
    }

    /// The box a posed instance's parts are met through ([`Gate`]): the
    /// world's queries, the rider's included (`instance_list_query`,
    /// `0x333F20`; `octree_collect_instances`), test it against theirs
    /// (each strictly inside the other's far side on every axis) before
    /// the parts, so a part posed out of it is met only by a query that
    /// crosses it. `None`: met wherever its parts are.
    ///
    /// Moved by a modifier ([`Gate::Moving`]), its entry in the octree
    /// follows the bounds (`wrapper_moving_bounds` `0x356378` → `octree_move`
    /// `0x328CA8`, each tick in group 1's second pass, the objects in their
    /// tick's order): from the cell of the bounds before (at first the
    /// instance's box as placed, `wrapper_place_bounds` `0x356248`) to the
    /// cell of the new, nothing while the cell is the same, else at the
    /// head of the new cell's list, before everything filed there so far.
    pub fn set_gate(&mut self, instance: ObjectId, gate: Option<Gate>) {
        match gate {
            Some(g) => {
                if let Gate::Moving(boxes) = &g
                    && let Some(&(lo, hi)) = boxes.first()
                {
                    let before = match self.gates.get(&instance) {
                        Some(Gate::Moving(b)) => b.first().copied(),
                        _ => self.static_boxes.get(&instance).copied(),
                    };
                    let key = ssx3_fx::octree::key(lo, hi);
                    if before.is_none_or(|(a, b)| ssx3_fx::octree::key(a, b) != key) {
                        self.refilings += 1;
                        let latest = self.arrivals.iter().copied().max().unwrap_or(0);
                        self.refiled.insert(instance, (latest, self.refilings));
                    }
                } else {
                    self.refiled.remove(&instance);
                }
                self.gates.insert(instance, g);
            }
            None => {
                self.gates.remove(&instance);
                self.refiled.remove(&instance);
            }
        }
    }

    /// Whether a query with the box `lo`-`hi` reaches the instance's parts
    /// at its place `copy` (0 its own, k a MultiSplineModifier's copy k).
    fn reaches(&self, instance: ObjectId, copy: u8, lo: Vec3, hi: Vec3) -> bool {
        if self.gone(instance.0) {
            return false;
        }
        let crosses = |(a, b): (Vec3, Vec3)| a.x < hi.x && lo.x < b.x && a.y < hi.y && lo.y < b.y && a.z < hi.z && lo.z < b.z;
        match self.gates.get(&instance) {
            None => true,
            Some(Gate::Placed) => self.static_boxes.get(&instance).is_none_or(|b| crosses(*b)),
            Some(Gate::Moving(boxes)) => boxes.get(usize::from(copy)).is_some_and(|b| crosses(*b)),
        }
    }

    /// The triangles binned in the squares the box `lo`–`hi` covers, but
    /// those of a location whose blocks aren't in memory.
    fn grid_each(&self, lo: Vec2, hi: Vec2, mut f: impl FnMut(u32)) {
        if self.absent == 0 {
            return self.grid.for_each(lo, hi, f);
        }
        self.grid.for_each(lo, hi, |i| {
            if !self.gone(self.tris[i as usize].location) {
                f(i);
            }
        });
    }

    /// Whether a location's blocks aren't in memory
    /// ([`Self::set_location`]).
    pub(crate) fn gone(&self, location: u8) -> bool {
        self.absent >> (location & 63) & 1 != 0
    }

    /// Whether a location isn't activated (its patches without flag 0x40).
    pub(crate) fn inactive(&self, location: u8) -> bool {
        self.inactive >> (location & 63) & 1 != 0
    }

    /// A location's blocks in memory or let go, activated or not (in the
    /// stream's tick, as its zone moves): at load (`chunkresolve_block_loaded`
    /// `0x3AA9B8`) its patches, instances and spline segments are filed in
    /// the octree, growing its roots, and its rails in the grid; at unload
    /// (`chunkresolve_block_unloaded` `0x3AAFE8`) they leave it, each removal
    /// counted ([`Self::removals`]: every near set gathered again), the
    /// roots kept; activated (`zones_location_activate` `0x3A9528`), its
    /// patches take flag 0x40, which the near set's queries ask for. Only a
    /// world built by [`from_world_streamed`] files anything here; any
    /// world leaves the location's content out of every query while it's
    /// gone.
    pub fn set_location(&mut self, location: u8, loaded: bool, active: bool) {
        let bit = 1u64 << (location & 63);
        let was = self.absent & bit == 0;
        if loaded {
            self.absent &= !bit;
        } else {
            self.absent |= bit;
        }
        if loaded && active {
            self.inactive &= !bit;
        } else {
            self.inactive |= bit;
        }
        self.rails.set_location(location, loaded);
        self.stalls.set_location(location, loaded);
        let Some(s) = self.streamed.clone() else { return };
        let l = usize::from(location);
        if loaded && self.filed & bit == 0 {
            // Filed once: the segments a later load files again sit in the
            // same cells, and the roots never shrink.
            self.filed |= bit;
            for &(lo, hi) in s.boxes.get(l).into_iter().flatten() {
                self.spline_tree.make_cell(lo, hi);
            }
            for &(lo, hi, seg) in s.segments.get(l).into_iter().flatten() {
                self.spline_tree.insert(lo, hi, seg);
            }
        }
        if was && !loaded {
            self.removals = self.removals.wrapping_add(s.objects.get(l).copied().unwrap_or(0));
        }
    }

    /// The posed parts a query with the box `lo`-`hi` reaches.
    fn moving_reached(&self, lo: Vec3, hi: Vec3) -> impl Iterator<Item = &Moved> + '_ {
        self.moving.iter().flat_map(move |(id, parts)| parts.iter().filter(move |p| self.reaches(*id, p.copy, lo, hi)))
    }

    /// What an instance's object answers the motion query with this tick
    /// (`None`: a stub's nothing, or no object).
    pub fn set_motion(&mut self, instance: ObjectId, motion: Option<ssx3_script::world::ObjectMotion>) {
        match motion {
            Some(m) => self.motions.insert(instance, m),
            None => self.motions.remove(&instance),
        };
    }

    /// The motion query on a hit (its instance's object's vtable `+0x154`,
    /// [`ssx3_script::world::ObjectMotion::at`]): the velocity at `point`
    /// of the model object the hit names (its `+0x5C`, the part), on the
    /// place it was met at (`copy`); zero for the terrain and for an
    /// instance whose object is still, a stub, or none (the hit's `+0x20`
    /// as the queries leave it).
    pub fn motion(&self, tri: u32, copy: u8, point: Vec3) -> Vec3 {
        let Some(s) = self.source(tri) else { return Vec3::ZERO };
        self.motions.get(&s.instance).map_or(Vec3::ZERO, |m| m.at(i32::from(s.part), usize::from(copy), point))
    }

    /// The motion query on a rail's hit at `point` (cm/s): the object
    /// holding the rail (a RailModifier's: its hit names the instance and
    /// the model object of its parameter 2, `railmod_nearest` `0x35C160`),
    /// asked as [`Self::motion`] asks; zero for a static rail, whose hit
    /// names no instance (`spline_segment_nearest`'s zero). `rail_step`
    /// keeps it at `Rider+0x3D0` and `rider_rail_obstacle` pushes against
    /// it.
    pub fn rail_motion(&self, k: usize, point: Vec3) -> Vec3 {
        match self.rails.owner(k).and_then(|(id, object)| Some((self.motions.get(&id)?, object))) {
            Some((m, object)) => m.at(object, 0, point),
            None => Vec3::ZERO,
        }
    }

    pub fn set_query_box(&mut self, instance: ObjectId, corners: Option<(Vec3, Vec3)>) {
        match corners {
            Some(c) => {
                self.boxes.insert(instance, c);
            }
            None => {
                self.boxes.remove(&instance);
            }
        }
    }

    /// The sphere tree an instance part placed, where it is now.
    pub fn tree(&self, instance: ObjectId, part: u8) -> Option<&Placed> {
        self.trees_by_instance.get(&instance)?.iter().map(|&k| &self.trees[k]).find(|t| t.source.part == part && t.boxed.is_none()).map(|t| &t.placed)
    }

    /// Poses an instance's parts: object k's triangles move with `poses[k]`
    /// (object space to world, as the scripts' objects are; a part with no
    /// pose stays where it was built). Collision follows a moved object in
    /// the game (flag 0x40, `instance_list_query`).
    pub fn set_pose(&mut self, instance: ObjectId, poses: &[Mat4]) {
        self.set_poses(instance, std::slice::from_ref(&poses.to_vec()));
    }

    /// [`Self::set_pose`] at several places at once: the instance's own
    /// pose first, then its copies' (a MultiSplineModifier's, each colliding
    /// as the instance does; hits on them count as the instance's). Sphere
    /// trees follow the first.
    pub fn set_poses(&mut self, instance: ObjectId, sets: &[Vec<Mat4>]) {
        let Some(poses) = sets.first() else { return };
        for k in self.trees_by_instance.get(&instance).cloned().into_iter().flatten() {
            self.touch_tree(k);
            let t = &mut self.trees[k];
            let m = poses.get(t.source.part as usize).copied().unwrap_or(t.rest);
            t.place(m);
            if t.boxed.is_some() {
                if m == t.rest {
                    self.moved_boxes.remove(&(k as u32));
                } else {
                    self.moved_boxes.insert(k as u32);
                }
            }
        }
        let Some(sources) = self.by_instance.get(&instance) else { return };
        let mut parts = Vec::with_capacity(sources.len() * sets.len());
        for (copy, poses) in sets.iter().enumerate() {
            for &k in sources {
                let (first, end) = self.range(k);
                let to_now = poses.get(self.sources[k].1.part as usize).map_or(Mat4::IDENTITY, |p| *p * self.rests[k].inverse());
                let (c, r) = self.bounds[k];
                parts.push(Moved { first, end, copy: copy as u8, to_now, to_built: to_now.inverse(), centre: to_now.transform_point3(c), radius: r });
            }
        }
        if !self.moving.contains_key(&instance) {
            for p in &parts {
                self.touch_tris((p.first, p.end));
                for t in &mut self.tris[p.first as usize..p.end as usize] {
                    t.flags |= MOVED;
                }
            }
        }
        self.moving.insert(instance, parts);
    }

    /// Puts a posed instance back where it was built.
    pub fn clear_pose(&mut self, instance: ObjectId) {
        for k in self.trees_by_instance.get(&instance).cloned().into_iter().flatten() {
            self.touch_tree(k);
            let rest = self.trees[k].rest;
            self.trees[k].place(rest);
            self.moved_boxes.remove(&(k as u32));
        }
        for p in self.moving.remove(&instance).into_iter().flatten() {
            self.touch_tris((p.first, p.end));
            for t in &mut self.tris[p.first as usize..p.end as usize] {
                t.flags &= !MOVED;
            }
        }
    }

    /// Whether the rider's tree meets a hull triangle two-sided
    /// ([`Builder::two_sided`]); terrain never.
    fn two_sided(&self, tri: u32) -> bool {
        if self.tris.get(tri as usize).is_none_or(|t| t.flags & HULL == 0) {
            return false;
        }
        let i = self.sources.partition_point(|&(first, _)| first <= tri);
        i.checked_sub(1).and_then(|k| self.sided.get(k)).copied().unwrap_or(false)
    }

    /// Where a hull triangle (or a sphere tree, or a query box) came from;
    /// `None` for terrain.
    pub fn source(&self, tri: u32) -> Option<Source> {
        if let Some(k) = (tri as usize).checked_sub(self.tris.len()) {
            return match self.trees.get(k) {
                Some(t) => Some(t.source),
                None => self.boxes.keys().nth(k - self.trees.len()).map(|&instance| Source { instance, part: 0, block: None }),
            };
        }
        if self.tris[tri as usize].flags & HULL == 0 {
            return None;
        }
        let i = self.sources.partition_point(|&(first, _)| first <= tri);
        Some(self.sources.get(i.checked_sub(1)?)?.1)
    }

    /// Turns an instance's collision off or back on (Hide, DeadNode: its
    /// flags 0x60 cleared).
    pub fn set_off(&mut self, instance: ObjectId, off: bool) {
        if off {
            self.off.insert(instance);
        } else {
            self.off.remove(&instance);
        }
        for k in self.trees_by_instance.get(&instance).cloned().into_iter().flatten() {
            self.touch_tree(k);
            let t = &mut self.trees[k];
            t.flags = if off { t.flags | OFF } else { t.flags & !OFF };
        }
        let ranges: Vec<(u32, u32)> = self.by_instance.get(&instance).into_iter().flatten().map(|&k| self.range(k)).collect();
        for (a, b) in ranges {
            self.touch_tris((a, b));
            for t in &mut self.tris[a as usize..b as usize] {
                t.flags = if off { t.flags | OFF } else { t.flags & !OFF };
            }
        }
    }

    pub fn corners(&self, tri: u32) -> [Vec3; 3] {
        self.tris[tri as usize].v.map(|k| self.positions[k as usize])
    }

    /// The closest hit of the ray `origin + t·dir`, `0 ≤ t ≤ max_t`; `dir` must be unit length.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_t: f32) -> Option<Hit> {
        let mut out = Vec::new();
        self.ray_hits(origin, dir, max_t, |f| f & NOT_SOLID == 0, &mut out);
        out.into_iter().min_by(|a, b| a.t.total_cmp(&b.t).then(a.tri.cmp(&b.tri)))
    }

    /// The solid hits of a ray, in no order: the grid's, then each posed
    /// part's (the ray taken back to where the part was built, its hits
    /// brought to where it is).
    fn ray_hits(&self, origin: Vec3, dir: Vec3, max_t: f32, keep: impl Fn(u8) -> bool, out: &mut Vec<Hit>) {
        let end = origin + dir * max_t;
        self.grid_each(origin.truncate().min(end.truncate()), origin.truncate().max(end.truncate()), |i| {
            let f = self.tris[i as usize].flags;
            if f & MOVED != 0 || !keep(f) {
                return;
            }
            let [a, b, c] = self.corners(i);
            if let Some((t, u, v)) = ray_triangle(origin, dir, a, b, c)
                && t <= max_t
            {
                out.push(self.hit(origin, dir, t, i, u, v));
            }
        });
        for p in self.moving_reached(origin.min(end), origin.max(end)) {
            if closest_on_segment(p.centre, origin, end).distance(p.centre) > p.radius {
                continue;
            }
            let (o, d) = (p.to_built.transform_point3(origin), p.to_built.transform_vector3(dir));
            for i in p.first..p.end {
                if !keep(self.tris[i as usize].flags) {
                    continue;
                }
                let [a, b, c] = self.corners(i);
                if let Some((t, u, v)) = ray_triangle(o, d, a, b, c)
                    && t <= max_t
                {
                    let h = self.hit(o, d, t, i, u, v);
                    let n = |v: Vec3| p.to_now.transform_vector3(v).normalize_or_zero();
                    out.push(Hit { t, point: origin + dir * t, normal: n(h.normal), face_normal: n(h.face_normal), outward: n(h.outward), tri: i, copy: p.copy });
                }
            }
        }
    }

    /// Every hit of the ray `origin + t·dir`, `0 ≤ t ≤ max_t`, nearest first.
    pub fn raycast_all(&self, origin: Vec3, dir: Vec3, max_t: f32, out: &mut Vec<Hit>) {
        out.clear();
        self.ray_hits(origin, dir, max_t, |f| f & NOT_SOLID == 0, out);
        out.sort_unstable_by(|a, b| a.t.total_cmp(&b.t).then(a.tri.cmp(&b.tri)));
        out.dedup_by_key(|h| (h.tri, h.copy));
    }

    /// [`Self::raycast_all`] against the instances alone, tagged parts and
    /// untagged (`world_query_instances`, `0x3369F8`, in mode 3: the
    /// landing search again, `0x337388`); the terrain not at all.
    pub fn raycast_all_instances(&self, origin: Vec3, dir: Vec3, max_t: f32, out: &mut Vec<Hit>) {
        out.clear();
        self.ray_hits(origin, dir, max_t, |f| f & HULL != 0 && f & (TRIGGER | RESET | OFF) == 0, out);
        out.sort_unstable_by(|a, b| a.t.total_cmp(&b.t).then(a.tri.cmp(&b.tri)));
        out.dedup_by_key(|h| (h.tri, h.copy));
    }

    /// An untagged instance part's record ([`Body`]); none for the terrain
    /// and tagged parts.
    pub fn body(&self, source: Source) -> Body {
        self.parts.get(&(source.instance, source.part)).copied().unwrap_or_default()
    }

    /// The terrain patch a triangle belongs to, if it's terrain.
    fn patch_of(&self, tri: u32) -> Option<&Patch> {
        self.patch_index(tri).map(|k| &self.patches[k as usize].1)
    }

    /// The index of the terrain patch a triangle belongs to, if it's
    /// terrain.
    fn patch_index(&self, tri: u32) -> Option<u32> {
        let tri = self.tris.get(tri as usize)?;
        let k = self.patches.partition_point(|(base, _)| *base <= tri.v[0]).checked_sub(1)?;
        let base = self.patches.get(k)?.0;
        let n = PATCH_CELLS as u32 + 1;
        tri.v.iter().all(|&v| v >= base && v < base + n * n).then_some(k as u32)
    }

    /// How a pick ranks a hit on `tri` among hits at the same distance
    /// (`world_segment_pick`, `0x333D98`, and the ground probe's own loop):
    /// an instance's before a patch's, then the lower id word (the
    /// instance's `+0x78`, the patch's `+0x150`: the location in the low
    /// byte, the id above). Lower ranks first.
    pub fn pick_rank(&self, tri: u32) -> (bool, u32) {
        if let Some(s) = self.source(tri) {
            return (false, s.instance.1 << 8 | u32::from(s.instance.0));
        }
        (true, self.patch_of(tri).map_or(u32::MAX, |p| p.id))
    }

    /// A terrain triangle's patch flags (the high half of the patch's header
    /// word 2, the patch's `+0x0A` as the game keeps it: 1, 3, 9 or 0xB);
    /// 0xFFFF for anything else, as the landing search records an instance
    /// (`predictor_search`, `0x113200`).
    /// A location's section (`0x22E0D0`: the first section record whose
    /// location is `location`, `NONE` (50) with none), which the rider
    /// keeps at `+0x434` (`rider_tick_effects`).
    pub fn section(&self, location: u8) -> u8 {
        self.sections.get(usize::from(location)).copied().unwrap_or(ssx3_formats::world::sections::NONE)
    }

    pub fn patch_flags(&self, tri: u32) -> u16 {
        self.patch_of(tri).map_or(0xFFFF, |p| (p.header[2] >> 16) as u16)
    }

    /// `hit` moved onto the curved patch its triangle stands for, as the
    /// game's ground queries do (query kind 2: the probe, `0x13D1B8`, the
    /// touchdown's contact, `0x13A7B0`, `rider_place` and the tumble's
    /// probe): the patch test (`patch_segment_hit`, `0x32B1A8`) finds the
    /// flat triangle, then the query's refine (`0x32E468`, the query's
    /// method table at `0x48E018` + 0x44) solves for where the ray meets the
    /// Bézier patch itself, from the triangle's (u, v); the hit is that
    /// point, with the patch's own normal (the RAM snapshots' hits lie on
    /// the patch within 0.03 cm, normals within 0.02°). The refine writes
    /// back the point and normal (`sq` through its fifth and sixth
    /// arguments, its last instructions) but not the fraction, whose
    /// pointer, its seventh argument, it drops at its start (`t2` taken for
    /// the query): the hit keeps the flat triangle's distance `t`, which
    /// the picks and the touchdown's "at or above the board" compare. Hits
    /// on anything else are returned as they are. `seg` is the query's
    /// segment (end − start, the query's `+0x70`) from `origin` (its start,
    /// `+0x60`), which the refine solves along; a unit direction serves
    /// but for the last bits.
    pub fn on_surface(&self, hit: &Hit, origin: Vec3, seg: Vec3) -> Hit {
        if let Some((_, _, _, h)) = self.patch_hit(hit, origin, seg) {
            return h;
        }
        // The refine given up (a step past the patch's edge): the flat
        // triangle's point and normal as `segquery_triangle` left them (the
        // stored normal, the point start + d × the fraction).
        match self.segquery_patch(hit.tri, origin, seg) {
            Some((_, point, n)) => {
                let facing = if crate::fpu::dot3(n, seg) > 0.0 { -n } else { n };
                Hit { point, normal: facing, face_normal: facing, outward: n, ..*hit }
            }
            None => *hit,
        }
    }

    /// The patch a terrain hit lies on and the centre of the grid cell its
    /// flat triangle halves, as (u, v) (`patch_segment_hit`: (i + 0.5) / 9
    /// each way): what a query that isn't refined reports (type 1, the
    /// landing predictor's). `None` for anything but a patch.
    fn hit_cell(&self, hit: &Hit) -> Option<(&Patch, Vec2)> {
        let tri = &self.tris[hit.tri as usize];
        if tri.flags & HULL != 0 {
            return None;
        }
        let k = self.patches.partition_point(|(base, _)| *base <= tri.v[0]);
        let (base, patch) = k.checked_sub(1).and_then(|k| self.patches.get(k))?;
        let n = PATCH_CELLS as u32 + 1;
        if tri.v.iter().any(|&v| v < *base || v >= base + n * n) {
            return None;
        }
        let cell = tri.v.iter().map(|&v| UVec2::new((v - base) % n, (v - base) / n)).fold(UVec2::MAX, UVec2::min);
        // i × 0.11111111 + 0.055555556 in the EE's arithmetic
        // (`0x32B460`–`0x32B48C`, gp−0x2DC0, −0x2DBC).
        let centre = |i: u32| crate::fpu::fadd(crate::fpu::mul(i as f32, 0.111_111_11), 0.055_555_556);
        Some((patch, Vec2::new(centre(cell.x), centre(cell.y))))
    }

    /// The patch a terrain hit lies on (its id, `+0x150`) and the (u, v) an
    /// unrefined query reports there, the grid cell's centre
    /// ([`Self::hit_cell`]; the game's (s, t) are (v, u)).
    pub fn patch_cell(&self, hit: &Hit) -> Option<(u32, f32, f32)> {
        self.hit_cell(hit).map(|(patch, c)| (patch.id, c.x, c.y))
    }

    /// A terrain hit moved onto its curved patch along the ray
    /// ([`Self::on_surface`]): the patch's id (`+0x150`, the ground instance
    /// the game keeps at `Rider+0x430`), the (u, v) there (`Patch::eval`'s;
    /// the game's (s, t) at `+0xAAC`, `+0xAB0` are (v, u)) and the hit.
    /// `None` for anything but a patch, or a ray that misses it.
    pub fn patch_hit(&self, hit: &Hit, origin: Vec3, seg: Vec3) -> Option<(u32, f32, f32, Hit)> {
        let (patch, start) = self.hit_cell(hit)?;
        let (u, v, point, outward) = ray_patch(patch, origin, seg, start.x, start.y)?;
        if !outward.is_finite() {
            return None;
        }
        let normal = if outward.dot(seg) > 0.0 { -outward } else { outward };
        // The flat triangle's distance stays: the refine doesn't write the
        // fraction ([`Self::on_surface`]).
        Some((patch.id, u, v, Hit { t: hit.t, point, normal, face_normal: normal, outward, tri: hit.tri, copy: hit.copy }))
    }

    /// A patch triangle's corners in the order `patch_segment_hit`
    /// (`0x32B1A8`) hands them on: the far one's (r+1, c+1), (r+1, c),
    /// (r, c+1), the near one's (r, c+1), (r+1, c), (r, c). `None` for any
    /// other triangle.
    fn patch_corners(&self, tri: u32) -> Option<[Vec3; 3]> {
        self.patch_index(tri)?;
        let [a, b, c] = self.corners(tri);
        Some([b, c, a])
    }

    /// A patch triangle's normal as `patch_segment_hit` makes it on first
    /// use (`0x32B34C`, `0x32B4E8`): (p0 − p1) × (p1 − p2) by `vopmula`/
    /// `vopmsub`, times `vrsqrt` of its squared length; `None` where that
    /// reciprocal passes 10 (a normal under 0.1 long, which the scan passes
    /// over).
    pub fn patch_normal(&self, tri: u32) -> Option<Vec3> {
        use crate::fpu::{cross3, dot3, scale3, sub3, vrsqrt};
        let [p0, p1, p2] = self.patch_corners(tri)?;
        let n = cross3(sub3(p0, p1), sub3(p1, p2));
        let q = vrsqrt(dot3(n, n));
        (q <= 10.0).then(|| scale3(n, q))
    }

    /// A segment query's test of a patch triangle (`segquery_triangle`,
    /// `0x32DF98`), in the VU0's and FPU's arithmetic: from `start` along
    /// `seg` (the query's end − start), d · n at least 10⁻¹⁰ either way, the
    /// fraction ((p0 − start) · n) / (d · n) (`div.s`) within [0, 1], the
    /// point start + d × it, inside the triangle by VU0's test
    /// ([`inside_triangle`]). The fraction, the point and the stored
    /// normal ([`Self::patch_normal`]); `None` for a miss or another
    /// triangle.
    pub fn segquery_patch(&self, tri: u32, start: Vec3, seg: Vec3) -> Option<(f32, Vec3, Vec3)> {
        let [p0, p1, p2] = self.patch_corners(tri)?;
        let n = self.patch_normal(tri)?;
        exact::segquery(p0, p1, p2, n, start, seg).map(|(t, point)| (t, point, n))
    }

    /// The first hit of a ray, on the curved patch ([`Self::on_surface`]).
    pub fn raycast_surface(&self, origin: Vec3, dir: Vec3, max_t: f32) -> Option<Hit> {
        self.raycast(origin, dir, max_t).map(|h| self.on_surface(&h, origin, dir))
    }

    /// Every hit of a ray as [`Self::raycast_all`], each on the curved
    /// patch ([`Self::on_surface`]).
    pub fn raycast_all_surface(&self, origin: Vec3, dir: Vec3, max_t: f32, out: &mut Vec<Hit>) {
        self.raycast_all(origin, dir, max_t, out);
        for h in out.iter_mut() {
            *h = self.on_surface(h, origin, dir);
        }
    }

    fn hit(&self, origin: Vec3, dir: Vec3, t: f32, i: u32, u: f32, v: f32) -> Hit {
        let [a, b, c] = self.corners(i);
        let face = (b - a).cross(c - a).normalize();
        let sign = if face.dot(dir) > 0.0 { -1.0 } else { 1.0 };
        let face_normal = face * sign;
        let tri = &self.tris[i as usize];
        let normal = if tri.flags & SMOOTH != 0 {
            let [na, nb, nc] = tri.v.map(|k| self.normals[k as usize]);
            let n = (na * (1.0 - u - v) + nb * u + nc * v).normalize_or_zero() * sign;
            if n.dot(face_normal) > 0.2 { n } else { face_normal }
        } else {
            face_normal
        };
        Hit { t, point: origin + dir * t, normal, face_normal, outward: face, tri: i, copy: 0 }
    }

    /// Every solid triangle within `radius` of `centre`, nearest first.
    pub fn overlap_sphere(&self, centre: Vec3, radius: f32, out: &mut Vec<Contact>) {
        self.overlap(centre, radius, |f| f & NOT_SOLID == 0, out);
    }

    /// Whether a sphere touches a triangle with any of `flags` (say [`RESET`]).
    pub fn touches(&self, centre: Vec3, radius: f32, flags: u8) -> bool {
        let mut out = Vec::new();
        self.overlap(centre, radius, |f| f & flags != 0 && f & OFF == 0, &mut out);
        !out.is_empty()
    }

    /// The instance part a sphere touches, if it fires touches: of the
    /// instances' triangles and trees in reach, the rider's contact takes
    /// one (`rider_instance_query`, `0x104E70`: a solid part first; the port
    /// then takes the deepest), and only that one's part can raise event 2
    /// ([`TOUCH`]). With the contact (its normal toward the sphere).
    pub fn touched(&self, centre: Vec3, radius: f32) -> Option<(Source, Contact)> {
        let mut out = Vec::new();
        self.overlap(centre, radius, |f| f & OBJECT != 0 && f & OFF == 0, &mut out);
        let solid = |c: &Contact| self.flags(c.tri) & TRIGGER == 0;
        let best = out.iter().max_by(|a, b| solid(a).cmp(&solid(b)).then(a.depth.total_cmp(&b.depth)))?;
        if self.flags(best.tri) & TOUCH == 0 {
            return None;
        }
        Some((self.source(best.tri)?, *best))
    }

    /// A placed sphere tree against the world's solid triangles (a knocked
    /// crash bag's query, `0x32FEB8` and `0x336318`). Each group in reach
    /// (a patch, an instance part) gives its first triangle the tree meets
    /// ([`Placed::triangle_contact`], `patch_segment_hit`), trying first
    /// the triangle `cache` names, the owner's last hit (`+0x2C0`), which a
    /// hit replaces; of those hits the one whose depth is nearest the
    /// query's own value, −1 for this query: the shallowest. Other trees
    /// aren't tested.
    pub fn tree_contact(&self, tree: &Placed, cache: &mut Option<u32>) -> Option<TreeHit> {
        let (centre, radius) = (tree.centre(), tree.radius());
        let mut best: Option<TreeHit> = None;
        let mut take = |h: TreeHit| {
            if best.is_none_or(|b| h.depth < b.depth) {
                best = Some(h);
            }
        };
        let test = |i: u32, to_now: Option<Mat4>| {
            let [a, b, c] = self.corners(i).map(|v| to_now.map_or(v, |m| m.transform_point3(v)));
            tree.triangle_contact(a, b, c, (b - a).cross(c - a).normalize())
        };
        let group_of = |i: u32| self.groups.partition_point(|&g| g <= i).saturating_sub(1);
        let group_range = |k: usize| (self.groups.get(k).copied().unwrap_or(0), self.groups.get(k + 1).copied().unwrap_or(self.tris.len() as u32));
        let r = Vec2::splat(radius);
        let mut seen = Vec::new();
        self.grid_each(centre.truncate() - r, centre.truncate() + r, |i| {
            if self.tris[i as usize].flags & (NOT_SOLID | MOVED) == 0 {
                seen.push(group_of(i));
            }
        });
        seen.sort_unstable();
        seen.dedup();
        for k in seen {
            let (first, end) = group_range(k);
            let cached = cache.filter(|t| (first..end).contains(t));
            if let Some(t) = cached {
                if let Some(h) = test(t, None) {
                    take(h);
                    continue;
                }
                *cache = None;
            }
            let hit = (first..end).filter(|&i| self.tris[i as usize].flags & (NOT_SOLID | MOVED) == 0).find_map(|i| test(i, None).map(|h| (i, h)));
            if let Some((i, h)) = hit {
                *cache = Some(i);
                take(h);
            }
        }
        for p in self.moving_reached(centre - Vec3::splat(radius), centre + Vec3::splat(radius)) {
            if p.centre.distance(centre) > p.radius + radius {
                continue;
            }
            if let Some(h) = (p.first..p.end).filter(|&i| self.tris[i as usize].flags & NOT_SOLID == 0).find_map(|i| test(i, Some(p.to_now))) {
                take(h);
            }
        }
        best
    }

    fn overlap(&self, centre: Vec3, radius: f32, keep: impl Fn(u8) -> bool, out: &mut Vec<Contact>) {
        out.clear();
        let mut seen = Vec::new();
        let r = Vec2::splat(radius);
        self.grid_each(centre.truncate() - r, centre.truncate() + r, |i| {
            if keep(self.tris[i as usize].flags) {
                seen.push(i);
            }
        });
        seen.sort_unstable();
        seen.dedup();
        for i in seen {
            if self.tris[i as usize].flags & MOVED == 0
                && let Some(c) = self.sphere_contact(i, centre, radius)
            {
                out.push(c);
            }
        }
        for p in self.moving_reached(centre - Vec3::splat(radius), centre + Vec3::splat(radius)) {
            if p.centre.distance(centre) > p.radius + radius {
                continue;
            }
            let local = p.to_built.transform_point3(centre);
            for i in p.first..p.end {
                if keep(self.tris[i as usize].flags)
                    && let Some(c) = self.sphere_contact(i, local, radius)
                {
                    out.push(Contact { point: p.to_now.transform_point3(c.point), normal: p.to_now.transform_vector3(c.normal).normalize_or_zero(), copy: p.copy, ..c });
                }
            }
        }
        for (k, t) in self.trees.iter().enumerate() {
            if t.boxed.is_some() || !keep(t.flags) || t.placed.centre().distance(centre) >= t.placed.radius() + radius {
                continue;
            }
            if !self.reaches(t.source.instance, 0, centre - Vec3::splat(radius), centre + Vec3::splat(radius)) {
                continue;
            }
            if let Some(h) = t.placed.sphere_contact(centre, radius) {
                out.push(Contact::new(h.point, h.normal, h.depth, (self.tris.len() + k) as u32));
            }
        }
        // The model boxes, met as the rider's query meets them.
        self.box_hits(centre, radius, (centre - Vec3::splat(radius), centre + Vec3::splat(radius)), keep, out);
        out.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    }

    /// The rider's sphere tree against the untagged instance parts, every
    /// hit (`rider_instance_contact`, `0x105398`: the query `0x32F118`
    /// through `instance_list_query` in mode 1, up to 64), as
    /// [`Self::near_body_contact`] meets them, no floor left out.
    /// An object holding a query box ([`Self::set_query_box`]) is met as
    /// that box: the tree's bound against it (`ridertree_box`, `0x32AD80`,
    /// whose mask loop tests the bound each time; [`sphere_box`]).
    pub fn instance_hits(&self, spheres: &[(Vec3, f32)], bound: (Vec3, f32), out: &mut Vec<Contact>) {
        self.instance_hits_all(spheres, bound, out);
        out.truncate(64);
    }

    /// [`Self::instance_hits`], every hit.
    fn instance_hits_all(&self, spheres: &[(Vec3, f32)], bound: (Vec3, f32), out: &mut Vec<Contact>) {
        out.clear();
        self.tree_hits(spheres, bound, Vec3::ZERO, |f| f & OBJECT != 0 && f & OFF == 0, out);
        if !self.boxes.is_empty() {
            out.retain(|c| self.source(c.tri).is_none_or(|s| !self.boxes.contains_key(&s.instance)));
            let first = (self.tris.len() + self.trees.len()) as u32;
            for (k, (lo, hi)) in self.boxes.values().enumerate() {
                if let Some((point, normal, depth)) = sphere_box(bound.1, *lo, *hi, bound.0) {
                    out.push(Contact::new(point, normal, depth, first + k as u32));
                }
            }
        }
    }

    /// A sphere tree's hits on the triangles and trees `keep` takes by their
    /// flags ([`Self::near_body_contact`]).
    fn tree_hits(&self, spheres: &[(Vec3, f32)], bound: (Vec3, f32), reference: Vec3, keep_flags: impl Fn(u8) -> bool, out: &mut Vec<Contact>) {
        let mut keep = |c: Contact| out.push(c);
        let (centre, radius) = bound;
        // The query's box: its spheres' (`0x329890`, the masked ones).
        let (lo, hi) = spheres.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &(c, r)| (lo.min(c - Vec3::splat(r)), hi.max(c + Vec3::splat(r))));
        let (lo, hi) = if spheres.is_empty() { (centre - Vec3::splat(radius), centre + Vec3::splat(radius)) } else { (lo, hi) };
        let r = Vec2::splat(radius);
        let mut seen = Vec::new();
        self.grid_each(centre.truncate() - r, centre.truncate() + r, |i| {
            let f = self.tris[i as usize].flags;
            if f & MOVED == 0 && keep_flags(f) {
                seen.push(i);
            }
        });
        seen.sort_unstable();
        seen.dedup();
        // The tree in the last part's frame met (`0x32F308`).
        let mut local: Option<LocalQuery> = None;
        // (A triangle the bound can't reach by a centimetre, in the host's
        // floats, meets nothing in the game's either: passed over before the
        // emulated arithmetic.)
        let out_of_reach = |i: u32| {
            let [a, b, c] = self.corners(i);
            centre.distance_squared(closest_on_triangle(centre, a, b, c)) > (radius + 1.0) * (radius + 1.0)
        };
        for i in seen {
            if out_of_reach(i) {
                continue;
            }
            if let Some((k, mesh, t)) = self.local(i) {
                if local.as_ref().is_none_or(|l| l.0 != k) {
                    let lb = mesh.frame.sphere_into(bound);
                    let meets = mesh.object_box.is_none_or(|b| exact::bound_meets(lb, b));
                    local = Some((k, spheres.iter().map(|&s| mesh.frame.sphere_into(s)).collect(), lb, meets));
                }
                let (_, ls, lb, meets) = local.as_ref().unwrap();
                if *meets
                    && let Some((point, normal, depth)) = mesh.contact(t, ls, *lb, reference) {
                    keep(Contact::new(point, normal, depth, i));
                }
                continue;
            }
            // A patch's flat triangle as `patch_segment_hit` hands it over:
            // the grid's corners and their normal (`0x329C88`, in the
            // game's arithmetic, [`exact::one_sided`]); a thin one none.
            if self.patch_index(i).is_some() {
                // (A floor by a clear margin in the host's floats is one in
                // the game's too.)
                let floor = self.patch_corners(i).is_some_and(|[p0, p1, p2]| (p0 - p1).cross(p1 - p2).normalize_or_zero().dot(reference) > 0.801);
                if !floor
                    && let (Some([a, b, c]), Some(n)) = (self.patch_corners(i), self.patch_normal(i))
                    && crate::fpu::dot3(n, reference) <= 0.8
                    && let Some((push, foot)) = exact::one_sided(a, b, c, n, spheres, bound)
                {
                    let (depth, normal) = exact::unit(push);
                    keep(Contact::new(foot, normal, depth, i));
                }
                continue;
            }
            if let Some(c) = tree_triangle(self.corners(i), spheres, bound, reference, self.two_sided(i)) {
                keep(Contact { tri: i, ..c });
            }
        }
        for p in self.moving_reached(lo, hi) {
            if p.centre.distance(centre) > p.radius + radius {
                continue;
            }
            let local: Vec<(Vec3, f32)> = spheres.iter().map(|&(c, r)| (p.to_built.transform_point3(c), r)).collect();
            let local_bound = (p.to_built.transform_point3(centre), radius);
            let local_reference = p.to_built.transform_vector3(reference).normalize_or_zero();
            for i in p.first..p.end {
                if keep_flags(self.tris[i as usize].flags)
                    && let Some(c) = tree_triangle(self.corners(i), &local, local_bound, local_reference, self.two_sided(i))
                {
                    keep(Contact { point: p.to_now.transform_point3(c.point), normal: p.to_now.transform_vector3(c.normal).normalize_or_zero(), tri: i, copy: p.copy, ..c });
                }
            }
        }
        // A model's own part: the tree's bound against its box
        // (`ridertree_box`, `0x32AD80`: each sphere's turn tests the bound
        // again, so the bound's hit is the one).
        let mut boxed = Vec::new();
        self.box_hits(centre, radius, (lo, hi), &keep_flags, &mut boxed);
        for c in boxed {
            keep(c);
        }
        for (k, t) in self.trees.iter().enumerate() {
            if t.boxed.is_some() || !keep_flags(t.flags) || !self.reaches(t.source.instance, 0, lo, hi) {
                continue;
            }
            if t.placed.centre().distance(centre) >= t.placed.radius() + radius {
                continue;
            }
            for &(c, r) in spheres {
                if let Some(h) = t.placed.sphere_contact(c, r) {
                    keep(Contact::new(h.point, h.normal, h.depth, (self.tris.len() + k) as u32));
                }
            }
        }
    }

    /// A triangle's contact with a sphere, if they touch.
    fn sphere_contact(&self, i: u32, centre: Vec3, radius: f32) -> Option<Contact> {
        let [a, b, c] = self.corners(i);
        let point = closest_on_triangle(centre, a, b, c);
        let d = centre - point;
        let dist = d.length();
        if dist >= radius {
            return None;
        }
        let normal = if dist > 1e-4 {
            d / dist
        } else {
            let f = (b - a).cross(c - a).normalize();
            if f.dot(d) < 0.0 { -f } else { f }
        };
        Some(Contact::new(point, normal, radius - dist, i))
    }
}

/// Whether `p` lies in the triangle (a, b, c) as VU0's program at 0x6E0
/// (`0x32B170`) tests it: with e1 = b − a, e2 = c − a, n = e1 × e2 and
/// m = n × e2, the determinant e1 · m beyond ±10⁻¹⁰ (`clipw`), then
/// s = ((p − a) · m) / det and t = (n · ((p − a) × e1)) / det (`div Q`,
/// `mulq`), each dot summed (x + y) + z; inside when neither s nor t is
/// negative (the sign flag, which a −0 sets), and s − 1 and (s − 1) + t
/// are. All rounded toward zero.
pub(crate) fn inside_triangle(a: Vec3, b: Vec3, c: Vec3, p: Vec3) -> bool {
    use crate::fpu::{add, cross3, dot3, mul, sub, sub3, vrecip};
    let (e1, e2, e7) = (sub3(b, a), sub3(c, a), sub3(p, a));
    let n = cross3(e1, e2);
    let r = cross3(e7, e1);
    let m = cross3(n, e2);
    let det = dot3(e1, m);
    if det.abs() <= 1e-10 {
        return false;
    }
    let q = vrecip(det);
    let s = mul(dot3(e7, m), q);
    let t = mul(dot3(n, r), q);
    let s1 = sub(s, 1.0);
    !s.is_sign_negative() && !t.is_sign_negative() && s1.is_sign_negative() && add(s1, t).is_sign_negative()
}

/// Möller–Trumbore, two-sided: `(t, u, v)` with the hit at `a + u·(b − a) + v·(c − a)`.
fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, f32, f32)> {
    let (e1, e2) = (b - a, c - a);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = origin - a;
    let u = s.dot(p) * inv;
    if !(-1e-5..=1.0 + 1e-5).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) * inv;
    if v < -1e-5 || u + v > 1.0 + 1e-5 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t >= 0.0).then_some((t, u, v))
}

/// A sphere tree against one triangle as the terrain's triangles and
/// one-sided meshes take it (`ridertree_triangle`, `0x329C88`;
/// `docs/code/world.md`; see [`CollisionWorld::near_body_contact`]). `n` is the
/// triangle's front (the port winds every triangle so `(b − a) × (c − a)`
/// is up on the snow and outward on a hull). The tree's bound must lie
/// within its radius of the plane on either side and touch the triangle;
/// then of the spheres within their radius of the plane, either side, that
/// touch it, the one deepest behind the plane (the least signed distance
/// along `n`) gives the contact: its centre's foot, the front, and depth
/// its radius less that distance. **The push is always out of the front,**
/// whichever side the sphere is on. `two_sided` (a mesh query asking for
/// it, [`Builder::two_sided`]) takes the class's other test (`0x32A4F0`):
/// the front turned toward the bound's centre, then of the spheres that
/// touch the triangle, the one least far in front of it, under its radius
/// (however far behind), gives the contact, so the push keeps the rider on
/// its bound's side. `tri` unset.
fn tree_triangle([a, b, c]: [Vec3; 3], spheres: &[(Vec3, f32)], (centre, radius): (Vec3, f32), reference: Vec3, two_sided: bool) -> Option<Contact> {
    let n = (b - a).cross(c - a).normalize_or_zero();
    if n == Vec3::ZERO || n.dot(reference) > 0.8 {
        return None;
    }
    if two_sided {
        let d = n.dot(centre - a);
        if d.abs() > radius {
            return None;
        }
        let n = if d < 0.0 { -n } else { n };
        if !touches_two_sided([a, b, c], n, centre, radius) {
            return None;
        }
        let mut best: Option<(f32, f32, Vec3)> = None;
        for &(s, r) in spheres {
            let ds = n.dot(s - a);
            if ds < r && best.is_none_or(|(bd, _, _)| ds < bd) && touches_two_sided([a, b, c], n, s, r) {
                best = Some((ds, r, s));
            }
        }
        let (ds, r, s) = best?;
        return Some(Contact::new(s - n * ds, n, r - ds, 0));
    }
    if n.dot(centre - a).abs() > radius || !touches([a, b, c], n, centre, radius) {
        return None;
    }
    let mut best: Option<(f32, f32, Vec3)> = None;
    for &(s, r) in spheres {
        let ds = n.dot(s - a);
        if ds.abs() < r && best.is_none_or(|(bd, _, _)| ds < bd) && touches([a, b, c], n, s, r) {
            best = Some((ds, r, s));
        }
    }
    let (ds, r, s) = best?;
    Some(Contact::new(s - n * ds, n, r - ds, 0))
}

/// [`touches`] as `0x32A4F0` takes it: the foot inside, else corner a
/// within the sphere, else its edges a→b, a→c and b→c.
fn touches_two_sided([a, b, c]: [Vec3; 3], n: Vec3, s: Vec3, r: f32) -> bool {
    foot_inside([a, b, c], n, s) || (s - a).length_squared() < r * r || [(a, b), (a, c), (b, c)].iter().any(|&(p0, p1)| edge_reached(p0, p1, s, r))
}

/// Whether a sphere touches triangle `abc` (front `n`) as `0x329C88` tests
/// it: its centre's foot on the plane inside the triangle (within 0.0001 of
/// the edges, gp−0x2DE8, in barycentric terms), or an edge reached: the
/// centre's projection on the edge's line at or past the edge's start, its
/// distance to the line within the radius, and the near crossing of the
/// line and the sphere within the edge's length.
fn touches([a, b, c]: [Vec3; 3], n: Vec3, s: Vec3, r: f32) -> bool {
    foot_inside([a, b, c], n, s) || [(a, b), (b, c), (c, a)].iter().any(|&(p0, p1)| edge_reached(p0, p1, s, r))
}

/// The foot of `s` on the plane of `abc` (front `n`) inside it, within
/// 0.0001 of the edges in barycentric terms.
fn foot_inside([a, b, c]: [Vec3; 3], n: Vec3, s: Vec3) -> bool {
    const TOLERANCE: f32 = 0.0001;
    let q = s - n * n.dot(s - a);
    let (e0, e1, w) = (b - a, c - a, q - a);
    let (d00, d01, d11, d20, d21) = (e0.dot(e0), e0.dot(e1), e1.dot(e1), w.dot(e0), w.dot(e1));
    let den = d00 * d11 - d01 * d01;
    if den == 0.0 {
        return false;
    }
    let (v, u) = ((d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den);
    v >= -TOLERANCE && u >= -TOLERANCE && u + v <= 1.0 + TOLERANCE
}

/// The sphere reaching the edge from `p0` to `p1`: its centre's projection
/// at or past `p0`, within `r` of the line, and the near crossing within
/// the edge's length.
fn edge_reached(p0: Vec3, p1: Vec3, s: Vec3, r: f32) -> bool {
    let e = p1 - p0;
    let len = e.length();
    if len == 0.0 {
        return false;
    }
    let along = (s - p0).dot(e / len);
    let off = (s - p0).length_squared() - along * along;
    along >= 0.0 && off <= r * r && along - (r * r - off).max(0.0).sqrt() <= len
}

/// The point of triangle `abc` closest to `p` (Ericson, *Real-Time Collision Detection* §5.1.5).
fn closest_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    a + ab * t
}

fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// A game matrix (row-major, translation in the last row, `p' = p · M`) as a
/// `Mat4` acting on column vectors.
pub fn game_matrix(m: &[[f32; 4]; 4]) -> Mat4 {
    Mat4::from_cols(Vec4::from_array(m[0]), Vec4::from_array(m[1]), Vec4::from_array(m[2]), Vec4::from_array(m[3]))
}

/// An instance's collision as its scripts entry gives it (`instance_query`,
/// `0x334350`; `docs/code/scripts.md`, *Contact*), if its flags let it collide
/// (0x20 or 0x40; the port leaves moving objects' collision where the
/// instance stands). Per model object k: kind 1 the block's j-th mesh (j
/// counting the objects with geometry), kind 2 the object's own meshes
/// (untagged, its box: [`Builder::add_box`]), kind 3 the block's j-th
/// sphere tree. A part with a tag is ground and
/// walls as the terrain is, the tag its surface (the world's queries take
/// only tagged parts, mode 2); one without is an [`OBJECT`], met only by the
/// rider's contact, which pushes the rider out of it (flag bit 0; else
/// [`TRIGGER`]) and fires touches (bit 1, [`TOUCH`]). `role` names a
/// block's [`hull_role`].
pub fn add_instance(b: &mut Builder, w: &World, s: &Scripts, inst: &Instance, location: u8, role: impl Fn(ObjectId) -> u8) {
    add_instance_as(b, w, s, inst, location, role, false);
}

/// [`add_instance`] for an instance whose flags don't let it collide
/// (`latent`: its entry has neither 0x20 nor 0x40), which a script can
/// turn on (an Object with parameter 1, `object_new` `0x356878`); the
/// caller turns it off once built ([`CollisionWorld::set_off`]).
fn add_instance_as(b: &mut Builder, w: &World, s: &Scripts, inst: &Instance, location: u8, role: impl Fn(ObjectId) -> u8, latent: bool) {
    let i = inst.id.1 as usize;
    let (Some(&e), Some(&flags)) = (s.instance_entry.get(i), s.instance_flags.get(i)) else { return };
    let (Some(entry), Some(model)) = (s.entries.get(e as usize), w.models.get(&inst.model)) else { return };
    if (flags & 0x60 == 0) != latent {
        return;
    }
    let block = match entry.kind {
        1 | 3 => match entry.collision.and_then(|c| w.collision.get(&c)) {
            Some(c) => Some(c),
            None => return,
        },
        2 => None,
        _ => return,
    };
    let role = entry.collision.map_or(0, role);
    let m = game_matrix(&inst.matrix);
    let mut j = 0;
    for (k, obj) in model.objects.iter().enumerate() {
        if obj.meshes.is_empty() {
            continue;
        }
        let hull = block.map(|c| c.meshes.get(j));
        let tree = block.and_then(|c| c.trees.get(j));
        j += 1;
        let Some(part) = entry.parts.get(k) else { continue };
        let mut f = HULL | role;
        let surface = part.tag.unwrap_or(0);
        if part.tag.is_none() {
            f |= OBJECT;
            if part.flags & Part::SOLID == 0 {
                f |= TRIGGER;
            }
            if part.flags & Part::TOUCH != 0 && flags & 0x2000 == 0 {
                f |= TOUCH;
            }
            b.parts.insert((inst.id, k as u8), Body { mass: part.mass, bounce: part.bounce, flags: f, quiet: flags & 0x2000 != 0 });
        }
        let to_world = m * ssx3_script::world::object_to_model(model, k);
        let source = Source { instance: inst.id, part: k as u8, block: entry.collision.filter(|_| block.is_some()) };
        if entry.kind == 3 {
            if let Some(tree) = tree {
                b.add_tree(source, Arc::new(tree.clone()), to_world, f);
            }
            continue;
        }
        // The model's own collision, untagged: only the rider's contact
        // meets it, and as the object's box.
        if entry.kind == 2 && part.tag.is_none() {
            if let Some((lo, hi)) = obj.bounds {
                b.add_box(source, Vec3::from(lo), Vec3::from(hi), to_world, f);
            }
            continue;
        }
        let mirrored = glam::Mat3::from_mat4(to_world).determinant() < 0.0;
        b.source(source, to_world);
        if obj.mesh_flags & 1 != 0 {
            b.two_sided();
        }
        match hull {
            // Stored normals point against `(b − a) × (c − a)`: reverse the
            // winding so the face normal is the outward one, and again if the
            // matrix mirrors.
            Some(mesh) => {
                let Some(mesh) = mesh else { continue };
                let positions: Vec<Vec3> = mesh.vertices.iter().map(|&v| to_world.transform_point3(Vec3::from(v))).collect();
                let tris = mesh.triangles.iter().map(|t| {
                    let [a, b, c] = t.map(u32::from);
                    if mirrored { [a, b, c] } else { [a, c, b] }
                });
                let kept = b.add_mesh_kept(&positions, None, tris, surface, location, f);
                // The mesh as the game meets it, in its object's frame.
                let frame = exact::Frame::new(object_rows(model, &inst.rows, inst.scale, k), inst.scale);
                let local = exact::LocalMesh {
                    frame,
                    verts: mesh.vertices.iter().map(|&v| Vec3::from(v)).collect(),
                    tris: mesh.triangles.clone(),
                    normals: mesh.normals.iter().map(|&n| Vec3::from(n)).collect(),
                    kept,
                    two_sided: obj.mesh_flags & 1 != 0,
                    object_box: obj.bounds.map(|(lo, hi)| (Vec3::from(lo), Vec3::from(hi))),
                    boxes: mesh.boxes.iter().map(|&(lo, hi)| (Vec3::from(lo), Vec3::from(hi))).collect(),
                };
                if let Some(l) = b.locals.last_mut() {
                    *l = Some(Arc::new(local));
                }
            }
            None => {
                for mesh in &obj.meshes {
                    let positions: Vec<Vec3> = mesh.positions.iter().map(|&v| to_world.transform_point3(Vec3::from(v))).collect();
                    let tris = mesh.indices.chunks_exact(3).map(|t| if mirrored { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] });
                    b.add_mesh(&positions, None, tris, surface, location, f);
                }
            }
        }
    }
}

/// The tree in a part's frame: the source, the spheres, the bound and
/// whether the bound meets the object's box.
type LocalQuery = (usize, Vec<(Vec3, f32)>, (Vec3, f32), bool);

/// Model object `k`'s world rows as `instance_query` (`0x334350`) makes
/// them: its matrix through its parent's rows, a root's through the
/// instance's stored rows ([`exact::object_rows`]).
fn object_rows(model: &ssx3_formats::world::model::Model, rows: &[[f32; 4]; 4], scale: f32, k: usize) -> [Vec4; 4] {
    let mut chain = vec![k];
    while let Some(p) = model.objects[*chain.last().unwrap()].parent {
        if chain.len() > model.objects.len() || p >= model.objects.len() {
            break;
        }
        chain.push(p);
    }
    let mut w = rows.map(Vec4::from_array);
    for &i in chain.iter().rev() {
        w = exact::object_rows(&w, model.objects[i].matrix.as_ref(), scale);
    }
    w
}

impl CollisionWorld {
    /// A triangle's mesh as the game holds it ([`exact::LocalMesh`]), its
    /// source and its index there.
    fn local(&self, tri: u32) -> Option<(usize, &exact::LocalMesh, usize)> {
        if self.tris.get(tri as usize)?.flags & HULL == 0 {
            return None;
        }
        let k = self.sources.partition_point(|&(first, _)| first <= tri).checked_sub(1)?;
        let l = self.locals.get(k)?.as_deref()?;
        Some((k, l, *l.kept.get((tri - self.sources[k].0) as usize)? as usize))
    }

    /// The model boxes a sphere meets (near it on the grid, and those
    /// moved), in their order: the sphere taken into each object's space
    /// against its box (`sphere_box`).
    fn box_hits(&self, centre: Vec3, radius: f32, query: (Vec3, Vec3), keep: impl Fn(u8) -> bool, out: &mut Vec<Contact>) {
        let mut near: Vec<u32> = box_cells(centre, radius).filter_map(|cell| self.box_grid.get(&cell)).flatten().copied().chain(self.moved_boxes.iter().copied()).collect();
        near.sort_unstable();
        near.dedup();
        for k in near {
            let t = &self.trees[k as usize];
            let Some((lo, hi)) = t.boxed else { continue };
            if !keep(t.flags) || t.reach.0.distance(centre) >= t.reach.1 + radius || !self.reaches(t.source.instance, 0, query.0, query.1) {
                continue;
            }
            let m = t.placed.matrix;
            let scale = m.x_axis.truncate().length();
            if let Some((p, n, d)) = sphere_box(radius / scale, lo, hi, m.inverse().transform_point3(centre)) {
                out.push(Contact::new(m.transform_point3(p), m.transform_vector3(n).normalize_or_zero(), d * scale, self.tris.len() as u32 + k));
            }
        }
    }
}

/// The grid squares (cm) the box parts are binned on.
const BOX_CELL: f32 = 2000.0;

/// The [`BOX_CELL`] squares a sphere's reach overlaps in XY.
fn box_cells(c: Vec3, r: f32) -> impl Iterator<Item = (i32, i32)> {
    let cell = |v: f32| (v / BOX_CELL).floor() as i32;
    let (x0, x1, y0, y1) = (cell(c.x - r), cell(c.x + r), cell(c.y - r), cell(c.y + r));
    (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
}

/// A sphere against a box (`sphere_box`, `0x329058`): along each axis whose
/// other two slabs hold the centre, the depth to clear each face (the
/// centre's distance past it plus the radius, when not past the far side);
/// the least wins, with the face's outward normal and the centre moved onto
/// the face as the point.
pub fn sphere_box(radius: f32, lo: Vec3, hi: Vec3, c: Vec3) -> Option<(Vec3, Vec3, f32)> {
    let mut best: Option<(Vec3, Vec3, f32)> = None;
    for axis in 0..3 {
        let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
        if c[j] < lo[j] || c[j] > hi[j] || c[k] < lo[k] || c[k] > hi[k] {
            continue;
        }
        let (low, high) = (c[axis] - lo[axis] + radius, hi[axis] - c[axis] + radius);
        if low < 0.0 || high < 0.0 {
            continue;
        }
        let mut n = Vec3::ZERO;
        if best.is_none_or(|b| low < b.2) {
            let mut p = c;
            p[axis] = lo[axis];
            n[axis] = -1.0;
            best = Some((p, n, low));
        }
        if best.is_none_or(|b| high < b.2) {
            let mut p = c;
            p[axis] = hi[axis];
            n = Vec3::ZERO;
            n[axis] = 1.0;
            best = Some((p, n, high));
        }
    }
    best
}

/// The cells along each side of a patch in the game's collision grid
/// (`0x32B1A8`, the fine query: 10 × 10 points, cell centres at
/// (i + 0.5) / 9).
pub const PATCH_CELLS: usize = 9;

/// A patch as the game collides with it: a grid of [`PATCH_CELLS`]² quads,
/// each split along the diagonal from (i + 1, j) to (i, j + 1), with flat
/// face normals.
fn add_patch(b: &mut Builder, p: &Patch, location: u8) {
    b.patches.push((b.positions.len() as u32, p.clone()));
    let n = PATCH_CELLS;
    // `grid_build` (`0x3276C8`): VU0's program at 0 (`vu0_call16`) takes
    // each row of v's weights, then each of u's, from the table it was sent
    // with (`0x43C8B8`, [`GRID_WEIGHTS`]), rows of v outermost.
    let mut positions = Vec::with_capacity((n + 1) * (n + 1));
    for wv in GRID_WEIGHTS {
        let rows = patch_rows(p, wv);
        for wu in GRID_WEIGHTS {
            positions.push(patch_combine(&rows, wu));
        }
    }
    let row = n as u32 + 1;
    let quads = (0..n as u32).flat_map(|j| (0..n as u32).map(move |i| j * row + i));
    // In the game's order: by rows of v, the far triangle of each quad first.
    let tris = quads.flat_map(|a| [[a + 1, a + row + 1, a + row], [a, a + 1, a + row]]);
    b.patch_grids.push(near::PatchGrid { first_tri: b.tris.len() as u32, location });
    b.group();
    b.add_mesh(&positions, None, tris, (p.header[2] & 0xFFFF) as u16, location, 0);
}

/// The patch at (`u`, `v`) as the refine (`0x32E468`) evaluates it, in
/// VU0 and FPU arithmetic, every product and sum rounded toward zero (at
/// the courses' coordinates that puts the point a few hundredths of a
/// centimetre from the exact surface, which the ground's height reads):
/// each row of the stored coefficients (`+0x40`, `+0x80`, `+0xC0`,
/// `+0x100`: uⁱ's, i = 3, 2, 1, 0, highest power of v first) combined
/// with (v³, v², v, 1) by `vmulax` and three multiply-adds, then the four
/// rows with (u³, u², u, 1) by `vmul` and a sum in that order; ∂/∂u the
/// same rows with (3u², 2u, 1, 0), ∂/∂v rows made with (3v², 2v, 1, 0).
/// Returns the point, ∂/∂u and ∂/∂v.
fn patch_vu(p: &Patch, u: f32, v: f32) -> (Vec3, Vec3, Vec3) {
    use crate::fpu::{add, mul};
    let (u2, v2) = (mul(u, u), mul(v, v));
    let (u3, v3) = (mul(u, u2), mul(v, v2));
    let r = patch_rows(p, [v3, v2, v, 1.0]);
    let point = patch_combine(&r, [u3, u2, u, 1.0]);
    let du = patch_combine(&r, [mul(u2, 3.0), add(u, u), 1.0, 0.0]);
    let dv = patch_combine(&patch_rows(p, [mul(v2, 3.0), add(v, v), 1.0, 0.0]), [u3, u2, u, 1.0]);
    (point, du, dv)
}

/// The weights (t³, t², t, 1) of t = i / 9, i = 0 … 9, as the collision
/// grid's VU0 program takes them from its table (`0x43C8B8`, sent with the
/// microcode by `vu0_upload_microcode`), not computed.
const GRID_WEIGHTS: [[f32; 4]; 10] = [
    [0.0, 0.0, 0.0, 1.0],
    [0.001_371_742_1, 0.012_345_679, 0.111_111_11, 1.0],
    [0.010_973_937, 0.049_382_716, 0.222_222_22, 1.0],
    [0.037_037_037, 0.111_111_11, 0.333_333_3, 1.0],
    [0.087_791_495, 0.197_530_87, 0.444_444_45, 1.0],
    [0.171_467_77, 0.308_641_97, 0.555_555_5, 1.0],
    [0.296_296_3, 0.444_444_45, 0.666_666_6, 1.0],
    [0.470_507_53, 0.604_938_27, 0.777_777_73, 1.0],
    [0.702_331_96, 0.790_123_46, 0.888_888_9, 1.0],
    [1.0, 1.0, 1.0, 1.0],
];

/// The patch's four rows (its stored coefficients, `+0x40` on, u³'s row
/// first, each highest power of v first) each combined with v's weights
/// `w` by `vmulax`, `vmadday`, `vmaddaz`, `vmaddw`, ((c₀ w₀ + c₁ w₁) +
/// c₂ w₂) + c₃ w₃, rounded toward zero (the refine `0x32E468` and the
/// grid's program at VU0 address 0 alike).
fn patch_rows(p: &Patch, w: [f32; 4]) -> [Vec3; 4] {
    use crate::fpu::{add, mul};
    let c = |i: usize, j: usize| Vec3::from(p.coeffs[4 * i + j]);
    [3, 2, 1, 0].map(|i| {
        let lane = |k: usize| {
            let mut acc = mul(c(i, 3)[k], w[0]);
            acc = add(acc, mul(c(i, 2)[k], w[1]));
            acc = add(acc, mul(c(i, 1)[k], w[2]));
            add(acc, mul(c(i, 0)[k], w[3]))
        };
        Vec3::new(lane(0), lane(1), lane(2))
    })
}

/// The rows ([`patch_rows`]) combined with u's weights `w` in the same
/// accumulator order (`vmul`, then the lanes summed by 1).
fn patch_combine(r: &[Vec3; 4], w: [f32; 4]) -> Vec3 {
    use crate::fpu::{add, mul};
    let lane = |k: usize| add(add(add(mul(w[0], r[0][k]), mul(w[1], r[1][k])), mul(w[2], r[2][k])), mul(w[3], r[3][k]));
    Vec3::new(lane(0), lane(1), lane(2))
}

/// Where the line from `origin` along `seg` (the query's start and end −
/// start) meets the patch, as the game's refine (`0x32E468`) finds it,
/// from (`u`, `v`): four Newton steps, each solving [∂P/∂u ∂P/∂v −seg]
/// (du, dv, s) = origin − P by the inverse's cofactors
/// (`0x32E920`–`0x32EB74`), and adding dv, then du (the step along the
/// line isn't kept); with no test of how near they came. A step that
/// takes v or u outside [0, 1] gives up (none: the game leaves the flat
/// triangle's point and normal). Returns (u, v, the point, the unit
/// normal ∂P/∂u × ∂P/∂v by `vopmula`/`vopmsub` and `vrsqrt`).
fn ray_patch(p: &Patch, origin: Vec3, seg: Vec3, mut u: f32, mut v: f32) -> Option<(f32, f32, Vec3, Vec3)> {
    use crate::fpu::{add, fadd, fdiv, fsub, mul, sub};
    let (mut point, mut tu, mut tv) = patch_vu(p, u, v);
    let (nx, ny, nz) = (-seg.x, -seg.y, -seg.z);
    for _ in 0..4 {
        let e = Vec3::new(sub(origin.x, point.x), sub(origin.y, point.y), sub(origin.z, point.z));
        let (ux, uy, uz) = (tu.x, tu.y, tu.z);
        let (vx, vy, vz) = (tv.x, tv.y, tv.z);
        // In the instructions' order.
        let c11 = fsub(mul(vy, uz), mul(vz, uy));
        let c7 = fsub(mul(uy, nz), mul(uz, ny));
        let c8 = fsub(mul(ny, vz), mul(nz, vy));
        let det = fadd(fadd(mul(vx, c7), mul(ux, c8)), mul(nx, c11));
        let inv = fdiv(1.0, det);
        if !inv.is_finite() {
            return None;
        }
        let c6 = fsub(mul(nx, uz), mul(nz, ux));
        let c5 = fsub(mul(ux, ny), mul(uy, nx));
        let c1 = fsub(mul(nx, vy), mul(ny, vx));
        let [m0, m1, m3, m4, m6, m7] = [c7, c8, c6, fsub(mul(vx, nz), mul(vz, nx)), c5, c1].map(|c| mul(c, inv));
        let dv = fadd(fadd(mul(m0, e.x), mul(m3, e.y)), mul(m6, e.z));
        let du = fadd(fadd(mul(m1, e.x), mul(m4, e.y)), mul(m7, e.z));
        v = fadd(v, dv);
        u = fadd(u, du);
        // The game's four `c.olt.s` tests, which a NaN passes.
        #[allow(clippy::manual_range_contains)]
        if v < 0.0 || 1.0 < v || u < 0.0 || 1.0 < u {
            return None;
        }
        (point, tu, tv) = patch_vu(p, u, v);
    }
    let n = Vec3::new(sub(mul(tu.y, tv.z), mul(tv.y, tu.z)), sub(mul(tu.z, tv.x), mul(tv.z, tu.x)), sub(mul(tu.x, tv.y), mul(tv.x, tu.y)));
    let q = crate::fpu::vrsqrt(add(add(mul(n.x, n.x), mul(n.y, n.y)), mul(n.z, n.z)));
    Some((u, v, point, Vec3::new(mul(n.x, q), mul(n.y, q), mul(n.z, q))))
}

/// The collision world for the loaded locations: every patch as the game's
/// collision grid ([`add_patch`]), every instance that collides by its
/// scripts entry ([`add_instance`]), and the rails.
pub fn from_world(w: &World, names: &names::Names) -> CollisionWorld {
    from_world_in(w, names, |_| true)
}

/// [`from_world`] of the locations `keep` takes: what a race's collision
/// holds, the event's locations (`section_load_event`: only their blocks
/// are in memory, and the octree and the rail grid hold only what they
/// filed; `ssx3_fx::stream::Streaming::race_locations`).
pub fn from_world_in(w: &World, names: &names::Names, keep: impl Fn(u8) -> bool) -> CollisionWorld {
    let mut b = Builder::default();
    for (location, p) in w.patches.iter().filter(|(l, _)| keep(*l)) {
        add_patch(&mut b, p, *location);
    }
    let collision_names = names.by_id(names::list::COLLISION);
    let scripts: std::collections::HashMap<u8, &Scripts> = w.scripts.iter().filter(|(l, _)| keep(*l)).map(|(l, s)| (*l, s)).collect();
    for (location, inst) in &w.instances {
        if let Some(s) = scripts.get(location) {
            add_instance(&mut b, w, s, inst, *location, |id| collision_names.get(&id).map_or(0, |n| hull_role(n)));
        }
    }
    // The instances whose entries don't collide, built after the rest and
    // turned off: the game queries every instance and tests its flags
    // (`instance_list_query` `0x333F20`), which a script's Object can set.
    let mut latent = Vec::new();
    for (location, inst) in &w.instances {
        if let Some(s) = scripts.get(location) {
            let parts = b.parts.len() + b.tris.len() + b.trees.len();
            add_instance_as(&mut b, w, s, inst, *location, |id| collision_names.get(&id).map_or(0, |n| hull_role(n)), true);
            if b.parts.len() + b.tris.len() + b.trees.len() != parts {
                latent.push(inst.id);
            }
        }
    }
    let mut world = b.build(800.0);
    for id in latent {
        world.set_off(id, true);
    }
    for (_, inst) in w.instances.iter().filter(|(l, _)| keep(*l)) {
        world.set_static_box(inst.id, Vec3::from(inst.bounds.0), Vec3::from(inst.bounds.1));
    }
    world.instance_rank = Arc::new(w.instances.iter().enumerate().map(|(k, (_, inst))| (inst.id, k as u32)).collect());
    // Filed in the world's one octree, under the roots everything grows.
    world.spline_tree = ssx3_fx::octree::Octree::with_roots(&ssx3_fx::octree::world_roots_in(w, &keep));
    for (location, id, s) in w.splines.iter().filter(|(l, _, _)| keep(*l)) {
        for (k, seg) in s.segments.iter().enumerate() {
            let (lo, hi) = seg.bounds;
            world.spline_tree.insert(Vec3::from(lo), Vec3::from(hi), near::SplineSegment { spline: (*location, *id), segment: k as u16 });
        }
    }
    world.rails = crate::rail::from_world_in(w, names, crate::rail::RAIL, &keep);
    world.stalls = crate::rail::from_world_in(w, names, crate::rail::STALL_SPOT, &keep);
    world.sections = ssx3_formats::world::sections::by_location(&names.locations);
    world
}

/// The collision of every location, of which only those `loaded` holds
/// are in memory and only those `active` holds activated: a world whose
/// blocks come and go as the game streams them
/// ([`CollisionWorld::set_location`], from the stream's tick; World
/// Circuit's event changes, native 68). The octree and the rail grid hold
/// what the loaded locations filed, its roots grown by them alone.
pub fn from_world_streamed(w: &World, names: &names::Names, loaded: &[bool], active: &[bool]) -> CollisionWorld {
    let mut world = from_world(w, names);
    let count = loaded.len().max(1 + w.patches.iter().map(|(l, _)| usize::from(*l)).max().unwrap_or(0));
    assert!(count <= 64, "{count} locations: the masks hold 64");
    let mut s = Streamed { boxes: vec![Vec::new(); count], segments: vec![Vec::new(); count], objects: vec![0; count] };
    for (l, b) in ssx3_fx::octree::world_boxes_by_location(w) {
        if let Some(v) = s.boxes.get_mut(usize::from(l)) {
            v.push(b);
        }
    }
    for (location, id, spline) in &w.splines {
        if let Some(v) = s.segments.get_mut(usize::from(*location)) {
            for (k, seg) in spline.segments.iter().enumerate() {
                v.push((Vec3::from(seg.bounds.0), Vec3::from(seg.bounds.1), near::SplineSegment { spline: (*location, *id), segment: k as u16 }));
            }
        }
    }
    let mut count_in = |l: u8, n: usize| {
        if let Some(c) = s.objects.get_mut(usize::from(l)) {
            *c += n as u32;
        }
    };
    w.patches.iter().for_each(|(l, _)| count_in(*l, 1));
    w.instances.iter().for_each(|(l, _)| count_in(*l, 1));
    w.particle_instances.iter().for_each(|(l, _)| count_in(*l, 1));
    w.lights.iter().filter(|(_, x)| ssx3_fx::light::placed(x)).for_each(|(l, _)| count_in(*l, 1));
    w.halos.iter().for_each(|(l, _)| count_in(*l, 1));
    w.splines.iter().for_each(|(l, _, sp)| count_in(*l, sp.segments.len()));
    world.streamed = Some(Arc::new(s));
    world.spline_tree = ssx3_fx::octree::Octree::default();
    world.filed = 0;
    world.absent = u64::MAX;
    world.inactive = u64::MAX;
    world.rails.set_all_absent();
    world.stalls.set_all_absent();
    for l in 0..count {
        let on = loaded.get(l).copied().unwrap_or(false);
        if on {
            world.set_location(l as u8, true, active.get(l).copied().unwrap_or(false));
        }
    }
    world
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of two triangles at height `z`, `size` cm on a side, centred on the origin.
    pub(crate) fn plane(z: f32, size: f32) -> Builder {
        let h = size / 2.0;
        let mut b = Builder::default();
        let p = [Vec3::new(-h, -h, z), Vec3::new(h, -h, z), Vec3::new(h, h, z), Vec3::new(-h, h, z)];
        b.add_mesh(&p, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b
    }

    #[test]
    fn ray_hits_both_sides() {
        let w = plane(100.0, 1000.0).build(300.0);
        let down = w.raycast(Vec3::new(10.0, 20.0, 500.0), Vec3::NEG_Z, 1000.0).unwrap();
        assert!((down.t - 400.0).abs() < 1e-3 && down.normal.z > 0.99, "{down:?}");
        let up = w.raycast(Vec3::new(10.0, 20.0, -50.0), Vec3::Z, 1000.0).unwrap();
        assert!((up.t - 150.0).abs() < 1e-3 && up.normal.z < -0.99, "{up:?}");
        assert!(w.raycast(Vec3::new(10.0, 20.0, 500.0), Vec3::NEG_Z, 300.0).is_none());
        assert!(w.raycast(Vec3::new(900.0, 20.0, 500.0), Vec3::NEG_Z, 1000.0).is_none());
    }

    #[test]
    fn a_location_let_go_leaves_every_query() {
        let mut w = plane(100.0, 1000.0).build(300.0);
        let (from, removals) = (Vec3::new(10.0, 20.0, 500.0), w.removals());
        w.set_location(0, false, false);
        assert!(w.raycast(from, Vec3::NEG_Z, 1000.0).is_none());
        let mut out = Vec::new();
        w.overlap_sphere(Vec3::new(10.0, 20.0, 100.0), 50.0, &mut out);
        assert!(out.is_empty());
        // Only a streamed world counts what leaves its octree.
        assert_eq!(w.removals(), removals);
        w.set_location(0, true, true);
        assert!(w.raycast(from, Vec3::NEG_Z, 1000.0).is_some());
    }

    #[test]
    fn sphere_contacts_report_depth() {
        let w = plane(0.0, 1000.0).build(300.0);
        let mut out = Vec::new();
        w.overlap_sphere(Vec3::new(0.0, 0.0, 30.0), 40.0, &mut out);
        assert_eq!(out.len(), 2, "both triangles touch the centre's foot");
        assert!((out[0].depth - 10.0).abs() < 1e-3 && out[0].normal.z > 0.99);
        w.overlap_sphere(Vec3::new(0.0, 0.0, 50.0), 40.0, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn the_body_takes_one_sphere_and_leaves_floors_out() {
        // A floor at 90 cm and a wall at x = 0; the lower spine 15 cm into
        // the floor and 5 into the wall, the head 10 into the wall.
        let mut b = plane(90.0, 1000.0);
        let p = [Vec3::new(0.0, -500.0, -500.0), Vec3::new(0.0, 500.0, -500.0), Vec3::new(0.0, 500.0, 500.0), Vec3::new(0.0, -500.0, 500.0)];
        b.add_mesh(&p, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(300.0);
        let spheres = [(Vec3::new(20.0, 0.0, 100.0), 25.0), (Vec3::new(10.0, 0.0, 160.0), 20.0)];
        let bound = (spheres[0].0, 78.0);
        let c = w.world_body_contact(&spheres, bound, Vec3::Z, true).unwrap();
        assert!((c.depth - 10.0).abs() < 1e-3 && c.normal.x > 0.99 && c.point.distance(Vec3::new(0.0, 0.0, 160.0)) < 1e-3, "{c:?}");
        // With the floor counted, the human takes the deepest, an AI the shallowest.
        let c = w.world_body_contact(&spheres, bound, Vec3::Y, true).unwrap();
        assert!((c.depth - 15.0).abs() < 1e-3 && c.normal.z > 0.99, "{c:?}");
        let c = w.world_body_contact(&spheres, bound, Vec3::Y, false).unwrap();
        assert!((c.depth - 10.0).abs() < 1e-3 && c.normal.x > 0.99, "{c:?}");
        // Behind the wall (its front is +x), still pushed out of the front:
        // 10 cm behind with a 25 cm sphere is 35 cm deep.
        let behind = [(Vec3::new(-10.0, 0.0, 300.0), 25.0)];
        let c = w.world_body_contact(&behind, (behind[0].0, 78.0), Vec3::Z, true).unwrap();
        assert!((c.depth - 35.0).abs() < 1e-3 && c.normal.x > 0.99, "{c:?}");
    }

    #[test]
    fn hull_roles_from_names() {
        assert_eq!(hull_role("mdl_ARA1_bcvolume_1010_CollideModel_ProgMesh"), TRIGGER);
        assert_eq!(hull_role("mdl_A_ARA1_Unload_0_CollideModel_ProgMesh"), TRIGGER);
        assert_eq!(hull_role("mdl_ARA1_RaceRideState_0_CollideModel_ProgMesh"), TRIGGER);
        assert_eq!(hull_role("mdl_D_challenge_reset_plane_s_1000_CollideModel_ProgMesh"), RESET);
        assert_eq!(hull_role("mdl_DRA4_start_resetplane_1000_CollideModel_ProgMesh"), RESET);
        assert_eq!(hull_role("mdl_DRA4_fencing_collision_1003_CollideModel_ProgMesh"), 0);
        assert_eq!(hull_role("mdl_ARA1_stump_redwood_a_2000_CollideModel_ConvexHull"), 0);
    }

    #[test]
    fn triggers_are_not_solid() {
        let mut b = plane(0.0, 1000.0);
        let p = [Vec3::new(-100.0, 0.0, -100.0), Vec3::new(100.0, 0.0, -100.0), Vec3::new(0.0, 0.0, 400.0)];
        b.add_mesh(&p, None, [[0, 1, 2]], 0, 0, HULL | TRIGGER);
        let w = b.build(300.0);
        let mut out = Vec::new();
        w.overlap_sphere(Vec3::new(0.0, 10.0, 100.0), 40.0, &mut out);
        assert!(out.is_empty());
        assert!(w.touches(Vec3::new(0.0, 10.0, 100.0), 40.0, TRIGGER));
        assert!(!w.touches(Vec3::new(0.0, 10.0, 100.0), 40.0, RESET));
        let hit = w.raycast(Vec3::new(0.0, -100.0, 50.0), Vec3::Y, 500.0);
        assert!(hit.is_none());
    }

    /// A tree: a solid trunk and touch-only foliage; the foliage's touch
    /// counts only when the trunk isn't in reach, and the scripts can take
    /// the whole instance away.
    #[test]
    fn touches_pick_one_part_and_instances_turn_off() {
        let mut b = plane(0.0, 1000.0);
        let wall = |x: f32| [Vec3::new(x, -100.0, -100.0), Vec3::new(x, 100.0, -100.0), Vec3::new(x, 0.0, 400.0)];
        let tree = (8, 5);
        b.source(Source { instance: tree, part: 0, block: Some((8, 1)) }, Mat4::IDENTITY);
        b.add_mesh(&wall(0.0), None, [[0, 1, 2]], 0, 0, HULL | OBJECT | TOUCH);
        b.source(Source { instance: tree, part: 1, block: Some((8, 1)) }, Mat4::IDENTITY);
        b.add_mesh(&wall(60.0), None, [[0, 1, 2]], 0, 0, HULL | OBJECT | TRIGGER | TOUCH);
        let mut w = b.build(300.0);
        let at = |x: f32| Vec3::new(x, 0.0, 100.0);
        assert_eq!(w.touched(at(90.0), 40.0).map(|s| s.0.part), Some(1));
        assert_eq!(w.touched(at(30.0), 40.0).map(|s| s.0.part), Some(0), "the solid part wins");
        assert!(w.touched(at(300.0), 40.0).is_none());
        // Untagged parts are the rider's contact's alone, not the world's.
        let mut out = Vec::new();
        w.overlap_sphere(at(30.0), 40.0, &mut out);
        assert!(out.iter().all(|c| w.source(c.tri).is_none()), "objects aren't the world's");
        w.instance_hits(&[(at(30.0), 40.0)], (at(30.0), 40.0), &mut out);
        assert!(out.iter().any(|c| w.source(c.tri).is_some_and(|s| s.part == 0)), "{out:?}");
        w.set_off(tree, true);
        assert!(w.touched(at(30.0), 40.0).is_none());
        w.instance_hits(&[(at(30.0), 40.0)], (at(30.0), 40.0), &mut out);
        assert!(out.is_empty());
        w.set_off(tree, false);
        assert!(w.touched(at(30.0), 40.0).is_some());
    }

    /// A magnet's box stands in for its instance's own parts in the rider's
    /// query: anywhere in its slabs it's met, as part 0, out through the
    /// nearest face.
    #[test]
    fn a_query_box_takes_the_instance_over() {
        let mut b = plane(0.0, 4000.0);
        let gem = (8, 7);
        let wall = [Vec3::new(0.0, -50.0, 0.0), Vec3::new(0.0, 50.0, 0.0), Vec3::new(0.0, 0.0, 100.0)];
        b.source(Source { instance: gem, part: 1, block: None }, Mat4::IDENTITY);
        b.add_mesh(&wall, None, [[0, 1, 2]], 0, 0, HULL | OBJECT | TOUCH);
        let mut w = b.build(300.0);
        let mut out = Vec::new();
        let near = (Vec3::new(20.0, 0.0, 50.0), 30.0);
        w.instance_hits(&[near], near, &mut out);
        assert!(out.iter().any(|c| w.source(c.tri).is_some_and(|s| s.part == 1)));
        w.set_query_box(gem, Some((Vec3::splat(-400.0), Vec3::splat(400.0))));
        w.instance_hits(&[near], near, &mut out);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(w.source(out[0].tri), Some(Source { instance: gem, part: 0, block: None }));
        // Out through the top, the nearest face: 350 to go plus the radius.
        assert!((out[0].depth - 380.0).abs() < 1e-3 && out[0].normal == Vec3::Z, "{:?}", out[0]);
        let far = (Vec3::new(600.0, 0.0, 50.0), 30.0);
        w.instance_hits(&[far], far, &mut out);
        assert!(out.is_empty());
        w.set_query_box(gem, None);
        w.instance_hits(&[near], near, &mut out);
        assert!(out.iter().any(|c| w.source(c.tri).is_some_and(|s| s.part == 1)));
    }

    /// A posed instance collides where its object is now, and no longer
    /// where it was built.
    #[test]
    fn posed_instances_collide_where_they_are() {
        let mut b = plane(0.0, 4000.0);
        let gate = (8, 7);
        b.source(Source { instance: gate, part: 0, block: None }, Mat4::IDENTITY);
        b.add_mesh(&[Vec3::new(0.0, -100.0, -100.0), Vec3::new(0.0, 100.0, -100.0), Vec3::new(0.0, 0.0, 400.0)], None, [[0, 1, 2]], 0, 0, HULL);
        let mut w = b.build(300.0);
        let mut out = Vec::new();
        let at = |x: f32| Vec3::new(x, 0.0, 100.0);
        w.overlap_sphere(at(30.0), 40.0, &mut out);
        assert_eq!(out.len(), 1);
        // Moved 500 cm along x and turned 90° about z: the wall now lies in
        // the plane y = 0 through x = 500.
        let pose = Mat4::from_translation(Vec3::new(500.0, 0.0, 0.0)) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
        w.set_pose(gate, &[pose]);
        w.overlap_sphere(at(30.0), 40.0, &mut out);
        assert!(out.is_empty());
        w.overlap_sphere(Vec3::new(500.0, 30.0, 100.0), 40.0, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0].normal - Vec3::Y).length() < 1e-4 && (out[0].depth - 10.0).abs() < 1e-3, "{:?}", out[0]);
        let hit = w.raycast(Vec3::new(500.0, -300.0, 100.0), Vec3::Y, 1000.0).unwrap();
        assert!((hit.t - 300.0).abs() < 1e-3 && hit.normal.y < -0.99, "{hit:?}");
        w.clear_pose(gate);
        w.overlap_sphere(at(30.0), 40.0, &mut out);
        assert_eq!(out.len(), 1);
        // Posed with copies, it collides at each place, the hits its own.
        let copy = Mat4::from_translation(Vec3::new(1500.0, 0.0, 0.0));
        w.set_poses(gate, &[vec![pose], vec![copy]]);
        w.overlap_sphere(Vec3::new(500.0, 30.0, 100.0), 40.0, &mut out);
        assert_eq!(out.len(), 1);
        w.overlap_sphere(Vec3::new(1530.0, 0.0, 100.0), 40.0, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(w.source(out[0].tri).map(|s| s.instance), Some(gate));
        assert_eq!(out[0].copy, 1);
        let hit = w.raycast(Vec3::new(1400.0, 0.0, 100.0), Vec3::X, 1000.0).unwrap();
        assert_eq!(hit.copy, 1);
    }

    /// An instance posed by its animation alone (flag 0x20 kept) is met
    /// only by queries whose box crosses its box as placed
    /// (`instance_list_query`): posed away from it, its part is out of
    /// reach; moved by a modifier (flag 0x40), only through its object's
    /// moving bounds, each copy through its own box.
    #[test]
    fn posed_instances_keep_their_box_as_placed() {
        let mut b = plane(0.0, 4000.0);
        let gate = (8, 7);
        b.source(Source { instance: gate, part: 0, block: None }, Mat4::IDENTITY);
        b.add_mesh(&[Vec3::new(0.0, -100.0, -100.0), Vec3::new(0.0, 100.0, -100.0), Vec3::new(0.0, 0.0, 400.0)], None, [[0, 1, 2]], 0, 0, HULL);
        let mut w = b.build(300.0);
        w.set_static_box(gate, Vec3::new(-10.0, -100.0, -100.0), Vec3::new(10.0, 100.0, 400.0));
        let pose = Mat4::from_translation(Vec3::new(500.0, 0.0, 0.0)) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
        w.set_pose(gate, &[pose]);
        let mut out = Vec::new();
        w.set_gate(gate, Some(Gate::Placed));
        w.overlap_sphere(Vec3::new(500.0, 30.0, 100.0), 40.0, &mut out);
        assert!(out.is_empty());
        assert!(w.raycast(Vec3::new(500.0, -300.0, 100.0), Vec3::Y, 1000.0).is_none());
        // A query reaching back over the box as placed meets it again.
        w.overlap_sphere(Vec3::new(250.0, 30.0, 300.0), 260.0, &mut out);
        assert_eq!(out.iter().filter_map(|c| w.source(c.tri)).map(|s| s.instance).collect::<Vec<_>>(), vec![gate]);
        let bounds = (Vec3::new(200.0, -300.0, -300.0), Vec3::new(800.0, 300.0, 300.0));
        w.set_gate(gate, Some(Gate::Moving(vec![bounds])));
        w.overlap_sphere(Vec3::new(500.0, 30.0, 100.0), 40.0, &mut out);
        assert_eq!(out.len(), 1);
        // Bounds left behind (or none: a UV scroll alone), nothing met.
        w.set_gate(gate, Some(Gate::Moving(vec![(bounds.0 + Vec3::X * 2000.0, bounds.1 + Vec3::X * 2000.0)])));
        w.overlap_sphere(Vec3::new(500.0, 30.0, 100.0), 40.0, &mut out);
        assert!(out.is_empty());
        w.set_gate(gate, None);
        w.overlap_sphere(Vec3::new(500.0, 30.0, 100.0), 40.0, &mut out);
        assert_eq!(out.len(), 1);
    }

    /// An instance a modifier moves keeps its place in its cell's list
    /// while its bounds stay in the cell; moved to another cell and back
    /// (`octree_move`), it is at the head, before what its block filed
    /// after it.
    #[test]
    fn moved_instances_go_to_the_head_of_their_new_cell() {
        let mut w = plane(0.0, 4000.0).build(300.0);
        let (a, b) = ((8, 1), (8, 2));
        let placed = (Vec3::new(100.0, 100.0, 0.0), Vec3::new(300.0, 300.0, 200.0));
        w.set_static_box(a, placed.0, placed.1);
        w.set_static_box(b, placed.0, placed.1);
        let first = |w: &CollisionWorld| w.instance_walk_cmp((a, 0), (b, 0));
        // The later in the block first.
        assert_eq!(first(&w), std::cmp::Ordering::Greater);
        // Moved within its cell: still where its block filed it.
        let near = (placed.0 + Vec3::splat(10.0), placed.1 + Vec3::splat(10.0));
        w.set_gate(a, Some(Gate::Moving(vec![near])));
        assert_eq!(first(&w), std::cmp::Ordering::Greater);
        // To another cell and back: at the head.
        let far = (placed.0 + Vec3::X * 5000.0, placed.1 + Vec3::X * 5000.0);
        w.set_gate(a, Some(Gate::Moving(vec![far])));
        w.set_gate(a, Some(Gate::Moving(vec![near])));
        assert_eq!(first(&w), std::cmp::Ordering::Less);
        // A location arriving since files its own before it.
        w.set_arrival(9, 1000);
        w.set_static_box((9, 0), placed.0, placed.1);
        assert_eq!(w.instance_walk_cmp((a, 0), ((9, 0), 0)), std::cmp::Ordering::Greater);
    }

    #[test]
    fn triangles_spanning_cells_are_found_everywhere() {
        let w = plane(0.0, 5000.0).build(400.0);
        for x in [-2400.0, -1000.0, 0.0, 1300.0, 2450.0] {
            assert!(w.raycast(Vec3::new(x, x * 0.7, 10.0), Vec3::NEG_Z, 20.0).is_some(), "x = {x}");
        }
    }
}
