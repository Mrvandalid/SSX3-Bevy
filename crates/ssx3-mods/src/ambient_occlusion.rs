//! The `ambient-occlusion` mod (`docs/mods.md`): screen-space ambient
//! occlusion over the game's picture, from its depth alone.
//!
//! The port's materials are the GS's (no normals written, no prepass), so
//! the occlusion is taken from the depth buffer the views already have: the
//! surface's place and normal rebuilt from it, a spiral of samples within
//! `radius` metres around each pixel, each counting by how far it rises
//! above the surface's plane and fading with its distance. A depth-aware
//! blur takes out the samples' noise, and the picture is darkened by it
//! before the depth fog. The sky (no depth written) and the 2D (other
//! cameras) are left alone.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: quality, strength, radius.
pub const OPTIONS: [ModOption; 3] = [
    ModOption {
        key: "quality",
        label: "Quality",
        about: "Samples a pixel: low 8, medium 16, high 32.",
        unit: "",
        kind: OptionKind::Named(&["low", "medium", "high"]),
        default: 1.0,
    },
    ModOption {
        key: "strength",
        label: "Strength",
        about: "How dark the occluded corners get.",
        unit: "",
        kind: OptionKind::Range { min: 0.25, max: 3.0, step: 0.25 },
        default: 1.0,
    },
    ModOption {
        key: "radius",
        label: "Radius",
        about: "How far around a point the occluders are looked for.",
        unit: "m",
        kind: OptionKind::Range { min: 0.25, max: 4.0, step: 0.25 },
        default: 1.5,
    },
];

/// What the passes take of the options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    pub samples: u32,
    pub strength: f32,
    /// Metres (the port's world units).
    pub radius: f32,
}

/// The options as the passes take them.
pub fn params(options: &Options) -> Params {
    Params {
        samples: samples(options.get(Mod::AmbientOcclusion, "quality") as u32),
        strength: options.get(Mod::AmbientOcclusion, "strength"),
        radius: options.get(Mod::AmbientOcclusion, "radius"),
    }
}

/// The samples a pixel for a quality (0 low, 1 medium, 2 high).
pub fn samples(quality: u32) -> u32 {
    8 << quality.min(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_doubles_the_samples() {
        assert_eq!([0, 1, 2].map(samples), [8, 16, 32]);
        assert_eq!(params(&Options::default()).samples, 16);
    }
}
