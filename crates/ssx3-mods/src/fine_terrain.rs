//! The `fine-terrain` mod's tessellation (`docs/mods.md`): the game's
//! choice of a patch's grid ([`Lod::of`]) scaled by a detail factor near
//! the camera, each edge on its own, so that two patches sharing an edge
//! agree on it as the game's choice does.
//!
//! An edge whose two corners' root-mean-square distance from the eye is
//! within the fade distance gets `(n − 1) × detail + 1` vertices for the
//! game's `n` (4, 6 or 8): its segments each cut into `detail`, the game's
//! vertices among the finer ones. Farther edges keep the game's `n`; a
//! patch none of whose edges is scaled is the game's own grid
//! ([`is_fine`] is false), tessellated by `ssx3_formats` as without the mod.
//!
//! A finer patch is the same surface sampled more often: each vertex the
//! patch's point at its (u, v), with the texture's and the lightmap's
//! coordinates bilinear between the corners' as the game's grids take them
//! (`Patch::uv`, `Patch::lightmap_uv`), and its normal when asked for. One
//! whose edges agree is an n × n grid cut as the game cuts its grids; one
//! whose edges differ is the largest edge's grid inside, its rows and
//! columns 1 to n − 2, joined to each edge's vertices by a strip that takes
//! them in order along the edge (the game's mixed patch, generalised).

use ssx3_formats::world::mesh::{Lod, MeshData};
use ssx3_formats::world::patch::{Patch, Vec3};

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the detail factor and the fade distance.
pub const OPTIONS: [ModOption; 2] = [
    ModOption {
        key: "detail",
        label: "Detail",
        about: "Each of the game's grid steps cut into this many near the camera (1x: the game's grids).",
        unit: "x",
        kind: OptionKind::Choice(&[1.0, 2.0, 4.0, 8.0]),
        default: 4.0,
    },
    ModOption {
        key: "fade",
        label: "Fade distance",
        about: "Beyond this distance from the camera the terrain is the game's own grids.",
        unit: "m",
        kind: OptionKind::Range { min: 50.0, max: 400.0, step: 25.0 },
        default: 100.0,
    },
];

/// The mod's settings for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FineTerrain {
    /// Each game grid step cut into this many (1, 2, 4 or 8).
    pub detail: u8,
    /// The distance (cm) within which an edge is cut finer.
    pub fade: f32,
}

impl FineTerrain {
    /// The run's settings, from its options.
    pub fn of(options: &Options) -> FineTerrain {
        FineTerrain { detail: options.get(Mod::FineTerrain, "detail") as u8, fade: options.get(Mod::FineTerrain, "fade") * 100.0 }
    }

    /// How far across the ground (cm) from the eye a patch's box may lie
    /// and still have an edge cut finer: an edge's root-mean-square
    /// distance is at least its nearer corner's.
    pub fn reach(&self) -> f32 {
        self.fade
    }

    /// The game's choice `game` for patch `p` (`Lod::of` at `eye`), each
    /// edge within the fade distance cut `detail` times finer.
    pub fn lod(&self, p: &Patch, game: Lod, eye: Vec3) -> Lod {
        if self.detail <= 1 {
            return game;
        }
        let d2 = p.corners.map(|c| {
            let (x, y, z) = (eye[0] - c[0], eye[1] - c[1], eye[2] - c[2]);
            x * x + y * y + z * z
        });
        let limit = 2.0 * self.fade * self.fade;
        let ends = [(0, 1), (2, 3), (0, 2), (1, 3)];
        let mut out = game;
        for (e, (a, b)) in ends.into_iter().enumerate() {
            if d2[a] + d2[b] <= limit {
                out.0[e] = (game.0[e] - 1) * self.detail + 1;
            }
        }
        out
    }
}

/// Whether `lod` has an edge cut finer than the game's (a count other than
/// 4, 6 or 8): tessellated by [`tessellate_patch`], not the game's grids.
pub fn is_fine(lod: Lod) -> bool {
    lod.0.iter().any(|n| !matches!(n, 4 | 6 | 8))
}

/// Appends patch `p` with each edge's vertices as `lod` gives them.
pub fn tessellate_patch(m: &mut MeshData, p: &Patch, lod: Lod, normals: bool) {
    let mut out = Out { m, p, normals };
    match lod.uniform() {
        Some(n) => out.grid(usize::from(n)),
        None => out.mixed(lod),
    }
}

/// The patch's rows at `v`: `a[i]` multiplies `uⁱ`.
fn rows(p: &Patch, v: f32) -> [Vec3; 4] {
    std::array::from_fn(|i| {
        let c = |j: usize| p.coeffs[4 * i + j];
        std::array::from_fn(|x| ((c(3)[x] * v + c(2)[x]) * v + c(1)[x]) * v + c(0)[x])
    })
}

