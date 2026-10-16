//! The `snow-spray` mod (`docs/mods.md`; the rules in
//! [`ssx3_mods::snow_spray`]): the boards' snow spray drawn as more, smaller
//! flakes. The spray's rings step as the game's (`crate::fx::spray`, phase
//! 11) whether the mod is on or not; at the seam where their particles
//! become sprites (`crate::fx::spray`'s `lay_out`) the mod takes them
//! instead, each with its velocity and key, and draws each as its flakes in
//! a pass of its own right after the game's layer-7 sprites: shaded by the
//! course's light set at the rider, faded against the depth behind them,
//! stretched along their motion. Nothing here draws from the game's
//! generators or writes to the game's state.

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, SpecializedRenderPipeline, SpecializedRenderPipelines,
    TextureFormat, TextureSampleType, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use ssx3_fx::spray::Spray;
use ssx3_mods::snow_spray::{self as rules, Params};

use crate::fx::spray::{SprayArt, SprayPass, Sprays};
use crate::mods::Mod;

pub struct SnowSprayPlugin;

impl Plugin for SnowSprayPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "snow_spray.wgsl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedFlakes>()
            .init_gpu_resource::<SpecializedRenderPipelines<FlakePipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                flake_pass
                    .in_set(Core3dSystems::PostProcess)
                    .after(SprayPass)
                    .before(crate::render::glow::GlowPass)
                    .run_if(crate::render::passes::on(crate::render::passes::Pass::Spray)),
            );
    }
}

/// The light sets the pass holds (a racer past them is drawn unshaded).
const SETS: usize = 8;

/// A flake to draw: its centre (Bevy metres), half its side (metres), the
/// particle's GS colour, its texture (`particle.ssh`'s index), its bound
/// (the 512-pixel frame's pixels), its velocity (m/s), its racer (for the
/// light set) and the views it is drawn in.
#[derive(Clone, Copy)]
struct Flake {
    centre: Vec3,
    half: f32,
    rgba: [u8; 4],
    texture: u32,
    cap: f32,
    velocity: Vec3,
    racer: usize,
    views: u8,
}

/// This frame's flakes, the racers' light sets shaped for them
/// ([`rules::shading`]) and the options; nothing with the mod off.
#[derive(Default)]
pub(crate) struct Fine {
    flakes: Vec<Flake>,
    sets: Vec<[[f32; 4]; 10]>,
    params: Option<Params>,
}

impl Fine {
    /// The seam (`crate::fx::spray`'s `lay_out`): with the mod on, the
    /// racers' rings' particles (`riders`: each racer in view, its spray
    /// and its views) laid out as flakes, and true, so the game's sprites
    /// for them aren't; with it off, nothing kept and false.
    pub(crate) fn lay_out<'a>(&mut self, args: &crate::Args, riders: impl Iterator<Item = (usize, &'a Spray, u8)>, lights: Option<&crate::render::rider_light::Views>) -> bool {
        self.flakes.clear();
        self.sets.clear();
        self.params = rules::params(crate::mods::on(args, Mod::SnowSpray), &args.mod_options);
        let Some(p) = self.params else { return false };
        for (k, spray, views) in riders {
            for (ring, texture, particles) in spray.particles_moving() {
                for (particle, velocity, key) in particles {
                    let centre = crate::world::to_bevy(particle.pos.to_array());
                    let half = particle.size / 100.0;
                    let rgba = (particle.colour * 128.0).to_array().map(|c| c.clamp(0.0, 255.0) as u8);
                    let velocity = crate::world::to_bevy(velocity.to_array());
                    let key = key ^ (ring as u32).wrapping_mul(0x632B_E5AB) ^ (k as u32).wrapping_mul(0x9E37_79B9);
                    self.flakes.extend(rules::flakes(key, &p).map(|f| Flake {
                        centre: centre + Vec3::from_array(f.offset) * half,
                        half: f.half * half,
                        rgba,
                        texture,
                        // Routine 320's bound, for the flake's share of the puff.
                        cap: 128.0 * f.half,
                        velocity,
                        racer: k,
                        views,
                    }));
                }
            }
        }
        if p.lighting {
            let racers = self.flakes.iter().map(|f| f.racer + 1).max().unwrap_or(0).min(SETS);
            self.sets = (0..racers).map(|k| lights.and_then(|l| l.course_set(k)).map_or(FLAT, |s| rules::shading(&s.0))).collect();
        }
        true
    }
}

