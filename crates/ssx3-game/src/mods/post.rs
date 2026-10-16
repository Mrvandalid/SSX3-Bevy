//! The `post` pack's mods (`docs/mods.md`): `bloom` and
//! `ambient-occlusion`, today's post-processing over the game's picture.
//!
//! Both are passes of the 3D views' own, on the picture the GS's passes
//! leave (8-bit, sRGB-encoded: no HDR). A view gets a [`PostFx`] with the
//! mods' parameters each frame; with neither mod on it is extracted as
//! nothing, so no uniform, no texture and no pass exists for it and the
//! picture is the game's. The 2D (the HUD, the menus) is drawn by other
//! cameras, which never get one.
//!
//! - **Ambient occlusion** runs first in the post-processing, before the
//!   depth fog (so the fog lays over it as over the lit picture): the
//!   occlusion from the depth into a texture of its own ([`AO_FORMAT`]),
//!   then a depth-aware blur of it multiplied into the picture. Where no
//!   depth was written (the sky, cleared) nothing changes.
//! - **Bloom** runs after the game's light glow, before the screen tint and
//!   the lightning's flash: the picture above the threshold down a chain of
//!   halved levels ([`BLOOM_FORMAT`], linear light), back up with a tent,
//!   then laid over the picture.

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin};
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BindGroupLayoutEntryBuilder, BlendComponent, BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FilterMode, FragmentState, LoadOp, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
    ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines, StoreOp, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::sync_component::SyncComponent;
use bevy::render::texture::TextureCache;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget, prepare_view_targets};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use ssx3_mods::{Mod, ambient_occlusion, bloom};

use crate::render::fog::FogPass;
use crate::render::glow::GlowPass;
use crate::render::tint::TintPass;

/// The bloom's levels: linear light, past 1 where they add up.
const BLOOM_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
/// The picture's brightness over 16 × 16 pixels, for the bloom's local
/// contrast.
const MEAN_FORMAT: TextureFormat = TextureFormat::R16Float;
/// The occlusion before its blur: 1 open, 0 shut.
const AO_FORMAT: TextureFormat = TextureFormat::R8Unorm;

pub struct PostPlugin;

impl Plugin for PostPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "post_bloom.wgsl");
        embedded_asset!(app, "post_ao.wgsl");
        app.add_plugins((ExtractComponentPlugin::<PostFx>::default(), UniformComponentPlugin::<PostUniform>::default()))
            .add_systems(PostUpdate, (attach, update).chain().in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<PostPipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(
                Render,
                (prepare_pipelines.in_set(RenderSystems::Prepare), depth_usages.in_set(RenderSystems::PrepareViews).after(prepare_view_targets).ambiguous_with_all()),
            )
            .add_systems(Core3d, (ao_pass.in_set(Core3dSystems::PostProcess).before(FogPass), bloom_pass.in_set(Core3dSystems::PostProcess).after(GlowPass).before(TintPass).before(tonemapping)));
    }
}

/// A 3D view's post-processing: each mod's parameters, none while it is off.
#[derive(Component, Clone, Default, PartialEq)]
pub struct PostFx {
    bloom: Option<bloom::Params>,
    ao: Option<ambient_occlusion::Params>,
}

/// Gives every 3D camera a [`PostFx`] (as the depth fog's, `fog.rs`).
fn attach(mut commands: Commands, cameras: Query<Entity, (With<Camera3d>, Without<PostFx>)>, args: Res<crate::Args>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    for e in &cameras {
        commands.entity(e).insert(PostFx::default());
    }
}

/// The mods' parameters from the run's mods and options (the overlay may
/// change them mid-race).
fn update(mut cameras: Query<&mut PostFx>, args: Res<crate::Args>) {
    let want = PostFx {
        bloom: crate::mods::on(&args, Mod::Bloom).then(|| bloom::params(&args.mod_options)),
        ao: crate::mods::on(&args, Mod::AmbientOcclusion).then(|| ambient_occlusion::params(&args.mod_options)),
    };
    for mut fx in &mut cameras {
        fx.set_if_neq(want.clone());
    }
}

/// The passes' uniform.
#[derive(Component, ShaderType, Clone)]
pub struct PostUniform {
    /// Intensity × the levels' norm, threshold, additive (1) or screen,
    /// the levels (0: the bloom off).
    bloom: Vec4,
    /// Strength, radius (m), samples (0: the occlusion off), the
    /// projection's y scale.
    ao: Vec4,
    /// Each coarser level's share as the tent adds it (the boost's), the
    /// local contrast's margin.
    bloom_scale: Vec4,
    /// The view's rectangle (`crate::views::view_rect`).
    rect: Vec4,
    /// View space from clip space (the camera's projection inverted).
    view_from_clip: Mat4,
}

impl SyncComponent for PostFx {
    type Target = PostUniform;
}

