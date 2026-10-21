//! The rider's sphere tree against an instance's collision mesh in the
//! game's arithmetic (`docs/code/world.md`, *The query classes*): the
//! tree taken into the part's frame (`0x32F308`, `spheretree_transform`
//! `0x329658`), each triangle with its stored normal (`mesh_query`
//! `0x32BBC0`) against it (`ridertree_triangle` `0x329C88`, or `0x32A4F0`
//! two-sided), the push turned into a depth and a unit normal (`0x32F3B8`,
//! `0x32F458`) and the hit taken back into the world (`instance_query`
//! `0x334350`).

use glam::{Vec3, Vec4};

use crate::fpu::{add, dot3, fdiv, fsqrt, fsub, mul, scale3, sqrt, sub3, vrecip};

/// `rows` × `v` as the VU0's `vmulax`, `vmadday`, `vmaddaz`, `vmaddw`
/// take it: (((r0 v.x + r1 v.y) + r2 v.z) + r3 v.w), lane by lane in the
/// accumulator, each product and sum rounded.
pub fn mat_vec(rows: &[Vec4; 4], v: Vec4) -> Vec4 {
    let lane = |k: usize| add(add(add(mul(rows[0][k], v.x), mul(rows[1][k], v.y)), mul(rows[2][k], v.z)), mul(rows[3][k], v.w));
    Vec4::new(lane(0), lane(1), lane(2), lane(3))
}

/// A model object's frame as `instance_query` makes it: its world rows W,
/// their inverse (the rotation's transpose, the place taken back through
/// it) and the instance's scale (`+0x84`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    pub w: [Vec4; 4],
    pub inv: [Vec4; 4],
    pub scale: f32,
    /// 1 / the scale by `div.s`: what the query is scaled by going in.
    pub inv_scale: f32,
}

/// An object's rows W from its parent's (the instance's stored rows for a
/// root): each of the object's matrix's rows through the parent's
/// ([`mat_vec`]), its place × the instance's scale first (`mul.s`).
pub fn object_rows(parent: &[Vec4; 4], object: Option<&[[f32; 4]; 4]>, scale: f32) -> [Vec4; 4] {
    const IDENTITY: [[f32; 4]; 4] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let o = object.unwrap_or(&IDENTITY);
    let place = Vec4::new(mul(o[3][0], scale), mul(o[3][1], scale), mul(o[3][2], scale), mul(o[3][3], 1.0));
    [mat_vec(parent, Vec4::from_array(o[0])), mat_vec(parent, Vec4::from_array(o[1])), mat_vec(parent, Vec4::from_array(o[2])), mat_vec(parent, place)]
}

impl Frame {
    /// The frame of rows `w` (`0x334350`): the inverse's rows the columns
    /// of W's rotation (each row's w kept), its place −W₃ (`vmulx` by −1,
    /// w 0) through them, w 1.
    pub fn new(w: [Vec4; 4], scale: f32) -> Frame {
        let r = [Vec4::new(w[0].x, w[1].x, w[2].x, w[0].w), Vec4::new(w[0].y, w[1].y, w[2].y, w[1].w), Vec4::new(w[0].z, w[1].z, w[2].z, w[2].w)];
        let back = Vec4::new(mul(w[3].x, -1.0), mul(w[3].y, -1.0), mul(w[3].z, -1.0), 0.0);
        let t = mat_vec(&[r[0], r[1], r[2], w[3]], back);
        Frame { w, inv: [r[0], r[1], r[2], Vec4::new(t.x, t.y, t.z, 1.0)], scale, inv_scale: fdiv(1.0, scale) }
    }

    /// A sphere into the frame (`spheretree_transform`): its centre (w 1)
    /// through the inverse, × 1 / the scale (`mul.s`), its radius too.
    pub fn sphere_into(&self, (c, r): (Vec3, f32)) -> (Vec3, f32) {
        let p = mat_vec(&self.inv, c.extend(1.0));
        (Vec3::new(mul(p.x, self.inv_scale), mul(p.y, self.inv_scale), mul(p.z, self.inv_scale)), mul(r, self.inv_scale))
    }

