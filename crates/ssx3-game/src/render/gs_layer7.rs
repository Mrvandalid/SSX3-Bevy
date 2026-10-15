//! The world's models with flag 8 (searchlights, pin lights, the Big
//! Challenge's lights, snow streams, god rays: 506 models, 950 instances on
//! the disc), drawn as `gfx_draw_model` (`0x37DD78`) draws them: on layer 7,
//! after the depth fog and before the light glow and the screen tint
//! (`renderer_build_lists`' second group), with Z writes off, ZTST GEQUAL,
//! and each mesh added, ALPHA_1 mode 7 (Cs × As + Cd), its second pass off
//! (ALPHA_2 3); the texture MODULATEd by the instance's colours (or its
//! light set) as for any model (`docs/code/render.md`, *Models*).
//!
//! Their pieces are spawned with the others (`crate::world`, a
//! [`ModelMaterial`] marked [`ModelMaterial::layer7`]), so the scripts move
//! and hide them and the passes' switches reach them, but on a render layer
//! no camera sees; this pass gathers the visible ones each frame into world
//! space and draws them into the fogged frame, testing the scene's depth
//! itself as the other layer-7 passes do (`crate::fx::spray`).

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::{VertexAttributeValues, VertexBufferLayout};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, SpecializedRenderPipeline, SpecializedRenderPipelines, TextureFormat,
    TextureSampleType, TextureUsages, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};

use crate::render::fog::FogPass;
use crate::render::glow::GlowPass;
use crate::render::gs::ModelMaterial;

pub struct Layer7Plugin;

impl Plugin for Layer7Plugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "gs_layer7.wgsl");
        app.add_systems(PostUpdate, (mark_pieces, depth_usages).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedLayer7>()
            .init_gpu_resource::<SpecializedRenderPipelines<Layer7Pipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                (
                    // Key 0x3FF (400 m or more away): before the light
                    // points' records at that key (kind 3's rank above
                    // theirs, the default state's kind 0).
                    layer7_pass::<FAR>.in_set(Core3dSystems::PostProcess).in_set(Layer7FarPass).after(FogPass).before(Layer7Pass).before(crate::fx::snow::SnowPass).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Models)),
                    layer7_pass::<MID>.in_set(Core3dSystems::PostProcess).in_set(Layer7Pass).after(FogPass).before(crate::fx::snow::SnowPass).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Models)),
                    // A mesh whose key is 0 goes with the strips (kind 3),
                    // after the snow (kind 5).
                    layer7_pass::<NEAR>
                        .in_set(Core3dSystems::PostProcess)
                        .after(crate::fx::snow::SnowPass)
                        .before(crate::fx::ribbon::RibbonPass)
                        .before(GlowPass)
                        .run_if(crate::render::passes::on(crate::render::passes::Pass::Models)),
                ),
            );
    }
}

/// The flag-8 models' pass, on layer 7 straight after the fog; the
/// sprites' (`crate::fx::spray`) follow it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Layer7Pass;

/// The flag-8 models at the farthest key (0x3FF), before the light points
/// (`crate::fx::points`) and [`Layer7Pass`].
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Layer7FarPass;

/// The passes' bands of the sorted bucket's depth key: 0x3FF, 1–0x3FE, 0.
const FAR: u8 = 0;
const MID: u8 = 1;
const NEAR: u8 = 2;

/// A depth key's band.
fn band(key: u32) -> u8 {
    match key {
        0 => NEAR,
        0x3FF.. => FAR,
        _ => MID,
    }
}

/// The render layer the flag-8 pieces are put on: no camera has it, so
/// Bevy's own passes leave them to this one.
const UNSEEN: usize = 30;

/// A piece of a flag-8 model, drawn by this pass.
#[derive(Component)]
pub(crate) struct Layer7Piece;

/// Puts each new piece whose material is on layer 7 out of the cameras'
/// sight and marks it for this pass.
fn mark_pieces(mut commands: Commands, pieces: Query<(Entity, &MeshMaterial3d<ModelMaterial>), Added<MeshMaterial3d<ModelMaterial>>>, materials: Res<Assets<ModelMaterial>>) {
    for (entity, material) in &pieces {
        if materials.get(&material.0).is_some_and(|m| m.layer7) {
            commands.entity(entity).insert((RenderLayers::layer(UNSEEN), Layer7Piece));
        }
    }
}

