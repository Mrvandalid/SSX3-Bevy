//! A location's world scripts running: instances activated near the players
//! run their event-1 scripts (`world_activate`, `instance_activate`), and the
//! natives make world objects that move them. Spec: `docs/code/scripts.md`.
//!
//! Every instance has at most one world object (`instance+0x0C`); making
//! one follows `0x2FAB60`: an instance holding a DeadNode, Fence or DeadFade
//! keeps it, one of the same type restarts, any other is replaced (losing
//! its modifiers). Modifiers need an object that takes them (vtable `+0x84`:
//! Object and AnimObject do, Hide, DeadNode and RestoreNode don't).
//!
//! Ported natives: 0 Object, 3 AnimObject (an instance's model animation,
//! its time here), 19 SplineModifier (an instance along a spline), 20
//! MultiSplineModifier (copies of an instance run along a spline), 29 Hide,
//! 21 UVScrollModifier (its textures scroll), 13 MeshAnim (its objects fly
//! apart), 1 Debounce (touches ignored for a while), 44 (the current
//! instance), 52 (whether an instance has an object), 58 (unhide), 61 (the
//! current instance's id), 87 (an object's touch delay), 48 RailModifier
//! (a spline made a rail that moves with the object), 6 AnimTeeter (an
//! animation that riders on its rails tip), 90 MagnetModifier (pulled to
//! the player who touches it), 12 Flag (its quad waves, [`crate::flag`]),
//! 16, 25 and 26 (particle emitters, [`crate::particle`]), 97 HaloModifier
//! (a glow sprite), 27 (rider effects), 77 (a random number), 99 (an option
//! test), 110 (a free-ride test), 37 and 38 (the challenge group, hidden
//! in a race), 7 (Boost:
//! pushing riders), 18 (ParentModifier: following another
//! instance's object), 35 (a spline's rails off or on), 105
//! and 106 (MultiParticles:
//! one emitter at many instances), 88
//! (the crowds' flipbook and camera flashes, [`crate::crowd`]),
//! 42, 43 and 108 (the game mode tests), 40 (mission state: none), 2 with
//! parameter 1 = 1 (the instance's object released); 0 Object
//! makes a scripting wrapper with no visible effect, and the sound natives
//! (30, 31, 73, 107) do nothing here. The rest are counted in
//! [`Runtime::unported`] and return nil.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use ssx3_formats::world::World;
use ssx3_formats::world::model::{Model, ObjectId};
use ssx3_formats::world::script::{Scripts, object_id};
use ssx3_formats::world::spline::Spline;

use crate::vm::{self, Arg, FuncRef, Host, Value};

pub mod mission;

/// The game runs at 60 ticks a second (`[gp+0x2AF4]+0x10`).
pub const TICK: f32 = 1.0 / 60.0;

/// What the runtime needs of one instance: its id (the location's instance
/// id), its matrix, its bounds, and its model's animation (length and start).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InstanceInfo {
    pub id: u32,
    /// Row-major, translation last (`p' = p · M`).
    pub matrix: [[f32; 4]; 4],
    pub bounds: (Vec3, Vec3),
    pub anim_length: f32,
    pub anim_start: f32,
    /// Its scale (`+0x84`; in [`InstanceInfo::matrix`] too).
    pub scale: f32,
    /// Its model's objects into model space ([`object_to_model`]).
    pub objects: Vec<Mat4>,
    pub model: ObjectId,
    /// Its sphere tree's mass properties, if it collides by one (kind 3;
    /// the first object's): what a RollerModifier needs.
    pub mass: Option<TreeMass>,
}

/// A sphere tree's centre of mass, inverse inertia (row-major) and last
/// level's radius.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TreeMass {
    pub com: Vec3,
    pub inverse: [[f32; 3]; 3],
    pub last_radius: f32,
}

/// What the runtime keeps of an animated model, to pose its objects: each
/// one's parent, its matrix when not animated, its track.
#[derive(Debug, Clone)]
pub struct AnimModel {
    pub parents: Vec<Option<usize>>,
    pub locals: Vec<Mat4>,
    pub tracks: Vec<Option<ssx3_formats::world::model::Track>>,
}

impl AnimModel {
    pub fn new(model: &Model) -> Self {
        AnimModel {
            parents: model.objects.iter().map(|o| o.parent).collect(),
            locals: model.objects.iter().map(|o| o.matrix.as_ref().map_or(Mat4::IDENTITY, Mat4::from_cols_array_2d)).collect(),
            tracks: model.objects.iter().map(|o| o.track.clone()).collect(),
        }
    }

    /// Each object into model space at `time`: its track's matrix in place
    /// of its own where it has one, then its parents' (as the drawing
    /// nests them).
    pub fn poses(&self, time: f32) -> Vec<Mat4> {
        let local = |j: usize| self.tracks[j].as_ref().map_or(self.locals[j], |t| object_matrix(t, time));
        (0..self.locals.len())
            .map(|k| {
                let mut m = Mat4::IDENTITY;
                let mut at = Some(k);
                for _ in 0..self.locals.len() {
                    let Some(j) = at else { break };
                    m = local(j) * m;
                    at = self.parents[j];
                }
                m
            })
            .collect()
    }
}

/// A body's motion at a point, as an object's `+0x154` adds it to a hit:
/// v + (p − origin) × ω, the cross as the VU0 takes it (`vopmula` r, ω).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Motion {
    /// cm/s.
    pub linear: Vec3,
    /// rad/s, in the game's sense (the velocity is r × ω).
    pub angular: Vec3,
    pub origin: Vec3,
}

impl Motion {
    pub fn at(&self, point: Vec3) -> Vec3 {
        self.linear + (point - self.origin).cross(self.angular)
    }
}

/// What an instance's object answers its vtable's `+0x154` with (the
/// motion query: the rails' hits, `rail_step` and `rider_rail_obstacle`;
/// the rider's instance contact, `rider_instance_query`; the world's
/// queries, the ground probe, the touchdown's contact, the tumble's probe,
/// `tumble_ground_post` and `ground_body_collide`): the wrappers (Object,
/// Particle and the rest) ask their motion modifier's `+0xB4` (`0x3565A8`
/// → `0x352B60`), of which the SplineModifier (`0x3597C0`), the
/// MultiSplineModifier (`0x35ACC8`, by the copy the hit names) and the
/// ParentModifier (`parentmod_rail_motion` `0x356CD8`: its parent's
/// object asked in turn, the hit naming the parent's model object)
/// answer; an AnimObject or AnimTeeter (`anim_rail_motion`, `0x34E160`)
/// adds, after that, its model object k's motion from the animation
/// (`0x34E260`) when the hit names one (k ≥ 0, the hit's `+0x5C`). Every
/// other class's is a stub.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ObjectMotion {
    /// The motion modifier's, for a hit on the instance itself: what it
    /// adds, in order.
    pub modifier: Vec<Motion>,
    /// Per model object, for an AnimObject or AnimTeeter, about where the
    /// animation poses it.
    pub objects: Vec<Motion>,
    /// A MultiSplineModifier's copies k ≥ 1, for a hit naming one.
    pub copies: Vec<CopyMotion>,
}

/// A MultiSplineModifier's copy as `+0x154` answers a hit naming it: the
/// modifier's motion of that copy, and where the instance's model objects
/// stand at rest under the copy's matrix, the places an AnimObject's
/// motion turns about for a hit naming an instance other than its own
/// (`anim_object_place`, `0x34E0C8`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CopyMotion {
    pub modifier: Motion,
    pub places: Vec<Vec3>,
}

impl ObjectMotion {
    /// What `+0x154` adds to a hit at `point` naming model object `object`
    /// of the instance (`copy` 0) or of its MultiSplineModifier's copy.
    pub fn at(&self, object: i32, copy: usize, point: Vec3) -> Vec3 {
        let mut v = Vec3::ZERO;
        let place = match copy.checked_sub(1) {
            None => {
                for m in &self.modifier {
                    v += m.at(point);
                }
                None
            }
            Some(c) => {
                let Some(c) = self.copies.get(c) else { return v };
                v += c.modifier.at(point);
                Some(&c.places)
            }
        };
        if let Ok(k) = usize::try_from(object)
            && let Some(m) = self.objects.get(k)
            && let Some(origin) = place.map_or(Some(m.origin), |p| p.get(k).copied())
        {
            v += Motion { origin, ..*m }.at(point);
        }
        v
    }
}

/// The animation's motion of each model object (`0x34E260`, the
/// AnimObject base's table at `+0x4C`): for an object with a track, its
/// channels' rates at `time` (`Track::rates`) × the animation's rate a tick
/// × 60 (the game manager's ticks a second), the turn's further × π/180
/// and negated; the turn taken through the Euler rates' matrix of the
/// track's −ry and −rz (its degrees passed to the sine as radians, as the
/// game does), rows (cy cz, −cy sz, sy), (sz, cz, 0), (0, 0, 1); both turned
/// into the world by the object's posed matrix (rigid: `posed` carries the
/// instance's `scale`, taken back out); then a parent's motion added, its
/// turn and its velocity at the object's place. An object without a track
/// doesn't move, nor take its parent's motion.
pub fn anim_motions(model: &AnimModel, time: f32, rate: f32, posed: &[Mat4], scale: f32) -> Vec<Motion> {
    let mut out: Vec<Motion> = posed.iter().map(|m| Motion { origin: m.w_axis.truncate(), ..Motion::default() }).collect();
    let per_second = rate * 60.0;
    let turning = per_second * 0.017_453_294;
    for k in 0..out.len().min(model.tracks.len()) {
        let Some(track) = &model.tracks[k] else { continue };
        let d = track.rates(time);
        let linear = Vec3::new(d[0], d[1], d[2]) * per_second;
        let w = Vec3::new(-d[3], -d[4], -d[5]) * turning;
        let v = track.sample(time);
        let (sy, cy) = (-v[4]).sin_cos();
        let (sz, cz) = (-v[5]).sin_cos();
        let euler = Vec3::new(cy * cz, -cy * sz, sy) * w.x + Vec3::new(sz, cz, 0.0) * w.y + Vec3::new(0.0, 0.0, 1.0) * w.z;
        let m = posed[k];
        let unscale = if scale != 0.0 { 1.0 / scale } else { 1.0 };
        let mut linear = m.transform_vector3(linear) * unscale;
        let mut angular = m.transform_vector3(euler) * unscale;
        if let Some(p) = model.parents[k].filter(|&p| p < out.len()) {
            let parent = out[p];
            let r = out[k].origin - parent.origin;
            angular += parent.angular;
            linear += parent.linear + r.cross(parent.angular);
        }
        out[k].linear = linear;
        out[k].angular = angular;
    }
    out
}

/// A model object's matrix into model space: its own, then each parent's.
pub fn object_to_model(model: &Model, k: usize) -> Mat4 {
    let mut to_model = Mat4::IDENTITY;
    let mut at = Some(k);
    for _ in 0..model.objects.len() {
        let Some(i) = at else { break };
        if let Some(m) = &model.objects[i].matrix {
            to_model = Mat4::from_cols_array_2d(m) * to_model;
        }
        at = model.objects[i].parent;
    }
    to_model
}

/// A model's extent in model space (cm), from its meshes under their
/// objects' matrices.
pub fn model_extent(model: &Model) -> (Vec3, Vec3) {
    let mut lo = Vec3::MAX;
    let mut hi = Vec3::MIN;
    for (k, obj) in model.objects.iter().enumerate() {
        let to_model = object_to_model(model, k);
        for p in obj.meshes.iter().flat_map(|m| &m.positions) {
            let q = to_model.transform_point3(Vec3::from(*p));
            lo = lo.min(q);
            hi = hi.max(q);
        }
    }
    if lo.x > hi.x { (Vec3::ZERO, Vec3::ZERO) } else { (lo, hi) }
}

/// What the runtime needs of a location's instances: their world bounds
/// from their models' extents.
pub fn instance_infos(w: &World, location: u8) -> Vec<InstanceInfo> {
    let mut extents: HashMap<ObjectId, (Vec3, Vec3)> = HashMap::new();
    let scripts = w.scripts.iter().find(|(l, _)| *l == location).map(|(_, s)| s);
    let mass = |id: u32| {
        let s = scripts?;
        let entry = s.entries.get(*s.instance_entry.get(id as usize)? as usize)?;
        let t = w.collision.get(&entry.collision.filter(|_| entry.kind == 3)?)?.trees.first()?;
        Some(TreeMass { com: Vec3::from(t.com), inverse: t.inverse, last_radius: t.levels.last()?.radius })
    };
    w.instances
        .iter()
        .filter(|(l, _)| *l == location)
        .filter_map(|(_, inst)| {
            let model = w.models.get(&inst.model)?;
            let (lo, hi) = *extents.entry(inst.model).or_insert_with(|| model_extent(model));
            let m = Mat4::from_cols_array_2d(&inst.matrix);
            let corners = (0..8).map(|c| m.transform_point3(Vec3::new([lo.x, hi.x][c & 1], [lo.y, hi.y][c >> 1 & 1], [lo.z, hi.z][c >> 2])));
            let bounds = corners.fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
            let anim_start = model.objects.iter().find_map(|o| o.track.as_ref()).map_or(0.0, |t| t.start());
            let objects = (0..model.objects.len()).map(|k| object_to_model(model, k)).collect();
            Some(InstanceInfo { id: inst.id.1, matrix: inst.matrix, bounds, anim_length: model.anim_length, anim_start, scale: inst.scale, objects, model: inst.model, mass: mass(inst.id.1) })
        })
        .collect()
}

/// What an animation's step leaves when it didn't step (`gp−0x2B88`).
const UNSTEPPED: f32 = 1e10;

/// An AnimObject (`0x341568`, ticked by `0x341810`): it plays the instance's
/// model animation, looping (mode 1), back and forth (2) or once (else).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AnimObject {
    pub mode: u16,
    pub start: f32,
    pub end: f32,
    pub time: f32,
    /// Seconds of animation a tick (negative backwards).
    pub rate: f32,
    pub done: bool,
    /// Ticks before it steps (`+0x0C`, native 28's key 100): it steps at 0,
    /// counts down above it, holds below it.
    pub delay: i32,
    /// The last tick's step: the time before it and the time it reached
    /// before any wrap, turn or hold (`+0x24`, `+0x28`); both [`UNSTEPPED`]
    /// on a tick it didn't step.
    pub prev: f32,
    pub now: f32,
}

impl AnimObject {
    pub fn new(mode: u16, start: f32, end: f32, time: f32, rate: f32) -> Self {
        AnimObject { mode, start, end, time, rate, done: false, delay: 0, prev: UNSTEPPED, now: UNSTEPPED }
    }

    /// Its animation's rate (its vtable's `+0x1AC`, `0x360C20`): the rate,
    /// 0 once done (delayed or not).
    pub fn rate_now(&self) -> f32 {
        if self.done { 0.0 } else { self.rate }
    }

    /// Whether its last step passed `t` seconds (`anim_passed`, `0x34E6A8`,
    /// its vtable's `+0x104`): none on a tick it didn't step; otherwise `t`
    /// in [the earlier, the later) of the step's two times.
    pub fn passed(&self, t: f32) -> bool {
        if self.prev == UNSTEPPED {
            false
        } else if self.prev < self.now {
            self.prev <= t && t < self.now
        } else {
            self.now <= t && t < self.prev
        }
    }

    /// A tick (`0x341810`; the steps `0x341910` loop, `0x341988` back and
    /// forth, `0x341A00` once). Returns whether it stepped, which raises
    /// its instance's event 5.
    pub fn tick(&mut self) -> bool {
        (self.prev, self.now) = (UNSTEPPED, UNSTEPPED);
        if self.done || self.delay < 0 {
            return false;
        }
        if self.delay > 0 {
            self.delay -= 1;
            return false;
        }
        self.prev = self.time;
        self.now = self.time + self.rate;
        let (start, end) = (self.start, self.end);
        match self.mode {
            1 => {
                self.time += self.rate;
                if self.rate >= 0.0 {
                    if self.time > end {
                        self.time = start + (self.time - end);
                    }
                } else if self.time < start {
                    self.time = end - (start - self.time);
                }
            }
            2 => {
                let t = self.time + self.rate;
                self.time = t;
                if self.rate >= 0.0 && t > end {
                    self.time = end - (t - end);
                    self.rate = -self.rate;
                } else if self.rate < 0.0 && t < start {
                    self.time = start + (start - t);
                    self.rate = -self.rate;
                }
            }
            _ => {
                let at_end = if self.rate >= 0.0 { self.time == end } else { self.time == start };
                if at_end {
                    self.done = true;
                }
                self.time += self.rate;
                if self.rate >= 0.0 && self.time > end {
                    self.time = end;
                } else if self.rate < 0.0 && self.time < start {
                    self.time = start;
                }
            }
        }
        true
    }
}

/// A MultiSplineModifier (`0x359A50`, ticked by `0x35A028` and placed by
/// `0x35A6E8`): `count` copies of the instance, spaced evenly along a spline
/// that the position wraps around, moving at `speed` cm/s.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MultiSpline {
    pub spline: u32,
    pub count: usize,
    /// Facing: 1 pitch only, 2 yaw only, 3 both (parameter 2).
    pub facing: i32,
    /// A turn about the model's Z before the spline's (radians).
    pub angle: f32,
    pub speed: f32,
    pub s: f32,
    pub length: f32,
    /// The line drawn along its spline, when parameter 10 (the record's
    /// `+0x28`, kept at the modifier's `+0x1C`; 1 by default) is set:
    /// parameters 6–9 (the record's `+0x18`, at `+0x20`; 1, 0, 0, 0 by
    /// default) as `multispline_draw_copies` hands them to `spline_draw`
    /// (`0x344EF8`) and `gfx_draw_cubic` (`0x381A50`), which takes them as
    /// (A, R, G, B) × 128: by default opaque black. The cable cars' cables.
    pub line: Option<[f32; 4]>,
}

impl MultiSpline {
    /// The copies' matrices (`0x35A6E8`): at s + k·L/N along the spline,
    /// each turned by `angle` about its Z, then facing the tangent (yaw
    /// −atan2(ty, tx), pitch atan2(tz, √(tx² + ty²))), at the point.
    pub fn matrices(&self, spline: &Spline) -> Vec<[[f32; 4]; 4]> {
        (0..self.count.max(1)).filter_map(|k| self.copy_matrix(spline, k)).collect()
    }

    /// Copy k's distance along the spline.
    fn copy_distance(&self, k: usize) -> f32 {
        self.s + k as f32 * self.length / self.count.max(1) as f32
    }

    /// Copy k's matrix ([`MultiSpline::matrices`]).
    fn copy_matrix(&self, spline: &Spline, k: usize) -> Option<[[f32; 4]; 4]> {
        let (sa, ca) = self.angle.sin_cos();
        let (p, t) = spline.at_distance(self.copy_distance(k))?;
        let yaw = if matches!(self.facing, 2 | 3) { -t[1].atan2(t[0]) } else { 0.0 };
        let pitch = if matches!(self.facing, 1 | 3) { t[2].atan2((t[0] * t[0] + t[1] * t[1]).sqrt()) } else { 0.0 };
        let (s1, c1) = pitch.sin_cos();
        let (s2, c2) = yaw.sin_cos();
        let m = [[c1 * c2, -c1 * s2, s1, 0.0], [s2, c2, 0.0, 0.0], [-s1 * c2, s1 * s2, c1, 0.0], [p[0], p[1], p[2], 1.0]];
        if self.angle == 0.0 {
            return Some(m);
        }
        // R · M with R the turn about Z (rows (c, −s, 0), (s, c, 0), (0, 0, 1)).
        let row = |i: usize| m[i];
        let mix = |a: [f32; 4], b: [f32; 4], x: f32, y: f32| std::array::from_fn(|j| a[j] * x + b[j] * y);
        Some([mix(row(0), row(1), ca, -sa), mix(row(0), row(1), sa, ca), m[2], m[3]])
    }

    /// Copy k's motion as the modifier's `+0xB4` gives it a hit naming
    /// that copy's instance (`0x35ACC8`; copy 0 is the instance itself,
    /// the modifier's `+0x44` list; a hit naming none of them gets
    /// nothing): the SplineModifier's sums ([`spline_motion`]) from the
    /// copy's record (its point, P′ and P″·dt/ds, P′x² and P′y², as its
    /// placement sampled them) and its instance's matrix (`+0x10`), at
    /// the modifier's speed (`+0x14`). Unlike the SplineModifier's, asked
    /// whether it moves or not.
    pub fn motion(&self, spline: &Spline, k: usize) -> Option<Motion> {
        if k >= self.count.max(1) {
            return None;
        }
        let (p, t, c) = spline.motion_at_distance(self.copy_distance(k))?;
        Some(spline_motion((p.into(), t.into(), c.into()), &self.copy_matrix(spline, k)?, self.speed))
    }

    /// A tick (`0x35A028`): the position moves and wraps.
    pub fn tick(&mut self) {
        self.s += self.speed * TICK;
        if self.length > 0.0 {
            self.s = self.s.rem_euclid(self.length);
        }
    }
}

/// A UVScrollModifier (`0x35F1B0`, ticked by `0x35F298`): the instance's
/// texture offset moves by a speed each tick while running, wrapped within
/// ±1, running for `on` s and resting for `off` s; modes 2 and 6 reverse at
/// each turn, 6 easing in and out.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UvScroll {
    pub mode: i32,
    pub offset: [f32; 2],
    pub speed: [f32; 2],
    pub on: f32,
    pub off: f32,
    timer: f32,
    running: bool,
}

impl UvScroll {
    pub fn tick(&mut self) {
        if self.on <= 0.0 && self.off <= 0.0 {
            return;
        }
        self.timer += TICK;
        if !self.running {
            if self.timer >= self.off {
                self.timer = 0.0;
                self.running = self.on > 0.0;
            }
            return;
        }
        if self.timer >= self.on {
            self.timer = 0.0;
            if self.timer < self.off {
                self.running = false;
            }
            if matches!(self.mode, 2 | 6) {
                self.speed = [-self.speed[0], -self.speed[1]];
            }
        }
        if !self.running {
            return;
        }
        if self.mode == 6 {
            // Easing: the step scaled by the distance from the nearer end of
            // the run, over its length.
            let half = self.on * 0.5;
            let from_end = if self.speed[0] < 0.0 { self.timer } else { self.on - self.timer };
            let k = if from_end < half { from_end } else { self.on - from_end } / self.on;
            self.offset[0] += self.speed[0] * k;
            self.offset[1] += self.speed[1] * k;
        } else {
            self.offset[0] += self.speed[0];
            self.offset[1] += self.speed[1];
        }
        for o in &mut self.offset {
            if *o > 1.0 {
                *o -= 1.0;
            } else if *o < -1.0 {
                *o += 1.0;
            }
        }
    }
}

/// A world object's type (`object+0x10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ObjectKind {
    /// 0x11: a wrapper for scripting (native 0).
    Object,
    /// 1.
    AnimObject,
    /// 0x10, 6, 0x13 (natives 29, 2).
    Hide,
    DeadNode,
    RestoreNode,
    /// 0xB (native 13).
    MeshAnim,
    /// 4 (native 6).
    AnimTeeter,
    /// 10 (native 12).
    Flag,
    /// 0xD (natives 16, 25): a wrapper carrying a particle emitter.
    Particle,
    /// 0 (native 1): a wrapper counting down, its touches a stub
    /// ([`Debounce`]).
    Debounce,
}

impl ObjectKind {
    /// Whether the port has a tick for it in group 1 (the wrappers', for
    /// their modifiers and what they wrap; a MeshAnim's).
    fn ticks(self) -> bool {
        matches!(self, ObjectKind::Object | ObjectKind::AnimObject | ObjectKind::AnimTeeter | ObjectKind::Particle | ObjectKind::MeshAnim | ObjectKind::Debounce)
    }

    /// Whether modifiers attach to it (vtable `+0x84`; the Debounce's,
    /// vtable `0x490060`, is the wrappers' `0x360898` too).
    fn takes_modifiers(self) -> bool {
        matches!(self, ObjectKind::Object | ObjectKind::AnimObject | ObjectKind::AnimTeeter | ObjectKind::Particle | ObjectKind::Debounce)
    }

    /// Whether the instance holding it collides: Hide, DeadNode and
    /// RestoreNode clear its flags 0x60 (and 2, probably the drawing).
    pub fn collides(self) -> bool {
        matches!(self, ObjectKind::Object | ObjectKind::AnimObject | ObjectKind::AnimTeeter | ObjectKind::Flag | ObjectKind::Particle | ObjectKind::Debounce)
    }
}

/// A MeshAnim (native 13: `0x2FCD18`, built by `0x351608` and `0x351CF8`,
/// ticked by `0x351FC8`): the instance's objects fly apart. Each piece
/// starts at its object's world matrix with a random axis to turn about, at
/// 0.5–1 × the spin, and a velocity per tick of (±vx u, ±vy u, vz u) / 60
/// plus the added velocity × the tick (u random in 0–1 each, the signs
/// random, up always up). Each tick it turns (`q ⊗ dq`), moves by its
/// velocity, and the velocity's z drops by gravity × 980 × the tick, cm/s
/// added to cm per tick as the game does (with the default 0.1, about 6 g).
/// When the time runs out the object ends (vtable `+0x114`, `0x3521D0`):
/// the instance's event 4 if it has a script for it, else by parameter 1:
/// 0 a DeadNode in its place (`0x34F8F0`), 2 the object destroyed (the
/// instance's flags left as the MeshAnim set them: undrawn, not colliding),
/// else it stays (its pieces long fallen).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MeshAnim {
    /// Seconds left.
    pub time: f32,
    /// What follows (parameter 1).
    pub end: i32,
    pub gravity: f32,
    pub scale: f32,
    /// Parameter 12 (`+0x24`): a fade-out time, −1 none.
    pub fade: f32,
    pub pieces: Vec<Piece>,
}

