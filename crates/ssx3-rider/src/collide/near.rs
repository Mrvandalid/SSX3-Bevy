//! The rider's near set (`Rider+0x860`, `docs/code/world.md`): the patches
//! and instances round the rider, gathered from its box one tick in three
//! (`rider_tick_begin`, `0x120F20`), which the rider's own queries meet in
//! place of the world: the segments (the ground probe, the touchdown's
//! contact, the tumble's probe) and the body's sphere tree
//! (`world_segment_hits`, `0x3339C0`, under `world_segment_pick`,
//! `0x333D98`), and the instance contact (`instance_list_query`,
//! `0x333F20`).
//!
//! A patch gives a query one hit (`patch_segment_hit`, `0x32B1A8`): the
//! first of its triangles met in grid order, the triangle a cache names
//! tried first. The rider keeps two caches, its segments' (`+0x864`) and its
//! body's (`+0x868`). The body's query is a fine grid's for the human player
//! and a coarse one's (3 × 3 quads) for an AI rider (`ridertree_query_new`,
//! `0x32F118`, keeps the human flag at the query's `+0x00`, which
//! `patch_segment_hit` reads as the grid's kind).

use std::collections::HashMap;

use glam::Vec3;
use ssx3_formats::world::model::ObjectId;
use ssx3_formats::world::patch::Patch;

use super::{CollisionWorld, Contact, Hit, NOT_SOLID, PATCH_CELLS, tree_triangle};

/// The squares (cm) the patches and instances are binned on for gathering.
pub(super) const NEAR_CELL: f32 = 2048.0;

/// A segment query's kind (`0x32DBC8`'s `+0x00`, 2 for every rider's
/// segment): the fine grid, each hit refined onto the curved patch.
const SEGMENT: u8 = 2;

/// The sphere tree's query for the human player (`+0x00` 1: the fine grid,
/// not refined) and for an AI rider (0: the coarse grid).
const FINE: u8 = 1;
const COARSE: u8 = 0;

/// A patch's triangles in the world's list: the first (its grid's 162 in
/// order, by quads in rows, the far triangle of each first, less those
/// the builder drops for want of area).
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct PatchGrid {
    pub first_tri: u32,
    /// The location whose block holds the patch.
    pub location: u8,
}

/// The XY squares a box covers.
pub(super) fn cells(lo: Vec3, hi: Vec3) -> impl Iterator<Item = (i32, i32)> {
    let cell = |v: f32| (v / NEAR_CELL).floor() as i32;
    let (x0, x1, y0, y1) = (cell(lo.x), cell(hi.x), cell(lo.y), cell(hi.y));
    (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
}

/// The patches by their boxes (`+0x158`–`+0x16C`).
pub(super) fn patch_bins(patches: &[(u32, Patch)]) -> HashMap<(i32, i32), Vec<u32>> {
    let mut bins: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (k, (_, p)) in patches.iter().enumerate() {
        for cell in cells(Vec3::from(p.bounds_min), Vec3::from(p.bounds_max)) {
            bins.entry(cell).or_default().push(k as u32);
        }
    }
    bins
}

/// `rider_bounds` (`0x11E150`, from every post-step and `rider_place`):
/// the rider's box (`Rider+0x400`, `+0x410`), from its root (`+0x110`)
/// and its frame's side, forward and up (`+0x1A0`, `+0x1B0`, `+0x1C0`):
/// the root and the eight corners ±150 cm along the forward, ±100 across,
/// +250 and −50 along the up (whatever the rider's size), summed in that
/// order. What its near set is gathered in.
pub fn rider_bounds(root: Vec3, side: Vec3, forward: Vec3, up: Vec3) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (root, root);
    for f in [150.0, -150.0] {
        for s in [100.0, -100.0] {
            for u in [250.0, -50.0] {
                let c = root + forward * f + side * s + up * u;
                lo = lo.min(c);
                hi = hi.max(c);
            }
        }
    }
    (lo, hi)
}

/// A rider's near set (`Rider+0x860`, filled by `world_collect_near`,
/// `0x332880`): the patches whose boxes meet its box, and the instances
/// (each place of one, [`super::Hit::copy`]) whose boxes do, as the octree
/// held them then.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NearSet {
    /// The octree's removal count as it was gathered (`+0x04`): a set
    /// gathered before an object left the octree is stale.
    pub gathered_at: u32,
    patches: Vec<u32>,
    instances: Vec<(ObjectId, u8)>,
    /// The spline segments on its third list (`+0x210`, `+0x214`), sorted;
    /// `None` until first gathered (a test world's rider meets every rail).
    splines: Option<Vec<SplineSegment>>,
}

