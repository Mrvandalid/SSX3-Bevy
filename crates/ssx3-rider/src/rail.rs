//! Rails: the splines (`docs/formats/world.md` §6) flagged to grind or to
//! stall on, sampled into polylines with a grid for nearest-point queries.
//! The flags come from the location's scripts (`scripts_block_link`,
//! `0x3AC828`, [`ssx3_formats::world::script::SplineFlags`]), each query
//! taking those with its mask (`world_spline_nearest`, `0x334148`).

use std::sync::Arc;
use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3};
use ssx3_formats::world::model::ObjectId;
use ssx3_formats::world::script::SplineFlags;
use ssx3_formats::world::{World, names};

use crate::collide::NearSet;

/// Spacing of the polyline samples (cm).
const STEP: f32 = 25.0;
/// Grid cell size (cm).
const CELL: f32 = 1000.0;

/// The rail queries' mask: the splines to grind.
pub const RAIL: u16 = 1;
/// The stall query's mask (`crate::stall`): the splines to handplant on.
pub const STALL_SPOT: u16 = 2;
/// A rail whose drift pushes twice as hard (`rail_step`); no spline on the
/// disc has it.
pub const PUSHED: u16 = 4;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Rail {
    pub name: String,
    pub location: u8,
    pub points: Vec<Vec3>,
    /// Distance along the rail at each point (cm).
    pub dist: Vec<f32>,
    /// The spline it came from (location, id), if one.
    pub spline: Option<(u8, u32)>,
    /// Its surface type (the spline's `+0x28`, from the scripts): a rider's
    /// `Rider+0x438` while on it.
    pub surface: u16,
    /// Its flags from the scripts ([`RAIL`], [`STALL_SPOT`], [`PUSHED`]).
    pub flags: u16,
    /// The spline's segment each chord samples (empty for a rail made
    /// without a spline): what a near set holds it by.
    pub chord_segments: Vec<u16>,
    /// The spline's segments as the game searches them
    /// ([`Cubic::nearest`]); empty for a rail made of points alone.
    pub cubics: Vec<Cubic>,
}

/// A spline segment as `spline_segment_nearest` (`0x334BF0`) takes it:
/// P(t) = A t³ + B t² + C t + D (`+0x10`–`+0x40`) and its box (`+0x6C`,
/// `+0x78`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cubic {
    /// A, B, C, D.
    pub coeffs: [Vec3; 4],
    pub lo: Vec3,
    pub hi: Vec3,
    /// The distance along the rail's points where it starts, and its
    /// length there: a hit's `s`.
    pub start: f32,
    pub length: f32,
}

/// The golden section's steps (gp−0x2D70, gp−0x2D6C) and the interval it
/// stops at (gp−0x2D68).
const GOLD_LO: f32 = 0.381966;
const GOLD_HI: f32 = 0.618034;
const GOLD_END: f32 = 0.0005;

impl Cubic {
    /// The coefficients × (x, y, z, w) as the VU0 multiplies a matrix by a
    /// vector (`vmulax`, `vmadday`, `vmaddaz`, `vmaddw`): ((A x + B y) +
    /// C z) + D w, lane by lane.
    fn times(&self, x: f32, y: f32, z: f32, w: f32) -> Vec3 {
        use crate::fpu::{add3, scale3};
        let [a, b, c, d] = self.coeffs;
        add3(add3(add3(scale3(a, x), scale3(b, y)), scale3(c, z)), scale3(d, w))
    }

    /// P(t) as the game evaluates it: (t³, t², t, 1), t² = t·t and t³ =
    /// t·t² by `mul.s`.
    pub fn at(&self, t: f32) -> Vec3 {
        use crate::fpu::mul;
        let t2 = mul(t, t);
        self.times(mul(t, t2), t2, t, 1.0)
    }

    /// The unit tangent (`0x335344`): (3t², 2t, 1, 0), 3t² as t × (t × 3),
    /// normalised by `vrsqrt`.
    pub fn tangent(&self, t: f32) -> Vec3 {
        use crate::fpu::{dot3, fadd, mul, scale3, vrsqrt};
        let v = self.times(mul(t, mul(t, 3.0)), fadd(t, t), 1.0, 0.0);
        let l = dot3(v, v);
        if l == 0.0 { Vec3::X } else { scale3(v, vrsqrt(l)) }
    }

