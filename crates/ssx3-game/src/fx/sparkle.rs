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
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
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
        app.init_race_resource::<Sparkles>().add_systems(OnEnter(crate::mode::AppState::Race), load_art).add_systems(FixedUpdate, query_surface.in_set(crate::render::fog::PainterQueries)).add_systems(PostUpdate, scatter.after(bevy::transform::TransformSystems::Propagate).after(crate::render::tess::TessSet).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedSparkles>()
            .init_gpu_resource::<SpecializedRenderPipelines<SparklePipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, sparkle_pass.after(crate::fx::trail::TrailPass).after(bevy::core_pipeline::core_3d::main_transparent_pass_3d).in_set(Core3dSystems::MainPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Sparkles)));
    }
}

/// Each view's camera's Surface setting (view records 6 and 7, the
/// graphics manager's per-view `+0xAC`, `vfx_view_settings_apply`) and this
/// frame's sparkles in each view: place (Bevy metres) and alpha.
#[derive(Resource, Default)]
struct Sparkles {
    surface: [SurfaceQuery; 2],
    points: [Vec<(Vec3, u8)>; 2],
}

/// `gltr` (`data/textures/effects.ssh`, the renderer's effect texture 68,
/// gfx+0x64), with the GS's values.
#[derive(Resource)]
struct SparkleArt(Handle<Image>);

fn load_art(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/EFFECTS.SSH")) else { return };
    let Some((k, img)) = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default().into_iter().enumerate().find(|(_, i)| i.short_name == "gltr") else { return };
    let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    commands.insert_race_resource(SparkleArt(crate::mods::hd::add_effect(&mut images, image, || crate::mods::hd::texture_key("EFFECTS.SSH", k))));
}

/// Each view's camera's Surface query, as its fog query is asked
/// (`crate::render::fog`).
fn query_surface(mut seen: Local<u32>, ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<crate::render::fog::Painters>>, cameras: Query<&Transform, crate::views::MainView>, mut sparkles: ResMut<Sparkles>, args: Res<crate::Args>) {
    let Some(painters) = painters else { return };
    if crate::render::fog::queries_restarted(ride.as_deref(), &mut seen) {
        sparkles.surface.iter_mut().for_each(|q| q.restart());
    }
    for (query, place) in sparkles.surface.iter_mut().zip(crate::render::fog::view_places(&ride, &cameras, &args)) {
        let Some((eye, location)) = place else { continue };
        query.at(painters.0.get(&location), eye.0, eye.1);
    }
}

/// A Bevy vector in game axes (x, y, z) = Bevy (x, −z, y).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// This frame's sparkles at each view's camera (`sparkles_draw_all`
/// `0x38D4B8`, `bezier_draw_sparkles`, in each view's draw): the flagged
/// patches of the view's 8 × 8 list and its mixed patches with an edge of 8,
/// in that order (`crate::render::tess`: at most 50 and 75, of the patches the
/// view's cull kept), their count by size and the view's Surface setting,
/// lit by the camera's up axis through the sparkle matrix.
#[allow(clippy::type_complexity)]
fn scatter(
    terrain: Option<Res<crate::fx::trail::Terrain>>,
    tess: Option<Res<crate::render::tess::TerrainTess>>,
    cameras: Query<(&GlobalTransform, &Projection), crate::views::MainView>,
    second: Query<(&GlobalTransform, &Projection, &Camera), With<crate::views::SecondView>>,
    mut sparkles: ResMut<Sparkles>,
) {
    for p in &mut sparkles.points {
        p.clear();
    }
    let (Some(terrain), Some(tess)) = (terrain, tess) else { return };
    let views = if second.single().is_ok_and(|(.., c)| c.is_active) { 2 } else { 1 };
    if let Some((camera, projection)) = cameras.iter().next() {
        sparkles.points[0] = view_sparkles(&terrain, &tess.lists, camera, projection, views, sparkles.surface[0].value);
    }
    if let (Ok((camera, projection, c)), Some(lists)) = (second.single(), tess.second.as_ref())
        && c.is_active
    {
        sparkles.points[1] = view_sparkles(&terrain, &lists.lists, camera, projection, views, sparkles.surface[1].value);
    }
}

