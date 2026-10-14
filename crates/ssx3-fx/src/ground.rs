//! The ground colour each rider's effects take (the rider's view record
//! `+0x28`; `docs/code/effects.md`, *The view records*): the lit terrain
//! under the board, sampled from the patch's texture and lightmap the way
//! the GS's two passes combine them (`fx_patch_colour_sample` `0x2ED848`),
//! eased toward each tick (`fx_view_step` `0x2ED1B8`, `0x2ECEF8`); with it
//! the second colour (`+0x38`), the first over the texture, whose
//! brightness picks the rider's light set (`crate::light`).
//!
//! Colours here are (A, R, G, B), 0–1, as the record keeps them.

use std::collections::HashMap;

use glam::Vec3;
use ssx3_formats::world::patch::Patch;
use ssx3_formats::world::texture::{self, Texture};

/// The record's colour off a terrain patch (`fx_view_step`'s default):
/// alpha 0, white.
pub const OFF_TERRAIN: [f32; 4] = [0.0, 1.0, 1.0, 1.0];

/// The second colour's target off a terrain patch (`0x4FA540`, copied from
/// `0x4D5290`, which the effects' static set-up `0x2F68B0` fills with 1.0),
/// and both colours' start (`fx_views_init` `0x2ECD70`); in the air both
/// colours' target while the landing isn't sampled (the first's
/// `0x4FA520`, copied from `0x4D5280`, also all 1.0).
pub const WHITE: [f32; 4] = [1.0; 4];

/// How far both colours move toward white a tick in the air with no
/// landing on a patch to look at (gp−0x3974).
const AIR_EASE: f32 = 0.02;

/// The most they move a tick toward what the landing shows (gp−0x3970,
/// gp−0x396C).
const AIR_EASE_MOST: f32 = 0.1;

/// The channel scales the sample is multiplied by (`0x4FA500`, filled from
/// `0x4D5270` by the effects' static set-up `0x2F68B0`): A 1, R 0.55,
/// G 0.535, B 0.55.
const SCALE: [f32; 4] = [1.0, 0.55, 0.535, 0.55];

/// How far the record moves toward a sample each tick (gp−0x3980, 0.9),
/// unless a snap is due.
const EASE: f32 = 0.9;

/// What the sampler needs of a patch.
#[derive(Debug, Clone)]
struct PatchInfo {
    patch: Patch,
}

/// The loaded terrain, for finding the patch under a point and sampling it.
#[derive(Default)]
pub struct Ground {
    patches: Vec<PatchInfo>,
    /// Patches by 10 m cell of their box, and by id (`+0x150`).
    grid: HashMap<(i32, i32), Vec<u32>>,
    by_id: HashMap<u32, usize>,
    /// The texture and lightmap blocks, decoded on first use.
    textures: HashMap<u32, Vec<u8>>,
    lightmaps: HashMap<u32, Vec<u8>>,
    decoded: HashMap<(bool, u32), Option<Texture>>,
}

const CELL: f32 = 1000.0;

fn cell(x: f32, y: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (y / CELL).floor() as i32)
}