    /// `spline_segment_nearest` (`0x334BF0`) for a query box (`lo`, `hi`)
    /// about `p`: none when the segment's box doesn't cross it; else the
    /// distance to P(0) and to the four chords P(k/4)–P((k+1)/4) (the
    /// projection clamped to the chord; the earlier kept on a tie) pick
    /// the interval ([0, 0.75] for P(0) or the first chord, [0, 1] the
    /// second, [0.25, 1] the last two: `0x48DED0`, `0x48DEE8`), and a
    /// golden-section search runs until it is 0.0005 or less, or 24
    /// steps: the last point it measured, its distance and t.
    pub fn nearest(&self, p: Vec3, lo: Vec3, hi: Vec3) -> Option<(Vec3, f32, f32)> {
        if self.lo.cmpgt(hi).any() || lo.cmpgt(self.hi).any() {
            return None;
        }
        Some(self.nearest_in(p))
    }

    /// The segment's rows through a motion matrix (`railmod_nearest`
    /// `0x35C160`: A, B, C as directions, D as the place, each by the
    /// VU0's matrix product); its box and place along the rail kept.
    pub fn moved(&self, m: Mat4) -> Cubic {
        use crate::fpu::{add3, scale3};
        let by = |v: Vec3, w: f32| add3(add3(add3(scale3(m.x_axis.truncate(), v.x), scale3(m.y_axis.truncate(), v.y)), scale3(m.z_axis.truncate(), v.z)), scale3(m.w_axis.truncate(), w));
        let [a, b, c, d] = self.coeffs;
        Cubic { coeffs: [by(a, 0.0), by(b, 0.0), by(c, 0.0), by(d, 1.0)], ..*self }
    }

    /// [`Cubic::nearest`]'s search with no box to cross (as
    /// `railmod_nearest`, `0x35C160`, searches a moved rail's segments).
    pub fn nearest_in(&self, p: Vec3) -> (Vec3, f32, f32) {
        // In the game's arithmetic: the distances by the VU0 (`vsub`, its
        // dot, `vsqrt`), the chord's share by `div.s`, the steps by
        // `mul.s`/`add.s`/`sub.s`.
        use crate::fpu::{add3, dot3, fadd, fdiv, fsub, mul, scale3, sub3, vlen};
        let mut prev = self.at(0.0);
        let (mut best, mut k) = (vlen(sub3(p, prev)), 0);
        for i in 1..5 {
            let cur = self.at(mul(i as f32, 0.25));
            let chord = sub3(cur, prev);
            let f = fdiv(dot3(sub3(p, prev), chord), dot3(chord, chord));
            let f = if 0.0 <= f { f.min(1.0) } else { 0.0 };
            let d = vlen(sub3(p, add3(prev, scale3(chord, f))));
            if d < best {
                (best, k) = (d, i);
            }
            prev = cur;
        }
        let (mut a, mut b) = ([0.0, 0.0, 0.0, 0.25, 0.25][k], [0.75, 0.75, 1.0, 1.0, 1.0][k]);
        let measure = |t: f32| {
            let q = self.at(t);
            (q, vlen(sub3(q, p)))
        };
        let span = fsub(b, a);
        let (mut c, mut d) = (fadd(a, mul(span, GOLD_LO)), fadd(a, mul(span, GOLD_HI)));
        let (mut fc, mut fd) = (measure(c).1, measure(d).1);
        let (mut point, mut dist, mut t) = (self.at(b), fd, d);
        for _ in 0..24 {
            if fsub(b, a).abs() <= GOLD_END {
                break;
            }
            if fd < fc {
                let x = fadd(mul(d, GOLD_HI), mul(b, GOLD_LO));
                (point, dist) = measure(x);
                (a, c, fc, d, fd, t) = (c, d, fd, x, dist, x);
            } else {
                let x = fadd(mul(c, GOLD_HI), mul(a, GOLD_LO));
                (point, dist) = measure(x);
                (b, d, fd, c, fc, t) = (d, c, fc, x, dist, x);
            }
        }
        (point, dist, t)
    }
}

impl Rail {
    pub fn new(name: String, location: u8, points: Vec<Vec3>) -> Self {
        let mut dist = vec![0.0; points.len()];
        for i in 1..points.len() {
            dist[i] = dist[i - 1] + points[i].distance(points[i - 1]);
        }
        Rail { name, location, points, dist, spline: None, surface: 0, flags: RAIL, chord_segments: Vec::new(), cubics: Vec::new() }
    }

    pub fn length(&self) -> f32 {
        self.dist.last().copied().unwrap_or(0.0)
    }

    fn segment(&self, s: f32) -> usize {
        self.dist.partition_point(|&d| d <= s).clamp(1, self.points.len().max(2) - 1) - 1
    }

