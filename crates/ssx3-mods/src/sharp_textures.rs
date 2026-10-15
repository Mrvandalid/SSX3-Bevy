//! The `sharp-textures` mod (`docs/mods.md`): each texel's mipmap level
//! from the screen-space rate of its texture coordinates, with anisotropic
//! filtering, instead of the GS's level by depth (`log2(1/Q) + K`, the same
//! at any resolution). The textures, their levels and the GS's integer
//! colour arithmetic after the sample are the game's.
//!
//! The shaders (`ssx3-game` `mods/looks.wgsl`) take the coordinates' gradients
//! (`dpdx`, `dpdy`), lengthen the shorter one so that the longer is at most
//! `aniso` times it (the hardware then takes at most that many taps along
//! the longer, at the shorter's level), scale both by 2^`bias`, and sample
//! with `textureSampleGrad` through one sampler with 16× anisotropy.
//!
//! The settings reach the shaders as the first words of the presentation
//! mods' table ([`header`]), written in place when they change.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the anisotropy and a level bias.
pub const OPTIONS: [ModOption; 2] = [
    ModOption {
        key: "aniso",
        label: "Anisotropic filtering",
        about: "At most this many taps along a texture seen at a grazing angle (1x: trilinear only).",
        unit: "x",
        kind: OptionKind::Choice(&[1.0, 2.0, 4.0, 8.0, 16.0]),
        default: 16.0,
    },
    ModOption {
        key: "bias",
        label: "Level bias",
        about: "Added to each texel's level: below 0 sharper (and more shimmer), above 0 softer.",
        unit: "",
        kind: OptionKind::Range { min: -1.0, max: 1.0, step: 0.25 },
        default: 0.0,
    },
];

/// The mod's settings for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharpTextures {
    /// The longest footprint's taps at most (1, 2, 4, 8 or 16).
    pub aniso: f32,
    /// Levels added to the hardware's choice.
    pub bias: f32,
}

impl SharpTextures {
    /// The run's settings, from its options.
    pub fn of(options: &Options) -> SharpTextures {
        SharpTextures { aniso: options.get(Mod::SharpTextures, "aniso"), bias: options.get(Mod::SharpTextures, "bias") }
    }
}

/// The lightmaps' filter for the `smooth-lightmaps` mod's word of the
/// header (`crate::smooth_lightmaps`): 0 the GS's bilinear.
pub type LightmapFilter = u32;

/// The presentation mods' table's header, four words, as `mods/looks.wgsl` reads
/// it: 1 when `sharp-textures` is on, its anisotropy and bias (f32 bits),
/// and the lightmaps' filter (0 bilinear, the game's; 1 B-spline; 2
/// Catmull-Rom). All zero with both mods off.
pub fn header(sharp: Option<SharpTextures>, lightmaps: LightmapFilter) -> [u32; 4] {
    match sharp {
        Some(s) => [1, s.aniso.to_bits(), s.bias.to_bits(), lightmaps],
        None => [0, 0, 0, lightmaps],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_is_zeros() {
        assert_eq!(header(None, 0), [0; 4]);
    }

    #[test]
    fn defaults() {
        let s = SharpTextures::of(&Options::default());
        assert_eq!(s, SharpTextures { aniso: 16.0, bias: 0.0 });
        assert_eq!(header(Some(s), 1), [1, 16f32.to_bits(), 0, 1]);
    }
}
