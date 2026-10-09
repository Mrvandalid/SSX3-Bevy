//! The game's side of mods (`docs/mods.md`; the catalogue is
//! [`ssx3_mods`]): optional changes to the port, none on unless `--mod`
//! names them. A mod acts only at a seam that asks for it by name: the
//! board's constants as the race is made (`crate::ride`, through
//! `ModSet::tuning`), the race HUD's draw (`crate::hud`, through [`on`]). A modded run says so on screen and in
//! the log, so its pictures and rides aren't taken for the game's.

use bevy::prelude::*;
pub use ssx3_mods::{Mod, ModSet};

use crate::Args;

pub struct ModsPlugin;

impl Plugin for ModsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, label);
    }
}

/// Whether the run has mod `m` on.
pub fn on(args: &Args, m: Mod) -> bool {
    args.mods.on(m)
}

/// The mods on, logged and shown at the window's top right for the run.
fn label(mut commands: Commands, args: Res<Args>) {
    if args.mods.is_faithful() {
        return;
    }
    info!("mods on: {} (not the game's behaviour)", args.mods);
    commands.spawn((
        Node { position_type: PositionType::Absolute, top: px(8.0), right: px(12.0), ..default() },
        Text::new(format!("mods: {}", args.mods)),
        TextFont { font_size: bevy::text::FontSize::Px(16.0), ..default() },
        TextColor(Color::srgb(1.0, 0.55, 0.2)),
    ));
}