/// A set that leaves a flake as it is.
const FLAT: [[f32; 4]; 10] = {
    let mut s = [[0.0; 4]; 10];
    s[0] = [1.0; 4];
    s
};

/// A flake, one instance (its six corners from the vertex index): the
/// centre, its colour (the GS's bytes), half its side, its bound (NDC), its
/// velocity and its light set (−1: none).
type FlakeVertex = [f32; 13];

/// A run: its texture, its view (none: every view), its instances.
type FlakeRun = (AssetId<Image>, Option<u8>, std::ops::Range<u32>);

#[derive(Resource, Default)]
struct ExtractedFlakes {
    vertices: Vec<FlakeVertex>,
    runs: Vec<FlakeRun>,
    /// The uniform's part after the matrices: the options, the light sets.
    tail: Vec<f32>,
}

fn extract(sprays: Extract<Res<Sprays>>, art: Extract<Option<Res<SprayArt>>>, mut out: ResMut<ExtractedFlakes>) {
    out.vertices.clear();
    out.runs.clear();
    out.tail.clear();
    let fine = &sprays.fine;
    let (Some(art), Some(p)) = (art.as_ref(), fine.params) else { return };
    if fine.flakes.is_empty() {
        return;
    }
    let all = crate::render::in_view::ALL_VIEWS;
    let views: &[Option<u8>] = if fine.flakes.iter().all(|f| f.views == all) { &[None] } else { &[Some(0), Some(1)] };
    for &view in views {
        for (key, image) in &art.0 {
            let start = out.vertices.len() as u32;
            for f in fine.flakes.iter().filter(|f| f.texture == *key && view.is_none_or(|v| f.views & 1 << v != 0)) {
                let c = f.centre;
                let [r, g, b, a] = f.rgba.map(f32::from);
                let set = if f.racer < fine.sets.len() { f.racer as f32 } else { -1.0 };
                out.vertices.push([c.x, c.y, c.z, r, g, b, a, f.half, f.cap / 256.0, f.velocity.x, f.velocity.y, f.velocity.z, set]);
            }
            let end = out.vertices.len() as u32;
            if end > start {
                out.runs.push((image.id(), view, start..end));
            }
        }
    }
    out.tail.extend_from_slice(&[f32::from(u8::from(p.lighting)), f32::from(u8::from(p.soft)), p.stretch, 0.0]);
    let mut sets = [[0.0f32; 4]; SETS * 10];
    for (k, s) in fine.sets.iter().enumerate() {
        sets[k * 10..k * 10 + 10].copy_from_slice(s);
    }
    out.tail.extend(sets.as_flattened());
}

/// The uniform: three matrices, the options, the light sets.
const UNIFORM: u64 = 3 * 64 + 16 + (SETS as u64) * 10 * 16;

#[derive(Resource)]
struct FlakePipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    texture_layout_msaa: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    let textures = |depth| BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering), depth));
    commands.insert_resource(FlakePipeline {
        view_layout: BindGroupLayoutDescriptor::new("flake_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX_FRAGMENT, uniform_buffer_sized(false, Some(std::num::NonZeroU64::new(UNIFORM).unwrap())))),
        texture_layout: BindGroupLayoutDescriptor::new("flake_texture_layout", &textures(texture_depth_2d())),
        texture_layout_msaa: BindGroupLayoutDescriptor::new("flake_texture_layout_msaa", &textures(texture_depth_2d_multisampled())),
        shader: load_embedded_asset!(asset_server.as_ref(), "snow_spray.wgsl"),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FlakeKey {
    format: TextureFormat,
    samples: u32,
}

impl SpecializedRenderPipeline for FlakePipeline {
    type Key = FlakeKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        // The game's spray blend, (Cs − Cd) × As + Cd; the frame's alpha kept.
        let colour = BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add };
        let blend = BlendState { color: colour, alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add } };
        let (texture_layout, shader_defs): (_, Vec<ShaderDefVal>) =
            if key.samples > 1 { (self.texture_layout_msaa.clone(), vec!["MULTISAMPLED".into()]) } else { (self.texture_layout.clone(), Vec::new()) };
        let attribute = |format, offset: u64, shader_location| VertexAttribute { format, offset: offset * 4, shader_location };
        RenderPipelineDescriptor {
            label: Some("snow_spray_pipeline".into()),
            layout: vec![self.view_layout.clone(), texture_layout],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<FlakeVertex>() as u64,
                    step_mode: VertexStepMode::Instance,
                    attributes: vec![
                        attribute(VertexFormat::Float32x3, 0, 0),
                        attribute(VertexFormat::Float32x4, 3, 3),
                        attribute(VertexFormat::Float32, 7, 4),
                        attribute(VertexFormat::Float32, 8, 5),
                        attribute(VertexFormat::Float32x3, 9, 6),
                        attribute(VertexFormat::Float32, 12, 7),
                    ],
                }],
                shader_defs: shader_defs.clone(),
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("fragment".into()),
                shader_defs,
                targets: vec![Some(ColorTargetState { format: key.format, blend: Some(blend), write_mask: ColorWrites::ALL })],
            }),
            primitive: PrimitiveState { cull_mode: None, ..default() },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            ..default()
        }
    }
}

