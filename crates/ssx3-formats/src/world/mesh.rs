//! Tessellates terrain patches into triangle meshes as the game's Bézier
//! manager draws them (`docs/code/render.md`, *Terrain: LOD and the Bézier
//! manager*): each edge of a patch gets 4, 6 or 8 vertices by the distances
//! of its corners from the camera ([`Lod::of`]); a patch whose edges agree
//! is drawn as that grid (the kind-1 program), the others as the 8 × 8
//! grid's inside stitched to each edge's vertices (the kind-2 program).
//! Positions stay in game space (centimetres, Z up); converting is the
//! caller's job.

use super::patch::{CacheGrid, Patch, Vec3, power_table};

/// Triangles of patches, with each vertex's surface point, unit normal
/// (`∂P/∂u × ∂P/∂v`, when asked for), texture and lightmap coordinates.
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub lightmap_uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// The Bézier manager's near and far distances (cm): `+0x33C` and `+0x340`
/// as start-up sets them (`[gp−0x26D4]`, `[gp−0x26D0]`).
pub const LOD_NEAR: f32 = 3000.0;
pub const LOD_FAR: f32 = 15000.0;

/// The vertices along an edge by its level (`0x4A2390`; level 0 never
/// comes up).
const COUNTS: [u8; 4] = [4, 4, 6, 8];

/// How a patch is tessellated: the vertices along each of its edges (4, 6
/// or 8), in the order `patch_lod_submit` (`0x22C400`) packs them: corners
/// 0–1 (`v` = 0), 2–3 (`v` = 1), 0–2 (`u` = 0), 1–3 (`u` = 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Lod(pub [u8; 4]);

impl Lod {
    /// Every edge at 4: the far terrain's.
    pub const COARSEST: Lod = Lod([4; 4]);

    /// The game's choice from the camera's position `eye`
    /// (`patch_lod_begin` `0x22C1A0`, `patch_lod_submit` `0x22C400`): a
    /// line through (2 near², 3) and (2 far², 1), taken at the sum of the
    /// edge's two corners' squared distances, held to 1–3 and truncated,
    /// picks the count. An edge gets 8 only with both ends within about
    /// 30 m, 6 out to a root-mean-square distance of about 108 m.
    pub fn of(patch: &Patch, eye: Vec3) -> Lod {
        Lod::of_at(patch, eye, LOD_NEAR, LOD_FAR)
    }

    /// [`Lod::of`] with the manager's near and far distances `near`, `far`
    /// (cm) in place of start-up's (the setters at vtable `+0x34`, `+0x3C`;
    /// the `far-detail` mod's scaled ones).
    pub fn of_at(patch: &Patch, eye: Vec3, near: f32, far: f32) -> Lod {
        let near2 = near * near + near * near;
        let a = (1.0 - 3.0) / ((far * far + far * far) - near2);
        let b = 3.0 - a * near2;
        let d2 = patch.corners.map(|c| {
            let (x, y, z) = (eye[0] - c[0], eye[1] - c[1], eye[2] - c[2]);
            x * x + y * y + z * z
        });
        let count = |sum: f32| {
            let level = b + a * sum;
            let level = if level >= 1.0 { if level < 3.0 { level } else { 3.0 } } else { 1.0 };
            COUNTS[level as usize]
        };
        Lod([count(d2[0] + d2[1]), count(d2[2] + d2[3]), count(d2[0] + d2[2]), count(d2[1] + d2[3])])
    }

    /// The edges' common count, which puts the patch in that level's list
    /// (`bezier_man_submit` `0x38ACE0`); `None` for the mixed list.
    pub fn uniform(self) -> Option<u8> {
        let [first, rest @ ..] = self.0;
        rest.iter().all(|&n| n == first).then_some(first)
    }

    /// Drawn from the 8 × 8 list or the mixed one, the two the shadow pass
    /// tests (`bezier_patch_shadow_mask` `0x38C558`).
    pub fn takes_shadows(self) -> bool {
        self.uniform().is_none_or(|n| n == 8)
    }

    /// An edge of 8: the 8 × 8 list's patches and the mixed ones marked 2,
    /// which get sparkles (`sparkles_draw_all` `0x38D4B8`).
    pub fn finest(self) -> bool {
        self.0.contains(&8)
    }
}

/// The patches tessellated into one mesh, each at its own [`Lod`]; normals
/// only with `normals`.
pub fn tessellate<'a>(patches: impl IntoIterator<Item = (&'a Patch, Lod)>, normals: bool) -> MeshData {
    let mut m = MeshData::default();
    for (p, lod) in patches {
        tessellate_patch(&mut m, p, lod, normals);
    }
    m
}

