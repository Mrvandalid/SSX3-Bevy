//! The screen tint (`docs/code/render.md`, *Full-screen passes*;
//! [`ssx3_fx::tint`]): each tick the camera's WorldPainter screen-tint
//! query at the eye, on the location of the last patch your rider stood
//! on (gp+0x788, as the fog's); each frame a full-screen pass after the fog and the light glow
//! (`glow.rs`) that multiplies every pixel by one colour and adds another,
//! in the GS's 8-bit values (`tint_apply` `0x390138`).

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
use ssx3_fx::tint::{Tint, TintQuery};

use crate::render::fog::{Painters, view_places};
use crate::render::glow::GlowPass;

pub struct TintPlugin;

impl Plugin for TintPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "tint.wgsl");
        app.init_race_resource::<CameraTint>()
            .add_plugins((ExtractComponentPlugin::<ScreenTint>::default(), UniformComponentPlugin::<TintUniform>::default()))
            .add_systems(FixedUpdate, query_tint.in_set(crate::render::fog::PainterQueries))
            .add_systems(PostUpdate, (attach_tint, update_tint).chain().in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<TintPipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, tint_pass.in_set(Core3dSystems::PostProcess).in_set(TintPass).after(GlowPass).before(tonemapping).run_if(crate::render::passes::on(crate::render::passes::Pass::Tint)));
    }
}

/// The tint's pass; the lightning's flash follows it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TintPass;

/// The camera's screen-tint query (effects record 6's `+0x0C`).
#[derive(Resource, Default)]
struct CameraTint([TintQuery; 2]);

/// The tint a 3D camera draws (none: no pass).
#[derive(Component, Clone, Default)]
pub struct ScreenTint(Option<Tint>);

fn query_tint(mut seen: Local<u32>, ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<Painters>>, cameras: Query<&Transform, crate::views::MainView>, mut tint: ResMut<CameraTint>, args: Res<crate::Args>) {
    let Some(painters) = painters else { return };
    if crate::render::fog::queries_restarted(ride.as_deref(), &mut seen) {
        tint.0.iter_mut().for_each(|q| q.restart());
    }
    // Each view's camera's query (effects records 6 and 7), as the fog's.
    for (query, place) in tint.0.iter_mut().zip(view_places(&ride, &cameras, &args)) {
        let Some((eye, location)) = place else { continue };
        query.at(painters.0.get(&location), eye.0, eye.1);
    }
}

/// Gives every 3D camera a [`ScreenTint`], as the fog's.
fn attach_tint(mut commands: Commands, cameras: Query<Entity, (With<Camera3d>, Without<ScreenTint>)>, args: Res<crate::Args>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    for e in &cameras {
        commands.entity(e).insert(ScreenTint::default());
    }
}

/// Each view's values as `vfx_view_settings_apply` takes them: through the
/// getters `0x2EE898`–`0x2EEA78`, which give (1, 1, 1, 0, 0, 0), no tint,
/// while a cinematic's cue list holds an interval (gp+0xA88).
fn update_tint(tint: Res<CameraTint>, ride: Option<Res<crate::ride::Ride>>, mut cameras: Query<(&mut ScreenTint, Has<crate::views::SecondView>)>) {
    let cued = ride.is_some_and(|r| r.cine.nis.snow_off);
    for (mut screen, second) in &mut cameras {
        screen.0 = Tint::new(if cued { [1.0, 1.0, 1.0, 0.0, 0.0, 0.0] } else { tint.0[usize::from(second)].values });
    }
}

/// The pass's uniform: the colours' GS bytes.
#[derive(Component, ShaderType, Clone)]
pub struct TintUniform {
    multiply: Vec4,
    add: Vec4,
    enabled: u32,
    pad: UVec3,
    /// The view's rectangle (`crate::views::view_rect`).
    rect: Vec4,
}

impl SyncComponent for ScreenTint {
    type Target = TintUniform;
}

impl ExtractComponent for ScreenTint {
    type QueryData = (&'static ScreenTint, Option<&'static Camera>);
    type QueryFilter = With<Camera3d>;
    type Out = TintUniform;

    fn extract_component((item, camera): QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        let rect = crate::views::view_rect(camera);
        let colour = |c: [u32; 3]| Vec4::new(c[0] as f32, c[1] as f32, c[2] as f32, 0.0);
        Some(match &item.0 {
            Some(t) => TintUniform { multiply: colour(t.multiply), add: colour(t.add), enabled: 1, pad: UVec3::ZERO, rect },
            None => TintUniform { multiply: Vec4::ZERO, add: Vec4::ZERO, enabled: 0, pad: UVec3::ZERO, rect },
        })
    }
}

#[derive(Resource)]
struct TintPipeline {
    layout: BindGroupLayoutDescriptor,
    fullscreen_shader: FullscreenShader,
    fragment_shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, fullscreen_shader: Res<FullscreenShader>, asset_server: Res<AssetServer>) {
    let entries = BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: false }), uniform_buffer::<TintUniform>(true)));
    commands.insert_resource(TintPipeline {
        layout: BindGroupLayoutDescriptor::new("screen_tint_layout", &entries),
        fullscreen_shader: fullscreen_shader.clone(),
        fragment_shader: load_embedded_asset!(asset_server.as_ref(), "tint.wgsl"),
    });
}

impl SpecializedRenderPipeline for TintPipeline {
    type Key = TextureFormat;

    fn specialize(&self, format: Self::Key) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("screen_tint_pipeline".into()),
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
struct TintPipelineId(CachedRenderPipelineId);

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<TintPipeline>>,
    pipeline: Res<TintPipeline>,
    cameras: Query<(Entity, &ExtractedView), With<TintUniform>>,
) {
    for (entity, view) in &cameras {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, view.target_format);
        commands.entity(entity).insert(TintPipelineId(id));
    }
}

/// What the pass reads of a view.
type TintView = (&'static ViewTarget, &'static TintPipelineId, &'static DynamicUniformIndex<TintUniform>, &'static TintUniform);

fn tint_pass(view: ViewQuery<TintView>, tint_pipeline: Res<TintPipeline>, pipeline_cache: Res<PipelineCache>, uniforms: Res<ComponentUniforms<TintUniform>>, mut ctx: RenderContext) {
    let (target, pipeline_id, index, uniform) = view.into_inner();
    if uniform.enabled == 0 {
        return;
    }
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline_id.0) else { return };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let post_process = target.post_process_write();
    let bind_group = ctx.render_device().create_bind_group(Some("screen_tint_bind_group"), &pipeline_cache.get_bind_group_layout(&tint_pipeline.layout), &BindGroupEntries::sequential((post_process.source, binding)));
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("screen_tint"),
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