/// Where a MeshAnim's pieces start ([`Runtime::mesh_anim_start`]).
enum MeshStart {
    /// Another object's posed matrices, one a piece.
    Posed(Vec<Mat4>),
    /// The model's objects under this matrix.
    Under(Mat4),
    /// The model's objects under the instance's own matrix.
    Own,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Piece {
    pub pos: Vec3,
    pub rot: Quat,
    axis: Vec3,
    /// Radians a tick.
    rate: f32,
    /// Centimetres a tick.
    vel: Vec3,
}

impl MeshAnim {
    pub fn tick(&mut self) {
        if self.time <= 0.0 {
            return;
        }
        self.time -= TICK;
        if self.time <= 0.0 {
            return;
        }
        for p in &mut self.pieces {
            let (s, c) = (p.rate * 0.5).sin_cos();
            p.rot = (p.rot * Quat::from_xyzw(p.axis.x * s, p.axis.y * s, p.axis.z * s, c)).normalize();
        }
        for p in &mut self.pieces {
            p.pos += p.vel;
            p.vel.z += self.gravity * -980.0 * TICK;
        }
    }

    /// Whether the pieces still fly.
    pub fn flying(&self) -> bool {
        self.time > 0.0
    }

    /// The alpha its pieces are drawn with (`meshanim_draw` `0x3522D8`): 1,
    /// or the seconds left once they have fallen to the fade time
    /// (parameter 12, when it is 0 or more). Not normalised: a fade of 0.5
    /// steps the alpha from 1 to 0.5, then down with the time.
    pub fn alpha(&self) -> f32 {
        if self.fade >= 0.0 && self.time <= self.fade { self.time } else { 1.0 }
    }

    /// Each piece's matrix (column vectors, game space): its place, its
    /// turn, the instance's scale.
    pub fn matrices(&self) -> Vec<Mat4> {
        self.pieces.iter().map(|p| Mat4::from_scale_rotation_translation(Vec3::splat(self.scale), p.rot, p.pos)).collect()
    }
}

/// An AnimTeeter (native 6, `0x2FB1C0`; `0x341C68`, type 4, vtable
/// `0x490268`): the instance's animation time as a damped spring, which a
/// rider's weight on its rails pushes (`teeter_push`, `0x342000`). Each
/// tick (`0x341E20`): the time moves by the speed × the tick (at most
/// `max_step`); the speed gains (−spring (time − rest) + |gain| force −
/// damping speed) × the tick; at either end of its range the time stops
/// there, the speed × `bounce` if over 0.1, else 0; the force goes back
/// to 0.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Teeter {
    pub time: f32,
    /// The time's last step (`+0x04`): the speed × the tick, held within
    /// `max_step`; 0 once an end stops it.
    pub step: f32,
    pub speed: f32,
    pub force: f32,
    pub gain: f32,
    pub bounce: f32,
    pub start: f32,
    pub end: f32,
    pub max_step: f32,
    pub damping: f32,
    pub spring: f32,
    pub rest: f32,
    /// Objects whose push is turned round (parameter 7, a bit each).
    pub flip: i32,
    /// The last tick's step, as the animated base keeps it (A `+0x08`,
    /// `+0x0C`): the time before it and the time it reached before an end
    /// held it, for [`Teeter::passed`].
    pub prev: f32,
    pub now: f32,
}

impl Teeter {
    pub fn tick(&mut self) {
        let push = if self.gain < 0.0 { -self.gain * self.force } else { self.gain * self.force };
        self.step = (self.speed * TICK).clamp(-self.max_step, self.max_step);
        let time = self.time + self.step;
        (self.prev, self.now) = (self.time, time);
        let speed = self.speed + (-self.spring * (self.time - self.rest) + push - self.damping * self.speed) * TICK;
        (self.time, self.speed) = (time, speed);
        if time < self.start {
            self.time = self.start;
            if speed.abs() <= 0.1 {
                (self.step, self.speed) = (0.0, 0.0);
            } else {
                self.speed = speed * self.bounce;
            }
        } else if time > self.end {
            self.time = self.end;
            if speed.abs() > 0.1 {
                self.speed = speed * self.bounce;
            } else {
                (self.step, self.speed) = (0.0, 0.0);
            }
        }
        self.force = 0.0;
    }

    /// Whether its last step passed `t` seconds (the animated base's
    /// `anim_passed` `0x34E6A8`, as [`AnimObject::passed`]).
    pub fn passed(&self, t: f32) -> bool {
        AnimObject { prev: self.prev, now: self.now, ..AnimObject::new(0, 0.0, 0.0, 0.0, 0.0) }.passed(t)
    }

    /// Its animation's rate (its vtable's `+0x1AC`, `0x341F98`): the last
    /// step, but 0 held at an end it is stepping past (at or below the
    /// start going down, at or above the end going up).
    pub fn rate(&self) -> f32 {
        if (self.time <= self.start && self.step < 0.0) || (self.end <= self.time && self.step > 0.0) { 0.0 } else { self.step }
    }
}

/// A MagnetModifier (native 90, `0x3051A0` → `0x3554C0`, `0x356DA8`;
/// vtable `0x48ED90`): the first player to touch its instance becomes its
/// rider (`+0x4C`, `0x357128`; that touch doesn't count), and each tick
/// (`0x356EC0`) the instance moves toward that rider by its speed × the
/// time since, all the way once within 50 cm or past it (`done`); from then
/// on that rider's touches count, nobody else's.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Magnet {
    /// Parameter 1 (400; kept at `+0x40`): the half-size of its moving
    /// bounds, the box the rider's query meets in place of the model
    /// (`magnet_query`, `0x357000`).
    pub reach: f32,
    /// cm/s (parameter 2, km/h; 30).
    pub speed: f32,
    pub rider: Option<usize>,
    /// Seconds since it took its rider.
    pub time: f32,
    pub pos: Vec3,
    pub done: bool,
}

impl Magnet {
    pub fn tick(&mut self, riders: &[Vec3]) {
        let Some(at) = self.rider.and_then(|k| riders.get(k)) else { return };
        self.time += TICK;
        // By d × (speed / |d|) × time, the whole way once within 50 cm or
        // past it (done).
        let d = *at - self.pos;
        let dist = d.length();
        if dist < 50.0 {
            self.done = true;
            self.pos = *at;
            return;
        }
        let mut step = d * (self.speed / dist * self.time);
        if step.length() > dist {
            self.done = true;
            step = d;
        }
        self.pos += step;
    }
}

/// The flags' wind (the flag manager's `+0x10`, `0x34C130`): 0–1, a random
/// walk drawn a second at a time. Each second the last step is taken and a
/// new one drawn in ±`gust` (0.15 on Peak 1, 0.3 on 2, 0.45 on 3: `0x2D18C8`
/// gives the peak), kept within 0–1; within the second the wind runs
/// linearly toward it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wind {
    pub now: f32,
    base: f32,
    step: f32,
    t: f32,
    pub gust: f32,
}

impl Wind {
    pub fn for_peak(peak: u8) -> Self {
        let gust = match peak {
            2 => 0.3,
            3 => 0.45,
            _ => 0.15,
        };
        Wind { now: 0.0, base: 0.0, step: 0.0, t: 0.0, gust }
    }
}

/// A HaloModifier (native 97, `0x3054E8` → `0x355978`, `0x345BE8`; vtable
/// `0x490B90`): a glow at one of its instance's model objects, drawn
/// (`0x345D68` → `0x2D1A38`) as `particle.ssh`'s halo texture 37 + `kind`
/// (5 the white one), `size` cm across, in `colour`; turned by `angle`
/// (degrees), which grows by `spin` a tick and goes back to 0 past ±360
/// (`0x345D20`); kinds 1 and 4 add a second, turning the other way.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Halo {
    pub kind: u32,
    /// The model object it sits on (−1: the instance's place).
    pub object: i32,
    pub colour: Vec4,
    pub size: f32,
    pub spin: f32,
    pub angle: f32,
}

impl Halo {
    pub fn tick(&mut self) {
        self.angle += self.spin;
        if self.angle > 360.0 || self.angle < -360.0 {
            self.angle = 0.0;
        }
    }
}

/// What a rider's touch carries (`Rider+0xA60`, filled by
/// `rider_instance_contact`, `0x105398`): the contact's point, the rider's
/// direction of travel (unit), the contact normal (toward the rider) and
/// the speed into it (≥ 0).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Touch {
    pub point: Vec3,
    pub dir: Vec3,
    pub normal: Vec3,
    pub speed: f32,
}

/// A sound a script asks for (`docs/code/sound.md`, *World sounds*). The
/// number picks the bank: below 100 MOUNTAIN (2), 100–149 bank 8 (n − 100),
/// 150–199 bank 9 (n − 150), from 200 TRANSPORT (4, n − 200).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScriptSound {
    /// Native 30 (`0x2FFC28` → `0x2971C8`): once at the instance's place.
    Once { instance: u32, sound: i32 },
    /// Native 31 (`0x2FFDD0` → `0x297678`): held on the instance (its
    /// object `object`, −1 the instance's own), following it; the same
    /// sound on the same instance starts anew.
    Attach { instance: u32, object: i32, sound: i32 },
    /// Native 73 (`0x2FFF88` → `0x297BE0`): that sound off the instance.
    Detach { instance: u32, sound: i32 },
}

/// What a script does to a rider (native 27, `0x2FF578` → `0x10F1C0`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum RiderEffect {
    /// Kind 1: a speed boost for that many seconds (`Rider+0x2E8`, the
    /// movement object's `+0x6C`, `0x10E770`).
    SpeedBoost(f32),
    /// Kind 2: a trick boost (`+0x2EC`, `+0x74`, `0x10E7D0`).
    TrickBoost(f32),
    /// Kind 5: back on the path (`rider_reset_to_path` kind 4).
    Reset,
    /// Kinds 3, 4 and 6: meter gains (kind 3 by `trick_multiplier` while
    /// riding or grinding, `0x10E830`; 4 `rider_meter_add` kind 8; 6 by
    /// `0x119608`, kind 0x10, `0x10E8B8`); not applied.
    Meter(u8, f32),
    /// Native 34: off to an instance's matrix (game space; the rider's
    /// `rider_teleport`, `0x123210`).
    Teleport(Mat4),
    /// Native 64 (`native_respawn_at` `0x300670`): the scripts' rider put
    /// at the instance's matrix and waiting at a gate (`rider_respawn_at`
    /// `0x1234D0`: physics mode 3, state 0xD, `rider_place`, then state 6).
    Respawn(Mat4),
    /// Native 74: in shade this tick (`Rider+0x3FC`), which the effects
    /// step's shade fade reads (`fx_view_step`).
    Shade,
    /// Native 67 (`native_ride_state`, `0x301D70`; the `RaceRideState` and
    /// `FreeRideState` volumes): the ride state asked for, its entry in the
    /// table `0x445A40` (states 0–7: 2 race, 3 slope style, 4 big air, 5
    /// half pipe, 1 ×3, 0; any other 0), for `section_enter_event`
    /// (`0x22D6B8`) with the toucher's rider; only with parameter 1 at 0,
    /// and for a human rider (the toucher's `+0x6C0` vtable `+0x4C`, xor 1),
    /// which the taker checks.
    RideState(u8),
    /// Native 68 (`native_stream_zone`, `0x301F38`) for a person's rider,
    /// in a mode that acts ([`Zone`]).
    Zone(Zone),
    /// Native 39 (`native_collect` `0x300E48` → `group_collect`
    /// `0x30B6C8`): a person's rider took the challenge group's member
    /// `index` (its place in the group), the group's id `group`. The
    /// taker marks it in the saved game (`group_member_found` →
    /// `mission_collectible_set` `0x153B70`: rider 0's record of NewRace's
    /// event + `group`, bit `index`), plays sound 5 for the rider
    /// (`sound_rider_effect`) and credits the rider
    /// (`rider_collectible_found` `0x10F338`).
    Collect { group: i32, index: u32 },
}

/// The challenge group (the script manager's one place at `+0x2C0`, 0x10C
/// bytes: `+0x00` the id, `+0x04` a value, `+0x08` the count, then 64
/// members): one for every loaded location, made by the first location
/// whose start scripts ask for it (native 37), each location's members
/// joining it in turn (native 38). The scripts' owner lends it to each
/// runtime as it runs, as the random numbers are.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Group {
    pub id: i32,
    pub value: i32,
    /// The members (location, instance), in the order they joined: a
    /// member's place is its bit in the saved game.
    pub members: Vec<(u8, u32)>,
}

/// What the saved game holds of the collectables, which native 38 reads as
/// the group's members join (`mission_collectible_found`, `0x153958`, of
/// rider 0's profile and character): NewRace's event (`0x52FFF0`) and each
/// event record's 64-bit mask (the record's `+0x008`, 23 of them).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Collected {
    pub event: i32,
    pub masks: Vec<u64>,
}

impl Collected {
    /// Member `index` of group `group` found: bit `index` of record
    /// `event + group` (none past the records or past bit 63).
    pub fn found(&self, group: i32, index: u32) -> bool {
        let rec = usize::try_from(self.event + group).ok().and_then(|r| self.masks.get(r));
        rec.is_some_and(|m| index < 64 && m >> index & 1 != 0)
    }
}

/// A streaming zone's call (native 68, `native_stream_zone` `0x301F38`;
/// defaults `0x4FB620`: −1, −1, −1): parameter 0 an event by its order
/// (the events table's `+0x5C`, `0x144CE0`), 1 the mode, 2 a ride state
/// whose entry in `0x445A40` is the event change's kind (outside 0–7, 0:
/// no change). Modes: 0 the event's sections streamed
/// (`section_stream_event`), 2 loaded (`section_load_event`), 3 the
/// GameModule's state 14 with parameter 2 (the transport map) and a sound
/// (`0x2A4710`), 4 state 14 with parameter 0 (the lodge), 5 the section
/// manager's `+0x1A4` set (the skies' swap allowed); others nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Zone {
    pub order: i32,
    pub mode: i32,
    pub kind: u8,
}

/// `0x445A40`: the ride state's entry for native 67's states 0–7; any
/// other state 0.
pub const RIDE_STATES: [u8; 8] = [2, 3, 4, 5, 1, 1, 1, 0];

/// A Boost (native 7, `0x2FBBF0` → `0x340E50`, type 8, vtable
/// `0x490E50`): riders whose query hits its instance are pushed along a
/// direction each tick (`0x341098` → `0x3412E0`). On the retail map, the
/// one-way volumes between the courses.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Boost {
    /// 0 always; 1 from the start, ending once its time is out and no rider
    /// is in it; 2 once its time is out.
    pub mode: i32,
    /// Its time (ticks, parameter 2 × 60) and its age.
    pub time: i32,
    pub age: i32,
    /// The factor (`+0x34`) and the speed (cm/s, parameter 4 km/h × 27.78;
    /// negated in mode 2).
    pub factor: f32,
    pub speed: f32,
    /// The direction (`+0x20`): the given one normalised, in the world; in
    /// mode 2 its negation under the instance's turn. None given: the
    /// rider's own way (in mode 2 a constant, `0x4FEB50`, not read).
    pub direction: Option<Vec3>,
    /// A mode-1 boost that ended (`+0x114`).
    pub done: bool,
    /// Its creation serial: its place in group 1's list (it is an object
    /// of the group, type 8, `boost_new` `0x340E50`).
    pub serial: u64,
}

impl Boost {
    /// Whether it pushes now.
    pub fn active(&self) -> bool {
        !self.done && (self.mode != 2 || self.age >= self.time)
    }

    /// A rider's velocity after a tick in it (`0x3412E0`): with the
    /// direction d, mode 2 adds d × speed × factor × tick while v·d ≥ 0; the
    /// others d × (speed − v·d) × factor × tick while that's positive. (A
    /// negative factor takes another path, `0x341238`; none on the map.)
    /// Mode 2's d and speed both negated make a one-way volume: a rider
    /// going against the given direction is pushed back along it, one going
    /// with it isn't touched.
    pub fn push(&self, v: Vec3, dt: f32) -> Vec3 {
        let Some(d) = self.direction.or_else(|| (self.mode != 2).then(|| v.normalize_or_zero())) else { return v };
        let along = v.dot(d);
        if self.mode == 2 {
            if along >= 0.0 { v + d * (self.speed * self.factor * dt) } else { v }
        } else {
            let short = self.speed - along;
            if short > 0.0 { v + d * (short * self.factor * dt) } else { v }
        }
    }
}

/// A flag grid shared by the flags with the same parameters.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FlagGroup {
    pub flag: crate::flag::Flag,
    pub model: ObjectId,
    pub instances: Vec<u32>,
}

/// A Debounce (native 1, `0x2FC4F8`; `0x3426D0`, type 0): wraps the
/// instance's object for a while, taking its touches (vtable `+0x144`, a
/// stub). It counts its ticks down (`0x342850`); at 0 it ends (`0x342960`):
/// the instance's event 4 if it has a script for it (the Debounce then
/// stays), else by parameter 2: 0 a DeadNode, 3 a RestoreNode, else the
/// object goes and the instance is back as its entry has it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Debounce {
    pub ticks: i32,
    pub end: i32,
    /// Parameter 3 = 0 clears the instance's flags 1–8 (its drawing); −1
    /// (the default) and 1 have the object draw it.
    pub hide: bool,
    /// Parameter 3 = 1 also sets flag 1: drawn though its entry hasn't it.
    pub show: bool,
}

/// A SplineModifier (`0x358F28`, ticked by `0x359160`, placed by
/// `0x3592F8`): the instance along a spline at `speed` cm/s, accelerating
/// by `accel` cm/s² for `accel_time` s; at an end it stops (end modes 0
/// and 4), bounces (2) or wraps (else). Faced and turned as the
/// [`MultiSpline`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SplineMover {
    pub spline: u32,
    pub end_mode: i32,
    pub facing: i32,
    pub angle: f32,
    pub speed: f32,
    pub accel: f32,
    pub accel_time: f32,
    pub s: f32,
    pub length: f32,
    pub moving: bool,
    pub stopped: bool,
}

impl SplineMover {
    pub fn tick(&mut self) {
        if self.accel_time > 0.0 {
            self.accel_time -= TICK;
            self.speed += self.accel * TICK;
        }
        if !self.moving || self.stopped {
            return;
        }
        let s = self.s + self.speed * TICK;
        self.s = s;
        if s < 0.0 {
            match self.end_mode {
                2 => {
                    self.speed = -self.speed;
                    self.s = -s;
                }
                0 | 4 => {
                    self.s = 0.0;
                    self.stopped = true;
                    self.speed = -self.speed;
                    self.moving = false;
                }
                _ => self.s = s + self.length,
            }
        } else if s >= self.length {
            match self.end_mode {
                // The game backs off its ends by 0.1 cm (`gp−0x2A64`…).
                0 | 4 => {
                    self.moving = false;
                    self.s = self.length - 0.1;
                    self.stopped = true;
                    self.speed = -self.speed;
                }
                2 => {
                    self.speed = -self.speed;
                    self.s = self.length - 0.1;
                }
                _ => self.s = s - self.length,
            }
        }
    }

    pub fn matrix(&self, spline: &Spline) -> Option<[[f32; 4]; 4]> {
        let one = MultiSpline { spline: self.spline, count: 1, facing: self.facing, angle: self.angle, speed: 0.0, s: self.s, length: self.length, line: None };
        one.matrices(spline).into_iter().next()
    }

    /// Its motion as its `+0xB4` gives it a rail's hit (`0x3597C0`): none
    /// unless moving and not stopped. From its placement (`0x3592F8`) at
    /// its distance: the point P, the tangent P′ and P″·dt/ds
    /// ([`Spline::motion_at_distance`]) and its matrix M. The velocity is
    /// P′'s direction × the speed; the turn is M's second and third rows ×
    /// the speed × (with h = P′x² + P′y²) (P″z − P′z (P″x + P″y) / h) / √h
    /// and −P′x² / h × (P″y / P′x − P′y P″x / P′x²), none when |P′x| ≤
    /// 0.00001 (a yaw and pitch rate of sorts, as the game writes them).
    pub fn motion(&self, spline: &Spline) -> Option<Motion> {
        if !self.moving || self.stopped {
            return None;
        }
        let (p, t, c) = spline.motion_at_distance(self.s)?;
        Some(spline_motion((p.into(), t.into(), c.into()), &self.matrix(spline)?, self.speed))
    }
}

/// The spline modifiers' motion at a placement (`0x3597C0`, `0x35ACC8`):
/// the point P, the tangent P′ and P″·dt/ds, the placed matrix M and the
/// speed. The velocity is P′'s direction × the speed; the turn is M's
/// second and third rows × the speed × (with h = P′x² + P′y²)
/// (1/√h) (P″z − P′z (P″x + P″y) / h) and (−P′x² / h) (P″y / P′x − P′y P″x
/// / P′x²), none when |P′x| ≤ 0.00001 (`gp−0x2A18`; a yaw and pitch rate of
/// sorts, as the game writes them).
fn spline_motion((p, t, c): (Vec3, Vec3, Vec3), m: &[[f32; 4]; 4], speed: f32) -> Motion {
    let (d0, d4) = (t.x * t.x, t.y * t.y);
    let (mut yaw, mut pitch) = (0.0, 0.0);
    if t.x.abs() > 0.00001 {
        let h = d0 + d4;
        let f7 = c.y / t.x - (t.y * c.x) / d0;
        yaw = -d0 / h * f7;
        pitch = 1.0 / h.sqrt() * (c.z - t.z * (c.x + c.y) / h);
    }
    let row = |i: usize| Vec3::new(m[i][0], m[i][1], m[i][2]);
    let linear = t * (1.0 / t.length_squared().sqrt()) * speed;
    let angular = row(1) * (pitch * speed) + row(2) * (yaw * speed);
    Motion { linear, angular, origin: p }
}

/// An event on the script manager's queue (12-byte records: a u16 kind
/// with the flags in the high half, then the payload): kind 0 a touch, its
/// payload the instance's id word; flag 0x20000 hands it to a process's
/// handler for its kind, 0x10000 to its current task's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScriptEvent {
    pub kind: u16,
    pub flags: u32,
    /// The payload's two words (a touch's instance id word; a trick's
    /// descriptor, both).
    pub payload: u32,
    pub extra: u32,
}

/// What a location's runtime shares with the location loaded (its
/// scripts, instances, splines, reach and animated models): left out of
/// the wire form (`ssx3_formats::wire`), and read back as this machine's
/// own ([`wire_link`]).
#[derive(Clone, Default)]
pub struct Statics {
    scripts: Arc<Scripts>,
    instances: Arc<Vec<InstanceInfo>>,
    index: Arc<HashMap<u32, usize>>,
    splines: Arc<HashMap<u32, Spline>>,
    reach: Arc<HashMap<u32, (Vec3, Vec3)>>,
    anim_models: HashMap<ObjectId, std::sync::Arc<AnimModel>>,
}

/// `f` (a read of runtimes in their wire form) with this machine's
/// [`Statics`] by location: each runtime read is given its location's.
pub fn wire_link<R>(statics: HashMap<u8, Statics>, f: impl FnOnce() -> R) -> R {
    let was = linked::LINK.with(|l| l.replace((statics, None)));
    let r = f();
    linked::LINK.with(|l| *l.borrow_mut() = was);
    r
}

/// The runtime's shared parts as it is read ([`wire_link`]): its location
/// (read first) names them.
mod linked {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::Arc;

    use serde::{Deserialize, Deserializer};

    use super::Statics;

    thread_local! {
        pub(super) static LINK: RefCell<(HashMap<u8, Statics>, Option<u8>)> = RefCell::new((HashMap::new(), None));
    }

    pub(super) fn location<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
        let l = u8::deserialize(d)?;
        LINK.with(|k| k.borrow_mut().1 = Some(l));
        Ok(l)
    }

    fn get<T: Default>(f: impl FnOnce(&Statics) -> T) -> T {
        LINK.with(|k| {
            let k = k.borrow();
            k.1.and_then(|l| k.0.get(&l)).map(f).unwrap_or_default()
        })
    }

    pub(super) fn scripts() -> Arc<ssx3_formats::world::script::Scripts> {
        get(|s| s.scripts.clone())
    }
    pub(super) fn instances() -> Arc<Vec<super::InstanceInfo>> {
        get(|s| s.instances.clone())
    }
    pub(super) fn index() -> Arc<HashMap<u32, usize>> {
        get(|s| s.index.clone())
    }
    pub(super) fn splines() -> Arc<HashMap<u32, ssx3_formats::world::spline::Spline>> {
        get(|s| s.splines.clone())
    }
    pub(super) fn reach() -> Arc<HashMap<u32, (glam::Vec3, glam::Vec3)>> {
        get(|s| s.reach.clone())
    }
    pub(super) fn anim_models() -> HashMap<ssx3_formats::world::model::ObjectId, Arc<super::AnimModel>> {
        get(|s| s.anim_models.clone())
    }
}

