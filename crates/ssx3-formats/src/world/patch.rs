//! Terrain patches (`.ssb` blocks of kind 1). Spec: `docs/formats/world.md`.
//!
//! Each patch is a bicubic surface stored as 16 polynomial coefficients (power
//! basis, not Bézier control points): `P(u, v) = Σ c[i][j] · uⁱ · vʲ` for
//! `i, j` in `0..4`, with `u, v` in `[0, 1]`.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "patch";
pub const SIZE: usize = 432;

pub type Vec3 = [f32; 3];

#[derive(Debug, Clone)]
pub struct Patch {
    /// The first 16 bytes, not yet understood.
    pub header: [u32; 4],
    /// Sub-rectangle of the lightmap: `[x, y, width, height]` in UV units.
    pub lightmap_rect: [f32; 4],
    /// Texture coordinates at the four corners, in [`Patch::corners`] order.
    pub uvs: [[f32; 2]; 4],
    /// `coeffs[4 * i + j]` multiplies `uⁱ · vʲ`.
    pub coeffs: [Vec3; 16],
    /// Bounding sphere: centre and radius.
    pub sphere: [f32; 4],
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    /// `P(0,0)`, `P(1,0)`, `P(0,1)`, `P(1,1)`.
    pub corners: [Vec3; 4],
    /// Resource ids of the texture and lightmap blocks; -1 for none.
    pub texture: i16,
    pub lightmap: i16,
    /// The last 12 bytes, not yet understood.
    pub tail: [i16; 6],
    /// Its id word (`0x150`: the location in the low byte, the resource id
    /// above), the patch number a pick's tie goes by (`world_segment_pick`,
    /// the lower first).
    pub id: u32,
    /// The bytes after the id (`+0x154`–`+0x157`): byte `+0x155` and i16
    /// `+0x156`, its location and leaf page, what the draw test streams it
    /// by (`world_patch_cull` `0x22A118`: a negative page is never drawn).
    pub stream: (u8, i16),
}

pub fn parse(data: &[u8]) -> Result<Patch> {
    if data.len() != SIZE {
        return Err(bad(FORMAT, format!("block is {} bytes, expected {SIZE}", data.len())));
    }
    let mut r = Reader::new(data, FORMAT);
    let mut header = [0u32; 4];
    for h in &mut header {
        *h = r.u32_le()?;
    }
    let lightmap_rect = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
    let mut uvs = [[0.0; 2]; 4];
    for uv in &mut uvs {
        *uv = [r.f32_le()?, r.f32_le()?];
    }
    // Stored highest power first: slot k holds coefficient 15 - k.
    let mut coeffs = [[0.0; 3]; 16];
    for k in 0..16 {
        coeffs[15 - k] = vec3(&mut r)?;
        r.f32_le()?; // w, always 1
    }
    let sphere = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
    let id = r.u32_le()?; // track and resource id again
    let stream_bytes = r.array::<4>()?;
    let stream = (stream_bytes[1], i16::from_le_bytes([stream_bytes[2], stream_bytes[3]]));
    let bounds_min = vec3(&mut r)?;
    let bounds_max = vec3(&mut r)?;
    let corners = [vec3(&mut r)?, vec3(&mut r)?, vec3(&mut r)?, vec3(&mut r)?];
    let texture = r.u16_le()? as i16;
    let lightmap = r.u16_le()? as i16;
    let mut tail = [0i16; 6];
    for t in &mut tail {
        *t = r.u16_le()? as i16;
    }
    Ok(Patch { header, lightmap_rect, uvs, coeffs, sphere, bounds_min, bounds_max, corners, texture, lightmap, tail, id, stream })
}

fn vec3(r: &mut Reader) -> Result<Vec3> {
    Ok([r.f32_le()?, r.f32_le()?, r.f32_le()?])
}

impl Patch {
    /// The surface point at `(u, v)`.
    pub fn eval(&self, u: f32, v: f32) -> Vec3 {
        self.sum(|i, j| pow(u, i) * pow(v, j))
    }

    /// The partial derivatives `∂P/∂u` and `∂P/∂v` at `(u, v)`.
    pub fn tangents(&self, u: f32, v: f32) -> (Vec3, Vec3) {
        let du = self.sum(|i, j| if i == 0 { 0.0 } else { i as f32 * pow(u, i - 1) * pow(v, j) });
        let dv = self.sum(|i, j| if j == 0 { 0.0 } else { j as f32 * pow(u, i) * pow(v, j - 1) });
        (du, dv)
    }

