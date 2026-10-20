//! Snow on the lens (`docs/code/effects.md`, *Screen splashes*;
//! [`ssx3_fx::splash`]): each tick the big landing puffs' requests
//! (`crate::fx::spray`), the snowfall at the camera (its weather 0 as the
//! falling snow's query read it, `crate::fx::snow::ViewWeather`) and the drops' step with the
//! camera's eye; each frame the drops as quads on the 640 × 480 screen
//! (stretched over the window), after the effects' strips on layer 8
//! (`crate::fx::ribbon`) and before the light glow, blended by ALPHA_1 mode 5
//! without a depth test.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use crate::mode::RaceApp;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, SpecializedRenderPipeline, SpecializedRenderPipelines,
    TextureDimension, TextureFormat, TextureSampleType, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use ssx3_fx::splash::{SCREEN, Splash, TEXTURES};
use std::collections::HashMap;
use std::ops::Range;

use crate::render::glow::GlowPass;

pub struct SplashPlugin;

impl Plugin for SplashPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "splash.wgsl");
        app.init_race_resource::<SplashRequests>().add_systems(OnEnter(crate::mode::AppState::Race), setup).add_systems(FixedLast, tick.in_set(SplashTick).run_if(crate::ride::riders_tick)).add_systems(PostUpdate, cued_reset.in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedSplash>()
            .init_gpu_resource::<SpecializedRenderPipelines<SplashPipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, splash_pass.in_set(Core3dSystems::PostProcess).in_set(SplashPass).after(crate::fx::ribbon::RibbonPass8).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Splash)));
    }
}

/// The drops' pass in the render schedule (layer 8's opaque bucket, kind
/// 0: after the air ribbon's strips, kind 3, and before the sun's sprites,
/// whose textures are lower).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SplashPass;

/// The splashes' tick in object group 2, after the snowfall's
/// (`crate::fx::snow`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SplashTick;

/// The big landing puffs' requests this tick (`splash_request(strength,
/// place)`, from `crate::fx::spray`).
#[derive(Resource, Default)]
pub(crate) struct SplashRequests(pub Vec<(f32, Vec3)>);

/// Each view's lens (`gamemodule_load` makes one for each of two views
/// whatever the players, `0x22F308`), and the
/// drops' textures (`effects.ssh`'s `ices` and `icel`, the renderer's 66
/// and 67).
#[derive(Resource)]
struct Lens {
    splash: [Splash; 2],
    art: HashMap<u8, Handle<Image>>,
}

fn setup(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/EFFECTS.SSH")) else { return };
    let decoded = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default();
    let mut art = HashMap::new();
    for (index, name) in TEXTURES {
        let Some(k) = decoded.iter().position(|i| i.short_name == name) else { continue };
        let img = &decoded[k];
        art.insert(index, crate::mods::hd::add_effect(&mut images, Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba.clone(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD), || crate::mods::hd::texture_key("EFFECTS.SSH", k)));
    }
    commands.insert_race_resource(Lens { splash: [Splash::default(), Splash::default()], art });
}

