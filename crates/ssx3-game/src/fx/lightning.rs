//! Lightning (`docs/code/render.md`, *Lightning*; [`ssx3_fx::lightning`]):
//! each tick the strike's step under the camera's weather (value 10, its
//! WorldPainter query at the eye, as the snowfall's), the thunder (bank 8
//! slot 16, `sound_thunder` `0x291160`) when its count runs out; each frame
//! the flash over the view after the screen tint, in the GS's 8-bit values
//! (`0x390A70`). All of it only while the enable flag (`[gp+0x1534]`) is
//! set: in a race, as the GameModule's replay leaves it
//! ([`ssx3_fx::lightning::Replay`]): from the countdown's second step until
//! the step that sees you past the line (the game's state change and the
//! order of its ticks, not traced, may make either a step later); looking
//! round the mountain without a race, the flag's initial 1.

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use crate::mode::RaceApp;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin};
use bevy::render::render_resource::binding_types::{texture_2d, uniform_buffer};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, ShaderStages, ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines, TextureFormat, TextureSampleType,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::sync_component::SyncComponent;
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use ssx3_fx::lightning::{Flash, Lightning, Replay};
use ssx3_fx::snow::WeatherQuery;

use crate::audio::{Audio, Mixer, Voice};
use crate::render::fog::{Painters, view_places};
use crate::render::tint::TintPass;

pub struct LightningPlugin;

impl Plugin for LightningPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lightning.wgsl");
        app.init_race_resource::<Strikes>()
            .add_plugins((ExtractComponentPlugin::<LightningFlash>::default(), UniformComponentPlugin::<FlashUniform>::default()))
            .add_systems(FixedUpdate, strike.after(crate::audio::ride_sound::tick))
            .add_systems(PostUpdate, (attach_flash, update_flash).chain().in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<FlashPipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, flash_pass.in_set(Core3dSystems::PostProcess).after(TintPass).before(tonemapping).run_if(crate::render::passes::on(crate::render::passes::Pass::Lightning)));
    }
}

/// The camera's weather query (effects record 6's `+0x20`), the strike and
/// the thunder's voice (`+0x5FCC`); the replay's state the flag follows,
/// the race's tick it was last stepped at, and the last audio frame taken.
#[derive(Resource, Default)]
struct Strikes {
    /// Each view's camera's (records 6 and 7).
    weather: [WeatherQuery; 2],
    lightning: Lightning,
    thunder: Option<Voice>,
    replay: Replay,
    race_tick: Option<i64>,
    frame_seen: u64,
}

/// The flash a 3D camera draws (none: no pass).
#[derive(Component, Clone, Default)]
pub struct LightningFlash(Option<Flash>);

/// The enable flag (`[gp+0x1534]`, `vfx_view_settings_apply`) from the
/// replay's state, `lightning_tick` each tick (its fraction `rand_clock`'s),
/// then the audio frame's thunder (`0x390A48` → `sound_thunder`: bank 8
/// slot 16, mix 5, no place; the last one stopped first).
#[allow(clippy::too_many_arguments)]
fn strike(mut seen: Local<u32>, ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<Painters>>, cameras: Query<&Transform, crate::views::MainView>, mut strikes: ResMut<Strikes>, args: Res<crate::Args>, mut audio: Audio, mixer: Res<Mixer>, frame: Res<crate::audio::AudioFrame>, mut clock: ResMut<crate::rand_clock::RandClock>, scripts: Option<ResMut<crate::world::WorldScripts>>) {
    let Some(painters) = painters else { return };
    let places = view_places(&ride, &cameras, &args);
    if places[0].is_none() {
        return;
    }
    let s = &mut *strikes;
    if crate::render::fog::queries_restarted(ride.as_deref(), &mut seen) {
        s.weather.iter_mut().for_each(|q| q.restart());
    }
    if let Some(ride) = &ride {
        replay_step(s, &ride.race);
    }
    // The scripts' strikes this tick (native 92, in the riders' touches,
    // before the lightning's tick): `lightning_start(0)`, the thunder at
    // once.
    for _ in 0..scripts.map_or(0, |mut w| w.scripts.take_lightnings()) {
        s.lightning.start(0.0);
    }
    // gp+0x153C is one global that `vfx_view_settings_apply` writes for
    // each view drawn in turn (`vfx_man_tick` `0x2F07C0`), so with two views
    // the second's weather sets the chance.
    let mut chance = 0.0;
    let views = ride.as_ref().map_or(1, |r| crate::views::count(r));
    for (v, (query, place)) in s.weather.iter_mut().zip(places).enumerate() {
        let Some((eye, location)) = place else { continue };
        let w = query.at(painters.0.get(&location), eye.0, eye.1)[10];
        if v < views {
            chance = w;
        }
    }
    s.lightning.tick(chance, || Lightning::fraction(clock.draw()));
    if frame.take(&mut s.frame_seen).is_some() && s.lightning.thunder() {
        if let Some(v) = s.thunder.take() {
            v.stop();
        }
        s.thunder = audio.play_unplaced(crate::audio::bank::LOCATION, 16, &mixer, ssx3_audio::mix::cat::EFFECTS, 0, 127, 1.0);
    }
}