impl Ground {
    pub fn new<'a>(patches: impl IntoIterator<Item = &'a Patch>, textures: HashMap<u32, Vec<u8>>, lightmaps: HashMap<u32, Vec<u8>>) -> Self {
        let mut g = Ground { textures, lightmaps, ..Default::default() };
        for p in patches {
            let k = g.patches.len() as u32;
            let (lo, hi) = (cell(p.bounds_min[0], p.bounds_min[1]), cell(p.bounds_max[0], p.bounds_max[1]));
            for x in lo.0..=hi.0 {
                for y in lo.1..=hi.1 {
                    g.grid.entry((x, y)).or_default().push(k);
                }
            }
            g.by_id.insert(p.id, g.patches.len());
            g.patches.push(PatchInfo { patch: p.clone() });
        }
        g
    }

    /// The patch with id `id` (`+0x150`, as the ground probe found it).
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.by_id.get(&id).copied()
    }

    /// The patch whose surface passes within `reach` (cm) of `p`, and its
    /// (u, v) there (the port's `Patch::eval` parameters): the ground the
    /// board stands on when it is terrain (`Rider+0x430`, `+0xAAC`).
    pub fn find(&self, p: Vec3, reach: f32) -> Option<(usize, f32, f32)> {
        let mut best: Option<(usize, f32, f32, f32)> = None;
        for &k in self.grid.get(&cell(p.x, p.y))? {
            let patch = &self.patches[k as usize].patch;
            if p.x < patch.bounds_min[0] - 1.0 || p.x > patch.bounds_max[0] + 1.0 || p.y < patch.bounds_min[1] - 1.0 || p.y > patch.bounds_max[1] + 1.0 {
                continue;
            }
            let Some((u, v)) = solve_uv(patch, p) else { continue };
            let gap = (patch.eval(u, v)[2] - p.z).abs();
            if gap <= reach && best.is_none_or(|b| gap < b.3) {
                best = Some((k as usize, u, v, gap));
            }
        }
        best.map(|(k, u, v, _)| (k, u, v))
    }

    /// Every patch whose box comes within `reach` (cm, across the ground)
    /// of `p`, once each.
    pub fn patches_near(&self, p: Vec3, reach: f32) -> Vec<&Patch> {
        self.indices_near(p, reach).into_iter().map(|k| &self.patches[k].patch).collect()
    }

    /// The same, as indices in the order the patches were given.
    pub fn indices_near(&self, p: Vec3, reach: f32) -> Vec<usize> {
        let (lo, hi) = (cell(p.x - reach, p.y - reach), cell(p.x + reach, p.y + reach));
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for &k in self.grid.get(&(x, y)).into_iter().flatten() {
                    let patch = &self.patches[k as usize].patch;
                    let near = p.x >= patch.bounds_min[0] - reach && p.x <= patch.bounds_max[0] + reach && p.y >= patch.bounds_min[1] - reach && p.y <= patch.bounds_max[1] + reach;
                    if near && seen.insert(k) {
                        out.push(k as usize);
                    }
                }
            }
        }
        out
    }

    /// Patch `k`, in the order they were given.
    pub fn patch(&self, k: usize) -> Option<&Patch> {
        self.patches.get(k).map(|i| &i.patch)
    }

    /// Every patch, in the order they were given.
    pub fn patches(&self) -> impl ExactSizeIterator<Item = &Patch> {
        self.patches.iter().map(|i| &i.patch)
    }

    /// Texture `id`'s block, as the world file holds it.
    pub fn texture_block(&self, id: u32) -> Option<&[u8]> {
        self.textures.get(&id).map(Vec::as_slice)
    }

    /// The texture (decoded on first use) and its block's bytes.
    fn texture(&mut self, lightmap: bool, id: i16) -> Option<(&Texture, &[u8])> {
        let id = u32::try_from(id).ok()?;
        let blocks = if lightmap { &self.lightmaps } else { &self.textures };
        let block = blocks.get(&id);
        let decoded = self.decoded.entry((lightmap, id)).or_insert_with(|| block.and_then(|b| texture::decode_raw(b).ok())).as_ref()?;
        Some((decoded, block?.as_slice()))
    }

    /// `fx_patch_colour_sample` at the patch's (u, v): the lightmap L at its
    /// rectangle and the texture T at its corner coordinates (wrapped), each
    /// channel / 255 as the renderer's sampler gives them (bilinear, [`texel`]); the colour is
    /// (T − L) × 2 L.a, scaled by [`SCALE`], with alpha 0.5, and the second
    /// colour that over T, channel by channel, also with alpha 0.5. The
    /// game's (s, t) on a patch are the port's (v, u). `None` when either
    /// texture is missing.
    pub fn sample(&mut self, k: usize, u: f32, v: f32) -> Option<([f32; 4], [f32; 4])> {
        let patch = self.patches.get(k)?.patch.clone();
        let (s, t) = (v, u);
        let [x, y, w, h] = patch.lightmap_rect;
        let (lt, lb) = self.texture(true, patch.lightmap)?;
        let l = texel(lt, lb, x + w * s.clamp(0.0, 1.0), y + h * t.clamp(0.0, 1.0));
        let uv = patch.uvs;
        let a = uv[0][0] + (uv[2][0] - uv[0][0]) * s;
        let b = uv[0][1] + (uv[1][1] - uv[0][1]) * t;
        let a = a + ((uv[1][0] + (uv[3][0] - uv[1][0]) * s) - a) * t + 1000.0;
        let b = b + ((uv[2][1] + (uv[3][1] - uv[2][1]) * t) - b) * s + 1000.0;
        let (tt, tb) = self.texture(false, patch.texture)?;
        let tex = texel(tt, tb, a - a.trunc(), b - b.trunc());
        let shade = l[0] + l[0];
        let first = [0.5, (tex[1] - l[1]) * SCALE[1] * shade, (tex[2] - l[2]) * SCALE[2] * shade, (tex[3] - l[3]) * SCALE[3] * shade];
        let second = [0.5, ee_div(first[1], tex[1]), ee_div(first[2], tex[2]), ee_div(first[3], tex[3])];
        Some((first, second))
    }

    /// `fx_view_step` (`0x2ED1B8`) in the air (physics mode 1): with a
    /// landing predicted on a patch ([`Landing`]), both colours move toward
    /// white early in the flight and toward the landing's sample late in
    /// it, at most a tenth of the way a tick ([`air_share`]); otherwise a
    /// fiftieth of the way toward white. A patch that isn't a loaded
    /// terrain patch, or whose textures are missing, samples as white
    /// (`fx_patch_colour_sample` writes nothing).
    pub fn air_step(&mut self, colour: &mut GroundColour, landing: Option<Landing>) {
        let white = (WHITE, WHITE);
        let (share, target) = match landing {
            None => (AIR_EASE, white),
            Some(l) => {
                let (sample, share) = air_share(l.time, l.now);
                let target = if sample { l.patch.and_then(|(k, u, v)| self.sample(k, u, v)).unwrap_or(white) } else { white };
                (share, target)
            }
        };
        colour.lerp(share, target);
    }
}