fn along(a: &[Vec3; 4], u: f32) -> Vec3 {
    std::array::from_fn(|x| ((a[3][x] * u + a[2][x]) * u + a[1][x]) * u + a[0][x])
}

fn at(k: usize, n: usize) -> f32 {
    k as f32 / (n - 1) as f32
}

struct Out<'a> {
    m: &'a mut MeshData,
    p: &'a Patch,
    normals: bool,
}

impl Out<'_> {
    /// The vertex at `(u, v)`, its point `along(rows, u)`.
    fn vertex(&mut self, rows: &[Vec3; 4], u: f32, v: f32) -> u32 {
        let k = self.m.positions.len() as u32;
        self.m.positions.push(along(rows, u));
        if self.normals {
            self.m.normals.push(self.p.normal(u, v));
        }
        self.m.uvs.push(self.p.uv(u, v));
        self.m.lightmap_uvs.push(self.p.lightmap_uv(u, v));
        k
    }

    fn point(&mut self, u: f32, v: f32) -> u32 {
        let r = rows(self.p, v);
        self.vertex(&r, u, v)
    }

    /// The quad's two triangles cut from `(i, j + 1)` to `(i + 1, j)`, as
    /// the game's grid strips cut them.
    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        // a (i, j), b (i + 1, j), c (i, j + 1), d (i + 1, j + 1).
        self.m.indices.extend_from_slice(&[a, c, b, b, c, d]);
    }

    /// An n × n grid: vertex (i, j) at u = i / (n − 1), v = j / (n − 1).
    fn grid(&mut self, n: usize) {
        let base = self.m.positions.len() as u32;
        for j in 0..n {
            let v = at(j, n);
            let r = rows(self.p, v);
            for i in 0..n {
                self.vertex(&r, at(i, n), v);
            }
        }
        let n32 = n as u32;
        for j in 0..n32 - 1 {
            for i in 0..n32 - 1 {
                let a = base + j * n32 + i;
                self.quad(a, a + 1, a + n32, a + n32 + 1);
            }
        }
    }

    /// A patch whose edges differ: the inside of the largest edge's grid,
    /// each edge's own vertices, and a strip between each edge and the
    /// inside's line beside it.
    fn mixed(&mut self, lod: Lod) {
        let n = usize::from(*lod.0.iter().max().unwrap_or(&8));
        let base = self.m.positions.len() as u32;
        for j in 1..n - 1 {
            let v = at(j, n);
            let r = rows(self.p, v);
            for i in 1..n - 1 {
                self.vertex(&r, at(i, n), v);
            }
        }
        let side = (n - 2) as u32;
        let inside = |i: usize, j: usize| base + (j as u32 - 1) * side + i as u32 - 1;
        for j in 1..n - 2 {
            for i in 1..n - 2 {
                self.quad(inside(i, j), inside(i + 1, j), inside(i, j + 1), inside(i + 1, j + 1));
            }
        }
        let corners: [u32; 4] = std::array::from_fn(|c| self.point((c % 2) as f32, (c / 2) as f32));
        // The edges in the order of `Lod`: their corners, their point at t
        // along them, the inside's vertex at k along them.
        type Place = fn(f32) -> (f32, f32);
        let edges: [(usize, usize, Place); 4] = [(0, 1, |t| (t, 0.0)), (2, 3, |t| (t, 1.0)), (0, 2, |t| (0.0, t)), (1, 3, |t| (1.0, t))];
        for (e, &(from, to, place)) in edges.iter().enumerate() {
            let count = usize::from(lod.0[e]);
            let mut outer = vec![corners[from]];
            for k in 1..count - 1 {
                let (u, v) = place(at(k, count));
                outer.push(self.point(u, v));
            }
            outer.push(corners[to]);
            let line: Vec<u32> = (1..n - 1)
                .map(|k| match e {
                    0 => inside(k, 1),
                    1 => inside(k, n - 2),
                    2 => inside(1, k),
                    _ => inside(n - 2, k),
                })
                .collect();
            self.zip(&outer, count, &line, n);
        }
    }

    /// The strip between an edge's vertices (`outer`, `count` of them at
    /// k / (count − 1), the corners at the ends) and the inside's line
    /// beside it (`line`, at k / (n − 1) for k from 1): from the corner
    /// and the line's first, each step moving along whichever side's next
    /// vertex comes first.
    fn zip(&mut self, outer: &[u32], count: usize, line: &[u32], n: usize) {
        let (mut i, mut j) = (0, 0);
        while i + 1 < outer.len() || j + 1 < line.len() {
            let edge_first = if i + 1 == outer.len() {
                false
            } else if j + 1 == line.len() {
                true
            } else {
                at(i + 1, count) <= at(j + 2, n)
            };
            if edge_first {
                self.m.indices.extend_from_slice(&[outer[i], line[j], outer[i + 1]]);
                i += 1;
            } else {
                self.m.indices.extend_from_slice(&[outer[i], line[j], line[j + 1]]);
                j += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::mesh;

    /// A curved patch over a 1000 cm square: z = 300 u² − 200 v³ + 50 u v.
    fn bowl() -> Patch {
        let mut coeffs = [[0.0; 3]; 16];
        coeffs[4] = [1000.0, 0.0, 0.0];
        coeffs[1] = [0.0, 1000.0, 0.0];
        coeffs[8][2] = 300.0;
        coeffs[3][2] = -200.0;
        coeffs[5][2] = 50.0;
        let corners = [[0.0, 0.0, 0.0], [1000.0, 0.0, 300.0], [0.0, 1000.0, -200.0], [1000.0, 1000.0, 150.0]];
        Patch {
            header: [0; 4],
            lightmap_rect: [0.25, 0.5, 0.125, 0.0625],
            uvs: [[0.0, 0.0], [2.0, 0.0], [0.0, 3.0], [2.0, 3.0]],
            coeffs,
            sphere: [500.0, 500.0, 0.0, 800.0],
            bounds_min: [0.0, 0.0, -200.0],
            bounds_max: [1000.0, 1000.0, 300.0],
            corners,
            texture: 0,
            lightmap: 0,
            tail: [0; 6],
            id: 0,
            stream: (0, 0),
        }
    }

    /// The triangles' area projected on the ground: the whole square once
    /// when they cover it with no gap and no overlap.
    fn ground_area(m: &MeshData) -> f32 {
        m.indices
            .chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|k| m.positions[k as usize]);
                (((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * 0.5).abs()
            })
            .sum()
    }

    #[test]
    fn detail_scales_only_near_edges() {
        let p = bowl();
        let fine = FineTerrain { detail: 4, fade: 2000.0 };
        let eye = [500.0, 500.0, 1000.0];
        let game = Lod::of(&p, eye);
        assert_eq!(game, Lod([8; 4]));
        assert_eq!(fine.lod(&p, game, eye), Lod([29; 4]));
        // 1x is the game's.
        assert_eq!(FineTerrain { detail: 1, ..fine }.lod(&p, game, eye), game);
        // Beyond the fade: the game's.
        let far = [500.0, 500.0, 100_000.0];
        assert_eq!(fine.lod(&p, Lod::of(&p, far), far), Lod::of(&p, far));
        assert!(!is_fine(Lod::of(&p, far)) && is_fine(Lod([29; 4])));
        // Off one side: the near edge (u = 0) finer, the far one not.
        let side = [-1300.0, 500.0, 0.0];
        let l = fine.lod(&p, Lod([8; 4]), side);
        assert_eq!((l.0[2], l.0[3]), (29, 8));
    }

    #[test]
    fn finer_grids_cover_the_patch_on_its_surface() {
        let p = bowl();
        for lod in [[15; 4], [29, 29, 29, 29], [29, 8, 15, 6], [57, 4, 4, 22], [8, 15, 8, 8]] {
            let mut m = MeshData::default();
            tessellate_patch(&mut m, &p, Lod(lod), true);
            assert!((ground_area(&m) - 1.0e6).abs() < 20.0, "{lod:?}: {}", ground_area(&m));
            assert_eq!(m.normals.len(), m.positions.len());
            // Every vertex on the surface, its coordinates the patch's.
            for (k, q) in m.positions.iter().enumerate() {
                let (u, v) = (q[0] / 1000.0, q[1] / 1000.0);
                let e = p.eval(u, v);
                assert!((e[2] - q[2]).abs() < 0.01, "{lod:?}: {q:?} against {e:?}");
                let (uv, lm) = (p.uv(u, v), p.lightmap_uv(u, v));
                assert!((uv[0] - m.uvs[k][0]).abs() < 1e-5 && (uv[1] - m.uvs[k][1]).abs() < 1e-5);
                assert!((lm[0] - m.lightmap_uvs[k][0]).abs() < 1e-5 && (lm[1] - m.lightmap_uvs[k][1]).abs() < 1e-5);
            }
            // Each edge has its count of vertices.
            let on_edge = m.positions.iter().filter(|q| q[1] == 0.0).count();
            assert_eq!(on_edge, usize::from(lod[0]), "{lod:?}");
        }
    }

    #[test]
    fn a_grid_cuts_its_quads_as_the_games() {
        let p = bowl();
        let (mut fine, game) = (MeshData::default(), mesh::tessellate([(&p, Lod([8; 4]))], false));
        Out { m: &mut fine, p: &p, normals: false }.grid(8);
        // The same vertices in the same order, cut the same way.
        assert_eq!(fine.indices, game.indices);
        for (f, g) in fine.positions.iter().zip(&game.positions) {
            assert!((0..3).all(|x| (f[x] - g[x]).abs() < 0.01), "{f:?} against {g:?}");
        }
    }
}