/// After the riders' effects (`FixedLast`): the requests as the riders'
/// tick made them (`splash_request` `0x2F3E40`: to each view drawn), then
/// object group 2's snowfall (`snowfall_tick` hands each view drawn its
/// weather 0 for its lens, `0x2F4058`, from its own query) and `splash_tick` (`0x2F3708`) for each view drawn with its
/// camera's eye as drawn, the effects' generator shared with the trails and
/// the spray, and `rand_clock`. The objects tick newest first and view 1's
/// lens is made after view 0's (`gamemodule_load`, `0x22F2B8`), so view 1's
/// ticks first.
#[allow(clippy::too_many_arguments)]
fn tick(
    mut stepped: Local<Option<i64>>,
    ride: Option<ResMut<crate::ride::Ride>>,
    weather: Res<crate::fx::snow::ViewWeather>,
    lens: Option<ResMut<Lens>>,
    mut requests: ResMut<SplashRequests>,
    mut trails: ResMut<crate::fx::trail::Trails>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
) {
    let asked = std::mem::take(&mut requests.0);
    let (Some(mut lens), Some(mut ride)) = (lens, ride) else { return };
    // The replay's camera reset cleared view 0's lens.
    if ride.lens_clear {
        ride.lens_clear = false;
        lens.splash[0].clear();
    }
    let eyes = [ride.camera.as_ref().map(|c| c.view), ride.second.as_ref().and_then(|s| s.camera.as_ref()).map(|c| c.view)];
    if eyes[0].is_none() {
        return;
    }
    let views = crate::views::count(&ride);
    let lens = &mut *lens;
    // A human player placed anew (`rider_place`) resets its camera's
    // controller (`cam_ctrl_reset` `0x15CD60`), which clears that view's
    // lens (`splash_clear_view` `0x2F3ED0`), before the riders' effects ask
    // for drops; player k is racer k.
    if stepped.replace(ride.race.tick) != Some(ride.race.tick) {
        for (v, splash) in lens.splash[..views].iter_mut().enumerate() {
            if ride.last.reset.contains(&v) || ride.last.placed.contains(&v) {
                splash.clear();
            }
        }
    }
    for (strength, place) in asked {
        for splash in &mut lens.splash[..views] {
            splash.request(strength, place);
        }
    }
    let cued = ride.cine.nis.snow_off;
    for (v, weather) in weather.0.iter().enumerate().take(views) {
        let Some(weather) = weather else { continue };
        // b0 (`0x2EE170`): weather 0, but 0 while a cinematic's cue list
        // holds an interval (gp+0xA88).
        lens.splash[v].snowfall(if cued { 0.0 } else { weather[0] });
    }
    for v in (0..views).rev() {
        let Some(eye) = eyes[v] else { continue };
        lens.splash[v].tick(eye, &mut trails.rand, &mut || clock.draw());
    }
}

/// `splash_draw` (`0x2F3B50`) while a cinematic's cue list holds an
/// interval (gp+0xA88, [`ssx3_race::nis::Nis::snow_off`]): each view's
/// lens reset (`0x2F36F0`) in place of its draw, each frame.
fn cued_reset(ride: Option<ResMut<crate::ride::Ride>>, lens: Option<ResMut<Lens>>) {
    let (Some(mut ride), Some(mut lens)) = (ride, lens) else { return };
    // The replay's camera reset (`crate::game_replay`) with no tick after it.
    if ride.lens_clear {
        ride.lens_clear = false;
        lens.splash[0].clear();
    }
    if ride.cine.nis.snow_off {
        let views = crate::views::count(&ride);
        lens.splash[..views].iter_mut().for_each(ssx3_fx::splash::Splash::clear);
    }
}

/// A corner as the pass takes it: the screen place (normalised device
/// coordinates), (S, T), the colour (the GS's 0–255, 128 as 1.0).
type SplashVertex = [f32; 8];

/// This frame's drops as triangle lists, one range per texture run.
#[derive(Resource, Default)]
struct ExtractedSplash {
    /// Each view's (`splash_draw` `0x2F3B50`: the current view's drops, on
    /// a 640 × 480 orthographic view over that view).
    views: [ViewDrops; 2],
    textures: HashMap<u8, AssetId<Image>>,
}

#[derive(Default)]
struct ViewDrops {
    vertices: Vec<SplashVertex>,
    draws: Vec<(u8, Range<u32>)>,
}

