//! Lightning (`docs/code/render.md`, *Lightning*; [`ssx3_fx::lightning`]):
//! each tick the strike's step under the camera's weather (value 10, its
//! WorldPainter query at the eye, as the snowfall's), the thunder (bank 8
//! slot 16, `sound_thunder` `0x291160`) when its count runs out; each frame
//! the flash over the view after the screen tint, in the GS's 8-bit values
//! (`0x390A70`).

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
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
use ssx3_fx::lightning::{Flash, Lightning};
use ssx3_fx::snow::WeatherQuery;

use crate::audio::{Audio, Mixer, Voice};
use crate::fog::{Painters, camera_place};
use crate::tint::TintPass;

pub struct LightningPlugin;

impl Plugin for LightningPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lightning.wgsl");
        app.init_resource::<Strikes>()
            .add_plugins((ExtractComponentPlugin::<LightningFlash>::default(), UniformComponentPlugin::<FlashUniform>::default()))
            .add_systems(FixedUpdate, strike.after(crate::ride_sound::tick))
            .add_systems(PostUpdate, (attach_flash, update_flash).chain());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<FlashPipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, flash_pass.in_set(Core3dSystems::PostProcess).after(TintPass).before(tonemapping).run_if(crate::passes::on(crate::passes::Pass::Lightning)));
    }
}

/// The camera's weather query (effects record 6's `+0x20`), the strike,
/// `rand_clock` (seeded from the clock, as the console's is at boot) and
/// the thunder's voice (`+0x5FCC`).
#[derive(Resource)]
struct Strikes {
    weather: WeatherQuery,
    lightning: Lightning,
    rand: ssx3_script::rand::Rand,
    thunder: Option<Voice>,
}

impl Default for Strikes {
    fn default() -> Self {
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u32);
        Strikes { weather: WeatherQuery::default(), lightning: Lightning::default(), rand: ssx3_script::rand::Rand::seeded(clock), thunder: None }
    }
}

/// The flash a 3D camera draws (none: no pass).
#[derive(Component, Clone, Default)]
pub struct LightningFlash(Option<Flash>);

/// `lightning_tick` (the enable flag `[gp+0x1534]` taken as set) each
/// tick, then the audio frame's thunder (`0x390A48` →
/// `sound_thunder`: bank 8 slot 16, mix 5, no place; the last one stopped
/// first).
#[allow(clippy::too_many_arguments)]
fn strike(ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<Painters>>, cameras: Query<&Transform, With<Camera3d>>, mut strikes: ResMut<Strikes>, args: Res<crate::Args>, mut audio: Audio, mixer: Res<Mixer>) {
    let Some(painters) = painters else { return };
    let Some((eye, location)) = camera_place(&ride, &cameras, &args) else { return };
    let s = &mut *strikes;
    let chance = s.weather.at(painters.0.get(&location), eye.0, eye.1)[10];
    let rand = &mut s.rand;
    s.lightning.tick(chance, || Lightning::fraction(rand.draw()));
    if s.lightning.thunder() {
        if let Some(v) = s.thunder.take() {
            v.stop();
        }
        s.thunder = audio.play(crate::audio::bank::LOCATION, 16, mixer.voice(ssx3_audio::mix::cat::EFFECTS), 127, 0.0, 1.0);
    }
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
}

impl SyncComponent for LightningFlash {
    type Target = FlashUniform;
}

impl ExtractComponent for LightningFlash {
    type QueryData = &'static LightningFlash;
    type QueryFilter = With<Camera3d>;
    type Out = FlashUniform;

    fn extract_component(item: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        Some(match &item.0 {
            Some(f) => FlashUniform { colour: Vec4::new(f.rgb[0] as f32, f.rgb[1] as f32, f.rgb[2] as f32, f.alpha as f32), enabled: 1, pad: UVec3::ZERO },
            None => FlashUniform { colour: Vec4::ZERO, enabled: 0, pad: UVec3::ZERO },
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
