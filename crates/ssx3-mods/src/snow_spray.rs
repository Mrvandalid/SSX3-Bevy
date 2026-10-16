//! The `snow-spray` mod (`docs/mods.md`): the boards' snow spray drawn as
//! more, smaller flakes.
//!
//! The game's spray (`ssx3_fx::spray`) decides when, where and how much
//! snow a board throws: its rings, their births and their particles' paths
//! are left as they are. The mod only draws each of those particles
//! differently: as `density` flakes of `size` × its size scattered within
//! it (so at the defaults, 4 flakes of half the size, the snow covers about
//! as much of the screen as the game's puff), each shaded as a small sphere
//! by the light set of the course at the rider, faded where it meets the
//! snow behind it, and stretched along its motion. The scatter is a hash of
//! the particle's key, never a draw from the game's generators, so the
//! flakes keep their places as the particle flies and nothing of the game's
//! state changes.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: density, flake size, lighting, soft particles,
/// stretch.
pub const OPTIONS: [ModOption; 5] = [
    ModOption {
        key: "density",
        label: "Flakes a puff",
        about: "How many flakes each of the game's spray particles is drawn as (a fraction: some particles one more).",
        unit: "",
        kind: OptionKind::Range { min: 1.0, max: 8.0, step: 0.5 },
        default: 4.0,
    },
    ModOption {
        key: "size",
        label: "Flake size",
        about: "A flake's size as a share of the game's particle (0.5 with 4 flakes covers about what the game's puff does).",
        unit: "x",
        kind: OptionKind::Range { min: 0.2, max: 1.0, step: 0.05 },
        default: 0.5,
    },
    ModOption {
        key: "lighting",
        label: "Sun lighting",
        about: "Each flake shaded as a small sphere by the course's light at the rider (its colour still the game's ground colour).",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "soft",
        label: "Soft particles",
        about: "Flakes fade as they near the surface behind them instead of being cut off by it.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "stretch",
        label: "Motion stretch",
        about: "Flakes drawn stretched along their motion over this many ticks' travel (0: round).",
        unit: "ticks",
        kind: OptionKind::Range { min: 0.0, max: 2.0, step: 0.25 },
        default: 0.5,
    },
];

/// What the drawing takes of the options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    pub density: f32,
    pub size: f32,
    pub lighting: bool,
    pub soft: bool,
    /// Seconds of travel a flake is stretched over.
    pub stretch: f32,
}

/// The options as the drawing takes them; `None` with the mod off.
pub fn params(on: bool, options: &Options) -> Option<Params> {
    on.then(|| Params {
        density: options.get(Mod::SnowSpray, "density"),
        size: options.get(Mod::SnowSpray, "size"),
        lighting: options.get(Mod::SnowSpray, "lighting") != 0.0,
        soft: options.get(Mod::SnowSpray, "soft") != 0.0,
        stretch: options.get(Mod::SnowSpray, "stretch") / 60.0,
    })
}

/// How far from the particle's centre its flakes lie, as a share of its
/// half side.
const SCATTER: f32 = 0.75;

/// A flake of a particle: its offset from the particle's centre (in the
/// particle's half sides) and its half side (in the same).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flake {
    pub offset: [f32; 3],
    pub half: f32,
}

/// A 32-bit integer hash (lowbias32): the flakes' only source of variety.
fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x
}

