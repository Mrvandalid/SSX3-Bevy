//! The snow's sparkles (`docs/code/render.md`, *Sparkles*;
//! [`ssx3_fx::sparkle`]): each frame the near flagged patches' sparkles,
//! drawn after the trails (the game's layer 4) the way `sparkles_draw_all`
//! (`0x38D4B8`) sets the GS up: `gltr` sprites at most 3 pixels across a
//! half, MODULATEd by the vertex alpha, blended Cd × As + Cd (ALPHA_1 mode
//! 21: the snow brightened under them), depth tested GEQUAL without writing
//! it; their alpha test (GREATER 92, AFAIL FB_ONLY) drops only depth writes,
//! so it changes nothing.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::camera::Projection;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use crate::mode::RaceApp;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferInitDescriptor, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    CompareFunction, DepthBiasState, DepthStencilState, Extent3d, FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages,
    SpecializedRenderPipeline, SpecializedRenderPipelines, StencilState, StoreOp, TextureDimension, TextureFormat, TextureSampleType, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use ssx3_fx::sparkle::{self, SurfaceQuery};

pub struct SparklePlugin;

impl Plugin for SparklePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "sparkle.wgsl");
        app.init_race_resource::<Sparkles>().add_systems(OnEnter(crate::mode::AppState::Race), load_art).add_systems(FixedUpdate, query_surface).add_systems(PostUpdate, scatter.after(bevy::transform::TransformSystems::Propagate).after(crate::tess::TessSet).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedSparkles>()
            .init_gpu_resource::<SpecializedRenderPipelines<SparklePipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, sparkle_pass.after(crate::trail::TrailPass).in_set(Core3dSystems::MainPass).run_if(crate::passes::on(crate::passes::Pass::Sparkles)));
    }
}

/// The camera's Surface setting (view record 6, gfx+0xC4) and this frame's
/// sparkles: place (Bevy metres) and alpha.
#[derive(Resource, Default)]
struct Sparkles {
    surface: SurfaceQuery,
    points: Vec<(Vec3, u8)>,
}

/// `gltr` (`data/textures/effects.ssh`, the renderer's effect texture 68,
/// gfx+0x64), with the GS's values.
#[derive(Resource)]
struct SparkleArt(Handle<Image>);

fn load_art(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = std::fs::read(extracted.join("DATA/TEXTURES/EFFECTS.SSH")) else { return };
    let Some(img) = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default().into_iter().find(|i| i.short_name == "gltr") else { return };
    let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    commands.insert_race_resource(SparkleArt(images.add(image)));
}

/// The camera's Surface query, as its fog query is asked (`crate::fog`).
fn query_surface(ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<crate::fog::Painters>>, cameras: Query<&Transform, crate::views::MainView>, mut sparkles: ResMut<Sparkles>, args: Res<crate::Args>) {
    let Some(painters) = painters else { return };
    let (eye, location) = match &ride {
        Some(r) => {
            let Some(c) = &r.camera else { return };
            ((c.view.x, c.view.y), r.race.painter.location)
        }
        None => {
            let Some(t) = cameras.iter().next() else { return };
            ((t.translation.x * 100.0, -t.translation.z * 100.0), args.follow.unwrap_or(8))
        }
    };
    sparkles.surface.at(painters.0.get(&location), eye.0, eye.1);
}

/// A Bevy vector in game axes (x, y, z) = Bevy (x, −z, y).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// This frame's sparkles at the camera (`sparkles_draw_all` `0x38D4B8`,
/// `bezier_draw_sparkles`): the flagged patches of the frame's 8 × 8 list
/// and its mixed patches with an edge of 8, in that order (`crate::tess`:
/// at most 50 and 75, of the patches the view's cull kept), their count by
/// size and the Surface setting, lit by the camera's up axis through the
/// sparkle matrix.
fn scatter(terrain: Option<Res<crate::trail::Terrain>>, tess: Option<Res<crate::tess::TerrainTess>>, cameras: Query<(&GlobalTransform, &Projection), crate::views::MainView>, mut sparkles: ResMut<Sparkles>) {
    sparkles.points.clear();
    let (Some(terrain), Some(tess), Some((camera, projection))) = (terrain, tess, cameras.iter().next()) else { return };
    let Some((fov, _)) = crate::projection::fov_aspect(projection) else { return };
    let (near, far) = match projection {
        Projection::Custom(c) => c.get::<crate::projection::Clipped>().map_or((30.0, 30000.0), |p| (p.near * 100.0, p.far * 100.0)),
        _ => (30.0, 30000.0),
    };
    let eye = game(camera.translation()) * 100.0;
    let (right, up, forward) = (game(camera.right().into()), game(camera.up().into()), game(camera.forward().into()));
    // The game's 4:3 picture: y scale 1/tan(the vertical half-angle), x
    // three quarters of it.
    let sy = 1.0 / (fov * 0.5).tan();
    let clip_z = sparkle::clip_z_row(right.z, up.z, forward.z, 0.75 * sy, sy, near, far);
    let light = sparkle::light_direction(&sparkle::sparkle_matrix(eye), clip_z);
    let surface = sparkles.surface.value;
    let mut points = Vec::new();
    for patch in tess.lists.finest().filter_map(|f| terrain.0.patch(f.patch as usize)) {
        if !sparkle::flagged(patch) {
            continue;
        }
        let n = sparkle::count(patch, surface);
        points.extend(sparkle::scatter(patch, n, light).into_iter().map(|s| (crate::world::to_bevy(s.pos.to_array()), s.alpha)));
    }
    sparkles.points = points;
}

/// A sprite corner: the sparkle's place, the corner (±1, ±1), its (u, v)
/// and the vertex alpha.
type SparkleVertex = [f32; 8];