/// Appends patch `p` at `lod`: an n × n grid when every edge has n
/// vertices, else the mixed patch.
pub fn tessellate_patch(m: &mut MeshData, p: &Patch, lod: Lod, normals: bool) {
    let mut out = Out { m, p, normals };
    match lod.uniform() {
        Some(n) => out.grid(usize::from(n)),
        None => out.mixed(lod),
    }
}

/// The parameter of vertex `k` of `n` along a grid line: the grids' steps
/// of 1/3, 1/5 and 1/7 (`bezier_man_init` `0x38AA80`; the kind-2
/// program's per-level steps, `[gp−0x28B0]`–`[gp−0x28A8]`).
fn at(k: usize, n: usize) -> f32 {
    k as f32 / (n - 1) as f32
}

struct Out<'a> {
    m: &'a mut MeshData,
    p: &'a Patch,
    normals: bool,
}

impl Out<'_> {
    /// Vertex (i, j) of the patch's n × n vertex cache (`grid`), its
    /// normal at (u, v) = (i, j) / (n − 1).
    fn cached(&mut self, grid: &CacheGrid, n: usize, i: usize, j: usize) -> u32 {
        let k = self.m.positions.len() as u32;
        let c = j * n + i;
        self.m.positions.push(grid.positions[c]);
        if self.normals {
            self.m.normals.push(self.p.normal(at(i, n), at(j, n)));
        }
        self.m.uvs.push(grid.uvs[c]);
        self.m.lightmap_uvs.push(grid.lightmap_uvs[c]);
        k
    }

    /// A GS triangle strip: each vertex after the second makes a triangle
    /// with the two before it. Every other one is turned round so that all
    /// wind the same way (the GS and the port's materials cull none).
    fn strip(&mut self, s: &[u32]) {
        for (k, t) in s.windows(3).enumerate() {
            let tri = if k % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] };
            self.m.indices.extend_from_slice(&tri);
        }
    }

    /// An n × n grid (the kind-1 program's routine 621): its vertices row
    /// by row (vertex (i, j) at u = i / (n − 1), v = j / (n − 1)) as the
    /// vertex caches hold them ([`Patch::cache_grid`]), then a strip per row
    /// pair, (i, j) and (i, j + 1) alternating, so each quad is cut from
    /// (i, j + 1) to (i + 1, j).
    fn grid(&mut self, n: usize) {
        let base = self.m.positions.len() as u32;
        let grid = self.p.cache_grid(n);
        for j in 0..n {
            for i in 0..n {
                self.cached(&grid, n, i, j);
            }
        }
        let n32 = n as u32;
        for j in 0..n32 - 1 {
            let s: Vec<u32> = (0..n32).flat_map(|i| [base + j * n32 + i, base + (j + 1) * n32 + i]).collect();
            self.strip(&s);
        }
    }

    /// A patch whose edges differ (`0x38C970`, the kind-2 program's pairs
    /// 308 and 327, routine 434), drawn from the 8 × 8 block the program
    /// builds over the vertex cache's ([`Block::mixed`]): the inside, its
    /// rows and columns 1–6, as strips (routine 1232), and between it and
    /// each edge's n vertices (the block's from the edge's first corner
    /// on), a strip stitching the two (routine 1403). The program draws
    /// the inside's first three strips and the stitches of edges 0–2 and
    /// 2–3, then the last two strips and edges 1–3 and 0–1.
    fn mixed(&mut self, lod: Lod) {
        const N: usize = 8;
        let block = Block::mixed(self.p, lod);
        let mut made = [None; N * N];
        let mut slot = |out: &mut Self, c: usize| -> u32 {
            *made[c].get_or_insert_with(|| {
                let k = out.m.positions.len() as u32;
                out.m.positions.push(block.positions[c]);
                if out.normals {
                    let (u, v) = block.params[c];
                    out.m.normals.push(out.p.normal(u, v));
                }
                out.m.uvs.push(block.uvs[c]);
                out.m.lightmap_uvs.push(block.lightmap_uvs[c]);
                k
            })
        };
        for j in 1..N - 1 {
            for i in 1..N - 1 {
                slot(self, j * N + i);
            }
        }
        // Each edge in the order of `Lod`: its first corner's slot and its
        // stride, and the inside's line beside it.
        let edges = [(0, 1, 9, 1), (56, 1, 49, 1), (0, N, 9, N), (7, N, 14, N)];
        let mut outer: [Vec<u32>; 4] = Default::default();
        let mut inner: [Vec<u32>; 4] = Default::default();
        for (e, &(first, stride, line, step)) in edges.iter().enumerate() {
            outer[e] = (0..usize::from(lod.0[e])).map(|k| slot(self, first + k * stride)).collect();
            inner[e] = (0..N - 2).map(|k| slot(self, line + k * step)).collect();
        }
        let inside = |i: usize, j: usize| inner_of(&inner, i, j);
        let rows = |out: &mut Self, rows: std::ops::Range<usize>| {
            for j in rows {
                let s: Vec<u32> = (1..N - 1).flat_map(|i| [inside(i, j), inside(i, j + 1)]).collect();
                out.strip(&s);
            }
        };
        rows(self, 1..4);
        self.stitch(&inner[2], &outer[2]);
        self.stitch(&inner[1], &outer[1]);
        rows(self, 4..N - 2);
        self.stitch(&inner[3], &outer[3]);
        self.stitch(&inner[0], &outer[0]);
    }

    /// The strip between the inside's line and an edge's vertices (routine
    /// 1403): the longer list leads (the edge's when they are as long), a
    /// vertex of each in turn as far as the shorter goes, then the rest of
    /// the longer (two: the lists are 6 against 4, 6 or 8).
    fn stitch(&mut self, inside: &[u32], edge: &[u32]) {
        let (a, b) = if inside.len() > edge.len() { (inside, edge) } else { (edge, inside) };
        let mut s: Vec<u32> = b.iter().zip(a).flat_map(|(&b, &a)| [a, b]).collect();
        s.extend_from_slice(&a[b.len()..]);
        self.strip(&s);
    }
}