/// The pass reads the scene's depth.
fn depth_usages(mut cameras: Query<&mut Camera3d>, pieces: Query<(), With<Layer7Piece>>) {
    if pieces.is_empty() {
        return;
    }
    for mut camera in &mut cameras {
        if camera.depth_texture_usages.0 & TextureUsages::TEXTURE_BINDING.bits() == 0 {
            camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        }
    }
}

/// A vertex: its world position (Bevy metres), texture coordinates (the
/// material's scroll added), GS colour (0–255 a channel, 128 for 1.0), and
/// whether the texture is clamped in S and T (material flags 0x08, 0x10),
/// and the texture's mipmap K / 16 ([`crate::render::gs::ModelParams::lod`]).
type Layer7Vertex = [f32; 12];

/// This frame's flag-8 meshes as triangles, by texture: each mesh's
/// texture, its object's origin (the depth key's point, world), the views
/// that draw it (split screen: each view's own lists and occluders,
/// `crate::render::in_view::SplitDraw`; bit 0 the first view) and its vertices.
#[derive(Resource, Default)]
struct ExtractedLayer7 {
    vertices: Vec<Layer7Vertex>,
    runs: Vec<(AssetId<Image>, Vec3, u8, std::ops::Range<u32>)>,
}

/// The kind-3 program's light routine (VU pair 279), as `gs_model.wgsl`'s
/// `light`: the set's quadratic in the normal (game axes), × 128, clamped
/// to 0–255 and truncated; alpha 128.
fn light(set: &[Vec4; 10], n: Vec3) -> [f32; 4] {
    let t = [1.0, n.x * n.x, n.y * n.y, n.z * n.z, n.x * n.y, n.z * n.x, n.y * n.z, n.x, n.y, n.z];
    let mut sum = Vec3::ZERO;
    for (c, t) in set.iter().zip(t) {
        sum += c.truncate() * 128.0 * t;
    }
    let c = sum.clamp(Vec3::ZERO, Vec3::splat(255.0)).trunc();
    [c.x, c.y, c.z, 128.0]
}

