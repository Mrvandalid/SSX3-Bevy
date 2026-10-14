//! The `soft-seams` mod (`docs/mods.md`): where two terrain patches with
//! different textures meet, each fades into the other's texture over a band
//! along the edge (and its corners into the diagonal neighbour's), so the
//! seam is a gradient instead of a hard line.
//!
//! **The mapping.** Two patches that meet don't always map their textures
//! alike: across a quarter of the texture changes the neighbour's texture
//! runs at another scale, turned or mirrored (`ssx3-extract world-seams`,
//! `docs/formats/world.md`). With `neighbour_mapping` (the default) the
//! neighbour's texture is sampled with the neighbour's own mapping carried
//! over the patch ([`carry`]: its UVs along the shared edge, continued into
//! the patch at its own rate), so at the edge both sides show both textures
//! at the same coordinates; without it, with the patch's own UVs, which is
//! right only where the two mappings agree. `matching_only` fades only
//! where they agree ([`Fit::Same`]) and keeps the game's hard line
//! elsewhere.
//!
//! This crate finds the neighbours ([`Around::find`], once per world) and
//! makes the shader's table ([`table`], again when an option changes); the
//! game's side (the texture arrays, the shader) is `ssx3-game`'s
//! `soft_seams.rs` and `gs_terrain.wgsl`.
//!
//! **The weights** (a patch's own `(u, v)` in 0..1, `w` the band's width as
//! a fraction of the patch): `f(d) = ½ (1 − smoothstep(0, w, d))` of the
//! distance `d` to the nearer edge across u (`fu`) and across v (`fv`); the
//! patch's own texture takes `(1 − fu)(1 − fv)`, the neighbour across the
//! nearer u edge `fu (1 − fv)`, across the nearer v edge `(1 − fu) fv`, and
//! the diagonal neighbour at that corner `fu fv`. On a shared edge both
//! patches give the same mix (half each side), so the colour is continuous
//! across it; a neighbour left out (none found, a clamped texture, a
//! mapping that doesn't fit the options, or not snow with `snow_only`)
//! gives its weight to the patch's own texture.

use std::collections::HashMap;

use ssx3_formats::world::patch::Patch;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the band's width, which pairs fade, and how the
/// neighbour's texture is mapped.
pub const OPTIONS: [ModOption; 4] = [
    ModOption {
        key: "width",
        label: "Fade width",
        about: "How far into a patch its neighbour's texture fades in, as a share of the patch (50%: to its middle).",
        unit: "%",
        kind: OptionKind::Range { min: 5.0, max: 50.0, step: 5.0 },
        default: 25.0,
    },
    ModOption {
        key: "snow_only",
        label: "Snow only",
        about: "Only snow fades into snow; rock, ice, wood and markings keep their hard edges.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "neighbour_mapping",
        label: "Neighbour's mapping",
        about: "The neighbour's texture at its own scale and angle, carried over the edge; off: at this patch's own UVs (wrong where the two are mapped differently).",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "matching_only",
        label: "Matching edges only",
        about: "Fade only where both patches map their textures alike (same scale and angle, whole repeats apart); elsewhere keep the hard edge.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// The mod's settings for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoftSeams {
    /// The band's width, a fraction of the patch (0.05–0.5).
    pub width: f32,
    /// Only snow meeting snow fades.
    pub snow_only: bool,
    /// The neighbour's texture sampled with its own mapping carried over
    /// ([`carry`]), not with the patch's UVs.
    pub neighbour_mapping: bool,
    /// Only neighbours whose mapping agrees ([`Fit::Same`]) fade.
    pub matching_only: bool,
}

impl SoftSeams {
    /// The run's settings, from its options.
    pub fn of(options: &Options) -> SoftSeams {
        let on = |key| options.get(Mod::SoftSeams, key) != 0.0;
        SoftSeams { width: options.get(Mod::SoftSeams, "width") / 100.0, snow_only: on("snow_only"), neighbour_mapping: on("neighbour_mapping"), matching_only: on("matching_only") }
    }
}

/// A patch's edges as corner pairs, corners in the patch's order P00, P10,
/// P01, P11 (`P_uv`): v = 0, u = 1, v = 1, u = 0.
pub const EDGES: [(usize, usize); 4] = [(0, 1), (1, 3), (2, 3), (0, 2)];

/// The two edges meeting at each corner: the one across u (u = 0 or 1),
/// then the one across v.
const CORNER_EDGES: [(usize, usize); 4] = [(3, 0), (1, 0), (3, 2), (1, 2)];

/// A neighbour: its patch; whether the UVs at the shared corners equal up
/// to whole repeats (the earlier test, which a neighbour mapped at another
/// scale or turned passes when the corners sit on whole numbers); its
/// mapping carried over the patch ([`carry`]: its UVs at the patch's four
/// corners), and how that compares with the patch's own ([`fit`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Neighbour {
    pub patch: u32,
    pub continuous: bool,
    pub carried: Option<Uvs>,
    pub fit: Fit,
}

