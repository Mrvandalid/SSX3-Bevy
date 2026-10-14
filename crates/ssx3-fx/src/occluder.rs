//! The occluders: the world's vis curtains as the view's draw uses them
//! (`docs/code/render.md`, *Occluders*). Each frame `occluder_select`
//! (`0x242498`) picks the nearest two curtains facing away from the eye and
//! builds each one's volume, five planes (`0x242888`); the octree walk
//! (`world_octree_cull` `0x22A820`) drops a cell whose sphere lies inside a
//! volume and stops testing a volume below a cell wholly outside it, and the
//! objects of the cells left are dropped when their own sphere lies inside a
//! volume still tested (VU0 routines 297, 387). A rider in view is out of
//! view when its sphere (its root, 250 cm) lies inside either volume
//! (`rider_visible` `0x122278`, VU0 routine 261).
//!
//! Positions are game space (cm, Z up). The VU0's sums are kept in its
//! order, `((x + y) + z) + w`.

use glam::{Vec3, Vec4};

use crate::octree::Key;
use crate::view::{BoxTest, View, box_test};

/// A vis curtain as `occluder_select` reads it (`+0x00` the sphere, `+0x10`
/// … `+0x40` the corners, `+0x50` the plane, `+0xA0` the box).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curtain {
    pub sphere: Vec4,
    pub corners: [Vec3; 4],
    pub plane: Vec4,
    pub lo: Vec3,
    pub hi: Vec3,
}

impl From<&ssx3_formats::world::vis::Curtain> for Curtain {
    fn from(c: &ssx3_formats::world::vis::Curtain) -> Self {
        Curtain {
            sphere: Vec4::from_array(c.sphere),
            corners: c.corners.map(Vec3::from_array),
            plane: Vec4::from_array(c.plane),
            lo: Vec3::from_array(c.bounds.0),
            hi: Vec3::from_array(c.bounds.1),
        }
    }
}

/// A plane's value at a point, as VU0 sums it: (n.x p.x + n.y p.y) +
/// n.z p.z + d.
fn plane_at(plane: Vec4, p: Vec3) -> f32 {
    let m = plane.truncate() * p;
    ((m.x + m.y) + m.z) + plane.w
}

/// A picked curtain's volume: its own plane, then the four through the eye
/// and each edge (`0x242888`, VU0 80 + 5k).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume(pub [Vec4; 5]);

impl Volume {
    /// `0x242888`: for edges (c₁, c₀), (c₂, c₁), (c₃, c₂), (c₀, c₃), the
    /// normal (c_{k+1} − eye) × (c_k − eye), unit (VU0 `RSQRT`), and d its
    /// value at the eye, negated.
    pub fn new(curtain: &Curtain, eye: Vec3) -> Volume {
        let c = curtain.corners;
        let side = |a: Vec3, b: Vec3| {
            let n = (a - eye).cross(b - eye);
            let sq = n * n;
            let n = n * (1.0 / ((sq.x + sq.y) + sq.z).sqrt());
            let m = n * eye;
            n.extend(-((m.x + m.y) + m.z))
        };
        Volume([curtain.plane, side(c[1], c[0]), side(c[2], c[1]), side(c[3], c[2]), side(c[0], c[3])])
    }
}

/// VU0 routine 297's answer for a sphere against a volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereTest {
    /// 0: on the inside of all five planes by at least its radius.
    Inside,
    /// 1: beyond one plane by more than its radius.
    Outside,
    /// 2: neither.
    Crossing,
}

/// VU0 routine 297 (a cell's sphere): outside when for some plane the
/// value plus the radius is negative, checked plane by plane; inside when
/// for every plane the value less the radius isn't.
pub fn sphere_test(v: &Volume, centre: Vec3, radius: f32) -> SphereTest {
    let mut crossing = false;
    for &p in &v.0 {
        let s = plane_at(p, centre);
        if s + radius < 0.0 {
            return SphereTest::Outside;
        }
        crossing |= s - radius < 0.0;
    }
    if crossing { SphereTest::Crossing } else { SphereTest::Inside }
}

