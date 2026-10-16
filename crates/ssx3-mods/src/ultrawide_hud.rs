//! The `ultrawide-hud` mod (`docs/mods.md`): with `fill-window`, the race
//! HUD's edge pieces kept within an area of a chosen shape in the middle of
//! the window, and a safe-area margin in from its edges.
//!
//! `fill-window` widens the HUD's 640 × 480 space to the window's shape and
//! moves each element of the left or right of the screen with that edge of
//! the window (`ssx3-game`'s `render/screen.rs`, `edge_shift`): on a 21:9 or
//! 32:9 window the clock and the place sit far out in the corners, out of
//! the eye's way while riding. With this mod they go with the edges of an
//! area of the chosen shape instead ([`margin`]), centred, and in from them
//! by the margin. On a window no wider than the area the area is the
//! window. Without `fill-window` the HUD is in the game's 4:3 frame, and
//! this mod does nothing.

use crate::{Mod, ModOption, OptionKind, Options};

/// The areas' shapes, width over height, in the order of the `area`
/// option's names; the first is the whole window.
const AREAS: [f32; 5] = [f32::INFINITY, 21.0 / 9.0, 16.0 / 9.0, 16.0 / 10.0, 4.0 / 3.0];

/// The mod's options: the HUD's area and its margin.
pub const OPTIONS: [ModOption; 2] = [
    ModOption {
        key: "area",
        label: "HUD area",
        about: "The shape of the area in the middle of the window whose edges the HUD's edge pieces go with (fill-window's own: the whole window; 4:3: where the game puts them).",
        unit: "",
        kind: OptionKind::Named(&["window", "21:9", "16:9", "16:10", "4:3"]),
        default: 2.0,
    },
    ModOption {
        key: "margin",
        label: "Safe-area margin",
        about: "How far in from the area's edges the edge pieces go, as a share of the window's width (never nearer the middle than the game's 4:3 places).",
        unit: "%",
        kind: OptionKind::Range { min: 0.0, max: 10.0, step: 1.0 },
        default: 2.0,
    },
];

/// How far past the 640 frame the HUD's edge pieces move at each side
/// (`edge_shift`'s margin), in the HUD's space units, on a display whose
/// space is `space_width` units wide (`Display::space`: 480 × its aspect on
/// `fill-window`'s display, the 640 frame in the middle): `fill_margin` (the
/// space's own reach, `Display::margin`) with the mod off; with it, the
/// reach of the area's edges less the safe margin, never below 0.
pub fn margin(on: bool, options: &Options, space_width: f32, fill_margin: f32) -> f32 {
    if !on || fill_margin <= 0.0 {
        return fill_margin;
    }
    let area = AREAS[(options.get(Mod::UltrawideHud, "area") as usize).min(AREAS.len() - 1)];
    // The space keeps the 640 × 480 frame's shape (480 × the display's
    // aspect wide, mode 1's band squeeze undone), so an area of shape
    // `area` is 480 × it wide, at most the space.
    let width = (480.0 * area).min(space_width);
    let inset = options.get(Mod::UltrawideHud, "margin") * 0.01 * space_width;
    ((width - 640.0) * 0.5 - inset).clamp(0.0, fill_margin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_keeps_fill_window_and_on_pulls_in() {
        let o = Options::default();
        // 3440 × 1440: the space 480 × 2.389 wide.
        let w = 480.0 * 3440.0 / 1440.0;
        let m = (w - 640.0) * 0.5;
        assert_eq!(margin(false, &o, w, m), m);
        // Without fill-window's reach there is nothing to move.
        assert_eq!(margin(true, &o, 640.0, 0.0), 0.0);
        // 16:9 with a 2% margin: 853.3 wide, 106.7 out, less 22.9.
        let k = margin(true, &o, w, m);
        assert!((k - ((480.0 * 16.0 / 9.0 - 640.0) * 0.5 - 0.02 * w)).abs() < 1e-3, "{k}");
        let mut o = Options::default();
        o.set_named(Mod::UltrawideHud, "area", "window").unwrap();
        o.set(Mod::UltrawideHud, "margin", 0.0).unwrap();
        assert_eq!(margin(true, &o, w, m), m);
        o.set_named(Mod::UltrawideHud, "area", "4:3").unwrap();
        assert_eq!(margin(true, &o, w, m), 0.0);
        // A big margin never pulls them past the game's places.
        o.set_named(Mod::UltrawideHud, "area", "16:9").unwrap();
        o.set(Mod::UltrawideHud, "margin", 10.0).unwrap();
        assert_eq!(margin(true, &o, w, m), 0.0);
    }
}
