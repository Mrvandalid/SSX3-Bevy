//! The falling snow (`docs/code/effects.md`, *Snowfall*; [`ssx3_fx::snow`]):
//! each tick the camera's weather query at the eye and the six boxes'
//! wind and fall; each frame the boxes follow the camera and lay out their
//! flakes, drawn the way the kind-5 VU routine hands them to the GS: `sfal`
//! sprites facing the screen, half a side the box's half-size (cm) at the
//! flake's depth, MODULATEd by the flake's colour, blended (Cs − Cd) × As +
//! Cd, depth-tested GREATER without writing it, on the game's layer 7:
//! after the depth fog, before the light glow and the screen tint.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::camera::Projection;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, SpecializedRenderPipeline, SpecializedRenderPipelines,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use ssx3_fx::snow::{Snowfall, View, WeatherQuery};
use crate::mode::RaceApp;

use crate::render::fog::{FogPass, Painters, view_places};
use crate::render::glow::GlowPass;

pub struct SnowPlugin;

impl Plugin for SnowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "snow.wgsl");
        app.init_race_resource::<ViewWeather>().add_systems(OnEnter(crate::mode::AppState::Race), setup).add_systems(FixedLast, tick.before(crate::fx::splash::SplashTick).run_if(crate::ride::riders_tick)).add_systems(PostUpdate, (depth_usages, lay_out.after(bevy::transform::TransformSystems::Propagate)).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedSnow>()
            .init_gpu_resource::<SpecializedRenderPipelines<SnowPipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, snow_pass.in_set(Core3dSystems::PostProcess).in_set(SnowPass).after(FogPass).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Snow)));
    }
}

/// The falling snow's pass in the render schedule (layer 7's kind-5 draw;
/// the spray, on the same layer, comes before it).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SnowPass;

/// Each view's camera's weather query (effects records 6 and 7's `+0x20`),
/// the boxes (a set a view with two players) and this frame's flakes, a list
/// a view. The boxes' gusts draw from the effects' generator
/// (gp+0xA24), which the riders' effects share (`crate::fx::trail::Trails`).
#[derive(Resource)]
struct Snow {
    query: [WeatherQuery; 2],
    fall: Snowfall,
    flakes: [Vec<SnowFlake>; 2],
    /// Each view's screen transform (`ssx3_fx::snow::screen_transform`).
    frames: [[f32; 4]; 2],
}

/// Each view's weather as the falling snow's query read it this tick (none
/// for a view without a place): `snowfall_tick` hands its weather 0 to that
/// view's lens (`0x2F4058`, `crate::fx::splash`).
#[derive(Resource, Default)]
pub(crate) struct ViewWeather(pub(crate) [Option<[f32; 19]>; 2]);

/// A flake to draw: its centre (Bevy metres), half its side (metres), its
/// GS colour and whether its centre must lie in the view.
#[derive(Clone, Copy)]
struct SnowFlake {
    centre: Vec3,
    half: f32,
    rgba: [u8; 4],
    clipped: bool,
}

/// `sfal` (`data/textures/particle.ssh`, the renderer's texture 8), with
/// the GS's values.
#[derive(Resource)]
struct SnowArt(Handle<Image>);

fn setup(mut commands: Commands, args: Res<crate::Args>, setup: Option<Res<crate::mode::RaceSetup>>, mut images: ResMut<Assets<Image>>, mut clock: ResMut<crate::rand_clock::RandClock>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    // The boxes' seeds are `rand_clock`'s; a second set with two players.
    let players = setup.as_deref().map_or(1, |s| crate::views::players(&args, s));
    commands.insert_race_resource(Snow { query: [WeatherQuery::default(); 2], fall: Snowfall::new(players, || clock.draw()), flakes: [Vec::new(), Vec::new()], frames: [[0.0; 4]; 2] });
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/PARTICLE.SSH")) else { return };
    let Some((k, img)) = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default().into_iter().enumerate().find(|(_, i)| i.short_name == "sfal") else { return };
    let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    commands.insert_race_resource(SnowArt(crate::mods::hd::add_effect(&mut images, image, || crate::mods::hd::texture_key("PARTICLE.SSH", k))));
}