    /// The point `s` cm along the rail, clamped to its ends.
    pub fn at(&self, s: f32) -> Vec3 {
        let i = self.segment(s);
        let (a, b) = (self.points[i], self.points[i + 1]);
        let len = self.dist[i + 1] - self.dist[i];
        if len <= 0.0 { a } else { a.lerp(b, ((s - self.dist[i]) / len).clamp(0.0, 1.0)) }
    }

    /// The unit direction of travel at `s`, from start to end.
    pub fn tangent(&self, s: f32) -> Vec3 {
        let i = self.segment(s);
        (self.points[i + 1] - self.points[i]).normalize_or(Vec3::X)
    }
}

/// The closest point of a rail to a query.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RailHit {
    pub rail: usize,
    /// Distance along the rail (cm).
    pub s: f32,
    pub point: Vec3,
    pub dist: f32,
    /// The rail's unit tangent there (the hit's normal, `+0x10`): the
    /// cubic's, or the chord's for a rail of points.
    pub tangent: Vec3,
}

/// Rail pieces (rail, chord or cubic) by the squares their boxes cross.
type Bins = HashMap<(i32, i32), Vec<(u32, u32)>>;

#[derive(Default, Clone)]
pub struct Rails {
    /// Each shared by the copies (a replay's keyframes) until one moves.
    pub rails: Vec<Arc<Rail>>,
    /// The rails' chords by their boxes; built once, so shared by the copies.
    grid: Arc<Bins>,
    /// The rails' cubics by their boxes, likewise.
    cubic_grid: Arc<Bins>,
    /// Rails a script moves (a RailModifier): left out of the grid, with
    /// their points where the spline put them, the motion carrying them
    /// to where they are, and the box their entry is filed by.
    moving: HashMap<usize, Moving>,
    /// Each RailModifier's rail's instance and the model object it names
    /// (its parameter 2, −1 none): the hit's `+0x50` and `+0x5C`
    /// (`railmod_nearest`, `0x35C160`); static rails have none.
    owners: HashMap<usize, (ObjectId, i32)>,
    /// Rails a script turned off (native 35): not found.
    off: std::collections::HashSet<usize>,
    /// The static rails by their spline, as built.
    by_spline: Arc<HashMap<(u8, u32), usize>>,
    /// The locations whose blocks aren't in memory, a bit each: their
    /// rails left the octree with them (`chunkresolve_block_unloaded`
    /// `0x3AAFE8`, kind 8; [`crate::collide::CollisionWorld::set_location`]).
    absent: u64,
}

/// A RailModifier's rail (`railmod_new`, `0x35B1D0`): its points as the
/// spline put them, its motion matrix now (`railmod_motion_matrix`
/// `0x35C068`: the rest matrix's inverse, then the model object's matrix
/// now) and its entry's box (`+0x10`/`+0x20`, kind 2 in the octree: the
/// instance's box ± 100 cm at the start, then the object's moving bounds ±
/// 100 cm each tick it has them, `railmod_bounds` `0x35BB08`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Moving {
    built: Vec<Vec3>,
    motion: Mat4,
    item: (Vec3, Vec3),
}

/// What a race changes of the rails ([`Rails::saved_into`]): the ones a
/// script moves or attached (shared until one moves again), how many there
/// are, and which are off or owned.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct RailsSaved {
    len: usize,
    moved: Vec<(usize, Arc<Rail>)>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    moving: HashMap<usize, Moving>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    owners: HashMap<usize, (ObjectId, i32)>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    off: std::collections::HashSet<usize>,
    absent: u64,
}

impl Rails {
    /// A snapshot of what a race changes ([`RailsSaved`]) into `s`: every
    /// rail but those a script moves or attached stays as built (only
    /// [`Rails::move_rail`] changes one, and only [`Rails::attach`] adds).
    pub fn saved_into(&self, s: &mut RailsSaved) {
        s.len = self.rails.len();
        s.moved.clear();
        s.moved.extend(self.moving.keys().map(|&k| (k, self.rails[k].clone())));
        s.moved.sort_unstable_by_key(|m| m.0);
        s.moving.clone_from(&self.moving);
        s.owners.clone_from(&self.owners);
        s.off.clone_from(&self.off);
        s.absent = self.absent;
    }

