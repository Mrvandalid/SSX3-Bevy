//! The `smooth-lightmaps` mod (`docs/mods.md`): the terrain's lightmaps
//! sampled bicubically instead of bilinearly, so their few texels a metre
//! no longer show as diamonds and stairs across a sharp frame. The light
//! and the GS's arithmetic on it are the game's.
//!
//! The shaders (`ssx3-game` `mods/looks.wgsl`, `bicubic`) take 16 texels
//! (`textureLoad`), each held inside the patch's tile of the lightmap atlas
//! (its rectangle and the one-texel gutter around it, the texels the GS's
//! bilinear reads at the rectangle's edge), weighted by a cubic B-spline (the
//! default: smooth to the second derivative, never outside the texels'
//! range) or Catmull-Rom (sharper, through the texels, but overshooting at a
//! shadow's edge). The tiles come from [`rects`], indexed by the patch.

use ssx3_formats::world::patch::Patch;

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the filter.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "filter",
    label: "Filter",
    about: "B-spline: smooth, never brighter or darker than the texels around; Catmull-Rom: sharper shadows, with a faint ring at their edges.",
    unit: "",
    kind: OptionKind::Named(&["b-spline", "catmull-rom"]),
    default: 0.0,
}];

/// The filter, as the table's header word holds it (0 is the game's bilinear).
pub fn filter(options: &Options) -> u32 {
    options.get(Mod::SmoothLightmaps, "filter") as u32 + 1
}

/// The patches' lightmap rectangles (`Patch::lightmap_rect`, in UV units:
/// x, y, w, h), four f32 a patch by its index, as the shaders read them.
pub fn rects<'a>(patches: impl IntoIterator<Item = &'a Patch>) -> Vec<u32> {
    patches.into_iter().flat_map(|p| p.lightmap_rect.map(f32::to_bits)).collect()
}

/// The weights of the four texels around a sample at `f` (0..1) past the
/// second, as the shader computes them: the cubic B-spline's (`catmull`
/// false) or Catmull-Rom's.
pub fn weights(f: f32, catmull: bool) -> [f32; 4] {
    if catmull {
        [f * (-0.5 + f * (1.0 - 0.5 * f)), 1.0 + f * f * (-2.5 + 1.5 * f), f * (0.5 + f * (2.0 - 1.5 * f)), f * f * (-0.5 + 0.5 * f)]
    } else {
        let g = 1.0 - f;
        [g * g * g / 6.0, (4.0 + f * f * (3.0 * f - 6.0)) / 6.0, (1.0 + 3.0 * f + 3.0 * f * f - 3.0 * f * f * f) / 6.0, f * f * f / 6.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_sum_to_one() {
        for k in 0..=10 {
            let f = k as f32 / 10.0;
            for catmull in [false, true] {
                let s: f32 = weights(f, catmull).iter().sum();
                assert!((s - 1.0).abs() < 1e-6, "{f} {catmull}: {s}");
            }
        }
    }

    #[test]
    fn catmull_rom_passes_through_the_texels_and_b_spline_stays_inside() {
        assert_eq!(weights(0.0, true), [0.0, 1.0, 0.0, 0.0]);
        for k in 0..=10 {
            assert!(weights(k as f32 / 10.0, false).iter().all(|&w| w >= 0.0));
        }
    }

    #[test]
    fn the_default_is_the_b_spline() {
        assert_eq!(filter(&Options::default()), 1);
    }
}
