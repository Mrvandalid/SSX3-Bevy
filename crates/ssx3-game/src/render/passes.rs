//! The viewer's switches for the passes the port draws, to see what each
//! adds (a debugging aid, not the game's). Shift+F1 lists them on the
//! screen (F1 alone opens the settings overlay, `crate::ui::overlay`);
//! F2–F12 and Shift+F2–F6 turn one off or back on; `--off env,fog` starts
//! with those off.
//!
//! The render passes check [`on`] as a run condition; the terrain's
//! lightmap and environment passes and the world models read a switch in
//! their materials' parameters, which [`sync_materials`] keeps; the
//! scripts' particles are hidden ([`sync_particles`]); the shadows' redraw
//! checks it as it builds (`shadow.rs`).

use bevy::prelude::*;
use bevy::render::{Extract, ExtractSchedule, RenderApp};

use crate::render::gs::{ModelMaterial, TerrainMaterial};

/// A pass the viewer can switch off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pass {
    /// The terrain's second pass, the lightmap (`gs_terrain.wgsl`).
    Lightmap,
    /// The environment maps: the terrain's pass (patch flags 0x20, 0x40) and
    /// the models' second pass (material flags 0x20, 0x40).
    Env,
    /// The riders' shadows on the terrain (`shadow.rs`).
    Shadows,
    /// The world's models (`ModelMaterial`).
    Models,
    /// The scripts' particle emitters (`world.rs`, `ParticleCloud`).
    Particles,
    /// The snow's sparkles (`sparkle.rs`).
    Sparkles,
    /// The board trails (`trail.rs`).
    Trails,
    /// The depth fog (`fog.rs`).
    Fog,
    /// The light glow (`glow.rs`).
    Glow,
    /// The screen tint (`tint.rs`).
    Tint,
    /// The falling snow (`snow.rs`).
    Snow,
    /// The spray's pass: snow spray, sparks, dust, the fist's glow.
    Spray,
    /// The ribbons' pass: wake, boost and air ribbons, ghosts, the anger mark.
    Ribbons,
    /// The sun, its lens flares and the light glows (`lens.rs`).
    Lens,
    /// The snow on the lens (`splash.rs`).
    Splash,
    /// The lightning's flash (`lightning.rs`).
    Lightning,
}

impl Pass {
    pub const ALL: [Pass; 16] = [
        Pass::Lightmap,
        Pass::Env,
        Pass::Shadows,
        Pass::Models,
        Pass::Particles,
        Pass::Sparkles,
        Pass::Trails,
        Pass::Fog,
        Pass::Glow,
        Pass::Tint,
        Pass::Snow,
        Pass::Spray,
        Pass::Ribbons,
        Pass::Lens,
        Pass::Splash,
        Pass::Lightning,
    ];

    /// Its name for `--off`.
    pub fn name(self) -> &'static str {
        match self {
            Pass::Lightmap => "lightmap",
            Pass::Env => "env",
            Pass::Shadows => "shadows",
            Pass::Models => "models",
            Pass::Particles => "particles",
            Pass::Sparkles => "sparkles",
            Pass::Trails => "trails",
            Pass::Fog => "fog",
            Pass::Glow => "glow",
            Pass::Tint => "tint",
            Pass::Snow => "snow",
            Pass::Spray => "spray",
            Pass::Ribbons => "ribbons",
            Pass::Lens => "lens",
            Pass::Splash => "splash",
            Pass::Lightning => "lightning",
        }
    }

    /// What the panel calls it.
    fn label(self) -> &'static str {
        match self {
            Pass::Lightmap => "terrain lightmap",
            Pass::Env => "environment maps",
            Pass::Shadows => "rider shadows",
            Pass::Models => "world models",
            Pass::Particles => "script particles",
            Pass::Sparkles => "snow sparkles",
            Pass::Trails => "board trails",
            Pass::Fog => "depth fog",
            Pass::Glow => "light glow",
            Pass::Tint => "screen tint",
            Pass::Snow => "falling snow",
            Pass::Spray => "spray, sparks, dust",
            Pass::Ribbons => "ribbons, ghosts, anger",
            Pass::Lens => "sun, flares, halos",
            Pass::Splash => "snow on the lens",
            Pass::Lightning => "lightning",
        }
    }

    /// Its key: F2–F12, then Shift+F2 on.
    fn key(self) -> (bool, KeyCode) {
        const KEYS: [KeyCode; 11] = [
            KeyCode::F2,
            KeyCode::F3,
            KeyCode::F4,
            KeyCode::F5,
            KeyCode::F6,
            KeyCode::F7,
            KeyCode::F8,
            KeyCode::F9,
            KeyCode::F10,
            KeyCode::F11,
            KeyCode::F12,
        ];
        let i = self as usize;
        (i >= KEYS.len(), KEYS[i % KEYS.len()])
    }

    fn key_label(self) -> String {
        let (shift, key) = self.key();
        let f = format!("{key:?}");
        if shift { format!("Shift+{f}") } else { f }
    }

    fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Which passes are off, and whether the panel shows.