/// A hash's top 24 bits as a fraction in [0, 1).
fn unit(x: u32) -> f32 {
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// The flakes particle `key` is drawn as: `density` of them (its fraction
/// as a chance, by the key), each `size` × its half side ± 30%, within
/// [`SCATTER`] of its centre (uniform in the ball). The same key gives the
/// same flakes.
pub fn flakes(key: u32, p: &Params) -> impl Iterator<Item = Flake> {
    let base = hash(key ^ 0x5157_A11E);
    let whole = p.density.floor() as u32;
    let count = whole + u32::from(unit(base) < p.density - whole as f32);
    let size = p.size;
    (0..count).map(move |i| {
        let h = |j: u32| unit(hash(base.wrapping_add(i.wrapping_mul(0x9E37_79B9)).wrapping_add(j.wrapping_mul(0x85EB_CA6B))));
        // A direction (z and an angle) and a radius by the cube root.
        let z = 2.0 * h(1) - 1.0;
        let a = std::f32::consts::TAU * h(2);
        let r = SCATTER * h(3).cbrt();
        let s = (1.0 - z * z).max(0.0).sqrt();
        Flake { offset: [r * s * a.cos(), r * s * a.sin(), r * z], half: size * (0.7 + 0.6 * h(4)) }
    })
}

/// A light set's ten RGBA coefficients (`ssx3_formats::irradiance::LightSet`:
/// c₀, x², y², z², xy, zx, yz, x, y, z) divided, channel by channel, by
/// their mean over the sphere of normals (c₀ + (x² + y² + z²) / 3), so a
/// flake's shade only moves light round it: its mean stays the game's
/// colour. A channel whose mean is near nothing is left flat (1).
pub fn shading(set: &[[f32; 4]; 10]) -> [[f32; 4]; 10] {
    let mut out = [[0.0; 4]; 10];
    for c in 0..4 {
        let mean = set[0][c] + (set[1][c] + set[2][c] + set[3][c]) / 3.0;
        if mean.abs() < 1.0e-3 || c == 3 {
            out[0][c] = 1.0;
            continue;
        }
        for (o, s) in out.iter_mut().zip(set) {
            o[c] = s[c] / mean;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Params {
        params(true, &Options::default()).unwrap()
    }

    #[test]
    fn nothing_without_the_mod() {
        assert_eq!(params(false, &Options::default()), None);
    }

    #[test]
    fn flakes_are_the_keys_and_cover_about_the_puff() {
        let p = defaults();
        let a: Vec<Flake> = flakes(1234, &p).collect();
        assert_eq!(a, flakes(1234, &p).collect::<Vec<_>>());
        assert_eq!(a.len(), 4);
        assert_ne!(a, flakes(1235, &p).collect::<Vec<_>>());
        // Over many particles: the flakes' area about the puff's.
        let area: f32 = (0..4000).flat_map(|k| flakes(k, &p)).map(|f| f.half * f.half).sum::<f32>() / 4000.0;
        assert!((area - 1.0).abs() < 0.1, "{area}");
        for f in (0..500).flat_map(|k| flakes(k, &p)) {
            let r = f.offset.iter().map(|x| x * x).sum::<f32>().sqrt();
            assert!(r <= SCATTER + 1.0e-4 && (0.35..=0.65).contains(&f.half));
        }
        // A fraction: the share of particles with one more.
        let half = Params { density: 2.5, ..p };
        let n = (0..4000).map(|k| flakes(k, &half).count()).sum::<usize>() as f32 / 4000.0;
        assert!((n - 2.5).abs() < 0.05, "{n}");
    }

    #[test]
    fn shading_keeps_the_mean() {
        // A light from above: 1.0625 facing it, 0.0625 away, 0.09375 across.
        let mut set = [[0.0; 4]; 10];
        set[0] = [0.3, 0.3, 0.3, 1.0];
        set[3] = [0.25, 0.25, 0.25, 0.0];
        set[9] = [0.5, 0.5, 0.5, 0.0];
        let s = shading(&set);
        let eval = |n: [f32; 3]| {
            let [x, y, z] = n;
            let t = [1.0, x * x, y * y, z * z, x * y, z * x, y * z, x, y, z];
            s.iter().zip(t).map(|(q, t)| q[0] * t).sum::<f32>()
        };
        let mean: f32 = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]].map(eval).iter().sum::<f32>() / 6.0;
        assert!((mean - 1.0).abs() < 1.0e-5);
        assert!(eval([0.0, 0.0, 1.0]) > 1.5 && eval([0.0, 0.0, -1.0]) < 0.5);
        // The alpha flat.
        assert_eq!(s[0][3], 1.0);
        assert!(s[1..].iter().all(|q| q[3] == 0.0));
    }
}