#[allow(clippy::type_complexity)]
fn extract(
    pieces: Extract<Query<(Entity, &Mesh3d, &MeshMaterial3d<ModelMaterial>, &GlobalTransform, &InheritedVisibility, Option<&crate::render::gs_sort::SortPoint>), With<Layer7Piece>>>,
    split: Extract<Option<Res<crate::render::in_view::SplitDraw>>>,
    meshes: Extract<Res<Assets<Mesh>>>,
    materials: Extract<Res<Assets<ModelMaterial>>>,
    mut out: ResMut<ExtractedLayer7>,
    mut by_texture: Local<Vec<(AssetId<Image>, Vec<Layer7Vertex>, Vec<(Vec3, u8, u32)>)>>,
) {
    out.vertices.clear();
    out.runs.clear();
    by_texture.iter_mut().for_each(|(_, v, m)| {
        v.clear();
        m.clear();
    });
    for (entity, mesh, material, transform, visible, point) in &pieces {
        let (Some(mesh), Some(material)) = (meshes.get(&mesh.0), materials.get(&material.0)) else { continue };
        if !visible.get() || material.params.off.x != 0 {
            continue;
        }
        let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { continue };
        let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uv)) => uv.as_slice(),
            _ => &[],
        };
        let colours = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(c)) => c.as_slice(),
            _ => &[],
        };
        let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(n)) => n.as_slice(),
            _ => &[],
        };
        let world_from_local = transform.to_matrix();
        let turn = Mat3::from_mat4(world_from_local) / world_from_local.x_axis.truncate().length();
        let p = &material.params;
        let clamp = [p.clamp.x as f32, p.clamp.y as f32];
        let vertex = |k: usize| -> Layer7Vertex {
            let w = world_from_local.transform_point3(Vec3::from(positions[k]));
            let uv = uvs.get(k).map_or(Vec2::ZERO, |&uv| Vec2::from(uv)) + p.uv_offset;
            // The instance's colours, or on a lit instance its set at the
            // normal (turned by the instance's rotation without its scale,
            // into game axes: Bevy's (x, y, z) is the game's (x, z, −y)).
            let rgba = match (p.lit != 0, normals.get(k), colours.get(k)) {
                (true, Some(&n), _) => {
                    let n = turn * Vec3::from(n);
                    light(&p.light, Vec3::new(n.x, -n.z, n.y))
                }
                (false, _, Some(c)) => c.map(|x| (x * 255.0).round()),
                _ => [128.0; 4],
            };
            [w.x, w.y, w.z, uv.x, uv.y, rgba[0], rgba[1], rgba[2], rgba[3], clamp[0], clamp[1], p.lod.x + p.lod.z]
        };
        let texture = material.texture.as_ref().map_or(AssetId::default(), Handle::id);
        let run = match by_texture.iter().position(|(t, _, _)| *t == texture) {
            Some(k) => k,
            None => {
                by_texture.push((texture, Vec::new(), Vec::new()));
                by_texture.len() - 1
            }
        };
        // The depth key's point: the object's origin (`gfx_draw_model`).
        let origin = match point.and_then(crate::render::gs_sort::SortPoint::object) {
            Some(local) => transform.transform_point(local),
            None => transform.translation(),
        };
        let (_, list, ends) = &mut by_texture[run];
        match mesh.indices() {
            Some(indices) => list.extend(indices.iter().map(vertex)),
            None => list.extend((0..positions.len()).map(vertex)),
        }
        // Split screen: the views whose lists keep its instance.
        let views = match split.as_deref() {
            Some(split) if split.on => (0..2).filter(|&v| !split.dropped[v].contains(&entity)).fold(0, |m, v| m | 1 << v),
            _ => crate::render::in_view::ALL_VIEWS,
        };
        ends.push((origin, views, list.len() as u32));
    }
    for (texture, vertices, ends) in by_texture.iter() {
        let base = out.vertices.len() as u32;
        out.vertices.extend_from_slice(vertices);
        let mut start = base;
        for &(origin, views, end) in ends {
            if base + end > start {
                out.runs.push((*texture, origin, views, start..base + end));
            }
            start = base + end;
        }
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[derive(Resource)]
struct Layer7Pipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    texture_layout_msaa: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    // The texture, its sampler, the scene's depth, and `sharp-textures`' sampler (`crate::mods::looks`).
    let textures = |depth| BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering), depth, sampler(SamplerBindingType::Filtering)));
    commands.insert_resource(Layer7Pipeline {
        view_layout: BindGroupLayoutDescriptor::new("layer7_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX_FRAGMENT, uniform_buffer_sized(false, Some(std::num::NonZeroU64::new(80).unwrap())))),
        texture_layout: BindGroupLayoutDescriptor::new("layer7_texture_layout", &textures(texture_depth_2d())),
        texture_layout_msaa: BindGroupLayoutDescriptor::new("layer7_texture_layout_msaa", &textures(texture_depth_2d_multisampled())),
        shader: load_embedded_asset!(asset_server.as_ref(), "gs_layer7.wgsl"),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Layer7Key {
    format: TextureFormat,
    /// The depth texture's samples (the pass draws into the resolved frame).
    samples: u32,
}

impl SpecializedRenderPipeline for Layer7Pipeline {
    type Key = Layer7Key;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        // Cs × As + Cd, Cs × As made in the shader (the GS's As reaches 2);
        // the frame's alpha kept.
        let blend = BlendState {
            color: BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
            alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
        };
        let (texture_layout, shader_defs): (_, Vec<ShaderDefVal>) =
            if key.samples > 1 { (self.texture_layout_msaa.clone(), vec!["MULTISAMPLED".into()]) } else { (self.texture_layout.clone(), Vec::new()) };
        RenderPipelineDescriptor {
            label: Some("layer7_pipeline".into()),
            layout: vec![self.view_layout.clone(), texture_layout],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<Layer7Vertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        VertexAttribute { format: VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 12, shader_location: 1 },
                        VertexAttribute { format: VertexFormat::Float32x4, offset: 20, shader_location: 2 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 36, shader_location: 3 },
                        VertexAttribute { format: VertexFormat::Float32, offset: 44, shader_location: 4 },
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
struct Layer7PipelineId(CachedRenderPipelineId);

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<Layer7Pipeline>>, pipeline: Res<Layer7Pipeline>, views: Query<(Entity, &ExtractedView, &Msaa), With<Camera3d>>) {
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, Layer7Key { format: view.target_format, samples: msaa.samples() });
        commands.entity(entity).insert(Layer7PipelineId(id));
    }
}

/// What the pass reads of a view.
type Layer7View = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static Layer7PipelineId, &'static Msaa, Option<&'static bevy::render::camera::ExtractedCamera>, Has<crate::views::SecondView>);

/// The flag-8 meshes of this view whose object's depth key (`gfx_draw_model`,
/// `crate::render::gs_sort::depth_key`) is in the band `BAND`: 0 ([`NEAR`]: within
/// 39 cm of the eye, or behind it), which the draw records' sort puts at
/// key 0 with the strips (kind 3, by texture) after the snow; 0x3FF
/// ([`FAR`]), with the light points' records, before them by the kind's
/// rank; or the others ([`MID`]), after the light points and before the
/// snow's and the strips' key-0 records.
#[allow(clippy::too_many_arguments)]
fn layer7_pass<const BAND: u8>(view: ViewQuery<Layer7View>, (layer7, looks): (Res<ExtractedLayer7>, Res<crate::mods::looks::Looks>), layer7_pipeline: Res<Layer7Pipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, mut ctx: RenderContext) {
    if layer7.vertices.is_empty() {
        return;
    }
    let at = (view.entity(), u32::from(BAND));
    let (extracted, target, depth, id, msaa, camera, second) = view.into_inner();
    let this_view = 1 << u8::from(second);
    let eye = extracted.world_from_view.translation();
    let forward = extracted.world_from_view.forward();
    let in_band = |origin: Vec3| band(crate::render::gs_sort::depth_key((origin - eye).dot(*forward), false)) == BAND;
    // The runs this pass draws, a texture's neighbours joined.
    let mut runs: Vec<(AssetId<Image>, std::ops::Range<u32>)> = Vec::new();
    for (texture, origin, views, range) in &layer7.runs {
        if !in_band(*origin) || views & this_view == 0 {
            continue;
        }
        match runs.last_mut() {
            Some((t, r)) if t == texture && r.end == range.start => r.end = range.end,
            _ => runs.push((*texture, range.clone())),
        }
    }
    if runs.is_empty() {
        return;
    }
    let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0) else { return };
    let clip_from_world = extracted.clip_from_world.unwrap_or_else(|| extracted.clip_from_view * extracted.world_from_view.to_matrix().inverse());
    let device = ctx.render_device().clone();
    // The clip matrix, then `sharp-textures`' (on, anisotropy, bias).
    let mut view_floats = clip_from_world.to_cols_array().to_vec();
    view_floats.extend(looks.sharp());
    view_floats.push(0.0);
    let view_buffer = kept.write(&device, &queue, at, "layer7_view", BufferUsages::UNIFORM, &bytes(&view_floats), true);
    let vertices = kept.write(&device, &queue, at, "layer7_vertices", BufferUsages::VERTEX, &bytes(layer7.vertices.as_flattened()), false);
    let view_group = kept.group(at, "layer7_view", &view_buffer, || device.create_bind_group(Some("layer7_view"), &pipeline_cache.get_bind_group_layout(&layer7_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding())));
    let layout = pipeline_cache.get_bind_group_layout(if msaa.samples() > 1 { &layer7_pipeline.texture_layout_msaa } else { &layer7_pipeline.texture_layout });
    let groups: Vec<_> = runs
        .iter()
        .filter_map(|(image, range)| {
            images.get(*image).map(|t| {
                let sharp = images.get(crate::mods::looks::SHARP_SAMPLER.id()).map_or(&t.sampler, |s| &s.sampler);
                (device.create_bind_group(Some("layer7_texture"), &layout, &BindGroupEntries::sequential((&t.texture_view, &t.sampler, depth.view(), sharp))), range.clone())
            })
        })
        .collect();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some("layer7_models"), color_attachments: &[Some(target.get_unsampled_color_attachment())], ..default() });
    crate::views::set_viewport(&mut pass, camera);
    pass.set_render_pipeline(pipeline);
    pass.set_vertex_buffer(0, vertices.slice(..));
    pass.set_bind_group(0, &view_group, &[]);
    for (group, range) in &groups {
        pass.set_bind_group(1, group, &[]);
        pass.draw(range.clone(), 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_routine_clamps_and_truncates() {
        // Ambient 1.5 and x 0.25: 1.5 × 128 + 0.25 × 128 × 0.5 = 208.
        let mut set = [Vec4::ZERO; 10];
        set[0] = Vec4::new(1.5, 3.0, -1.0, 0.0);
        set[7] = Vec4::new(0.25, 0.0, 0.0, 0.0);
        assert_eq!(light(&set, Vec3::new(0.5, 0.0, 0.0)), [208.0, 255.0, 0.0, 128.0]);
    }
}