    /// Back as [`Rails::saved_into`] took it.
    pub fn load(&mut self, s: &RailsSaved) {
        self.rails.truncate(s.len);
        for (k, r) in &s.moved {
            match self.rails.get_mut(*k) {
                Some(x) => x.clone_from(r),
                None => {
                    debug_assert_eq!(*k, self.rails.len());
                    self.rails.push(r.clone());
                }
            }
        }
        debug_assert_eq!(self.rails.len(), s.len);
        self.moving.clone_from(&s.moving);
        self.owners.clone_from(&s.owners);
        self.off.clone_from(&s.off);
        self.absent = s.absent;
    }

    pub fn new(rails: Vec<Rail>) -> Self {
        let mut grid: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
        let mut cubic_grid: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
        for (r, rail) in rails.iter().enumerate() {
            for (i, c) in rail.cubics.iter().enumerate() {
                let (lo, hi) = (cell(c.lo.truncate()), cell(c.hi.truncate()));
                for x in lo.0..=hi.0 {
                    for y in lo.1..=hi.1 {
                        cubic_grid.entry((x, y)).or_default().push((r as u32, i as u32));
                    }
                }
            }
            if !rail.cubics.is_empty() {
                continue;
            }
            for i in 0..rail.points.len().saturating_sub(1) {
                let (a, b) = (rail.points[i].truncate(), rail.points[i + 1].truncate());
                let (lo, hi) = (cell(a.min(b)), cell(a.max(b)));
                for x in lo.0..=hi.0 {
                    for y in lo.1..=hi.1 {
                        grid.entry((x, y)).or_default().push((r as u32, i as u32));
                    }
                }
            }
        }
        let by_spline = rails.iter().enumerate().filter_map(|(k, r)| Some((r.spline?, k))).collect();
        Rails { rails: rails.into_iter().map(Arc::new).collect(), grid: Arc::new(grid), cubic_grid: Arc::new(cubic_grid), moving: HashMap::new(), owners: HashMap::new(), off: Default::default(), by_spline: Arc::new(by_spline), absent: 0 }
    }

    /// The rail segments a near set's third list holds as a trace counts
    /// them (`near_rails`, `near_rail_ids`: `ssx3-probe`): how many spline
    /// segments (kind 1) of a spline flagged as a rail, and the wrapping sum
    /// of their splines' ids (index << 8 | location). A spline a script
    /// moves (a RailModifier's, kind 2) or turned off (native 35) is out of
    /// the grid in the game, so not counted. `None` before any gathering.
    pub fn near_rails(&self, near: &NearSet) -> Option<(u32, u32)> {
        let mut out = (0u32, 0u32);
        for seg in near.splines()? {
            let Some(&k) = self.by_spline.get(&seg.spline) else { continue };
            if self.rails[k].flags & RAIL != 0 && !self.moving.contains_key(&k) && !self.off.contains(&k) && !self.gone(k) {
                out = (out.0 + 1, out.1.wrapping_add(seg.spline.1 << 8 | u32::from(seg.spline.0)));
            }
        }
        Some(out)
    }

    /// Makes a spline's rail one a script moves (a RailModifier): the rail
    /// already made of it, or a new one from `points` with the spline's
    /// flags and surface. Returns its index.
    pub fn attach(&mut self, spline: (u8, u32), name: &str, points: Vec<Vec3>, f: SplineFlags) -> usize {
        let k = match self.rails.iter().position(|r| r.spline == Some(spline)) {
            Some(k) => k,
            None => {
                let mut r = Rail::new(name.to_string(), spline.0, points);
                r.spline = Some(spline);
                (r.surface, r.flags) = (f.surface.max(0) as u16, f.flags);
                self.rails.push(Arc::new(r));
                self.rails.len() - 1
            }
        };
        let points = &self.rails[k].points;
        let (lo, hi) = points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        self.moving.entry(k).or_insert_with(|| Moving { built: points.clone(), motion: Mat4::IDENTITY, item: (lo, hi) });
        k
    }

    /// Moves an attached rail (a tick's move): `to_now` from where its
    /// spline put it, and its entry's box in the octree `item`
    /// (`railmod_update` `0x35BFA8`).
    pub fn move_rail(&mut self, k: usize, to_now: Mat4, item: (Vec3, Vec3)) {
        if let Some(m) = self.moving.get_mut(&k) {
            (m.motion, m.item) = (to_now, item);
            Arc::make_mut(&mut self.rails[k]).points = m.built.iter().map(|p| to_now.transform_point3(*p)).collect();
        }
    }