/// One location's scripts, running.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Runtime {
    #[serde(deserialize_with = "linked::location")]
    pub location: u8,
    /// The location's scripts, its instances and splines: never changed
    /// once loaded, so shared by every copy (a replay's keyframes). Left
    /// out of the wire form, as the other shared parts ([`Statics`]).
    #[serde(skip, default = "linked::scripts")]
    scripts: Arc<Scripts>,
    /// Register 0 of every script run (the manager's per-location table).
    env: Value,
    #[serde(skip, default = "linked::instances")]
    instances: Arc<Vec<InstanceInfo>>,
    #[serde(skip, default = "linked::index")]
    index: Arc<HashMap<u32, usize>>,
    #[serde(skip, default = "linked::splines")]
    splines: Arc<HashMap<u32, Spline>>,
    active: Vec<bool>,
    /// Where activation meets each instance (`world_activate`): the cell of
    /// the octree node it is taken with, grown by 0.2 of its side, by id
    /// (the caller's, from the octree's keys); without one, its bounds.
    #[serde(skip, default = "linked::reach")]
    pub reach: Arc<HashMap<u32, (Vec3, Vec3)>>,
    /// The activation pass's last positions and tick (`world_activate`).
    last_query: Option<(Vec<Vec3>, u64)>,
    tick: u64,
    current: Option<u32>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub anims: HashMap<u32, AnimObject>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub splines_moving: HashMap<u32, MultiSpline>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub uv_scrolls: HashMap<u32, UvScroll>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub spline_movers: HashMap<u32, SplineMover>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub mesh_anims: HashMap<u32, MeshAnim>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub debounces: HashMap<u32, Debounce>,
    /// Each instance's RailModifiers: the splines (this location's ids)
    /// made rails that move with its object, and the model object each
    /// follows (parameter 2; −1 the root).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub rail_mods: HashMap<u32, Vec<(u32, i32)>>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub teeters: HashMap<u32, Teeter>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub magnets: HashMap<u32, Magnet>,
    /// The flags' shared grids (at most 15, `0x34C010`): each one's state,
    /// the model its grid comes from (its first flag's), and the instances
    /// that draw it.
    pub flags: Vec<FlagGroup>,
    /// The halos, by instance.
    pub halos: Vec<(u32, Halo)>,
    /// The challenge group (natives 37–39; [`Group`]), lent by the scripts'
    /// owner while this location's scripts run.
    pub group: Option<Group>,
    /// The saved game's collectables, for the group's members
    /// ([`Collected`]).
    pub collected: Collected,
    /// The knocked crash bags' bodies (RollerModifiers, native 15), by
    /// instance. They're ticked with the world's collision
    /// (`ssx3_race::scripted`).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub rollers: HashMap<u32, crate::roller::Roller>,
    /// The slides (natives 93, 94, 96) and the instances following their
    /// pieces (native 95), each with its matrix now (the instance's own
    /// until its piece moves it).
    pub slides: crate::slide::Slides,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub slide_followers: HashMap<u32, Mat4>,
    /// Instances a Debounce holds where its moved object left them (a
    /// Position modifier, `debounce_wrap` `0x3559D8`), by their matrix.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub holds: HashMap<u32, Mat4>,
    /// Instances whose object was destroyed without its flags put back:
    /// a Debounce that had cleared the drawing (its parameter 3 = 0) at its
    /// wrapped end (`debounce_wrapped_end` `0x3428A0`), and a MeshAnim
    /// ended with parameter 1 = 2 (`meshanim_end` `0x3521D0`, its flags
    /// 2 and 0x60 cleared: `true`, its collision off too). Undrawn until
    /// another object's end restores the entry's flags.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub stripped: HashMap<u32, bool>,
    /// The DynamicParticleModifiers' emitters, by instance (native 26).
    pub dynamic_emitters: Vec<(u32, crate::particle::DynamicEmitter)>,
    /// The particle emitters, by instance.
    pub emitters: Vec<(u32, crate::particle::Emitter)>,
    /// ParentModifiers (native 18): each follower's parent, the parent's
    /// model object it rides and an offset in that object's frame.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub followers: HashMap<u32, (u32, usize, Vec3)>,
    /// The Boosts, by instance (native 7).
    pub boosts: Vec<(u32, Boost)>,
    /// The location's splines whose rails a script turned off (native 35;
    /// the game's list `0x4A39D8`, 128 places).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    pub splines_off: std::collections::HashSet<u32>,
    /// The meshes showing the crowds' flipbook (native 88 mode 0,
    /// `crowd_set_material` `0x229810`): instance, model object, mesh. The
    /// game points the instance's material slot that mesh uses at the crowd
    /// material (`0x536090`), so every mesh of the instance with that
    /// material shows it.
    pub crowd_meshes: Vec<(crate::crowd::Instance, usize, usize)>,
    /// Native 88's modes 2 and 3 asked in a call (true: in), for the race's
    /// one crowd manager ([`crate::crowd::Crowds`]), which the scripts'
    /// owner hands them to in order after the call (neither draws).
    pub crowd_asks: Vec<(bool, crate::crowd::Instance)>,
    /// The MultiParticle manager's four slots (natives 105, 106).
    pub multi: [Option<crate::particle::MultiParticle>; 4],
    /// The flags' wind (Peak 1's unless set: which peak a location is on
    /// isn't read).
    pub wind: Wind,
    /// The riders' places this tick (the magnets pull toward them), and
    /// the players' (the human riders, rider 0 first).
    pub riders: Vec<Vec3>,
    pub players: Vec<Vec3>,
    /// The camera shakes asked since the last take (native 91): the
    /// player's index and the distance, for its camera's row 0
    /// (`cam_shake_ask`).
    pub cam_shakes: Vec<(usize, f32)>,
    /// The lightning strikes asked since the last take (native 92).
    pub lightnings: u32,
    /// Whether the rider touching is a player (its interface's `+0x44`).
    toucher_player: bool,
    /// The rider whose touch is being handled (the manager's first word,
    /// `script_event_touch`), and what scripts did to riders, by rider.
    toucher: Option<usize>,
    /// What that touch carries (`script_event_touch`'s second argument,
    /// the manager's `+0x294`).
    touch: Touch,
    /// Instances an Object with parameter 1 made collide by their own box
    /// (flag 0x20, [`Runtime::collide_on`]), whatever their entries say;
    /// cleared with the object.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    pub collide_on: HashSet<u32>,
    /// By rider: whether `script_event_touch` (`0x309D88`) turns a person's
    /// rider's touches away (`Rider+0x480` set, out of time or given up,
    /// while the GameModule's state `+0x214` isn't 4): no post, no event 2,
    /// no touch delay. Set by the race ([`Runtime::set_touch_held`]).
    pub touch_held: Vec<bool>,
    pub rider_effects: Vec<(usize, RiderEffect)>,
    /// The sounds asked for (natives 30, 31, 73), for a player to take.
    pub sounds: Vec<ScriptSound>,
    /// The animated models of the location's instances, to pose them.
    #[serde(skip, default = "linked::anim_models")]
    pub anim_models: HashMap<ObjectId, std::sync::Arc<AnimModel>>,
    /// Ticks until an Object's or AnimObject's instance takes a touch again
    /// (the wrappers' handler, `0x355238`: half a second, `+0x20`).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    cooldowns: HashMap<u32, i32>,
    /// Each instance's world object.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub objects: HashMap<u32, ObjectKind>,
    /// Each object's creation serial: its place in group 1's list, which
    /// ticks newest first ([`Runtime::ticking`]).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    serials: HashMap<u32, u64>,
    /// The last serial given (the object manager's counter, one for the
    /// world: lent across the locations as [`Runtime::rand`] is).
    pub serial: u64,
    /// The script manager's event queue (`+0x40`), posted to by the
    /// riders' touches ([`ScriptEvent`]), emptied by the manager's tick
    /// ([`Runtime::take_events`]).
    pub events: Vec<ScriptEvent>,
    /// Calls to natives not ported yet, by index.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub unported: HashMap<u8, usize>,
    /// The game mode bytes the mode tests read (`0x535610`–`0x535612`):
    /// 0, 1, 0 in a race (the race snapshots).
    pub modes: [i32; 3],
    /// The rules' global flags (`0x5302D0`) native 99 tests: 0 without
    /// rules.
    pub options: u32,
    /// The game's random numbers (`rand`), which `native_random` draws
    /// from (`rand_range`): the race's, lent for each call.
    pub rand: crate::rand::Rand,
    /// The script manager's missions ([`mission::Missions`]), lent by the
    /// scripts' owner for each call as the group is; none outside
    /// World Circuit's free ride.
    pub missions: Option<mission::Missions>,
    /// What the missions' natives read of the scripts' rider.
    pub mission_rider: mission::MissionRider,
    /// The show's random numbers (`rand_clock`, `0x317518`, seeded from the
    /// console's clock at boot): the wind's walk (`flags_tick`), the
    /// pieces a mesh breaks into (`meshanim_scatter`), a flag group's
    /// phases (`flag_group_new`), the emitters' seeds. These leave the
    /// game's own draws alone. One generator for every location, lent for
    /// each call as [`Runtime::rand`] is (`ssx3_race::scripted::Scripts`,
    /// seeded from the clock by the game).
    pub show: crate::rand::Rand,
    /// The other locations' runtimes while this one is lent a call (the
    /// script manager holds every loaded location: a script's call on a
    /// mission of another location runs it there and then,
    /// [`Runtime::call_peer`]).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub peers: HashMap<u8, Runtime>,
}

/// The mode tests' tables (natives 43, 42, 108: `0x4461F8`, `0x4461E8`,
/// `0x446218`): a test k is true when entry k equals its mode byte.
const MODE_TABLES: [&[i32]; 3] = [&[0, 1, 2, 3, 4, 5, 6, 0], &[0, 1, 2, 0], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 1]];

/// The activation box's half-size (`0x4A5BE0`), the move that forces a new
/// query, and the ticks between queries.
const ACTIVATE_HALF: f32 = 15_000.0;
/// What a location's scripts start from, kept so they can start again: a
/// race's restart resets the script manager and starts the scripts anew
/// (`wscriptman_reset`, `scripts_start`, from `0x230170`).
#[derive(Clone)]
pub struct Origin {
    location: u8,
    scripts: Arc<Scripts>,
    instances: Arc<Vec<InstanceInfo>>,
    splines: Arc<HashMap<u32, Spline>>,
    avalanche: Arc<[u8]>,
    anim_models: HashMap<ObjectId, std::sync::Arc<AnimModel>>,
    modes: [i32; 3],
    /// [`Runtime::options`].
    pub options: u32,
    /// [`Runtime::reach`].
    pub reach: Arc<HashMap<u32, (Vec3, Vec3)>>,
    /// [`Runtime::collected`].
    pub collected: Collected,
}

impl Origin {
    /// A location's scripts as the world holds them, if it has any, for a
    /// game mode ([`Runtime::modes`]).
    pub fn from_world(w: &World, location: u8, modes: [i32; 3]) -> Option<Self> {
        let scripts = Arc::new(w.scripts.iter().find(|(l, _)| *l == location)?.1.clone());
        let splines = Arc::new(w.splines.iter().filter(|(l, _, _)| *l == location).map(|(_, rid, s)| (*rid, s.clone())).collect());
        let instances = Arc::new(instance_infos(w, location));
        let anim_models = instances
            .iter()
            .filter_map(|i| {
                let m = w.models.get(&i.model)?;
                m.objects.iter().any(|o| o.track.is_some()).then(|| (i.model, std::sync::Arc::new(AnimModel::new(m))))
            })
            .collect();
        Some(Origin { location, scripts, instances, splines, avalanche: w.avalanche.get(&location).cloned().unwrap_or_default().into(), anim_models, modes, options: 0, reach: Arc::default(), collected: Collected::default() })
    }

    pub fn location(&self) -> u8 {
        self.location
    }

    /// The mode bytes its runtimes start with ([`Runtime::modes`]).
    pub fn modes(&self) -> [i32; 3] {
        self.modes
    }

    /// The mode bytes changed: the runtimes made from now on read these.
    pub fn set_modes(&mut self, modes: [i32; 3]) {
        self.modes = modes;
    }

    /// The runtime made and started, its start scripts drawing from `rand`.
    pub fn start(&self, rand: &mut crate::rand::Rand) -> Runtime {
        self.start_from(rand, &mut 0)
    }

    /// [`Origin::start`] with the object manager's serial lent too, one
    /// for every location's objects.
    /// The runtime keeps the challenge group its scripts made.
    pub fn start_from(&self, rand: &mut crate::rand::Rand, serial: &mut u64) -> Runtime {
        let mut group = None;
        let mut rt = self.start_with(rand, &mut crate::rand::Rand::seeded(1), serial, &mut group);
        rt.group = group;
        rt
    }

    /// The runtime made, its scripts not started: a location whose blocks
    /// arrived mid-race (`race_location_loaded` `0x230420` → `0x308880`:
    /// the location's table alone; its startup scripts wait for the next
    /// `scripts_start`).
    pub fn table(&self) -> Runtime {
        let mut rt = Runtime::new(self.location, self.scripts.clone(), self.instances.clone(), self.splines.clone());
        rt.slides = crate::slide::Slides::new(self.avalanche.clone());
        rt.anim_models = self.anim_models.clone();
        rt.modes = self.modes;
        rt.options = self.options;
        rt.reach = self.reach.clone();
        rt.collected = self.collected.clone();
        rt
    }

    /// [`Origin::start_from`] with the challenge group lent too, one for
    /// every location (`scripts_start` clears it once, then runs each
    /// location's start scripts), and the show's random numbers
    /// ([`Runtime::show`]).
    pub fn start_with(&self, rand: &mut crate::rand::Rand, show: &mut crate::rand::Rand, serial: &mut u64, group: &mut Option<Group>) -> Runtime {
        let mut rt = self.table();
        (rt.rand, rt.show, rt.serial, rt.group) = (*rand, *show, *serial, group.take());
        rt.start();
        (*rand, *show, *serial, *group) = (rt.rand, rt.show, rt.serial, rt.group.take());
        rt
    }
}

/// The scripts a runtime holds while it lends its own to a call: none.
fn no_scripts() -> Arc<Scripts> {
    static NONE: LazyLock<Arc<Scripts>> = LazyLock::new(Arc::default);
    NONE.clone()
}

/// How deep followers of followers are followed (native 18).
const FOLLOW_DEPTH: usize = 4;
const ACTIVATE_MOVE: f32 = 2000.0;
const ACTIVATE_TICKS: u64 = 20;

impl Runtime {
    /// A location's scripts from the world, started, if it has any (in a
    /// race: [`Runtime::modes`] 0, 1, 0).
    pub fn from_world(w: &World, location: u8) -> Option<Self> {
        Self::from_world_in(w, location, [0, 1, 0])
    }

    /// [`Runtime::from_world`] in a game mode (the mode bytes the start
    /// scripts already read: the challenge group goes in a race).
    pub fn from_world_in(w: &World, location: u8, modes: [i32; 3]) -> Option<Self> {
        Self::from_world_with(w, location, modes, &mut crate::rand::Rand::default())
    }

    /// [`Runtime::from_world_in`], its start scripts drawing from `rand`
    /// (the game's one generator).
    pub fn from_world_with(w: &World, location: u8, modes: [i32; 3], rand: &mut crate::rand::Rand) -> Option<Self> {
        Some(Origin::from_world(w, location, modes)?.start(rand))
    }

    pub fn new(location: u8, scripts: impl Into<Arc<Scripts>>, instances: impl Into<Arc<Vec<InstanceInfo>>>, splines: impl Into<Arc<HashMap<u32, Spline>>>) -> Self {
        let (scripts, instances, splines) = (scripts.into(), instances.into(), splines.into());
        let index = Arc::new(instances.iter().enumerate().map(|(k, i)| (i.id, k)).collect());
        let n = instances.len();
        Runtime {
            location,
            scripts,
            env: Value::new_table_slots(64),
            instances,
            index,
            splines,
            active: vec![false; n],
            reach: Arc::default(),
            last_query: None,
            tick: 0,
            current: None,
            anims: HashMap::new(),
            splines_moving: HashMap::new(),
            uv_scrolls: HashMap::new(),
            spline_movers: HashMap::new(),
            mesh_anims: HashMap::new(),
            debounces: HashMap::new(),
            anim_models: HashMap::new(),
            rail_mods: HashMap::new(),
            teeters: HashMap::new(),
            magnets: HashMap::new(),
            flags: Vec::new(),
            emitters: Vec::new(),
            dynamic_emitters: Vec::new(),
            rollers: HashMap::new(),
            slides: crate::slide::Slides::default(),
            slide_followers: HashMap::new(),
            holds: HashMap::new(),
            stripped: Default::default(),
            group: None,
            collected: Collected::default(),
            multi: Default::default(),
            crowd_meshes: Vec::new(),
            crowd_asks: Vec::new(),
            splines_off: std::collections::HashSet::new(),
            boosts: Vec::new(),
            followers: HashMap::new(),
            halos: Vec::new(),
            wind: Wind::for_peak(1),
            riders: Vec::new(),
            players: Vec::new(),
            cam_shakes: Vec::new(),
            lightnings: 0,
            toucher_player: false,
            toucher: None,
            touch: Touch::default(),
            touch_held: Vec::new(),
            collide_on: HashSet::new(),
            rider_effects: Vec::new(),
            sounds: Vec::new(),
            cooldowns: HashMap::new(),
            objects: HashMap::new(),
            serials: HashMap::new(),
            serial: 0,
            events: Vec::new(),
            unported: HashMap::new(),
            modes: [0, 1, 0],
            options: 0,
            rand: crate::rand::Rand::default(),
            show: crate::rand::Rand::seeded(1),
            missions: None,
            peers: HashMap::new(),
            mission_rider: mission::MissionRider::default(),
        }
    }

    /// The startup scripts (`scripts_start`, `0x309C40`), then, as a race
    /// starts (`0x308988` → `0x308AE0`; the port does it here), every
    /// challenge's script that puts its objects away, none being under way:
    /// the Big Challenges' gates, flags and markers go.
    pub fn start(&mut self) {
        for k in self.scripts.startup.clone() {
            self.run(k, None);
        }
        for k in self.scripts.challenges.iter().filter_map(|c| c.off).collect::<Vec<_>>() {
            self.run(k, None);
        }
    }

    /// The script manager reset and the startup scripts run again
    /// (`wscriptman_reset` `0x308D58`, `scripts_start`), as state 10's
    /// enter does (`gamestate_start_enter` `0x235498`): the manager's
    /// state cleared (`0x3086B0`: the event queue, the current instance
    /// and touch) and the location's table (register 0) made anew
    /// (`0x3087C8`). Unlike a race's restart (`race_reset` `0x230170`,
    /// which also clears the objects and the instances' flags), the
    /// objects stay: what the scripts hid stays hidden (an event's `Load`
    /// volume, hidden by its own touch, doesn't fire again).
    pub fn reset(&mut self) {
        self.events.clear();
        self.current = None;
        self.toucher = None;
        self.toucher_player = false;
        self.touch = Touch::default();
        self.env = Value::new_table_slots(64);
        self.start();
    }

    fn run(&mut self, script: u32, instance: Option<u32>) {
        let scripts = std::mem::replace(&mut self.scripts, no_scripts());
        let env = self.env.clone();
        self.current = instance;
        vm::call(&scripts.scripts, FuncRef { script: script as usize, func: 0 }, &env, Value::Nil, self);
        self.current = None;
        self.scripts = scripts;
    }

    /// A tick, this location alone: activation near `players`
    /// ([`Self::activate`]), the manager's events ([`Self::take_events`]),
    /// each object's tick in the group's order ([`Self::ticking`],
    /// [`Self::tick_object`]), then the rest ([`Self::tick_rest`]). With
    /// several locations the objects of all of them tick in one order
    /// (`ssx3_race::scripted::Scripts`).
    pub fn step(&mut self, players: &[Vec3]) {
        self.activate(players);
        self.take_events();
        let mut ticks: Vec<(u64, u32, bool)> = self.ticking().into_iter().map(|(n, id)| (n, id, false)).chain(self.boost_ticks().map(|(n, id)| (n, id, true))).collect();
        ticks.sort_unstable_by_key(|t| std::cmp::Reverse(t.0));
        for (serial, id, boost) in ticks {
            if boost {
                self.tick_boost(id, serial, |_| false);
            } else {
                self.tick_object(id, serial);
            }
        }
        self.tick_rest();
    }

    /// The serial of the instance's object, if it has one.
    pub fn serial_of(&self, id: u32) -> Option<u64> {
        self.serials.get(&id).copied()
    }