/// VU0 routines 261 and 387 (an object's or a rider's sphere): inside when
/// for every plane the value less the radius isn't negative.
pub fn sphere_inside(v: &Volume, centre: Vec3, radius: f32) -> bool {
    v.0.iter().all(|&p| plane_at(p, centre) - radius >= 0.0)
}

/// A cell's sphere's radius over its side (gp−0x51E8, and gp−0x51EC for a
/// cell inside the view: both 1.2124355, √3 × 0.7, the cell grown by 0.2 a
/// side).
pub(crate) fn cell_radius() -> f32 {
    f32::from_bits(0x3F9B_3116)
}

/// 2^level as the game makes it (the exponent's bits).
fn side(level: i32) -> f32 {
    f32::from_bits(((level + 127) as u32) << 23)
}

/// The box the view's draw tests the curtains' boxes against
/// (`occluder_select`'s second argument): the GameModule's draw
/// (`0x22AFF8`, `0x22B458`–`0x22BBD0`) grows it from the frustum's eight
/// corners: (±w, ±w, ∓w, w) at w = the near and the far plane through the
/// clip matrix's inverse (`mat4_inverse`). Made here from the view's axes
/// and tangents, which comes to the same points but for rounding.
pub fn view_box(view: &View) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for d in [view.near, view.far] {
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let p = view.eye + view.forward * d + view.right * (sx * d * view.tan_x) + view.up * (sy * d * view.tan_y);
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    (lo, hi)
}

/// The view's occluders this frame: at most two volumes, nearest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Occluders {
    pub volumes: Vec<Volume>,
}