/// The segment index a near set holds a RailModifier's entry (kind 2) by.
pub const RAILMOD: u16 = u16::MAX;

/// A spline's segment as the octree's third list holds it (an entry of
/// kind 1, `world_spline_nearest`'s `spline_segment_nearest`): its spline
/// (location, id) and its index in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct SplineSegment {
    pub spline: (u8, u32),
    pub segment: u16,
}

impl NearSet {
    /// The patches, by their index in the world.
    pub fn patches(&self) -> &[u32] {
        &self.patches
    }

    /// The instances, each with the place it was gathered at.
    pub fn instances(&self) -> &[(ObjectId, u8)] {
        &self.instances
    }

    /// Whether a spline's segment is on the third list, as
    /// `world_spline_nearest` (`0x334148`) meets it: the rail searches go
    /// through the rider's near set alone (`rail_find`, `rail_in_reach`,
    /// `rail_step`, `rider_rail_obstacle`, the handplant's search). Before
    /// any gathering, every one.
    pub fn has_spline(&self, spline: (u8, u32), segment: u16) -> bool {
        self.splines.as_ref().is_none_or(|s| s.binary_search(&SplineSegment { spline, segment }).is_ok())
    }

    /// Whether its third list holds the RailModifier entry (kind 2) of a
    /// spline a script moves (held as segment [`RAILMOD`]).
    pub fn has_railmod(&self, spline: (u8, u32)) -> bool {
        self.has_spline(spline, RAILMOD)
    }

    /// The spline segments on its third list, once gathered.
    pub fn splines(&self) -> Option<&[SplineSegment]> {
        self.splines.as_deref()
    }

    fn has_instance(&self, instance: ObjectId, copy: u8) -> bool {
        self.instances.contains(&(instance, copy))
    }
}

/// The triangle `patch_segment_hit` last returned through a rider's cache
/// (`Rider+0x864`, `+0x868`: 0x10 bytes, the patch, its quad and triangle,
/// and the query's kind), tried first when the same patch comes up again in
/// a query of that kind. `rider_place` clears both.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PatchCache(Option<Cached>);

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct Cached {
    patch: u32,
    /// The quad (row × the grid's width + column) and its triangle (0 the
    /// far one).
    quad: u16,
    which: u8,
    kind: u8,
}

impl PatchCache {
    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// `patch_segment_hit`'s answer from the triangles of `patch` a query
    /// of `kind` meets (quad, triangle, hit): the cached one when the cache
    /// names it for this kind and it is met; otherwise (the cache forgotten
    /// if it named this patch) the first met in grid order, which the cache
    /// then names.
    fn pick<T: Copy>(&mut self, patch: u32, kind: u8, met: &[(u16, u8, T)]) -> Option<T> {
        if let Some(c) = self.0.filter(|c| c.patch == patch && c.kind == kind) {
            if let Some(&(_, _, t)) = met.iter().find(|(q, w, _)| (*q, *w) == (c.quad, c.which)) {
                return Some(t);
            }
            self.0 = None;
        }
        let &(quad, which, t) = met.iter().min_by_key(|(q, w, _)| (*q, *w))?;
        self.0 = Some(Cached { patch, quad, which, kind });
        Some(t)
    }
}

/// Whether two boxes overlap, strictly on every axis (the queries' test).
fn crosses((a, b): (Vec3, Vec3), lo: Vec3, hi: Vec3) -> bool {
    a.x < hi.x && lo.x < b.x && a.y < hi.y && lo.y < b.y && a.z < hi.z && lo.z < b.z
}

/// Whether two boxes meet, the faces included (the gathering's test).
fn meets((a, b): (Vec3, Vec3), lo: Vec3, hi: Vec3) -> bool {
    lo.x <= b.x && a.x <= hi.x && lo.y <= b.y && a.y <= hi.y && lo.z <= b.z && a.z <= hi.z
}

/// A triangle `patch_segment_hit` passes over: its normal's length under
/// 0.1 (1 over it above 10, so the cached normal is the "none" mark).
fn thin([a, b, c]: [Vec3; 3]) -> bool {
    (b - a).cross(c - a).length_squared() < 0.01
}

/// A box round points.
fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
    points.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)))
}

/// A sphere tree query's box (`0x329890`): its spheres', or with none its
/// bound's.
fn query_box(spheres: &[(Vec3, f32)], (centre, radius): (Vec3, f32)) -> (Vec3, Vec3) {
    if spheres.is_empty() {
        return (centre - Vec3::splat(radius), centre + Vec3::splat(radius));
    }
    spheres.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &(c, r)| (lo.min(c - Vec3::splat(r)), hi.max(c + Vec3::splat(r))))
}

