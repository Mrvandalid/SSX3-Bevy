//! The `smooth-riders` mod (`docs/mods.md`): the riders' (and, with
//! `boards`, the boards') highest-level meshes refined at load by curved
//! PN triangles (Vlachos et al., 2001): each triangle a cubic Bézier patch
//! through its three corners, bent by their normals, cut into `4^level`
//! smaller ones. The corners stay where the game puts them; the new
//! vertices take the corners' UVs, normals and skin weights interpolated.
//!
//! An edge's curve depends only on its two ends' positions and normals,
//! taken in a fixed order, so the triangles on either side of it (in the
//! same mesh, another material's or another part's) meet without a crack.
//! An edge is curved only where that holds and the surface is smooth:
//! shared by exactly two triangles of the rider, both agreeing on the
//! normals at its ends, and folded by no more than the crease angle. Every
//! other edge (the meshes' open boundaries, the parts' joins where their
//! normals differ, the split-normal hard edges, sharp folds) stays the
//! straight line the game draws. UV seams cost nothing: a seam with the
//! same normals on both sides has the same curve on both.
//!
//! A morphing mesh's targets (the hands', the PDA's) are refined with it:
//! a PN patch is linear in its corners' positions (the normals and which
//! edges curve held), so each key's offsets go through the same patch
//! formulas as the positions, and the refined mesh moved by a key's
//! refined offsets is the patch through the moved corners.

use std::collections::HashMap;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the level, the crease angle, the boards.
pub const OPTIONS: [ModOption; 3] = [
    ModOption {
        key: "level",
        label: "Level",
        about: "Each triangle cut into 4 (level 1) or 16 (level 2), on the curved surface through its corners.",
        unit: "",
        kind: OptionKind::Choice(&[1.0, 2.0]),
        default: 1.0,
    },
    ModOption {
        key: "crease",
        label: "Crease angle",
        about: "An edge whose two faces meet at more than this angle stays sharp (180: only the model's own hard edges).",
        unit: "deg",
        kind: OptionKind::Range { min: 20.0, max: 180.0, step: 10.0 },
        default: 60.0,
    },
    ModOption {
        key: "boards",
        label: "Boards too",
        about: "Also smooth the boards' meshes.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
];

/// The mod's settings for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothRiders {
    /// Each triangle into `4^level` (1 or 2).
    pub level: u32,
    /// The crease angle, in degrees.
    pub crease: f32,
    /// The boards smoothed as well.
    pub boards: bool,
}

impl SmoothRiders {
    /// The run's settings, from its options.
    pub fn of(options: &Options) -> SmoothRiders {
        SmoothRiders {
            level: options.get(Mod::SmoothRiders, "level").clamp(1.0, 2.0) as u32,
            crease: options.get(Mod::SmoothRiders, "crease"),
            boards: options.get(Mod::SmoothRiders, "boards") >= 0.5,
        }
    }

    /// The segments each edge is cut into.
    pub fn segments(&self) -> u32 {
        1 << self.level.clamp(1, 2)
    }
}

/// One mesh to refine: triangle lists, the vertices' attributes beside
/// one another. `joints` and `weights` are empty for a mesh without a skin.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tris {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// A morphing mesh's targets: per key, every vertex's offset (in
    /// whatever unit the caller's are; zero for a vertex the key doesn't
    /// move). Empty for a mesh without morphs.
    pub morphs: Vec<Vec<[f32; 3]>>,
}

type V = [f32; 3];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, s: f32) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> Option<V> {
    let l = len(a);
    (l > 1e-12).then(|| mul(a, 1.0 / l))
}

/// A position as the edges are matched by: to a hundredth of a millimetre
/// (the models are in cm), so the parts' joins match.
type Key = [i32; 3];

fn key(p: V) -> Key {
    p.map(|c| (c * 1000.0).round() as i32)
}

/// What the triangles on one edge say about it.
struct Edge {
    faces: u32,
    /// The first triangle's normals at the low and high ends.
    n: [V; 2],
    /// The ends' positions (the first triangle's).
    p: [V; 2],
    /// Every triangle agrees with the first on both ends' normals.
    agree: bool,
    /// The first triangle's face normal, and the least cosine between it
    /// and the others'.
    face: V,
    least: f32,
}

