//! The depth fog (`docs/code/render.md`, *Full-screen passes*;
//! [`ssx3_fx::fog`]): each tick the camera's WorldPainter fog query at the
//! eye, on the location of the last patch your rider stood on (gp+0x788);
//! each frame a full-screen pass after the 3D draws that pulls every pixel
//! whose depth lies past the Z buffer's step 0xFFFF toward the fog colour
//! by the CLUT's visibility at its depth: pixel = fog + (pixel − fog) × visibility, in the GS's 8-bit
//! values (`fog_apply` `0x36AC98`).

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::camera::Projection;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use crate::mode::RaceApp;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin};
use bevy::render::render_resource::binding_types::{texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, ShaderStages, ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines, TextureFormat, TextureSampleType, TextureUsages,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget, prepare_view_targets};
use bevy::render::sync_component::SyncComponent;
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use ssx3_formats::world::painter::Painter;
use ssx3_fx::fog::{Clut, FogQuery, Projection as FogProjection};

pub struct FogPlugin;

/// The camera's WorldPainter queries (the fog, glow, tint, sun and
/// Surface): one call of `fx_view_step` in the riders' tick (its phase 9,
/// `docs/code/camera.md`), so they step after the race's step, and not
/// while the pause menu holds the world or the race waits for its views.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PainterQueries;

/// The WorldPainter's location (gp+0x788) as the riders' queries read it:
/// `fx_view_step` (`0x2ED1B8`) steps a rider's nine queries before view 0
/// writes the location, and the riders' phase 9 runs the player (view 0)
/// before the AI, so your rider's queries ask the location as the last tick
/// left it, the others' the one your rider has just written.
#[derive(Resource, Default)]
pub(crate) struct PainterBefore {
    at_start: u8,
    last: u8,
}

impl PainterBefore {
    /// The location racer `k`'s phase-9 queries ask: the tick's start's for
    /// view 0, the race's (this tick's) for the others.
    pub(crate) fn for_racer(&self, ride: &crate::ride::Ride, k: usize) -> u8 {
        if k == 0 { self.at_start } else { ride.race.painter.location }
    }
}

/// Each tick before the effects' steps: the location the last tick left.
fn painter_before(ride: Option<Res<crate::ride::Ride>>, mut before: ResMut<PainterBefore>) {
    let Some(ride) = ride else { return };
    before.at_start = before.last;
    before.last = ride.race.painter.location;
}

impl Plugin for FogPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "fog.wgsl");
        app.init_race_resource::<CameraFog>()
            .init_race_resource::<PainterBefore>()
            .add_systems(FixedPostUpdate, painter_before.before(crate::fx::trail::ground_colours).run_if(crate::ride::riders_tick))
            .add_plugins((ExtractComponentPlugin::<DepthFog>::default(), UniformComponentPlugin::<FogUniform>::default()))
            .configure_sets(FixedUpdate, PainterQueries.after(crate::ride::RaceTick).run_if(crate::world::stream::race_ticks).run_if(crate::ride::riders_tick))
            .add_systems(FixedUpdate, query_fog.in_set(PainterQueries))
            .add_systems(PostUpdate, (attach_fog, update_fog).chain().in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<FogPipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(
                Render,
                (prepare_pipelines.in_set(RenderSystems::Prepare), depth_usages.in_set(RenderSystems::PrepareViews).after(prepare_view_targets).ambiguous_with_all()),
            )
            .add_systems(Core3d, fog_pass.in_set(Core3dSystems::PostProcess).in_set(FogPass).before(tonemapping).run_if(crate::render::passes::on(crate::render::passes::Pass::Fog)));
    }
}

/// The fog's pass, which the screen tint follows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FogPass;

/// Each location's WorldPainter (`world.rs` hands them over at load).
#[derive(Resource, Default)]
pub struct Painters(pub std::collections::HashMap<u8, Painter>);

/// Each view's camera's fog query (effects records 6 and 7's `+0x04`: view
/// v's settings are record 6 + v's, `vfx_man_tick` `0x2F07C0` through the
/// table at gp+0xAD0).
#[derive(Resource, Default)]
struct CameraFog([FogQuery; 2]);

/// The fog a 3D camera draws: its CLUT (none: no fog) and how its depth
/// buffer maps to the game's Z.
#[derive(Component, Clone, Default)]
pub struct DepthFog {
    clut: Option<Clut>,
    /// The game's projection for the fog (cm).
    projection: Option<FogProjection>,
    /// Bevy's planes (cm) and whether the far one is finite
    /// (`crate::render::projection::Clipped`) or at infinity (Bevy's perspective).
    near: f32,
    far: f32,
    finite: bool,
    /// The `clean-edges` mod: the blend averaged over the pixel's samples,
    /// each by its own depth (else sample 0's, as before).
    every_sample: bool,
}