    /// A segment query's start and segment (end − start) into the frame
    /// (`0x32DE60`, the segment class's `+0x0C`): each through the inverse
    /// (the start with w 1, the segment with w 0: its `vsub`'s), each lane
    /// × 1 / the scale (`mul.s`, w × 1). `0x32DF80` puts the world's back.
    pub fn segment_into(&self, start: Vec3, seg: Vec3) -> (Vec3, Vec3) {
        let s = |v: Vec4| Vec3::new(mul(v.x, self.inv_scale), mul(v.y, self.inv_scale), mul(v.z, self.inv_scale));
        (s(mat_vec(&self.inv, start.extend(1.0))), s(mat_vec(&self.inv, seg.extend(0.0))))
    }

    /// A hit's point back into the world: × the scale (`mul.s`), then W.
    pub fn point_out(&self, p: Vec3) -> Vec3 {
        mat_vec(&self.w, Vec4::new(mul(p.x, self.scale), mul(p.y, self.scale), mul(p.z, self.scale), 1.0)).truncate()
    }

    /// A hit's normal back into the world: through W, w 0 (not made unit
    /// again).
    pub fn normal_out(&self, n: Vec3) -> Vec3 {
        mat_vec(&self.w, n.extend(0.0)).truncate()
    }
}

/// An instance part's collision mesh as the game holds it: its vertices
/// and stored normals in the object's space, its triangles in the file's
/// order, and its frame.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LocalMesh {
    pub frame: Frame,
    pub verts: Vec<Vec3>,
    pub tris: Vec<[u8; 3]>,
    pub normals: Vec<Vec3>,
    /// Per triangle the world kept ([`super::Builder::add_mesh`] drops
    /// degenerate ones), the mesh's own index.
    pub kept: Vec<u32>,
    /// Met by `0x32A4F0` (the model object's mesh flag bit 0).
    pub two_sided: bool,
    /// The model object's box (its mesh table's `+0x00`–`+0x18`): the
    /// tree's bound must meet it first (`0x32F228`, from `instance_query`).
    pub object_box: Option<(Vec3, Vec3)>,
    /// A box per ten triangles, which the bound must meet for any of them
    /// to be tried, when the mesh has more than ten (`mesh_query`).
    pub boxes: Vec<(Vec3, Vec3)>,
}

/// The bound's box (its centre ± its radius, `vsub`/`vadd`) against
/// the box `lo`–`hi`, touching counting (`0x32F228`).
pub fn bound_meets((c, r): (Vec3, f32), (lo, hi): (Vec3, Vec3)) -> bool {
    let s = Vec3::splat(r);
    let (a, b) = (sub3(c, s), crate::fpu::add3(c, s));
    a.x <= hi.x && lo.x <= b.x && a.y <= hi.y && lo.y <= b.y && a.z <= hi.z && lo.z <= b.z
}

impl LocalMesh {
    /// The tree (`spheres` and `bound` already in the frame,
    /// [`Frame::sphere_into`]) against the mesh's triangle `t`: passed
    /// over when `reference` is given (the query's `+0x08`) and the stored
    /// normal · it exceeds 0.8 (`mesh_query`, gp−0x2D90; the reference in
    /// the world, the normal in the object's space, as the game compares
    /// them); else the push's depth (in the object's units) and unit
    /// normal, the point and normal taken back into the world.
    pub fn contact(&self, t: usize, spheres: &[(Vec3, f32)], bound: (Vec3, f32), reference: Vec3) -> Option<(Vec3, Vec3, f32)> {
        if self.tris.len() > 10 && !self.boxes.get(t / 10).is_some_and(|&b| bound_meets(bound, b)) {
            return None;
        }
        let n = self.normals[t];
        if reference != Vec3::ZERO && 0.8 < dot3(n, reference) {
            return None;
        }
        let [a, b, c] = self.tris[t].map(|k| self.verts[usize::from(k)]);
        let (push, foot) = if self.two_sided { two_sided(a, b, c, n, spheres, bound) } else { one_sided(a, b, c, n, spheres, bound) }?;
        let (depth, normal) = unit(push);
        Some((self.frame.point_out(foot), self.frame.normal_out(normal), depth))
    }
}