/// `snowfall_tick`, in object group 2 after the riders' tick (`FixedLast`,
/// the SnowFall object ahead of the splashes: `gamemodule_load` makes it
/// after them and the object manager puts each new object first, `0x3546D0`):
/// each view's camera's weather at its eye, on the location of the last
/// patch your rider stood on (gp+0x788), then each box's step.
#[allow(clippy::too_many_arguments)]
fn tick(
    mut seen: Local<u32>,
    ride: Option<Res<crate::ride::Ride>>,
    painters: Option<Res<Painters>>,
    cameras: Query<&Transform, crate::views::MainView>,
    snow: Option<ResMut<Snow>>,
    args: Res<crate::Args>,
    mut trails: ResMut<crate::fx::trail::Trails>,
    mut view_weather: ResMut<ViewWeather>,
) {
    let (Some(painters), Some(mut snow)) = (painters, snow) else { return };
    let places = view_places(&ride, &cameras, &args);
    if places[0].is_none() {
        return;
    }
    let snow = &mut *snow;
    if crate::render::fog::queries_restarted(ride.as_deref(), &mut seen) {
        snow.query.iter_mut().for_each(|q| q.restart());
    }
    let mut weather = [None; 2];
    for ((w, query), place) in weather.iter_mut().zip(&mut snow.query).zip(places) {
        let Some((eye, location)) = place else { continue };
        *w = Some(query.at(painters.0.get(&location), eye.0, eye.1));
    }
    // gp+0xA88: a cinematic's cue list holds the snow off.
    let cued = ride.as_ref().is_some_and(|r| r.cine.nis.snow_off);
    let views = ride.as_ref().map_or(1, |r| crate::views::count(r));
    snow.fall.tick(&weather, views, cued, &mut trails.rand);
    view_weather.0 = weather;
}

/// A Bevy vector in game axes (x, y, z) = Bevy (x, −z, y).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// `snowfall_draw` (`0x2E5D30`), per view drawn: the view's boxes follow its
/// camera's movement and lay out their flakes around its eye.
#[allow(clippy::type_complexity)]
fn lay_out(
    cameras: Query<(&GlobalTransform, &Projection, &Camera, Has<crate::views::SecondView>), Or<(crate::views::MainView, With<crate::views::SecondView>)>>,
    screen: Option<Res<crate::render::screen::Screen>>,
    snow: Option<ResMut<Snow>>,
) {
    let Some(mut snow) = snow else { return };
    let snow = &mut *snow;
    for f in &mut snow.flakes {
        f.clear();
    }
    let views = if cameras.iter().any(|(.., c, second)| second && c.is_active) { 2 } else { 1 };
    let (top, height) = screen.map_or((0.0, 1.0), |s| (s.window.top, s.window.height));
    for (v, frame) in snow.frames.iter_mut().enumerate() {
        *frame = ssx3_fx::snow::screen_transform(views, v, top, height);
    }
    let mut first = true;
    for (camera, projection, c, second) in &cameras {
        // Player 1's first camera (as before) and player 2's while drawn.
        if second && !c.is_active || !second && !std::mem::take(&mut first) {
            continue;
        }
        let (near, far) = match projection {
            Projection::Custom(c) => c.get::<crate::render::projection::Clipped>().map_or((30.0, 30000.0), |p| (p.near * 100.0, p.far * 100.0)),
            _ => (30.0, 30000.0),
        };
        let eye = game(camera.translation()) * 100.0;
        let view = View { forward: game(camera.forward().into()), near, far };
        let v = usize::from(second);
        let flakes = snow.fall.draw(v, eye, &view);
        snow.flakes[v] = flakes
            .into_iter()
            .map(|f| SnowFlake { centre: crate::world::to_bevy((eye + f.pos).to_array()), half: f.half / 100.0, rgba: f.rgba, clipped: f.clipped })
            .collect();
    }
}