/// The GameModule's replay through the race, a step of it for each of the
/// race's: restarted as a race's countdown begins (`0x2349A8`: `0x26EF50`,
/// `0x26F4E0`), asked to stop once every human player is past the line
/// (the finish state's entry, `0x26F778`, which `race_over` brings), and
/// stepped (`0x26F1D0`, not while the pause holds the race); then
/// `vfx_view_settings_apply`'s flag from its state.
fn replay_step(s: &mut Strikes, race: &ssx3_race::race::Race) {
    if s.race_tick.is_none_or(|t| race.tick < t) {
        s.replay.restart();
        s.race_tick = Some(0);
    }
    let last = s.race_tick.unwrap_or(0);
    for _ in last..race.tick {
        if race.results().is_some() {
            s.replay.finish();
        }
        s.replay.tick();
    }
    s.race_tick = Some(race.tick);
    s.lightning.enabled = ssx3_fx::lightning::enabled_by(s.replay.state);
}

/// Gives every 3D camera a [`LightningFlash`], as the fog's.
fn attach_flash(mut commands: Commands, cameras: Query<Entity, (With<Camera3d>, Without<LightningFlash>)>, args: Res<crate::Args>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    for e in &cameras {
        commands.entity(e).insert(LightningFlash::default());
    }
}

fn update_flash(strikes: Res<Strikes>, mut cameras: Query<&mut LightningFlash>) {
    for mut flash in &mut cameras {
        flash.0 = strikes.lightning.flash();
    }
}

/// The pass's uniform: the flash's colour bytes and its alpha byte.
#[derive(Component, ShaderType, Clone)]
pub struct FlashUniform {
    colour: Vec4,
    enabled: u32,
    pad: UVec3,
    /// The view's rectangle (`crate::views::view_rect`).
    rect: Vec4,
}

impl SyncComponent for LightningFlash {
    type Target = FlashUniform;
}

impl ExtractComponent for LightningFlash {
    type QueryData = (&'static LightningFlash, Option<&'static Camera>);
    type QueryFilter = With<Camera3d>;
    type Out = FlashUniform;

    fn extract_component((item, camera): QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        let rect = crate::views::view_rect(camera);
        Some(match &item.0 {
            Some(f) => FlashUniform { colour: Vec4::new(f.rgb[0] as f32, f.rgb[1] as f32, f.rgb[2] as f32, f.alpha as f32), enabled: 1, pad: UVec3::ZERO, rect },
            None => FlashUniform { colour: Vec4::ZERO, enabled: 0, pad: UVec3::ZERO, rect },
        })
    }
}

#[derive(Resource)]
struct FlashPipeline {
    layout: BindGroupLayoutDescriptor,
    fullscreen_shader: FullscreenShader,
    fragment_shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, fullscreen_shader: Res<FullscreenShader>, asset_server: Res<AssetServer>) {
    let entries = BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: false }), uniform_buffer::<FlashUniform>(true)));
    commands.insert_resource(FlashPipeline {
        layout: BindGroupLayoutDescriptor::new("lightning_layout", &entries),
        fullscreen_shader: fullscreen_shader.clone(),
        fragment_shader: load_embedded_asset!(asset_server.as_ref(), "lightning.wgsl"),
    });
}

impl SpecializedRenderPipeline for FlashPipeline {
    type Key = TextureFormat;

    fn specialize(&self, format: Self::Key) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("screen_flash_pipeline".into()),
            layout: vec![self.layout.clone()],
            vertex: self.fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.fragment_shader.clone(),
                targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                ..default()
            }),
            ..default()
        }
    }
}

#[derive(Component)]
struct FlashPipelineId(CachedRenderPipelineId);

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<FlashPipeline>>,
    pipeline: Res<FlashPipeline>,
    cameras: Query<(Entity, &ExtractedView), With<FlashUniform>>,
) {
    for (entity, view) in &cameras {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, view.target_format);
        commands.entity(entity).insert(FlashPipelineId(id));
    }
}

/// What the pass reads of a view.
type FlashView = (&'static ViewTarget, &'static FlashPipelineId, &'static DynamicUniformIndex<FlashUniform>, &'static FlashUniform);

fn flash_pass(view: ViewQuery<FlashView>, flash_pipeline: Res<FlashPipeline>, pipeline_cache: Res<PipelineCache>, uniforms: Res<ComponentUniforms<FlashUniform>>, mut ctx: RenderContext) {
    let (target, pipeline_id, index, uniform) = view.into_inner();
    if uniform.enabled == 0 {
        return;
    }
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline_id.0) else { return };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let post_process = target.post_process_write();
    let bind_group = ctx.render_device().create_bind_group(Some("lightning_bind_group"), &pipeline_cache.get_bind_group_layout(&flash_pipeline.layout), &BindGroupEntries::sequential((post_process.source, binding)));
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("lightning"),
        color_attachments: &[Some(RenderPassColorAttachment { view: post_process.destination, depth_slice: None, resolve_target: None, ops: Operations::default() })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bind_group, &[index.index()]);
    pass.draw(0..3, 0..1);
}