/// The game's eye and location for the camera's queries (effects record
/// 6): your rider's camera and the WorldPainter's location (gp+0x788,
/// [`ssx3_race::camera::PainterLocation`]), riding; else the free camera,
/// on Snow Jam's map.
pub fn camera_place(ride: &Option<Res<crate::ride::Ride>>, cameras: &Query<&Transform, crate::views::MainView>, args: &crate::Args) -> Option<((f32, f32), u8)> {
    match ride {
        // The race's camera asks once it is made.
        Some(r) => {
            let c = r.camera.as_ref()?;
            Some(((c.view.x, c.view.y), r.race.painter.location))
        }
        None => {
            let t = cameras.iter().next()?;
            Some(((t.translation.x * 100.0, -t.translation.z * 100.0), args.follow.unwrap_or(8)))
        }
    }
}

/// [`camera_place`] for each view: view 0's, then with a second player its
/// camera's eye (effects record 7) on the same location, gp+0x788 being one
/// for both views (written by view 0's step alone).
pub fn view_places(ride: &Option<Res<crate::ride::Ride>>, cameras: &Query<&Transform, crate::views::MainView>, args: &crate::Args) -> [Option<((f32, f32), u8)>; 2] {
    let first = camera_place(ride, cameras, args);
    let second = ride.as_ref().and_then(|r| r.second.as_ref()?.camera.as_ref().map(|c| ((c.view.x, c.view.y), r.race.painter.location)));
    [first, second]
}

/// Whether the race has restarted the WorldPainter's queries since `seen`
/// (`wp_queries_restart` `0x2C0110` from `machine_reset` `0x111890`, at any
/// rider's reset or placing: every query's next answer snaps; each system
/// asking queries keeps its own `seen`).
pub fn queries_restarted(ride: Option<&crate::ride::Ride>, seen: &mut u32) -> bool {
    let Some(r) = ride else { return false };
    std::mem::replace(seen, r.wp_restarts) != r.wp_restarts
}

fn query_fog(mut seen: Local<u32>, ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<Painters>>, cameras: Query<&Transform, crate::views::MainView>, mut fog: ResMut<CameraFog>, args: Res<crate::Args>) {
    let Some(painters) = painters else { return };
    if queries_restarted(ride.as_deref(), &mut seen) {
        fog.0.iter_mut().for_each(|q| q.restart());
    }
    for (query, place) in fog.0.iter_mut().zip(view_places(&ride, &cameras, &args)) {
        let Some((eye, location)) = place else { continue };
        query.at(painters.0.get(&location), eye.0, eye.1);
    }
}

/// Gives every 3D camera a [`DepthFog`].
fn attach_fog(mut commands: Commands, cameras: Query<Entity, (With<Camera3d>, Without<DepthFog>)>, args: Res<crate::Args>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    for e in &cameras {
        commands.entity(e).insert(DepthFog::default());
    }
}

/// The CLUT for the query's values through the camera's planes (riding,
/// the game's camera's near and far; looking round, 30 and 30,000, the
/// game's set-up), each view's camera with its own query
/// (`gfx_apply_view_settings` `0x386190`, per view).
fn update_fog(fog: Res<CameraFog>, mut cameras: Query<(&mut DepthFog, &Projection, Has<crate::views::SecondView>)>, args: Res<crate::Args>) {
    let every_sample = crate::mods::on(&args, ssx3_mods::Mod::CleanEdges);
    for (mut depth_fog, projection, second) in &mut cameras {
        depth_fog.every_sample = every_sample;
        let query = &fog.0[usize::from(second)];
        let (near, far, finite) = match projection {
            Projection::Custom(c) => match c.get::<crate::render::projection::Clipped>() {
                Some(p) => (p.near * 100.0, p.far * 100.0, true),
                None => continue,
            },
            Projection::Perspective(p) => (p.near * 100.0, p.far * 100.0, false),
            _ => continue,
        };
        let game = if finite { FogProjection::new(near, far) } else { FogProjection::new(30.0, 30000.0) };
        depth_fog.clut = Clut::build(&query.values, &game);
        depth_fog.projection = Some(game);
        (depth_fog.near, depth_fog.far, depth_fog.finite) = (near, far, finite);
    }
}

/// The pass's uniform: the CLUT's alphas one to a word, the fog colour (0–255),
/// the game's projection and Bevy's planes.
#[derive(Component, ShaderType, Clone)]
pub struct FogUniform {
    colour: Vec4,
    m22: f32,
    m32: f32,
    near: f32,
    far: f32,
    finite: u32,
    enabled: u32,
    /// 1: the blend averaged over the samples (`clean-edges`).
    every_sample: u32,
    pad: u32,
    /// The view's rectangle (`crate::views::view_rect`).
    rect: Vec4,
    alpha: [UVec4; 64],
}