/// An edge's control points: near the low end, near the high end.
type Controls = [V; 2];

/// How an edge curves: by its ends' unit normals (low, high), or straight.
type Shape = Option<[V; 2]>;

/// The control points of the edge from `p0` (the low end) to `p1` shaped
/// by `shape`: PN's (each third of the way bent along its end's normal by
/// the edge's projection on it) or a straight line's thirds. Linear in the
/// ends, so it also takes a morph key's offsets.
fn control_points(p0: V, p1: V, shape: Shape) -> Controls {
    let straight = [mul(add(mul(p0, 2.0), p1), 1.0 / 3.0), mul(add(mul(p1, 2.0), p0), 1.0 / 3.0)];
    match shape {
        Some([n0, n1]) => {
            let w01 = dot(sub(p1, p0), n0);
            let w10 = dot(sub(p0, p1), n1);
            [sub(straight[0], mul(n0, w01 / 3.0)), sub(straight[1], mul(n1, w10 / 3.0))]
        }
        None => straight,
    }
}

/// A triangle's patch point at barycentric (u, w, x) on corners A, B, C
/// from its control net (b210, b120, b021, b012, b102, b201) and centre
/// b111.
#[allow(clippy::too_many_arguments)]
fn patch_point(pa: V, pb: V, pc: V, net: [V; 6], b111: V, u: f32, w: f32, x: f32) -> V {
    let [b210, b120, b021, b012, b102, b201] = net;
    add(
        add(add(mul(pa, u * u * u), mul(pb, w * w * w)), add(mul(pc, x * x * x), mul(b111, 6.0 * u * w * x))),
        add(
            add(mul(b210, 3.0 * u * u * w), mul(b120, 3.0 * u * w * w)),
            add(add(mul(b021, 3.0 * w * w * x), mul(b012, 3.0 * w * x * x)), add(mul(b102, 3.0 * x * x * u), mul(b201, 3.0 * x * u * u))),
        ),
    )
}

/// A control net's centre (b111): the edges' controls' mean pushed half
/// again away from the corners'.
fn patch_centre(pa: V, pb: V, pc: V, net: [V; 6]) -> V {
    let [b210, b120, b021, b012, b102, b201] = net;
    let e = mul(add(add(add(b210, b120), add(b021, b012)), add(b102, b201)), 1.0 / 6.0);
    let v = mul(add(add(pa, pb), pc), 1.0 / 3.0);
    add(e, mul(sub(e, v), 0.5))
}

fn ordered(a: Key, b: Key) -> (Key, Key, bool) {
    if a <= b { (a, b, false) } else { (b, a, true) }
}

/// The cubic Bézier through `p0`, `c0`, `c1`, `p1` at `t`.
fn bezier(p0: V, c0: V, c1: V, p1: V, t: f32) -> V {
    let s = 1.0 - t;
    let (a, b, c, d) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
    add(add(mul(p0, a), mul(c0, b)), add(mul(c1, c), mul(p1, d)))
}

