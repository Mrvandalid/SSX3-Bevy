//! The `smooth-riders` mod's seam (`docs/mods.md`; the refining is
//! [`ssx3_mods::smooth_riders`]): the settings the riders' and boards'
//! meshes are built with as they load (`crate::rider::spawn_model`,
//! `crate::rider::board_leveled`). The loaders have no `Args` to hand (the
//! race, the front end's views, the animation viewer and the world's
//! riders all call them), so the run's setting is kept here: set from the
//! arguments in `main` and whenever they change (the settings overlay).
//! `None`, the mod off, and every mesh is built as before.

use std::sync::RwLock;

use bevy::prelude::*;
use ssx3_mods::smooth_riders::SmoothRiders;

use super::Mod;
use crate::Args;

static CURRENT: RwLock<Option<SmoothRiders>> = RwLock::new(None);

/// The setting `args` asks for: `None` with the mod off.
pub fn of(args: &Args) -> Option<SmoothRiders> {
    args.mods.on(Mod::SmoothRiders).then(|| SmoothRiders::of(&args.mod_options))
}

/// Keeps the setting for the loaders.
pub fn set(args: &Args) {
    if let Ok(mut c) = CURRENT.write() {
        *c = of(args);
    }
}

/// The setting the next mesh loaded is built with.
pub fn current() -> Option<SmoothRiders> {
    CURRENT.read().ok().and_then(|c| *c)
}

/// Follows the arguments as the overlay changes them; a rider already
/// loaded keeps its meshes until it loads again (the next race or view).
pub fn sync(args: Res<Args>) {
    if args.is_changed() {
        set(&args);
    }
}