impl LocalMesh {
    /// A segment query (`start` and `seg` already in the frame,
    /// [`Frame::segment_into`]) against the mesh's triangle `t`
    /// (`mesh_query` `0x32BBC0` with the segment class's `+0x24`,
    /// `segquery_triangle` `0x32DF98`; `+0x2C` for a two-sided mesh, the
    /// same test): the fraction, and the point and the stored normal taken
    /// back into the world (`instance_query`: the normal through W, not
    /// made unit again). The mesh's boxes of ten aren't asked (the segment
    /// class's `+0x4C` box overlap passes what the grid found).
    pub fn segment(&self, t: usize, start: Vec3, seg: Vec3) -> Option<(f32, Vec3, Vec3)> {
        let n = self.normals[t];
        let [a, b, c] = self.tris[t].map(|k| self.verts[usize::from(k)]);
        let (f, point) = segquery(a, b, c, n, start, seg)?;
        Some((f, self.frame.point_out(point), self.frame.normal_out(n)))
    }
}

/// `segquery_triangle` (`0x32DF98`) in the VU0's and FPU's arithmetic: d · n
/// (`vmul`, the lanes summed) at least 10⁻¹⁰ either way (gp−0x2D84), the
/// fraction ((a − start) · n) / (d · n) by `div.s` within [0, 1], the point
/// start + d × it (`vmulbc`, `vadd`), inside the triangle by VU0's test
/// (`vu0_point_in_triangle`, [`super::inside_triangle`]).
pub fn segquery(a: Vec3, b: Vec3, c: Vec3, n: Vec3, start: Vec3, seg: Vec3) -> Option<(f32, Vec3)> {
    let dn = dot3(seg, n);
    if dn.abs() < 1e-10 {
        return None;
    }
    let f = fdiv(dot3(sub3(a, start), n), dn);
    #[allow(clippy::manual_range_contains)]
    if f < 0.0 || 1.0 < f {
        return None;
    }
    let point = crate::fpu::add3(start, scale3(seg, f));
    super::inside_triangle(a, b, c, point).then_some((f, point))
}

/// `0x32F3B8`/`0x32F458`: a push's length (`vsqrt`) and the push over it
/// (`vdiv`, `vmulq`).
pub fn unit(push: Vec3) -> (f32, Vec3) {
    let depth = sqrt(dot3(push, push));
    (depth, scale3(push, vrecip(depth)))
}

/// The sphere at `s` (radius² `r2`, foot `foot` on the plane) touches the
/// triangle as `0x329C88` and `0x32A4F0` test it: the foot inside
/// (`0x32B170`), else corner a within the radius, else edge a→b, a→c (from
/// a) or b→c (from b) within reach ([`edge`]).
fn touches(a: Vec3, b: Vec3, c: Vec3, s: Vec3, foot: Vec3, r2: f32) -> bool {
    if super::inside_triangle(a, b, c, foot) {
        return true;
    }
    let e = sub3(s, a);
    let e2 = dot3(e, e);
    if e2 < r2 || edge(e, e2, a, b, r2) || edge(e, e2, a, c, r2) {
        return true;
    }
    let e = sub3(s, b);
    edge(e, dot3(e, e), b, c, r2)
}

/// The sphere (`e` its centre less `p0`, `e2` that squared) reaching the
/// edge `p0`→`p1`: the projection (`e` · the edge over its length, `vsqrt`
/// and `div.s`) not negative, the distance² to the line `e2` − it² not
/// over `r2`, and the near crossing, the projection − √(r2 − that)
/// (`sqrt.s`), not past the length; in the EE's arithmetic.
fn edge(e: Vec3, e2: f32, p0: Vec3, p1: Vec3, r2: f32) -> bool {
    let d = sub3(p1, p0);
    let len = sqrt(dot3(d, d));
    let along = fdiv(dot3(e, d), len);
    if along < 0.0 {
        return false;
    }
    let off = fsub(e2, mul(along, along));
    if r2 < off {
        return false;
    }
    fsub(along, fsqrt(fsub(r2, off))) <= len
}