/// The landing as `fx_view_step` reads it in the air from the rider's
/// predictor (`Rider+0x788`), when it has found one (status 1 or 3, `+0xAC`)
/// on a terrain patch (`+0x30`, not −1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Landing {
    /// The landing's time (`+0x98`) and the time now (`+0xA0`), both from
    /// the flight's start (s).
    pub time: f32,
    pub now: f32,
    /// The patch the search's segment met (its index in [`Ground`]) and
    /// the (u, v) of the hit there (`+0x34`, `+0x38`: the game's (s, t), the
    /// centre of the grid cell the query's flat triangle lies in, the
    /// predictor's query not being refined); `None` when the id names no
    /// patch here.
    pub patch: Option<(usize, f32, f32)>,
}

/// `fx_view_step`'s share in the air, with the landing `time` s from the
/// flight's start and `now` s into it: the last stretch w = min(max(time
/// / 2, 2), time); before it (more than w left) the colours move toward
/// white by the share of the flight before it gone, after it they move
/// toward the landing's sample (true) by the share of it gone (all the way
/// if it is empty); each held to 0–0.1.
pub fn air_share(time: f32, now: f32) -> (bool, f32) {
    let left = time - now;
    let w = (time * 0.5).max(2.0).min(time);
    let held = |f: f32| if 0.0 <= f { f.min(AIR_EASE_MOST) } else { 0.0 };
    if w < left {
        (false, held(((time - w) - (left - w)) / (time - w)))
    } else if 0.0 < w {
        (true, held((w - left) / w))
    } else {
        (true, 1.0)
    }
}

/// The EE FPU's division: by zero it gives the largest float of the
/// quotient's sign rather than an infinity.
fn ee_div(a: f32, b: f32) -> f32 {
    if b == 0.0 {
        if a.is_sign_negative() != b.is_sign_negative() { -f32::MAX } else { f32::MAX }
    } else {
        a / b
    }
}