    /// The Boosts in group 1's list, with their serials.
    pub fn boost_ticks(&self) -> impl Iterator<Item = (u64, u32)> + '_ {
        self.boosts.iter().map(|(id, b)| (b.serial, *id))
    }

    /// A Boost's tick in its place in the list (`boost_tick` `0x341098`),
    /// if it is still the one made with `serial`: `push` pushes the riders
    /// touching it (the caller's, who has them) and says whether any was;
    /// a mode-1 boost past its time with none in it ends; then its age.
    pub fn tick_boost(&mut self, id: u32, serial: u64, mut push: impl FnMut(&Boost) -> bool) {
        let Some((_, b)) = self.boosts.iter_mut().find(|(i, b)| *i == id && b.serial == serial) else { return };
        let inside = b.active() && push(b);
        if b.mode == 1 && b.age >= b.time && !inside {
            b.done = true;
        }
        b.age += 1;
    }

    /// Activation (`world_activate`, `0x101B60`, at the end of the riders'
    /// tick), this location alone: [`Self::activation_changes`], then
    /// [`Self::instance_activate`] for each instance newly in, in id order
    /// (`sort_by_id` `0x13FAD8`), then [`Self::instance_left`] for each
    /// that left, likewise. With several locations the game sorts them all
    /// together (`ssx3_race::scripted::Scripts`).
    pub fn activate(&mut self, players: &[Vec3]) {
        if let Some((new, left)) = self.activation_changes(players) {
            for id in new {
                self.instance_activate(id);
            }
            for id in left {
                self.instance_left(id);
            }
        }
    }

    /// `world_activate`'s query (`0x101B60`), at most every 20 ticks
    /// unless a player has moved 20 m: the octree's nodes whose cells,
    /// grown by 0.2 of their side, meet a box of ±150 m about a player, a
    /// node below level 14 taken with everything under it (`octree_collect`
    /// `0x101A28`, the walk `0x144368`), so an instance is near when its
    /// node's cell is, or its ancestor's at level 13 ([`Runtime::reach`]).
    /// Each instance near that wants activation (`wscript_wants_activation`
    /// `0x30A038`: it has an object, or an event-1 or event-3 script; every
    /// location here is loaded) is collected. Returns, when the query ran,
    /// the instances collected that weren't last time (they take the flag
    /// 0x100) and those of the last query not collected now (they lose
    /// it), each in id order.
    pub fn activation_changes(&mut self, players: &[Vec3]) -> Option<(Vec<u32>, Vec<u32>)> {
        self.tick = self.tick.wrapping_add(1);
        self.players = players.to_vec();
        let due = match &self.last_query {
            None => true,
            Some((at, tick)) => self.tick.wrapping_sub(*tick) >= ACTIVATE_TICKS || at.len() != players.len() || at.iter().zip(players).any(|(a, b)| a.distance(*b) >= ACTIVATE_MOVE),
        };
        if !due {
            return None;
        }
        self.last_query = Some((players.to_vec(), self.tick));
        let (mut new, mut left) = (Vec::new(), Vec::new());
        for k in 0..self.instances.len() {
            let id = self.instances[k].id;
            let (lo, hi) = self.reach.get(&id).copied().unwrap_or(self.instances[k].bounds);
            let inside = players.iter().any(|p| (0..3).all(|a| lo[a] <= p[a] + ACTIVATE_HALF && hi[a] >= p[a] - ACTIVATE_HALF));
            let collected = inside && self.wants_activation(id);
            match (collected, self.active[k]) {
                (true, false) => new.push(id),
                (false, true) => left.push(id),
                _ => {}
            }
            self.active[k] = collected;
        }
        new.sort_unstable();
        left.sort_unstable();
        Some((new, left))
    }

    /// Whether the instance has a world object (a live Boost counts as one:
    /// it is the instance's object in the game).
    fn has_object(&self, id: u32) -> bool {
        self.objects.contains_key(&id) || self.boosts.iter().any(|(i, b)| *i == id && !b.done)
    }

    /// `wscript_wants_activation` (`0x30A038`): an instance with an object,
    /// or one whose location is loaded (every one here) with an event-1 or
    /// event-3 script.
    fn wants_activation(&self, id: u32) -> bool {
        self.has_object(id) || self.event_script(id, 1).is_some() || self.event_script(id, 3).is_some()
    }

    /// An instance newly in reach (`instance_activate` `0x30A0C8`): with no
    /// object yet, its event-1 script if it has one; with one, the object's
    /// vtable `+0xAC`, which for a wrapper on a MultiSplineModifier raises
    /// the modifier's hold count (`0x356710` → `0x35A598`, `+0x34`: nothing
    /// the port runs reads it) and for every other class is a stub
    /// (`0x360418`).
    pub fn instance_activate(&mut self, id: u32) {
        if !self.has_object(id)
            && let Some(s) = self.event_script(id, 1)
        {
            self.run(s, Some(id));
        }
    }

    /// An instance out of reach (`wscript_instance_left` `0x30A188`):
    /// without an object, its event-3 script if it has one. With one: a
    /// wrapper on a MultiSplineModifier (its `+0xA4`, `0x3566B8`) only
    /// lowers the hold count (`+0xB4`) and stays; a DeadNode stays;
    /// otherwise the instance's event-3 script if it has one, else the
    /// object's wrapped end ([`Self::wrapped_end`]).
    pub fn instance_left(&mut self, id: u32) {
        if !self.has_object(id) {
            if let Some(s) = self.event_script(id, 3) {
                self.run(s, Some(id));
            }
            return;
        }
        let kind = self.objects.get(&id).copied();
        if kind.is_some_and(|k| k.takes_modifiers()) && self.splines_moving.contains_key(&id) {
            return;
        }
        if kind == Some(ObjectKind::DeadNode) {
            return;
        }
        if let Some(s) = self.event_script(id, 3) {
            self.run(s, Some(id));
            return;
        }
        self.wrapped_end(id);
    }

    /// The object's wrapped end (vtable `+0x11C`): a Debounce's
    /// (`debounce_wrapped_end` `0x3428A0`), with its count not below 0, by
    /// its parameter 2: 0 destroyed with a DeadNode in its place, else
    /// destroyed (the drawing flags it cleared stay cleared); a MeshAnim's
    /// (`0x352248`) by its parameter 1: 0 a DeadNode, else the instance
    /// restored; a Hide's and a DeadNode's are stubs (`0x360568`,
    /// `0x360520`); every other class's is `object_wrapped_end`
    /// (`0x34F858`; the AnimCombo's and DeadFade's own aren't ported): the
    /// instance's flags back to its entry's and the object destroyed.
    fn wrapped_end(&mut self, id: u32) {
        if let Some(d) = self.debounces.get(&id).copied() {
            if d.ticks >= 0 {
                self.release(id);
                if d.end == 0 {
                    self.put_object(id, ObjectKind::DeadNode);
                } else if d.hide {
                    self.stripped.insert(id, false);
                }
            }
            return;
        }
        match self.objects.get(&id) {
            Some(ObjectKind::Hide | ObjectKind::DeadNode) => {}
            Some(ObjectKind::MeshAnim) => {
                let die = self.mesh_anims.get(&id).is_some_and(|m| m.end == 0);
                self.release(id);
                if die {
                    self.put_object(id, ObjectKind::DeadNode);
                }
            }
            _ => self.release(id),
        }
    }

    /// `f` run on the runtime of location `l` among the peers, with the
    /// shared state (the random numbers, the serial, the group, the
    /// missions) lent to it and the other peers with it; false when it
    /// isn't there (this one's own, called back from a peer).
    pub fn call_peer(&mut self, l: u8, f: impl FnOnce(&mut Runtime)) -> bool {
        let Some(mut other) = self.peers.remove(&l) else { return false };
        other.peers = std::mem::take(&mut self.peers);
        (other.rand, other.show, other.serial, other.group, other.missions) = (self.rand, self.show, self.serial, self.group.take(), self.missions.take());
        f(&mut other);
        (self.rand, self.show, self.serial, self.group, self.missions) = (other.rand, other.show, other.serial, other.group.take(), other.missions.take());
        // Its crowd asks in turn with this call's.
        self.crowd_asks.append(&mut other.crowd_asks);
        self.peers = std::mem::take(&mut other.peers);
        self.peers.insert(l, other);
        true
    }

    /// The riders' tick (`game_tick`) the next activation runs at
    /// ([`Runtime::activate`] counts its own from the first otherwise).
    pub fn set_tick(&mut self, tick: u64) {
        self.tick = tick.wrapping_sub(1);
    }

    /// The last activation's tick taken as `tick`: the game queries every
    /// 20 ticks from the countdown's first, so a replay seated mid-race
    /// takes the phase its history left.
    pub fn set_last_activation(&mut self, tick: u64) {
        if let Some((_, t)) = &mut self.last_query {
            *t = tick;
        }
    }

    /// The world objects that tick in group 1 (`objects_tick_group`,
    /// `0x354A60`, the group's list from its head): each instance's object,
    /// with its creation serial.
    /// The list is kept newest first: an object made joins at the head
    /// (`0x3546D0`), or, made while the group ticks, joins after it by its
    /// serial (`objects_join_group` `0x354760`: from the tail, after the
    /// first with a serial at least its own; the serial `+0x14` of its
    /// managed member, vtable `0x491770`, from the counter `[gp+0x2B08]`,
    /// `0x354318`), so the tick runs in descending serial.
    pub fn ticking(&self) -> Vec<(u64, u32)> {
        self.serials.iter().filter(|(id, _)| self.objects.get(id).is_some_and(|k| k.ticks())).map(|(&id, &n)| (n, id)).collect()
    }

    /// One object's tick (`wrapper_tick` `0x355C60` and the others), if it
    /// is still the one made with `serial` (scripts run by those before it
    /// may have released or replaced it; one made since waits for the next
    /// tick): its modifiers first (`wrapper_modifiers_tick` `0x3551C0` →
    /// `modblock_tick` `0x352738`: the motion modifier, the UV scroll), then
    /// what it wraps (its `+0x7C`): an AnimObject's animation, which raises
    /// its instance's event 5 when it steps (`0x34E668` → `0x30A3B0`, the
    /// instance current; its script reads the step, native 55, to fire
    /// things at a frame); an AnimTeeter's; a MeshAnim's pieces, a
    /// Debounce's count (`debounce_count` `0x342850`, after its modifiers
    /// as every wrapper's), each running its end when done (`0x3521D0`,
    /// `0x342960`).
    pub fn tick_object(&mut self, id: u32, serial: u64) {
        if self.serials.get(&id) != Some(&serial) {
            return;
        }
        if let Some(m) = self.splines_moving.get_mut(&id) {
            m.tick();
        }
        if let Some(m) = self.spline_movers.get_mut(&id) {
            m.tick();
        }
        if let Some(m) = self.magnets.get_mut(&id) {
            m.tick(&self.riders);
        }
        if let Some(u) = self.uv_scrolls.get_mut(&id) {
            u.tick();
        }
        // A slide follower's modifier (`slidefollow_tick` `0x3572E8`): its
        // piece's matrix as the slides' last tick left it (they tick in
        // group 6, after group 1, `aivfx_man_tick` → `slides_update`).
        if let Some(now) = self.slides.matrix(id)
            && let Some(m) = self.slide_followers.get_mut(&id)
        {
            *m = now;
        }
        if self.objects.get(&id) == Some(&ObjectKind::Debounce) {
            if let Some(d) = self.debounces.get_mut(&id)
                && d.ticks >= 1
            {
                d.ticks -= 1;
                if d.ticks == 0 {
                    let end = d.end;
                    self.end_object(id, end, true);
                }
            }
            if self.serials.get(&id) != Some(&serial) {
                return;
            }
        }
        let was_done = self.anims.get(&id).is_some_and(|a| a.done);
        if self.anims.get_mut(&id).is_some_and(|a| a.tick())
            && let Some(s) = self.event_script(id, 5)
        {
            self.run(s, Some(id));
        }
        // A once-through animation that came to its end this step ends its
        // object (`animobject_tick` `0x341810`, after the event 5, if the
        // object is still there: its `+0x114` with 1, `animobj_end`
        // `0x341A90`): the instance's event 4, else nothing.
        if !was_done
            && self.serials.get(&id) == Some(&serial)
            && self.anims.get(&id).is_some_and(|a| a.done)
            && let Some(s) = self.event_script(id, 4)
        {
            self.run(s, Some(id));
        }
        // A teeter raises its event 5 after every step (`teeter_tick`
        // `0x341E20` → `anim_raise_event5`).
        if let Some(t) = self.teeters.get_mut(&id) {
            t.tick();
            if let Some(s) = self.event_script(id, 5) {
                self.run(s, Some(id));
            }
        }
        if let Some(m) = self.mesh_anims.get_mut(&id) {
            let was = m.flying();
            m.tick();
            if was && !m.flying() {
                let end = m.end;
                self.end_object(id, end, false);
            }
        }
        // The wrapper's second pass (`0x3527E8`): its particle modifiers'
        // list, the emitters, the DynamicParticles (each at its object's
        // matrix now, `0x34F9A0`: posed if its object moves, as the step
        // above left it) and the halos.
        if self.serials.get(&id) == Some(&serial) {
            self.second_pass(id);
        }
        // The motion modifier's end (`wrapper_tick`, after the second
        // pass): once it is done (`modblock_motion_done` `0x352998`, its
        // `+0x34`: the SplineModifier's stop `+0x50`, set at an end in end
        // modes 0 and 4; the MultiSpline's and the Magnet's never), its
        // `+0x3C` clears that and the object's end runs with 1: an
        // AnimObject's (`animobj_end` `0x341A90`) its event 4 or nothing,
        // the others' (`object_end` `0x34F7C8`) its event 4 or the object
        // destroyed, its modifiers with it (`modblock_destroy` `0x3525B0`).
        // The fireworks: each rocket's trail goes as it reaches its
        // spline's end.
        if self.serials.get(&id) == Some(&serial)
            && let Some(m) = self.spline_movers.get_mut(&id)
            && m.stopped
        {
            m.stopped = false;
            if self.objects.get(&id) == Some(&ObjectKind::Debounce) {
                // A Debounce's end (`+0x114`, `debounce_end` `0x342960`).
                let end = self.debounces.get(&id).map_or(1, |d| d.end);
                self.end_object(id, end, true);
            } else if let Some(s) = self.event_script(id, 4) {
                self.run(s, Some(id));
            } else if self.objects.get(&id) != Some(&ObjectKind::AnimObject) {
                self.release(id);
            }
        }
    }

    /// A wrapper's second pass (`modblock_second_pass` `0x3527E8`, from
    /// `wrapper_tick` after what it wraps): its particle list's emitters,
    /// DynamicParticles and halos, the spent emitters dropped.
    fn second_pass(&mut self, id: u32) {
        for (_, e) in self.emitters.iter_mut().filter(|(i, _)| *i == id) {
            e.tick(TICK);
        }
        if self.dynamic_emitters.iter().any(|(i, _)| *i == id) {
            let mut dynamic = std::mem::take(&mut self.dynamic_emitters);
            for (_, e) in dynamic.iter_mut().filter(|(i, _)| *i == id) {
                if let Some(m) = self.poses(id).or_else(|| self.rest_poses(id)).and_then(|p| p.get(e.object).copied()) {
                    e.tick(m, TICK);
                }
            }
            dynamic.retain(|(i, e)| *i != id || !e.done());
            self.dynamic_emitters = dynamic;
        }
        for (_, h) in self.halos.iter_mut().filter(|(i, _)| *i == id) {
            h.tick();
        }
        self.emitters.retain(|(i, e)| *i != id || !e.done());
    }

    /// The rest of the location's tick: the flags' wind and quads, the
    /// MultiParticles, the slides, the touch delays.
    pub fn tick_rest(&mut self) {
        self.wind.t += TICK;
        if self.wind.t >= 1.0 {
            self.wind.t -= 1.0;
            self.wind.base += self.wind.step;
            let g = self.wind.gust;
            let mut step = self.show.range(-g, g);
            if self.wind.base + step < 0.0 {
                step = -self.wind.base;
            }
            if self.wind.base + step > 1.0 {
                step = 1.0 - self.wind.base;
            }
            self.wind.step = step;
        }
        self.wind.now = self.wind.base + self.wind.step * self.wind.t;
        for g in &mut self.flags {
            g.flag.tick(self.wind.now);
        }
        for m in self.multi.iter_mut().flatten() {
            m.emitter.tick(TICK);
        }
        // The slides (group 6's `AIVisualEffectsMan`, after group 1: the
        // instances following their pieces take the new places at their
        // objects' next tick); an ended piece's object goes.
        for id in self.slides.tick() {
            self.release(id);
        }
        self.cooldowns.retain(|_, t| {
            *t -= 1;
            *t > 0
        });
    }

    /// A MeshAnim's or a Debounce's end (`0x3521D0`, `0x342960`): event 4
    /// if the instance has a script for it (`0x2D1710`), else by its mode.
    fn end_object(&mut self, id: u32, end: i32, debounce: bool) {
        if let Some(s) = self.event_script(id, 4) {
            self.run(s, Some(id));
            return;
        }
        match (end, debounce) {
            (0, _) => {
                self.release(id);
                self.put_object(id, ObjectKind::DeadNode);
            }
            (3, true) => {
                self.release(id);
                self.put_object(id, ObjectKind::RestoreNode);
            }
            // `meshanim_end`: 2 destroys it, its flags left as it set them
            // (undrawn, not colliding); anything else keeps it.
            (2, false) => {
                self.release(id);
                self.stripped.insert(id, true);
            }
            (_, false) => {}
            _ => self.release(id),
        }
    }

    /// An instance's script for event `k`, if it has one.
    fn event_script(&self, id: u32, k: usize) -> Option<u32> {
        self.scripts.instance_events.get(id as usize).copied().flatten().and_then(|e| self.scripts.events.get(e as usize)).and_then(|e| e[k])
    }

    /// Whether the instance is drawn and its drawing is its object's
    /// (instance flag 2 off, 4 on: `wrapper_draw_instance` `0x355D60` draws
    /// it in the object groups' draw): an Object (native 0, from an instance
    /// with flags 1 and 2), an AnimObject or AnimTeeter (`anim_base_new`
    /// `0x34D478`, from one with flag 1) or a Debounce that doesn't hide it.
    pub fn drawn_by_object(&self, id: u32) -> bool {
        self.drawn(id) && self.draws_by_object(id)
    }

    /// Whether the instance's object is one that draws it (drawn or not
    /// this frame): an Object, AnimObject, AnimTeeter or Debounce.
    pub fn draws_by_object(&self, id: u32) -> bool {
        matches!(self.objects.get(&id), Some(ObjectKind::Object | ObjectKind::AnimObject | ObjectKind::AnimTeeter | ObjectKind::Debounce))
    }

    /// Whether the instance is drawn: the world's draw (`0x229FB8`, over
    /// the instance lists, `0x22A358`) takes only instances with flags 1
    /// and 2, so not one whose entry hasn't flag 1 (the triggers, timers,
    /// reset planes, emitters and the pieces things break into), unless a
    /// Debounce sets it; nor while hidden (Hide, DeadNode, RestoreNode
    /// clear flag 2), shattered (a MeshAnim draws its pieces while they fly)
    /// or under a Debounce that hides it.
    pub fn drawn(&self, id: u32) -> bool {
        if self.stripped.contains_key(&id) {
            return false;
        }
        match self.debounces.get(&id) {
            Some(d) if d.hide => return false,
            Some(d) if d.show => {}
            _ if self.scripts.instance_flags.get(id as usize).is_some_and(|f| f & 1 == 0) => return false,
            _ => {}
        }
        match self.objects.get(&id) {
            Some(ObjectKind::MeshAnim) => false,
            Some(k) => k.collides(),
            None => true,
        }
    }

    /// The instances the scripts move: animated, or on a spline, and those
    /// following one (native 18).
    pub fn moving(&self) -> impl Iterator<Item = u32> + '_ {
        let mut ids: Vec<u32> = self.anims.keys().chain(self.teeters.keys()).chain(self.spline_movers.keys()).chain(self.splines_moving.keys()).chain(self.magnets.keys()).chain(self.rollers.keys()).chain(self.slide_followers.keys()).chain(self.holds.keys()).copied().collect();
        for _ in 0..FOLLOW_DEPTH {
            let more: Vec<u32> = self.followers.iter().filter(|(f, (p, ..))| ids.contains(p) && !ids.contains(f)).map(|(f, _)| *f).collect();
            if more.is_empty() {
                break;
            }
            ids.extend(more);
        }
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter()
    }

    /// A follower's matrix while its parent moves (native 18; the
    /// ParentModifier's `parentmod_place` `0x356BD0`): the parent's posed
    /// model object, its translation moved by the offset in that object's
    /// frame. At rest a follower sits where it was placed (its placement
    /// is that object's matrix); `None` while the parent is still.
    pub fn follower_matrix(&self, id: u32) -> Option<Mat4> {
        self.follower_at(id, FOLLOW_DEPTH)
    }

    fn follower_at(&self, id: u32, depth: usize) -> Option<Mat4> {
        let &(parent, object, offset) = self.followers.get(&id)?;
        let poses = self.poses_at(parent, depth.checked_sub(1)?)?;
        let m = poses.get(object).or_else(|| poses.first())?;
        let mut base = *m;
        base.w_axis += m.transform_vector3(offset).extend(0.0);
        Some(base)
    }

    /// A moved instance's objects in the world (game space, its scale in),
    /// where its collision follows them (an object with a modifier swaps
    /// the instance's flag 0x20 for 0x40, `object_add_modifier`): its
    /// spline's matrix (or its first copy's) in place of its own, its
    /// objects posed by its animation. `None` if nothing moves it.
    pub fn poses(&self, id: u32) -> Option<Vec<Mat4>> {
        self.poses_at(id, FOLLOW_DEPTH)
    }

    fn poses_at(&self, id: u32, depth: usize) -> Option<Vec<Mat4>> {
        let info = &self.instances[*self.index.get(&id)?];
        // Its objects posed by its own animation (or as placed), on the
        // parent's frame when it follows one, else on its own base.
        let objects = || match (self.anim_time(id), self.anim_models.get(&info.model)) {
            (Some(t), Some(m)) => m.poses(t),
            _ => info.objects.clone(),
        };
        let base = match self.follower_at(id, depth) {
            Some(base) => base,
            None => self.base(id)?,
        };
        Some(objects().iter().map(|o| base * *o).collect())
    }

    /// The matrix a moved instance's objects stand on (its scale in), as
    /// [`Self::poses`] places them; a follower's aside.
    fn base(&self, id: u32) -> Option<Mat4> {
        let info = &self.instances[*self.index.get(&id)?];
        let scale = Mat4::from_scale(Vec3::splat(info.scale));
        Some(if let Some(m) = self.holds.get(&id) {
            *m
        } else if let Some(r) = self.rollers.get(&id) {
            r.matrix()
        } else if let Some(m) = self.slide_followers.get(&id) {
            *m
        } else if let Some(m) = self.spline_matrix(id) {
            Mat4::from_cols_array_2d(&m) * scale
        } else if let Some(m) = self.copies(id).and_then(|c| c.first().copied()) {
            Mat4::from_cols_array_2d(&m) * scale
        } else if let Some(m) = self.magnets.get(&id) {
            let mut base = Mat4::from_cols_array_2d(&info.matrix);
            base.w_axis = m.pos.extend(1.0);
            base
        } else if self.anim_time(id).is_some() {
            Mat4::from_cols_array_2d(&info.matrix)
        } else {
            return None;
        })
    }

    /// The instance's own matrix now (its scale in): where a follower,
    /// a motion modifier or a hold puts it, else as placed. A RailModifier
    /// with no model object follows it (`railmod_rest_inverse` `0x35BBB0`:
    /// −1 the instance's `+0x10`).
    pub fn root_matrix(&self, id: u32) -> Option<Mat4> {
        self.follower_matrix(id).or_else(|| self.base(id)).or_else(|| self.instance_matrix(id))
    }

    /// Whether the instance's object has a motion modifier (the
    /// ModifierBlock's first slot: a Spline, MultiSpline, Position, Parent,
    /// Roller, Magnet or slide-following modifier).
    pub fn has_motion_modifier(&self, id: u32) -> bool {
        self.spline_movers.contains_key(&id)
            || self.splines_moving.contains_key(&id)
            || self.magnets.contains_key(&id)
            || self.rollers.contains_key(&id)
            || self.followers.contains_key(&id)
            || self.slide_followers.contains_key(&id)
            || self.holds.contains_key(&id)
    }

    /// The boxes a query must cross to meet a moved instance (flag 0x40,
    /// a motion modifier on its object; `instance_list_query`, `0x333F20`): its object's
    /// moving bounds (`+0x164`/`+0x16C`), its place now ± the half-size
    /// its motion modifier was given as it was added (`0x356248` →
    /// `0x350038`: the farthest corner of the instance's box `+0x60`–`+0x74`
    /// from its place `+0x40`; a MagnetModifier keeps its reach, its
    /// setter a stub), set each tick in group 1's second pass
    /// (`wrapper_moving_bounds`, `0x356378`); then each of a
    /// MultiSplineModifier's copies k ≥ 1, its own place ± the same
    /// (`0x35A3E0`, the copy's box at `+0x60`, tested under its flag
    /// 0x20). `None` for an instance not moved by a modifier: only
    /// `object_add_modifier` (`0x354F78`, the motion modifier's slot) swaps
    /// the flag; a UV scroll's slot (`0x355018`), a TexFlip's, a
    /// BoostModifier's, particles' and RailModifiers' leave it, so a
    /// scrolling speed pad keeps flag 0x20 and is met by its box as placed.
    pub fn moving_bounds(&self, id: u32) -> Option<Vec<(Vec3, Vec3)>> {
        if !self.has_motion_modifier(id) {
            return None;
        }
        let info = &self.instances[*self.index.get(&id)?];
        let half = match self.magnets.get(&id) {
            Some(m) => m.reach,
            None => {
                let place = Vec3::new(info.matrix[3][0], info.matrix[3][1], info.matrix[3][2]);
                let (lo, hi) = info.bounds;
                (0..8).map(|k| Vec3::new(if k & 1 == 0 { hi.x } else { lo.x }, if k & 2 == 0 { hi.y } else { lo.y }, if k & 4 == 0 { hi.z } else { lo.z }).distance_squared(place)).fold(0.0, f32::max).sqrt()
            }
        };
        let place = self.follower_matrix(id).or_else(|| self.base(id))?.w_axis.truncate();
        let mut boxes = vec![(place - Vec3::splat(half), place + Vec3::splat(half))];
        for m in self.copies(id).into_iter().flatten().skip(1) {
            let p = Vec3::new(m[3][0], m[3][1], m[3][2]);
            boxes.push((p - Vec3::splat(half), p + Vec3::splat(half)));
        }
        Some(boxes)
    }

    /// A RailModifier's entry box on instance `id` (`railmod_new`
    /// `0x35B1D0`, `railmod_bounds` `0x35BB08`): its object's moving bounds
    /// when it has them ([`Runtime::moving_bounds`]), else the instance's box
    /// as placed (`+0x60`–`+0x74`), each way 100 cm wider.
    pub fn railmod_box(&self, id: u32) -> Option<(Vec3, Vec3)> {
        let (lo, hi) = match self.moving_bounds(id) {
            Some(b) => *b.first()?,
            None => self.instances[*self.index.get(&id)?].bounds,
        };
        Some((lo - Vec3::splat(100.0), hi + Vec3::splat(100.0)))
    }

    /// The objects of an instance's copies k ≥ 1 on its
    /// MultiSplineModifier, each set at its copy's matrix, its objects as
    /// placed: the copies are pool instances, each colliding at its own
    /// matrix like a placed one (`0x35A3E0`; `docs/code/scripts.md`).
    pub fn copy_poses(&self, id: u32) -> Option<Vec<Vec<Mat4>>> {
        let info = &self.instances[*self.index.get(&id)?];
        let scale = Mat4::from_scale(Vec3::splat(info.scale));
        let copies = self.copies(id)?;
        Some(copies.iter().skip(1).map(|m| info.objects.iter().map(|o| Mat4::from_cols_array_2d(m) * scale * *o).collect()).collect())
    }

    /// An instance's objects where it was placed (game space, its scale in).
    pub fn rest_poses(&self, id: u32) -> Option<Vec<Mat4>> {
        let info = &self.instances[*self.index.get(&id)?];
        let m = Mat4::from_cols_array_2d(&info.matrix);
        Some(info.objects.iter().map(|o| m * *o).collect())
    }

    /// A spline of the location, by id.
    pub fn spline(&self, id: u32) -> Option<&Spline> {
        self.splines.get(&id)
    }

    /// What the location's scripts give a spline: its flags (1 a rail, 2 a
    /// stall spot) and surface (`scripts_block_link`).
    pub fn spline_flags(&self, id: u32) -> ssx3_formats::world::script::SplineFlags {
        self.scripts.splines.get(id as usize).copied().unwrap_or_default()
    }

    /// An instance's pieces while its MeshAnim runs ([`MeshAnim::matrices`]).
    pub fn pieces(&self, instance: u32) -> Option<Vec<Mat4>> {
        self.mesh_anims.get(&instance).filter(|m| m.flying()).map(MeshAnim::matrices)
    }

    /// An instance's matrix on its SplineModifier, if it has one.
    pub fn spline_matrix(&self, instance: u32) -> Option<[[f32; 4]; 4]> {
        let m = self.spline_movers.get(&instance)?;
        m.matrix(self.splines.get(&m.spline)?)
    }

    /// Makes `kind` the instance's object (`0x2FAB60`): kept if it holds a
    /// DeadNode (or a Fence or DeadFade, not ported); restarted if the same
    /// type (true, nothing new); else the old one goes with its modifiers.
    /// Returns whether a new object is to be made.
    fn make_object(&mut self, id: u32, kind: ObjectKind) -> bool {
        match self.objects.get(&id) {
            Some(ObjectKind::DeadNode) => false,
            Some(&k) if k == kind => {
                if let Some(a) = self.anims.get_mut(&id) {
                    (a.time, a.done) = (a.start, false);
                }
                false
            }
            _ => {
                self.release(id);
                self.put_object(id, kind);
                true
            }
        }
    }

    /// Makes `kind` the instance's object, at the head of its group: the
    /// newest serial (the object manager's counter `[gp+0x2B08]`; a
    /// DeadNode counts on its own, `[gp+0x2B0C]`, in group 8, which nothing
    /// ticks).
    fn put_object(&mut self, id: u32, kind: ObjectKind) {
        self.objects.insert(id, kind);
        if kind == ObjectKind::DeadNode {
            self.serials.remove(&id);
        } else {
            let n = self.next_serial();
            self.serials.insert(id, n);
        }
    }

    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Whether the instance's object takes modifiers.
    fn modifiable(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|k| k.takes_modifiers())
    }

    /// An instance's texture offset, if its textures scroll.
    pub fn uv_offset(&self, instance: u32) -> Option<[f32; 2]> {
        self.uv_scrolls.get(&instance).map(|u| u.offset)
    }

    /// Calls the handler the scripts keep under `name` in the location's
    /// table, if there is one (`0x309AF8`, `0x309B78`): the race fires
    /// `StartlightBegin` as the countdown starts and `StartgateOpen` at the
    /// go (`0x2349A8`, `0x234B40`).
    pub fn fire(&mut self, name: &str) {
        self.fire_hash(name_hash(name));
    }

    /// [`Self::fire`] by the name's hash (the cinematics' cue lists name
    /// their handlers so, `0x280610`).
    pub fn fire_hash(&mut self, hash: u32) {
        let Value::Table(t) = &self.env else { return };
        let handler = t.lock().unwrap_or_else(|e| e.into_inner()).get(&Value::Kind(hash));
        if let Value::Func(f) = handler {
            let scripts = std::mem::replace(&mut self.scripts, no_scripts());
            let env = self.env.clone();
            vm::call(&scripts.scripts, f, &env, Value::Nil, self);
            self.scripts = scripts;
        }
    }

    /// An instance's object released (native 2, `0x2FBFE8`, parameter 1 =
    /// 1): what it was doing stops and its flags go back to its entry's.
    fn release(&mut self, id: u32) {
        self.objects.remove(&id);
        self.serials.remove(&id);
        self.anims.remove(&id);
        self.splines_moving.remove(&id);
        self.spline_movers.remove(&id);
        self.uv_scrolls.remove(&id);
        self.mesh_anims.remove(&id);
        self.debounces.remove(&id);
        self.cooldowns.remove(&id);
        self.rail_mods.remove(&id);
        self.teeters.remove(&id);
        self.magnets.remove(&id);
        self.emitters.retain(|(i, _)| *i != id);
        self.dynamic_emitters.retain(|(i, _)| *i != id);
        self.halos.retain(|(i, _)| *i != id);
        self.rollers.remove(&id);
        self.slide_followers.remove(&id);
        self.holds.remove(&id);
        self.stripped.remove(&id);
        self.collide_on.remove(&id);
        // A Boost is the instance's object (`boost_destroy` `0x341070`); a
        // ParentModifier goes with its follower's ModifierBlock; a Flag
        // leaves its group (`flag_destroy` → `flagman_remove` `0x34C0C8` →
        // `flag_group_remove` `0x34AC30`: the last member takes its place,
        // and a group left empty is freed).
        self.boosts.retain(|(i, _)| *i != id);
        self.followers.remove(&id);
        for g in &mut self.flags {
            if let Some(k) = g.instances.iter().position(|&i| i == id) {
                g.instances.swap_remove(k);
                break;
            }
        }
        self.flags.retain(|g| !g.instances.is_empty());
    }

    /// The location's table as a save state keeps it (`wscriptman_save`
    /// `0x30B838`, `luno_table_save` of each): a copy, not the table the
    /// scripts go on writing.
    pub fn copy_tables(&mut self) {
        self.env = self.env.saved_table();
    }

    /// What the runtime shares with its loaded location ([`Statics`]).
    pub fn statics(&self) -> Statics {
        Statics {
            scripts: self.scripts.clone(),
            instances: self.instances.clone(),
            index: self.index.clone(),
            splines: self.splines.clone(),
            reach: self.reach.clone(),
            anim_models: self.anim_models.clone(),
        }
    }

    /// An instance of this location by its id word (−1 or another
    /// location's: none).
    fn local_instance(&self, word: i32) -> Option<u32> {
        if word == -1 {
            return None;
        }
        let (loc, id) = object_id(word as u32);
        (loc == self.location && self.index.contains_key(&id)).then_some(id)
    }

    /// `wscript_gate_test` (`0x30BCE8`; `(previous, gate, next)` id words,
    /// −1 none): 1 when the scripts' rider touches the gate (its
    /// interface's `+0x1C`, as native 65's). Otherwise, with P its root and
    /// the gates at their places (`+0x40`), it has strayed back when the
    /// distance P to previous exceeds 1.1 (gp−0x336C) × gate to previous,
    /// or, without a previous gate, P to gate exceeds 1.5 × next to gate.
    /// Strayed, −1 when P to gate exceeds 1.1 (gp−0x3368) × next to gate,
    /// or, without a next gate, 1.5 × gate to previous; else 0.
    fn gate_test(&self, previous: i32, gate: i32, next: i32) -> i32 {
        let place = |w: i32| self.local_instance(w).and_then(|id| self.instance_place(id));
        let gate_word = self.local_instance(gate).map(|id| id << 8 | u32::from(self.location));
        if gate_word.is_some_and(|w| self.mission_rider.touched.contains(&w)) {
            return 1;
        }
        let rider = self.missions.as_ref().map_or(0, |ms| ms.rider);
        let (Some(p), Some(g)) = (self.riders.get(rider).copied(), place(gate)) else { return 0 };
        let (prev, nxt) = (place(previous), place(next));
        let strayed = match (prev, nxt) {
            (Some(a), _) => p.distance(a) > g.distance(a) * 1.1,
            (None, Some(n)) => p.distance(g) > n.distance(g) * 1.5,
            (None, None) => return 0,
        };
        if !strayed {
            return 0;
        }
        let far = match (nxt, prev) {
            (Some(n), _) => p.distance(g) > n.distance(g) * 1.1,
            (None, Some(a)) => p.distance(g) > g.distance(a) * 1.5,
            (None, None) => false,
        };
        if far { -1 } else { 0 }
    }

    /// `debounce_wrap` (`0x3559D8`): a Debounce made over the instance's
    /// object destroys it. Its particle modifiers move to the Debounce
    /// first, each stopped (`wrapper_take_particles` `0x355AE8`: only a
    /// DynamicParticle's stop does anything). An object that had moved the
    /// instance (its matrix not the instance's) leaves it held there by a
    /// Position modifier; otherwise the instance is back as placed, its
    /// animation and UV scroll gone with the object.
    fn debounce_wrap(&mut self, id: u32) {
        if !self.has_object(id) {
            return;
        }
        let moved = if self.has_motion_modifier(id) { self.follower_matrix(id).or_else(|| self.base(id)) } else { None };
        let moved = moved.filter(|m| Some(*m) != self.instance_matrix(id));
        let mut emitters = Vec::new();
        self.emitters.retain(|e| if e.0 == id { emitters.push(e.clone()); false } else { true });
        let mut dynamic = Vec::new();
        self.dynamic_emitters.retain(|e| if e.0 == id { dynamic.push(e.clone()); false } else { true });
        let mut halos = Vec::new();
        self.halos.retain(|e| if e.0 == id { halos.push(*e); false } else { true });
        self.release(id);
        for (_, e) in &mut dynamic {
            e.stopped = true;
        }
        self.emitters.extend(emitters);
        self.dynamic_emitters.extend(dynamic);
        self.halos.extend(halos);
        if let Some(m) = moved {
            self.holds.insert(id, m);
        }
    }

    /// An instance's model.
    pub fn instance_model(&self, id: u32) -> Option<ObjectId> {
        Some(self.instances[*self.index.get(&id)?].model)
    }

    /// An instance's matrix (the scale folded in).
    pub fn instance_matrix(&self, id: u32) -> Option<Mat4> {
        let k = *self.index.get(&id)?;
        Some(Mat4::from_cols_array_2d(&self.instances[k].matrix))
    }

    /// An instance's place in the world (its matrix's translation, the
    /// instance's `+0x40` the MultiParticles read).
    pub fn instance_place(&self, id: u32) -> Option<Vec3> {
        let k = *self.index.get(&id)?;
        let m = self.instances[k].matrix;
        Some(Vec3::new(m[3][0], m[3][1], m[3][2]))
    }

    /// Native 31's placement and audio-frame refresh (`0x297678`,
    /// `0x297CC8`). Object -1 uses the object's current base matrix;
    /// AnimObject/AnimTeeter expose posed sub-objects through vtable
    /// +0xD4/+0xEC, while the other represented kinds use instance +0x40.
    /// None means no live object, or an unresolved animated sub-object.
    pub fn held_sound_place(&self, id: u32, object: i32) -> Option<Vec3> {
        if !self.objects.contains_key(&id) {
            return None;
        }
        if object == -1 {
            let m = self.follower_matrix(id).or_else(|| self.base(id)).or_else(|| self.instance_matrix(id))?;
            return Some(m.w_axis.truncate());
        }
        if matches!(self.objects.get(&id), Some(ObjectKind::AnimObject | ObjectKind::AnimTeeter)) {
            // The posed matrix (`+0xEC`, `0x360BA8`): a model without
            // tracks is posed at rest, its objects as placed.
            let poses = self.poses(id).or_else(|| self.rest_poses(id))?;
            return Some(poses.get(usize::try_from(object).ok()?)?.w_axis.truncate());
        }
        self.instance_place(id)
    }

    /// Where a halo is: its model object's place in the world (the
    /// instance's posed or placed objects), or the instance's.
    pub fn halo_place(&self, id: u32, halo: &Halo) -> Option<Vec3> {
        let poses = self.poses(id).or_else(|| self.rest_poses(id))?;
        let m = usize::try_from(halo.object).ok().and_then(|k| poses.get(k)).or_else(|| poses.first())?;
        Some(m.w_axis.truncate())
    }

    /// A rider touched `id` (event 2: `rider_step_touch_and_tick`, `0x121818`,
    /// `script_event_touch`, `0x309D88`). An instance with an object hands
    /// the touch to it (vtable `+0x144`): Object and AnimObject take the
    /// wrappers' handler (`0x355238`), which raises event 2 at most every
    /// half second (and only if what they wrap agrees, not ported); a
    /// Debounce's is a stub; the others don't collide.
    pub fn touch(&mut self, id: u32) {
        self.touch_by(id, 0, true);
    }

    /// [`Runtime::touch`] by rider `rider` (`player`: driven by a person,
    /// the rider interface's `+0x44`). An object's magnet takes the touch
    /// first (`0x357128`).
    pub fn touch_by(&mut self, id: u32, rider: usize, player: bool) {
        self.touch_with(id, rider, player, Touch::default());
    }

    /// [`Runtime::touch_by`] with what the touch carries (a crash bag's
    /// kick reads it, native 15).
    pub fn touch_with(&mut self, id: u32, rider: usize, player: bool, touch: Touch) {
        if self.debounces.contains_key(&id) || self.objects.get(&id).is_some_and(|k| !k.collides()) {
            return;
        }
        // A RollerModifier turns its object's touches down (its `+0x4C`,
        // `0x3617C0`, is false): a bag is kicked once.
        if self.rollers.contains_key(&id) {
            return;
        }
        if let Some(m) = self.magnets.get_mut(&id) {
            match m.rider {
                None => {
                    if player {
                        m.rider = Some(rider);
                    }
                    return;
                }
                Some(k) if k != rider || !m.done => return,
                _ => {}
            }
        }
        let half = (0.5 / TICK) as i32;
        if self.modifiable(id) {
            if self.cooldowns.contains_key(&id) {
                return;
            }
            self.cooldowns.insert(id, half);
        }
        // `script_event_touch` (or the object's handler, the same): for a
        // person's rider held out, nothing at all; else the touch posted to
        // the manager's queue (`wscript_post_touch`, `0x309508`), then the
        // instance's event-2 script.
        if player && self.touch_held.get(rider).copied().unwrap_or(false) {
            return;
        }
        self.post_touch(id);
        if let Some(s) = self.event_script(id, 2) {
            self.toucher = Some(rider);
            self.toucher_player = player;
            self.touch = touch;
            self.run(s, Some(id));
            self.toucher = None;
            self.touch = Touch::default();
        }
        // Then the object it holds now, if any, waits half a second
        // (`script_event_touch`: its `+0x14C` with 0.5).
        if self.modifiable(id) {
            self.cooldowns.insert(id, half);
        }
    }

    /// `wscript_post_touch` (`0x309508`): a kind-0 event with flags
    /// 0x70000 and the instance's id word (its location in the low byte),
    /// at the queue's end (its count not checked against the 32 records).
    fn post_touch(&mut self, id: u32) {
        self.events.push(ScriptEvent { kind: 0, flags: 0x70000, payload: id << 8 | u32::from(self.location), extra: 0 });
    }

    /// The manager's tick for its events (`wscriptman_tick`, `0x308F98`,
    /// after the riders, the groups 2 and 3): the queue copied and emptied,
    /// each event handed to every running process (a touch first making
    /// its instance current, none current after), by its flags to the
    /// process's handler for its kind and to its current task's. Every
    /// process is a mission (a challenge's), and none runs outside mission
    /// mode (`wscript_mission_query`), so in a race the events reach none:
    /// they are returned, for a mission runner to come.
    pub fn take_events(&mut self) -> Vec<ScriptEvent> {
        std::mem::take(&mut self.events)
    }

    /// The location's challenge records (its Big Challenges).
    pub fn challenges(&self) -> &[ssx3_formats::world::script::Challenge] {
        &self.scripts.challenges
    }

    /// An instance's flags as its entry gives them (`+0x08` at load).
    pub fn entry_flags(&self, id: u32) -> u16 {
        self.scripts.instance_flags.get(id as usize).copied().unwrap_or(0)
    }

    /// Which riders' touches `script_event_touch` turns away
    /// ([`Runtime::touch_held`]).
    pub fn set_touch_held(&mut self, held: &[bool]) {
        self.touch_held = held.to_vec();
    }

    /// The current instance (the manager's `+0x290`), as the manager's
    /// tick sets it for a touch's event.
    pub fn set_current(&mut self, instance: Option<u32>) {
        self.current = instance;
    }

    /// The instances whose collision the scripts have turned off.
    pub fn collision_off(&self) -> impl Iterator<Item = u32> + '_ {
        let stripped = self.stripped.iter().filter(|(_, off)| **off).map(|(id, _)| *id);
        self.objects.iter().filter(|(_, k)| !k.collides()).map(|(id, _)| *id).chain(stripped)
    }

    /// What the instance's object answers its `+0x154` with
    /// ([`ObjectMotion`]): a wrapper its motion modifier's (a
    /// SplineModifier's, a MultiSplineModifier's by copy, a
    /// ParentModifier's; the Position, Roller, Magnet and slide-follower
    /// modifiers keep the base's stub, `0x3606A0`), an AnimObject or
    /// AnimTeeter that and its animation's motion; `None` for the other
    /// classes (stubs) and instances without an object.
    pub fn object_motion(&self, id: u32) -> Option<ObjectMotion> {
        self.object_motion_at(id, FOLLOW_DEPTH)
    }

    fn object_motion_at(&self, id: u32, depth: usize) -> Option<ObjectMotion> {
        let kind = *self.objects.get(&id)?;
        if !kind.takes_modifiers() {
            return None;
        }
        let mut motion = ObjectMotion { modifier: self.modifier_motion(id, id, depth), ..ObjectMotion::default() };
        if let Some(m) = self.splines_moving.get(&id)
            && let Some(spline) = self.splines.get(&m.spline)
        {
            let places = self.copy_poses(id).unwrap_or_default();
            for k in 1..m.count {
                let Some(modifier) = m.motion(spline, k) else { break };
                let places = places.get(k - 1).map(|p| p.iter().map(|o| o.w_axis.truncate()).collect()).unwrap_or_default();
                motion.copies.push(CopyMotion { modifier, places });
            }
        }
        if matches!(kind, ObjectKind::AnimObject | ObjectKind::AnimTeeter) {
            motion.objects = self.anim_motion(id).unwrap_or_default();
        }
        Some(motion)
    }

    /// An AnimObject's or AnimTeeter's model objects' motion from its
    /// animation (`anim_motion_table`, `0x34E260`), about where it poses
    /// them.
    fn anim_motion(&self, id: u32) -> Option<Vec<Motion>> {
        let info = &self.instances[*self.index.get(&id)?];
        let rate = self.anims.get(&id).map(AnimObject::rate_now).or_else(|| self.teeters.get(&id).map(Teeter::rate))?;
        Some(anim_motions(self.anim_models.get(&info.model)?, self.anim_time(id)?, rate, &self.poses(id)?, info.scale))
    }

    /// What instance `id`'s motion modifier's `+0xB4` adds to a hit naming
    /// instance `hit` (the instance itself, or for a ParentModifier's
    /// parent, the follower): a SplineModifier its motion while it moves;
    /// a MultiSplineModifier copy 0's, when the hit names the
    /// instance (its copies are asked by [`ObjectMotion::copies`]); a
    /// ParentModifier its parent's object's `+0x154` with the hit naming
    /// the parent's model object it follows (`parentmod_rail_motion`,
    /// `0x356CD8`) but still the follower's instance, so a parent's
    /// MultiSplineModifier finds no copy and a parent AnimObject's object
    /// turns about where it stands at rest under the follower.
    fn modifier_motion(&self, id: u32, hit: u32, depth: usize) -> Vec<Motion> {
        if let Some(m) = self.spline_movers.get(&id) {
            return self.splines.get(&m.spline).and_then(|s| m.motion(s)).into_iter().collect();
        }
        if let Some(m) = self.splines_moving.get(&id) {
            return self.splines.get(&m.spline).filter(|_| hit == id).and_then(|s| m.motion(s, 0)).into_iter().collect();
        }
        let Some(&(parent, object, _)) = self.followers.get(&id) else { return Vec::new() };
        let Some(depth) = depth.checked_sub(1) else { return Vec::new() };
        if !self.objects.get(&parent).is_some_and(|k| k.takes_modifiers()) {
            return Vec::new();
        }
        let mut out = self.modifier_motion(parent, hit, depth);
        if self.anim_time(parent).is_some()
            && let Some(m) = self.anim_motion(parent).and_then(|m| m.get(object).copied())
        {
            // The parent's object at rest under the follower's matrix.
            let place = self.follower_at(hit, FOLLOW_DEPTH).and_then(|base| {
                let info = &self.instances[*self.index.get(&parent)?];
                Some((base * *info.objects.get(object)?).w_axis.truncate())
            });
            if let Some(origin) = place {
                out.push(Motion { origin, ..m });
            }
        }
        out
    }

    /// Where a MeshAnim's pieces start (`meshanim_new` `0x351608`, its
    /// parameters 13 and 14): the object of another instance of this
    /// location named by 13 if it has one, else the instance's own object
    /// it replaces (`object_make_check` `0x2FAB60` hands it over; native
    /// 13 passes none when there is none): that object's posed matrices
    /// when it has them (vtable `+0xD4`, `+0xDC`: an animated one), or the
    /// model's objects under its posed object `object`; else the model's
    /// objects under that object's matrix (`+0xC4`: its motion modifier's,
    /// else its instance's). With no object, under the instance's own
    /// matrix.
    fn mesh_anim_start(&self, id: u32, other: i32, object: i32) -> MeshStart {
        let named = (other != -1).then(|| object_id(other as u32)).filter(|&(loc, o)| loc == self.location && self.index.contains_key(&o) && self.has_object(o)).map(|(_, o)| o);
        let Some(o) = named.or_else(|| self.has_object(id).then_some(id)) else {
            return MeshStart::Own;
        };
        if self.anim_time(o).is_some()
            && let Some(poses) = self.poses(o)
        {
            return match usize::try_from(object) {
                Err(_) => MeshStart::Posed(poses),
                Ok(n) => poses.get(n).copied().map_or(MeshStart::Own, MeshStart::Under),
            };
        }
        self.root_matrix(o).map_or(MeshStart::Own, MeshStart::Under)
    }

    /// An instance's animation time, if an AnimObject or AnimTeeter plays it.
    pub fn anim_time(&self, instance: u32) -> Option<f32> {
        self.anims.get(&instance).map(|a| a.time).or_else(|| self.teeters.get(&instance).map(|t| t.time))
    }

    /// A rider's weight `force` (cm/s², game space) on a rail at `point`
    /// that follows object `object` of instance `id` (`rail_step` calls the
    /// rail's object's `+0x15C`; an AnimTeeter's, `0x342000`): if that
    /// object animates and the force is over 100, its torque about the
    /// object's place, along the object's y axis, pushes the teeter (turned
    /// round for a negative gain and for the objects in parameter 7).
    pub fn teeter_push(&mut self, id: u32, object: i32, point: Vec3, force: Vec3) {
        let Some(&k) = self.index.get(&id) else { return };
        let Ok(object) = usize::try_from(object) else { return };
        let animates = self.anim_models.get(&self.instances[k].model).is_some_and(|m| m.tracks.get(object).is_some_and(Option::is_some));
        if !animates || force.length() <= 100.0 {
            return;
        }
        let scale = self.instances[k].scale;
        let Some(m) = self.poses(id).and_then(|p| p.get(object).copied()) else { return };
        let Some(t) = self.teeters.get_mut(&id) else { return };
        let mut r = point - m.w_axis.truncate();
        if t.gain < 0.0 {
            r = -r;
        }
        if (t.flip >> (object & 31)) & 1 != 0 {
            r = -r;
        }
        // The object's posed matrix is rigid (its translations alone take
        // the instance's scale, `object_rest_matrices`): its unit y.
        let y = m.transform_vector3(Vec3::Y) * if scale != 0.0 { 1.0 / scale } else { 1.0 };
        t.force += y.dot(r.cross(force));
    }

    /// An instance's copies along its MultiSplineModifier, if it has one
    /// (the first is the instance itself).
    pub fn copies(&self, instance: u32) -> Option<Vec<[[f32; 4]; 4]>> {
        let m = self.splines_moving.get(&instance)?;
        Some(m.matrices(self.splines.get(&m.spline)?))
    }

    /// The instance a native's parameter 0 names: its id, or the current
    /// instance when left at −1.
    fn target(&self, args: &[Arg]) -> Option<u32> {
        match args.iter().find(|a| a.tag == 0).and_then(|a| a.value.as_int()) {
            Some(-1) | None => self.current,
            Some(v) => {
                let (loc, id) = object_id(v as u32);
                (loc == self.location).then_some(id)
            }
        }
    }

    /// `native_random` (`0x3032C0`): `rand_range(lo, hi)`.
    fn random(&mut self, lo: f32, hi: f32) -> f32 {
        self.rand.range(lo, hi)
    }
}