/// `ridertree_triangle` (`0x329C88`): the bound within its radius of the
/// plane (either side) and touching the triangle; with no spheres the
/// push n × (r − d) at the bound's foot, else of the spheres within their
/// radius of the plane that touch it, the one least along n (from 10¹⁰,
/// gp−0x2DE4). The push is the push out, `point` the foot.
pub fn one_sided(a: Vec3, b: Vec3, c: Vec3, n: Vec3, spheres: &[(Vec3, f32)], (bc, br): (Vec3, f32)) -> Option<(Vec3, Vec3)> {
    let d = dot3(n, sub3(bc, a));
    if br < d.abs() {
        return None;
    }
    let foot = sub3(bc, scale3(n, d));
    if !touches(a, b, c, bc, foot, mul(br, br)) {
        return None;
    }
    if spheres.is_empty() {
        return Some((scale3(n, fsub(br, d)), foot));
    }
    let mut best = 1e10;
    let mut out = None;
    for &(s, r) in spheres {
        let dk = dot3(n, sub3(s, a));
        if r <= dk.abs() || best <= dk {
            continue;
        }
        let foot = sub3(s, scale3(n, dk));
        if touches(a, b, c, s, foot, mul(r, r)) {
            best = dk;
            out = Some((scale3(n, fsub(r, dk)), foot));
        }
    }
    out
}

/// `0x32A4F0`: as [`one_sided`], the normal first turned toward the
/// bound's centre (`neg.s` of the distance, `vmulx` by −1), and of the
/// spheres those under their radius in front of the plane (however far
/// behind) compete.
pub fn two_sided(a: Vec3, b: Vec3, c: Vec3, n: Vec3, spheres: &[(Vec3, f32)], (bc, br): (Vec3, f32)) -> Option<(Vec3, Vec3)> {
    let mut d = dot3(n, sub3(bc, a));
    if br < d.abs() {
        return None;
    }
    let mut n = n;
    if d < 0.0 {
        d = -d;
        n = scale3(n, -1.0);
    }
    let foot = sub3(bc, scale3(n, d));
    if !touches(a, b, c, bc, foot, mul(br, br)) {
        return None;
    }
    if spheres.is_empty() {
        return Some((scale3(n, fsub(br, d)), foot));
    }
    let mut best = 1e10;
    let mut out = None;
    for &(s, r) in spheres {
        let dk = dot3(n, sub3(s, a));
        if r <= dk || best <= dk {
            continue;
        }
        let foot = sub3(s, scale3(n, dk));
        if touches(a, b, c, s, foot, mul(r, r)) {
            best = dk;
            out = Some((scale3(n, fsub(r, dk)), foot));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_takes_a_sphere_in_and_its_hit_back() {
        // A quarter turn about z and a place, scale 2.
        let w = [Vec4::new(0.0, 1.0, 0.0, 0.0), Vec4::new(-1.0, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, 1.0, 0.0), Vec4::new(10.0, 20.0, 30.0, 1.0)];
        let f = Frame::new(w, 2.0);
        let (c, r) = f.sphere_into((Vec3::new(10.0, 24.0, 30.0), 6.0));
        assert_eq!((c, r), (Vec3::new(2.0, 0.0, 0.0), 3.0));
        assert_eq!(f.point_out(c), Vec3::new(10.0, 24.0, 30.0));
        assert_eq!(f.normal_out(Vec3::X), Vec3::Y);
    }

    #[test]
    fn the_deepest_sphere_behind_the_front_pushes_out_of_it() {
        let (a, b, c, n) = (Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(0.0, 100.0, 0.0), Vec3::Z);
        let spheres = [(Vec3::new(10.0, 10.0, 5.0), 10.0), (Vec3::new(20.0, 10.0, -5.0), 10.0)];
        let (push, foot) = one_sided(a, b, c, n, &spheres, (Vec3::new(10.0, 10.0, 0.0), 40.0)).unwrap();
        assert_eq!((push, foot), (Vec3::new(0.0, 0.0, 15.0), Vec3::new(20.0, 10.0, 0.0)));
        // Two-sided from below: the front turned down, the sphere least
        // far below it pushes on down.
        let (push, _) = two_sided(a, b, c, n, &spheres, (Vec3::new(10.0, 10.0, -1.0), 40.0)).unwrap();
        assert_eq!(push, Vec3::new(0.0, 0.0, -15.0));
        // Over its length by the reciprocal, rounded toward zero.
        assert_eq!(unit(push), (15.0, Vec3::new(0.0, 0.0, -f32::from_bits(0x3F7F_FFFF))));
        assert_eq!(unit(Vec3::new(0.0, 0.0, 4.0)), (4.0, Vec3::Z));
    }
}