impl SyncComponent for DepthFog {
    type Target = FogUniform;
}

impl ExtractComponent for DepthFog {
    type QueryData = (&'static DepthFog, Option<&'static Camera>);
    type QueryFilter = With<Camera3d>;
    type Out = FogUniform;

    fn extract_component((item, camera): QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        let mut alpha = [UVec4::ZERO; 64];
        let (colour, enabled) = match &item.clut {
            Some(clut) => {
                for (i, a) in clut.alpha.iter().enumerate() {
                    alpha[i / 4][i % 4] = u32::from(*a);
                }
                (Vec4::new(f32::from(clut.colour[0]), f32::from(clut.colour[1]), f32::from(clut.colour[2]), 0.0), 1)
            }
            None => (Vec4::ZERO, 0),
        };
        let p = item.projection.unwrap_or(FogProjection { m22: 0.0, m32: 0.0 });
        Some(FogUniform { colour, m22: p.m22, m32: p.m32, near: item.near, far: item.far, finite: u32::from(item.finite), enabled, every_sample: u32::from(item.every_sample), pad: 0, rect: crate::views::view_rect(camera), alpha })
    }
}

#[derive(Resource)]
struct FogPipeline {
    layout: BindGroupLayoutDescriptor,
    layout_msaa: BindGroupLayoutDescriptor,
    fullscreen_shader: FullscreenShader,
    fragment_shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, fullscreen_shader: Res<FullscreenShader>, asset_server: Res<AssetServer>) {
    let entries = |depth| BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: false }), depth, uniform_buffer::<FogUniform>(true)));
    commands.insert_resource(FogPipeline {
        layout: BindGroupLayoutDescriptor::new("depth_fog_layout", &entries(texture_depth_2d())),
        layout_msaa: BindGroupLayoutDescriptor::new("depth_fog_layout_msaa", &entries(texture_depth_2d_multisampled())),
        fullscreen_shader: fullscreen_shader.clone(),
        fragment_shader: load_embedded_asset!(asset_server.as_ref(), "fog.wgsl"),
    });
}

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
struct FogPipelineKey {
    target_format: TextureFormat,
    samples: u32,
}

impl SpecializedRenderPipeline for FogPipeline {
    type Key = FogPipelineKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let (layout, shader_defs): (_, Vec<ShaderDefVal>) = if key.samples > 1 { (self.layout_msaa.clone(), vec!["MULTISAMPLED".into()]) } else { (self.layout.clone(), Vec::new()) };
        RenderPipelineDescriptor {
            label: Some("depth_fog_pipeline".into()),
            layout: vec![layout],
            vertex: self.fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.fragment_shader.clone(),
                shader_defs,
                targets: vec![Some(ColorTargetState { format: key.target_format, blend: None, write_mask: ColorWrites::ALL })],
                ..default()
            }),
            ..default()
        }
    }
}

#[derive(Component)]
struct FogPipelineId(CachedRenderPipelineId);

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<FogPipeline>>,
    pipeline: Res<FogPipeline>,
    cameras: Query<(Entity, &ExtractedView, &Msaa), With<FogUniform>>,
) {
    for (entity, view, msaa) in &cameras {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, FogPipelineKey { target_format: view.target_format, samples: msaa.samples() });
        commands.entity(entity).insert(FogPipelineId(id));
    }
}

/// The pass reads the depth buffer.
fn depth_usages(mut cameras: Query<&mut Camera3d, With<FogUniform>>) {
    for mut camera in &mut cameras {
        camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
    }
}

/// What the pass reads of a view.
type FogView = (&'static ViewTarget, &'static FogPipelineId, &'static ViewDepthTexture, &'static DynamicUniformIndex<FogUniform>, &'static FogUniform, &'static Msaa);

fn fog_pass(
    view: ViewQuery<FogView>,
    fog_pipeline: Res<FogPipeline>,
    pipeline_cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<FogUniform>>,
    mut ctx: RenderContext,
) {
    let (target, pipeline_id, depth, index, uniform, msaa) = view.into_inner();
    if uniform.enabled == 0 {
        return;
    }
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline_id.0) else { return };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let post_process = target.post_process_write();
    let layout = if msaa.samples() > 1 { &fog_pipeline.layout_msaa } else { &fog_pipeline.layout };
    let bind_group = ctx.render_device().create_bind_group(Some("depth_fog_bind_group"), &pipeline_cache.get_bind_group_layout(layout), &BindGroupEntries::sequential((post_process.source, depth.view(), binding)));
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("depth_fog"),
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
