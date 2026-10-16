//! The `bloom` mod (`docs/mods.md`): a bloom over the game's picture.
//!
//! The port's picture is the GS's: 8-bit values (`Rgba8Unorm`, the values
//! the game's blends make, sRGB-encoded), no HDR. In it the snow is as
//! bright as the lights (Metro City's lit slopes 0.976, its street lamps
//! 0.84, Snow Jam's brightest snow 0.89), so a threshold alone either
//! blooms the snow or misses the lamps. The bloom takes what is both above
//! a threshold and brighter than its surroundings by a margin (the
//! picture's brightness averaged over 16 × 16 pixels): a lamp, a flare, a
//! glow sprite, a lit window stand out of what is around them; a snowfield
//! doesn't. That is spread through a chain of halved levels (a 13-tap
//! filter down, a tent up, in linear light) and laid over the picture,
//! screened or added.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: intensity, threshold, local contrast, low-frequency
/// boost, composite.
pub const OPTIONS: [ModOption; 5] = [
    ModOption {
        key: "intensity",
        label: "Intensity",
        about: "How strongly the bloom is laid over the picture.",
        unit: "",
        kind: OptionKind::Range { min: 0.1, max: 2.0, step: 0.1 },
        default: 1.2,
    },
    ModOption {
        key: "threshold",
        label: "Threshold",
        about: "The picture's brightness (0-1) the bloom starts at, fully on at 1.",
        unit: "",
        kind: OptionKind::Range { min: 0.3, max: 1.0, step: 0.05 },
        default: 0.6,
    },
    ModOption {
        key: "contrast",
        label: "Local contrast",
        about: "How much brighter than its surroundings a pixel must be to bloom: the lamps, flares and glows stand out, the snowfields don't. 0: the threshold alone (the snow blooms).",
        unit: "",
        kind: OptionKind::Range { min: 0.0, max: 0.5, step: 0.05 },
        default: 0.2,
    },
    ModOption {
        key: "boost",
        label: "Low-frequency boost",
        about: "How much of the wide halo each coarser level adds: 0 a tight glow, 1 a wide one.",
        unit: "",
        kind: OptionKind::Range { min: 0.0, max: 1.0, step: 0.1 },
        default: 0.5,
    },
    ModOption {
        key: "composite",
        label: "Composite",
        about: "Screen: laid over without clipping to white; additive: added, brighter, the lights' cores clip.",
        unit: "",
        kind: OptionKind::Named(&["screen", "additive"]),
        default: 0.0,
    },
];

/// The levels at most (the first at half the picture's size).
pub const MAX_LEVELS: u32 = 7;

/// What the passes take of the options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    pub intensity: f32,
    pub threshold: f32,
    /// The margin over the surroundings' brightness.
    pub contrast: f32,
    /// Each coarser level's share as it is added to the finer one.
    pub level_scale: f32,
    /// Additive (else screen).
    pub additive: bool,
}

/// The options as the passes take them.
pub fn params(options: &Options) -> Params {
    let boost = options.get(Mod::Bloom, "boost");
    Params {
        intensity: options.get(Mod::Bloom, "intensity"),
        threshold: options.get(Mod::Bloom, "threshold"),
        contrast: options.get(Mod::Bloom, "contrast"),
        level_scale: level_scale(boost),
        additive: options.get(Mod::Bloom, "composite") as u32 == 1,
    }
}

/// A coarser level's weight as the tent adds it up: from 0.5 (boost 0) to 1
/// (boost 1, every level as strong as the first).
pub fn level_scale(boost: f32) -> f32 {
    0.5 + 0.5 * boost.clamp(0.0, 1.0)
}

/// The levels for a picture of `width` × `height`: halved from half its
/// size while the smaller side stays 8 or more, at most [`MAX_LEVELS`], at
/// least one.
pub fn levels(width: u32, height: u32) -> u32 {
    let mut side = width.min(height) / 2;
    let mut n = 0;
    while side >= 8 && n < MAX_LEVELS {
        n += 1;
        side /= 2;
    }
    n.max(1)
}

/// What the summed levels are divided by so the bloom's strength doesn't
/// grow with their number or the boost: `1 / Σ scaleᵏ` over the levels.
pub fn norm(levels: u32, scale: f32) -> f32 {
    let sum: f32 = (0..levels).map(|k| scale.powi(k as i32)).sum();
    1.0 / sum.max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_skip_the_snow() {
        let p = params(&Options::default());
        // A snowfield as bright as its surroundings never blooms; Metro
        // City's lamps (0.84) over the dark around them (about 0.3) do.
        assert!(p.contrast > 0.0 && 0.84 > p.threshold.max(0.3 + p.contrast), "{p:?}");
        assert!(!p.additive);
    }

    #[test]
    fn levels_halve_down_to_eight() {
        assert_eq!(levels(2400, 1350), 7);
        assert_eq!(levels(1280, 720), 6);
        assert_eq!(levels(3840, 2160), 7);
        assert_eq!(levels(640, 480), 5);
        assert_eq!(levels(10, 10), 1);
    }

    #[test]
    fn the_levels_sum_to_one() {
        for boost in [0.0, 0.5, 1.0] {
            let s = level_scale(boost);
            let n = levels(2400, 1350);
            let sum: f32 = (0..n).map(|k| s.powi(k as i32)).sum::<f32>() * norm(n, s);
            assert!((sum - 1.0).abs() < 1e-6, "{boost}: {sum}");
        }
    }
}
