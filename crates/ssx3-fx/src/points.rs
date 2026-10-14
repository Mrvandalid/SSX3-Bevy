//! The light points (`docs/code/effects-2.md`, *The light points*): the
//! world's particle instances (`ssx3_formats::world::particle`), the octree's
//! type-7 objects, each a cloud of points drawn as `fog0` sprites facing the
//! screen.
//!
//! The world's draw files the type-7 objects of the cells in view as it
//! files the patches ([`crate::patch_lists::draw_list`]: their box `+0x68`,
//! `+0x74` and sphere `+0x50` through VU0 pair 439, `world_object7_cull`
//! `0x22A260`, the occluders included) and hands the unclipped list, then the
//! clipped, to the manager (`world_draw_object7_list` `0x22C6F8`, flags 0 and
//! 2). `glowman_add` (`0x2DBEB8`) lays out each object's points:
//!
//! - the object's distance d (its box's centre through the view, w truncated
//!   to an int) must be under 25,000 cm; its fade is 1 under 18,000, else
//!   (25,000 − d) × 1/7,000;
//! - each point, through the instance's matrix and the view, with w (an int)
//!   at least 1: its fade 0 up to 500 cm, (w − 500) × 0.00050008314 up to
//!   2,499.6675, else 1, times the object's; none when 0;
//! - its sprite: the point's screen place ± its size (cm) / w through the
//!   projection's x and y scales (`gfx+0x6AF0`, `+0x6B04`); from the clipped
//!   list, dropped when both corners lie past one of the viewport's edges or
//!   depth planes (`+0x6B70`–`+0x6B88`; w < 0 flips the codes);
//! - its alpha the fade × 128, its colour the point's × 128 (truncated as
//!   `fx_points_draw` `0x2DC4D8` sends them).
//!
//! `glowman_draw` (`0x2DBCC0`) sorts the frame's sprites by their w, the
//! farthest first (`qsort` with `0x2DBE90`: descending ints, its equals in
//! `qsort`'s own order, `ssx3_formats::qsort`), and draws them all
//! under one state: `fog0` (texture 4), clamped both ways, layer 7, the
//! sorted bucket with the depth key 0x3FF, ALPHA_1 mode 5 ((Cs − Cd) × As +
//! Cd), ATST GREATER with AREF 0, Z writes off, ZTST GREATER.

use glam::{Vec3, Vec4};
use ssx3_formats::world::particle::Point;

use crate::occluder::Occluders;
use crate::octree::Octree;
use crate::patch_lists::{Bounds, draw_list};
use crate::view::View;

/// The object's distance past which it isn't drawn, and under which its
/// fade is 1 (`gp−0x3C60`, `gp−0x3C5C`), and the fade's slope between
/// (`gp−0x3C58`).
const OBJECT_FAR: f32 = 25_000.0;
const OBJECT_FULL: f32 = 18_000.0;
const OBJECT_SLOPE: f32 = 0.000_142_857_14;
/// A point's fade: none up to 500 cm, full past `gp−0x3C54`, the slope
/// between `gp−0x3C50`.
const POINT_NEAR: f32 = 500.0;
const POINT_FULL: f32 = 2_499.667_5;
const POINT_SLOPE: f32 = 0.000_500_083_14;

/// A type-7 object: its matrix (rows: x, y, z, place), box and sphere, and
/// its model's groups of points.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub matrix: [[f32; 4]; 4],
    pub bounds: Bounds,
    pub groups: Vec<Vec<Point>>,
}

impl Object {
    /// A point of the model through the instance's matrix.
    fn place(&self, p: [f32; 3]) -> Vec3 {
        let m = &self.matrix;
        let row = |k: usize| Vec3::new(m[k][0], m[k][1], m[k][2]);
        row(0) * p[0] + row(1) * p[1] + row(2) * p[2] + row(3)
    }
}

/// A sprite to draw: its centre (game space, cm), half its side (cm), its
/// colour as the GS's bytes (R, G, B, A) and its w (the sort's key).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub centre: Vec3,
    pub half: f32,
    pub rgba: [u8; 4],
    pub w: i32,
}

/// The clip codes of a screen corner (x, y as fractions of the viewport's
/// half-extents) at depth z (the clip's z over w).
fn codes(x: f32, y: f32, z: f32) -> u32 {
    let mut c = 0;
    if x < -1.0 {
        c |= 2;
    }
    if x > 1.0 {
        c |= 1;
    }
    if y > 1.0 {
        c |= 8;
    }
    if y < -1.0 {
        c |= 4;
    }
    if z > 1.0 {
        c |= 0x20;
    }
    if z < -1.0 {
        c |= 0x10;
    }
    c
}

/// `glowman_add` for one object of the list (`clipped` the clipped list's
/// flag): its sprites appended to `out`.
pub fn add(out: &mut Vec<Sprite>, object: &Object, view: &View, clipped: bool) {
    let b = &object.bounds;
    let centre = (b.lo + b.hi) * 0.5;
    let d = view.clip(centre).w as i32 as f32;
    if d >= OBJECT_FAR {
        return;
    }
    let fade = if d < OBJECT_FULL { 1.0 } else { (OBJECT_FAR - d) * OBJECT_SLOPE };
    for group in &object.groups {
        for p in group {
            let at = object.place(p.pos);
            let c = view.clip(at);
            let w = c.w as i32;
            if w < 1 {
                continue;
            }
            let wf = w as f32;
            let near = if POINT_NEAR < wf { if wf < POINT_FULL { (wf - POINT_NEAR) * POINT_SLOPE } else { 1.0 } } else { 0.0 };
            let f = fade * near;
            if f == 0.0 {
                continue;
            }
            if clipped {
                let q = 1.0 / c.w;
                let (x, y, z) = (c.x * q, c.y * q, c.z * q);
                let (hx, hy) = (p.size * q / view.tan_x, p.size * q / view.tan_y);
                if codes(x - hx, y + hy, z) & codes(x + hx, y - hy, z) != 0 {
                    continue;
                }
            }
            let byte = |v: f32| (v * 128.0) as i32 as u8;
            out.push(Sprite { centre: at, half: p.size, rgba: [byte(p.colour[0]), byte(p.colour[1]), byte(p.colour[2]), byte(f)], w });
        }
    }
}