/// The game's string hash (`0x317340`): v = 16 v + c for each byte, folding
/// the top nibble back in when it fills; the scripts key their handlers by it.
pub fn name_hash(name: &str) -> u32 {
    let mut v: u32 = 0;
    for c in name.bytes() {
        v = v.wrapping_mul(16).wrapping_add(u32::from(c));
        let hi = v & 0xF000_0000;
        if hi != 0 {
            v ^= hi >> 23 ^ hi;
        }
    }
    v
}

/// A native's parameter block: its defaults overwritten by the tagged
/// arguments (`0x2FB9E0` and the rest: an integer for a float parameter is
/// converted).
fn params(defaults: &[Value], args: &[Arg]) -> Vec<Value> {
    let mut p = defaults.to_vec();
    for a in args {
        if let Some(slot) = p.get_mut(usize::from(a.tag)) {
            *slot = match (&*slot, &a.value) {
                (Value::Float(_), v) => v.as_float().map_or(Value::Nil, Value::Float),
                (_, v) => v.clone(),
            };
        }
    }
    p
}

fn f(p: &[Value], k: usize) -> f32 {
    p.get(k).and_then(Value::as_float).unwrap_or(0.0)
}

fn i(p: &[Value], k: usize) -> i32 {
    p.get(k).and_then(Value::as_int).unwrap_or(0)
}

/// A slide member's size from its box (`slide_add`): its smallest side ×
/// 0.2 (`[gp−0x3CD0]`, `[gp−0x3CCC]`, `[gp−0x3CC8]` for x, y, z).
const SLIDE_SIZE: [f32; 3] = [0.2; 3];

fn slide_size(lo: Vec3, hi: Vec3) -> f32 {
    let (x, y, z) = ((hi.x - lo.x).abs(), (hi.y - lo.y).abs(), (hi.z - lo.z).abs());
    if x < y && x < z {
        x * SLIDE_SIZE[0]
    } else if y <= x && y < z {
        y * SLIDE_SIZE[1]
    } else {
        z * SLIDE_SIZE[2]
    }
}