/// Refines `meshes` together (one rider's highest level: every part and
/// material, so their joins are matched), each into its own.
pub fn smooth(meshes: &[Tris], s: &SmoothRiders) -> Vec<Tris> {
    let crease_cos = s.crease.to_radians().cos();
    // The edges of every mesh, by their ends' keys in order.
    let mut edges: HashMap<(Key, Key), Edge> = HashMap::new();
    for m in meshes {
        for t in m.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| i as usize);
            let (pa, pb, pc) = (m.positions[a], m.positions[b], m.positions[c]);
            // The face's normal, turned to the vertices' side (whatever
            // the strip's winding).
            let mut face = cross(sub(pb, pa), sub(pc, pa));
            if dot(face, add(add(m.normals[a], m.normals[b]), m.normals[c])) < 0.0 {
                face = mul(face, -1.0);
            }
            let face = unit(face).unwrap_or([0.0; 3]);
            for (i, j) in [(a, b), (b, c), (c, a)] {
                let (lo, hi, flip) = ordered(key(m.positions[i]), key(m.positions[j]));
                if lo == hi {
                    continue;
                }
                let (ni, nj) = (m.normals[i], m.normals[j]);
                let (n_lo, n_hi) = if flip { (nj, ni) } else { (ni, nj) };
                let (p_lo, p_hi) = if flip { (m.positions[j], m.positions[i]) } else { (m.positions[i], m.positions[j]) };
                match edges.get_mut(&(lo, hi)) {
                    None => {
                        edges.insert((lo, hi), Edge { faces: 1, n: [n_lo, n_hi], p: [p_lo, p_hi], agree: true, face, least: 1.0 });
                    }
                    Some(e) => {
                        e.faces += 1;
                        let same = |x: V, y: V| match (unit(x), unit(y)) {
                            (Some(x), Some(y)) => dot(x, y) > 0.9999 && (len(x) - len(y)).abs() < 1e-3 * len(x).max(1.0),
                            _ => false,
                        };
                        e.agree &= same(e.n[0], n_lo) && same(e.n[1], n_hi);
                        e.least = e.least.min(dot(e.face, face));
                    }
                }
            }
        }
    }
    // Each edge's control points: PN's where it is smooth, a straight
    // line's otherwise; and its shape, for the morph targets' offsets.
    let edges: Edges = edges
        .into_iter()
        .map(|(k, e)| {
            let smooth = e.faces == 2 && e.agree && e.least >= crease_cos;
            let shape = match (smooth, unit(e.n[0]), unit(e.n[1])) {
                (true, Some(n0), Some(n1)) => Some([n0, n1]),
                _ => None,
            };
            (k, (control_points(e.p[0], e.p[1], shape), shape))
        })
        .collect();
    let n = s.segments();
    meshes.iter().map(|m| refine(m, &edges, n)).collect()
}

/// The edges by their ends' keys: their control points and shapes.
type Edges = HashMap<(Key, Key), (Controls, Shape)>;

/// The control points of edge `i` → `j` of `m`, nearest `i` first.
fn controls_of(m: &Tris, edges: &Edges, i: usize, j: usize) -> Controls {
    let (lo, hi, flip) = ordered(key(m.positions[i]), key(m.positions[j]));
    let (pi, pj) = (m.positions[i], m.positions[j]);
    let c = edges.get(&(lo, hi)).map(|e| e.0).unwrap_or([mul(add(mul(pi, 2.0), pj), 1.0 / 3.0), mul(add(mul(pj, 2.0), pi), 1.0 / 3.0)]);
    if flip { [c[1], c[0]] } else { c }
}

/// The same for a morph key's offsets `d`: the edge's shape applied to
/// the offsets at its ends, nearest `i` first.
fn offset_controls_of(m: &Tris, edges: &Edges, d: &[V], i: usize, j: usize) -> Controls {
    let (lo, hi, flip) = ordered(key(m.positions[i]), key(m.positions[j]));
    let shape = edges.get(&(lo, hi)).and_then(|e| e.1);
    let (d_lo, d_hi) = if flip { (d[j], d[i]) } else { (d[i], d[j]) };
    let c = control_points(d_lo, d_hi, shape);
    if flip { [c[1], c[0]] } else { c }
}

/// A triangle's control net (b210, b120, b021, b012, b102, b201).
fn net_of(controls: impl Fn(usize, usize) -> Controls, ia: usize, ib: usize, ic: usize) -> [V; 6] {
    let [b210, b120] = controls(ia, ib);
    let [b021, b012] = controls(ib, ic);
    let [b102, b201] = controls(ic, ia);
    [b210, b120, b021, b012, b102, b201]
}