impl CollisionWorld {
    /// How many objects have left the octree (its `+0xA0`): the loader's
    /// unloading, a sound trigger's or a camera trigger's removal. A near
    /// set gathered before the last is gathered again at the next tick's
    /// begin.
    pub fn removals(&self) -> u32 {
        self.removals
    }

    /// An object has left the octree ([`Self::removals`]).
    pub fn note_removal(&mut self) {
        self.removals = self.removals.wrapping_add(1);
    }

    /// A location's blocks have arrived as the `arrived`th (the stream's
    /// count of pages read, `ssx3_fx::stream::Cache::arrived` of its base
    /// page, which holds its blocks): its patches and instances are filed
    /// at the heads of their nodes' lists, before those of every location
    /// that arrived earlier.
    pub fn set_arrival(&mut self, location: u8, arrived: u64) {
        if let Some(a) = self.arrivals.get_mut(usize::from(location)) {
            *a = arrived;
        }
    }

    /// When a location's blocks last arrived ([`Self::set_arrival`]).
    fn arrival(&self, location: u8) -> u64 {
        self.arrivals.get(usize::from(location)).copied().unwrap_or(0)
    }

    /// The order the octree's walks meet patches `a` and `b` (the near set's
    /// `+0x110` list, `octree_walk_near` `0x33B210`, and the world queries'
    /// `world_query_hits` `0x335840`): by their cells
    /// (`ssx3_fx::octree::walk_cmp`, each patch filed by its box
    /// `+0x158`–`+0x16C`), then within one cell's list the newest first: the
    /// location that arrived last, then the later in its block.
    fn patch_walk_cmp(&self, a: u32, b: u32) -> std::cmp::Ordering {
        let filed = |k: u32| {
            let p = &self.patches[k as usize].1;
            ssx3_fx::octree::key(Vec3::from(p.bounds_min), Vec3::from(p.bounds_max))
        };
        let newest = |k: u32| (self.arrival(self.patch_grids[k as usize].location), k);
        ssx3_fx::octree::walk_cmp(filed(a), filed(b)).then_with(|| newest(b).cmp(&newest(a)))
    }

    /// The order the octree's walks meet instances `a` and `b` (the near
    /// set's `+0x0C` list): as [`Self::patch_walk_cmp`], each filed by its
    /// box as placed (`+0x60`–`+0x74`), newest first in a cell; one a
    /// modifier moved to another cell by its moving bounds, at that cell's
    /// head as of its last move ([`Self::set_gate`]). A copy of a
    /// MultiSplineModifier's (filed by the scripts at run time, after every
    /// block) by the box it is gathered by, the later copy first.
    pub(super) fn instance_walk_cmp(&self, a: (ObjectId, u8), b: (ObjectId, u8)) -> std::cmp::Ordering {
        let filed = |(id, copy): (ObjectId, u8)| {
            let moving = match self.gates.get(&id) {
                Some(super::Gate::Moving(boxes)) => boxes.get(usize::from(copy)).copied(),
                _ => None,
            };
            let (lo, hi) = moving.or_else(|| self.static_boxes.get(&id).copied()).unwrap_or((Vec3::ZERO, Vec3::ZERO));
            // Moved to another cell (`octree_move`): at its head as of the
            // move, before what the locations arrived by then filed there;
            // still in the cell it was placed in, where its block filed it.
            let placed = (self.arrival(id.0), u64::from(self.instance_rank.get(&id).copied().unwrap_or(id.1)));
            let newest = match (moving, self.refiled.get(&id)) {
                (Some(_), _) if copy > 0 => (u64::MAX, u64::from(copy)),
                (Some(_), Some(&(latest, n))) => (latest, (1 << 32) + n),
                _ => placed,
            };
            (ssx3_fx::octree::key(lo, hi), newest)
        };
        let ((ka, na), (kb, nb)) = (filed(a), filed(b));
        ssx3_fx::octree::walk_cmp(ka, kb).then_with(|| nb.cmp(&na)).then_with(|| b.cmp(&a))
    }

