//! Sphere trees (collision kind 3, `docs/formats/world.md` §9) where an
//! instance places them: a sphere's contact with one (the rider's,
//! `spheretree_node_test`, `0x32C878`) and one against a triangle (a
//! knocked crash bag on the slope, `0x32CF38`).

use std::sync::Arc;

use glam::{Mat4, Vec3};
use ssx3_formats::world::collision::SphereTree;

/// A tree placed in the world.
#[derive(Debug, Clone)]
pub struct Placed {
    pub tree: Arc<SphereTree>,
    /// Its object's space to world, the instance's scale in.
    pub matrix: Mat4,
}

/// A contact: where, the unit normal pushing the tree's other party out,
/// and how deep.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TreeHit {
    pub point: Vec3,
    pub normal: Vec3,
    pub depth: f32,
}

impl Placed {
    fn scale(&self) -> f32 {
        self.matrix.x_axis.truncate().length()
    }

    pub fn centre(&self) -> Vec3 {
        self.matrix.transform_point3(Vec3::from(self.tree.centre))
    }

    /// The root sphere's radius here.
    pub fn radius(&self) -> f32 {
        self.tree.levels[0].radius * self.scale()
    }

    /// Corner `i` of the cube round a node, turned and scaled (the runtime
    /// object's octant vectors, `+0x00`–`+0x70`): bit 2 x, bit 1 y, bit 0 z,
    /// a clear bit −1.
    fn corner(&self, i: usize) -> Vec3 {
        let s = |bit: usize| if i >> bit & 1 != 0 { 1.0 } else { -1.0 };
        self.matrix.transform_vector3(Vec3::new(s(2), s(1), s(0)))
    }

    /// Node `node`'s children at level `level + 1`: centre and number.
    fn children(&self, centre: Vec3, level: usize, node: usize) -> impl Iterator<Item = (Vec3, usize)> + '_ {
        let t = &*self.tree;
        let mask = t.masks[node];
        let (offset, stride) = (t.levels[level + 1].offset, t.levels[level].stride as usize);
        (0..8).filter(move |i| mask >> i & 1 != 0).map(move |i| (centre + self.corner(i) * offset, node + (i + 1) * stride))
    }

    /// A sphere's contact with the tree (`spheretree_node_test`): down
    /// through the nodes it overlaps, child by child, the first leaf it
    /// overlaps; the normal from that leaf's centre to the sphere's, the
    /// depth the radii's sum less the distance.
    pub fn sphere_contact(&self, centre: Vec3, radius: f32) -> Option<TreeHit> {
        self.node_contact(self.centre(), 0, 0, centre, radius)
    }

    fn node_contact(&self, at: Vec3, level: usize, node: usize, p: Vec3, r: f32) -> Option<TreeHit> {
        let t = &*self.tree;
        let rad = t.levels[level].radius * self.scale();
        let d = p.distance(at);
        if d >= rad + r {
            return None;
        }
        if level + 1 >= t.levels.len() || t.masks[node] == 0 {
            let normal = if d > 1e-4 { (p - at) / d } else { Vec3::Z };
            return Some(TreeHit { point: at + normal * rad, normal, depth: rad + r - d });
        }
        self.children(at, level, node).find_map(|(c, k)| self.node_contact(c, level + 1, k, p, r))
    }

    /// The tree against triangle `abc` whose face normal is `n` (`0x32C540`
    /// → `0x32CF38`): one-sided at the root (a tree behind the plane
    /// misses), down through the nodes that reach the plane nearer than the
    /// best so far and whose foot on the plane is inside the triangle (or,
    /// for nodes that aren't leaves and are 20 cm or more round, that
    /// reach an edge). A leaf is a node with no children, or at level 3.
    /// The deepest leaf wins: the normal is the triangle's, the point the
    /// leaf's foot, the depth its radius less its height above the plane.
    /// Each node's children are visited in the order `collobj_order_children`
    /// gives against `n` (which, the deepest leaf winning by a strict
    /// comparison, settles ties).
    pub fn triangle_contact(&self, a: Vec3, b: Vec3, c: Vec3, n: Vec3) -> Option<TreeHit> {
        let mut best = (0.0, None);
        let order = self.order_children(n);
        self.node_triangle(self.centre(), 0, 0, [a, b, c], n, &order, &mut best);
        best.1
    }

    /// The children's order against `dir` (`collobj_order_children`,
    /// `0x32D608`): keys −1000 × (corner · dir), by VU0 and truncated, for
    /// corners 0–3, their negations for 7 − i; sorted largest first by
    /// `shell_sort_desc` (`0x32D508`, gaps 4 and 1 of Knuth's 1, 4, 13 …
    /// at `0x44AB98`, an insertion moving past only smaller keys), so the
    /// corners reaching furthest against `dir` come first.
    fn order_children(&self, dir: Vec3) -> [usize; 8] {
        use crate::fpu::{add, mul};
        let d = Vec3::new(mul(dir.x, -1000.0), mul(dir.y, -1000.0), mul(dir.z, -1000.0));
        let mut keys = [0i32; 8];
        let mut order = [0usize; 8];
        for i in 0..4 {
            let c = self.corner(i);
            let k = add(add(mul(c.x, d.x), mul(c.y, d.y)), mul(c.z, d.z)) as i32;
            (keys[i], keys[7 - i], order[i], order[7 - i]) = (k, k.wrapping_neg(), i, 7 - i);
        }
        for gap in [4, 1] {
            for i in gap..8 {
                let (k, o) = (keys[i], order[i]);
                let mut j = i;
                while j >= gap && keys[j - gap] < k {
                    (keys[j], order[j]) = (keys[j - gap], order[j - gap]);
                    j -= gap;
                }
                (keys[j], order[j]) = (k, o);
            }
        }
        order
    }

    #[allow(clippy::too_many_arguments)]
    fn node_triangle(&self, at: Vec3, level: usize, node: usize, tri: [Vec3; 3], n: Vec3, order: &[usize; 8], best: &mut (f32, Option<TreeHit>)) {
        let t = &*self.tree;
        let d = n.dot(at - tri[0]);
        let rad = t.levels[level].radius * self.scale();
        if (level == 0 && d < 0.0) || rad + best.0 <= d {
            return;
        }
        let leaf = level + 1 >= t.levels.len() || level > 2 || t.masks[node] == 0;
        let foot = at - n * d;
        let reaches = inside(tri, foot) || (!leaf && rad >= 20.0 && reaches_edge(at, rad, tri));
        if !reaches {
            return;
        }
        if leaf {
            if d - rad < best.0 {
                *best = (d - rad, Some(TreeHit { point: foot, normal: n, depth: rad - d }));
            }
            return;
        }
        let mask = t.masks[node];
        let (offset, stride) = (t.levels[level + 1].offset, t.levels[level].stride as usize);
        for &i in order.iter().filter(|&&i| mask >> i & 1 != 0) {
            self.node_triangle(at + self.corner(i) * offset, level + 1, node + (i + 1) * stride, tri, n, order, best);
        }
    }
}

