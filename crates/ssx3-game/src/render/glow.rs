//! The light glow (`docs/code/render.md`, *Full-screen passes*;
//! [`ssx3_fx::glow`]): each tick the camera's WorldPainter light-glow
//! query at the eye, on the location of the last patch your rider stood
//! on (gp+0x788, as the fog's); each frame, after the fog and before the screen tint, the frame
//! shrunk into a 256 × 256 buffer with the threshold, halved three times,
//! and the buffers whose strengths are set added back over it, in the GS's
//! 8-bit values (`glow_draw_view` `0x36C2D0`).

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
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState, ColorWrites, Extent3d, FragmentState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, ShaderStages, ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::sync_component::SyncComponent;
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use ssx3_fx::glow::{BUFFER, Glow, GlowQuery};

use crate::render::fog::{FogPass, Painters, view_places};

pub struct GlowPlugin;

impl Plugin for GlowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "glow.wgsl");
        app.init_race_resource::<CameraGlow>()
            .add_plugins((ExtractComponentPlugin::<LightGlow>::default(), UniformComponentPlugin::<GlowUniform>::default()))
            .add_systems(FixedUpdate, query_glow.in_set(crate::render::fog::PainterQueries))
            .add_systems(PostUpdate, (attach_glow, update_glow).chain().in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<GlowPipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, glow_pass.in_set(Core3dSystems::PostProcess).in_set(GlowPass).after(FogPass).before(tonemapping).run_if(crate::render::passes::on(crate::render::passes::Pass::Glow)));
    }
}

/// The glow's pass, after the fog's; the screen tint follows it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct GlowPass;

/// The camera's light-glow query (effects record 6's `+0x08`).
#[derive(Resource, Default)]
struct CameraGlow([GlowQuery; 2]);

/// The glow a 3D camera draws (none: no passes).
#[derive(Component, Clone, Default)]
pub struct LightGlow(Option<Glow>);

fn query_glow(mut seen: Local<u32>, ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<Painters>>, cameras: Query<&Transform, crate::views::MainView>, mut glow: ResMut<CameraGlow>, args: Res<crate::Args>) {
    let Some(painters) = painters else { return };
    if crate::render::fog::queries_restarted(ride.as_deref(), &mut seen) {
        glow.0.iter_mut().for_each(|q| q.restart());
    }
    // Each view's camera's query (effects records 6 and 7), as the fog's.
    for (query, place) in glow.0.iter_mut().zip(view_places(&ride, &cameras, &args)) {
        let Some((eye, location)) = place else { continue };
        query.at(painters.0.get(&location), eye.0, eye.1);
    }
}

/// Gives every 3D camera a [`LightGlow`], as the fog's.
fn attach_glow(mut commands: Commands, cameras: Query<Entity, (With<Camera3d>, Without<LightGlow>)>, args: Res<crate::Args>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    for e in &cameras {
        commands.entity(e).insert(LightGlow::default());
    }
}

fn update_glow(glow: Res<CameraGlow>, mut cameras: Query<(&mut LightGlow, Has<crate::views::SecondView>)>) {
    for (mut light, second) in &mut cameras {
        light.0 = Glow::new(glow.0[usize::from(second)].values);
    }
}

/// The passes' uniform: the GS bytes (`a`: the shrink, the threshold, its
/// FIX, a tap; `b`: the frame's FIX, enabled) and the four strengths.
#[derive(Component, ShaderType, Clone)]
pub struct GlowUniform {
    a: Vec4,
    b: Vec4,
    strengths: Vec4,
    /// The view's rectangle (`crate::views::view_rect`).
    rect: Vec4,
}

impl SyncComponent for LightGlow {
    type Target = GlowUniform;
}

impl ExtractComponent for LightGlow {
    type QueryData = (&'static LightGlow, Option<&'static Camera>);
    type QueryFilter = With<Camera3d>;
    type Out = GlowUniform;

    fn extract_component((item, camera): QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        let f = |v: u32| v as f32;
        let rect = crate::views::view_rect(camera);
        Some(match &item.0 {
            Some(g) => GlowUniform {
                a: Vec4::new(f(g.shrink), f(g.threshold), f(g.threshold_fix), f(g.tap)),
                b: Vec4::new(f(g.frame_fix), 1.0, 0.0, 0.0),
                strengths: Vec4::from_array(g.strengths.map(f)),
                rect,
            },
            None => GlowUniform { a: Vec4::ZERO, b: Vec4::ZERO, strengths: Vec4::ZERO, rect },
        })
    }
}

/// The buffers: 256 × 256 after the shrink, then 128, 64 and 32 after each
/// halving (the game's two buffers taken in turn), each holding its bytes.
#[derive(Resource)]
struct GlowBuffers([TextureView; 4]);

/// Which of the glow's draws a pipeline makes.
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
enum Pass {
    Shrink,
    Halve,
    Composite,
}

#[derive(Resource)]
struct GlowPipeline {
    layout: BindGroupLayoutDescriptor,
    layout_composite: BindGroupLayoutDescriptor,
    fullscreen_shader: FullscreenShader,
    fragment_shader: Handle<Shader>,
}