/// One view's sparkles ([`scatter`]).
fn view_sparkles(terrain: &crate::fx::trail::Terrain, lists: &ssx3_fx::patch_lists::Lists, camera: &GlobalTransform, projection: &Projection, views: usize, surface: f32) -> Vec<(Vec3, u8)> {
    let Some((fov, _)) = crate::render::projection::fov_aspect(projection) else { return Vec::new() };
    let (near, far) = match projection {
        Projection::Custom(c) => c.get::<crate::render::projection::Clipped>().map_or((30.0, 30000.0), |p| (p.near * 100.0, p.far * 100.0)),
        _ => (30.0, 30000.0),
    };
    let eye = game(camera.translation()) * 100.0;
    let (right, up, forward) = (game(camera.right().into()), game(camera.up().into()), game(camera.forward().into()));
    // The game's 4:3 picture: y scale 1/tan(the vertical half-angle), x
    // three quarters of it on a view the frame's width (a half-width view's
    // the same angle across, so twice that), each × the screen window's
    // scale (`render_set_projection` `0x376798`, while its mode is 0–2: the
    // widescreen modes' and the letterbox's); then the guard band's.
    let sy = 1.0 / (fov * 0.5).tan();
    let [wx, wy] = crate::render::projection::scale(projection);
    let (gx, gy) = sparkle::guard_band(views);
    let clip_z = sparkle::clip_z_row(right.z, up.z, forward.z, 0.75 * views as f32 * sy * wx * gx, sy * wy * gy, near, far);
    let light = sparkle::light_direction(&sparkle::sparkle_matrix(eye), clip_z);
    let mut points = Vec::new();
    for patch in lists.finest().filter_map(|f| terrain.0.patch(f.patch as usize)) {
        if !sparkle::flagged(patch) {
            continue;
        }
        let n = sparkle::count(patch, surface);
        points.extend(sparkle::scatter(patch, n, light).into_iter().map(|s| (crate::world::to_bevy(s.pos.to_array()), s.alpha)));
    }
    points
}

/// A sprite corner: the sparkle's place, the corner (±1, ±1), its (u, v)
/// and the vertex alpha.
type SparkleVertex = [f32; 8];

#[derive(Resource, Default)]
struct ExtractedSparkles {
    /// Each view's.
    vertices: [Vec<SparkleVertex>; 2],
    texture: Option<AssetId<Image>>,
}

fn extract(sparkles: Extract<Res<Sparkles>>, art: Extract<Option<Res<SparkleArt>>>, mut out: ResMut<ExtractedSparkles>) {
    for v in &mut out.vertices {
        v.clear();
    }
    out.texture = art.as_ref().map(|a| a.0.id());
    for (out, points) in out.vertices.iter_mut().zip(&sparkles.points) {
    for &(p, a) in points {
        // From the corner at +half with (0, 0) to the one at −half with
        // (1, 1), as the routine's sprite.
        let v = |cx: f32, cy: f32, u: f32, w: f32| [p.x, p.y, p.z, cx, cy, u, w, f32::from(a)];
        let (a0, a1, b0, b1) = (v(1.0, 1.0, 0.0, 0.0), v(-1.0, 1.0, 1.0, 0.0), v(1.0, -1.0, 0.0, 1.0), v(-1.0, -1.0, 1.0, 1.0));
        out.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
    }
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

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<SparklePipeline>>, pipeline: Res<SparklePipeline>, views: Query<(Entity, &ExtractedView, &Msaa)>) {
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, SparkleKey { format: view.target_format, samples: msaa.samples() });
        commands.entity(entity).insert(SparklePipelineId(id));
    }
}

/// What the pass reads of a view.
type SparkleView = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static SparklePipelineId, Option<&'static bevy::render::camera::ExtractedCamera>, Has<crate::views::SecondView>);

#[allow(clippy::too_many_arguments)]
fn sparkle_pass(view: ViewQuery<SparkleView>, sparkles: Res<ExtractedSparkles>, sparkle_pipeline: Res<SparklePipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, mut ctx: RenderContext) {
    let at = (view.entity(), 0);
    let (extracted, target, depth, id, camera, second) = view.into_inner();
    let points = &sparkles.vertices[usize::from(second)];
    if points.is_empty() {
        return;
    }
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
    let view_buffer = kept.write(&device, &queue, at, "sparkle_view", BufferUsages::UNIFORM, &bytes(&uniform), true);
    let vertices = kept.write(&device, &queue, at, "sparkle_vertices", BufferUsages::VERTEX, &bytes(points.as_flattened()), false);
    let view_group = kept.group(at, "sparkle_view", &view_buffer, || device.create_bind_group(Some("sparkle_view"), &pipeline_cache.get_bind_group_layout(&sparkle_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding())));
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
    pass.draw(0..points.len() as u32, 0..1);
}