    /// The boxes the RailModifiers' entries (kind 2) are filed by in the
    /// world's octree (`railmod_new` `0x35B1D0`, moved each second pass by
    /// `railmod_update` `0x35BFA8` through `octree_move`), which grow its
    /// roots as any filing does.
    pub fn railmod_items(&self) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
        self.moving.values().map(|m| m.item)
    }

    /// The splines of the rails a script moves whose entries (kind 2) a
    /// near set's walk of the box `lo`–`hi` takes: filed by their box's
    /// cell ([`ssx3_fx::octree::key`]), taken where the cell test of it
    /// isn't outside (`octree_move` `0x328CA8` files them as the segments
    /// are filed, and the walk tests only cells).
    pub fn railmods_near(&self, lo: Vec3, hi: Vec3) -> impl Iterator<Item = (u8, u32)> + '_ {
        use ssx3_fx::octree::{Cell, cell_test, key};
        self.moving.iter().filter(move |(k, m)| !self.gone(**k) && cell_test(key(m.item.0, m.item.1), lo, hi) != Cell::Outside).filter_map(|(k, _)| self.rails[*k].spline)
    }

    /// Names an attached rail's instance and model object (the hit's
    /// `+0x50`, `+0x5C`).
    pub fn set_owner(&mut self, k: usize, instance: ObjectId, object: i32) {
        self.owners.insert(k, (instance, object));
    }

    /// The instance and model object a rail's hits name, if a RailModifier
    /// made it.
    pub fn owner(&self, k: usize) -> Option<(ObjectId, i32)> {
        self.owners.get(&k).copied()
    }

    /// Turns the rails made of a spline off or back on (native 35).
    pub fn set_off(&mut self, spline: (u8, u32), off: bool) {
        for k in (0..self.rails.len()).filter(|&k| self.rails[k].spline == Some(spline)) {
            if off {
                self.off.insert(k);
            } else {
                self.off.remove(&k);
            }
        }
    }

    /// Marks a location's blocks in memory or not ([`Self::gone`]).
    pub fn set_location(&mut self, location: u8, loaded: bool) {
        let bit = 1u64 << (location & 63);
        if loaded {
            self.absent &= !bit;
        } else {
            self.absent |= bit;
        }
    }

    /// Every location's blocks out of memory, until
    /// [`Self::set_location`] brings each in.
    pub fn set_all_absent(&mut self) {
        self.absent = u64::MAX;
    }

    /// Whether rail `k`'s location isn't in memory, so neither are its
    /// segments in the octree.
    fn gone(&self, k: usize) -> bool {
        self.absent != 0 && self.absent >> (self.rails[k].location & 63) & 1 != 0
    }

    /// The attached rail made of a spline, if one.
    pub fn attached(&self, spline: (u8, u32)) -> Option<usize> {
        self.moving.keys().copied().find(|&k| self.rails[k].spline == Some(spline))
    }

    /// The nearest rail point to `p` of the segments whose boxes cross
    /// the box `radius` about it (`world_spline_nearest`, `0x334148`, which
    /// asks no more of the distance): with a near set, a spline's rail
    /// only along the segments on its third list ([`NearSet::has_spline`]),
    /// each searched on its cubic ([`Cubic::nearest`]), the first or a
    /// nearer one kept. A rail a script moves (a RailModifier's entry,
    /// `railmod_nearest` `0x35C160`) where the near set holds its entry,
    /// each segment's cubic carried by its motion ([`Cubic::moved`]) and
    /// searched whatever its distance; a rail without a spline on its
    /// points within `radius`.
    pub fn nearest(&self, p: Vec3, radius: f32, near: Option<&NearSet>) -> Option<RailHit> {
        let mut best: Option<RailHit> = None;
        self.visit(p, radius, near, |h| {
            if best.is_none_or(|b| h.dist < b.dist) {
                best = Some(h);
            }
        });
        best
    }

    /// The nearest point of each rail [`Rails::nearest`] searches (the
    /// `rail-magnet` mod's `any_rail`: no other rail's point masks it),
    /// nearest first.
    pub fn nearest_each(&self, p: Vec3, radius: f32, near: Option<&NearSet>) -> Vec<RailHit> {
        let mut each: HashMap<usize, RailHit> = HashMap::new();
        self.visit(p, radius, near, |h| {
            let e = each.entry(h.rail).or_insert(h);
            if h.dist < e.dist {
                *e = h;
            }
        });
        let mut v: Vec<RailHit> = each.into_values().collect();
        v.sort_by(|a, b| a.dist.total_cmp(&b.dist).then(a.rail.cmp(&b.rail)));
        v
    }

    /// The rails a search may find now: not turned off, their location in
    /// memory.
    pub fn available(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.rails.len()).filter(|&r| !self.off.contains(&r) && !self.gone(r))
    }

    /// Every candidate [`Rails::nearest`] weighs, in its order: each
    /// segment's nearest point.
    fn visit(&self, p: Vec3, radius: f32, near: Option<&NearSet>, mut keep: impl FnMut(RailHit)) {
        let (lo, hi) = (cell(p.truncate() - Vec2::splat(radius)), cell(p.truncate() + Vec2::splat(radius)));
        let (blo, bhi) = (p - Vec3::splat(radius), p + Vec3::splat(radius));
        let mut seen = std::collections::HashSet::new();
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for &(r, i) in self.cubic_grid.get(&(x, y)).into_iter().flatten() {
                    let (r, i) = (r as usize, i as usize);
                    let rail = &self.rails[r];
                    if self.moving.contains_key(&r) || self.off.contains(&r) || self.gone(r) || !seen.insert((r, i)) {
                        continue;
                    }
                    if let (Some(near), Some(spline)) = (near, rail.spline)
                        && !near.has_spline(spline, i as u16)
                    {
                        continue;
                    }
                    let c = &rail.cubics[i];
                    if let Some((point, d, t)) = c.nearest(p, blo, bhi) {
                        keep(RailHit { rail: r, s: c.start + c.length * t, point, dist: d, tangent: c.tangent(t) });
                    }
                }
            }
        }
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for &(r, i) in self.grid.get(&(x, y)).into_iter().flatten() {
                    if !self.moving.contains_key(&(r as usize)) && !self.off.contains(&(r as usize)) && !self.gone(r as usize) && self.chord_near(r as usize, i as usize, near) {
                        self.segment_hit(r as usize, i as usize, p, radius, &mut keep);
                    }
                }
            }
        }
        // A RailModifier's entry (kind 2, `railmod_nearest` `0x35C160`):
        // met where the near set holds it (without one, where its box
        // crosses the query's), each of its spline's segments searched on
        // its cubic carried by the motion, its own box untested.
        let mut moving: Vec<usize> = self.moving.keys().copied().filter(|r| !self.off.contains(r) && !self.gone(*r)).collect();
        moving.sort_unstable();
        for r in moving {
            let (m, rail) = (&self.moving[&r], &self.rails[r]);
            let held = match (near, rail.spline) {
                (Some(near), Some(spline)) => near.has_railmod(spline),
                _ => !(m.item.0.cmpgt(bhi).any() || blo.cmpgt(m.item.1).any()),
            };
            if !held {
                continue;
            }
            if rail.cubics.is_empty() {
                for i in 0..rail.points.len().saturating_sub(1) {
                    self.segment_hit(r, i, p, radius, &mut keep);
                }
                continue;
            }
            for c in &rail.cubics {
                let c = c.moved(m.motion);
                let (point, d, t) = c.nearest_in(p);
                keep(RailHit { rail: r, s: c.start + c.length * t, point, dist: d, tangent: c.tangent(t) });
            }
        }
    }

    /// Whether chord `i` of rail `r` is on a near set's third list.
    fn chord_near(&self, r: usize, i: usize, near: Option<&NearSet>) -> bool {
        let rail = &self.rails[r];
        match (near, rail.spline, rail.chord_segments.get(i)) {
            (Some(near), Some(spline), Some(&k)) => near.has_spline(spline, k),
            _ => true,
        }
    }

    fn segment_hit(&self, r: usize, i: usize, p: Vec3, radius: f32, keep: &mut impl FnMut(RailHit)) {
        let rail = &self.rails[r];
        let (a, b) = (rail.points[i], rail.points[i + 1]);
        let ab = b - a;
        let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        let q = a + ab * t;
        let d = q.distance(p);
        if d <= radius {
            keep(RailHit { rail: r, s: rail.dist[i] + ab.length() * t, point: q, dist: d, tangent: ab.normalize_or(Vec3::X) });
        }
    }
}

