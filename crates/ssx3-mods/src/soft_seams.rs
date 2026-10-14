//! The `soft-seams` mod (`docs/mods.md`): where two terrain patches with
//! different textures meet, each fades into the other's texture over a band
//! along the edge (and its corners into the diagonal neighbour's), so the
//! seam is a gradient instead of a hard line.
//!
//! Across nearly every texture change the two patches share one continuous
//! mapping (`ssx3-extract world-seams`: the corner UVs agree up to whole
//! repeats on 99% of them, `docs/formats/world.md`), so the neighbour's
//! texture sampled with the patch's own UVs lines up with the neighbour's
//! own drawing of it; nothing is remapped.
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
//! mapping that doesn't continue, or not snow with `snow_only`) gives its
//! weight to the patch's own texture.

use std::collections::HashMap;

use ssx3_formats::world::patch::Patch;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the band's width and which pairs fade.
pub const OPTIONS: [ModOption; 2] = [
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
];

/// The mod's settings for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoftSeams {
    /// The band's width, a fraction of the patch (0.05–0.5).
    pub width: f32,
    /// Only snow meeting snow fades.
    pub snow_only: bool,
}

impl SoftSeams {
    /// The run's settings, from its options.
    pub fn of(options: &Options) -> SoftSeams {
        SoftSeams { width: options.get(Mod::SoftSeams, "width") / 100.0, snow_only: options.get(Mod::SoftSeams, "snow_only") != 0.0 }
    }
}

/// A patch's edges as corner pairs, corners in the patch's order P00, P10,
/// P01, P11 (`P_uv`): v = 0, u = 1, v = 1, u = 0.
pub const EDGES: [(usize, usize); 4] = [(0, 1), (1, 3), (2, 3), (0, 2)];

/// The two edges meeting at each corner: the one across u (u = 0 or 1),
/// then the one across v.
const CORNER_EDGES: [(usize, usize); 4] = [(3, 0), (1, 0), (3, 2), (1, 2)];

/// A neighbour: its patch, and whether its texture mapping continues the
/// patch's across what they share (the UVs at the shared corners equal up
/// to whole repeats).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Neighbour {
    pub patch: u32,
    pub continuous: bool,
}

/// A patch's neighbours: across each edge ([`EDGES`]' order) and at each
/// corner the diagonal one, touching only there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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
        // The UV patch `j` has at the corner where patch `i` has corner `c`.
        let uv_at = |j: u32, at: [i64; 3]| {
            let q = patches[j as usize];
            (0..4).find(|&c| key(q.corners[c]) == at).map(|c| q.uvs[c])
        };
        let mut out = vec![Around::default(); patches.len()];
        for list in by_edge.values().filter(|l| l.len() == 2) {
            for (me, other) in [(list[0], list[1]), (list[1], list[0])] {
                if me.0 == other.0 {
                    continue;
                }
                let p = patches[me.0 as usize];
                let (a, b) = EDGES[me.1];
                let continuous = [a, b].iter().all(|&c| uv_at(other.0, key(p.corners[c])).is_some_and(|uv| wraps(p.uvs[c], uv)));
                out[me.0 as usize].edges[me.1] = Some(Neighbour { patch: other.0, continuous });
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
                    let continuous = uv_at(j, at).is_some_and(|uv| wraps(p.uvs[c], uv));
                    out[i].corners[c] = Some(Neighbour { patch: j, continuous });
                }
            }
        }
        out
    }
}

/// Words per patch in [`table`]: the lightmap rectangle (4 floats' bits),
/// then the eight neighbours' layers, two u16 to a word (edges, then
/// corners; [`NONE`] where the patch's own texture stands).
pub const WORDS: usize = 8;

/// The layer of a neighbour left out.
pub const NONE: u16 = 0xFFFF;

/// Words before the patches in [`table`]: on (1 or 0), the width's bits,
/// where the layers' words start (after the patches: the game appends them,
/// two a layer, its K / 16 and its place), one unused.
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
/// each neighbour that fades into it. A neighbour fades in when both have
/// textures, the textures differ, neither is clamped, the mapping
/// continues, the neighbour's texture has a layer, and (with `snow_only`)
/// both are snow. `on` false gives the header's 0: the shader draws as
/// without the mod.
pub fn table(patches: &[&Patch], around: &[Around], looks: &impl Looks, s: SoftSeams, on: bool) -> Vec<u32> {
    let mut out = vec![0_u32; HEADER + WORDS * patches.len()];
    out[0] = u32::from(on);
    out[1] = s.width.to_bits();
    out[2] = out.len() as u32;
    for (i, p) in patches.iter().enumerate() {
        let w = &mut out[HEADER + WORDS * i..HEADER + WORDS * (i + 1)];
        for (word, x) in w.iter_mut().zip(p.lightmap_rect) {
            *word = x.to_bits();
        }
        let usable = |n: Option<Neighbour>| -> u16 {
            let Some(n) = n else { return NONE };
            let q = patches[n.patch as usize];
            let fades = p.lightmap_rect[2] > 0.0 && p.lightmap_rect[3] > 0.0 && p.texture >= 0 && q.texture >= 0 && q.texture != p.texture && n.continuous && !clamped(p) && !clamped(q) && (!s.snow_only || (looks.snow(p.texture) && looks.snow(q.texture)));
            if fades { looks.layer(q.texture).unwrap_or(NONE) } else { NONE }
        };
        let a = around[i];
        let layers: Vec<u16> = a.edges.iter().chain(&a.corners).map(|&n| usable(n)).collect();
        for k in 0..4 {
            w[4 + k] = u32::from(layers[2 * k]) | u32::from(layers[2 * k + 1]) << 16;
        }
    }
    out
}

/// The textures any patch might fade toward, whatever the options: those
/// across a continuous edge or corner from a patch with another texture,
/// neither clamped. These get layers.
pub fn wanted(patches: &[&Patch], around: &[Around]) -> std::collections::BTreeSet<i16> {
    let mut out = std::collections::BTreeSet::new();
    for (p, a) in patches.iter().zip(around) {
        for n in a.edges.iter().chain(&a.corners).flatten() {
            let q = patches[n.patch as usize];
            if n.continuous && p.texture >= 0 && q.texture >= 0 && q.texture != p.texture && !clamped(p) && !clamped(q) {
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
        let t = table(&refs, &around, &All, SoftSeams { width: 0.25, snow_only: true }, true);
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
        let s = SoftSeams { width: 0.25, snow_only: true };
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
        // A mapping that jumps.
        ps[1].header[3] = 0;
        ps[1].uvs[0][0] += 0.5;
        let refs: Vec<&Patch> = ps.iter().collect();
        let around = Around::find(&refs);
        assert_eq!(layer(&table(&refs, &around, &All, SoftSeams { snow_only: false, ..s }, true)), u32::from(NONE));
        // Off: the header's word 0.
        assert_eq!(table(&refs, &around, &All, s, false)[0], 0);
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
        for snow_only in [false, true] {
            let t = table(&refs, &around, &L(snow.clone()), SoftSeams { width: 0.25, snow_only }, true);
            let none = u32::from(NONE) | u32::from(NONE) << 16;
            let fading = (0..refs.len()).filter(|i| t[HEADER + WORDS * i + 4..HEADER + WORDS * (i + 1)].iter().any(|&x| x != none)).count();
            println!("snow_only {snow_only}: {fading} patches fade");
        }
    }
}
