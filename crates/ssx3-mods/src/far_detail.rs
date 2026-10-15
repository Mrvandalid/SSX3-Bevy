//! The `far-detail` mod (`docs/mods.md`): the game's level-of-detail
//! distances scaled, so the detailed model is kept farther out and the
//! switch to a coarser one happens deeper in the fog. The models at each
//! level and the rules that pick them are the game's; only the distances
//! they're measured against grow.
//!
//! What it scales: the terrain's patch grids (the Bézier manager's near and
//! far distances, `patch_lod_begin`, and with them the lists' limits, which
//! the PS2 set for its polygon budget: a patch past its list's limit isn't
//! drawn), and the mesh a rider is drawn with (`rider_lod`'s depth). What it
//! leaves: the rider's level as the ticks read it (`Rider+0x898`: the
//! spray's emitters and the anim blend's mask go by it, and the spray draws
//! from the clock's random), the fog and the far plane (the game's look).

use ssx3_formats::world::mesh::{LOD_FAR, LOD_NEAR, Lod};
use ssx3_formats::world::patch::{Patch, Vec3};

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the scale.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "scale",
    label: "Distance scale",
    about: "The distances at which the terrain's grids and the riders' models turn coarser, times this (1x: the game's).",
    unit: "x",
    kind: OptionKind::Range { min: 1.0, max: 4.0, step: 0.5 },
    default: 2.0,
}];

/// The mod's settings for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FarDetail {
    /// The level-of-detail distances × this (1 to 4).
    pub scale: f32,
}

impl FarDetail {
    /// The run's settings, from its options.
    pub fn of(options: &Options) -> FarDetail {
        FarDetail { scale: options.get(Mod::FarDetail, "scale") }
    }

    /// The Bézier manager's near and far distances (cm), scaled.
    pub fn near_far(&self) -> (f32, f32) {
        (LOD_NEAR * self.scale, LOD_FAR * self.scale)
    }

    /// A patch's counts from `eye` at the scaled distances.
    pub fn lod(&self, patch: &Patch, eye: Vec3) -> Lod {
        let (near, far) = self.near_far();
        Lod::of_at(patch, eye, near, far)
    }

    /// The lists' limits for the game's `limits`: × scale², as the area
    /// within a distance grows (the finer lists fill with that area).
    pub fn limits(&self, limits: [usize; 4]) -> [usize; 4] {
        let area = self.scale * self.scale;
        limits.map(|l| (l as f32 * area).ceil() as usize)
    }

    /// The depth `rider_lod` takes to pick the mesh a rider is drawn with.
    pub fn rider_depth(&self, depth: f32) -> f32 {
        depth / self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat patch 10 m square, its lower corner at the origin.
    fn flat() -> Patch {
        let corners = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 1000.0, 0.0], [1000.0, 1000.0, 0.0]];
        Patch {
            header: [0; 4],
            lightmap_rect: [0.0; 4],
            uvs: [[0.0, 0.0]; 4],
            coeffs: [[0.0; 3]; 16],
            sphere: [500.0, 500.0, 0.0, 710.0],
            bounds_min: [0.0; 3],
            bounds_max: [1000.0, 1000.0, 0.0],
            corners,
            texture: 0,
            lightmap: 0,
            tail: [0; 6],
            id: 0,
            stream: (0, 0),
        }
    }

    #[test]
    fn one_times_is_the_game() {
        let (p, f) = (flat(), FarDetail { scale: 1.0 });
        for d in (0..400).map(|k| k as f32 * 100.0) {
            let eye = [d, 500.0, 300.0];
            assert_eq!(f.lod(&p, eye), Lod::of(&p, eye), "{d}");
        }
        assert_eq!(f.limits([900, 220, 50, 75]), [900, 220, 50, 75]);
        assert_eq!(f.rider_depth(1234.5), 1234.5);
    }

    #[test]
    fn the_distances_scale() {
        let (p, f) = (flat(), FarDetail { scale: 2.0 });
        // Never coarser than the game's, and finer somewhere between.
        let mut finer = 0;
        for d in (0..400).map(|k| k as f32 * 100.0) {
            let eye = [d, 500.0, 300.0];
            let (game, ours) = (Lod::of(&p, eye), f.lod(&p, eye));
            assert!(game.0.iter().zip(ours.0).all(|(&g, o)| o >= g), "{d}: {game:?} {ours:?}");
            finer += usize::from(game != ours);
        }
        assert!(finer > 100, "{finer}");
        // The finest grid kept to about 60 m instead of 30.
        assert_eq!(Lod::of(&p, [4500.0, 500.0, 0.0]), Lod([6; 4]));
        assert_eq!(f.lod(&p, [4500.0, 500.0, 0.0]), Lod([8; 4]));
        assert_eq!(f.limits([900, 220, 50, 75]), [3600, 880, 200, 300]);
        assert_eq!(FarDetail::of(&Options::default()), FarDetail { scale: 2.0 });
    }
}
