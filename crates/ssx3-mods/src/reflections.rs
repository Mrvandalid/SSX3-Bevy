//! The `reflections` mod (`docs/mods.md`): the surfaces the game draws with
//! an environment map reflect the scene around them.
//!
//! The game's second pass adds a fixed 16- or 32-texel map (world textures
//! 50, 62, 198, 297: dark, with a few bright glints) to the meshes whose
//! material asks for it (flags 0x20, 0x60: the stands' and gates' glass, the
//! icicles, the groomers, the jumbotrons) and to the terrain patches with
//! flags 0x20, 0x40 (ice), by the vertex colour and, for 0x40/0x60, by the
//! texture's alpha as a mask. With the mod those passes take, in place of
//! the map's texel, the scene seen along the reflected ray: marched through
//! the view's last captured picture and its depth (screen-space
//! reflections, at a share of the view's resolution, captured every frame
//! or fewer). The rest of the pass is the game's: which pixels have it, the
//! vertex colour's MODULATE, the alpha mask, the addition. How much is
//! added follows the map: the scene × the map's mean colour × `strength`
//! (1: as much light on average as the map gave). Where the ray finds
//! nothing on the screen the map's own texel stays.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: quality, resolution, update rate, strength, the
/// game's map kept.
pub const OPTIONS: [ModOption; 5] = [
    ModOption {
        key: "quality",
        label: "Quality",
        about: "Steps along each reflected ray: low 12, medium 24, high 48.",
        unit: "",
        kind: OptionKind::Named(&["low", "medium", "high"]),
        default: 1.0,
    },
    ModOption {
        key: "resolution",
        label: "Resolution",
        about: "The captured picture the rays march through, a share of the view's size.",
        unit: "%",
        kind: OptionKind::Choice(&[25.0, 50.0, 75.0, 100.0]),
        default: 50.0,
    },
    ModOption {
        key: "rate",
        label: "Update every",
        about: "Frames between captures of the picture (1: every frame); the rays follow the camera between them.",
        unit: "frames",
        kind: OptionKind::Range { min: 1.0, max: 4.0, step: 1.0 },
        default: 1.0,
    },
    ModOption {
        key: "strength",
        label: "Strength",
        about: "The reflection × this × the game's map's mean colour (1: as much light as the map adds on average).",
        unit: "×",
        kind: OptionKind::Range { min: 0.5, max: 6.0, step: 0.5 },
        default: 2.0,
    },
    ModOption {
        key: "game_map",
        label: "Game's map",
        about: "How much of the game's own map is kept over the reflection (0: the reflection alone where the ray finds something).",
        unit: "",
        kind: OptionKind::Range { min: 0.0, max: 1.0, step: 0.1 },
        default: 0.0,
    },
];

/// What the passes take of the options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// Steps along a ray.
    pub steps: u32,
    /// The capture's size, a share of the view's.
    pub scale: f32,
    /// Frames between captures.
    pub rate: u32,
    pub strength: f32,
    /// The game's map's share kept, 0–1.
    pub game_map: f32,
}

/// The options as the passes take them.
pub fn params(options: &Options) -> Params {
    Params {
        steps: steps(options.get(Mod::Reflections, "quality") as u32),
        scale: options.get(Mod::Reflections, "resolution") / 100.0,
        rate: (options.get(Mod::Reflections, "rate").round() as u32).clamp(1, 4),
        strength: options.get(Mod::Reflections, "strength"),
        game_map: options.get(Mod::Reflections, "game_map").clamp(0.0, 1.0),
    }
}

/// The steps along a ray for a quality (0 low, 1 medium, 2 high).
pub fn steps(quality: u32) -> u32 {
    12 << quality.min(2)
}

/// The capture's size for a view of `w` × `h` pixels at `scale`.
pub fn capture_size(w: u32, h: u32, scale: f32) -> (u32, u32) {
    (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1))
}

/// Whether the frame numbered `frame` captures the picture.
pub fn captures(frame: u32, rate: u32) -> bool {
    frame.is_multiple_of(rate.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let p = params(&Options::default());
        assert_eq!((p.steps, p.scale, p.rate, p.game_map), (24, 0.5, 1, 0.0));
        assert_eq!([0, 1, 2, 7].map(steps), [12, 24, 48, 48]);
    }

    #[test]
    fn capture() {
        assert_eq!(capture_size(1920, 1080, 0.5), (960, 540));
        assert_eq!(capture_size(1, 1, 0.25), (1, 1));
        assert!(captures(0, 3) && !captures(1, 3) && captures(6, 3));
    }
}