/// The renderer's texel sampler (`gfx` vtable `+0x1D4`, `0x388540`, read
/// 2026-10-11) at (u, v), as (A, R, G, B) / 255: bilinear over the four
/// texels round the point. Only the fraction of each coordinate counts
/// (u − its truncation, × the width 1 << TW); the corners lie half a texel
/// either side, each held to 0 and the width (or height), and truncated; the
/// weights are the fractions of the lower corner's place, the sum taken
/// (x0, y0), (x0, y1), (x1, y0), (x1, y1) in turn, then × 1/255
/// (`[0x4A0338]`, 0x3B808081). Each corner is read from the texture's
/// memory as the sampler addresses it ([`memory_texel`]), a corner held at
/// the width or the height too.
fn texel(t: &Texture, block: &[u8], u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (t.width as f32, t.height as f32);
    let fx = (u - u.trunc()) * w;
    let fy = (v - v.trunc()) * h;
    let x0 = (fx - 0.5).clamp(0.0, w);
    let x1 = (fx + 0.5).clamp(0.0, w);
    let y0 = (fy - 0.5).clamp(0.0, h);
    let y1 = (fy + 0.5).clamp(0.0, h);
    let at = |x: f32, y: f32| -> [f32; 4] {
        let (x, y) = ((x as i64).clamp(0, i64::from(t.width)) as usize, (y as i64).clamp(0, i64::from(t.height)) as usize);
        let read = memory_texel(block, t.width as usize, x, y);
        let i = (y * t.width as usize + x).min(t.rgba.len() / 4 - 1);
        let p = read.as_ref().map_or(&t.rgba[i * 4..][..4], |c| &c[..]);
        [f32::from(p[3]), f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]
    };
    let (sx, sy) = (x0 - x0.trunc(), y0 - y0.trunc());
    let corners = [(at(x0, y0), (1.0 - sx) * (1.0 - sy)), (at(x0, y1), (1.0 - sx) * sy), (at(x1, y0), sx * (1.0 - sy)), (at(x1, y1), sx * sy)];
    let mut sum = [0.0f32; 4];
    for (c, weight) in corners {
        for (s, c) in sum.iter_mut().zip(c) {
            *s += c * weight;
        }
    }
    sum.map(|s| s * f32::from_bits(0x3B80_8081))
}

/// The texel `gfx_texel_sample` (`0x388540`) reads at (x, y), x up to the
/// width W (1 << TW, the decoded width) and y up to the height, as RGBA
/// bytes, from the block's own bytes: the data at 0x80, a CT32 texture
/// linear, 4 bytes a texel (a corner held at W reads the next row's first
/// texel, one at H past the last row into the next level); PSMT8 (the
/// block's kind 2, the game's format 10) and PSMT4 (kind 1, format 12)
/// through the sampler's own swizzled bit addresses, then the palette at
/// the block's palette record + 0x80, a PSMT8 index's bits 3 and 4 swapped
/// (CSM1). For PSMT8 and the square PSMT4 textures from 32 × 32 those are
/// the GS's addresses (the decoder's texels); for the other PSMT4 ones
/// (32 × 16, 64 × 32, 128 × 64, 16 × 16), uploaded at w/4 × h/2
/// (`tex_upload_levels`), the sampler's formula reads other texels than the
/// GS draws, and so the game's ground colours do. `None` where the address
/// lies past the block (the game reads whatever follows it in memory).
fn memory_texel(block: &[u8], w: usize, x: usize, y: usize) -> Option<[u8; 4]> {
    const DATA: usize = 0x80;
    let byte = |k: usize| block.get(DATA + k).copied();
    let palette = |i: usize| -> Option<[u8; 4]> {
        let next = usize::from(*block.get(1)?) | usize::from(*block.get(2)?) << 8 | usize::from(*block.get(3)?) << 16;
        block.get(next + DATA + 4 * i..)?.get(..4)?.try_into().ok()
    };
    match *block.first()? {
        0x05 => block.get(DATA + 4 * (y * w + x)..)?.get(..4)?.try_into().ok(),
        0x02 => {
            let row = ((y >> 6) * 0x20 + ((y & 0x3C) >> 1) + (y & 1)) * w / 2;
            let at = (row + (x >> 7) * 0x40 + ((x & 0x70) >> 1) + ((x & 7) ^ ((y & 2) << 1) ^ (y & 4))) * 0x20 + (x & 8) * 2 + (y & 2) * 4;
            let i = usize::from(byte(at >> 3)?);
            palette((i & 7) | (i & 8) << 1 | (i & 0x10) >> 1 | (i & 0xE0))
        }
        0x01 => {
            let t = (y & 2) * 2;
            let row = ((y >> 7) * 0x20 + ((x & 0x60) >> 2) + ((y & 0xC) >> 1) + (y & 1)) * w / 2;
            let at = (row + (x >> 7) * 0x40 + ((y & 0x70) >> 1) + ((x & 7) ^ t ^ (y & 4))) * 0x20 + (x & 0x18) + t;
            let b = byte(at >> 3)?;
            palette(usize::from(if at & 4 == 0 { b & 0xF } else { b >> 4 }))
        }
        _ => None,
    }
}