impl ExtractComponent for PostFx {
    type QueryData = (&'static PostFx, Option<&'static Camera>);
    type QueryFilter = With<Camera3d>;
    type Out = PostUniform;

    fn extract_component((item, camera): QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        // Neither mod on: nothing in the render world, no pass.
        if item.bloom.is_none() && item.ao.is_none() {
            return None;
        }
        let camera = camera?;
        let size = camera.physical_target_size().unwrap_or(UVec2::ONE);
        let (bloom, bloom_scale) = match item.bloom {
            Some(b) => {
                // The chain starts at half the target's size.
                let levels = bloom::levels(size.x, size.y);
                (Vec4::new(b.intensity * bloom::norm(levels, b.level_scale), b.threshold, f32::from(u8::from(b.additive)), levels as f32), Vec4::new(b.level_scale, b.contrast, 0.0, 0.0))
            }
            None => (Vec4::ZERO, Vec4::ZERO),
        };
        let clip_from_view = camera.clip_from_view();
        let ao = match item.ao {
            Some(a) => Vec4::new(a.strength, a.radius, a.samples as f32, clip_from_view.y_axis.y),
            None => Vec4::ZERO,
        };
        Some(PostUniform { bloom, ao, bloom_scale, rect: crate::views::view_rect(Some(camera)), view_from_clip: clip_from_view.inverse() })
    }
}

/// Which draw a pipeline makes.
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
enum Pass {
    /// The picture's brightness over 16 × 16 pixels.
    BloomMean,
    /// The picture above the threshold into the bloom's first level.
    BloomFirst,
    /// A level halved into the next.
    BloomDown,
    /// A level's tent added to the finer one (blend: × the constant, +).
    BloomUp,
    /// The bloom laid over the picture.
    BloomComposite,
    /// The occlusion from the depth.
    Ao,
    /// The occlusion blurred and multiplied into the picture.
    AoComposite,
}

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
struct PostKey {
    pass: Pass,
    format: TextureFormat,
    multisampled: bool,
}

#[derive(Resource)]
struct PostPipeline {
    /// A level: its texture, the sampler, the uniform, the mean brightness
    /// (read by the first level only).
    level: BindGroupLayoutDescriptor,
    /// The picture, the first level, the sampler, the uniform.
    bloom_composite: BindGroupLayoutDescriptor,
    /// The depth, the uniform (single, multisampled).
    ao: [BindGroupLayoutDescriptor; 2],
    /// The picture, the occlusion, the depth, the uniform.
    ao_composite: [BindGroupLayoutDescriptor; 2],
    sampler: Sampler,
    fullscreen_shader: FullscreenShader,
    bloom_shader: Handle<Shader>,
    ao_shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, fullscreen_shader: Res<FullscreenShader>, asset_server: Res<AssetServer>, device: Res<RenderDevice>) {
    let filtered = || texture_2d(TextureSampleType::Float { filterable: true });
    let plain = || texture_2d(TextureSampleType::Float { filterable: false });
    let uniform = || uniform_buffer::<PostUniform>(true);
    let depth = |ms: bool| -> BindGroupLayoutEntryBuilder { if ms { texture_depth_2d_multisampled() } else { texture_depth_2d() } };
    let level = BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (filtered(), sampler(SamplerBindingType::Filtering), uniform(), filtered()));
    let bloom_composite = BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (plain(), filtered(), sampler(SamplerBindingType::Filtering), uniform()));
    let ao = |ms| BindGroupLayoutDescriptor::new("post_ao_layout", &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (depth(ms), uniform())));
    let ao_composite = |ms| BindGroupLayoutDescriptor::new("post_ao_composite_layout", &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (plain(), plain(), depth(ms), uniform())));
    commands.insert_resource(PostPipeline {
        level: BindGroupLayoutDescriptor::new("post_bloom_level_layout", &level),
        bloom_composite: BindGroupLayoutDescriptor::new("post_bloom_composite_layout", &bloom_composite),
        ao: [ao(false), ao(true)],
        ao_composite: [ao_composite(false), ao_composite(true)],
        sampler: device.create_sampler(&SamplerDescriptor { label: Some("post_bloom_sampler"), mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..default() }),
        fullscreen_shader: fullscreen_shader.clone(),
        bloom_shader: load_embedded_asset!(asset_server.as_ref(), "post_bloom.wgsl"),
        ao_shader: load_embedded_asset!(asset_server.as_ref(), "post_ao.wgsl"),
    });
}