fn cell(p: Vec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

/// Every spline of the world whose scripts' flags meet `mask` ([`RAIL`],
/// [`STALL_SPOT`]), sampled every [`STEP`] cm; the names only label them.
pub fn from_world(w: &World, names: &names::Names, mask: u16) -> Rails {
    from_world_in(w, names, mask, |_| true)
}

/// [`from_world`] of the locations `keep` takes.
pub fn from_world_in(w: &World, names: &names::Names, mask: u16, keep: impl Fn(u8) -> bool) -> Rails {
    let by_id = names.by_id(names::list::SPLINES);
    let flags: HashMap<u8, &[SplineFlags]> = w.scripts.iter().map(|(l, s)| (*l, s.splines.as_slice())).collect();
    let rails = w
        .splines
        .iter()
        .filter(|(location, _, _)| keep(*location))
        .filter_map(|(location, rid, s)| {
            let f = flags.get(location).and_then(|f| f.get(*rid as usize)).copied().unwrap_or_default();
            if f.flags & mask == 0 {
                return None;
            }
            let (points, chords) = sample_segments(s);
            (points.len() >= 2).then(|| {
                let name = by_id.get(&(*location, *rid)).map_or_else(|| format!("spline {location}:{rid}"), |n| n.to_string());
                let mut r = Rail::new(name, *location, points);
                r.spline = Some((*location, *rid));
                r.chord_segments = chords;
                r.cubics = cubics(s, &r);
                (r.surface, r.flags) = (f.surface.max(0) as u16, f.flags);
                r
            })
        })
        .collect();
    Rails::new(rails)
}

/// A spline's segments as cubics ([`Cubic`]), each starting where its
/// first chord lies along `rail`.
fn cubics(s: &ssx3_formats::world::spline::Spline, rail: &Rail) -> Vec<Cubic> {
    s.segments
        .iter()
        .enumerate()
        .map(|(si, seg)| {
            let [d, c, b, a] = seg.coeffs.map(Vec3::from);
            let (lo, hi) = (Vec3::from(seg.bounds.0), Vec3::from(seg.bounds.1));
            let chords: Vec<usize> = (0..rail.chord_segments.len()).filter(|&j| usize::from(rail.chord_segments[j]) == si).collect();
            let start = chords.first().map_or(0.0, |&j| rail.dist[j]);
            let length = chords.last().map_or(0.0, |&j| rail.dist[j + 1]) - start;
            Cubic { coeffs: [a, b, c, d], lo, hi, start, length }
        })
        .collect()
}

/// A spline as rail points, every [`STEP`] cm along each segment.
pub fn sample(s: &ssx3_formats::world::spline::Spline) -> Vec<Vec3> {
    sample_segments(s).0
}

/// [`sample`], with the segment each chord (from a point to the next)
/// samples.
fn sample_segments(s: &ssx3_formats::world::spline::Spline) -> (Vec<Vec3>, Vec<u16>) {
    let (mut points, mut chords) = (Vec::new(), Vec::new());
    for (si, seg) in s.segments.iter().enumerate() {
        let n = (seg.length / STEP).ceil().max(1.0) as usize;
        let first = usize::from(!points.is_empty());
        for k in first..=n {
            if !points.is_empty() {
                chords.push(si as u16);
            }
            points.push(Vec3::from(seg.eval(k as f32 / n as f32)));
        }
    }
    (points, chords)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An attached rail is found where it moved to; its hits take its
    /// object's motion (v + r × ω about the object's place, plus the
    /// modifier's) for the model object it names, a static rail's none.
    #[test]
    fn moving_rails_take_their_objects_motion() {
        use ssx3_script::world::{Motion, ObjectMotion};
        let mut world = crate::collide::Builder::default().build(500.0);
        world.rails = Rails::new(vec![Rail::new("still".into(), 0, vec![Vec3::ZERO, Vec3::X * 500.0])]);
        let rails = &mut world.rails;
        let k = rails.attach((8, 3), "moving", vec![Vec3::new(0.0, 100.0, 0.0), Vec3::new(500.0, 100.0, 0.0)], SplineFlags { flags: RAIL, surface: 0 });
        rails.move_rail(k, Mat4::from_translation(Vec3::new(0.0, 0.0, 10.0)), (Vec3::new(0.0, 0.0, -90.0), Vec3::new(500.0, 200.0, 110.0)));
        let hit = rails.nearest(Vec3::new(250.0, 100.0, 15.0), 50.0, None).unwrap();
        assert_eq!(hit.rail, k);
        let id = (8, 40);
        rails.set_owner(k, id, 1);
        let turning = Motion { linear: Vec3::new(0.0, 0.0, 600.0), angular: Vec3::new(0.0, 0.0, 2.0), origin: Vec3::new(250.0, 0.0, 10.0) };
        let modifier = Motion { linear: Vec3::X * 10.0, ..Motion::default() };
        world.set_motion(id, Some(ObjectMotion { modifier: vec![modifier], objects: vec![Motion::default(), turning], ..ObjectMotion::default() }));
        // r = (0, 100, 0): r × ω = (200, 0, 0).
        assert_eq!(world.rail_motion(k, Vec3::new(250.0, 100.0, 10.0)), Vec3::new(210.0, 0.0, 600.0));
        assert_eq!(world.rail_motion(0, Vec3::new(100.0, 0.0, 0.0)), Vec3::ZERO);
        // No model object named (−1): the modifier's alone.
        world.rails.set_owner(k, id, -1);
        assert_eq!(world.rail_motion(k, Vec3::new(250.0, 100.0, 10.0)), Vec3::X * 10.0);
        world.set_motion(id, None);
        assert_eq!(world.rail_motion(k, Vec3::new(250.0, 100.0, 10.0)), Vec3::ZERO);
    }

    /// A RailModifier's rail is searched on its cubics carried by the
    /// motion (`railmod_nearest`), wherever the point is, where its entry's
    /// box is met; not elsewhere.
    #[test]
    fn a_moved_rail_is_searched_on_its_moved_cubics() {
        let mut r = Rail::new("moving".into(), 8, vec![Vec3::new(0.0, 100.0, 0.0), Vec3::new(500.0, 100.0, 0.0)]);
        r.spline = Some((8, 3));
        r.cubics = vec![Cubic { coeffs: [Vec3::ZERO, Vec3::ZERO, Vec3::X * 500.0, Vec3::Y * 100.0], lo: Vec3::new(0.0, 100.0, 0.0), hi: Vec3::new(500.0, 100.0, 0.0), start: 0.0, length: 500.0 }];
        let mut rails = Rails::new(vec![r]);
        let k = rails.attach((8, 3), "moving", Vec::new(), SplineFlags { flags: RAIL, surface: 0 });
        assert_eq!(k, 0);
        let up = Mat4::from_translation(Vec3::Z * 10.0);
        rails.move_rail(k, up, (Vec3::new(-100.0, 0.0, -90.0), Vec3::new(600.0, 200.0, 110.0)));
        let hit = rails.nearest(Vec3::new(250.0, 100.0, 50.0), 1.0, None).unwrap();
        assert!(hit.point.distance(Vec3::new(250.0, 100.0, 10.0)) < 0.5 && (hit.dist - 40.0).abs() < 0.5, "{hit:?}");
        assert!(hit.tangent.distance(Vec3::X) < 1e-6);
        rails.move_rail(k, up, (Vec3::splat(5000.0), Vec3::splat(6000.0)));
        assert!(rails.nearest(Vec3::new(250.0, 100.0, 50.0), 1.0, None).is_none());
    }

    /// A segment's nearest point by its golden-section search: on a
    /// straight cubic, the foot of the perpendicular to within the search's
    /// last step; and nothing where its box misses the query's.
    #[test]
    fn a_cubic_is_searched_by_golden_section() {
        let c = Cubic { coeffs: [Vec3::ZERO, Vec3::ZERO, Vec3::X * 1000.0, Vec3::ZERO], lo: Vec3::ZERO, hi: Vec3::X * 1000.0, start: 0.0, length: 1000.0 };
        let p = Vec3::new(612.0, 40.0, 30.0);
        let r = Vec3::splat(300.0);
        let (point, d, t) = c.nearest(p, p - r, p + r).unwrap();
        assert!((t - 0.612).abs() < 0.0005 && (point.x - 612.0).abs() < 0.5 && (d - 50.0).abs() < 0.01, "{point} {d} {t}");
        assert!(c.nearest(p + Vec3::Y * 400.0, p + Vec3::Y * 400.0 - r, p + Vec3::Y * 400.0 + r).is_none());
    }

    #[test]
    fn nearest_point_and_position_along() {
        let rail = Rail::new("r".into(), 0, vec![Vec3::ZERO, Vec3::new(1000.0, 0.0, 0.0), Vec3::new(1000.0, 1000.0, 0.0)]);
        assert_eq!(rail.length(), 2000.0);
        assert_eq!(rail.at(1500.0), Vec3::new(1000.0, 500.0, 0.0));
        assert_eq!(rail.tangent(1500.0), Vec3::Y);
        let rails = Rails::new(vec![rail]);
        let hit = rails.nearest(Vec3::new(400.0, 30.0, 40.0), 100.0, None).unwrap();
        assert!((hit.s - 400.0).abs() < 1e-3 && (hit.dist - 50.0).abs() < 1e-3, "{hit:?}");
        assert!(rails.nearest(Vec3::new(400.0, 300.0, 0.0), 100.0, None).is_none());
    }
}