    /// The unit normal `∂P/∂u × ∂P/∂v` at `(u, v)` (zero if the patch is degenerate there).
    pub fn normal(&self, u: f32, v: f32) -> Vec3 {
        let (a, b) = self.tangents(u, v);
        let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 0.0 { [n[0] / len, n[1] / len, n[2] / len] } else { [0.0; 3] }
    }

    /// Texture coordinates at `(u, v)`, bilinear between the corner UVs.
    pub fn uv(&self, u: f32, v: f32) -> [f32; 2] {
        let lerp = |a: [f32; 2], b: [f32; 2], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        lerp(lerp(self.uvs[0], self.uvs[1], u), lerp(self.uvs[2], self.uvs[3], u), v)
    }

    /// Lightmap coordinates at `(u, v)`, inside [`Patch::lightmap_rect`]. The
    /// rectangle runs along `v` horizontally and `u` vertically: with that
    /// orientation, neighbouring patches' lightmaps meet with a mean difference
    /// of 3–4 levels along shared edges, against 25–46 for the other seven.
    pub fn lightmap_uv(&self, u: f32, v: f32) -> [f32; 2] {
        let [x, y, w, h] = self.lightmap_rect;
        [x + v * w, y + u * h]
    }

    /// An n × n grid (n of 4, 6 or 8) as the Bézier manager's vertex caches
    /// hold it (`docs/code/render-2.md`, *A patch's grid*), row j (v) by row,
    /// i (u) along each: the positions, texture and lightmap coordinates.
    pub fn cache_grid(&self, n: usize) -> CacheGrid {
        let b = power_table(n);
        let mut positions = Vec::with_capacity(n * n);
        for bj in &b {
            positions.extend(b.iter().map(|bi| self.basis_point(*bi, *bj)));
        }
        // `bezier_cache_texcoords` (`0x373DD8`): s = 1/(n − 1); each row
        // from L to R by p += (R − L)·s, then L += (c₂ − c₀)·s and
        // R += (c₃ − c₁)·s.
        let s = 1.0 / (n - 1) as f32;
        let [c0, c1, c2, c3] = self.uvs;
        let (down_l, down_r) = ([c2[0] - c0[0], c2[1] - c0[1]], [c3[0] - c1[0], c3[1] - c1[1]]);
        let (mut l, mut r) = (c0, c1);
        let mut uvs = Vec::with_capacity(n * n);
        for _ in 0..n {
            let mut p = l;
            for _ in 0..n {
                uvs.push(p);
                p = [p[0] + (r[0] - l[0]) * s, p[1] + (r[1] - l[1]) * s];
            }
            l = [l[0] + down_l[0] * s, l[1] + down_l[1] * s];
            r = [r[0] + down_r[0] * s, r[1] + down_r[1] * s];
        }
        // `bezier_cache_lightmap` (`0x373F80`): x steps by w·s a row, y by
        // h·s along it.
        let [x, y, w, h] = self.lightmap_rect;
        let mut lightmap_uvs = Vec::with_capacity(n * n);
        let mut lx = x;
        for _ in 0..n {
            let mut ly = y;
            for _ in 0..n {
                lightmap_uvs.push([lx, ly]);
                ly += h * s;
            }
            lx += w * s;
        }
        CacheGrid { positions, uvs, lightmap_uvs }
    }

    /// The point at the power bases `bu` and `bv` ((t³, t², t, 1) of a
    /// [`power_table`]) as the vertex caches (`bezier_cache_positions`
    /// `0x373CC0`) and the kind-2 program's routine 1127 sum it: the
    /// coefficient qwords as four groups of four (qword 4r + c multiplies
    /// u^(3−r) v^(3−c)), each group summed at v, then the four at u, the
    /// products added in that order (`MULA`, `MADDA`).
    pub fn basis_point(&self, bu: [f32; 4], bv: [f32; 4]) -> Vec3 {
        let g = |r: usize, c: usize| self.coeffs[4 * (3 - r) + (3 - c)];
        let dot = |q: [Vec3; 4], t: [f32; 4]| -> Vec3 { std::array::from_fn(|x| ((q[0][x] * t[0] + q[1][x] * t[1]) + q[2][x] * t[2]) + q[3][x] * t[3]) };
        let a: [Vec3; 4] = std::array::from_fn(|r| dot([g(r, 0), g(r, 1), g(r, 2), g(r, 3)], bv));
        dot(a, bu)
    }