/// The kind-2 program's 8 × 8 block of a mixed patch (`docs/code/render.md`,
/// *A mixed patch*): vertex (i, j) at `j * 8 + i`, with the (u, v) its
/// normal is taken at.
struct Block {
    positions: Vec<Vec3>,
    uvs: Vec<[f32; 2]>,
    lightmap_uvs: Vec<[f32; 2]>,
    params: Vec<(f32, f32)>,
}

impl Block {
    /// The 8 × 8 vertex cache, then for each edge of fewer than 8 (in the
    /// order z, y, w, x) routine 1127: the points k = 1 … n − 1 along it
    /// through the n-vertex power table, over the block's vertices 1 …
    /// n − 1 from its first corner; then routine 1207 over the texture
    /// coordinates and again (routine 621) over the lightmap's.
    fn mixed(p: &Patch, lod: Lod) -> Block {
        const N: usize = 8;
        let grid = p.cache_grid(N);
        let mut positions = grid.positions;
        let mut params: Vec<(f32, f32)> = (0..N * N).map(|c| (at(c % N, N), at(c / N, N))).collect();
        let [x, y, z, w] = lod.0.map(usize::from);
        // (count, first slot, stride, the u and v table entries of point k).
        let edges: [(usize, usize, usize, TableEntries); 4] =
            [(z, 0, N, |k, _| (0, k)), (y, 56, 1, |k, n| (k, n - 1)), (w, 7, N, |k, n| (n - 1, k)), (x, 0, 1, |k, _| (k, 0))];
        for (n, first, stride, entries) in edges {
            if n >= N {
                continue;
            }
            let b = power_table(n);
            for k in 1..n {
                let (i, j) = entries(k, n);
                positions[first + k * stride] = p.basis_point(b[i], b[j]);
                params[first + k * stride] = (at(i, n), at(j, n));
            }
        }
        let s = [z, y, w, x].map(step);
        let (mut uvs, mut lightmap_uvs) = (grid.uvs, grid.lightmap_uvs);
        edge_coords(&mut uvs, s);
        edge_coords(&mut lightmap_uvs, s);
        Block { positions, uvs, lightmap_uvs, params }
    }
}

/// The inside's vertex (i, j) (rows and columns 1–6) from the lines beside
/// edges 0–1 … : made first, row by row, so its index is the first's plus
/// its place.
fn inner_of(inner: &[Vec<u32>; 4], i: usize, j: usize) -> u32 {
    inner[0][0] + ((j - 1) * 6 + i - 1) as u32
}

/// Point k of an edge of n: its u and v power tables' entries.
type TableEntries = fn(usize, usize) -> (usize, usize);

/// The kind-2 program's step along an edge of n (`[gp−0x28B0]`,
/// `[gp−0x28AC]`, `[gp−0x28A8]` at VU 549, 551, 553).
fn step(n: usize) -> f32 {
    match n {
        4 => 0.333_333_34,
        6 => 0.2,
        _ => 0.142_857_15,
    }
}