    /// Hits put in the order the walk meets their instances
    /// ([`Self::instance_walk_cmp`]), each instance's own in the order
    /// they came; anything else (patches, a test world's meshes) first, as
    /// it came.
    fn in_walk_order<T>(&self, hits: &mut [T], tri: impl Fn(&T) -> (u32, u8)) {
        hits.sort_by(|a, b| {
            let (ta, ca) = tri(a);
            let (tb, cb) = tri(b);
            match (self.source(ta), self.source(tb)) {
                (Some(sa), Some(sb)) if sa.instance == sb.instance && ca == cb => std::cmp::Ordering::Equal,
                (Some(sa), Some(sb)) => self.instance_walk_cmp((sa.instance, ca), (sb.instance, cb)),
                (None, Some(_)) => std::cmp::Ordering::Less,
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
        });
    }

    /// `world_collect_near` (`0x332880`) into `near` for the box `lo`–`hi`
    /// (the rider's, [`rider_bounds`]): the octree's removal count, the
    /// patches whose boxes (`+0x158`–`+0x16C`) meet it, faces included
    /// (`octree_walk_near` `0x33B210`, `octree_take_near` `0x340888`), and
    /// the instances that collide whose boxes meet it
    /// (`octree_collect_instances`, `0x3304A0`): with flag 0x20 their own
    /// as placed (`+0x60`), with 0x40 their object's moving bounds, each
    /// copy of a MultiSplineModifier by its own; none whose collision the
    /// scripts turned off (their flags 0x60 cleared). No room is checked
    /// (64 patches, 64 instances). Both lists in the walk's order
    /// ([`Self::patch_walk_cmp`], [`Self::instance_walk_cmp`]), which
    /// decides which patch a query's cache names last and which instances'
    /// hits come first. The third list's spline segments: every one filed in a node the walk
    /// takes, its cell grown by 0.2 a side meeting the box, the segment's
    /// own box untested (`ssx3_fx::octree`).
    pub fn gather_near(&self, lo: Vec3, hi: Vec3, near: &mut NearSet) {
        near.gathered_at = self.removals;
        // What a location let go filed has left the octree with its blocks
        // (`chunkresolve_block_unloaded` `0x3AAFE8`; [`Self::set_location`]).
        let mut splines: Vec<SplineSegment> = self.spline_tree.near(lo, hi).into_iter().filter(|s| !self.gone(s.spline.0)).copied().collect();
        // The RailModifiers' entries (kind 2) where their boxes file them.
        splines.extend(self.rails.railmods_near(lo, hi).chain(self.stalls.railmods_near(lo, hi)).map(|spline| SplineSegment { spline, segment: RAILMOD }));
        splines.sort_unstable();
        splines.dedup();
        near.splines = Some(splines);
        near.patches.clear();
        near.instances.clear();
        for cell in cells(lo, hi) {
            for &k in self.patch_bins.get(&cell).into_iter().flatten() {
                if self.gone(self.patch_grids[k as usize].location) {
                    continue;
                }
                let p = &self.patches[k as usize].1;
                if meets((Vec3::from(p.bounds_min), Vec3::from(p.bounds_max)), lo, hi) {
                    near.patches.push(k);
                }
            }
            for &id in self.instance_bins.get(&cell).into_iter().flatten() {
                if self.off.contains(&id) || self.gone(id.0) || matches!(self.gates.get(&id), Some(super::Gate::Moving(_))) {
                    continue;
                }
                if self.static_boxes.get(&id).is_some_and(|&b| meets(b, lo, hi)) {
                    near.instances.push((id, 0));
                }
            }
        }
        for (&id, gate) in &self.gates {
            if let super::Gate::Moving(boxes) = gate
                && !self.off.contains(&id)
                && !self.gone(id.0)
            {
                for (copy, &b) in boxes.iter().enumerate() {
                    if meets(b, lo, hi) {
                        near.instances.push((id, copy as u8));
                    }
                }
            }
        }
        near.patches.sort_unstable();
        near.patches.dedup();
        near.patches.sort_by(|&a, &b| self.patch_walk_cmp(a, b));
        near.instances.sort_unstable();
        near.instances.dedup();
        near.instances.sort_by(|&a, &b| self.instance_walk_cmp(a, b));
    }

    /// Whether a query with the box `lo`–`hi` takes patch `k` from a near
    /// set (`world_segment_hits`): its flags `+0x0A` with 0x01 and 0x40
    /// (0x40 marks every patch of an activated location,
    /// `worldcache_location_mark_patches` from `zones_location_activate`,
    /// [`Self::set_location`]; flags 8 and 0xA never pass) and its box
    /// crossing the query's.
    fn patch_taken(&self, k: u32, lo: Vec3, hi: Vec3) -> bool {
        let p = &self.patches[k as usize].1;
        (p.header[2] >> 16) & 1 != 0 && !self.inactive(self.patch_grids[k as usize].location) && crosses((Vec3::from(p.bounds_min), Vec3::from(p.bounds_max)), lo, hi)
    }

    /// Whether a query with the box `lo`–`hi` meets an instance's parts at
    /// place `copy` through a near set: the instance gathered there, and
    /// its box crossing the query's (`world_segment_hits`,
    /// `instance_list_query`: flag 0x20 its own as placed, 0x40 its
    /// object's moving bounds).
    fn near_reaches(&self, near: &NearSet, instance: ObjectId, copy: u8, lo: Vec3, hi: Vec3) -> bool {
        near.has_instance(instance, copy) && self.box_reaches(instance, copy, lo, hi)
    }

    /// Whether a query's box crosses an instance's at place `copy`: flag
    /// 0x20 its own as placed (`+0x60`), 0x40 its object's moving bounds
    /// ([`Self::reaches`]).
    fn box_reaches(&self, instance: ObjectId, copy: u8, lo: Vec3, hi: Vec3) -> bool {
        match self.gates.get(&instance) {
            Some(_) => self.reaches(instance, copy, lo, hi),
            None => self.static_boxes.get(&instance).is_none_or(|&b| crosses(b, lo, hi)),
        }
    }

    /// A triangle of patch `k`'s fine grid: its quad (row × 9 + column)
    /// and which of the two (0 the far one, holding the quad's far corner).
    fn fine_cell(&self, k: u32, tri: u32) -> (u16, u8) {
        let base = self.patches[k as usize].0;
        let row = PATCH_CELLS as u32 + 1;
        let v = self.tris[tri as usize].v.map(|v| v - base);
        let (i, j) = (v.iter().map(|v| v % row).min().unwrap_or(0), v.iter().map(|v| v / row).min().unwrap_or(0));
        let far = (j + 1) * row + i + 1;
        ((j * PATCH_CELLS as u32 + i) as u16, u8::from(!v.contains(&far)))
    }

    /// The corners of patch `k`'s coarse triangle `which` of quad `quad`
    /// (3 × 3 quads, each three of the fine grid's cells a side, split as
    /// the fine ones are).
    fn coarse_corners(&self, k: u32, quad: u16, which: u8) -> [Vec3; 3] {
        let base = self.patches[k as usize].0;
        let row = PATCH_CELLS as u32 + 1;
        let (j, i) = (u32::from(quad) / 3, u32::from(quad) % 3);
        let a = base + 3 * j * row + 3 * i;
        let at = |v: u32| self.positions[v as usize];
        if which == 0 { [at(a + 3), at(a + 3 * row + 3), at(a + 3 * row)] } else { [at(a), at(a + 3), at(a + 3 * row)] }
    }

    /// `patch_segment_hit` on patch `k`'s coarse grid for a sphere tree:
    /// the cached triangle first, then each quad whose box crosses the
    /// query's, its far triangle and then the near one; triangles without
    /// area passed over. The contact names the patch's first triangle.
    fn coarse_hit(&self, k: u32, cache: &mut PatchCache, lo: Vec3, hi: Vec3, test: impl Fn([Vec3; 3]) -> Option<Contact>) -> Option<Contact> {
        let named = |c: Contact| Contact { tri: self.patch_grids[k as usize].first_tri, ..c };
        if let Some(c) = cache.0.filter(|c| c.patch == k && c.kind == COARSE) {
            let tri = self.coarse_corners(k, c.quad, c.which);
            if let Some(h) = (!thin(tri)).then(|| test(tri)).flatten() {
                return Some(named(h));
            }
            cache.0 = None;
        }
        for quad in 0..9 {
            let [a, b, c] = self.coarse_corners(k, quad, 0);
            let d = self.coarse_corners(k, quad, 1)[0];
            if !crosses(bounds(&[a, b, c, d]), lo, hi) {
                continue;
            }
            for which in 0..2 {
                let tri = self.coarse_corners(k, quad, which);
                if thin(tri) {
                    continue;
                }
                if let Some(h) = test(tri) {
                    cache.0 = Some(Cached { patch: k, quad, which, kind: COARSE });
                    return Some(named(h));
                }
            }
        }
        None
    }

    /// A rider's segment query (`world_segment_hits`, `0x3339C0`, type 2:
    /// the ground probe, and under `world_segment_pick` the touchdown's
    /// contact and the tumble's probe) against its near set: from each
    /// patch taken ([`Self::patch_taken`]) one hit, the first of its fine
    /// grid's triangles the segment meets in grid order, the cached one
    /// (`Rider+0x864`) first ([`PatchCache`]), moved onto the curved patch
    /// ([`Self::on_surface`]); then every triangle of the instances' tagged
    /// parts it meets, of the instances gathered whose box it crosses
    /// (`instance_query` in mode 2). A test world's plain meshes, neither
    /// patch nor instance, are met wherever they are.
    pub fn near_segment_hits(&self, near: &NearSet, cache: &mut PatchCache, origin: Vec3, dir: Vec3, len: f32, out: &mut Vec<Hit>) {
        self.near_segment_hits_along(near, cache, origin, dir, len, dir * len, out);
    }

    /// [`Self::near_segment_hits`] with the query's own segment (end −
    /// start, as the game computed it), which the refine onto the curved
    /// patch solves along ([`Self::on_surface`]).
    #[allow(clippy::too_many_arguments)]
    pub fn near_segment_hits_along(&self, near: &NearSet, cache: &mut PatchCache, origin: Vec3, dir: Vec3, len: f32, seg: Vec3, out: &mut Vec<Hit>) {
        self.segment_hits_in(Some(near), cache, origin, dir, len, seg, out);
    }

    /// A segment query (type 2) against the world as `world_query_pick`
    /// (`0x336318`) makes it, through the octree rather than a near set
    /// (`world_query_hits`, its patches by `world_query_patch` `0x335428`
    /// with the caller's cache): as [`Self::near_segment_hits`], every patch
    /// and instance whose box the segment's crosses taken. The camera
    /// object's ground clearance (`0x15EE70`, its cache `+0x480`) and line
    /// of sight (no cache).
    pub fn world_segment_hits(&self, cache: &mut PatchCache, origin: Vec3, dir: Vec3, len: f32, out: &mut Vec<Hit>) {
        self.segment_hits_in(None, cache, origin, dir, len, dir * len, out);
    }

    /// [`Self::near_segment_hits_along`] through `near`, or with none the
    /// world.
    #[allow(clippy::too_many_arguments)]
    fn segment_hits_in(&self, near: Option<&NearSet>, cache: &mut PatchCache, origin: Vec3, dir: Vec3, len: f32, seg: Vec3, out: &mut Vec<Hit>) {
        out.clear();
        let end = origin + dir * len;
        let (lo, hi) = (origin.min(end), origin.max(end));
        let mut met = Vec::new();
        self.ray_hits(origin, dir, len, |f| f & NOT_SOLID == 0, &mut met);
        met.sort_unstable_by(|a, b| a.tri.cmp(&b.tri).then(a.copy.cmp(&b.copy)).then(a.t.total_cmp(&b.t)));
        met.dedup_by_key(|h| (h.tri, h.copy));
        let mut on = Vec::new();
        let patches = match near {
            Some(near) => near.patches.clone(),
            None => {
                // Only a patch the segment meets can give a hit.
                let mut v: Vec<u32> = met.iter().filter_map(|h| self.patch_index(h.tri)).collect();
                v.sort_unstable();
                v.dedup();
                v.sort_by(|&a, &b| self.patch_walk_cmp(a, b));
                v
            }
        };
        for k in patches {
            if !self.patch_taken(k, lo, hi) {
                continue;
            }
            on.clear();
            on.extend(met.iter().filter(|h| self.patch_index(h.tri) == Some(k) && !thin(self.corners(h.tri))).map(|h| {
                let (quad, which) = self.fine_cell(k, h.tri);
                (quad, which, *h)
            }));
            if let Some(h) = cache.pick(k, SEGMENT, &on) {
                out.push(self.on_surface(&h, origin, seg));
            }
        }
        // An instance's part in its own frame as `instance_query` meets it
        // (the segment into the frame, `segquery_triangle` with the stored
        // normal, the hit back out): the fraction, the point and the
        // normal the game's arithmetic gives, or none.
        let mut local: Option<(usize, Vec3, Vec3)> = None;
        for h in &met {
            let taken = match (self.source(h.tri), near) {
                (Some(s), Some(near)) => self.near_reaches(near, s.instance, h.copy, lo, hi),
                (Some(s), None) => self.box_reaches(s.instance, h.copy, lo, hi),
                (None, _) => self.patch_index(h.tri).is_none(),
            };
            if !taken {
                continue;
            }
            match self.local(h.tri).filter(|_| h.copy == 0 && self.tris[h.tri as usize].flags & super::MOVED == 0) {
                Some((k, mesh, t)) => {
                    if local.is_none_or(|l| l.0 != k) {
                        let (s, d) = mesh.frame.segment_into(origin, seg);
                        local = Some((k, s, d));
                    }
                    let (_, s, d) = local.unwrap();
                    if let Some((f, point, outward)) = mesh.segment(t, s, d) {
                        let normal = if crate::fpu::dot3(outward, seg) > 0.0 { -outward } else { outward };
                        out.push(Hit { t: f * len, point, normal, face_normal: normal, outward, ..*h });
                    }
                }
                None => out.push(*h),
            }
        }
        let patches = out.iter().take_while(|h| self.source(h.tri).is_none()).count();
        self.in_walk_order(&mut out[patches..], |h| (h.tri, h.copy));
    }

    /// The body's sphere tree against a rider's near set (`ridertree_query_new`
    /// `0x32F118` through `world_segment_pick`, `0x333D98`: the ground's,
    /// the air's and the rail's body collisions and the tumble's; see
    /// `docs/code/crash.md`): `spheres` (centre, radius; the query's box is
    /// theirs) and the tree's `bound` (its centre the first sphere's). Per
    /// triangle (`ridertree_triangle`, `0x329C88`, [`super::tree_triangle`]):
    /// passed over when its front lies within 0.8 of `reference` (the drawn
    /// rider's up in the air, the ground's normal riding: floors aren't the
    /// body's), the bound within reach; of the spheres within reach of the
    /// plane that touch it, the one deepest behind it, pushed out of the
    /// front. From each patch taken one contact, the
    /// first of its triangles met in grid order, the cached one
    /// (`Rider+0x868`) first: for the human player of the fine grid, for an
    /// AI rider of the coarse grid (3 × 3 quads); then the instances' tagged
    /// parts, every triangle met, their sphere trees and boxes, of the
    /// instances gathered whose box the query's crosses. Of the hits the one
    /// whose depth is nearest the query's value (`0x32F388`: twice the
    /// bound's radius for the human, the deepest; −1 for an AI rider, the
    /// shallowest), at equal distance an instance's over a patch's, then the
    /// lower id.
    #[allow(clippy::too_many_arguments)]
    pub fn near_body_contact(&self, near: &NearSet, cache: &mut PatchCache, spheres: &[(Vec3, f32)], bound: (Vec3, f32), reference: Vec3, human: bool) -> Option<Contact> {
        self.tree_contact_in(Some(near), cache, spheres, bound, reference, human)
    }

    /// A sphere tree's query against the world as `world_query_pick`
    /// (`0x336318`) makes it, through the octree rather than a near set
    /// (`world_query_hits` `0x335840`, its patches by `world_query_patch`
    /// `0x335428`, with no cache): as [`Self::near_body_contact`], every
    /// patch and instance whose box the query's crosses taken. The lost
    /// board's (`lost_board_collide`, `0x137138`, which makes its query with
    /// the human flag clear whoever rides: the coarse grid, the shallowest
    /// hit).
    pub fn world_body_contact(&self, spheres: &[(Vec3, f32)], bound: (Vec3, f32), reference: Vec3, human: bool) -> Option<Contact> {
        self.tree_contact_in(None, &mut PatchCache::default(), spheres, bound, reference, human)
    }

    /// [`Self::near_body_contact`] through `near`, or with none the world.
    #[allow(clippy::too_many_arguments)]
    fn tree_contact_in(&self, near: Option<&NearSet>, cache: &mut PatchCache, spheres: &[(Vec3, f32)], bound: (Vec3, f32), reference: Vec3, human: bool) -> Option<Contact> {
        let (lo, hi) = query_box(spheres, bound);
        let mut all = Vec::new();
        self.tree_hits(spheres, bound, reference, |f| f & NOT_SOLID == 0, &mut all);
        let mut hits = Vec::new();
        let mut on = Vec::new();
        let patches = match near {
            Some(near) => near.patches.clone(),
            None => {
                let mut v: Vec<u32> = cells(lo, hi).filter_map(|cell| self.patch_bins.get(&cell)).flatten().copied().collect();
                v.sort_unstable();
                v.dedup();
                v.sort_by(|&a, &b| self.patch_walk_cmp(a, b));
                v
            }
        };
        for k in patches {
            if !self.patch_taken(k, lo, hi) {
                continue;
            }
            let hit = if human {
                on.clear();
                on.extend(all.iter().filter(|c| (c.tri as usize) < self.tris.len() && self.patch_index(c.tri) == Some(k) && !thin(self.corners(c.tri))).map(|c| {
                    let (quad, which) = self.fine_cell(k, c.tri);
                    (quad, which, *c)
                }));
                cache.pick(k, FINE, &on)
            } else {
                self.coarse_hit(k, cache, lo, hi, |tri| tree_triangle(tri, spheres, bound, reference, false))
            };
            hits.extend(hit);
        }
        for c in &all {
            let taken = match (self.source(c.tri), near) {
                (Some(s), Some(near)) => self.near_reaches(near, s.instance, c.copy, lo, hi),
                (Some(s), None) => self.box_reaches(s.instance, c.copy, lo, hi),
                (None, _) => (c.tri as usize) < self.tris.len() && self.patch_index(c.tri).is_none(),
            };
            if taken {
                hits.push(*c);
            }
        }
        let patches = hits.iter().take_while(|c| self.source(c.tri).is_none()).count();
        self.in_walk_order(&mut hits[patches..], |c| (c.tri, c.copy));
        let target = if human { 2.0 * bound.1 } else { -1.0 };
        self.pick_nearest(hits, |c| c.depth, |c| c.tri, target)
    }

    /// A world query's hits (`world_query_pick`, `0x336318`, through
    /// `world_query_patch` `0x335428` with no cache: `rider_place`, the
    /// landing predictor) held to one a patch, as `patch_segment_hit`
    /// gives them: of each patch's triangles met, the first in grid order;
    /// triangles whose normal is under 0.1 long passed over. Only a patch
    /// `world_query_patch` takes gives one: its flags with 0x01 and 0x40
    /// (its location activated, not merely in memory) and its box crossing
    /// the query's `lo`–`hi` (the segment's own bounds) strictly. Hits on
    /// anything else stay. `hits` must hold every triangle the query
    /// takes (a one-sided query's skipped ones already out).
    pub fn one_hit_a_patch(&self, hits: &mut Vec<Hit>, lo: Vec3, hi: Vec3) {
        hits.retain(|h| self.patch_index(h.tri).is_none_or(|k| self.patch_taken(k, lo, hi)));
        let mut first: HashMap<u32, u32> = HashMap::new();
        for h in hits.iter() {
            if let Some(k) = self.patch_index(h.tri)
                && !thin(self.corners(h.tri))
            {
                let tri = first.entry(k).or_insert(h.tri);
                *tri = (*tri).min(h.tri);
            }
        }
        hits.retain(|h| self.patch_index(h.tri).is_none_or(|k| first.get(&k) == Some(&h.tri)));
    }

    /// `world_segment_pick`'s choice (`0x333D98`): the hit whose value is
    /// nearest `target`; at equal distance an instance's over a patch's,
    /// then the lower id ([`Self::pick_rank`]).
    pub fn pick_nearest<T>(&self, hits: impl IntoIterator<Item = T>, value: impl Fn(&T) -> f32, tri: impl Fn(&T) -> u32, target: f32) -> Option<T> {
        let mut best: Option<(f32, T)> = None;
        for h in hits {
            let d = (value(&h) - target).abs();
            let better = match &best {
                None => true,
                Some((bd, b)) => d < *bd || (d == *bd && self.pick_rank(tri(&h)) < self.pick_rank(tri(b))),
            };
            if better {
                best = Some((d, h));
            }
        }
        best.map(|(_, h)| h)
    }

    /// The rider's contact against the untagged instance parts through its
    /// near set (`rider_instance_query`, `0x104E70`: `instance_list_query`
    /// in mode 1 over the instances gathered, each whose box the query's
    /// crosses), as [`Self::instance_hits`] meets them, up to 64.
    pub fn near_instance_hits(&self, near: &NearSet, spheres: &[(Vec3, f32)], bound: (Vec3, f32), out: &mut Vec<Contact>) {
        let (lo, hi) = query_box(spheres, bound);
        self.instance_hits_all(spheres, bound, out);
        out.retain(|c| self.source(c.tri).is_some_and(|s| self.near_reaches(near, s.instance, c.copy, lo, hi)));
        self.in_walk_order(out, |c| (c.tri, c.copy));
        out.truncate(64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_tries_its_triangle_first_and_forgets_a_miss() {
        let mut cache = PatchCache::default();
        // Two triangles of patch 3 met: the first in grid order is taken
        // and named.
        assert_eq!(cache.pick(3, SEGMENT, &[(5, 1, 'b'), (4, 1, 'a')]), Some('a'));
        // Met again with a triangle before it: the cached one still wins.
        assert_eq!(cache.pick(3, SEGMENT, &[(0, 0, 'z'), (4, 1, 'a')]), Some('a'));
        // A query of another kind doesn't use it.
        assert_eq!(cache.pick(3, FINE, &[(0, 0, 'z'), (4, 1, 'a')]), Some('z'));
        assert_eq!(cache.0.map(|c| c.kind), Some(FINE));
        // Not met: forgotten, and nothing met leaves nothing named.
        assert_eq!(cache.pick::<char>(3, FINE, &[]), None);
        assert_eq!(cache, PatchCache::default());
        // Another patch's hit replaces it; a miss on a third leaves it.
        cache.pick(3, SEGMENT, &[(1, 0, 'x')]);
        cache.pick(7, SEGMENT, &[(2, 0, 'y')]);
        assert_eq!(cache.0.map(|c| c.patch), Some(7));
        cache.pick::<char>(9, SEGMENT, &[]);
        assert_eq!(cache.0.map(|c| c.patch), Some(7));
    }

    #[test]
    fn the_box_is_the_corners_about_the_root() {
        let (lo, hi) = rider_bounds(Vec3::new(10.0, 20.0, 30.0), Vec3::Y, Vec3::X, Vec3::Z);
        assert_eq!(lo, Vec3::new(-140.0, -80.0, -20.0));
        assert_eq!(hi, Vec3::new(160.0, 120.0, 280.0));
    }
}