#[derive(Component)]
struct FlakePipelineId(CachedRenderPipelineId);

/// The views' pipelines, only while there are flakes (none ever made with
/// the mod off).
fn prepare_pipelines(
    mut commands: Commands,
    flakes: Res<ExtractedFlakes>,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<FlakePipeline>>,
    pipeline: Option<Res<FlakePipeline>>,
    views: Query<(Entity, &ExtractedView, &Msaa), With<Camera3d>>,
) {
    let Some(pipeline) = pipeline.filter(|_| !flakes.vertices.is_empty()) else { return };
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, FlakeKey { format: view.target_format, samples: msaa.samples() });
        commands.entity(entity).insert(FlakePipelineId(id));
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

type FlakeView = (
    &'static ExtractedView,
    &'static ViewTarget,
    &'static ViewDepthTexture,
    Option<&'static FlakePipelineId>,
    &'static Msaa,
    Option<&'static bevy::render::camera::ExtractedCamera>,
    Has<crate::fx::spray::NoSprites>,
    Has<crate::views::SecondView>,
);

#[allow(clippy::too_many_arguments)]
fn flake_pass(view: ViewQuery<FlakeView>, flakes: Res<ExtractedFlakes>, flake_pipeline: Option<Res<FlakePipeline>>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, mut ctx: RenderContext) {
    if flakes.vertices.is_empty() {
        return;
    }
    let at = (view.entity(), 0);
    let (extracted, target, depth, id, msaa, camera, off, second) = view.into_inner();
    let (Some(id), Some(flake_pipeline), false) = (id, flake_pipeline, off) else { return };
    let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0) else { return };
    let this_view = u8::from(second);
    let world_from_view = extracted.world_from_view.to_matrix();
    let mut uniform = extracted.clip_from_view.to_cols_array().to_vec();
    uniform.extend_from_slice(&world_from_view.inverse().to_cols_array());
    uniform.extend_from_slice(&world_from_view.to_cols_array());
    uniform.extend_from_slice(&flakes.tail);
    let device = ctx.render_device().clone();
    let view_buffer = kept.write(&device, &queue, at, "flake_view", BufferUsages::UNIFORM, &bytes(&uniform), true);
    let vertices = kept.write(&device, &queue, at, "flake_vertices", BufferUsages::VERTEX, &bytes(flakes.vertices.as_flattened()), false);
    let view_group = kept.group(at, "flake_view", &view_buffer, || device.create_bind_group(Some("flake_view"), &pipeline_cache.get_bind_group_layout(&flake_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding())));
    let layout = pipeline_cache.get_bind_group_layout(if msaa.samples() > 1 { &flake_pipeline.texture_layout_msaa } else { &flake_pipeline.texture_layout });
    let groups: Vec<_> = flakes
        .runs
        .iter()
        .filter(|(_, view, _)| view.is_none_or(|v| v == this_view))
        .filter_map(|(image, _, range)| images.get(*image).map(|t| (device.create_bind_group(Some("flake_texture"), &layout, &BindGroupEntries::sequential((&t.texture_view, &t.sampler, depth.view()))), range.clone())))
        .collect();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some("snow_spray"), color_attachments: &[Some(target.get_unsampled_color_attachment())], ..default() });
    crate::views::set_viewport(&mut pass, camera);
    pass.set_render_pipeline(pipeline);
    pass.set_vertex_buffer(0, vertices.slice(..));
    pass.set_bind_group(0, &view_group, &[]);
    for (group, range) in &groups {
        pass.set_bind_group(1, group, &[]);
        pass.draw(0..6, range.clone());
    }
}