/// Routine 1207 over an 8 × 8 block of coordinates: from each edge's first
/// corner as the block holds it (0, 56, 7 and 0), the step (far corner −
/// corner) × the edge's `s` (edges z, y, w, x) added five times, written
/// over vertices 1 … 5 along edges 0–56, 56–63, 7–63 and 0–7, whatever
/// their counts.
fn edge_coords(c: &mut [[f32; 2]], s: [f32; 4]) {
    let d = |a: [f32; 2], b: [f32; 2], s: f32| [(b[0] - a[0]) * s, (b[1] - a[1]) * s];
    let (c0, c7, c56, c63) = (c[0], c[7], c[56], c[63]);
    let steps = [d(c0, c56, s[0]), d(c56, c63, s[1]), d(c7, c63, s[2]), d(c0, c7, s[3])];
    let mut p = [c0, c56, c7, c0];
    for k in 1..=5 {
        for (p, d) in p.iter_mut().zip(steps) {
            *p = [p[0] + d[0], p[1] + d[1]];
        }
        (c[8 * k], c[56 + k], c[7 + 8 * k], c[k]) = (p[0], p[1], p[2], p[3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat square patch, 1000 cm a side: P(u, v) = (1000u, 1000v, 0).
    fn square() -> Patch {
        let mut coeffs = [[0.0; 3]; 16];
        coeffs[4] = [1000.0, 0.0, 0.0];
        coeffs[1] = [0.0, 1000.0, 0.0];
        Patch {
            header: [0; 4],
            lightmap_rect: [0.0, 0.0, 1.0, 1.0],
            uvs: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
            coeffs,
            sphere: [500.0, 500.0, 0.0, 708.0],
            bounds_min: [0.0; 3],
            bounds_max: [1000.0, 1000.0, 0.0],
            corners: [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 1000.0, 0.0], [1000.0, 1000.0, 0.0]],
            texture: 0,
            lightmap: 0,
            tail: [0; 6],
            id: 0,
            stream: (0, 0),
        }
    }

    /// The area the triangles cover, which is the patch's whole square only
    /// when they cover it once each, with no gap.
    fn area(m: &MeshData) -> f32 {
        m.indices
            .chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|k| m.positions[k as usize]);
                (((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * 0.5).abs()
            })
            .sum()
    }

    #[test]
    fn levels_follow_the_distances() {
        let p = square();
        // Above the middle, 10 m up: every corner within 30 m.
        assert_eq!(Lod::of(&p, [500.0, 500.0, 1000.0]), Lod([8; 4]));
        // 100 m off along x: the near edge (u = 0) at 6, the rest at 4 or 6.
        let far = Lod::of(&p, [-10_000.0, 500.0, 0.0]);
        assert_eq!(far.0[2], 6);
        assert!(far.uniform().is_none() && far.takes_shadows() && !far.finest());
        assert_eq!(Lod::of(&p, [100_000.0, 0.0, 0.0]), Lod::COARSEST);
    }

    #[test]
    fn grids_cover_the_patch_once() {
        let p = square();
        for n in [4u8, 6, 8] {
            let m = tessellate([(&p, Lod([n; 4]))], true);
            let n = usize::from(n);
            assert_eq!((m.positions.len(), m.indices.len()), (n * n, 6 * (n - 1) * (n - 1)));
            assert!((area(&m) - 1.0e6).abs() < 1.0, "{}", area(&m));
            // The game's cut of the first quad: (0, 1) to (1, 0).
            assert_eq!(&m.indices[..6], &[0, n as u32, 1, 1, n as u32, n as u32 + 1]);
        }
    }

    #[test]
    fn mixed_patches_stitch_each_edge() {
        let p = square();
        for lod in [[4, 6, 8, 8], [8, 6, 8, 6], [6, 4, 4, 8], [4, 4, 6, 6]] {
            let mut m = MeshData::default();
            let mut out = Out { m: &mut m, p: &p, normals: false };
            out.mixed(Lod(lod));
            // Each edge's vertices are the block's from its first corner
            // on: an edge of fewer than 8 ends on a vertex of its own.
            let mut slots: Vec<usize> = [(0, 1), (56, 1), (0, 8), (7, 8)].iter().zip(lod).flat_map(|(&(first, stride), n)| (0..usize::from(n)).map(move |k| first + k * stride)).collect();
            slots.sort_unstable();
            slots.dedup();
            assert_eq!(m.positions.len(), 36 + slots.len());
            assert!((area(&m) - 1.0e6).abs() < 1.0, "{lod:?}: {}", area(&m));
            // An edge's own vertices are its grid's: 1/3, 1/5 or 1/7 apart
            // (with corner 1 too when edge 1–3 starts there).
            let on_edge = m.positions.iter().filter(|q| q[1] == 0.0).count();
            assert_eq!(on_edge, usize::from(lod[0]) + usize::from(lod[0] < 8));
            // All the triangles together: as many as the vertices allow.
            let triangles = m.indices.len() / 3;
            let stitched: usize = lod.iter().map(|&n| 6 + usize::from(n) - 2).sum();
            assert_eq!(triangles, 50 + stitched);
        }
    }
}