impl SpecializedRenderPipeline for PostPipeline {
    type Key = PostKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let ms = usize::from(key.multisampled);
        let (layout, shader, entry) = match key.pass {
            Pass::BloomMean => (self.level.clone(), &self.bloom_shader, "mean"),
            Pass::BloomFirst => (self.level.clone(), &self.bloom_shader, "down_first"),
            Pass::BloomDown => (self.level.clone(), &self.bloom_shader, "down"),
            Pass::BloomUp => (self.level.clone(), &self.bloom_shader, "up"),
            Pass::BloomComposite => (self.bloom_composite.clone(), &self.bloom_shader, "composite"),
            Pass::Ao => (self.ao[ms].clone(), &self.ao_shader, "occlusion"),
            Pass::AoComposite => (self.ao_composite[ms].clone(), &self.ao_shader, "composite"),
        };
        let mut shader_defs: Vec<ShaderDefVal> = if key.multisampled { vec!["MULTISAMPLED".into()] } else { Vec::new() };
        if matches!(key.pass, Pass::BloomComposite | Pass::AoComposite) {
            shader_defs.push("COMPOSITE".into());
        }
        // The tent adds onto the finer level, scaled by the blend constant.
        let blend = (key.pass == Pass::BloomUp).then_some(BlendState {
            color: BlendComponent { src_factor: BlendFactor::Constant, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
            alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
        });
        RenderPipelineDescriptor {
            label: Some("post_pipeline".into()),
            layout: vec![layout],
            vertex: self.fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                shader_defs,
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState { format: key.format, blend, write_mask: ColorWrites::ALL })],
            }),
            ..default()
        }
    }
}

/// A view's pipelines: the bloom's four, the occlusion's two, the bloom's
/// mean.
#[derive(Component)]
struct PostPipelineIds([CachedRenderPipelineId; 7]);

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<PostPipeline>>,
    pipeline: Res<PostPipeline>,
    cameras: Query<(Entity, &ExtractedView, &Msaa), With<PostUniform>>,
) {
    for (entity, view, msaa) in &cameras {
        let multisampled = msaa.samples() > 1;
        let mut id = |pass, format| pipelines.specialize(&pipeline_cache, &pipeline, PostKey { pass, format, multisampled });
        let ids = [
            id(Pass::BloomFirst, BLOOM_FORMAT),
            id(Pass::BloomDown, BLOOM_FORMAT),
            id(Pass::BloomUp, BLOOM_FORMAT),
            id(Pass::BloomComposite, view.target_format),
            id(Pass::Ao, AO_FORMAT),
            id(Pass::AoComposite, view.target_format),
            id(Pass::BloomMean, MEAN_FORMAT),
        ];
        commands.entity(entity).insert(PostPipelineIds(ids));
    }
}

/// The occlusion reads the depth buffer.
fn depth_usages(mut cameras: Query<(&mut Camera3d, &PostUniform)>) {
    for (mut camera, uniform) in &mut cameras {
        if uniform.ao.z > 0.0 {
            camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        }
    }
}

/// A colour attachment, cleared first or loaded (the tent adds onto it).
fn attachment(view: &TextureView, clear: bool) -> RenderPassColorAttachment<'_> {
    let load = if clear { LoadOp::Clear(Default::default()) } else { LoadOp::Load };
    RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: Operations { load, store: StoreOp::Store } }
}

fn pass_descriptor<'a>(label: &'static str, color: &'a [Option<RenderPassColorAttachment<'a>>]) -> RenderPassDescriptor<'a> {
    RenderPassDescriptor { label: Some(label), color_attachments: color, depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None }
}

/// What the passes read of a view.
type PostView = (&'static ViewTarget, &'static ViewDepthTexture, &'static PostPipelineIds, &'static DynamicUniformIndex<PostUniform>, &'static PostUniform, &'static Msaa);