/// The vertices' attributes blended by `w` (weights summing to 1).
fn blend(m: &Tris, out: &mut Tris, corners: &[(usize, f32)]) {
    let mut normal = [0.0; 3];
    let mut length = 0.0;
    let mut uv = [0.0; 2];
    for &(v, w) in corners {
        normal = add(normal, mul(m.normals[v], w));
        length += len(m.normals[v]) * w;
        uv[0] += m.uvs[v][0] * w;
        uv[1] += m.uvs[v][1] * w;
    }
    // The game's normals keep their lengths (the rider's shader doesn't
    // renormalise): the blend's direction at the corners' blended length.
    let l = len(normal);
    out.normals.push(if l > 1e-12 { mul(normal, length / l) } else { m.normals[corners[0].0] });
    out.uvs.push(uv);
    if !m.joints.is_empty() {
        // The influences of the corners, merged by joint, the four
        // heaviest kept and scaled back to the blended total.
        let mut infl: Vec<(u16, f32)> = Vec::with_capacity(12);
        let mut total = 0.0;
        for &(v, w) in corners {
            for k in 0..4 {
                let wt = m.weights[v][k] * w;
                if wt == 0.0 {
                    continue;
                }
                total += wt;
                match infl.iter_mut().find(|(j, _)| *j == m.joints[v][k]) {
                    Some(e) => e.1 += wt,
                    None => infl.push((m.joints[v][k], wt)),
                }
            }
        }
        infl.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        infl.truncate(4);
        let kept: f32 = infl.iter().map(|x| x.1).sum();
        let scale = if kept > 0.0 { total / kept } else { 1.0 };
        let mut j = [0u16; 4];
        let mut wt = [0f32; 4];
        for (k, &(jj, ww)) in infl.iter().enumerate() {
            j[k] = jj;
            wt[k] = ww * scale;
        }
        if infl.is_empty() {
            j = m.joints[corners[0].0];
            wt = m.weights[corners[0].0];
        }
        out.joints.push(j);
        out.weights.push(wt);
    }
}