impl Occluders {
    /// `occluder_select` (`0x242498`): of the curtains (the loaded
    /// locations', in the manager's order), those whose box overlaps the
    /// view's box (`lo`–`hi`, inclusive), that the box test doesn't put
    /// outside the view, and whose plane has the eye on its back (value ≤
    /// 0), sorted by the squared distance from the eye to their sphere's
    /// centre (`qsort`, comparator `0x242850`); the nearest two, their
    /// volumes built.
    pub fn select<'a>(curtains: impl IntoIterator<Item = &'a Curtain>, view: &View, lo: Vec3, hi: Vec3) -> Occluders {
        let eye = view.eye;
        let mut picked: Vec<(f32, &Curtain)> = curtains
            .into_iter()
            .filter(|c| lo.x <= c.hi.x && c.lo.x <= hi.x && lo.y <= c.hi.y && c.lo.y <= hi.y && lo.z <= c.hi.z && c.lo.z <= hi.z)
            .filter(|c| box_test(view, c.lo, c.hi) != BoxTest::Outside)
            .filter(|c| plane_at(c.plane, eye) <= 0.0)
            .map(|c| {
                let d = eye - c.sphere.truncate();
                let sq = d * d;
                ((sq.x + sq.y) + sq.z, c)
            })
            .collect();
        picked.sort_by(|a, b| a.0.total_cmp(&b.0));
        Occluders { volumes: picked.iter().take(2).map(|(_, c)| Volume::new(c, eye)).collect() }
    }

    /// Whether there are none (the tests then pass everything).
    pub fn is_empty(&self) -> bool {
        self.volumes.is_empty()
    }

    /// An object in the octree cell `cell` (its root's `root`), with the
    /// sphere `centre`, `radius`: the walk from the root down to its cell,
    /// each cell's sphere (its middle, 1.2124 × its side) tested against
    /// the volumes still on (dropped: hidden; wholly outside one: that one
    /// off below), then the object's own sphere against those left
    /// (`world_octree_cull`, the draw tests' VU0 routine 387).
    pub fn hides_object(&self, root: Key, cell: Key, centre: Vec3, radius: f32) -> bool {
        if self.volumes.is_empty() {
            return false;
        }
        let mut on = [true; 2];
        for level in (cell.level..=root.level).rev() {
            let k = cell.cell.map(|c| c >> (level - cell.level));
            let s = side(level);
            let middle = Vec3::new((k[0] as f32 + 0.5) * s, (k[1] as f32 + 0.5) * s, (k[2] as f32 + 0.5) * s);
            let r = s * cell_radius();
            for (v, on) in self.volumes.iter().zip(&mut on) {
                if !*on {
                    continue;
                }
                match sphere_test(v, middle, r) {
                    SphereTest::Inside => return true,
                    SphereTest::Outside => *on = false,
                    SphereTest::Crossing => {}
                }
            }
        }
        self.volumes.iter().zip(on).any(|(v, on)| on && sphere_inside(v, centre, radius))
    }

    /// `rider_visible`'s occluder part: the sphere about the rider's root,
    /// 250 cm, inside either volume.
    pub fn hides_rider(&self, root: Vec3) -> bool {
        self.volumes.iter().any(|v| sphere_inside(v, root, 250.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A curtain in the plane y = 0, 20 m wide and tall, facing −y (the eye
    /// at negative y on its back).
    fn curtain() -> Curtain {
        let corners = [Vec3::new(-1000.0, 0.0, 0.0), Vec3::new(1000.0, 0.0, 0.0), Vec3::new(1000.0, 0.0, 2000.0), Vec3::new(-1000.0, 0.0, 2000.0)];
        Curtain { sphere: Vec4::new(0.0, 0.0, 1000.0, 1414.0), corners, plane: Vec4::new(0.0, 1.0, 0.0, 0.0), lo: Vec3::new(-1000.0, 0.0, 0.0), hi: Vec3::new(1000.0, 0.0, 2000.0) }
    }

    fn view(eye: Vec3) -> View {
        View { eye, right: Vec3::X, up: Vec3::Z, forward: Vec3::Y, tan_x: 1.0, tan_y: 0.75, near: 10.0, far: 30000.0 }
    }

    #[test]
    fn a_curtain_hides_what_lies_behind_it_from_the_eye() {
        let eye = Vec3::new(0.0, -5000.0, 1000.0);
        let mut occ = Occluders::select(&[curtain()], &view(eye), Vec3::splat(-1.0e6), Vec3::splat(1.0e6));
        assert_eq!(occ.volumes.len(), 1);
        // The curtain's own plane: y. The side planes face inward, so a
        // point behind its middle is inside by its distance to the nearest.
        let v = occ.volumes[0];
        assert!(sphere_inside(&v, Vec3::new(0.0, 1000.0, 1000.0), 100.0));
        assert!(!sphere_inside(&v, Vec3::new(0.0, -1000.0, 1000.0), 100.0));
        assert!(!sphere_inside(&v, Vec3::new(3000.0, 1000.0, 1000.0), 100.0));
        assert!(occ.hides_rider(Vec3::new(0.0, 2000.0, 1000.0)));
        // Seen from its front side it is no occluder.
        occ = Occluders::select(&[curtain()], &view(Vec3::new(0.0, 5000.0, 1000.0)), Vec3::splat(-1.0e6), Vec3::splat(1.0e6));
        assert!(occ.is_empty());
    }

    #[test]
    fn a_cell_wholly_outside_turns_the_volume_off_below_it() {
        let eye = Vec3::new(0.0, -5000.0, 1000.0);
        let occ = Occluders::select(&[curtain()], &view(eye), Vec3::splat(-1.0e6), Vec3::splat(1.0e6));
        let v = occ.volumes[0];
        // A level-11 cell (20.48 m) whose sphere lies in front of the
        // curtain is outside; one well behind it, inside.
        assert_eq!(sphere_test(&v, Vec3::new(0.0, -3000.0, 1000.0), 2048.0 * cell_radius()), SphereTest::Outside);
        assert_eq!(sphere_test(&v, Vec3::new(0.0, 3000.0, 1000.0), 10.0), SphereTest::Inside);
        let cell = Key { level: 11, cell: [-1, -3, 0] };
        assert!(!occ.hides_object(cell, cell, Vec3::new(-1000.0, -5000.0, 1000.0), 10.0));
    }
}
