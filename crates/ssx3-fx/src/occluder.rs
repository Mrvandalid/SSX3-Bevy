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

/// The view's clip matrix (graphics vtable `+0x15C`), row vectors (a
/// point's row times the matrix), as [`View::clip`] takes a point through
/// it: x by the right axis over its tangent, y by the up axis over its
/// tangent, w the depth along the forward axis, z the usual
/// ((f + n) w − 2fn) / (f − n).
pub fn clip_matrix(view: &View) -> [[f32; 4]; 4] {
    let span = view.far - view.near;
    let a = (view.far + view.near) / span;
    let b = -(view.far + view.far) * view.near / span;
    let (x, y, f) = (view.right / view.tan_x, view.up / view.tan_y, view.forward);
    let e = view.eye;
    let mut m = [[0.0; 4]; 4];
    for i in 0..3 {
        m[i] = [x[i], y[i], f[i] * a, f[i]];
    }
    let w = -f.dot(e);
    m[3] = [-x.dot(e), -y.dot(e), w * a + b, w];
    m
}

/// `0x31AB60`: a 3 × 3 determinant, its arguments column by column (a₁ b₁
/// c₁, then a₂ b₂ c₂, then a₃ b₃ c₃ as the minors take them), expanded
/// down the first three: (a₁ (b₂c₃ − c₂b₃) − a₂ (b₁c₃ − c₁b₃)) + a₃ (b₁c₂ −
/// c₁b₂), each 2 × 2 by `0x31AB50` (ad − bc), in the EE's arithmetic.
fn det3(v: [f32; 9]) -> f32 {
    use crate::ee::{add, mul, sub};
    let det2 = |a: f32, b: f32, c: f32, d: f32| sub(mul(a, d), mul(b, c));
    let [a1, b1, c1, a2, b2, c2, a3, b3, c3] = v;
    add(sub(mul(a1, det2(b2, c2, b3, c3)), mul(a2, det2(b1, c1, b3, c3))), mul(a3, det2(b1, c1, b2, c2)))
}

/// The minor of `m` without row `row` and column `col`, column by column
/// as the cofactors hand it to [`det3`].
fn minor(m: &[[f32; 4]; 4], row: usize, col: usize) -> [f32; 9] {
    let rows: Vec<usize> = (0..4).filter(|&r| r != row).collect();
    let cols: Vec<usize> = (0..4).filter(|&c| c != col).collect();
    std::array::from_fn(|k| m[rows[k % 3]][cols[k / 3]])
}

/// `mat4_inverse` (`0x31B190`): the determinant (`0x31AC40`: ((m₀₀ A −
/// m₀₁ B) + m₀₂ C) − m₀₃ D, the first row's minors), the adjugate in place
/// (`0x31ADD8`: entry (r, c) the cofactor of (c, r), its minor's
/// determinant negated where r + c is odd), then every row times 1/det on
/// the VU0 (no test for 0). The EE's and the VU0's arithmetic both round
/// toward zero.
pub fn mat4_inverse(m: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    use crate::ee::{add, div, mul, sub};
    let first: [f32; 4] = std::array::from_fn(|c| det3(minor(m, 0, c)));
    let det = sub(add(sub(mul(m[0][0], first[0]), mul(m[0][1], first[1])), mul(m[0][2], first[2])), mul(m[0][3], first[3]));
    let inv = div(1.0, det);
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            let d = det3(minor(m, c, r));
            mul(if (r + c) % 2 == 1 { -d } else { d }, inv)
        })
    })
}

/// The box the view's draw tests the curtains' boxes against
/// (`occluder_select`'s second argument): the GameModule's draw
/// (`0x22AFF8`, `0x22B458`–`0x22BBD0`) grows it from the frustum's eight
/// corners: the clip matrix's inverse ([`mat4_inverse`]) rows R0–R3, each
/// point ((R3 ± R2) ± R0) ± R1 (z −1 at the near plane, +1 at the far, x and
/// y ±1), times w (the plane), its w ignored, on the VU0.
pub fn view_box(view: &View) -> (Vec3, Vec3) {
    use crate::ee::{add, mul, sub};
    let r = mat4_inverse(&clip_matrix(view));
    let pm = |a: f32, s: f32, b: f32| if s > 0.0 { add(a, b) } else { sub(a, b) };
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for (z, w) in [(-1.0, view.near), (1.0, view.far)] {
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let p = Vec3::from_array(std::array::from_fn(|k| mul(pm(pm(pm(r[3][k], z, r[2][k]), x, r[0][k]), y, r[1][k]), w)));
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
        self.hides_sphere(root, 250.0)
    }

    /// `occluders_hide_sphere` (`0x2D1D80`, VU0 routine `0x105`, as
    /// `rider_visible`'s): a sphere inside either volume, with no walk.
    pub fn hides_sphere(&self, centre: Vec3, radius: f32) -> bool {
        self.volumes.iter().any(|v| sphere_inside(v, centre, radius))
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

    /// The view box through the clip matrix's inverse: the frustum's
    /// corners, as the axes and tangents put them, but for rounding.
    #[test]
    fn the_view_box_is_the_frustums_corners() {
        let v = view(Vec3::new(0.0, -5000.0, 1000.0));
        let (lo, hi) = view_box(&v);
        let near = |a: Vec3, b: Vec3| (a - b).abs().max_element() <= 1.0e-4 * b.abs().max_element().max(1.0);
        assert!(near(lo, Vec3::new(-30000.0, -4990.0, 1000.0 - 22500.0)), "{lo}");
        assert!(near(hi, Vec3::new(30000.0, 25000.0, 1000.0 + 22500.0)), "{hi}");
        let m = clip_matrix(&v);
        let inv = mat4_inverse(&m);
        // The inverse times the matrix: the identity, within rounding.
        for (r, row) in inv.iter().enumerate() {
            let product: [f32; 4] = std::array::from_fn(|c| (0..4).map(|k| row[k] * m[k][c]).sum());
            for (c, s) in product.iter().enumerate() {
                assert!((s - if r == c { 1.0 } else { 0.0 }).abs() < 1.0e-3, "{r} {c} {s}");
            }
        }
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