const BUFFER_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

fn init_pipeline(mut commands: Commands, fullscreen_shader: Res<FullscreenShader>, asset_server: Res<AssetServer>, device: Res<RenderDevice>) {
    let texture = || texture_2d(TextureSampleType::Float { filterable: false });
    let layout = BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture(), uniform_buffer::<GlowUniform>(true)));
    let layout_composite = BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture(), uniform_buffer::<GlowUniform>(true), texture(), texture(), texture(), texture()));
    commands.insert_resource(GlowPipeline {
        layout: BindGroupLayoutDescriptor::new("light_glow_layout", &layout),
        layout_composite: BindGroupLayoutDescriptor::new("light_glow_composite_layout", &layout_composite),
        fullscreen_shader: fullscreen_shader.clone(),
        fragment_shader: load_embedded_asset!(asset_server.as_ref(), "glow.wgsl"),
    });
    let buffer = |k: u32| {
        let side = BUFFER >> k;
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("light_glow_buffer"),
            size: Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: BUFFER_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        texture.create_view(&TextureViewDescriptor::default())
    };
    commands.insert_resource(GlowBuffers([0, 1, 2, 3].map(buffer)));
}

impl SpecializedRenderPipeline for GlowPipeline {
    type Key = (Pass, TextureFormat);

    fn specialize(&self, (pass, format): Self::Key) -> RenderPipelineDescriptor {
        let (entry, layout, shader_defs) = match pass {
            Pass::Shrink => ("shrink", self.layout.clone(), Vec::new()),
            Pass::Halve => ("halve", self.layout.clone(), Vec::new()),
            Pass::Composite => ("composite", self.layout_composite.clone(), vec!["COMPOSITE".into()]),
        };
        RenderPipelineDescriptor {
            label: Some("light_glow_pipeline".into()),
            layout: vec![layout],
            vertex: self.fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.fragment_shader.clone(),
                shader_defs,
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
            }),
            ..default()
        }
    }
}

#[derive(Component)]
struct GlowPipelineIds([CachedRenderPipelineId; 3]);

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<GlowPipeline>>,
    pipeline: Res<GlowPipeline>,
    cameras: Query<(Entity, &ExtractedView), With<GlowUniform>>,
) {
    for (entity, view) in &cameras {
        let mut id = |key| pipelines.specialize(&pipeline_cache, &pipeline, key);
        let ids = [id((Pass::Shrink, BUFFER_FORMAT)), id((Pass::Halve, BUFFER_FORMAT)), id((Pass::Composite, view.target_format))];
        commands.entity(entity).insert(GlowPipelineIds(ids));
    }
}

/// What the passes read of a view.
type GlowView = (&'static ViewTarget, &'static GlowPipelineIds, &'static DynamicUniformIndex<GlowUniform>, &'static GlowUniform);

fn glow_pass(view: ViewQuery<GlowView>, glow_pipeline: Res<GlowPipeline>, buffers: Res<GlowBuffers>, pipeline_cache: Res<PipelineCache>, uniforms: Res<ComponentUniforms<GlowUniform>>, mut ctx: RenderContext) {
    let (target, ids, index, uniform) = view.into_inner();
    if uniform.b.y == 0.0 {
        return;
    }
    let (Some(shrink), Some(halve), Some(composite)) = (pipeline_cache.get_render_pipeline(ids.0[0]), pipeline_cache.get_render_pipeline(ids.0[1]), pipeline_cache.get_render_pipeline(ids.0[2])) else { return };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let layout = pipeline_cache.get_bind_group_layout(&glow_pipeline.layout);
    let post_process = target.post_process_write();
    // The shrink and threshold, then the halvings, each into its buffer.
    for k in 0..4 {
        let source = if k == 0 { post_process.source } else { &buffers.0[k - 1] };
        let bind_group = ctx.render_device().create_bind_group(Some("light_glow_bind_group"), &layout, &BindGroupEntries::sequential((source, binding.clone())));
        let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some("light_glow_buffer"),
            color_attachments: &[Some(RenderPassColorAttachment { view: &buffers.0[k], depth_slice: None, resolve_target: None, ops: Operations::default() })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(if k == 0 { shrink } else { halve });
        pass.set_bind_group(0, &bind_group, &[index.index()]);
        pass.draw(0..3, 0..1);
    }
    // The add-backs over the frame.
    let layout = pipeline_cache.get_bind_group_layout(&glow_pipeline.layout_composite);
    let [l0, l1, l2, l3] = &buffers.0;
    let bind_group = ctx.render_device().create_bind_group(Some("light_glow_composite_bind_group"), &layout, &BindGroupEntries::sequential((post_process.source, binding, l0, l1, l2, l3)));
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("light_glow"),
        color_attachments: &[Some(RenderPassColorAttachment { view: post_process.destination, depth_slice: None, resolve_target: None, ops: Operations::default() })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(composite);
    pass.set_bind_group(0, &bind_group, &[index.index()]);
    pass.draw(0..3, 0..1);
}