#[derive(Resource, Clone, Default)]
pub struct Passes {
    off: u32,
    panel: bool,
}

impl Passes {
    pub fn on(&self, p: Pass) -> bool {
        self.off & p.bit() == 0
    }

    /// The passes `--off` names, comma-separated.
    pub fn parse(list: &str) -> Result<u32, String> {
        let mut off = 0;
        for name in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            let p = Pass::ALL.iter().find(|p| p.name() == name).ok_or_else(|| {
                let names: Vec<&str> = Pass::ALL.iter().map(|p| p.name()).collect();
                format!("--off: no pass {name:?} (passes: {})", names.join(", "))
            })?;
            off |= p.bit();
        }
        Ok(off)
    }
}

/// A run condition: whether the pass is on (on when there are no switches).
pub fn on(p: Pass) -> impl FnMut(Option<Res<Passes>>) -> bool + Clone {
    move |passes| passes.is_none_or(|s| s.on(p))
}

pub struct PassesPlugin;

impl Plugin for PassesPlugin {
    fn build(&self, app: &mut App) {
        let off = app.world().resource::<crate::Args>().off;
        app.insert_resource(Passes { off, panel: false })
            .add_systems(OnEnter(crate::mode::AppState::Race), spawn_panel)
            .add_systems(Update, (keys, show_panel, sync_materials, sync_particles).chain().in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app.init_resource::<Passes>().add_systems(ExtractSchedule, extract);
    }
}

fn extract(main: Extract<Res<Passes>>, mut passes: ResMut<Passes>) {
    if main.is_changed() {
        *passes = main.clone();
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut passes: ResMut<Passes>) {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if shift && keys.just_pressed(KeyCode::F1) {
        passes.panel = !passes.panel;
    }
    for p in Pass::ALL {
        let (with_shift, key) = p.key();
        if with_shift == shift && keys.just_pressed(key) {
            passes.off ^= p.bit();
            info!("{} {}", p.label(), if passes.on(p) { "on" } else { "off" });
        }
    }
}

#[derive(Component)]
struct Panel;

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Panel,
        Node { position_type: PositionType::Absolute, top: Val::Percent(30.0), left: Val::Px(12.0), padding: UiRect::all(Val::Px(6.0)), ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(15.0), ..default() },
        Visibility::Hidden,
    ));
}

fn show_panel(passes: Res<Passes>, mut panel: Query<(&mut Text, &mut Visibility), With<Panel>>) {
    if !passes.is_changed() {
        return;
    }
    for (mut text, mut visibility) in &mut panel {
        *visibility = if passes.panel { Visibility::Inherited } else { Visibility::Hidden };
        let mut s = String::from("Passes (Shift+F1 hides)\n");
        for p in Pass::ALL {
            s += &format!("{:<10} {:<24} {}\n", p.key_label(), p.label(), if passes.on(p) { "on" } else { "OFF" });
        }
        text.0 = s;
    }
}

/// Hides the scripts' particle clouds while their switch is off.
fn sync_particles(passes: Res<Passes>, mut clouds: Query<&mut Visibility, With<crate::world::ParticleCloud>>) {
    let want = if passes.on(Pass::Particles) { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut clouds {
        if *v != want {
            *v = want;
        }
    }
}

/// Sets the switches in the terrain's and the models' materials where they
/// differ (new materials included).
fn sync_materials(passes: Res<Passes>, mut terrain: ResMut<Assets<TerrainMaterial>>, mut models: ResMut<Assets<ModelMaterial>>) {
    let terrain_off = UVec4::new(u32::from(!passes.on(Pass::Lightmap)), u32::from(!passes.on(Pass::Env)), 0, 0);
    let stale: Vec<_> = terrain.iter().filter(|(_, m)| m.params.off != terrain_off).map(|(id, _)| id).collect();
    for id in stale {
        if let Some(mut m) = terrain.get_mut(id) {
            m.params.off = terrain_off;
        }
    }
    let model_off = UVec4::new(u32::from(!passes.on(Pass::Models)), u32::from(!passes.on(Pass::Env)), 0, 0);
    let stale: Vec<_> = models.iter().filter(|(_, m)| m.params.off != model_off).map(|(id, _)| id).collect();
    for id in stale {
        if let Some(mut m) = models.get_mut(id) {
            m.params.off = model_off;
        }
    }
}
