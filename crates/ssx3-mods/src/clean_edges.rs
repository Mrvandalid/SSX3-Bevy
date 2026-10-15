//! The `clean-edges` mod (`docs/mods.md`): the GS's alpha test turned into
//! coverage under MSAA, so the cut-out edges of trees, fences, crowds,
//! railings and banners are anti-aliased instead of crawling, and an MSAA
//! option.
//!
//! The GS tests a pixel's alpha against AREF (ATST GREATER) and draws one
//! failing it all the same, only without its depth (AFAIL FB_ONLY); the port
//! draws such a mesh twice, the passing pixels with their depth, then the
//! failing ones without (`ssx3-game` `gs.rs`, `fb_only_pipeline`). With the
//! mod the test is made per sample: the shaders (`ssx3-game` `mods/looks.wgsl`,
//! `edge_cover`) sharpen the alpha around the reference into a ramp one
//! pixel wide (by its screen-space rate, `fwidth`) and take the ramp's value
//! as the share of the pixel's samples that pass ([`coverage`], [`mask`]).
//! The first draw writes those samples (colour and depth, through
//! `@builtin(sample_mask)`), the second the rest (colour only): every sample
//! still gets the pixel's colour, blended as the game blends it, but only
//! the passing ones its depth. The depth fog then averages its blend over
//! the samples, each by its own depth (`ssx3-game` `render/fog.wgsl`).

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the samples a pixel.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "msaa",
    label: "MSAA",
    about: "Samples a pixel (1x: off, no edge smoothed; the port draws 4x without the mod). More samples: finer edges, more GPU time.",
    unit: "x",
    kind: OptionKind::Choice(&[1.0, 2.0, 4.0, 8.0]),
    default: 4.0,
}];

/// The port's samples a pixel without the mod.
pub const PORT_SAMPLES: u32 = 4;

/// The samples a pixel asked for: the option's with the mod on, else the
/// port's 4.
pub fn samples(on: bool, options: &Options) -> u32 {
    if on { options.get(Mod::CleanEdges, "msaa") as u32 } else { PORT_SAMPLES }
}

/// The share of a pixel's samples that pass, as the shaders compute it: the
/// alpha `a` (0–255, unrounded) against the threshold `t` (where the GS's
/// test turns), over a ramp `w` wide (the alpha's change across a pixel).
pub fn coverage(a: f32, t: f32, w: f32) -> f32 {
    ((a - t) / w.max(1.0e-4) + 0.5).clamp(0.0, 1.0)
}

/// The samples covered of `n` (rounded), as the sample mask's lowest bits.
pub fn mask(c: f32, n: u32) -> u32 {
    let k = (c * n as f32).round() as u32;
    if k >= 32 { u32::MAX } else { (1 << k) - 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_samples_without_the_mod() {
        let o = Options::default();
        assert_eq!(samples(false, &o), 4);
        assert_eq!(samples(true, &o), 4);
    }

    #[test]
    fn coverage_turns_at_the_threshold() {
        // A sharp step (no rate) is the GS's test.
        assert_eq!(coverage(20.0, 21.0, 0.0), 0.0);
        assert_eq!(coverage(22.0, 21.0, 0.0), 1.0);
        // Over a ramp, half a pixel either side.
        assert_eq!(coverage(21.0 + 8.0, 21.0, 32.0), 0.75);
        assert_eq!(mask(0.75, 4), 0b0111);
        assert_eq!(mask(0.0, 8), 0);
        assert_eq!(mask(1.0, 8), 0xFF);
    }
}
