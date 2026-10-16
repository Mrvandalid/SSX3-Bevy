//! The camera pack's mods (`docs/mods.md`, *camera*): `field-of-view`,
//! `photo-mode` and `replay-camera`. Each changes only how the game's
//! state is looked at, never a tick: the camera's state the game keeps (its
//! eye, look-at and field of view, which the riders' level of detail and so
//! the spray read) is the game's with them or without; the projection
//! drawn, or another camera in place of the game's, is all that differs.
//!
//! What needs no Bevy is here: the options and the field of view's
//! arithmetic. The cameras themselves are in `ssx3-game`'s `mods/camera.rs`.

use crate::{Mod, ModOption, OptionKind, Options};

/// `field-of-view`'s options: the scale and the degrees added to the
/// vertical angle, and whether the cinematics' cameras take them too.
pub const FOV_OPTIONS: [ModOption; 3] = [
    ModOption {
        key: "scale",
        label: "Scale",
        about: "The gameplay cameras' vertical angle times this (1x: the game's; the Mid chase camera's 70.3 degrees high on a 4:3 picture).",
        unit: "x",
        kind: OptionKind::Range { min: 0.8, max: 1.5, step: 0.05 },
        default: 1.2,
    },
    ModOption {
        key: "add",
        label: "Degrees added",
        about: "Degrees added to the vertical angle after the scale (0: none).",
        unit: "deg",
        kind: OptionKind::Range { min: -20.0, max: 40.0, step: 1.0 },
        default: 0.0,
    },
    ModOption {
        key: "cinematics",
        label: "Cinematics too",
        about: "The cinematics' (NIS) script cameras widened as well; off, they keep the game's framing.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// The narrowest and widest vertical angle the mod draws (radians: 10° and
/// 150°), whatever the options make of the game's.
const VERTICAL: (f32, f32) = (0.174_532_9, 2.617_994);

/// `field-of-view` for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldOfView {
    /// The vertical angle × this…
    pub scale: f32,
    /// …plus this (radians).
    pub add: f32,
    /// Whether the cinematics' script cameras take it too.
    pub cinematics: bool,
}

impl FieldOfView {
    pub fn of(options: &Options) -> FieldOfView {
        FieldOfView { scale: options.get(Mod::FieldOfView, "scale"), add: options.get(Mod::FieldOfView, "add").to_radians(), cinematics: options.get(Mod::FieldOfView, "cinematics") != 0.0 }
    }

    /// The game's field of view `fov` (its horizontal half-angle on a 4:3
    /// picture, `ssx3_race::camera::vertical_fov`) as the mod draws it: the
    /// vertical angle it makes scaled and added to, back to a half-angle;
    /// a script camera's (`scripted`) kept unless the option says otherwise.
    pub fn apply(&self, fov: f32, scripted: bool) -> f32 {
        if scripted && !self.cinematics {
            return fov;
        }
        let vertical = 2.0 * (0.75 * fov.tan()).atan();
        let drawn = (vertical * self.scale + self.add).clamp(VERTICAL.0, VERTICAL.1);
        ((drawn * 0.5).tan() / 0.75).atan()
    }
}

/// `photo-mode`'s options: how it opens (depth of field on or off, the
/// kernel, the aperture) and how fast it flies.
pub const PHOTO_OPTIONS: [ModOption; 4] = [
    ModOption {
        key: "dof",
        label: "Depth of field",
        about: "Photo mode opens with depth of field on (it switches live: F or Square).",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "bokeh",
        label: "Bokeh",
        about: "The depth of field's blur as bokeh (discs of light) instead of a Gaussian blur: prettier, slower.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
    ModOption {
        key: "aperture",
        label: "Aperture",
        about: "The f-number photo mode opens with (smaller: shallower focus); it steps live through the same list.",
        unit: "f/",
        kind: OptionKind::Choice(&APERTURES),
        default: 1.0,
    },
    ModOption {
        key: "speed",
        label: "Fly speed",
        about: "How fast the photo camera flies, before the fast and slow toggles (metres a second).",
        unit: "m/s",
        kind: OptionKind::Range { min: 1.0, max: 40.0, step: 1.0 },
        default: 8.0,
    },
];

/// The f-numbers the aperture steps through.
pub const APERTURES: [f32; 12] = [0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0, 2.8, 4.0, 5.6, 8.0, 11.0];

/// `photo-mode` for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Photo {
    pub dof: bool,
    pub bokeh: bool,
    pub aperture: f32,
    /// Metres a second.
    pub speed: f32,
}

impl Photo {
    pub fn of(options: &Options) -> Photo {
        let get = |k| options.get(Mod::PhotoMode, k);
        Photo { dof: get("dof") != 0.0, bokeh: get("bokeh") != 0.0, aperture: get("aperture"), speed: get("speed") }
    }
}

/// The aperture `step` places from `f` in [`APERTURES`], held to its ends.
pub fn aperture_step(f: f32, step: i32) -> f32 {
    let k = APERTURES.iter().position(|&a| a >= f).unwrap_or(APERTURES.len() - 1) as i32;
    APERTURES[(k + step).clamp(0, APERTURES.len() as i32 - 1) as usize]
}

/// `replay-camera`'s options: the orbit's distance as it starts, and
/// whether it turns with the rider.
pub const REPLAY_OPTIONS: [ModOption; 2] = [
    ModOption {
        key: "distance",
        label: "Orbit distance",
        about: "How far the orbit camera starts from the rider (metres).",
        unit: "m",
        kind: OptionKind::Range { min: 1.0, max: 20.0, step: 0.5 },
        default: 4.0,
    },
    ModOption {
        key: "heading",
        label: "Turn with the rider",
        about: "The orbit camera keeps its angle to the rider's heading (off: to the world's axes).",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
];

/// `replay-camera` for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReplayCamera {
    /// Metres.
    pub distance: f32,
    pub heading: bool,
}

impl ReplayCamera {
    pub fn of(options: &Options) -> ReplayCamera {
        ReplayCamera { distance: options.get(Mod::ReplayCamera, "distance"), heading: options.get(Mod::ReplayCamera, "heading") != 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertical(fov: f32) -> f32 {
        2.0 * (0.75 * fov.tan()).atan()
    }

    /// The Mid chase camera's 43.196° half-angle across is 70.3° high; at
    /// 1.2× it is 84.4° high, at +10° 80.3°; the script cameras keep theirs.
    #[test]
    fn the_vertical_angle_is_scaled_and_added_to() {
        let mid = 43.196_f32.to_radians();
        let f = FieldOfView { scale: 1.2, add: 0.0, cinematics: false };
        assert!((vertical(f.apply(mid, false)) - 1.2 * vertical(mid)).abs() < 1e-5);
        assert_eq!(f.apply(mid, true), mid);
        let f = FieldOfView { scale: 1.0, add: 10f32.to_radians(), cinematics: true };
        assert!((vertical(f.apply(mid, true)).to_degrees() - (vertical(mid).to_degrees() + 10.0)).abs() < 1e-3);
        // Held to 150° high however wide asked.
        let f = FieldOfView { scale: 3.0, add: 0.0, cinematics: false };
        assert!((vertical(f.apply(mid, false)).to_degrees() - 150.0).abs() < 1e-3);
    }

    #[test]
    fn the_defaults_read_back() {
        let o = Options::default();
        assert_eq!(FieldOfView::of(&o), FieldOfView { scale: 1.2, add: 0.0, cinematics: false });
        assert!(Photo::of(&o).dof && APERTURES.contains(&Photo::of(&o).aperture));
        assert_eq!(ReplayCamera::of(&o).distance, 4.0);
        assert_eq!(aperture_step(1.0, 1), 1.4);
        assert_eq!(aperture_step(0.25, -1), 0.25);
        assert_eq!(aperture_step(11.0, 3), 11.0);
    }
}