#[derive(Resource, Default)]
struct ExtractedSparkles {
    vertices: Vec<SparkleVertex>,
    texture: Option<AssetId<Image>>,
}

fn extract(sparkles: Extract<Res<Sparkles>>, art: Extract<Option<Res<SparkleArt>>>, mut out: ResMut<ExtractedSparkles>) {
    out.vertices.clear();
    out.texture = art.as_ref().map(|a| a.0.id());
    for &(p, a) in &sparkles.points {
        // From the corner at +half with (0, 0) to the one at −half with
        // (1, 1), as the routine's sprite.
        let v = |cx: f32, cy: f32, u: f32, w: f32| [p.x, p.y, p.z, cx, cy, u, w, f32::from(a)];
        let (a0, a1, b0, b1) = (v(1.0, 1.0, 0.0, 0.0), v(-1.0, 1.0, 1.0, 0.0), v(1.0, -1.0, 0.0, 1.0), v(-1.0, -1.0, 1.0, 1.0));
        out.vertices.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[derive(Resource)]
struct SparklePipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SparklePipeline {
        view_layout: BindGroupLayoutDescriptor::new("sparkle_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX, uniform_buffer_sized(false, Some(std::num::NonZeroU64::new(80).unwrap())))),
        texture_layout: BindGroupLayoutDescriptor::new(
            "sparkle_texture_layout",
            &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering))),
        ),
        shader: load_embedded_asset!(asset_server.as_ref(), "sparkle.wgsl"),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SparkleKey {
    format: TextureFormat,
    samples: u32,
}

impl SpecializedRenderPipeline for SparklePipeline {
    type Key = SparkleKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        // Cd × As + Cd: the source as As, times the destination, plus it.
        let brighten = BlendState { color: BlendComponent { src_factor: BlendFactor::Dst, dst_factor: BlendFactor::One, operation: BlendOperation::Add }, alpha: BlendComponent::REPLACE };
        RenderPipelineDescriptor {
            label: Some("sparkle_pipeline".into()),
            layout: vec![self.view_layout.clone(), self.texture_layout.clone()],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<SparkleVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        VertexAttribute { format: VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 12, shader_location: 1 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 20, shader_location: 2 },
                        VertexAttribute { format: VertexFormat::Float32, offset: 28, shader_location: 3 },
                    ],
                }],
                ..default()
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("fragment".into()),
                targets: vec![Some(ColorTargetState { format: key.format, blend: Some(brighten), write_mask: ColorWrites::COLOR })],
                ..default()
            }),
            primitive: PrimitiveState { cull_mode: None, ..default() },
            depth_stencil: Some(DepthStencilState { format: CORE_3D_DEPTH_FORMAT, depth_write_enabled: Some(false), depth_compare: Some(CompareFunction::GreaterEqual), stencil: StencilState::default(), bias: DepthBiasState::default() }),
            multisample: MultisampleState { count: key.samples, ..default() },
            ..default()
        }
    }
}

#[derive(Component)]
struct SparklePipelineId(CachedRenderPipelineId);

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<SparklePipeline>>, pipeline: Res<SparklePipeline>, views: Query<(Entity, &ExtractedView, &Msaa), crate::views::MainView>) {
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, SparkleKey { format: view.target_format, samples: msaa.samples() });
        commands.entity(entity).insert(SparklePipelineId(id));
    }
}

/// What the pass reads of a view.
type SparkleView = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static SparklePipelineId, Option<&'static bevy::render::camera::ExtractedCamera>);

fn sparkle_pass(view: ViewQuery<SparkleView>, sparkles: Res<ExtractedSparkles>, sparkle_pipeline: Res<SparklePipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, mut ctx: RenderContext) {
    if sparkles.vertices.is_empty() {
        return;
    }
    let (extracted, target, depth, id, camera) = view.into_inner();
    let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0) else { return };
    let Some(texture) = sparkles.texture.and_then(|id| images.get(id)) else { return };
    let clip_from_world = extracted.clip_from_world.unwrap_or_else(|| extracted.clip_from_view * extracted.world_from_view.to_matrix().inverse());
    // The view's matrix and its projection's x and y scales (a sparkle is
    // 10 cm to a half at the depth it lies), and the half-size's bound: 3
    // of the 512 × 512 frame's pixels.
    let p = extracted.clip_from_view;
    let mut uniform = clip_from_world.to_cols_array().to_vec();
    uniform.extend_from_slice(&[p.x_axis.x, p.y_axis.y, sparkle::MAX_HALF / 256.0, sparkle::SIZE / 100.0]);
    let device = ctx.render_device().clone();
    let view_buffer = device.create_buffer_with_data(&BufferInitDescriptor { label: Some("sparkle_view"), contents: &bytes(&uniform), usage: BufferUsages::UNIFORM });
    let vertices = device.create_buffer_with_data(&BufferInitDescriptor { label: Some("sparkle_vertices"), contents: &bytes(sparkles.vertices.as_flattened()), usage: BufferUsages::VERTEX });
    let view_group = device.create_bind_group(Some("sparkle_view"), &pipeline_cache.get_bind_group_layout(&sparkle_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding()));
    let texture_group =
        device.create_bind_group(Some("sparkle_texture"), &pipeline_cache.get_bind_group_layout(&sparkle_pipeline.texture_layout), &BindGroupEntries::sequential((&texture.texture_view, &texture.sampler)));
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("sparkles"),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        ..default()
    });
    crate::views::set_viewport(&mut pass, camera);
    pass.set_vertex_buffer(0, vertices.slice(..));
    pass.set_bind_group(0, &view_group, &[]);
    pass.set_bind_group(1, &texture_group, &[]);
    pass.set_render_pipeline(pipeline);
    pass.draw(0..sparkles.vertices.len() as u32, 0..1);
}