    fn sum(&self, weight: impl Fn(usize, usize) -> f32) -> Vec3 {
        let mut p = [0.0f32; 3];
        for i in 0..4 {
            for j in 0..4 {
                let w = weight(i, j);
                let c = self.coeffs[4 * i + j];
                p = [p[0] + c[0] * w, p[1] + c[1] * w, p[2] + c[2] * w];
            }
        }
        p
    }
}

/// A patch's n × n grid from the vertex caches ([`Patch::cache_grid`]):
/// vertex (i, j) at `j * n + i`.
#[derive(Debug, Clone)]
pub struct CacheGrid {
    pub positions: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub lightmap_uvs: Vec<[f32; 2]>,
}

/// The power-basis table of an n-vertex line (`bezier_caches_init`
/// `0x3726B8`): t = k × the level's step (`gp−0x2818`…`−0x2810`: 1/3, 1/5,
/// 1/7 as floats), then (t·t·t, t·t, t, 1).
pub fn power_table(n: usize) -> Vec<[f32; 4]> {
    let step = match n {
        4 => 0.333_333_34,
        6 => 0.2,
        _ => 0.142_857_15,
    };
    (0..n)
        .map(|k| {
            let t = k as f32 * step;
            [t * t * t, t * t, t, 1.0]
        })
        .collect()
}

fn pow(x: f32, n: usize) -> f32 {
    (0..n).fold(1.0, |acc, _| acc * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat patch: P(u, v) = (100u, 0, 50v) + offset.
    fn flat() -> Vec<u8> {
        let mut d = vec![0u8; SIZE];
        let put = |d: &mut Vec<u8>, at: usize, v: [f32; 4]| {
            for (k, x) in v.iter().enumerate() {
                d[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
            }
        };
        // Coefficient index c is stored at slot 15 - c, 16 bytes each from 64.
        put(&mut d, 64 + 16 * 15, [1.0, 2.0, 3.0, 1.0]); // c[0][0]
        put(&mut d, 64 + 16 * (15 - 4), [100.0, 0.0, 0.0, 1.0]); // c[1][0], u¹
        put(&mut d, 64 + 16 * (15 - 1), [0.0, 0.0, 50.0, 1.0]); // c[0][1], v¹
        d[416..418].copy_from_slice(&7u16.to_le_bytes());
        d[418..420].copy_from_slice(&0xFFFFu16.to_le_bytes());
        d
    }

    #[test]
    fn evaluates_power_basis() {
        let p = parse(&flat()).unwrap();
        assert_eq!(p.eval(0.0, 0.0), [1.0, 2.0, 3.0]);
        assert_eq!(p.eval(1.0, 0.0), [101.0, 2.0, 3.0]);
        assert_eq!(p.eval(0.5, 1.0), [51.0, 2.0, 53.0]);
        assert_eq!(p.normal(0.3, 0.3), [0.0, -1.0, 0.0]);
        assert_eq!((p.texture, p.lightmap), (7, -1));
    }

    /// On the disc, evaluating the coefficients at the corners reproduces the
    /// stored corner points: the check that pins down the coefficient order.
    #[test]
    fn retail_corners_match() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/WORLDS/BAM.BIG").unwrap().unwrap();
        let first = iso.read_range(&e, 0, 16).unwrap();
        let header = iso.read_range(&e, 0, crate::big::header_len(&first).unwrap()).unwrap();
        let index = crate::big::parse_index(&header).unwrap();
        let m = index.members.iter().find(|m| m.name.ends_with(".ssb")).unwrap();
        // The first 2 MB hold a few thousand patches.
        let data = iso.read_range(&e, m.offset.into(), 2 << 20).unwrap();
        // Cut after the last whole group (chunks are 32 KB; a group ends with CEND).
        let cut = (0..data.len() / 32768).rev().find(|c| &data[c * 32768..c * 32768 + 4] == b"CEND").unwrap() * 32768 + 32768;
        let mut checked = 0;
        for g in crate::world::ssb::groups(&data[..cut]).unwrap() {
            for b in crate::world::ssb::blocks(&g).unwrap().into_iter().filter(|b| b.kind == 1) {
                let p = parse(b.data).unwrap();
                for (k, (u, v)) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].into_iter().enumerate() {
                    let (got, want) = (p.eval(u, v), p.corners[k]);
                    let tol = 0.01 * want.iter().map(|x| x.abs()).fold(1.0, f32::max).sqrt();
                    assert!((0..3).all(|a| (got[a] - want[a]).abs() < tol), "{got:?} vs {want:?}");
                }
                checked += 1;
            }
        }
        assert!(checked > 100, "{checked}");
    }
}
