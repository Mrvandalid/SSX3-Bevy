//! The game's side of mods (`docs/mods.md`; the catalogue is
//! [`ssx3_mods`]): optional changes to the port, none on unless `--mod`
//! names them. A mod acts only at a seam that asks for it by name
//! ([`on`]): the board's constants as the race is made (`crate::ride`), the
//! race HUD's draw (`crate::ui::hud`). A modded run says so on screen and in
//! the log, so its pictures and rides aren't taken for the game's.

pub mod autosave;
pub mod checkpoint;
pub mod crisp_ui;
pub mod fast_loads;
pub mod camera;
pub mod hd;
pub mod looks;
pub mod map_edit;
pub mod post;
pub mod online;
pub mod online_fx;
pub mod online_hud;
pub mod online_bump;
pub mod online_invite;
pub mod online_map;
pub mod online_menu;
pub mod online_pause;
pub mod online_race;
pub mod online_signal;
pub mod online_view;
pub mod reflections;
pub mod remap;
pub mod smooth_riders;
pub mod snow_spray;
pub mod soft_seams;
pub mod unlocks;

use bevy::prelude::*;
pub use ssx3_mods::{Mod, ModSet};

use crate::Args;

pub struct ModsPlugin;

impl Plugin for ModsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(online::OnlinePlugin)
            .add_systems(OnEnter(crate::mode::AppState::Race), label)
            // The settings overlay may switch mods on or off mid-race.
            .add_systems(Update, relabel.run_if(in_state(crate::mode::AppState::Race)))
            // The memory card written by itself (`autosave`), in every mode.
            .add_systems(PostUpdate, autosave::autosave)
            // The card manager's waits as `fast-loads` cuts them.
            .add_systems(Update, fast_loads::card_waits)
            // The `unlocks` and `cheats` mods' grants, in the front end.
            .add_systems(Update, unlocks::grants)
            // `smooth-riders`' setting for the riders' loaders.
            .add_systems(First, smooth_riders::sync)
            // `field-of-view`, `photo-mode`, `replay-camera`.
            .add_plugins(camera::CameraModsPlugin)
            // `reflections`: the environment passes' rays and their capture.
            .add_plugins(reflections::ReflectionsPlugin)
            // `snow-spray`'s flakes' pass.
            .add_plugins(snow_spray::SnowSprayPlugin)
            // `checkpoint`'s buttons and slots.
            .add_plugins(checkpoint::CheckpointPlugin)
            // `crisp-ui`'s fields, tracings and glyphs, and its material.
            .add_plugins(crisp_ui::CrispUiPlugin);
    }
}

/// Whether the run has mod `m` on.
pub fn on(args: &Args, m: Mod) -> bool {
    args.mods.on(m)
}

/// The label at the window's top right (hidden in `photo-mode`'s pictures,
/// [`camera`]).
#[derive(Component)]
pub(crate) struct Label;

/// The label again when the run's mods change (the settings overlay).
fn relabel(mut commands: Commands, args: Res<Args>, labels: Query<Entity, With<Label>>, mut last: Local<Option<ModSet>>) {
    if last.as_ref() == Some(&args.mods) {
        return;
    }
    let first = last.is_none();
    *last = Some(args.mods.clone());
    if first {
        return;
    }
    for e in &labels {
        commands.entity(e).despawn();
    }
    label(commands, args);
}

/// The mods on, logged and shown at the window's top right for the run.
fn label(mut commands: Commands, args: Res<Args>) {
    if args.mods.is_faithful() {
        return;
    }
    info!("mods on: {} (not the game's behaviour)", args.mods);
    commands.spawn((
        Label,
        Node { position_type: PositionType::Absolute, top: px(8.0), right: px(12.0), ..default() },
        Text::new(format!("mods: {}", args.mods)),
        TextFont { font_size: bevy::text::FontSize::Px(16.0), ..default() },
        TextColor(Color::srgb(1.0, 0.55, 0.2)),
    ));
}