/// UVs at a patch's four corners (P00, P10, P01, P11), bilinear between.
pub type Uvs = [[f32; 2]; 4];

/// How a neighbour's mapping, carried over a patch, compares with the
/// patch's own ([`fit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fit {
    /// The same mapping, whole repeats apart: one continuous mapping.
    Same,
    /// The same scale and angle, shifted by part of a repeat.
    Offset,
    /// Another scale (by more than 10% along some direction).
    Scale,
    /// Turned (by more than 10°).
    Rotated,
    /// Mirrored.
    Mirrored,
    /// None of these: sheared, or apart only away from the shared corner,
    /// or no mapping to carry (a degenerate patch).
    Other,
}

/// A patch's neighbours: across each edge ([`EDGES`]' order) and at each
/// corner the diagonal one, touching only there.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Around {
    pub edges: [Option<Neighbour>; 4],
    pub corners: [Option<Neighbour>; 4],
}

/// A corner's position, to 2 cm (as `world-seams` matches them).
type Corner = [i64; 3];

fn key(q: [f32; 3]) -> Corner {
    q.map(|x| (x / 2.0).round() as i64)
}

/// Two UVs equal up to whole repeats.
fn wraps(a: [f32; 2], b: [f32; 2]) -> bool {
    a.iter().zip(b).all(|(x, y)| ((x - y) - (x - y).round()).abs() < 0.02)
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> Option<V3> {
    let l = dot(a, a).sqrt();
    (l > 1e-6).then(|| a.map(|x| x / l))
}

/// Neighbour `q`'s mapping carried over patch `p`: `q`'s UVs extended to
/// `p`'s four corners, from the corners they share (`shared`: pairs of `p`'s
/// corner and `q`'s at the same place; two for an edge, one for a diagonal
/// neighbour). A shared corner takes `q`'s UV there; any other corner of `p`
/// is carried from the shared corner next to it (across the edge, or the
/// diagonal's one corner): `p`'s world vector from there is laid onto `q`'s
/// surface and read in `q`'s own linear mapping at that corner (its two
/// edges and their UV changes). For an edge it is unfolded about the edge
/// (its part along the edge kept, its part across turned to point away from
/// `q`, at its own length), so a crease doesn't shorten it; for a diagonal
/// it is projected onto `q`'s plane. Along a shared edge this gives `q`'s
/// UVs between the corners, as `q` draws them; away from it, `q`'s own rate
/// continued into `p`. `None` for a degenerate corner.
pub fn carry(p: &Patch, q: &Patch, shared: &[(usize, usize)]) -> Option<Uvs> {
    let mut out = [[0.0_f32; 2]; 4];
    let mut done = [false; 4];
    // For an edge: its direction, and q's direction away from it.
    let hinge = match shared {
        [(a, ja), (b, jb)] => {
            let t = unit(sub(p.corners[*b], p.corners[*a]))?;
            let e = sub(q.corners[ja ^ (3 ^ (ja ^ jb))], q.corners[*ja]);
            Some((t, unit(sub(e, t.map(|x| x * dot(e, t))))?))
        }
        _ => None,
    };
    for &(i, j) in shared {
        out[i] = q.uvs[j];
        done[i] = true;
    }
    for k in 0..4 {
        if done[k] {
            continue;
        }
        // The shared corner k is carried from: across the edge, or the one.
        let (i, j) = match shared {
            [(a, ja), (b, jb)] => {
                let across = if a ^ b == 1 { 2 } else { 1 };
                if k ^ across == *a { (*a, *ja) } else { (*b, *jb) }
            }
            _ => shared[0],
        };
        let x = sub(p.corners[k], p.corners[i]);
        let y: V3 = match hinge {
            Some((t, n)) => {
                let along = dot(x, t);
                let across = (dot(x, x) - along * along).max(0.0).sqrt();
                std::array::from_fn(|c| along * t[c] - across * n[c])
            }
            None => x,
        };
        let (eu, ev) = (sub(q.corners[j ^ 1], q.corners[j]), sub(q.corners[j ^ 2], q.corners[j]));
        let (a11, a12, a22) = (dot(eu, eu), dot(eu, ev), dot(ev, ev));
        let det = a11 * a22 - a12 * a12;
        if det <= 1e-6 * a11 * a22 || det <= 0.0 {
            return None;
        }
        let (b1, b2) = (dot(eu, y), dot(ev, y));
        let (a, b) = ((a22 * b1 - a12 * b2) / det, (a11 * b2 - a12 * b1) / det);
        let (u0, du, dv) = (q.uvs[j], q.uvs[j ^ 1], q.uvs[j ^ 2]);
        out[k] = std::array::from_fn(|c| u0[c] + a * (du[c] - u0[c]) + b * (dv[c] - u0[c]));
    }
    Some(out)
}

/// How a carried mapping (`carried`, [`carry`]) compares with a patch's own
/// UVs (`own`), from shared corner `i`. [`Fit::Same`] when at every corner
/// the two differ by one whole number of repeats, give or take 0.02 of a
/// repeat and 5% of the patch's UV extent; else, from the two mappings'
/// rates at `i` (`M`, the carried one's over the patch's own: identity when
/// they agree), [`Fit::Mirrored`] when `M` flips, [`Fit::Rotated`] when it
/// turns by more than 10°, [`Fit::Scale`] when it stretches by more than
/// 10%, [`Fit::Offset`] when the rates agree but the shared corners aren't
/// whole repeats apart, [`Fit::Other`] otherwise.
pub fn fit(own: &Uvs, carried: &Uvs, i: usize) -> Fit {
    let d = |k: usize| [carried[k][0] - own[k][0], carried[k][1] - own[k][1]];
    let shift = d(i).map(f32::round);
    let span = (0..4).map(|k| (own[k][0] - own[i][0]).hypot(own[k][1] - own[i][1])).fold(0.0, f32::max);
    let err = (0..4).map(|k| (d(k)[0] - shift[0]).hypot(d(k)[1] - shift[1])).fold(0.0, f32::max);
    if err <= 0.02 + 0.05 * span {
        return Fit::Same;
    }
    // Rates per unit u and v at corner i: columns of J.
    let col = |uv: &Uvs, b: usize| [uv[i ^ b][0] - uv[i][0], uv[i ^ b][1] - uv[i][1]];
    let (pu, pv, nu, nv) = (col(own, 1), col(own, 2), col(carried, 1), col(carried, 2));
    let det_p = pu[0] * pv[1] - pv[0] * pu[1];
    if det_p.abs() < 1e-9 {
        return Fit::Other;
    }
    // M = Jn · Jp⁻¹.
    let inv = [[pv[1] / det_p, -pv[0] / det_p], [-pu[1] / det_p, pu[0] / det_p]];
    let m = [[nu[0] * inv[0][0] + nv[0] * inv[1][0], nu[0] * inv[0][1] + nv[0] * inv[1][1]], [nu[1] * inv[0][0] + nv[1] * inv[1][0], nu[1] * inv[0][1] + nv[1] * inv[1][1]]];
    let det_m = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    if det_m < 0.0 {
        return Fit::Mirrored;
    }
    if (m[1][0] - m[0][1]).atan2(m[0][0] + m[1][1]).abs() > 10_f32.to_radians() {
        return Fit::Rotated;
    }
    // The singular values of M.
    let (e, f, g, h) = ((m[0][0] + m[1][1]) / 2.0, (m[0][0] - m[1][1]) / 2.0, (m[1][0] + m[0][1]) / 2.0, (m[1][0] - m[0][1]) / 2.0);
    let (q, r) = (e.hypot(h), f.hypot(g));
    if (q + r - 1.0).abs() > 0.1 || (q - r - 1.0).abs() > 0.1 {
        return Fit::Scale;
    }
    let off = [d(i)[0] - shift[0], d(i)[1] - shift[1]];
    if off[0].hypot(off[1]) > 0.02 { Fit::Offset } else { Fit::Other }
}

impl Around {
    /// Every patch's neighbours. An edge is shared when exactly two patches
    /// have it (both corners); a corner's diagonal neighbour is found where
    /// four patches meet, the patch's two edges there both shared, and one
    /// patch left over.
    pub fn find(patches: &[&Patch]) -> Vec<Around> {
        let mut by_edge: HashMap<(Corner, Corner), Vec<(u32, usize)>> = HashMap::new();
        let mut by_corner: HashMap<Corner, Vec<(u32, usize)>> = HashMap::new();
        for (i, p) in patches.iter().enumerate() {
            let k = p.corners.map(key);
            for (e, &(a, b)) in EDGES.iter().enumerate() {
                by_edge.entry(if k[a] <= k[b] { (k[a], k[b]) } else { (k[b], k[a]) }).or_default().push((i as u32, e));
            }
            for (c, &kc) in k.iter().enumerate() {
                by_corner.entry(kc).or_default().push((i as u32, c));
            }
        }
        // Patch `j`'s corner at `at`.
        let corner_at = |j: u32, at: [i64; 3]| (0..4).find(|&c| key(patches[j as usize].corners[c]) == at);
        // Neighbour `j` of patch `p` sharing `p`'s corners `cs`.
        let neighbour = |p: &Patch, j: u32, cs: &[usize]| -> Option<Neighbour> {
            let q = patches[j as usize];
            let shared: Vec<(usize, usize)> = cs.iter().map(|&c| corner_at(j, key(p.corners[c])).map(|d| (c, d))).collect::<Option<_>>()?;
            let continuous = shared.iter().all(|&(c, d)| wraps(p.uvs[c], q.uvs[d]));
            let carried = carry(p, q, &shared);
            let fit = carried.map_or(Fit::Other, |n| fit(&p.uvs, &n, cs[0]));
            Some(Neighbour { patch: j, continuous, carried, fit })
        };
        let mut out = vec![Around::default(); patches.len()];
        for list in by_edge.values().filter(|l| l.len() == 2) {
            for (me, other) in [(list[0], list[1]), (list[1], list[0])] {
                if me.0 == other.0 {
                    continue;
                }
                let (a, b) = EDGES[me.1];
                out[me.0 as usize].edges[me.1] = neighbour(patches[me.0 as usize], other.0, &[a, b]);
            }
        }
        for (i, p) in patches.iter().enumerate() {
            for (c, &(eu, ev)) in CORNER_EDGES.iter().enumerate() {
                let at = key(p.corners[c]);
                let (Some(nu), Some(nv)) = (out[i].edges[eu], out[i].edges[ev]) else { continue };
                let list = &by_corner[&at];
                if list.len() != 4 {
                    continue;
                }
                let mut rest = list.iter().filter(|&&(j, _)| j as usize != i && j != nu.patch && j != nv.patch);
                if let (Some(&(j, _)), None) = (rest.next(), rest.next()) {
                    out[i].corners[c] = neighbour(p, j, &[c]);
                }
            }
        }
        out
    }
}

/// Words per patch in [`table`]: the lightmap rectangle (4 floats' bits),
/// then the eight neighbours' layers, two u16 to a word (edges, then
/// corners; [`NONE`] where the patch's own texture stands), then the eight
/// neighbours' carried mappings ([`carry`], 8 floats' bits each: the UVs at
/// the patch's corners P00, P10, P01, P11; zeros where unused).
pub const WORDS: usize = 8 + 8 * 8;

/// The layer of a neighbour left out.
pub const NONE: u16 = 0xFFFF;

/// Words before the patches in [`table`]: on (1 or 0), the width's bits,
/// where the layers' words start (after the patches: the game appends them,
/// two a layer, its K / 16 and its place), and 1 when the neighbours are
/// sampled with their carried mappings (`neighbour_mapping`), 0 with the
/// patch's own UVs.
pub const HEADER: usize = 4;

/// What [`table`] needs to know of a patch's texture.
pub trait Looks {
    /// The texture's layer among the arrays the shader samples, if it has one.
    fn layer(&self, texture: i16) -> Option<u16>;
    /// Whether the texture is snow ([`is_snow`]).
    fn snow(&self, texture: i16) -> bool;
}

/// Whether a patch's texture is clamped (CLAMP_1, header flags 0x08, 0x10):
/// sampled past its edge it would repeat where the game's stops.
fn clamped(p: &Patch) -> bool {
    p.header[3] >> 16 & 0x18 != 0
}

/// The shader's table ([`HEADER`], then [`WORDS`] a patch, as `u32`s): each
/// patch's lightmap rectangle, from which the shader takes the fragment's
/// (u, v) (`Patch::lightmap_uv`: `(x + v·w, y + u·h)`), and the layer of
/// each neighbour that fades into it, with its carried mapping. A
/// neighbour fades in when both have textures, the textures differ,
/// neither is clamped, the neighbour's texture has a layer, (with
/// `snow_only`) both are snow, and its mapping serves: with
/// `neighbour_mapping` a mapping carried over (or, where none could be,
/// as without it), without it the corner UVs equal up to whole repeats
/// (`continuous`, the patch's own UVs then standing for the neighbour's),
/// and with `matching_only` the two
/// mappings agree ([`Fit::Same`]). `on` false gives the header's 0: the
/// shader draws as without the mod.
pub fn table(patches: &[&Patch], around: &[Around], looks: &impl Looks, s: SoftSeams, on: bool) -> Vec<u32> {
    let mut out = vec![0_u32; HEADER + WORDS * patches.len()];
    out[0] = u32::from(on);
    out[1] = s.width.to_bits();
    out[2] = out.len() as u32;
    out[3] = u32::from(s.neighbour_mapping);
    for (i, p) in patches.iter().enumerate() {
        let w = &mut out[HEADER + WORDS * i..HEADER + WORDS * (i + 1)];
        for (word, x) in w.iter_mut().zip(p.lightmap_rect) {
            *word = x.to_bits();
        }
        let usable = |n: Option<Neighbour>| -> Option<(u16, Uvs)> {
            let n = n?;
            let q = patches[n.patch as usize];
            // The patch's own UVs stand for the neighbour's where the corners
            // continue, also with `neighbour_mapping` where none could be
            // carried (a corner collapsed to a point).
            let own = n.continuous.then_some(p.uvs);
            let mapped = if s.neighbour_mapping { n.carried.or(own) } else { own };
            let fades = p.lightmap_rect[2] > 0.0 && p.lightmap_rect[3] > 0.0 && p.texture >= 0 && q.texture >= 0 && q.texture != p.texture && !clamped(p) && !clamped(q) && (!s.matching_only || n.fit == Fit::Same) && (!s.snow_only || (looks.snow(p.texture) && looks.snow(q.texture)));
            Some((looks.layer(q.texture)?, mapped?)).filter(|_| fades)
        };
        let a = around[i];
        let slots: Vec<Option<(u16, Uvs)>> = a.edges.iter().chain(&a.corners).map(|&n| usable(n)).collect();
        let layer = |k: usize| u32::from(slots[k].map_or(NONE, |(l, _)| l));
        for k in 0..4 {
            w[4 + k] = layer(2 * k) | layer(2 * k + 1) << 16;
        }
        for (k, slot) in slots.iter().enumerate() {
            if let (Some((_, uvs)), true) = (slot, s.neighbour_mapping) {
                for (word, x) in w[8 + 8 * k..16 + 8 * k].iter_mut().zip(uvs.as_flattened()) {
                    *word = x.to_bits();
                }
            }
        }
    }
    out
}

/// The textures any patch might fade toward, whatever the options: those
/// across an edge or corner from a patch with another texture, neither
/// clamped, with a mapping to sample them by (continuous or carried). These
/// get layers.
pub fn wanted(patches: &[&Patch], around: &[Around]) -> std::collections::BTreeSet<i16> {
    let mut out = std::collections::BTreeSet::new();
    for (p, a) in patches.iter().zip(around) {
        for n in a.edges.iter().chain(&a.corners).flatten() {
            let q = patches[n.patch as usize];
            if (n.continuous || n.carried.is_some()) && p.texture >= 0 && q.texture >= 0 && q.texture != p.texture && !clamped(p) && !clamped(q) {
                out.insert(q.texture);
            }
        }
    }
    out
}

/// Whether a texture is snow, from its first level's RGBA (the GS's raw
/// values): bright and nearly grey. Its mean colour's lowest channel at
/// least 96 of 255, and its saturation (the channels' spread over the
/// highest) at most 0.25; and at most 0.5% of its pixels coloured (their
/// channels more than 40 apart). The terrain's snow is white to pale blue
/// (the lightmap shades it), with no coloured pixel at all; rock, ice,
/// wood and the fences are darker or coloured, and a mostly white texture
/// with markings (the kickers' orange arrows, `tex/239`, `tex/378`: about
/// 22% coloured) would blend its marks into its neighbours.
pub fn is_snow(rgba: &[u8]) -> bool {
    let n = (rgba.len() / 4).max(1) as f64;
    let mut sum = [0.0_f64; 3];
    let mut coloured = 0usize;
    for px in rgba.chunks_exact(4) {
        for c in 0..3 {
            sum[c] += f64::from(px[c]);
        }
        let (lo, hi) = (px[..3].iter().min().copied().unwrap_or(0), px[..3].iter().max().copied().unwrap_or(0));
        coloured += usize::from(hi - lo > 40);
    }
    if coloured as f64 > 0.005 * n {
        return false;
    }
    let mean = sum.map(|s| s / n);
    let (lo, hi) = (mean.iter().copied().fold(f64::MAX, f64::min), mean.iter().copied().fold(0.0, f64::max));
    lo >= 96.0 && (hi - lo) / hi.max(1.0) <= 0.25
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A flat unit patch at grid square (x, y), 100 cm a side, its UVs the
    /// world position / 100 (one continuous mapping), texture `t`.
    fn square(x: f32, y: f32, t: i16) -> Patch {
        let mut p = zero_patch();
        let c = |dx: f32, dy: f32| [(x + dx) * 100.0, (y + dy) * 100.0, 0.0];
        p.corners = [c(0.0, 0.0), c(1.0, 0.0), c(0.0, 1.0), c(1.0, 1.0)];
        p.uvs = [[x, y], [x + 1.0, y], [x, y + 1.0], [x + 1.0, y + 1.0]];
        p.texture = t;
        p.lightmap_rect = [0.0, 0.0, 0.25, 0.25];
        p
    }

    fn zero_patch() -> Patch {
        ssx3_formats::world::patch::parse(&[0_u8; ssx3_formats::world::patch::SIZE]).expect("a zero patch parses")
    }

    /// The settings as before the mapping options: own UVs, every edge.
    const S: SoftSeams = SoftSeams { width: 0.25, snow_only: true, neighbour_mapping: false, matching_only: false };

    struct All;
    impl Looks for All {
        fn layer(&self, t: i16) -> Option<u16> {
            Some(t as u16)
        }
        fn snow(&self, t: i16) -> bool {
            t != 9
        }
    }

    #[test]
    fn a_grid_finds_edges_and_diagonals() {
        // 3 × 3 squares, the middle one texture 2, the rest 1.
        let ps: Vec<Patch> = (0..9).map(|k| square((k % 3) as f32, (k / 3) as f32, if k == 4 { 2 } else { 1 })).collect();
        let refs: Vec<&Patch> = ps.iter().collect();
        let around = Around::find(&refs);
        let mid = around[4];
        // v = 0: below (1); u = 1: right (5); v = 1: above (7); u = 0: left (3).
        assert_eq!(mid.edges.map(|n| n.map(|n| n.patch)), [Some(1), Some(5), Some(7), Some(3)]);
        // P00 (0), P10 (2), P01 (6), P11 (8).
        assert_eq!(mid.corners.map(|n| n.map(|n| n.patch)), [Some(0), Some(2), Some(6), Some(8)]);
        assert!(mid.edges.iter().chain(&mid.corners).all(|n| n.unwrap().continuous));
        // A corner square has two edges and one diagonal.
        assert_eq!(around[0].edges.iter().flatten().count(), 2);
        assert_eq!(around[0].corners.iter().flatten().count(), 1);
        let t = table(&refs, &around, &All, S, true);
        let mid_words = &t[HEADER + WORDS * 4..HEADER + WORDS * 5];
        assert_eq!(mid_words[4], 1 | 1 << 16);
        assert_eq!(f32::from_bits(t[1]), 0.25);
        // Patch 0 (texture 1): its u = 1 edge's and v = 1 edge's neighbours
        // keep texture 1, its diagonal (P11) is the middle, texture 2.
        let w0 = &t[HEADER..HEADER + WORDS];
        assert_eq!(w0[4], u32::from(NONE) | u32::from(NONE) << 16);
        assert_eq!(w0[7] >> 16, 2);
        assert_eq!(wanted(&refs, &around).into_iter().collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn left_out_neighbours() {
        let mut ps: Vec<Patch> = (0..2).map(|k| square(k as f32, 0.0, k as i16 + 1)).collect();
        let refs: Vec<&Patch> = ps.iter().collect();
        let around = Around::find(&refs);
        let s = S;
        let layer = |t: &[u32]| t[HEADER + 4] >> 16 & 0xFFFF;
        // Square 0's u = 1 edge (the second u16 of the first neighbour word).
        assert_eq!(layer(&table(&refs, &around, &All, s, true)), 2);
        // Not snow, with snow_only.
        ps[1].texture = 9;
        let refs: Vec<&Patch> = ps.iter().collect();
        assert_eq!(layer(&table(&refs, &around, &All, s, true)), u32::from(NONE));
        assert_eq!(layer(&table(&refs, &around, &All, SoftSeams { snow_only: false, ..s }, true)), 9);
        // Clamped.
        ps[1].header[3] = 0x08 << 16;
        let refs: Vec<&Patch> = ps.iter().collect();
        assert_eq!(layer(&table(&refs, &around, &All, SoftSeams { snow_only: false, ..s }, true)), u32::from(NONE));
        // A mapping that jumps: left out with the patch's own UVs, carried
        // over with the neighbour's, left out with matching_only.
        ps[1].header[3] = 0;
        ps[1].uvs[0][0] += 0.5;
        let refs: Vec<&Patch> = ps.iter().collect();
        let around = Around::find(&refs);
        let s = SoftSeams { snow_only: false, ..s };
        assert_eq!(layer(&table(&refs, &around, &All, s, true)), u32::from(NONE));
        let t = table(&refs, &around, &All, SoftSeams { neighbour_mapping: true, ..s }, true);
        assert_eq!((layer(&t), t[3]), (9, 1));
        // Slot 1 (u = 1): square 1's UVs carried to square 0's corners; at
        // the shared corners P10, P11 they are square 1's own.
        let m: Vec<f32> = t[HEADER + 8 + 8..HEADER + 16 + 8].iter().map(|&x| f32::from_bits(x)).collect();
        assert_eq!((m[2], m[3], m[6], m[7]), (1.5, 0.0, 1.0, 1.0));
        assert_eq!(layer(&table(&refs, &around, &All, SoftSeams { neighbour_mapping: true, matching_only: true, ..s }, true)), u32::from(NONE));
        // Off: the header's word 0.
        assert_eq!(table(&refs, &around, &All, s, false)[0], 0);
    }

    /// Square 0 and square 1 beside it (u = 1 edge), square 1's UVs `uvs`.
    fn pair(uvs: Uvs) -> Neighbour {
        let mut ps: Vec<Patch> = (0..2).map(|k| square(k as f32, 0.0, k as i16 + 1)).collect();
        ps[1].uvs = uvs;
        let refs: Vec<&Patch> = ps.iter().collect();
        Around::find(&refs)[0].edges[1].expect("an edge")
    }

    #[test]
    fn carried_mappings() {
        // Continuous.
        let n = pair([[1.0, 0.0], [2.0, 0.0], [1.0, 1.0], [2.0, 1.0]]);
        assert_eq!((n.continuous, n.fit), (true, Fit::Same));
        assert_eq!(n.carried, Some([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]));
        // Whole repeats apart.
        assert_eq!(pair([[5.0, 3.0], [6.0, 3.0], [5.0, 4.0], [6.0, 4.0]]).fit, Fit::Same);
        // Twice the scale: the old test still calls it continuous.
        let n = pair([[2.0, 0.0], [4.0, 0.0], [2.0, 2.0], [4.0, 2.0]]);
        assert_eq!((n.continuous, n.fit), (true, Fit::Scale));
        // Square 1's own rate carried back over square 0: u = 2 per square.
        assert_eq!(n.carried, Some([[0.0, 0.0], [2.0, 0.0], [0.0, 2.0], [2.0, 2.0]]));
        // Turned 90°: u runs along world y, v against world x.
        let n = pair([[0.0, 1.0], [0.0, 0.0], [1.0, 1.0], [1.0, 0.0]]);
        assert_eq!((n.continuous, n.fit), (true, Fit::Rotated));
        assert_eq!(n.carried, Some([[0.0, 2.0], [0.0, 1.0], [1.0, 2.0], [1.0, 1.0]]));
        // Mirrored across the edge.
        let n = pair([[1.0, 0.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        assert_eq!((n.continuous, n.fit), (true, Fit::Mirrored));
        // Shifted by half a repeat.
        assert_eq!(pair([[1.5, 0.0], [2.5, 0.0], [1.5, 1.0], [2.5, 1.0]]).fit, Fit::Offset);
    }

    /// A diagonal neighbour carries its mapping from the one shared corner,
    /// over a crease (square 4 folded up by 90° along x = 100 is not
    /// needed: a flat grid with the diagonal at twice the scale).
    #[test]
    fn diagonal_carried() {
        let mut ps: Vec<Patch> = (0..4).map(|k| square((k % 2) as f32, (k / 2) as f32, 1)).collect();
        ps[3].uvs = [[2.0, 2.0], [4.0, 2.0], [2.0, 4.0], [4.0, 4.0]];
        let refs: Vec<&Patch> = ps.iter().collect();
        let n = Around::find(&refs)[0].corners[3].expect("a diagonal");
        assert_eq!(n.patch, 3);
        assert_eq!(n.carried, Some([[0.0, 0.0], [2.0, 0.0], [0.0, 2.0], [2.0, 2.0]]));
        assert_eq!(n.fit, Fit::Scale);
    }

    /// Across a crease the neighbour's rate is unfolded about the edge: a
    /// neighbour standing up at 90° with the same rate per cm carries as
    /// continuous.
    #[test]
    fn creases_unfold() {
        let mut ps: Vec<Patch> = (0..2).map(|k| square(k as f32, 0.0, k as i16 + 1)).collect();
        // Square 1 turned up: from x = 100 along +z.
        ps[1].corners = [[100.0, 0.0, 0.0], [100.0, 0.0, 100.0], [100.0, 100.0, 0.0], [100.0, 100.0, 100.0]];
        let refs: Vec<&Patch> = ps.iter().collect();
        let n = Around::find(&refs)[0].edges[1].expect("an edge");
        assert_eq!(n.fit, Fit::Same);
        let c = n.carried.expect("carried");
        assert!(c.iter().zip([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5), "{c:?}");
    }

    #[test]
    fn snow() {
        let px = |c: [u8; 4], n: usize| c.repeat(n);
        assert!(is_snow(&px([200, 210, 230, 128], 16)));
        assert!(!is_snow(&px([90, 80, 70, 128], 16)));
        assert!(!is_snow(&px([230, 120, 30, 128], 16)));
        // White with a coloured mark (an arrow on 5% of it): not snow.
        let mut marked = px([230, 230, 235, 128], 100);
        for p in marked.chunks_exact_mut(4).take(5) {
            p.copy_from_slice(&[240, 110, 40, 128]);
        }
        assert!(!is_snow(&marked));
    }

    /// The world's seams (skipped without `SSX3_EXTRACTED`): the neighbours
    /// found, the textures wanted with their sizes, which are snow, and how
    /// many patches fade with each option. `-- --nocapture` prints them.
    #[test]
    fn the_world() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let Ok(file) = std::fs::read(root.join("DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb")) else { return };
        let w = ssx3_formats::world::World::load(&file, |_| true).expect("the world loads");
        let refs: Vec<&Patch> = w.patches.iter().map(|(_, p)| p).collect();
        let around = Around::find(&refs);
        let edges = around.iter().map(|a| a.edges.iter().flatten().count()).sum::<usize>();
        let corners = around.iter().map(|a| a.corners.iter().flatten().count()).sum::<usize>();
        println!("{} patches, {edges} edge and {corners} corner neighbours", refs.len());
        let wanted = wanted(&refs, &around);
        let mut sizes: std::collections::BTreeMap<(u32, u32, usize), usize> = Default::default();
        let mut snow = std::collections::HashSet::new();
        for &t in &wanted {
            let tex = ssx3_formats::world::texture::decode_raw(&w.textures[&(t as u32)]).expect("decodes");
            *sizes.entry((tex.width, tex.height, tex.mips.len())).or_default() += 1;
            if is_snow(&tex.rgba) {
                snow.insert(t);
            }
        }
        let mut sorted: Vec<_> = snow.iter().copied().collect();
        sorted.sort();
        println!("{} textures wanted, sizes (w, h, levels after the first) {sizes:?}; snow: {} {sorted:?}", wanted.len(), snow.len());
        println!("not snow: {:?}", wanted.iter().filter(|t| !snow.contains(t)).collect::<Vec<_>>());
        struct L(std::collections::HashSet<i16>);
        impl Looks for L {
            fn layer(&self, t: i16) -> Option<u16> {
                Some(t as u16)
            }
            fn snow(&self, t: i16) -> bool {
                self.0.contains(&t)
            }
        }
        for (snow_only, neighbour_mapping, matching_only) in [(false, false, false), (true, false, false), (true, true, false), (true, true, true)] {
            let t = table(&refs, &around, &L(snow.clone()), SoftSeams { snow_only, neighbour_mapping, matching_only, ..S }, true);
            let slots = |i: usize| t[HEADER + WORDS * i + 4..HEADER + WORDS * i + 8].iter().flat_map(|&x| [x & 0xFFFF, x >> 16]).filter(|&l| l != u32::from(NONE)).count();
            let fading = (0..refs.len()).filter(|&i| slots(i) > 0).count();
            let all: usize = (0..refs.len()).map(slots).sum();
            println!("snow_only {snow_only}, neighbour_mapping {neighbour_mapping}, matching_only {matching_only}: {fading} patches fade, {all} edges and corners");
        }
    }
}
