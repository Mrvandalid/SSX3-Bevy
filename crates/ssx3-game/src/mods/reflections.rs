//! The `reflections` mod (`docs/mods.md`; options in
//! `ssx3_mods::reflections`): the GS materials' environment passes (the
//! models with material flags 0x20 or 0x60, the terrain patches with 0x20
//! or 0x40) take the scene seen along the reflected ray in place of the
//! map's texel, keeping the rest of the game's pass (the vertex colour's
//! MODULATE, the alpha mask, the addition).
//!
//! - **The capture**: after the depth fog, before the light glow, the main
//!   view's picture is drawn into [`SCENE`] at a share of its size, with
//!   each pixel's view depth (metres) in alpha (`reflect_capture.wgsl`),
//!   every frame or every `rate` frames.
//! - **The rays**: the materials (`gs.rs`: models, terrain, its shadows'
//!   redraw; bindings 19–21, the same for all) march the reflected ray
//!   through the last capture, projected by its frame's camera ([`PARAMS`]),
//!   so a capture a few frames old still lines up (`reflections.wgsl`).
//!
//! With the mod off [`PARAMS`] is zeros and [`SCENE`] one texel: the shaders
//! read the table's first word and return the map's texel; nothing is
//! extracted, so no capture pass runs.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::camera::CameraUpdateSystems;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::ecs::query::QueryItem;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState, ColorWrites, Extent3d, FilterMode, FragmentState, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType, SpecializedRenderPipeline,
    SpecializedRenderPipelines, StoreOp, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::storage::ShaderBuffer;
use bevy::render::sync_component::SyncComponent;
use bevy::render::texture::GpuImage;
use bevy::render::view::{Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use bevy::transform::TransformSystems;
use ssx3_mods::{Mod, reflections};

use crate::render::fog::FogPass;
use crate::render::glow::GlowPass;
use crate::render::gs::{ModelMaterial, TerrainMaterial, TerrainShadowMaterial};

/// The capture: RGB the picture, A the view depth (m).
pub const SCENE: Handle<Image> = bevy::asset::uuid_handle!("5a0d7e21-93c4-4b8f-a6e2-1f4c8b7d3e95");
/// The rays' table (`reflections.wgsl`, `Reflect`): zeros with the mod off.
pub const PARAMS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("c4e8b237-1d6a-4f90-8b3e-7a2f5d9c1e64");
const FORMAT: TextureFormat = TextureFormat::Rgba16Float;
/// The table's size: three vectors and a matrix.
const PARAMS_BYTES: usize = 112;
/// How far a ray is marched (m).
const REACH: f32 = 120.0;

pub struct ReflectionsPlugin;

impl Plugin for ReflectionsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "reflect_capture.wgsl");
        bevy::shader::load_shader_library!(app, "reflections.wgsl");
        app.init_resource::<State>()
            .add_plugins((ExtractComponentPlugin::<ReflectCapture>::default(), UniformComponentPlugin::<CaptureUniform>::default()))
            .add_systems(Startup, add_assets)
            .add_systems(PostUpdate, update.after(TransformSystems::Propagate).after(CameraUpdateSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<CapturePipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, (prepare_pipelines.in_set(RenderSystems::Prepare), depth_usages.in_set(RenderSystems::PrepareViews).ambiguous_with_all()))
            .add_systems(Core3d, capture_pass.in_set(Core3dSystems::PostProcess).after(FogPass).before(GlowPass));
    }
}

fn add_assets(mut buffers: ResMut<Assets<ShaderBuffer>>, mut images: ResMut<Assets<Image>>) {
    let _ = buffers.insert(PARAMS.id(), ShaderBuffer::new(&[0_u8; PARAMS_BYTES], RenderAssetUsages::default()));
    let _ = images.insert(SCENE.id(), scene_image(1, 1));
}

/// The capture's image: rendered into, sampled linearly, clamped.
fn scene_image(w: u32, h: u32) -> Image {
    let mut image = Image::new_fill(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, &[0; 8], FORMAT, RenderAssetUsages::RENDER_WORLD);
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_DST;
    image.sampler = ImageSampler::linear();
    image
}

/// The main world's side.
#[derive(Resource, Default)]
struct State {
    /// The capture's size, (0, 0) before one is made.
    size: (u32, u32),
    /// The camera of the last frame captured (clip from world).
    last: Option<Mat4>,
    /// Frames since the mod was turned on.
    frame: u32,
    /// The table as last written.
    table: Vec<u8>,
}