impl Host for Runtime {
    fn native(&mut self, index: u8, args: &[Arg]) -> Value {
        // The missions' natives (40, 47, 50, 59, 62–65, 75, 76, 78, 79,
        // 81, 83, 98: `mission`).
        if let Some(v) = self.mission_native(index, args) {
            return v;
        }
        match index {
            // Object (`0x2FBDF8`; defaults `0x4FAEF0`): a wrapper for
            // scripting, to take modifiers. Parameter 1 set gives the
            // instance collision by its own box (`object_new` `0x356878`:
            // 0x40 off, 0x20 on), till the object goes; parameter 2 hands
            // its drawing to the object (the same picture).
            0 => {
                if let Some(id) = self.target(args)
                    && self.make_object(id, ObjectKind::Object)
                    && i(&params(&[Value::Int(-1), Value::Int(0), Value::Int(0)], args), 1) != 0
                {
                    self.collide_on.insert(id);
                }
            }
            // Hide (`0x2FF878`): unless it already holds a Hide or a
            // DeadNode, its object goes and a Hide takes its place (collision
            // off; what it does to the drawing isn't read).
            29 => {
                if let Some(id) = self.target(args)
                    && !matches!(self.objects.get(&id), Some(ObjectKind::Hide | ObjectKind::DeadNode))
                {
                    self.release(id);
                    self.put_object(id, ObjectKind::Hide);
                }
            }
            // SplineModifier (`0x2FDBF8`; defaults `0x4FB178`): 1 the spline
            // (required), 2 the end mode (1), 3 the facing (3), 4 the speed
            // (km/h; 20), 5 a turn (degrees), 6 a position to start at, 7 a
            // random spread on it, 8 moving (1), 9 an acceleration (m/s²)
            // and 10 for how long (s).
            19 => {
                let p = params(
                    &[
                        Value::Int(-1),
                        Value::Int(-1),
                        Value::Int(1),
                        Value::Int(3),
                        Value::Float(20.0),
                        Value::Float(0.0),
                        Value::Float(0.0),
                        Value::Float(0.0),
                        Value::Int(1),
                        Value::Float(0.0),
                        Value::Float(0.0),
                    ],
                    args,
                );
                let spline_id = i(&p, 1);
                if spline_id != -1
                    && let Some(id) = self.target(args)
                    && self.modifiable(id)
                {
                    let (loc, rid) = object_id(spline_id as u32);
                    if loc == self.location
                        && let Some(length) = self.splines.get(&rid).map(Spline::length)
                    {
                        let speed = f(&p, 4) * 27.777_78;
                        let mut s = if speed >= 0.0 { 0.0 } else { length };
                        if f(&p, 6) != 0.0 {
                            s = f(&p, 6);
                        }
                        s += self.random(-1.0, 1.0) * f(&p, 7);
                        if !(0.0..=length).contains(&s) {
                            s = 0.0;
                        }
                        let m = SplineMover {
                            spline: rid,
                            end_mode: i(&p, 2),
                            facing: i(&p, 3),
                            // × 0.017453294 (`gp−0x2A6C`, `0x3C8EFA36`), one
                            // ulp over `to_radians`'s.
                            angle: f(&p, 5) * 0.017_453_294,
                            speed,
                            accel: f(&p, 9) * 100.0,
                            accel_time: f(&p, 10),
                            s,
                            length,
                            moving: i(&p, 8) != 0,
                            stopped: false,
                        };
                        self.spline_movers.insert(id, m);
                    }
                }
            }
            // AnimObject (`0x2FB9E0`; defaults `0x4FAE98`): 1 the mode (1),
            // 2 backwards if 1, 3 and 4 start and end (frames, −1: the
            // animation's), 5 and 6 the rate (frames a second; a random one
            // between them if 6 is set), 7 the time to start at (−1: the
            // start), 8 a random start.
            3 => {
                let p = params(
                    &[Value::Int(-1), Value::Int(1), Value::Int(0), Value::Float(-1.0), Value::Float(-1.0), Value::Float(30.0), Value::Float(0.0), Value::Float(-1.0), Value::Int(0)],
                    args,
                );
                if let Some(id) = self.target(args)
                    && let Some(&k) = self.index.get(&id)
                    && self.make_object(id, ObjectKind::AnimObject)
                {
                    let info = &self.instances[k];
                    let start = if f(&p, 3) >= 0.0 { f(&p, 3) / 30.0 } else { info.anim_start };
                    let end = if f(&p, 4) < 0.0 { info.anim_length } else { f(&p, 4) / 30.0 };
                    let mut time = if f(&p, 7) < 0.0 { start } else { f(&p, 7) / 30.0 };
                    time = time.clamp(start.min(end), end.max(start));
                    if i(&p, 8) != 0 {
                        time = self.random(start, end);
                    }
                    let mut rate = if f(&p, 6) == 0.0 { f(&p, 5) / 30.0 } else { self.random(f(&p, 5) / 30.0, f(&p, 6) / 30.0) } * TICK;
                    if i(&p, 2) == 1 {
                        rate = -rate;
                    }
                    self.anims.insert(id, AnimObject::new(i(&p, 1) as u16, start, end, time, rate));
                }
            }
            // MultiSplineModifier (`0x2FDDE8`; defaults `0x4FB1A8`): 1 the
            // spline (required), 2 the facing (3), 3 the speed (km/h; 20),
            // 4 a turn (degrees), 5 a position to start at, 6–9 the line's
            // colour (1, 0, 0, 0), 10 whether its spline is drawn (1), 11
            // the copies (2).
            20 => {
                let p = params(
                    &[
                        Value::Int(-1),
                        Value::Int(-1),
                        Value::Int(3),
                        Value::Float(20.0),
                        Value::Float(0.0),
                        Value::Float(0.0),
                        Value::Float(1.0),
                        Value::Float(0.0),
                        Value::Float(0.0),
                        Value::Float(0.0),
                        Value::Int(1),
                        Value::Int(2),
                    ],
                    args,
                );
                let spline_id = i(&p, 1);
                if spline_id != -1
                    && let Some(id) = self.target(args)
                    && self.modifiable(id)
                {
                    let (loc, rid) = object_id(spline_id as u32);
                    if loc == self.location
                        && let Some(spline) = self.splines.get(&rid)
                    {
                        let length = spline.length();
                        let speed = f(&p, 3) * 27.777_78;
                        let mut s = if speed >= 0.0 { 0.0 } else { length };
                        if f(&p, 5) != 0.0 {
                            s = f(&p, 5);
                        }
                        if !(0.0..=length).contains(&s) {
                            s = 0.0;
                        }
                        let line = (i(&p, 10) != 0).then(|| [f(&p, 6), f(&p, 7), f(&p, 8), f(&p, 9)]);
                        let m = MultiSpline { spline: rid, count: i(&p, 11).max(1) as usize, facing: i(&p, 2), angle: f(&p, 4).to_radians(), speed, s, length, line };
                        self.splines_moving.insert(id, m);
                    }
                }
            }
            // UVScrollModifier (`0x2FDFE8`; defaults `0x4FB1E0`): 1 the mode
            // (5), 2 and 3 the offset to start at, 4 and 5 the speed (a
            // tick; 1/60), 6 and 7 the run and rest (s; 1, 0).
            21 => {
                let tick = Value::Float(1.0 / 60.0);
                let p = params(
                    &[Value::Int(-1), Value::Int(5), Value::Float(0.0), Value::Float(0.0), tick.clone(), tick, Value::Float(1.0), Value::Float(0.0)],
                    args,
                );
                if let Some(id) = self.target(args)
                    && self.modifiable(id)
                {
                    let u = UvScroll { mode: i(&p, 1), offset: [f(&p, 2), f(&p, 3)], speed: [f(&p, 4), f(&p, 5)], on: f(&p, 6), off: f(&p, 7), timer: 0.0, running: true };
                    self.uv_scrolls.insert(id, u);
                }
            }
            // The mode tests (`0x303B20`, `0x303AB8`, `0x303B88`): parameter
            // 0 an index into the table for mode byte 0x535610, 0x535611 or
            // 0x535612.
            43 | 42 | 108 => {
                let which = match index {
                    43 => 0,
                    42 => 1,
                    _ => 2,
                };
                let k = args.iter().find(|a| a.tag == 0).and_then(|a| a.value.as_int()).unwrap_or(-1);
                let hit = usize::try_from(k).ok().and_then(|k| MODE_TABLES[which].get(k)).is_some_and(|&v| v == self.modes[which]);
                return Value::Int(i32::from(hit));
            }
            // An instance's state (`native_deadnode`, `0x2FC148` →
            // `0x2FBFE8`; defaults `0x4FAF00`: the instance −1, the mode 0):
            // parameter 1 = 1 releases its object (its flags back to its
            // entry's); 0, the default, makes a DeadNode and 3 a RestoreNode
            // in its place (unless it holds a DeadNode, or for 3 a
            // RestoreNode), collision off.
            2 => {
                let mode = args.iter().find(|a| a.tag == 1).and_then(|a| a.value.as_int()).unwrap_or(0);
                if let Some(id) = self.target(args) {
                    let held = self.objects.get(&id).copied();
                    match mode {
                        1 if held != Some(ObjectKind::DeadNode) => self.release(id),
                        0 if held != Some(ObjectKind::DeadNode) => {
                            self.release(id);
                            self.put_object(id, ObjectKind::DeadNode);
                        }
                        3 if !matches!(held, Some(ObjectKind::DeadNode | ObjectKind::RestoreNode)) => {
                            self.release(id);
                            self.put_object(id, ObjectKind::RestoreNode);
                        }
                        _ => {}
                    }
                }
            }
            // MeshAnim (`0x2FCD18`; defaults `0x4FAFE8`): 1 what follows
            // (0), 2 the gravity (0.1), 3 the touch's share (1), 4 the time
            // (2 s), 5–7 the velocity's spread (600, 300, 600 cm/s), 8–10 a
            // velocity added (0), 11 the spin (360°/s), 12 the fade-out time
            // (−1 none; [`MeshAnim::alpha`]), 13 and 14 another instance and
            // a posed object of its to start the pieces from (−1, −1). Not
            // over a DeadNode; one already running goes on.
            13 => {
                let p = params(
                    &[
                        Value::Int(-1),
                        Value::Int(0),
                        Value::Float(0.1),
                        Value::Float(1.0),
                        Value::Float(2.0),
                        Value::Float(600.0),
                        Value::Float(300.0),
                        Value::Float(600.0),
                        Value::Float(0.0),
                        Value::Float(0.0),
                        Value::Float(0.0),
                        Value::Float(360.0),
                        Value::Float(-1.0),
                        Value::Int(-1),
                        Value::Int(-1),
                    ],
                    args,
                );
                if let Some(id) = self.target(args)
                    && let Some(&k) = self.index.get(&id)
                    && !matches!(self.objects.get(&id), Some(ObjectKind::DeadNode | ObjectKind::MeshAnim))
                {
                    let info = &self.instances[k];
                    let (m, scale, objects) = (Mat4::from_cols_array_2d(&info.matrix), info.scale, info.objects.clone());
                    let spin = f(&p, 11).to_radians() * TICK;
                    let spread = Vec3::new(f(&p, 5), f(&p, 6), f(&p, 7));
                    // The added velocity, and while a touch runs (the
                    // manager's `+0x294`, set by `script_event_touch` to the
                    // toucher's contact `Rider+0xA60`) its direction of
                    // travel × |its speed into it| × parameter 3
                    // (`meshanim_new` `0x351608`).
                    let mut added = Vec3::new(f(&p, 8), f(&p, 9), f(&p, 10));
                    if self.toucher.is_some() {
                        added += self.touch.dir * self.touch.speed.abs() * f(&p, 3);
                    }
                    let worlds: Vec<Mat4> = match self.mesh_anim_start(id, i(&p, 13), i(&p, 14)) {
                        MeshStart::Posed(poses) => (0..objects.len()).map(|n| poses.get(n).copied().unwrap_or(m)).collect(),
                        MeshStart::Under(base) => objects.iter().map(|o| base * *o).collect(),
                        MeshStart::Own => objects.iter().map(|o| m * *o).collect(),
                    };
                    let mut pieces: Vec<Piece> = worlds
                        .iter()
                        .map(|&w| {
                            let r = Mat3::from_mat4(w);
                            let r = Mat3::from_cols(r.x_axis.normalize_or_zero(), r.y_axis.normalize_or_zero(), r.z_axis.normalize_or_zero());
                            Piece { pos: w.w_axis.truncate(), rot: Quat::from_mat3(&r).normalize(), axis: Vec3::Z, rate: 0.0, vel: Vec3::ZERO }
                        })
                        .collect();
                    for piece in &mut pieces {
                        piece.rate = spin * (self.show.range(0.0, 1.0) * 0.5 + 0.5);
                        let axis = Vec3::new(self.show.range(-1.0, 1.0), self.show.range(-1.0, 1.0), self.show.range(-1.0, 1.0));
                        piece.axis = axis.normalize_or(Vec3::Z);
                    }
                    for piece in &mut pieces {
                        let mut v = [0.0; 3];
                        for (a, x) in v.iter_mut().enumerate() {
                            *x = spread[a] * self.show.range(0.0, 1.0) * TICK;
                            if a < 2 && self.show.range(0.0, 1.0) < 0.5 {
                                *x = -*x;
                            }
                        }
                        piece.vel = added * TICK + Vec3::from(v);
                    }
                    self.release(id);
                    self.put_object(id, ObjectKind::MeshAnim);
                    self.mesh_anims.insert(id, MeshAnim { time: f(&p, 4), end: i(&p, 1), gravity: f(&p, 2), scale, fade: f(&p, 12), pieces });
                }
            }
            // Debounce (`0x2FC4F8`; defaults `0x4FAF28`): 1 the time (1 s),
            // 2 what follows (1), 3 the drawing (−1). Not over a DeadNode;
            // one already running goes on (its restart, vtable `+0x12C`,
            // isn't read).
            1 => {
                let p = params(&[Value::Int(-1), Value::Float(1.0), Value::Int(1), Value::Int(-1)], args);
                if let Some(id) = self.target(args)
                    && self.index.contains_key(&id)
                    && self.objects.get(&id) != Some(&ObjectKind::DeadNode)
                    && self.objects.get(&id) != Some(&ObjectKind::Debounce)
                {
                    self.debounce_wrap(id);
                    let ticks = (f(&p, 1) / TICK) as i32;
                    self.put_object(id, ObjectKind::Debounce);
                    self.debounces.insert(id, Debounce { ticks, end: i(&p, 2), hide: i(&p, 3) == 0, show: i(&p, 3) == 1 });
                }
            }
            // The current instance (`0x302690`): the one parameter 0 names
            // becomes the manager's (`+0x290`), the default target of the
            // natives that follow.
            44 => {
                self.current = args.iter().find(|a| a.tag == 0).and_then(|a| a.value.as_int()).and_then(|v| {
                    let (loc, id) = object_id(v as u32);
                    (loc == self.location && self.index.contains_key(&id)).then_some(id)
                });
            }
            // Camera shakes (`native_cam_shake` `0x304E18`; defaults
            // `0x4FB740`: 0 a mode (0, the only one that acts), 1 by an
            // instance (1), 2 the instance (−1: the current one), 3 a
            // scale on the distance (1)): by an instance, each player's
            // camera asked row 0 at its rider's distance from the
            // instance's object × the scale; else the touching player's at
            // no distance.
            91 => {
                let p = params(&[Value::Float(0.0), Value::Int(1), Value::Int(-1), Value::Float(1.0)], args);
                if f(&p, 0) == 0.0 {
                    if i(&p, 1) != 0 {
                        let id = match i(&p, 2) {
                            -1 => self.current,
                            v => {
                                let (loc, id) = object_id(v as u32);
                                (loc == self.location).then_some(id)
                            }
                        };
                        let at = id.and_then(|id| self.poses_at(id, FOLLOW_DEPTH).and_then(|p| p.first().map(|m| m.w_axis.truncate())).or_else(|| self.instance_place(id)));
                        if let Some(at) = at {
                            for (k, pos) in self.players.iter().enumerate() {
                                self.cam_shakes.push((k, pos.distance(at) * f(&p, 3)));
                            }
                        }
                    } else if let Some(k) = self.toucher.filter(|_| self.toucher_player) {
                        self.cam_shakes.push((k, 0.0));
                    }
                }
            }
            // A lightning strike (`native_lightning` `0x305388`; its one
            // argument read and unused): for a touching rider whose
            // interface answers `+0x44` (a player's), `lightning_start(0)`
            // (`0x390A18`, which acts only while lightning is on).
            92 => {
                if self.toucher.is_some() && self.toucher_player {
                    self.lightnings += 1;
                }
            }
            // Whether the instance's animation passed a frame on its last
            // step (`native_object_at` `0x3016F0`, defaults `0x4FB600`: the
            // instance −1, the frame −1; its object's `+0x104` with the
            // frame / 30: an AnimObject's `anim_passed`); 0 without one.
            55 => {
                let p = params(&[Value::Int(-1), Value::Float(-1.0)], args);
                let t = f(&p, 1) * 0.033_333_335;
                let passed = self.target(args).is_some_and(|id| match (self.anims.get(&id), self.teeters.get(&id)) {
                    (Some(a), _) => a.passed(t),
                    (None, Some(teeter)) => teeter.passed(t),
                    _ => false,
                });
                return Value::Int(i32::from(passed));
            }
            // Whether the instance (parameter 0, else the current one) has
            // an object (`0x302E58`).
            52 => {
                let has = self.target(args).is_some_and(|id| self.has_object(id));
                return Value::Int(i32::from(has));
            }
            // The instance's object's frame (`native_object_frame`
            // `0x3013A8`; parameter 0 the instance, −1 the current one):
            // its vtable `+0xF4` as a float, −1 without an instance or an
            // object. The animated classes' (`0x360B30`) give the
            // animated base's time (A `+0x00`) × 30; every other class's
            // 0.0 (`0x360478`).
            54 => {
                let frame = match self.target(args) {
                    Some(id) if self.has_object(id) => match (self.anims.get(&id), self.teeters.get(&id)) {
                        (Some(a), _) => a.time * 30.0,
                        (None, Some(t)) => t.time * 30.0,
                        _ => 0.0,
                    },
                    _ => -1.0,
                };
                return Value::Float(frame);
            }
            // A free-ride test (`0x306D48` → `0x1E35B8`): 1 outside a race
            // (mode byte `0x535611` clear) unless the third mode byte is 6
            // or 9, and only while a saved-game flag (`0x147580` with 0) is
            // clear (no saved game here: clear). Its parameters (two, 0)
            // aren't read.
            110 => {
                let free = self.modes[1] == 0 && !matches!(self.modes[2], 6 | 9);
                return Value::Int(i32::from(free));
            }
            // RailModifier (`0x2FEEF0` → `0x355900`, `0x35B1D0`; defaults
            // `0x4FB428`): 1 a spline (required), 2 the model object it
            // follows (kept at `+0x34`, the rail hit's `+0x5C`). On an object that takes modifiers and hasn't one for
            // that spline (`0x352EE0`), the spline's segments go into the
            // rail grid, moving with the object.
            48 => {
                let p = params(&[Value::Int(-1), Value::Int(-1), Value::Int(-1)], args);
                let spline_id = i(&p, 1);
                if spline_id != -1
                    && let Some(id) = self.target(args)
                    && self.modifiable(id)
                {
                    let (loc, rid) = object_id(spline_id as u32);
                    let list = self.rail_mods.entry(id).or_default();
                    if loc == self.location && !list.iter().any(|(r, _)| *r == rid) {
                        list.push((rid, i(&p, 2)));
                    }
                }
            }
            // A random number between parameters 0 and 1 (`0x3032C0`;
            // 0 and 1 by default; `0x317558`).
            77 => {
                let p = params(&[Value::Float(0.0), Value::Float(1.0)], args);
                return Value::Float(self.random(f(&p, 0), f(&p, 1)));
            }
            // An option test (`native_option`, `0x305ED8`): 1 unless the
            // rules' global flags (`0x5302D0`) have bit 6, 8 or 7 set for
            // parameter 0 (0 by default) = 0, 1 or 2 (Multipliers,
            // Power-ups, No Point Icons); 1 for any other parameter.
            99 => {
                let p = params(&[Value::Int(0)], args);
                let bit = match i(&p, 0) {
                    0 => 6,
                    1 => 8,
                    2 => 7,
                    _ => return Value::Int(1),
                };
                return Value::Int(i32::from(self.options >> bit & 1 == 0));
            }
            // The shade (`0x303CA8`, no parameters): the scripts' rider (the
            // manager's first word, the toucher) is in shade this tick
            // (`Rider+0x3FC` = 1; the tunnel volume on location 30).
            74 => {
                if let Some(r) = self.toucher {
                    self.rider_effects.push((r, RiderEffect::Shade));
                }
            }
            // A rider effect (`0x2FF578`; defaults `0x4FB4E8`): 0 the rider
            // (the toucher), 1 the kind, 2 an amount.
            27 => {
                let p = params(&[Value::Int(-1), Value::Int(0), Value::Float(0.0)], args);
                let rider = match i(&p, 0) {
                    -1 => self.toucher,
                    k => usize::try_from(k).ok(),
                };
                let effect = match i(&p, 1) {
                    1 => Some(RiderEffect::SpeedBoost(f(&p, 2))),
                    2 => Some(RiderEffect::TrickBoost(f(&p, 2))),
                    5 => Some(RiderEffect::Reset),
                    k @ (3 | 4 | 6) => Some(RiderEffect::Meter(k as u8, f(&p, 2))),
                    _ => None,
                };
                if let (Some(r), Some(e)) = (rider, effect) {
                    self.rider_effects.push((r, e));
                }
            }
            // An object's particle modifiers (`native_modifiers` `0x3021B8`;
            // 0 the instance, 1 the mode; script-objects-1.md, *The
            // ModifierBlock*): both modes walk only the particle list. Mode 0
            // (`modifiers_reset` `0x352CF0`) calls each one's stop, which
            // only a DynamicParticle's does (`dynparticlemod_stop`: it stops
            // emitting and empties); mode 1 (`modifiers_step` `0x352D40`)
            // destroys the Halos (kind 3). The motion modifier, the UV
            // scroll and the BoostModifier are left alone.
            69 => {
                let p = params(&[Value::Int(-1), Value::Int(-1)], args);
                if let Some(id) = self.target(args)
                    && self.modifiable(id)
                {
                    match i(&p, 1) {
                        0 => self.dynamic_emitters.iter_mut().filter(|(i, _)| *i == id).for_each(|(_, e)| e.stopped = true),
                        1 => self.halos.retain(|(i, _)| *i != id),
                        _ => {}
                    }
                }
            }
            // The sounds (`[gp+0x428]`; defaults `0x4FB508`, `0x4FB518`,
            // `0x4FB528`, all −1): 0 the instance, 1 the sound's number
            // (0 none), 2 for 31 the object to follow.
            30 | 31 | 73 => {
                let p = params(&[Value::Int(-1), Value::Int(-1), Value::Int(-1)], args);
                let sound = i(&p, 1);
                if let Some(instance) = self.target(args)
                    && sound != 0
                {
                    // Kept until a player takes them, the oldest dropped past 64.
                    if self.sounds.len() >= 64 {
                        self.sounds.remove(0);
                    }
                    self.sounds.push(match index {
                        30 => ScriptSound::Once { instance, sound },
                        31 => ScriptSound::Attach { instance, object: i(&p, 2), sound },
                        _ => ScriptSound::Detach { instance, sound },
                    });
                }
            }
            // A teleport (`native_beam` `0x300498`; 0 the target instance,
            // else the current one): the touching rider goes to the
            // target's matrix (its object's, vtable `+0xC4`, if it has one;
            // the targets here are still).
            34 => {
                if let (Some(rider), Some(id)) = (self.toucher, self.target(args))
                    && let Some(m) = self.instance_matrix(id)
                {
                    self.rider_effects.push((rider, RiderEffect::Teleport(m)));
                }
            }
            // The ride state (`native_ride_state`, `0x301D70`; defaults
            // `0x4FB610`: −1, −1): parameter 0 the state, 1 a flag; for the
            // scripts' rider when a person rides it (its interface's `+0x4C`
            // xor 1; none: nothing), with the flag 0, its entry in
            // `0x445A40` (0 past 7, unsigned) to `section_enter_event`,
            // the mission under way stopped first unless the entry is 1
            // (`wscript_mission_abort` `0x30B520`). Nil.
            67 => {
                let p = params(&[Value::Int(-1), Value::Int(-1)], args);
                if let Some(rider) = self.toucher.filter(|_| self.toucher_player)
                    && i(&p, 1) == 0
                {
                    let entry = usize::try_from(i(&p, 0)).ok().and_then(|s| RIDE_STATES.get(s)).copied().unwrap_or(0);
                    if entry != 1
                        && let Some(ms) = self.missions.as_mut()
                    {
                        ms.stop_all();
                    }
                    self.rider_effects.push((rider, RiderEffect::RideState(entry)));
                }
            }
            // The zone (`native_stream_zone`, `0x301F38`; defaults
            // `0x4FB620`: −1, −1, −1), for the scripts' rider when a person
            // rides it (its `+0x6C0` vtable `+0x4C`, xor 1): the modes that
            // act (0, 2–5) go to the game ([`Zone`]).
            68 => {
                let p = params(&[Value::Int(-1), Value::Int(-1), Value::Int(-1)], args);
                let mode = i(&p, 1);
                let kind = usize::try_from(i(&p, 2)).ok().and_then(|s| RIDE_STATES.get(s)).copied().unwrap_or(0);
                if let Some(rider) = self.toucher.filter(|_| self.toucher_player)
                    && matches!(mode, 0 | 2..=5)
                {
                    self.rider_effects.push((rider, RiderEffect::Zone(Zone { order: i(&p, 0), mode, kind })));
                }
            }
            // HaloModifier (`0x3054E8`; defaults `0x4FB768`): 1 the kind
            // (0), 2 the model object (−1), 3 the alpha and 4–6 the colour
            // (1), 7 the size (100 cm), 8 the spin (0, degrees a tick). On an
            // object that takes modifiers.
            97 => {
                let p = params(
                    &[Value::Int(-1), Value::Int(0), Value::Int(-1), Value::Float(1.0), Value::Float(1.0), Value::Float(1.0), Value::Float(1.0), Value::Float(100.0), Value::Int(0)],
                    args,
                );
                if let Some(id) = self.target(args)
                    && self.modifiable(id)
                {
                    let halo = Halo { kind: i(&p, 1).max(0) as u32, object: i(&p, 2), colour: Vec4::new(f(&p, 4), f(&p, 5), f(&p, 6), f(&p, 3)), size: f(&p, 7), spin: i(&p, 8) as f32, angle: 0.0 };
                    self.halos.push((id, halo));
                }
            }
            // MultiParticle (`0x3067B8`; defaults `0x4FB968`): the particle
            // record (words 0–53, the life's spread not clamped), 54 the
            // manager's slot (0) and 55 how many instances it takes (128).
            // A slot already made is kept (`0x357540`).
            105 => {
                let mut w = crate::particle::default_words();
                w[54] = 0.0;
                let mut capacity = 128.0;
                for a in args {
                    let Some(v) = a.value.as_float() else { continue };
                    match usize::from(a.tag) {
                        55 => capacity = v,
                        k => {
                            if let Some(slot) = w.get_mut(k) {
                                *slot = v;
                            }
                        }
                    }
                }
                if let Some(k) = usize::try_from(w[54] as i32).ok().filter(|&k| self.multi.get(k).is_some_and(|m| m.is_none())) {
                    let seed = self.show.range(0.0, 1.0).to_bits();
                    let emitter = crate::particle::Emitter::new(crate::particle::ParticleParams::from_words(&w), Mat4::IDENTITY, seed);
                    self.multi[k] = Some(crate::particle::MultiParticle::new(emitter, capacity.max(0.0) as usize));
                }
            }
            // A ParentModifier (`native_parent` `0x2FD988`; defaults
            // `0x4FB158`): 0 the parent (none: the current one), 1 the
            // follower (none: nothing), 2 the parent's model object, 3–5 an
            // offset. The parent's object mustn't be a DeadNode, the
            // follower's must take modifiers; the modifier goes on the
            // follower (`0x355440`).
            18 => {
                let p = params(&[Value::Int(-1), Value::Int(-1), Value::Int(0), Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)], args);
                let id = |v: i32| -> Option<u32> {
                    let (loc, id) = object_id(v as u32);
                    (loc == self.location).then_some(id)
                };
                let parent = match i(&p, 0) {
                    -1 => self.current,
                    v => id(v),
                };
                let follower = match i(&p, 1) {
                    -1 => None,
                    v => id(v),
                };
                if let (Some(parent), Some(follower)) = (parent, follower)
                    && self.objects.contains_key(&parent)
                    && self.objects.get(&parent) != Some(&ObjectKind::DeadNode)
                    && self.modifiable(follower)
                {
                    self.followers.insert(follower, (parent, i(&p, 2).max(0) as usize, Vec3::new(f(&p, 3), f(&p, 4), f(&p, 5))));
                }
            }
            // A Boost (`native_boost` `0x2FBBF0`; defaults `0x4FAEC8`): 1
            // the mode (0), 2 a time (1 s), 3 the factor, 4 the speed (km/h),
            // 5–7 a direction (none: see [`Boost::direction`]). All 26 retail
            // calls: mode 2, 100 km/h, factor 0.9, the instance's y: one-way
            // volumes.
            7 => {
                let p = params(&[Value::Int(-1), Value::Int(0), Value::Float(1.0), Value::Float(1.0), Value::Float(0.0), Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)], args);
                if let Some(id) = self.target(args)
                    && let Some(m) = self.instance_matrix(id)
                {
                    // `boost_new` (`0x340E50`).
                    let given = Vec3::new(f(&p, 5), f(&p, 6), f(&p, 7));
                    let mode = i(&p, 1);
                    let mut direction = (given != Vec3::ZERO).then(|| given.normalize());
                    let mut speed = f(&p, 4) * 27.78;
                    if mode == 2 {
                        // (The game's instance matrix is a pure turn; this one
                        // carries the scale.)
                        direction = direction.map(|d| m.transform_vector3(-d).normalize_or_zero());
                        speed = -speed;
                    }
                    let serial = self.next_serial();
                    let boost = Boost { mode, time: (f(&p, 2) * 60.0) as i32, age: 0, factor: f(&p, 3), speed, direction, done: false, serial };
                    self.boosts.push((id, boost));
                }
            }
            // A spline's rails off or on (`native_spline_rails` `0x300848`;
            // defaults `0x4FB548`): 0 the spline (index << 8 | location; none
            // does nothing), 1 on (1) or off (0). Off takes its segments out
            // of the collision grid (`0x358248`) and lists it, on puts them
            // back (`0x358460`) if listed (`0x3585F0`): the falling trees'
            // rails, off until a tree has come down.
            35 => {
                let p = params(&[Value::Int(-1), Value::Int(1)], args);
                let id = i(&p, 0);
                if id != -1 {
                    let (loc, spline) = object_id(id as u32);
                    if loc == self.location {
                        if i(&p, 1) == 0 {
                            if self.splines_off.len() < 128 {
                                self.splines_off.insert(spline);
                            }
                        } else {
                            self.splines_off.remove(&spline);
                        }
                    }
                }
            }
            // The crowds (`native_crowd` `0x3038C8`; defaults `0x4FB680`): 0
            // the instance (none: the current one), 1 the mode (−1: none), 2
            // and 3 a model object and mesh. Mode 0 shows the flipbook on
            // that mesh's material, 2 lists the instance for camera flashes,
            // 3 takes it off.
            88 => {
                let p = params(&[Value::Int(-1), Value::Int(-1), Value::Int(0), Value::Int(0)], args);
                let target = match i(&p, 0) {
                    -1 => self.current.map(|id| (self.location, id)),
                    v => Some(object_id(v as u32)),
                };
                if let Some(id) = target {
                    match i(&p, 1) {
                        0 => self.crowd_meshes.push((id, i(&p, 2).max(0) as usize, i(&p, 3).max(0) as usize)),
                        2 => self.crowd_asks.push((true, id)),
                        3 => self.crowd_asks.push((false, id)),
                        _ => {}
                    }
                }
            }
            // An instance into a MultiParticle (`native_multiparticle`
            // `0x3069D8`; defaults `0x4FBA50`): 0 the slot, 1 the instance
            // (−1: the current one), 2 set: out (`0x3575D8`) instead of in
            // (`0x3575B0`).
            106 => {
                let p = params(&[Value::Int(0), Value::Int(-1), Value::Int(0)], args);
                let target = match i(&p, 1) {
                    -1 => self.current,
                    v => {
                        let (loc, id) = object_id(v as u32);
                        (loc == self.location).then_some(id)
                    }
                };
                let location = self.location;
                if let Some(id) = target
                    && let Some(Some(m)) = usize::try_from(i(&p, 0)).ok().and_then(|k| self.multi.get_mut(k))
                {
                    if i(&p, 2) == 0 { m.add(id) } else { m.remove(location, id) }
                }
            }
            // Particles (`0x2FD148` 16, `0x2FE568` 25): a record of 56
            // words by tag (word 54 the instance, else the current one; the
            // life's spread at most the life). 16 makes a Particle object to
            // carry the emitter (not over a DeadNode), 25 puts it on the
            // instance's object if that takes modifiers (else a Particle
            // object; in game mode 2 only near a rider).
            // A challenge group (`0x300B50`; defaults `0x4FB568`: 0 the id,
            // none doing nothing; 1 a value, 1): made in the manager's one
            // place if it's free (`0x30B650`).
            37 => {
                let p = params(&[Value::Int(-1), Value::Int(1)], args);
                if i(&p, 0) != -1 && self.group.is_none() {
                    self.group = Some(Group { id: i(&p, 0), value: i(&p, 1), members: Vec::new() });
                }
            }
            // Members for it (`0x300C78`; defaults `0x4FB578`: 0 the group,
            // 1–20 instances; `0x30B7F0` → `group_add_members` `0x30C1D0`):
            // each joins (its place the count so far), and outside World
            // Circuit (mode byte `0x535611` set) its object goes and a
            // DeadNode takes its place; in World Circuit only if the saved
            // game has it found (`mission_collectible_found` `0x153958` with
            // its place and the group's id: [`Collected::found`]). The game
            // doesn't bound the count at the place's 64.
            38 => {
                let mut p = vec![Value::Int(-1); 21];
                for a in args {
                    if let Some(slot) = p.get_mut(usize::from(a.tag)) {
                        *slot = a.value.clone();
                    }
                }
                let race = self.modes[1] != 0;
                if let Some(g) = self.group.as_mut()
                    && g.id == i(&p, 0)
                {
                    let mut hide = Vec::new();
                    for k in 1..=20 {
                        let v = i(&p, k);
                        if v == -1 {
                            continue;
                        }
                        let (loc, m) = object_id(v as u32);
                        let found = self.collected.found(g.id, g.members.len() as u32);
                        g.members.push((loc, m));
                        if (race || found) && loc == self.location {
                            hide.push(m);
                        }
                    }
                    for m in hide {
                        self.release(m);
                        self.put_object(m, ObjectKind::DeadNode);
                    }
                }
            }
            // A member taken (`native_collect` `0x300E48`; defaults
            // `0x4FB5D0`: −1, −1): only for the scripts' rider when a person
            // rides it (its `+0x6C0` vtable `+0x4C`, xor 1), else 0. With
            // parameter 0 (the group's id) given, `group_collect`
            // (`0x30B6C8`) with parameter 1 (an instance; the current one's
            // id by default) and 1 returned: when the id is the group's and
            // the instance one of its members, that member's place is
            // marked found and the rider credited ([`RiderEffect::Collect`]).
            39 => {
                let Some(rider) = self.toucher.filter(|_| self.toucher_player) else {
                    return Value::Int(0);
                };
                let p = params(&[Value::Int(-1), Value::Int(-1)], args);
                let group = i(&p, 0);
                if group == -1 {
                    return Value::Int(0);
                }
                let instance = match i(&p, 1) {
                    -1 => self.current.map(|id| (self.location, id)),
                    v => Some(object_id(v as u32)),
                };
                if let (Some(g), Some(at)) = (self.group.as_ref(), instance)
                    && g.id == group
                    && let Some(index) = g.members.iter().position(|&x| x == at)
                {
                    self.rider_effects.push((rider, RiderEffect::Collect { group, index: index as u32 }));
                }
                return Value::Int(1);
            }
            // A DynamicParticleModifier (`0x2FEBC0`; defaults `0x4FB338`):
            // the record (word 54 the instance), 55 a model object, 56–58 an
            // offset in its frame. Only on an object that takes modifiers,
            // and a model object it has (`0x3557D8`).
            26 => {
                let mut w = crate::particle::default_words();
                let mut offset = Vec3::ZERO;
                for a in args {
                    let Some(v) = a.value.as_float() else { continue };
                    match usize::from(a.tag) {
                        k @ 56..=58 => offset[k - 56] = v,
                        k => {
                            if let Some(slot) = w.get_mut(k) {
                                *slot = v;
                            }
                        }
                    }
                }
                if w[5] < w[7] {
                    w[7] = w[5];
                }
                let target = if w[54] == -1.0 {
                    self.current
                } else {
                    let (loc, id) = object_id(w[54] as i32 as u32);
                    (loc == self.location).then_some(id)
                };
                let object = w[55] as i32;
                if let Some(id) = target
                    && self.modifiable(id)
                    && let Ok(object) = usize::try_from(object)
                    && self.rest_poses(id).is_some_and(|p| object < p.len())
                {
                    let seed = self.show.range(0.0, 1.0).to_bits();
                    self.dynamic_emitters.push((id, crate::particle::DynamicEmitter::new(crate::particle::ParticleParams::from_words(&w), object, offset, seed)));
                }
            }
            16 | 25 => {
                let mut w = crate::particle::default_words();
                for a in args {
                    if let (Some(slot), Some(v)) = (w.get_mut(usize::from(a.tag)), a.value.as_float()) {
                        *slot = v;
                    }
                }
                if w[5] < w[7] {
                    w[7] = w[5];
                }
                let target = if w[54] == -1.0 {
                    self.current
                } else {
                    let (loc, id) = object_id(w[54] as i32 as u32);
                    (loc == self.location).then_some(id)
                };
                // Native 16 asks the object there (`object_make_check`
                // `0x2FAB60` with 0xD): a Fence, DeadNode or DeadFade
                // refuses, and so does a Particle (its restart, `+0x12C`, a
                // stub): the record is dropped. Any other is wrapped
                // (`particle_new` `0x357370` → `debounce_wrap`): it goes, its
                // particle modifiers moving to the new Particle object,
                // stopped (a rocket's trail stops emitting as it bursts).
                let wrap = index == 16 && target.is_some_and(|id| self.objects.contains_key(&id));
                let refused = match target.and_then(|id| self.objects.get(&id)) {
                    Some(ObjectKind::DeadNode) => true,
                    Some(ObjectKind::Particle) => index == 16,
                    _ => false,
                };
                if let Some(id) = target
                    && let Some(&k) = self.index.get(&id)
                    && !refused
                {
                    let frame = self.poses(id).and_then(|p| p.first().copied()).unwrap_or_else(|| Mat4::from_cols_array_2d(&self.instances[k].matrix));
                    let frame = Mat4::from_cols(frame.x_axis.normalize_or_zero(), frame.y_axis.normalize_or_zero(), frame.z_axis.normalize_or_zero(), frame.w_axis);
                    if wrap {
                        self.debounce_wrap(id);
                    }
                    let seed = self.show.range(0.0, 1.0).to_bits();
                    self.emitters.push((id, crate::particle::Emitter::new(crate::particle::ParticleParams::from_words(&w), frame, seed)));
                    if !self.objects.contains_key(&id) {
                        self.put_object(id, ObjectKind::Particle);
                    }
                }
            }
            // Flag (`0x2FC6F0` → `0x34A8A0`; defaults `0x4FAF40`, read by
            // `0x34A750`): the instance joins the flag group with the same
            // parameters, or starts one (its phases random, `0x34ACF0`), if
            // fewer than 15 are in use; its flag draws it (flag 2 off, 4 on).
            12 => {
                let mut defaults = vec![Value::Int(-1), Value::Int(1), Value::Int(0), Value::Int(0)];
                defaults.extend([1.0, 25.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0].map(Value::Float));
                // 25: the group's fixed blend (0 at `native_flag`'s first call).
                defaults.push(Value::Int(0));
                let p = params(&defaults, args);
                let v = |k: usize| Vec3::new(f(&p, k), f(&p, k + 1), f(&p, k + 2));
                let fp = crate::flag::FlagParams {
                    held_first: i(&p, 1) != 0,
                    held_last: i(&p, 2) != 0,
                    held_top: i(&p, 3) != 0,
                    speed: [f(&p, 4), f(&p, 7), f(&p, 10), f(&p, 13)],
                    amplitude: [f(&p, 5), f(&p, 8), f(&p, 11), f(&p, 14)],
                    frequency: [f(&p, 6), f(&p, 9), f(&p, 12), f(&p, 15)],
                    calm: v(16),
                    windy: v(19),
                    steady: f(&p, 22),
                    scroll: [f(&p, 23), f(&p, 24)],
                    // Read as a word: any value but 0 (or 0.0) sets it.
                    fixed_blend: p.get(25).and_then(Value::as_int).map_or(f(&p, 25) != 0.0, |n| n != 0),
                };
                if let Some(id) = self.target(args)
                    && let Some(&k) = self.index.get(&id)
                    && self.make_object(id, ObjectKind::Flag)
                {
                    let model = self.instances[k].model;
                    match self.flags.iter().position(|g| g.flag.params == fp) {
                        Some(g) => self.flags[g].instances.push(id),
                        None if self.flags.len() < 15 => {
                            // `flag_group_new` (`0x34ACF0`) draws them from
                            // `rand_clock`: the show's numbers.
                            let phases = [(); 4].map(|_| self.show.range(0.0, 1.0));
                            self.flags.push(FlagGroup { flag: crate::flag::Flag { params: fp, phases, scroll: [0.0; 2] }, model, instances: vec![id] });
                        }
                        None => {}
                    }
                }
            }
            // MagnetModifier (`0x3051A0`; defaults `0x4FB758`): 1 a reach
            // (400), 2 its speed (30 km/h). On an object that takes
            // modifiers.
            90 => {
                let p = params(&[Value::Int(-1), Value::Float(400.0), Value::Float(30.0)], args);
                if let Some(id) = self.target(args)
                    && self.modifiable(id)
                    && let Some(&k) = self.index.get(&id)
                {
                    let m = self.instances[k].matrix;
                    let pos = Vec3::new(m[3][0], m[3][1], m[3][2]);
                    self.magnets.insert(id, Magnet { reach: f(&p, 1), speed: f(&p, 2) * 27.777_78, rider: None, time: 0.0, pos, done: false });
                }
            }
            // AnimTeeter (`0x2FB1C0`; defaults `0x4FAE00`): 1 the gain (0.6,
            // × 1e−6), 2 the bounce (0), 3 the most it moves (60 frames a
            // second, × 1/30 / 60 a tick), 4 the spring (0.02), 5 its rest
            // (frame −10), 6 the damping (0.6), 7 the objects turned round
            // (0), 8 and 9 its range (frames; −1: 0 and the animation's
            // length).
            6 => {
                let p = params(
                    &[
                        Value::Int(-1),
                        Value::Float(0.6),
                        Value::Float(0.0),
                        Value::Float(60.0),
                        Value::Float(0.02),
                        Value::Float(-10.0),
                        Value::Float(0.6),
                        Value::Int(0),
                        Value::Float(-1.0),
                        Value::Float(-1.0),
                    ],
                    args,
                );
                if let Some(id) = self.target(args)
                    && let Some(&k) = self.index.get(&id)
                    && self.make_object(id, ObjectKind::AnimTeeter)
                {
                    let length = self.instances[k].anim_length;
                    let start = if f(&p, 8) >= 0.0 { f(&p, 8) / 30.0 } else { 0.0 };
                    let end = if f(&p, 9) >= 0.0 { f(&p, 9) / 30.0 } else { length };
                    let t = Teeter {
                        time: start,
                        step: 0.0,
                        speed: 0.0,
                        force: 0.0,
                        gain: f(&p, 1) * 1e-6,
                        bounce: f(&p, 2),
                        start,
                        end,
                        max_step: f(&p, 3) / 30.0 * TICK,
                        damping: f(&p, 6),
                        spring: f(&p, 4),
                        rest: f(&p, 5) / 30.0,
                        flip: i(&p, 7),
                        prev: UNSTEPPED,
                        now: UNSTEPPED,
                    };
                    self.teeters.insert(id, t);
                }
            }
            // The touch delay (`0x304B60` → `0x355350`): an object that
            // takes modifiers waits parameter 1 seconds (1) before its next
            // touch (its `+0x14C`, the wrappers' `+0x20`).
            87 => {
                let p = params(&[Value::Int(-1), Value::Float(1.0)], args);
                if let Some(id) = self.target(args)
                    && self.modifiable(id)
                {
                    self.cooldowns.insert(id, (f(&p, 1) / TICK) as i32);
                }
            }
            // Unhide (`0x2FFA80`): an instance holding a Hide gets rid of it,
            // its flags back to its entry's (`object_base_destroy`).
            58 => {
                if let Some(id) = self.target(args)
                    && self.objects.get(&id) == Some(&ObjectKind::Hide)
                {
                    self.release(id);
                }
            }
            // The current instance's id (`0x303158`; its `+0x78`, u8
            // location and u24 id), or −1.
            61 => return Value::Int(self.current.map_or(-1, |id| ((id << 8) | u32::from(self.location)) as i32)),
            // RollerModifier (`native_roller` `0x2FCF78`; defaults
            // `0x4FB028`: 0 the instance, 1 the mass (1), 2 a value kept at
            // `+0xC` and not read (0.7, `[gp−0x3390]`), 3 one not kept
            // (0.5)): on an object that takes modifiers, a rigid body
            // (`0x355880` → `0x35D538`, replacing the object's modifier),
            // kicked at once by the touch (`rollermod_kick` `0x35D8B0`, the
            // manager's `+0x294`).
            15 => {
                let p = params(&[Value::Int(-1), Value::Float(1.0), Value::Float(0.7), Value::Float(0.5)], args);
                if let Some(id) = self.target(args)
                    && self.modifiable(id)
                    && let Some(&k) = self.index.get(&id)
                    && let Some(mass) = self.instances[k].mass
                {
                    let m = Mat4::from_cols_array_2d(&self.instances[k].matrix);
                    let mut body = crate::roller::Roller::new(m, mass.com, mass.inverse, mass.last_radius, f(&p, 1));
                    body.kick(&self.touch);
                    self.rollers.insert(id, body);
                }
            }
            // An object's property (`native_set_property` `0x2FF6D0`;
            // defaults `0x4FB4F8`: 0 the instance, 1 the key, 2 the value;
            // its vtable `+0x124`). An AnimObject's (`0x341AB0`): 101 the
            // time, if within its start and end; 102 the rate; 103 the end
            // and 104 the start, within the animation, the time kept between;
            // 105 the mode to 0 (frames of 1/30 s; 100, a tick count at
            // `+0xC`); any other key to the wrapper's (below). The
            // SplineModifier's (400–402), TexFlip's, BoostModifier's and
            // particle modifiers' keys and the Debounce's aren't ported.
            28 => {
                let p = params(&[Value::Int(-1), Value::Int(-1), Value::Float(0.0)], args);
                if let Some(id) = self.target(args)
                    && let Some(&k) = self.index.get(&id)
                {
                    let length = self.instances[k].anim_length;
                    let (key, value) = (i(&p, 1), f(&p, 2));
                    let v = value / 30.0;
                    let animated = match self.anims.get_mut(&id) {
                        Some(a) => {
                            match key {
                                101 if v >= a.start && v <= a.end => a.time = v,
                                102 => a.rate = v * TICK,
                                103 => {
                                    a.end = v.min(length).max(0.0);
                                    a.time = a.time.min(a.end);
                                }
                                104 => {
                                    a.start = v.min(length).max(0.0);
                                    a.time = a.time.max(a.start);
                                }
                                100 => a.delay = (value * 60.0) as i32,
                                105 => a.mode = 0,
                                _ => {}
                            }
                            (100..=105).contains(&key)
                        }
                        None => false,
                    };
                    // Every other key on a wrapper goes to its modifiers
                    // (`wrapper_set_property` `0x3565D0` →
                    // `modblock_set_property` `0x352A08`); of them the UV
                    // scroll's (`uvscroll_set_property` `0x35F5F8`): 200 and
                    // 201 the speed's v and u within ±1, 202 and 203 the run
                    // and the rest within 0–60, 204 and 205 the offset's u and
                    // v within ±4, a value outside ignored. A Boost's (`0x3414F8`):
                    // key 1 starts its time again.
                    if !animated
                        && self.modifiable(id)
                        && let Some(u) = self.uv_scrolls.get_mut(&id)
                    {
                        match key {
                            200 | 201 if (-1.0..=1.0).contains(&value) => u.speed[usize::from(key == 200)] = value,
                            202 | 203 if (0.0..=60.0).contains(&value) => *(if key == 202 { &mut u.on } else { &mut u.off }) = value,
                            204 | 205 if (-4.0..=4.0).contains(&value) => u.offset[usize::from(key == 205)] = value,
                            _ => {}
                        }
                    }
                    if key == 1
                        && !self.objects.contains_key(&id)
                        && let Some((_, b)) = self.boosts.iter_mut().find(|(i, b)| *i == id && !b.done)
                    {
                        b.age = 0;
                    }
                }
            }
            // A slide group (`native_slide_group` `0x3056C8`; defaults
            // `0x4FB790`): 0 the group, 1–8 instances, 9–16 their modes,
            // 17–24 the paths' lengths (10 s), 25–32 the fades in (0), 33–40
            // the fades out (3 s), 41–48 the speeds (1).
            93 => {
                let mut defaults = vec![Value::Int(0)];
                defaults.extend(std::iter::repeat_n(Value::Int(-1), 8));
                defaults.extend(std::iter::repeat_n(Value::Int(0), 8));
                for v in [10.0, 0.0, 3.0, 1.0] {
                    defaults.extend(std::iter::repeat_n(Value::Float(v), 8));
                }
                let p = params(&defaults, args);
                for k in 0..8 {
                    let v = i(&p, 1 + k);
                    if v == -1 {
                        continue;
                    }
                    let (loc, id) = object_id(v as u32);
                    let Some(&n) = self.index.get(&id).filter(|_| loc == self.location) else { continue };
                    let (lo, hi) = self.instances[n].bounds;
                    let size = slide_size(lo, hi);
                    self.slides.add(i(&p, 0), id, [f(&p, 17 + k), f(&p, 25 + k), f(&p, 33 + k)], f(&p, 41 + k), size, i(&p, 9 + k));
                }
            }
            // Starts a slide group (`0x3059B0` → `slide_start` `0x2D94D0`):
            // parameter 0 the group, if the location has paths.
            94 => {
                let p = params(&[Value::Int(0)], args);
                if self.slides.has_data() {
                    let places: HashMap<u32, Vec3> = self.instances.iter().map(|x| (x.id, Vec3::new(x.matrix[3][0], x.matrix[3][1], x.matrix[3][2]))).collect();
                    self.slides.start(i(&p, 0), |id| places.get(&id).copied().unwrap_or(Vec3::ZERO));
                }
            }
            // An instance follows its slide piece (`0x305AB8` → `0x355540` →
            // `0x357218`, vtable `0x48ECA8`): on an object that takes
            // modifiers, if the location has paths; it keeps the instance's
            // matrix until a piece moves it.
            95 => {
                if let Some(id) = self.target(args)
                    && self.modifiable(id)
                    && self.slides.has_data()
                    && let Some(m) = self.instance_matrix(id)
                {
                    self.slide_followers.insert(id, m);
                }
            }
            // A slide piece's dust (`native_slide_particles` `0x305C68`;
            // defaults `0x4FB858`, as native 16's): word 54 the instance.
            96 => {
                let mut w = crate::particle::default_words();
                for a in args {
                    if let (Some(slot), Some(v)) = (w.get_mut(usize::from(a.tag)), a.value.as_float()) {
                        *slot = v;
                    }
                }
                if w[54] != -1.0 {
                    let (loc, id) = object_id(w[54] as i32 as u32);
                    if loc == self.location {
                        self.slides.set_particles(id, crate::particle::ParticleParams::from_words(&w));
                    }
                }
            }
            // A gate test with a sound (`native_gate_sound` `0x306B90`;
            // defaults `0x4FBA60`: the previous gate, the gate, the next,
            // −1 none): `wscript_gate_test`'s answer as an integer, and when
            // it is 1 MOUNTAIN 92 once at the gate (`sound_world_once`).
            107 => {
                let p = params(&[Value::Int(-1), Value::Int(-1), Value::Int(-1)], args);
                let r = self.gate_test(i(&p, 0), i(&p, 1), i(&p, 2));
                if r == 1
                    && let Some(instance) = self.local_instance(i(&p, 1))
                {
                    if self.sounds.len() >= 64 {
                        self.sounds.remove(0);
                    }
                    self.sounds.push(ScriptSound::Once { instance, sound: 92 });
                }
                return Value::Int(r);
            }
            _ => *self.unported.entry(index).or_default() += 1,
        }
        Value::Nil
    }
}