/// The (u, v) where the patch passes over `p`'s (x, y): Newton's method on
/// the horizontal gap from the patch's middle; `None` if it doesn't settle
/// inside the patch.
fn solve_uv(patch: &Patch, p: Vec3) -> Option<(f32, f32)> {
    let (mut u, mut v) = (0.5f32, 0.5f32);
    for _ in 0..12 {
        let q = patch.eval(u, v);
        let (du, dv) = patch.tangents(u, v);
        let (ex, ey) = (p.x - q[0], p.y - q[1]);
        let det = du[0] * dv[1] - du[1] * dv[0];
        if det.abs() < 1e-6 {
            return None;
        }
        let su = (ex * dv[1] - ey * dv[0]) / det;
        let sv = (du[0] * ey - du[1] * ex) / det;
        u = (u + su).clamp(-0.5, 1.5);
        v = (v + sv).clamp(-0.5, 1.5);
        if su.abs() < 1e-5 && sv.abs() < 1e-5 {
            break;
        }
    }
    let q = patch.eval(u, v);
    let inside = (-1e-3..=1.0 + 1e-3).contains(&u) && (-1e-3..=1.0 + 1e-3).contains(&v);
    (inside && (q[0] - p.x).abs() < 1.0 && (q[1] - p.y).abs() < 1.0).then_some((u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)))
}

/// A rider's ground colour (the view record's `+0x28`) and second colour
/// (`+0x38`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundColour(pub [f32; 4], pub [f32; 4]);

/// Both start white (`fx_views_init`).
impl Default for GroundColour {
    fn default() -> Self {
        GroundColour(WHITE, WHITE)
    }
}

impl GroundColour {
    /// `0x2ED060`: both toward `target` by `f`, each channel c × (1 − f) +
    /// t × f.
    pub fn lerp(&mut self, f: f32, target: ([f32; 4], [f32; 4])) {
        let keep = 1.0 - f;
        for (colour, target) in [(&mut self.0, target.0), (&mut self.1, target.1)] {
            for (c, t) in colour.iter_mut().zip(target) {
                *c = *c * keep + t * f;
            }
        }
    }