/// The main view's capture this frame (on its camera; extracted only while
/// it captures).
#[derive(Component, Clone, PartialEq)]
pub struct ReflectCapture {
    capture: bool,
    uniform: CaptureUniform,
}

/// The capture pass's uniform (`reflect_capture.wgsl`).
#[derive(Component, ShaderType, Clone, PartialEq)]
pub struct CaptureUniform {
    /// The viewport on the target (x, y, width, height; pixels).
    rect: Vec4,
    /// The target's size (pixels).
    target_size: Vec4,
    /// View space from clip space.
    view_from_clip: Mat4,
}

impl SyncComponent for ReflectCapture {
    type Target = CaptureUniform;
}

impl ExtractComponent for ReflectCapture {
    type QueryData = &'static ReflectCapture;
    type QueryFilter = With<Camera3d>;
    type Out = CaptureUniform;

    fn extract_component(item: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        item.capture.then(|| item.uniform.clone())
    }
}

/// What `update` reads of the 3D cameras.
type MainCamera = (Entity, &'static Camera, &'static GlobalTransform, Option<&'static mut ReflectCapture>);

/// The table, the capture's size and the camera's capture for the frame.
#[allow(clippy::too_many_arguments)]
fn update(
    mut commands: Commands,
    args: Res<crate::Args>,
    mut state: ResMut<State>,
    mut cameras: Query<MainCamera, (With<Camera3d>, Without<crate::views::SecondView>)>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut models: ResMut<Assets<ModelMaterial>>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut shadows: ResMut<Assets<TerrainShadowMaterial>>,
) {
    let on = crate::mods::on(&args, Mod::Reflections) && !args.plain && args.anim.is_none();
    // The main view: the active 3D camera drawn first (the split screen's
    // second view keeps the game's maps: the shader compares viewports).
    let main = if on { cameras.iter().filter(|c| c.1.is_active).min_by_key(|c| c.1.order).map(|c| c.0) } else { None };
    for (e, _, _, capture) in &cameras {
        if capture.is_some() && Some(e) != main {
            commands.entity(e).remove::<ReflectCapture>();
        }
    }
    let mut table = vec![0_u8; PARAMS_BYTES];
    let viewed = main.and_then(|e| cameras.get_mut(e).ok()).and_then(|(e, camera, transform, capture)| {
        let rect = camera.physical_viewport_rect()?;
        let target = camera.physical_target_size()?;
        Some((e, camera.clip_from_view(), transform.to_matrix(), rect, target, capture))
    });
    match viewed {
        Some((e, clip_from_view, world_from_view, rect, target, capture)) => {
            let p = reflections::params(&args.mod_options);
            let size = reflections::capture_size(rect.width(), rect.height(), p.scale);
            if state.size != size {
                // A capture of a new size: every material bound again.
                let _ = images.insert(SCENE.id(), scene_image(size.0, size.1));
                rebind(&mut models, &mut terrains, &mut shadows);
                state.size = size;
                state.last = None;
                state.frame = 0;
            }
            if let Some(m) = state.last {
                let words: Vec<f32> = [1.0, p.steps as f32, REACH, p.strength, p.game_map, size.0 as f32, size.1 as f32, 0.0]
                    .into_iter()
                    .chain([rect.min.x as f32, rect.min.y as f32, rect.width() as f32, rect.height() as f32])
                    .chain(m.to_cols_array())
                    .collect();
                table = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            }
            let now = reflections::captures(state.frame, p.rate);
            state.frame = state.frame.wrapping_add(1);
            let want = ReflectCapture {
                capture: now,
                uniform: CaptureUniform {
                    rect: Vec4::new(rect.min.x as f32, rect.min.y as f32, rect.width() as f32, rect.height() as f32),
                    target_size: Vec4::new(target.x as f32, target.y as f32, 0.0, 0.0),
                    view_from_clip: clip_from_view.inverse(),
                },
            };
            match capture {
                Some(mut c) => {
                    c.set_if_neq(want);
                }
                None => {
                    commands.entity(e).insert(want);
                }
            }
            if now {
                state.last = Some(clip_from_view * world_from_view.inverse());
            }
        }
        None => {
            state.last = None;
            state.frame = 0;
        }
    }
    if table != state.table
        && let Some(mut b) = buffers.get_mut(PARAMS.id())
    {
        b.data = Some(table.clone());
        state.table = table;
    }
}

/// Every GS material bound again (a capture of a new size is a new texture).
fn rebind(models: &mut Assets<ModelMaterial>, terrains: &mut Assets<TerrainMaterial>, shadows: &mut Assets<TerrainShadowMaterial>) {
    for (_, m) in models.iter_mut() {
        m.reflect_scene = SCENE;
    }
    for (_, m) in terrains.iter_mut() {
        m.reflect_scene = SCENE;
    }
    for (_, m) in shadows.iter_mut() {
        m.reflect_scene = SCENE;
    }
}

#[derive(Resource)]
struct CapturePipeline {
    /// The picture, the sampler, the depth (single, multisampled), the
    /// uniform.
    layout: [BindGroupLayoutDescriptor; 2],
    sampler: Sampler,
    fullscreen_shader: FullscreenShader,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, fullscreen_shader: Res<FullscreenShader>, asset_server: Res<AssetServer>, device: Res<RenderDevice>) {
    let layout = |ms: bool| {
        let depth = if ms { texture_depth_2d_multisampled() } else { texture_depth_2d() };
        BindGroupLayoutDescriptor::new(
            "reflect_capture_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering), depth, uniform_buffer::<CaptureUniform>(true)),
            ),
        )
    };
    commands.insert_resource(CapturePipeline {
        layout: [layout(false), layout(true)],
        sampler: device.create_sampler(&SamplerDescriptor { label: Some("reflect_capture_sampler"), mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..default() }),
        fullscreen_shader: fullscreen_shader.clone(),
        shader: load_embedded_asset!(asset_server.as_ref(), "reflect_capture.wgsl"),
    });
}