/// An instance's object animation as a Bevy-free matrix helper: the track's
/// matrix at `time` (`docs/code/scripts.md`), for the drawing.
pub fn object_matrix(track: &ssx3_formats::world::model::Track, time: f32) -> Mat4 {
    let m = ssx3_formats::world::model::track_matrix(track.sample(time));
    Mat4::from_cols_array_2d(&m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::model::{Segment as TrackSegment, Track};

    fn track(channels: Vec<(u8, [f32; 4])>) -> Track {
        Track { rest: [0.0; 6], channels: channels.into_iter().map(|(bit, c)| (bit, vec![TrackSegment { c, start: 0.0, end: 10.0 }])).collect() }
    }

    /// The teeter's rate is its last step, but 0 at an end it steps past.
    #[test]
    fn a_teeters_rate_stops_at_its_ends() {
        let mut t = Teeter { time: 0.5, step: 0.01, speed: 0.6, force: 0.0, gain: 0.0, bounce: 0.0, start: 0.0, end: 1.0, max_step: 1.0, damping: 0.0, spring: 0.0, rest: 0.0, flip: 0, prev: UNSTEPPED, now: UNSTEPPED };
        assert_eq!(t.rate(), 0.01);
        t.time = 1.0;
        assert_eq!(t.rate(), 0.0);
        t.step = -0.01;
        assert_eq!(t.rate(), -0.01);
        t.time = 0.0;
        assert_eq!(t.rate(), 0.0);
        let a = AnimObject { done: true, ..AnimObject::new(1, 0.0, 1.0, 0.0, TICK) };
        assert_eq!(a.rate_now(), 0.0);
    }

    /// `0x34E260`: a root moving 30 cm/s along x and turning 90°/s about z
    /// (its turn negated into the game's sense), a child without a track
    /// still, one with a track 100 cm out carried by the root's motion.
    #[test]
    fn the_animation_moves_its_objects() {
        let model = AnimModel {
            parents: vec![None, Some(0), Some(0)],
            locals: vec![Mat4::IDENTITY; 3],
            tracks: vec![Some(track(vec![(0, [0.0, 30.0, 0.0, 0.0]), (5, [0.0, 90.0, 0.0, 0.0])])), None, Some(track(vec![(1, [5.0, 0.0, 0.0, 0.0])]))],
        };
        let posed = [Mat4::IDENTITY, Mat4::IDENTITY, Mat4::from_translation(Vec3::new(100.0, 0.0, 0.0))];
        let m = anim_motions(&model, 0.0, TICK, &posed, 1.0);
        let w = -90.0 * 0.017_453_294;
        assert!((m[0].linear - Vec3::new(30.0, 0.0, 0.0)).length() < 1e-3, "{:?}", m[0]);
        assert!((m[0].angular - Vec3::new(0.0, 0.0, w)).length() < 1e-5, "{:?}", m[0]);
        assert_eq!((m[1].linear, m[1].angular), (Vec3::ZERO, Vec3::ZERO));
        // v + r × ω: (30, 0, 0) + (100, 0, 0) × (0, 0, w) = (30, −100 w, 0).
        assert!((m[2].linear - Vec3::new(30.0, -100.0 * w, 0.0)).length() < 1e-2, "{:?}", m[2]);
        let motion = ObjectMotion { objects: m, ..ObjectMotion::default() };
        assert!((motion.at(0, 0, Vec3::new(0.0, 50.0, 0.0)) - Vec3::new(30.0 + 50.0 * w, 0.0, 0.0)).length() < 1e-2);
        assert_eq!(motion.at(-1, 0, Vec3::new(0.0, 50.0, 0.0)), Vec3::ZERO);
    }

    /// A runtime of location 8 with `n` instances 100 cm apart along x, each
    /// a 100 cm box about its place, and no scripts.
    fn runtime(n: u32) -> Runtime {
        let instances: Vec<InstanceInfo> = (0..n)
            .map(|id| {
                let at = Vec3::new(id as f32 * 100.0, 0.0, 0.0);
                InstanceInfo { id, matrix: Mat4::from_translation(at).to_cols_array_2d(), bounds: (at - Vec3::splat(50.0), at + Vec3::splat(50.0)), anim_length: 0.0, anim_start: 0.0, scale: 1.0, objects: vec![Mat4::IDENTITY], model: (8, 0), mass: None }
            })
            .collect();
        Runtime::new(8, Scripts::default(), instances, HashMap::new())
    }

    #[test]
    fn held_sounds_follow_the_requested_animated_object() {
        let mut rt = runtime(1);
        rt.put_object(0, ObjectKind::AnimObject);
        rt.anims.insert(0, AnimObject::new(0, 0.0, 10.0, 0.0, 1.0));
        rt.anim_models.insert((8, 0), std::sync::Arc::new(AnimModel {
            parents: vec![None, Some(0)],
            locals: vec![Mat4::from_translation(Vec3::new(100.0, 0.0, 0.0)), Mat4::IDENTITY],
            tracks: vec![None, Some(track(vec![(0, [20.0, 30.0, 0.0, 0.0])]))],
        }));
        rt.slide_followers.insert(0, Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)));
        assert_eq!(rt.held_sound_place(0, -1), Some(Vec3::new(10.0, 0.0, 0.0)));
        assert_eq!(rt.held_sound_place(0, 1), Some(Vec3::new(130.0, 0.0, 0.0)));
        rt.anims.get_mut(&0).unwrap().time = 1.0;
        assert_eq!(rt.held_sound_place(0, 1), Some(Vec3::new(160.0, 0.0, 0.0)));
        // A wrapper without posed sub-objects falls back to the original
        // instance place, even though its -1 base still follows a modifier.
        rt.put_object(0, ObjectKind::Object);
        assert_eq!(rt.held_sound_place(0, 1), Some(Vec3::ZERO));
        assert_eq!(rt.held_sound_place(0, -1), Some(Vec3::new(10.0, 0.0, 0.0)));
        rt.objects.remove(&0);
        assert_eq!(rt.held_sound_place(0, 1), None);
        assert_eq!(rt.held_sound_place(0, -1), None);
    }

    #[test]
    fn held_sounds_on_a_model_without_tracks_take_its_rest_pose() {
        let mut rt = runtime(1);
        rt.put_object(0, ObjectKind::AnimObject);
        rt.anims.insert(0, AnimObject::new(0, 0.0, 10.0, 0.0, 1.0));
        let rest = rt.rest_poses(0).unwrap()[0].w_axis.truncate();
        assert_eq!(rt.held_sound_place(0, 0), Some(rest));
        assert_eq!(rt.held_sound_place(0, -1), Some(Vec3::ZERO));
    }

    fn on(id: u32) -> Vec<Arg> {
        vec![Arg { tag: 0, value: Value::Int((id << 8 | 8) as i32) }]
    }

    /// Group 1 ticks newest first (`0x3546D0`, `objects_join_group`): made
    /// on 5, 2, 9 the objects tick 9, 2, 5; an object restarted keeps its
    /// place, one replaced goes to the head. A touch posts event 0 to the
    /// manager's queue (`wscript_post_touch`, `0x309508`), which its tick
    /// empties.
    #[test]
    fn objects_tick_newest_first_and_touches_post_event_0() {
        let mut rt = runtime(10);
        for id in [5, 2, 9] {
            rt.native(0, &on(id));
        }
        let order = |rt: &Runtime| {
            let mut t = rt.ticking();
            t.sort_unstable_by_key(|t| std::cmp::Reverse(t.0));
            t.into_iter().map(|(_, id)| id).collect::<Vec<_>>()
        };
        assert_eq!(order(&rt), vec![9, 2, 5]);
        rt.native(0, &on(2));
        assert_eq!(order(&rt), vec![9, 2, 5]);
        rt.native(29, &on(5));
        rt.native(0, &on(5));
        assert_eq!(order(&rt), vec![5, 9, 2]);
        rt.touch(2);
        assert_eq!(rt.take_events(), vec![ScriptEvent { kind: 0, flags: 0x70000, payload: 2 << 8 | 8, extra: 0 }]);
        assert!(rt.take_events().is_empty());
    }

    /// A moved instance's bounds are its place ± its box's farthest corner
    /// from it (`0x350038`), each copy's likewise; one not moved by a
    /// modifier isn't gated so, a UV scroll alone included (its slot,
    /// `0x355018`, leaves the flags).
    #[test]
    fn moved_instances_have_moving_bounds() {
        use ssx3_formats::world::spline::Segment;
        let mut rt = runtime(4);
        Arc::make_mut(&mut rt.splines).insert(1, Spline { bounds_min: [0.0; 3], bounds_max: [1000.0, 0.0, 0.0], segments: vec![Segment { coeffs: [[0.0; 3], [1000.0, 0.0, 0.0], [0.0; 3], [0.0; 3]], length: 1000.0, arc: [0.0, 0.0, 0.001, 0.0], start: 0.0, bounds: ([0.0; 3], [1000.0, 0.0, 0.0]) }], words: [0; 5] });
        rt.native(0, &on(1));
        assert_eq!(rt.moving_bounds(1), None);
        rt.spline_movers.insert(1, SplineMover { spline: 1, end_mode: 1, facing: 3, angle: 0.0, speed: 500.0, accel: 0.0, accel_time: 0.0, s: 300.0, length: 1000.0, moving: true, stopped: false });
        let half = (3.0f32 * 50.0 * 50.0).sqrt();
        let b = rt.moving_bounds(1).unwrap();
        assert_eq!(b.len(), 1);
        assert!((b[0].0 - Vec3::new(300.0 - half, -half, -half)).length() < 1e-2 && (b[0].1 - Vec3::new(300.0 + half, half, half)).length() < 1e-2, "{b:?}");
        rt.native(0, &on(2));
        rt.native(21, &on(2));
        assert_eq!(rt.moving_bounds(2), None);
    }

    /// `0x35ACC8`: each copy along a straight spline moves at the
    /// modifier's speed about its own point; a hit on a copy takes that
    /// copy's motion, and an AnimObject's object turns about where it
    /// stands under the copy, not where the animation poses it.
    #[test]
    fn a_multispline_moves_each_copy() {
        use ssx3_formats::world::spline::Segment;
        let spline = Spline { bounds_min: [0.0; 3], bounds_max: [1000.0, 0.0, 0.0], segments: vec![Segment { coeffs: [[0.0; 3], [1000.0, 0.0, 0.0], [0.0; 3], [0.0; 3]], length: 1000.0, arc: [0.0, 0.0, 0.001, 0.0], start: 0.0, bounds: ([0.0; 3], [1000.0, 0.0, 0.0]) }], words: [0; 5] };
        let m = MultiSpline { spline: 1, count: 3, facing: 3, angle: 0.0, speed: 500.0, s: 100.0, length: 900.0, line: None };
        let second = m.motion(&spline, 1).unwrap();
        assert!((second.linear - Vec3::new(500.0, 0.0, 0.0)).length() < 1e-3, "{second:?}");
        assert!((second.origin - Vec3::new(400.0, 0.0, 0.0)).length() < 1e-2, "{second:?}");
        assert!(m.motion(&spline, 3).is_none());
        let sway = Motion { linear: Vec3::ZERO, angular: Vec3::new(0.0, 0.0, 1.0), origin: Vec3::new(100.0, 0.0, 0.0) };
        let motion = ObjectMotion { modifier: vec![m.motion(&spline, 0).unwrap()], objects: vec![sway], copies: vec![CopyMotion { modifier: second, places: vec![Vec3::new(400.0, 0.0, 0.0)] }] };
        // On the instance: 500 along x, and the sway about (100, 0, 0).
        let p = Vec3::new(100.0, 10.0, 0.0);
        assert!((motion.at(0, 0, p) - Vec3::new(510.0, 0.0, 0.0)).length() < 1e-2);
        // On copy 1, about its own place.
        assert!((motion.at(0, 1, Vec3::new(400.0, 10.0, 0.0)) - Vec3::new(510.0, 0.0, 0.0)).length() < 1e-2);
        assert_eq!(motion.at(0, 2, p), Vec3::ZERO);
    }

    /// The SplineModifier's motion on a straight spline: its speed along
    /// it, no turn; none stopped.
    #[test]
    fn a_spline_carries_its_object_along() {
        use ssx3_formats::world::spline::Segment;
        let spline = Spline { bounds_min: [0.0; 3], bounds_max: [1000.0, 0.0, 0.0], segments: vec![Segment { coeffs: [[0.0; 3], [1000.0, 0.0, 0.0], [0.0; 3], [0.0; 3]], length: 1000.0, arc: [0.0, 0.0, 0.001, 0.0], start: 0.0, bounds: ([0.0; 3], [1000.0, 0.0, 0.0]) }], words: [0; 5] };
        let mut m = SplineMover { spline: 1, end_mode: 1, facing: 3, angle: 0.0, speed: 500.0, accel: 0.0, accel_time: 0.0, s: 250.0, length: 1000.0, moving: true, stopped: false };
        let motion = m.motion(&spline).unwrap();
        assert!((motion.linear - Vec3::new(500.0, 0.0, 0.0)).length() < 1e-3, "{motion:?}");
        assert_eq!(motion.angular, Vec3::ZERO);
        assert!((motion.origin - Vec3::new(250.0, 0.0, 0.0)).length() < 1e-3);
        m.stopped = true;
        assert!(m.motion(&spline).is_none());
    }

    #[test]
    fn the_rider_natives_map_as_the_game() {
        use crate::vm::Host;
        let mut rt = runtime(1);
        rt.missions = Some(mission::Missions::new(mission::Progress::default(), true));
        rt.mission_rider.predicates[8] = 1234;
        rt.mission_rider.predicates[9] = 1;
        // Native 79's 9 is kind 8 (native 50's table), not a nose press.
        let nine = [Arg { tag: 0, value: Value::Int(9) }];
        assert!(matches!(rt.native(79, &nine), Value::Int(1234)));
        assert!(matches!(rt.native(50, &nine), Value::Int(1234)));
        assert!(matches!(rt.native(79, &[]), Value::Int(0)));
        // Native 63: the rail's id while grinding, −1 otherwise, whatever
        // is passed.
        rt.mission_rider.rail = 5 << 8 | 8;
        assert!(matches!(rt.native(63, &nine), Value::Int(-1)));
        rt.mission_rider.predicates[4] = 1;
        assert!(matches!(rt.native(63, &[]), Value::Int(0x508)));
        // Native 62 without a process: the kind −1.
        assert!(matches!(rt.native(62, &[]), Value::Kind(u32::MAX)));
        // Native 75's second default is 0, 76's −1.
        rt.native(75, &[]);
        rt.native(76, &[]);
        let r = &rt.missions.as_ref().unwrap().requests;
        assert_eq!((r.count, r.timer), (Some((0, 0)), Some((0, -1))));
    }

    #[test]
    fn native_69_drops_the_halos_and_leaves_the_scroll() {
        use crate::vm::Host;
        let mut rt = runtime(1);
        rt.native(0, &on(0));
        rt.native(97, &on(0));
        rt.native(20, &on(0));
        assert_eq!(rt.halos.len(), 1);
        let scroll = rt.uv_offset(0);
        let mut args = on(0);
        args.push(Arg { tag: 1, value: Value::Int(1) });
        rt.native(69, &args);
        assert!(rt.halos.is_empty());
        assert_eq!(rt.uv_offset(0), scroll);
    }

    #[test]
    fn a_meshanim_fades_by_the_time_left() {
        let mut m = MeshAnim { time: 2.0, end: 0, gravity: 0.1, scale: 1.0, fade: 0.5, pieces: Vec::new() };
        assert_eq!(m.alpha(), 1.0);
        m.time = 0.5;
        assert_eq!(m.alpha(), 0.5);
        m.time = 0.25;
        assert_eq!(m.alpha(), 0.25);
        m.fade = -1.0;
        assert_eq!(m.alpha(), 1.0);
    }

    /// `meshanim_new`: a touch's direction × its speed × parameter 3 joins
    /// the added velocity; parameter 13 names another instance whose
    /// object the pieces start under.
    #[test]
    fn a_meshanim_takes_the_touch_and_another_instances_place() {
        use crate::vm::Host;
        let still = |mut a: Vec<Arg>| {
            a.extend([5, 6, 7, 11].map(|tag| Arg { tag, value: Value::Float(0.0) }));
            a
        };
        let mut rt = runtime(2);
        (rt.toucher, rt.touch) = (Some(0), Touch { dir: Vec3::X, speed: -600.0, ..Touch::default() });
        let mut args = still(on(0));
        args.push(Arg { tag: 3, value: Value::Float(0.5) });
        rt.native(13, &args);
        assert_eq!(rt.mesh_anims[&0].pieces[0].vel, Vec3::new(300.0 * TICK, 0.0, 0.0));
        assert_eq!(rt.mesh_anims[&0].pieces[0].pos, Vec3::ZERO);

        // Without a touch, nothing joins; with instance 1's Object named,
        // the pieces start at instance 1.
        let mut rt = runtime(2);
        rt.native(0, &on(1));
        let mut args = still(on(0));
        args.push(Arg { tag: 13, value: Value::Int(1 << 8 | 8) });
        rt.native(13, &args);
        assert_eq!(rt.mesh_anims[&0].pieces[0].vel, Vec3::ZERO);
        assert_eq!(rt.mesh_anims[&0].pieces[0].pos, Vec3::new(100.0, 0.0, 0.0));

        // Without 13, the object it replaces: here one held moved.
        let mut rt = runtime(1);
        rt.put_object(0, ObjectKind::Object);
        rt.holds.insert(0, Mat4::from_translation(Vec3::new(0.0, 50.0, 0.0)));
        rt.native(13, &still(on(0)));
        assert_eq!(rt.mesh_anims[&0].pieces[0].pos, Vec3::new(0.0, 50.0, 0.0));
    }

    /// `object_new`: an Object with parameter 1 makes its instance collide
    /// by its own box until the object goes.
    #[test]
    fn an_object_with_parameter_1_collides() {
        use crate::vm::Host;
        let mut rt = runtime(2);
        rt.native(0, &on(0));
        let mut args = on(1);
        args.push(Arg { tag: 1, value: Value::Int(1) });
        rt.native(0, &args);
        assert_eq!(rt.collide_on.iter().copied().collect::<Vec<_>>(), vec![1]);
        rt.native(29, &on(1));
        assert!(rt.collide_on.is_empty());
    }

    /// `script_event_touch`: a person's rider held out touches nothing
    /// (no post); an AI rider's touches go on.
    #[test]
    fn a_held_out_person_touches_nothing() {
        let mut rt = runtime(1);
        rt.set_touch_held(&[true]);
        rt.touch_by(0, 0, true);
        assert!(rt.take_events().is_empty());
        rt.touch_by(0, 0, false);
        assert_eq!(rt.take_events().len(), 1);
        rt.set_touch_held(&[false]);
        rt.touch_by(0, 0, true);
        assert_eq!(rt.take_events().len(), 1);
    }

    /// `debounce_wrap`: a Debounce over an object destroys it (its UV
    /// scroll with it); over one that moved the instance it holds the
    /// instance where it was.
    #[test]
    fn a_debounce_replaces_the_object_it_wraps() {
        use crate::vm::Host;
        let mut rt = runtime(2);
        rt.native(0, &on(0));
        rt.native(21, &on(0));
        assert!(rt.uv_offset(0).is_some());
        rt.native(1, &on(0));
        assert!(rt.uv_offset(0).is_none() && rt.objects.get(&0) == Some(&ObjectKind::Debounce) && rt.debounces.contains_key(&0));
        assert!(rt.holds.is_empty());
        rt.native(0, &on(1));
        let at = Mat4::from_translation(Vec3::new(130.0, 5.0, 0.0));
        rt.slide_followers.insert(1, at);
        rt.native(1, &on(1));
        assert!(rt.slide_followers.is_empty());
        assert_eq!(rt.holds.get(&1), Some(&at));
        assert_eq!(rt.poses(1).unwrap()[0], at);
    }

    /// Activation collects instances with objects (`0x30A038`); one out of
    /// reach loses its object by the class's wrapped end (`0x30A188`): an
    /// Object goes, a Hide and a DeadNode stay, a Debounce with parameter
    /// 2 = 0 leaves a DeadNode.
    #[test]
    fn leaving_activation_ends_the_objects() {
        let mut rt = runtime(4);
        rt.native(0, &on(0));
        rt.native(29, &on(1));
        rt.put_object(2, ObjectKind::DeadNode);
        rt.put_object(3, ObjectKind::Debounce);
        rt.debounces.insert(3, Debounce { ticks: 5, end: 0, hide: false, show: false });
        let (new, left) = rt.activation_changes(&[Vec3::ZERO]).unwrap();
        assert_eq!((new, left), (vec![0, 1, 2, 3], vec![]));
        let (new, left) = rt.activation_changes(&[Vec3::new(1.0e6, 0.0, 0.0)]).unwrap();
        assert_eq!((new, left.clone()), (vec![], vec![0, 1, 2, 3]));
        for id in left {
            rt.instance_left(id);
        }
        assert_eq!(rt.objects.get(&0), None);
        assert_eq!(rt.objects.get(&1), Some(&ObjectKind::Hide));
        assert_eq!(rt.objects.get(&2), Some(&ObjectKind::DeadNode));
        assert_eq!(rt.objects.get(&3), Some(&ObjectKind::DeadNode));
        assert!(!rt.debounces.contains_key(&3));
    }

    /// An object destroyed takes its Boost, its follower's modifier and its
    /// place in a flag group with it; a group left empty is freed
    /// (`flag_group_remove` `0x34AC30`).
    #[test]
    fn a_released_object_leaves_its_flag_group() {
        let mut rt = runtime(3);
        rt.native(12, &on(0));
        rt.native(12, &on(1));
        assert_eq!(rt.flags.len(), 1);
        assert_eq!(rt.flags[0].instances, vec![0, 1]);
        rt.release(0);
        assert_eq!(rt.flags[0].instances, vec![1]);
        rt.release(1);
        assert!(rt.flags.is_empty());
        rt.boosts.push((2, Boost { mode: 0, time: 0, age: 0, factor: 1.0, speed: 1.0, direction: None, done: false, serial: 0 }));
        rt.followers.insert(2, (0, 0, Vec3::ZERO));
        rt.release(2);
        assert!(rt.boosts.is_empty() && rt.followers.is_empty());
    }

    /// A teeter's step is kept for native 55 as the animated base keeps
    /// it: from its time to the time it reached before an end held it.
    #[test]
    fn a_teeters_step_is_passed_through() {
        let mut t = Teeter { time: 0.5, step: 0.0, speed: 6.0, force: 0.0, gain: 0.0, bounce: 0.0, start: 0.0, end: 0.55, max_step: 1.0, damping: 0.0, spring: 0.0, rest: 0.0, flip: 0, prev: UNSTEPPED, now: UNSTEPPED };
        t.tick();
        assert_eq!(t.time, 0.55);
        assert!(t.passed(0.5) && t.passed(0.58) && !t.passed(0.6));
    }

    /// Native 28 on a wrapper passes its key to the UV scroll
    /// (`uvscroll_set_property` `0x35F5F8`): 201 the speed's u, 202 the
    /// run, 204 the offset's u, each within its range.
    #[test]
    fn native_28_sets_the_uv_scroll() {
        use crate::vm::Host;
        let mut rt = runtime(1);
        rt.native(0, &on(0));
        rt.native(21, &on(0));
        let set = |rt: &mut Runtime, key: i32, value: f32| {
            rt.native(28, &[Arg { tag: 0, value: Value::Int(8) }, Arg { tag: 1, value: Value::Int(key) }, Arg { tag: 2, value: Value::Float(value) }]);
        };
        set(&mut rt, 201, 0.5);
        set(&mut rt, 202, 3.0);
        set(&mut rt, 204, 2.0);
        set(&mut rt, 205, 9.0);
        let u = &rt.uv_scrolls[&0];
        assert_eq!((u.speed[0], u.on, u.offset), (0.5, 3.0, [2.0, 0.0]));
    }

    /// Native 54: an animated object's time in frames, 0 for another
    /// class, −1 without an object.
    #[test]
    fn native_54_gives_the_animations_frame() {
        use crate::vm::Host;
        let mut rt = runtime(3);
        rt.put_object(0, ObjectKind::AnimObject);
        rt.anims.insert(0, AnimObject::new(0, 0.0, 10.0, 0.5, 1.0));
        rt.native(29, &on(1));
        assert_eq!(rt.native(54, &on(0)).as_float(), Some(15.0));
        assert_eq!(rt.native(54, &on(1)).as_float(), Some(0.0));
        assert_eq!(rt.native(54, &on(2)).as_float(), Some(-1.0));
    }

    /// `wscript_gate_test` through native 107: 1 touching (with the sound),
    /// −1 strayed past the next gate's reach, else 0.
    #[test]
    fn the_gate_test_by_its_distances() {
        use crate::vm::Host;
        let mut rt = runtime(3);
        let w = |id: u32| Value::Int((id << 8 | 8) as i32);
        let args = [Arg { tag: 0, value: w(0) }, Arg { tag: 1, value: w(1) }, Arg { tag: 2, value: w(2) }];
        rt.riders = vec![Vec3::new(150.0, 0.0, 0.0)];
        assert!(matches!(rt.native(107, &args), Value::Int(0)));
        // Back past the previous gate by more than 1.1 of the gap, and 1.1
        // of the next gap from the gate: strayed.
        rt.riders = vec![Vec3::new(-120.0, 0.0, 0.0)];
        assert!(matches!(rt.native(107, &args), Value::Int(-1)));
        rt.mission_rider.touched = vec![1 << 8 | 8];
        assert!(matches!(rt.native(107, &args), Value::Int(1)));
        assert!(rt.sounds.contains(&ScriptSound::Once { instance: 1, sound: 92 }));
    }
}