    /// `0x2ECEF8`: both toward `sample` by 0.9, or all the way when `snap`.
    pub fn ease(&mut self, sample: ([f32; 4], [f32; 4]), snap: bool) {
        let f = if snap { 1.0 } else { EASE };
        for (colour, target) in [(&mut self.0, sample.0), (&mut self.1, sample.1)] {
            for (c, s) in colour.iter_mut().zip(target) {
                *c = *c * (1.0 - f) + s * f;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat patch over (0..1000, 0..1000) at height 50.
    fn flat() -> Patch {
        let mut coeffs = [[0.0; 3]; 16];
        coeffs[0] = [0.0, 0.0, 50.0];
        coeffs[4] = [1000.0, 0.0, 0.0]; // u along x
        coeffs[1] = [0.0, 1000.0, 0.0]; // v along y
        let corners = [[0.0, 0.0, 50.0], [1000.0, 0.0, 50.0], [0.0, 1000.0, 50.0], [1000.0, 1000.0, 50.0]];
        Patch {
            header: [0; 4],
            lightmap_rect: [0.0, 0.0, 1.0, 1.0],
            uvs: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
            coeffs,
            sphere: [500.0, 500.0, 50.0, 800.0],
            bounds_min: [0.0, 0.0, 50.0],
            bounds_max: [1000.0, 1000.0, 50.0],
            corners,
            texture: 1,
            lightmap: 2,
            tail: [0; 6],
            id: 0,
            stream: (0, 0),
        }
    }

    /// The sampler's addresses ([`memory_texel`]) read what the decoder's
    /// unswizzling gives for every CT32 and PSMT8 texture and the square
    /// PSMT4 ones from 32 × 32, and other texels for the oblong PSMT4 ones,
    /// over the world's textures of a group of Snow Jam's (skipped without
    /// the extracted data; texels the decoder leaves 0, past a palette's
    /// count, aren't compared).
    #[test]
    fn the_samplers_addresses_against_the_decoded_texels() {
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        let Ok(file) = std::fs::read(root.join("DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb")) else { return };
        let groups = ssx3_formats::world::ssb::groups(&file).unwrap();
        let mut by_shape: std::collections::BTreeMap<(u8, u32, u32), (usize, usize)> = std::collections::BTreeMap::new();
        for g in groups.iter().take(40) {
            for b in ssx3_formats::world::ssb::blocks(g).unwrap() {
                if b.kind != 9 && b.kind != 10 {
                    continue;
                }
                let Ok(t) = texture::decode_raw(b.data) else { continue };
                let w = t.width as usize;
                let e = by_shape.entry((b.data[0], t.width, t.height)).or_default();
                for y in 0..t.height as usize {
                    for x in 0..w {
                        let i = (y * w + x) * 4;
                        let c = &t.rgba[i..i + 4];
                        if c != [0, 0, 0, 0] {
                            if memory_texel(b.data, w, x, y).as_ref().map(|m| &m[..]) == Some(c) { e.0 += 1 } else { e.1 += 1 }
                        }
                    }
                }
            }
        }
        assert!(by_shape.keys().any(|k| k.0 == 2) && by_shape.keys().any(|k| k.0 == 1), "{by_shape:?}");
        for (&(kind, w, h), &(same, other)) in &by_shape {
            let gs = kind != 1 || (w == h && w >= 32);
            assert_eq!(other == 0, gs, "kind {kind} {w}x{h}: {same} the same, {other} not");
        }
    }

    #[test]
    fn the_patch_under_a_point_and_its_parameters() {
        let p = flat();
        let g = Ground::new([&p], HashMap::new(), HashMap::new());
        let (k, u, v) = g.find(Vec3::new(250.0, 750.0, 52.0), 10.0).unwrap();
        assert_eq!(k, 0);
        assert!((u - 0.25).abs() < 1e-4 && (v - 0.75).abs() < 1e-4);
        assert!(g.find(Vec3::new(250.0, 750.0, 90.0), 10.0).is_none());
        assert!(g.find(Vec3::new(-250.0, 750.0, 50.0), 10.0).is_none());
    }

    #[test]
    fn the_colour_eases_by_nine_tenths() {
        let mut c = GroundColour::default();
        c.ease(([0.5, 0.0, 0.0, 0.0], [0.5, 0.0, 0.0, 0.0]), false);
        assert!((c.0[1] - 0.1).abs() < 1e-6 && (c.0[0] - 0.55).abs() < 1e-6);
        assert!((c.1[1] - 0.1).abs() < 1e-6 && (c.1[0] - 0.55).abs() < 1e-6);
        c.ease(([0.5, 0.2, 0.2, 0.2], [0.5, 0.4, 0.4, 0.4]), true);
        assert_eq!((c.0, c.1), ([0.5, 0.2, 0.2, 0.2], [0.5, 0.4, 0.4, 0.4]));
        assert_eq!(ee_div(-1.0, 0.0), -f32::MAX);
    }

    #[test]
    fn in_the_air_the_colour_turns_to_the_landing_late_in_the_flight() {
        let near = |(s, f): (bool, f32), (t, g): (bool, f32)| s == t && (f - g).abs() < 1e-6;
        // A 10 s flight: its last 5 s look at the landing.
        assert!(near(air_share(10.0, 0.0), (false, 0.0)));
        assert!(near(air_share(10.0, 0.25), (false, 0.05)));
        assert!(near(air_share(10.0, 2.0), (false, 0.1)));
        assert!(near(air_share(10.0, 5.2), (true, 0.04)));
        assert!(near(air_share(10.0, 9.0), (true, 0.1)));
        // Short flights look at it all the way; one already over snaps.
        assert!(near(air_share(1.0, 0.0), (true, 0.0)));
        assert!(near(air_share(3.0, 0.5), (false, 0.1)));
        assert!(near(air_share(3.0, 1.1), (true, 0.05)));
        assert!(near(air_share(0.0, 0.0), (true, 1.0)));

        // No landing on a patch: a fiftieth of the way to white.
        let mut g = Ground::default();
        let mut c = GroundColour([0.0; 4], [0.0; 4]);
        g.air_step(&mut c, None);
        assert!(c.0.iter().chain(&c.1).all(|&v| (v - 0.02).abs() < 1e-7));
        // A landing on a patch the ground doesn't hold looks white.
        let mut c = GroundColour([0.0; 4], [0.0; 4]);
        g.air_step(&mut c, Some(Landing { time: 10.0, now: 9.0, patch: None }));
        assert!(c.0.iter().chain(&c.1).all(|&v| (v - 0.1).abs() < 1e-7));
    }
}