fn ao_pass(
    view: ViewQuery<PostView>,
    post: Res<PostPipeline>,
    pipeline_cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<PostUniform>>,
    mut texture_cache: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (target, depth, ids, index, uniform, msaa) = view.into_inner();
    if uniform.ao.z <= 0.0 {
        return;
    }
    let (Some(occlusion), Some(composite)) = (pipeline_cache.get_render_pipeline(ids.0[4]), pipeline_cache.get_render_pipeline(ids.0[5])) else { return };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let ms = usize::from(msaa.samples() > 1);
    let size = target.main_texture().size();
    let ao = texture_cache.get(
        &device,
        TextureDescriptor {
            label: Some("post_ao"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: AO_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    );
    {
        let bind_group = ctx.render_device().create_bind_group(Some("post_ao_bind_group"), &pipeline_cache.get_bind_group_layout(&post.ao[ms]), &BindGroupEntries::sequential((depth.view(), binding.clone())));
        let color = [Some(attachment(&ao.default_view, true))];
        let mut pass = ctx.command_encoder().begin_render_pass(&pass_descriptor("post_ao", &color));
        pass.set_pipeline(occlusion);
        pass.set_bind_group(0, &bind_group, &[index.index()]);
        pass.draw(0..3, 0..1);
    }
    let post_process = target.post_process_write();
    let bind_group = ctx.render_device().create_bind_group(
        Some("post_ao_composite_bind_group"),
        &pipeline_cache.get_bind_group_layout(&post.ao_composite[ms]),
        &BindGroupEntries::sequential((post_process.source, &ao.default_view, depth.view(), binding)),
    );
    let color = [Some(attachment(post_process.destination, true))];
    let mut pass = ctx.command_encoder().begin_render_pass(&pass_descriptor("post_ao_composite", &color));
    pass.set_pipeline(composite);
    pass.set_bind_group(0, &bind_group, &[index.index()]);
    pass.draw(0..3, 0..1);
}

fn bloom_pass(
    view: ViewQuery<PostView>,
    post: Res<PostPipeline>,
    pipeline_cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<PostUniform>>,
    mut texture_cache: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (target, _, ids, index, uniform, _) = view.into_inner();
    let levels = uniform.bloom.w as u32;
    if levels == 0 {
        return;
    }
    let pipeline = |k: usize| pipeline_cache.get_render_pipeline(ids.0[k]);
    let (Some(first), Some(down), Some(up), Some(composite), Some(mean_pipeline)) = (pipeline(0), pipeline(1), pipeline(2), pipeline(3), pipeline(6)) else {
        return;
    };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let size = target.main_texture().size();
    let chain = texture_cache.get(
        &device,
        TextureDescriptor {
            label: Some("post_bloom"),
            size: Extent3d { width: (size.width / 2).max(1), height: (size.height / 2).max(1), depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: BLOOM_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    );
    let mean = texture_cache.get(
        &device,
        TextureDescriptor {
            label: Some("post_bloom_mean"),
            size: Extent3d { width: size.width.div_ceil(16), height: size.height.div_ceil(16), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: MEAN_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    );
    let level = |k: u32| chain.texture.create_view(&TextureViewDescriptor { base_mip_level: k, mip_level_count: Some(1), ..default() });
    let views: Vec<TextureView> = (0..levels).map(level).collect();
    let layout = pipeline_cache.get_bind_group_layout(&post.level);
    let post_process = target.post_process_write();
    // The surroundings' brightness (its fourth binding unread: the first
    // level, not written by it).
    {
        let bind_group = ctx.render_device().create_bind_group(Some("post_bloom_bind_group"), &layout, &BindGroupEntries::sequential((post_process.source, &post.sampler, binding.clone(), &views[0])));
        let color = [Some(attachment(&mean.default_view, true))];
        let mut pass = ctx.command_encoder().begin_render_pass(&pass_descriptor("post_bloom_mean", &color));
        pass.set_pipeline(mean_pipeline);
        pass.set_bind_group(0, &bind_group, &[index.index()]);
        pass.draw(0..3, 0..1);
    }
    // Down: the picture above the floor, then each level halved.
    for k in 0..levels as usize {
        let source = if k == 0 { post_process.source } else { &views[k - 1] };
        let bind_group = ctx.render_device().create_bind_group(Some("post_bloom_bind_group"), &layout, &BindGroupEntries::sequential((source, &post.sampler, binding.clone(), &mean.default_view)));
        let color = [Some(attachment(&views[k], true))];
        let mut pass = ctx.command_encoder().begin_render_pass(&pass_descriptor("post_bloom_down", &color));
        pass.set_pipeline(if k == 0 { first } else { down });
        pass.set_bind_group(0, &bind_group, &[index.index()]);
        pass.draw(0..3, 0..1);
    }
    // Up: each level's tent added to the finer one, × the boost's scale.
    let scale = uniform.bloom_scale.x;
    for k in (1..levels as usize).rev() {
        let bind_group = ctx.render_device().create_bind_group(Some("post_bloom_bind_group"), &layout, &BindGroupEntries::sequential((&views[k], &post.sampler, binding.clone(), &mean.default_view)));
        let color = [Some(attachment(&views[k - 1], false))];
        let mut pass = ctx.command_encoder().begin_render_pass(&pass_descriptor("post_bloom_up", &color));
        pass.set_pipeline(up);
        pass.set_bind_group(0, &bind_group, &[index.index()]);
        pass.set_blend_constant(LinearRgba::gray(scale).into());
        pass.draw(0..3, 0..1);
    }
    let bind_group = ctx.render_device().create_bind_group(
        Some("post_bloom_composite_bind_group"),
        &pipeline_cache.get_bind_group_layout(&post.bloom_composite),
        &BindGroupEntries::sequential((post_process.source, &views[0], &post.sampler, binding)),
    );
    let color = [Some(attachment(post_process.destination, true))];
    let mut pass = ctx.command_encoder().begin_render_pass(&pass_descriptor("post_bloom_composite", &color));
    pass.set_pipeline(composite);
    pass.set_bind_group(0, &bind_group, &[index.index()]);
    pass.draw(0..3, 0..1);
}