/// The pass reads the scene's depth for its test.
fn depth_usages(mut cameras: Query<&mut Camera3d>, snow: Option<Res<Snow>>) {
    if snow.is_none() {
        return;
    }
    for mut camera in &mut cameras {
        if camera.depth_texture_usages.0 & TextureUsages::TEXTURE_BINDING.bits() == 0 {
            camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        }
    }
}

/// A sprite corner: the flake's centre, the corner (±1, ±1), its (u, v),
/// its colour (R, G, B, A as the GS's bytes), half its side and its kind:
/// 0 a sprite placed in the GPU's floats (`crate::fx::points`), 1 a flake of
/// kind 0 (clipped by its centre), 2 one of kind 1 (not clipped), both
/// placed in the GS's 12.4 coordinates.
pub(crate) type SnowVertex = [f32; 13];

#[derive(Resource, Default)]
struct ExtractedSnow {
    /// Each view's.
    vertices: [Vec<SnowVertex>; 2],
    frames: [[f32; 4]; 2],
    texture: Option<AssetId<Image>>,
}

fn extract(snow: Extract<Option<Res<Snow>>>, art: Extract<Option<Res<SnowArt>>>, mut out: ResMut<ExtractedSnow>) {
    for v in &mut out.vertices {
        v.clear();
    }
    out.texture = art.as_ref().map(|a| a.0.id());
    let Some(snow) = snow.as_ref() else { return };
    out.frames = snow.frames;
    for (out, flakes) in out.vertices.iter_mut().zip(&snow.flakes) {
    for f in flakes {
        let p = f.centre;
        let [r, g, b, a] = f.rgba.map(f32::from);
        // From the corner right and up with (0, 0) to the one left and down
        // with (1, 1), as the routine's sprite.
        let kind = if f.clipped { 1.0 } else { 2.0 };
        let v = |cx: f32, cy: f32, u: f32, w: f32| [p.x, p.y, p.z, cx, cy, u, w, r, g, b, a, f.half, kind];
        let (a0, a1, b0, b1) = (v(1.0, 1.0, 0.0, 0.0), v(-1.0, 1.0, 1.0, 0.0), v(1.0, -1.0, 0.0, 1.0), v(-1.0, -1.0, 1.0, 1.0));
        out.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
    }
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[derive(Resource)]
pub(crate) struct SnowPipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    texture_layout_msaa: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    let textures = |depth| BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering), depth));
    commands.insert_resource(SnowPipeline {
        view_layout: BindGroupLayoutDescriptor::new("snow_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX, uniform_buffer_sized(false, Some(std::num::NonZeroU64::new(96).unwrap())))),
        texture_layout: BindGroupLayoutDescriptor::new("snow_texture_layout", &textures(texture_depth_2d())),
        texture_layout_msaa: BindGroupLayoutDescriptor::new("snow_texture_layout_msaa", &textures(texture_depth_2d_multisampled())),
        shader: load_embedded_asset!(asset_server.as_ref(), "snow.wgsl"),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SnowKey {
    format: TextureFormat,
    /// The depth texture's samples (the pass draws into the resolved frame).
    samples: u32,
}

impl SpecializedRenderPipeline for SnowPipeline {
    type Key = SnowKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        // (Cs − Cd) × As + Cd; the frame's alpha kept.
        let blend = BlendState {
            color: BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add },
            alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
        };
        let (texture_layout, shader_defs): (_, Vec<ShaderDefVal>) =
            if key.samples > 1 { (self.texture_layout_msaa.clone(), vec!["MULTISAMPLED".into()]) } else { (self.texture_layout.clone(), Vec::new()) };
        RenderPipelineDescriptor {
            label: Some("snow_pipeline".into()),
            layout: vec![self.view_layout.clone(), texture_layout],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<SnowVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        VertexAttribute { format: VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 12, shader_location: 1 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 20, shader_location: 2 },
                        VertexAttribute { format: VertexFormat::Float32x4, offset: 28, shader_location: 3 },
                        VertexAttribute { format: VertexFormat::Float32, offset: 44, shader_location: 4 },
                        VertexAttribute { format: VertexFormat::Float32, offset: 48, shader_location: 5 },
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
pub(crate) struct SnowPipelineId(CachedRenderPipelineId);

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<SnowPipeline>>, pipeline: Res<SnowPipeline>, views: Query<(Entity, &ExtractedView, &Msaa)>) {
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, SnowKey { format: view.target_format, samples: msaa.samples() });
        commands.entity(entity).insert(SnowPipelineId(id));
    }
}

/// What the pass reads of a view.
pub(crate) type SnowView = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static SnowPipelineId, &'static Msaa, Option<&'static bevy::render::camera::ExtractedCamera>, Has<crate::views::SecondView>);