fn extract(lens: Extract<Option<Res<Lens>>>, inspect: Extract<Option<Res<crate::ui::inspect::Inspect>>>, mut out: ResMut<ExtractedSplash>) {
    for v in &mut out.views {
        v.vertices.clear();
        v.draws.clear();
    }
    let Some(lens) = lens.as_ref() else { return };
    // The drops are on the race camera's lens: none over the inspection
    // camera's view (`crate::ui::inspect`).
    if inspect.as_ref().is_some_and(|i| i.camera) {
        return;
    }
    out.textures = lens.art.iter().map(|(&k, h)| (k, h.id())).collect();
    const ST: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
    for (v, (out, splash)) in out.views.iter_mut().zip(&lens.splash).enumerate() {
    // The billboards go at the place + the view's offset (vtable `+0xE4`,
    // `0x3766D0`: its viewport's corner in the 512-wide frame's pixels),
    // though the orthographic view is 640 × 480 over the view: view 1's
    // corner (W/2, 0) moves its drops 256 of those units right.
    let offset = if v == 1 { Vec2::new(ssx3_fx::lens::FRAME * 0.5, 0.0) } else { Vec2::ZERO };
    for sprite in splash.sprites() {
        let start = out.vertices.len() as u32;
        let c = sprite.rgba.map(f32::from);
        let corner = |k: usize| -> SplashVertex {
            let p = (sprite.corners[k] + offset) / SCREEN * 2.0 - 1.0;
            [p.x, -p.y, ST[k][0], ST[k][1], c[0], c[1], c[2], c[3]]
        };
        // The strip's triangles: 0 1 2, 1 2 3.
        out.vertices.extend([0, 1, 2, 1, 2, 3].map(corner));
        let end = out.vertices.len() as u32;
        match out.draws.last_mut() {
            Some((t, r)) if *t == sprite.texture && r.end == start => r.end = end,
            _ => out.draws.push((sprite.texture, start..end)),
        }
    }
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[derive(Resource)]
struct SplashPipeline {
    layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SplashPipeline {
        layout: BindGroupLayoutDescriptor::new("splash_layout", &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering)))),
        shader: load_embedded_asset!(asset_server.as_ref(), "splash.wgsl"),
    });
}

impl SpecializedRenderPipeline for SplashPipeline {
    type Key = TextureFormat;

    fn specialize(&self, format: Self::Key) -> RenderPipelineDescriptor {
        // Mode 5, (Cs − Cd) × As + Cd; the frame's alpha kept.
        let color = BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add };
        let keep = BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
        RenderPipelineDescriptor {
            label: Some("splash_pipeline".into()),
            layout: vec![self.layout.clone()],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<SplashVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 8, shader_location: 1 },
                        VertexAttribute { format: VertexFormat::Float32x4, offset: 16, shader_location: 2 },
                    ],
                }],
                shader_defs: Vec::new(),
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("fragment".into()),
                shader_defs: Vec::new(),
                targets: vec![Some(ColorTargetState { format, blend: Some(BlendState { color, alpha: keep }), write_mask: ColorWrites::ALL })],
            }),
            primitive: PrimitiveState { cull_mode: None, ..default() },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            ..default()
        }
    }
}

#[derive(Component)]
struct SplashPipelineId(CachedRenderPipelineId);

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<SplashPipeline>>, pipeline: Res<SplashPipeline>, views: Query<(Entity, &ExtractedView)>) {
    for (entity, view) in &views {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, view.target_format);
        commands.entity(entity).insert(SplashPipelineId(id));
    }
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn splash_pass(
    view: ViewQuery<(&'static ViewTarget, &'static SplashPipelineId, Option<&'static bevy::render::camera::ExtractedCamera>, Has<crate::views::SecondView>)>,
    extracted: Res<ExtractedSplash>,
    splash_pipeline: Res<SplashPipeline>,
    pipeline_cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<bevy::render::renderer::RenderQueue>,
    mut kept: ResMut<crate::render::pass_buffers::PassBuffers>,
    mut ctx: RenderContext,
) {
    let at = (view.entity(), 0);
    let (target, id, camera, second) = view.into_inner();
    let splash = &extracted.views[usize::from(second)];
    if splash.vertices.is_empty() {
        return;
    }
    let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0) else { return };
    let device = ctx.render_device().clone();
    let vertices = kept.write(&device, &queue, at, "splash_vertices", BufferUsages::VERTEX, &bytes(splash.vertices.as_flattened()), false);
    let layout = pipeline_cache.get_bind_group_layout(&splash_pipeline.layout);
    let groups: Vec<_> = splash
        .draws
        .iter()
        .filter_map(|(texture, range)| {
            let image = extracted.textures.get(texture).and_then(|id| images.get(*id))?;
            Some((device.create_bind_group(Some("splash_texture"), &layout, &BindGroupEntries::sequential((&image.texture_view, &image.sampler))), range.clone()))
        })
        .collect();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some("splash"), color_attachments: &[Some(target.get_unsampled_color_attachment())], ..default() });
    crate::views::set_viewport(&mut pass, camera);
    pass.set_render_pipeline(pipeline);
    pass.set_vertex_buffer(0, vertices.slice(..));
    for (group, range) in &groups {
        pass.set_bind_group(0, group, &[]);
        pass.draw(range.clone(), 0..1);
    }
}