impl SpecializedRenderPipeline for CapturePipeline {
    /// Whether the depth is multisampled.
    type Key = bool;

    fn specialize(&self, multisampled: bool) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("reflect_capture_pipeline".into()),
            layout: vec![self.layout[usize::from(multisampled)].clone()],
            vertex: self.fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                shader_defs: if multisampled { vec!["MULTISAMPLED".into()] } else { Vec::new() },
                entry_point: Some("capture_scene".into()),
                targets: vec![Some(ColorTargetState { format: FORMAT, blend: None, write_mask: ColorWrites::ALL })],
            }),
            ..default()
        }
    }
}

#[derive(Component)]
struct CapturePipelineId(CachedRenderPipelineId);

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<CapturePipeline>>,
    pipeline: Res<CapturePipeline>,
    cameras: Query<(Entity, &Msaa), With<CaptureUniform>>,
) {
    for (entity, msaa) in &cameras {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, msaa.samples() > 1);
        commands.entity(entity).insert(CapturePipelineId(id));
    }
}

/// The capture reads the depth buffer.
fn depth_usages(mut cameras: Query<&mut Camera3d, With<CaptureUniform>>) {
    for mut camera in &mut cameras {
        camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
    }
}

type CaptureView = (&'static ViewTarget, &'static ViewDepthTexture, &'static CapturePipelineId, &'static DynamicUniformIndex<CaptureUniform>, &'static Msaa);

fn capture_pass(
    view: ViewQuery<CaptureView>,
    capture: Res<CapturePipeline>,
    pipeline_cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<CaptureUniform>>,
    images: Res<RenderAssets<GpuImage>>,
    mut ctx: RenderContext,
) {
    let (target, depth, id, index, msaa) = view.into_inner();
    let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0) else { return };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let Some(scene) = images.get(SCENE.id()) else { return };
    let layout = pipeline_cache.get_bind_group_layout(&capture.layout[usize::from(msaa.samples() > 1)]);
    let bind_group = ctx.render_device().create_bind_group(Some("reflect_capture_bind_group"), &layout, &BindGroupEntries::sequential((target.main_texture_view(), &capture.sampler, depth.view(), binding)));
    let color = [Some(RenderPassColorAttachment { view: &scene.texture_view, depth_slice: None, resolve_target: None, ops: Operations { load: LoadOp::Clear(Default::default()), store: StoreOp::Store } })];
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor { label: Some("reflect_capture"), color_attachments: &color, depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bind_group, &[index.index()]);
    pass.draw(0..3, 0..1);
}