#[allow(clippy::too_many_arguments)]
fn snow_pass(view: ViewQuery<SnowView>, snow: Res<ExtractedSnow>, snow_pipeline: Res<SnowPipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, ctx: RenderContext) {
    let at = (view.entity(), 0);
    let second = view.into_inner();
    let vertices = &snow.vertices[usize::from(second.6)];
    let frame = snow.frames[usize::from(second.6)];
    sprites_pass("snowfall", second, vertices, frame, snow.texture, &snow_pipeline, &pipeline_cache, &images, (at, &mut kept, &queue), ctx);
}

/// Draws `vertices` (sprites facing the screen, as the snow's) with
/// `texture` into a view's frame, testing its depth GREATER and blending
/// (Cs − Cd) × As + Cd (`crate::fx::points` shares it), the snow's placed through
/// the view's screen transform `frame` (`ssx3_fx::snow::screen_transform`);
/// nothing to draw, no pass.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sprites_pass(
    label: &'static str,
    (extracted, target, depth, id, msaa, camera, _): (&ExtractedView, &ViewTarget, &ViewDepthTexture, &SnowPipelineId, &Msaa, Option<&bevy::render::camera::ExtractedCamera>, bool),
    vertices: &[SnowVertex],
    frame: [f32; 4],
    texture: Option<AssetId<Image>>,
    snow_pipeline: &SnowPipeline,
    pipeline_cache: &PipelineCache,
    images: &RenderAssets<GpuImage>,
    (at, kept, queue): (crate::render::pass_buffers::At, &mut crate::render::pass_buffers::PassBuffers, &bevy::render::renderer::RenderQueue),
    mut ctx: RenderContext,
) {
    if vertices.is_empty() {
        return;
    }
    let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0) else { return };
    let Some(texture) = texture.and_then(|id| images.get(id)) else { return };
    let clip_from_world = extracted.clip_from_world.unwrap_or_else(|| extracted.clip_from_view * extracted.world_from_view.to_matrix().inverse());
    // The view's matrix and its projection's x and y scales.
    let p = extracted.clip_from_view;
    let mut uniform = clip_from_world.to_cols_array().to_vec();
    uniform.extend_from_slice(&[p.x_axis.x, p.y_axis.y, 0.0, 0.0]);
    uniform.extend_from_slice(&frame);
    let device = ctx.render_device().clone();
    let view_buffer = kept.write(&device, queue, at, "snow_view", BufferUsages::UNIFORM, &bytes(&uniform), true);
    let buffer = kept.write(&device, queue, at, "snow_vertices", BufferUsages::VERTEX, &bytes(vertices.as_flattened()), false);
    let view_group = kept.group(at, "snow_view", &view_buffer, || device.create_bind_group(Some("snow_view"), &pipeline_cache.get_bind_group_layout(&snow_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding())));
    let layout = if msaa.samples() > 1 { &snow_pipeline.texture_layout_msaa } else { &snow_pipeline.texture_layout };
    let texture_group = device.create_bind_group(Some("snow_texture"), &pipeline_cache.get_bind_group_layout(layout), &BindGroupEntries::sequential((&texture.texture_view, &texture.sampler, depth.view())));
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some(label), color_attachments: &[Some(target.get_unsampled_color_attachment())], ..default() });
    crate::views::set_viewport(&mut pass, camera);
    pass.set_vertex_buffer(0, buffer.slice(..));
    pass.set_bind_group(0, &view_group, &[]);
    pass.set_bind_group(1, &texture_group, &[]);
    pass.set_render_pipeline(pipeline);
    pass.draw(0..vertices.len() as u32, 0..1);
}