/// The frame's sprites for `view`: the type-7 objects of `tree` (by index
/// into `objects`; `drawn` the objects of the loaded locations) filed by the
/// draw test, laid out unclipped then clipped, the farthest first.
pub fn frame(tree: &Octree<u32>, objects: &[Object], drawn: impl Fn(u32) -> bool, view: &View, occluders: &Occluders) -> Vec<Sprite> {
    let list = draw_list(tree, |k| drawn(k).then(|| objects.get(k as usize).map(|o| o.bounds)).flatten(), view, occluders);
    let mut out = Vec::new();
    for (k, clipped) in list.drawn() {
        add(&mut out, &objects[k as usize], view, clipped);
    }
    // `0x2DBE90`: the second w against the first, signed (descending).
    ssx3_formats::qsort::qsort(&mut out, &|a: &Sprite, b: &Sprite| b.w.cmp(&a.w));
    out
}

/// The tree of `objects` by their boxes, each at the head of its cell's
/// list as it is loaded.
pub fn tree(objects: &[Object]) -> Octree<u32> {
    tree_in(&crate::octree::Roots::default(), objects)
}

/// [`tree`] in the world's one octree, whose roots everything filed in it
/// has grown ([`crate::octree::world_roots`]).
pub fn tree_in(roots: &crate::octree::Roots, objects: &[Object]) -> Octree<u32> {
    let mut t = Octree::with_roots(roots);
    for (k, o) in objects.iter().enumerate() {
        t.insert(o.bounds.lo, o.bounds.hi, k as u32);
    }
    t
}

/// An object's [`Bounds`] from its box and sphere.
pub fn bounds(lo: [f32; 3], hi: [f32; 3], sphere: [f32; 4]) -> Bounds {
    let s = Vec4::from_array(sphere);
    Bounds { lo: Vec3::from(lo), hi: Vec3::from(hi), centre: s.truncate(), radius: s.w }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View { eye: Vec3::ZERO, right: Vec3::X, up: Vec3::Z, forward: Vec3::Y, tan_x: 1.0, tan_y: 0.75, near: 10.0, far: 30000.0 }
    }

    fn object(at: Vec3, points: Vec<Point>) -> Object {
        let mut matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [at.x, at.y, at.z, 1.0]];
        matrix[3][3] = 1.0;
        Object { matrix, bounds: Bounds { lo: at - Vec3::splat(100.0), hi: at + Vec3::splat(100.0), centre: at, radius: 173.0 }, groups: vec![points] }
    }

    fn point(y: f32) -> Point {
        Point { pos: [0.0, y, 0.0], colour: [0.917, 0.5, 1.0], size: 400.0 }
    }

    #[test]
    fn points_fade_in_past_five_metres_and_out_with_their_object() {
        let o = object(Vec3::new(0.0, 1000.0, 0.0), vec![point(-600.0), point(0.0), point(2000.0)]);
        let mut out = Vec::new();
        add(&mut out, &o, &view(), false);
        // 400 cm away: none; 1000: (1000 − 500) × the slope; 3000: full.
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].w, 1000);
        assert_eq!(out[0].rgba, [117, 64, 128, (500.0 * POINT_SLOPE * 128.0) as u8]);
        assert_eq!(out[1].rgba[3], 128);
        // An object 200 m away fades by (25,000 − d) / 7,000; past 250 m it
        // is gone.
        let far = object(Vec3::new(0.0, 20_000.0, 0.0), vec![point(0.0)]);
        out.clear();
        add(&mut out, &far, &view(), false);
        assert_eq!(out[0].rgba[3], ((25_000.0 - 20_000.0) * OBJECT_SLOPE * 128.0) as u8);
        let gone = object(Vec3::new(0.0, 25_000.0, 0.0), vec![point(-1000.0)]);
        out.clear();
        add(&mut out, &gone, &view(), false);
        assert!(out.is_empty());
    }

    #[test]
    fn the_clipped_list_drops_sprites_off_the_screen_and_the_frame_sorts_far_first() {
        // A point well left of the view: kept unclipped, dropped clipped.
        let o = object(Vec3::new(-20_000.0, 5000.0, 0.0), vec![point(0.0)]);
        let mut out = Vec::new();
        add(&mut out, &o, &view(), false);
        assert_eq!(out.len(), 1);
        out.clear();
        add(&mut out, &o, &view(), true);
        assert!(out.is_empty());
        let objects = vec![object(Vec3::new(0.0, 3000.0, 0.0), vec![point(0.0)]), object(Vec3::new(0.0, 9000.0, 0.0), vec![point(0.0), point(-1500.0)])];
        let t = tree(&objects);
        let s = frame(&t, &objects, |_| true, &view(), &Occluders::default());
        assert_eq!(s.iter().map(|s| s.w).collect::<Vec<_>>(), vec![9000, 7500, 3000]);
        assert!(frame(&t, &objects, |_| false, &view(), &Occluders::default()).is_empty());
    }
}