fn refine(m: &Tris, controls: &Edges, n: u32) -> Tris {
    let mut out = Tris {
        positions: m.positions.clone(),
        normals: m.normals.clone(),
        uvs: m.uvs.clone(),
        joints: m.joints.clone(),
        weights: m.weights.clone(),
        indices: Vec::with_capacity(m.indices.len() * (n * n) as usize),
        morphs: m.morphs.clone(),
    };
    let nf = n as f32;
    // The new vertices on each edge (by its mesh vertices, lower first),
    // from the lower vertex's end.
    let mut on_edge: HashMap<(u32, u32), u32> = HashMap::new();
    let mut edge_vertices = |out: &mut Tris, a: u32, b: u32| -> u32 {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        *on_edge.entry((lo, hi)).or_insert_with(|| {
            let first = out.positions.len() as u32;
            let (l, h) = (lo as usize, hi as usize);
            // The curve evaluated from the end with the lower key, so
            // both sides of a shared edge compute the same points.
            let (_, _, flip) = ordered(key(m.positions[l]), key(m.positions[h]));
            let (p0, p1) = if flip { (m.positions[h], m.positions[l]) } else { (m.positions[l], m.positions[h]) };
            let [c0, c1] = controls_of(m, controls, if flip { h } else { l }, if flip { l } else { h });
            // Each morph key's offsets along the same curve.
            let (from, to) = if flip { (h, l) } else { (l, h) };
            let keys: Vec<(V, Controls, V)> = m.morphs.iter().map(|d| (d[from], offset_controls_of(m, controls, d, from, to), d[to])).collect();
            for k in 1..n {
                let j = if flip { n - k } else { k };
                out.positions.push(bezier(p0, c0, c1, p1, j as f32 / nf));
                for (key, &(d0, [e0, e1], d1)) in out.morphs.iter_mut().zip(&keys) {
                    key.push(bezier(d0, e0, e1, d1, j as f32 / nf));
                }
                let t = k as f32 / nf;
                blend(m, out, &[(l, 1.0 - t), (h, t)]);
            }
            first
        })
    };
    for t in m.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]];
        let (ia, ib, ic) = (a as usize, b as usize, c as usize);
        let (pa, pb, pc) = (m.positions[ia], m.positions[ib], m.positions[ic]);
        // The triangle's control net (b300 = A, b030 = B, b003 = C).
        let net = net_of(|i, j| controls_of(m, controls, i, j), ia, ib, ic);
        let b111 = patch_centre(pa, pb, pc, net);
        // Each morph key's: its offsets at the corners, its net and centre.
        let keys: Vec<([V; 3], [V; 6], V)> = m
            .morphs
            .iter()
            .map(|d| {
                let net = net_of(|i, j| offset_controls_of(m, controls, d, i, j), ia, ib, ic);
                ([d[ia], d[ib], d[ic]], net, patch_centre(d[ia], d[ib], d[ic], net))
            })
            .collect();
        let ab = edge_vertices(&mut out, a, b);
        let bc = edge_vertices(&mut out, b, c);
        let ca = edge_vertices(&mut out, c, a);
        // A grid point (i, j, k), i + j + k = n, weights i/n on A, j/n on
        // B, k/n on C: its vertex.
        let mut interior: HashMap<(u32, u32), u32> = HashMap::new();
        let mut at = |out: &mut Tris, i: u32, j: u32| -> u32 {
            let k = n - i - j;
            // Edge vertices are stored from their lower mesh vertex.
            let along = |base: u32, from: u32, to: u32, s: u32| if from < to { base + s - 1 } else { base + (n - s) - 1 };
            match (i, j, k) {
                (_, 0, 0) => a,
                (0, _, 0) => b,
                (0, 0, _) => c,
                (_, _, 0) => along(ab, a, b, j),
                (0, _, _) => along(bc, b, c, k),
                (_, 0, _) => along(ca, c, a, i),
                _ => *interior.entry((i, j)).or_insert_with(|| {
                    let (u, w, x) = (i as f32 / nf, j as f32 / nf, k as f32 / nf);
                    out.positions.push(patch_point(pa, pb, pc, net, b111, u, w, x));
                    for (key, &([da, db, dc], net, centre)) in out.morphs.iter_mut().zip(&keys) {
                        key.push(patch_point(da, db, dc, net, centre, u, w, x));
                    }
                    blend(m, out, &[(ia, u), (ib, w), (ic, x)]);
                    out.positions.len() as u32 - 1
                }),
            }
        };
        // The small triangles, wound as the big one: (i+1, j, k), (i,
        // j+1, k), (i, j, k+1) for i + j + k = n − 1, and the turned ones
        // (i, j+1, k+1), (i+1, j, k+1), (i+1, j+1, k) for n − 2.
        for i in 0..n {
            for j in 0..n - i {
                let tri = [at(&mut out, i + 1, j), at(&mut out, i, j + 1), at(&mut out, i, j)];
                out.indices.extend(tri);
                if i + j + 2 <= n {
                    let tri = [at(&mut out, i, j + 1), at(&mut out, i + 1, j), at(&mut out, i + 1, j + 1)];
                    out.indices.extend(tri);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(level: u32) -> SmoothRiders {
        SmoothRiders { level, crease: 60.0, boards: true }
    }

    /// An octahedron, its normals the corners' directions (a sphere's).
    fn octahedron() -> Tris {
        let p = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
        let faces = [[0, 2, 4], [2, 1, 4], [1, 3, 4], [3, 0, 4], [2, 0, 5], [1, 2, 5], [3, 1, 5], [0, 3, 5]];
        Tris {
            positions: p.to_vec(),
            normals: p.to_vec(),
            uvs: vec![[0.0, 0.0]; 6],
            joints: (0..6).map(|i| [i as u16, 0, 0, 0]).collect(),
            weights: vec![[1.0, 0.0, 0.0, 0.0]; 6],
            indices: faces.iter().flatten().copied().collect(),
            morphs: Vec::new(),
        }
    }

    #[test]
    fn the_counts_and_the_corners() {
        for level in [1, 2] {
            let o = octahedron();
            let out = &smooth(std::slice::from_ref(&o), &SmoothRiders { crease: 180.0, ..settings(level) })[0];
            let n = 1usize << level;
            assert_eq!(out.indices.len(), o.indices.len() * n * n);
            // The corners stay; 12 edges × (n − 1) and 8 × the interior's.
            assert_eq!(&out.positions[..6], &o.positions[..]);
            assert_eq!(out.positions.len(), 6 + 12 * (n - 1) + 8 * (n - 1) * (n - 2) / 2);
            assert!(out.indices.iter().all(|&i| (i as usize) < out.positions.len()));
            // Every new vertex bulges out toward the sphere.
            assert!(out.positions[6..].iter().all(|&p| len(p) > 0.6));
            // The weights sum as the corners' did.
            assert!(out.weights.iter().all(|w| (w.iter().sum::<f32>() - 1.0).abs() < 1e-5));
        }
    }

    #[test]
    fn a_morph_target_refines_as_the_moved_corners_would() {
        // The top corner pulled up and out: the refined mesh plus the
        // refined offsets is the refinement of the moved mesh (the normals
        // and every edge's shape held), and the bottom half's offsets
        // stay 0.
        for level in [1, 2] {
            let s = SmoothRiders { crease: 180.0, ..settings(level) };
            let mut o = octahedron();
            let mut d = vec![[0.0; 3]; 6];
            d[4] = [0.1, 0.05, 0.3];
            o.morphs = vec![d.clone()];
            let out = &smooth(std::slice::from_ref(&o), &s)[0];
            let mut moved = octahedron();
            moved.positions[4] = add(moved.positions[4], d[4]);
            let want = &smooth(std::slice::from_ref(&moved), &s)[0];
            assert_eq!(out.morphs[0].len(), out.positions.len());
            for ((p, o), w) in out.positions.iter().zip(&out.morphs[0]).zip(&want.positions) {
                assert!(len(sub(add(*p, *o), *w)) < 1e-5, "{p:?} + {o:?} vs {w:?}");
            }
            assert!(out.positions.iter().zip(&out.morphs[0]).filter(|(p, _)| p[2] < -1e-6).all(|(_, o)| *o == [0.0; 3]));
        }
    }

    #[test]
    fn the_winding_is_kept() {
        let o = octahedron();
        let out = &smooth(std::slice::from_ref(&o), &settings(2))[0];
        for t in out.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| out.positions[i as usize]);
            let face = cross(sub(b, a), sub(c, a));
            assert!(dot(face, add(add(a, b), c)) > 0.0, "a small triangle faces inward");
        }
    }

    #[test]
    fn split_normals_and_open_edges_stay_straight() {
        // Two triangles of a flat square split into two meshes, each
        // side's normals bent away: the shared edge is a hard edge, the
        // rest open boundaries. Every new vertex stays in the plane z = 0.
        let a = Tris { positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], normals: vec![[0.5, 0.0, 1.0]; 3], uvs: vec![[0.0; 2]; 3], indices: vec![0, 1, 2], ..Default::default() };
        let b = Tris { positions: vec![[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], normals: vec![[-0.5, 0.0, 1.0]; 3], uvs: vec![[0.0; 2]; 3], indices: vec![0, 1, 2], ..Default::default() };
        let out = smooth(&[a, b], &settings(2));
        // The interior points of each triangle are curved by the corners'
        // normals, but the edges' points stay on the lines.
        for m in &out {
            for p in &m.positions[3..3 + 3 * 3] {
                assert!(p[2].abs() < 1e-6, "{p:?}");
            }
        }
        // The two meshes' points on their shared edge are the same.
        let on = |m: &Tris| {
            let mut v: Vec<[i32; 3]> = m.positions.iter().filter(|p| (p[0] + p[1] - 1.0).abs() < 1e-6 && p[0] > 1e-6 && p[1] > 1e-6).map(|&p| key(p)).collect();
            v.sort();
            v
        };
        assert_eq!(on(&out[0]), on(&out[1]));
        assert_eq!(on(&out[0]).len(), 3);
    }

    #[test]
    fn a_shared_smooth_edge_matches_from_both_sides() {
        // The octahedron cut into two meshes along its equator: the
        // points the two compute on the equator are the same, bit for bit.
        let o = octahedron();
        let mut top = o.clone();
        top.indices = o.indices[..12].to_vec();
        let mut bottom = o.clone();
        bottom.indices = o.indices[12..].to_vec();
        let out = smooth(&[top, bottom], &SmoothRiders { crease: 180.0, ..settings(2) });
        let equator = |m: &Tris| {
            let mut v: Vec<[u32; 3]> = m.positions[6..].iter().filter(|p| p[2] == 0.0).map(|p| p.map(f32::to_bits)).collect();
            v.sort();
            v
        };
        assert_eq!(equator(&out[0]).len(), 4 * 3);
        assert_eq!(equator(&out[0]), equator(&out[1]));
        // And they are curved: off the octahedron's flat edges.
        assert!(out[0].positions[6..].iter().filter(|p| p[2] == 0.0).all(|p| len(*p) > 0.75));
    }

    #[test]
    fn the_crease_angle_keeps_folds() {
        // The octahedron's faces meet at 109.5°: at a crease of 60° every
        // edge is a fold and stays straight.
        let o = octahedron();
        let out = &smooth(std::slice::from_ref(&o), &settings(2))[0];
        for p in &out.positions[6..] {
            assert!((p.iter().map(|c| c.abs()).sum::<f32>() - 1.0).abs() < 1e-5, "{p:?} off the faces");
        }
    }
}
