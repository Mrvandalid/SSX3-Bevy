//! Tessellates terrain patches into triangle meshes as the game's Bézier
//! manager draws them (`docs/code/render.md`, *Terrain: LOD and the Bézier
//! manager*): each edge of a patch gets 4, 6 or 8 vertices by the distances
//! of its corners from the camera ([`Lod::of`]); a patch whose edges agree
//! is drawn as that grid (the kind-1 program), the others as the 8 × 8
//! grid's inside stitched to each edge's vertices (the kind-2 program).
//! Positions stay in game space (centimetres, Z up); converting is the
//! caller's job.

use super::patch::{CacheGrid, Patch, Vec3};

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
        let near2 = LOD_NEAR * LOD_NEAR + LOD_NEAR * LOD_NEAR;
        let a = (1.0 - 3.0) / ((LOD_FAR * LOD_FAR + LOD_FAR * LOD_FAR) - near2);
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

/// An edge of a mixed patch: its corners (in [`Patch::corners`] order),
/// its point at a parameter along it, and the inside's line of vertices
/// beside it.
struct Edge {
    from: usize,
    to: usize,
    place: fn(f32) -> (f32, f32),
    inside: [u32; 6],
}

struct Out<'a> {
    m: &'a mut MeshData,
    p: &'a Patch,
    normals: bool,
}

impl Out<'_> {
    /// A vertex at `(u, v)`: every one the game draws is the surface's
    /// point there, its coordinates bilinear between the corners'.
    fn vertex(&mut self, u: f32, v: f32) -> u32 {
        let k = self.m.positions.len() as u32;
        self.m.positions.push(self.p.eval(u, v));
        if self.normals {
            self.m.normals.push(self.p.normal(u, v));
        }
        self.m.uvs.push(self.p.uv(u, v));
        self.m.lightmap_uvs.push(self.p.lightmap_uv(u, v));
        k
    }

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
    /// 308 and 327, routine 434): the 8 × 8 grid's inside, its rows and
    /// columns 1–6, as strips (routine 1232), and between it and each edge's
    /// vertices, the surface's points at k / (n − 1) along it (routine 1127)
    /// with the corners, a strip stitching the two (routine 1403). The
    /// program draws the inside's first three strips and the stitches of
    /// edges 0–2 and 2–3, then the last two strips and edges 1–3 and 0–1.
    fn mixed(&mut self, lod: Lod) {
        const N: usize = 8;
        let inside_base = self.m.positions.len() as u32;
        // The inside from the 8 × 8 vertex cache.
        let grid = self.p.cache_grid(N);
        for j in 1..N - 1 {
            for i in 1..N - 1 {
                self.cached(&grid, N, i, j);
            }
        }
        let inside = |i: usize, j: usize| inside_base + ((j - 1) * (N - 2) + i - 1) as u32;
        // The corners are the cache's, but for a far corner an edge of
        // fewer than 8 writes over (routine 1127, each edge from its first
        // corner): 1 by edge 0–1, 2 by 0–2, 3 by 2–3 or 1–3.
        let [x, y, z, w] = lod.0.map(|n| n < 8);
        let evaluated = [false, x, z, y || w];
        let corners: [u32; 4] = std::array::from_fn(|c| {
            let (i, j) = (c % 2 * (N - 1), c / 2 * (N - 1));
            if evaluated[c] { self.vertex(at(i, N), at(j, N)) } else { self.cached(&grid, N, i, j) }
        });
        // The edges in the order of `Lod`.
        let edges = [
            Edge { from: 0, to: 1, place: |t| (t, 0.0), inside: std::array::from_fn(|k| inside(k + 1, 1)) },
            Edge { from: 2, to: 3, place: |t| (t, 1.0), inside: std::array::from_fn(|k| inside(k + 1, N - 2)) },
            Edge { from: 0, to: 2, place: |t| (0.0, t), inside: std::array::from_fn(|k| inside(1, k + 1)) },
            Edge { from: 1, to: 3, place: |t| (1.0, t), inside: std::array::from_fn(|k| inside(N - 2, k + 1)) },
        ];
        let mut outer: [Vec<u32>; 4] = Default::default();
        for (e, edge) in edges.iter().enumerate() {
            let n = usize::from(lod.0[e]);
            outer[e].push(corners[edge.from]);
            for k in 1..n - 1 {
                let (u, v) = (edge.place)(at(k, n));
                // An edge of 8 keeps the cache's vertices.
                let cell = [(k, 0), (k, N - 1), (0, k), (N - 1, k)][e];
                let v = if n == N { self.cached(&grid, N, cell.0, cell.1) } else { self.vertex(u, v) };
                outer[e].push(v);
            }
            outer[e].push(corners[edge.to]);
        }
        let rows = |out: &mut Self, rows: std::ops::Range<usize>| {
            for j in rows {
                let s: Vec<u32> = (1..N - 1).flat_map(|i| [inside(i, j), inside(i, j + 1)]).collect();
                out.strip(&s);
            }
        };
        rows(self, 1..4);
        self.stitch(&edges[2].inside, &outer[2]);
        self.stitch(&edges[1].inside, &outer[1]);
        rows(self, 4..N - 2);
        self.stitch(&edges[3].inside, &outer[3]);
        self.stitch(&edges[0].inside, &outer[0]);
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
            let inner = lod.iter().map(|&n| usize::from(n) - 2).sum::<usize>();
            assert_eq!(m.positions.len(), 36 + 4 + inner);
            assert!((area(&m) - 1.0e6).abs() < 1.0, "{lod:?}: {}", area(&m));
            // An edge's own vertices are its grid's: 1/3, 1/5 or 1/7 apart.
            let on_edge: Vec<f32> = m.positions.iter().filter(|q| q[1] == 0.0).map(|q| q[0]).collect();
            assert_eq!(on_edge.len(), usize::from(lod[0]));
            // All the triangles together: as many as the vertices allow.
            let triangles = m.indices.len() / 3;
            let stitched: usize = lod.iter().map(|&n| 6 + usize::from(n) - 2).sum();
            assert_eq!(triangles, 50 + stitched);
        }
    }
}