/// Whether `p` (on the triangle's plane) lies inside it, by its
/// barycentric coordinates (VU0 microprogram `0xDC`, from `0x32CF08`).
fn inside([a, b, c]: [Vec3; 3], p: Vec3) -> bool {
    let (e1, e2, w) = (b - a, c - a, p - a);
    let n = e1.cross(e2);
    let nn = n.length_squared();
    if nn <= 1e-10 {
        return false;
    }
    let u = w.cross(e2).dot(n) / nn;
    let v = e1.cross(w).dot(n) / nn;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0
}

/// Whether a sphere reaches the triangle's first corner or one of its edges
/// (`0x32CF38`: each edge from its first end, the sphere's nearest crossing
/// of the line no further than the edge's length).
fn reaches_edge(p: Vec3, r: f32, [a, b, c]: [Vec3; 3]) -> bool {
    if (p - a).length_squared() <= r * r {
        return true;
    }
    let edge = |a: Vec3, b: Vec3| {
        let e = b - a;
        let len = e.length();
        let t = (p - a).dot(e) / len;
        let off = (p - a).length_squared() - t * t;
        t >= 0.0 && off <= r * r && t - (r * r - off).sqrt() <= len
    };
    edge(a, b) || edge(a, c) || edge(b, c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::collision::Level;

    /// One level of children: a 100 cm root over two 30 cm children at the
    /// corners (+1, +1, +1) and (−1, −1, −1), 50 cm out along each axis.
    fn tree() -> Arc<SphereTree> {
        let mut masks = vec![0; 9];
        masks[0] = 1 << 7 | 1;
        Arc::new(SphereTree {
            levels: vec![Level { radius: 100.0, offset: 0.0, stride: 1 }, Level { radius: 30.0, offset: 50.0, stride: 8 }],
            masks,
            ..SphereTree::default()
        })
    }

    #[test]
    fn spheres_meet_the_leaves() {
        let p = Placed { tree: tree(), matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, 1000.0)) };
        let leaf = Vec3::new(50.0, 50.0, 1050.0);
        // In the root but between the leaves: no contact.
        assert!(p.sphere_contact(Vec3::new(50.0, -50.0, 1000.0), 10.0).is_none());
        let h = p.sphere_contact(leaf + Vec3::X * 35.0, 15.0).unwrap();
        assert!((h.depth - 10.0).abs() < 1e-3 && (h.normal - Vec3::X).length() < 1e-5, "{h:?}");
        // Twice the size: the children sit twice as far out.
        let p = Placed { tree: tree(), matrix: Mat4::from_scale(Vec3::splat(2.0)) };
        assert!(p.sphere_contact(Vec3::new(-100.0, -100.0, -100.0), 1.0).is_some());
    }

    #[test]
    fn children_against_the_normal_come_first() {
        let p = Placed { tree: tree(), matrix: Mat4::IDENTITY };
        // Up: the corners below (z bit clear) first, each half by the sort.
        assert_eq!(p.order_children(Vec3::Z), [0, 2, 4, 6, 1, 3, 5, 7]);
        assert_eq!(p.order_children(-Vec3::X), [4, 5, 6, 7, 0, 1, 2, 3]);
    }

    #[test]
    fn the_deepest_leaf_meets_a_triangle() {
        let tri = [Vec3::new(-500.0, -500.0, 0.0), Vec3::new(500.0, -500.0, 0.0), Vec3::new(0.0, 500.0, 0.0)];
        // The lower leaf 10 cm into the ground: the root is 70 cm in, but
        // only the leaves count.
        let p = Placed { tree: tree(), matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, 70.0)) };
        let h = p.triangle_contact(tri[0], tri[1], tri[2], Vec3::Z).unwrap();
        assert!((h.depth - 10.0).abs() < 1e-3 && (h.point - Vec3::new(-50.0, -50.0, 0.0)).length() < 1e-3, "{h:?}");
        // Under the plane, the root misses: it's one-sided.
        let p = Placed { tree: tree(), matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, -20.0)) };
        assert!(p.triangle_contact(tri[0], tri[1], tri[2], Vec3::Z).is_none());
        // Off the triangle's side, the leaf's foot is outside it.
        let p = Placed { tree: tree(), matrix: Mat4::from_translation(Vec3::new(2000.0, 0.0, 70.0)) };
        assert!(p.triangle_contact(tri[0], tri[1], tri[2], Vec3::Z).is_none());
    }
}
