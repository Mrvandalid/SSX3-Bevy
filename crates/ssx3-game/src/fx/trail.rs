//! The board trails (`docs/code/effects.md`, *The board's track*;
//! [`ssx3_fx::trail`]): each racer's track stepped every tick, drawn on the
//! game's layer 3, after the sky and the terrain and before the riders
//! (`crate::render::gs_layers`), the way the renderer's trail draw (`0x3869C8`) sends
//! it to the GS:
//!
//! 1. the footprint between the crests marked in the frame's alpha, cleared
//!    everywhere (ZTST ALWAYS) then set where it passes the depth test
//!    (GEQUAL, FBA);
//! 2. the depth reset to the far plane where it was set (Z 0 under DATE),
//!    the marks cleared with it, so the groove, below the snow's surface,
//!    shows;
//! 3. the five faces, each pair of strips for every trail in turn, `btrl`
//!    MODULATEd by the vertex colour, blended (Cs − Cd) × As + Cd, depth
//!    tested GEQUAL and written (the third pass left Z writes on), marking
//!    where they draw (FBA);
//! 4. the "fixup layer": the footprint textured where no face drew (DATE)
//!    and it passes GEQUAL, writing its depth.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::core_pipeline::core_3d::{CORE_3D_DEPTH_FORMAT, main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use crate::mode::RaceApp;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction, DepthBiasState, DepthStencilState,
    Extent3d, FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines,
    StencilState, StoreOp, TextureDimension, TextureFormat, TextureSampleType, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use ssx3_fx::ground::{Ground, GroundColour, Landing, OFF_TERRAIN, WHITE};
use ssx3_fx::trail::{FACES, FOOTPRINT, FxRand, Input, SECTIONS, Trail, U};

pub struct TrailPlugin;

impl Plugin for TrailPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "trail.wgsl");
        app.init_race_resource::<Trails>()
            .add_systems(OnEnter(crate::mode::AppState::Race), load_art)
            .add_systems(FixedPostUpdate, (ground_colours, step_trails).chain().run_if(crate::ride::riders_tick))
            .add_systems(PostUpdate, depth_usages.in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedTrails>()
            .init_gpu_resource::<SpecializedRenderPipelines<TrailPipeline>>()
            .add_systems(ExtractSchedule, extract_trails)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, trail_pass.after(main_opaque_pass_3d).before(main_transparent_pass_3d).in_set(Core3dSystems::MainPass).in_set(TrailPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Trails)));
    }
}

/// The trails' passes in the render schedule: layer 3, after the opaque
/// phase and the blended draws under it (the sky, the terrain's shadows),
/// before the rest of the blended phase (the riders: `crate::render::gs_layers`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrailPass;

/// Each racer's track and ground colour, the effects' random numbers and
/// the ground colours' shared snap (gp+0xA80, 1 at boot).
#[derive(Resource)]
pub(crate) struct Trails {
    trails: Vec<Trail>,
    /// Each racer's ground colours (the riders' light sets read the second,
    /// `crate::render::rider_light`).
    pub(crate) colours: Vec<GroundColour>,
    /// The effects' generator (gp+0xA24), which the spray draws from too
    /// (`crate::fx::spray`).
    pub(crate) rand: FxRand,
    snap: bool,
    /// Tracks of riders that aren't racers, drawn with the racers': the
    /// `online` mod's ghosts' (`crate::mods::online_fx`; none with it off).
    pub(crate) more: Vec<Trail>,
}

impl Default for Trails {
    fn default() -> Self {
        Trails { trails: Vec::new(), colours: Vec::new(), rand: FxRand::default(), snap: true, more: Vec::new() }
    }
}

/// The terrain the ground colours are sampled from (`world.rs` hands it
/// the patches and their texture blocks at load).
#[derive(Resource)]
pub struct Terrain(pub Ground);

/// `btrl` (`data/textures/effects.ssh`; the renderer's effect texture 55,
/// `vfx_man_base_init`), with the GS's values.
#[derive(Resource)]
struct TrailArt(Handle<Image>);

fn load_art(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/EFFECTS.SSH")) else { return };
    let Some((k, img)) = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default().into_iter().enumerate().find(|(_, i)| i.short_name == "btrl") else { return };
    let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    commands.insert_race_resource(TrailArt(crate::mods::hd::add_effect(&mut images, image, || crate::mods::hd::texture_key("EFFECTS.SSH", k))));
}

/// Each racer's track and ground colour, made when the race's racers change.
fn fit(trails: &mut Trails, n: usize) {
    if trails.trails.len() != n {
        trails.trails = vec![Trail::default(); n];
        trails.colours = vec![GroundColour::default(); n];
    }
}

/// The riders' tick phase 9: each racer's ground colour (`fx_view_step`),
/// which phase 11's effects read (the sparks' dust, the tracks, the spray).
pub(crate) fn ground_colours(ride: Option<Res<crate::ride::Ride>>, terrain: Option<ResMut<Terrain>>, mut trails: ResMut<Trails>) {
    use ssx3_race::camera::Mode;
    let Some(ride) = ride else { return };
    let racers = &ride.race.racers;
    fit(&mut trails, racers.len());
    let mut terrain = terrain;
    let Trails { colours, snap, .. } = &mut *trails;
    for (k, (colour, racer)) in colours.iter_mut().zip(racers).enumerate() {
        let b = &racer.board;
        // A racer a cinematic drives: physics mode 3, on the patch its
        // interface's probe found (`crate::nis::actors_tick`).
        let driven = crate::nis::driven(&ride, k);
        let (mode, patch) = match driven {
            Some(i) => (Mode::Frozen, i.patch),
            None => (b.physics_mode(), b.ground.patch),
        };
        match mode {
            // In the air: toward white, or late in the flight toward the
            // predicted landing's patch; the next sample snaps.
            Mode::Air => {
                let p = &b.landing.predictor;
                let found = matches!(p.status, 1 | 3).then_some(p.patch).flatten();
                let landing = |patch| Landing { time: p.time, now: p.now, patch };
                match terrain.as_mut() {
                    Some(t) => {
                        let found = found.map(|(id, u, v)| landing(t.0.index_of(id).map(|k| (k, u, v))));
                        t.0.air_step(colour, found);
                    }
                    None => Ground::default().air_step(colour, found.map(|_| landing(None))),
                }
                *snap = true;
            }
            // On a terrain patch the ground probe found (`Rider+0x430`), at
            // its (s, t) there (`+0xAAC`, `+0xAB0`).
            mode => match terrain.as_mut().and_then(|t| patch.and_then(|(id, u, v)| t.0.index_of(id).map(|k| (t, k, u, v)))) {
                Some(_) if mode == Mode::Rail => *snap = true,
                Some((t, k, u, v)) => {
                    if let Some(sample) = t.0.sample(k, u, v) {
                        colour.ease(sample, *snap);
                        *snap = false;
                    }
                }
                None => {
                    colour.ease((OFF_TERRAIN, WHITE), false);
                    *snap = true;
                }
            },
        }
    }
}

/// The riders' tick phase 11's tracks (`fx_trail_step`), after the sparks
/// (`crate::fx::sparks`), which share the effects' generator. The corners come
/// from the bones the tick posed (`crate::fx::ribbon`'s, as the wake's), at the
/// tick's position; a racer not yet drawn isn't stepped.
pub(crate) fn step_trails(ride: Option<Res<crate::ride::Ride>>, ribbons: Option<Res<crate::fx::ribbon::Ribbons>>, mut trails: ResMut<Trails>, mut seen: Local<Vec<u32>>) {
    let (Some(ride), Some(ribbons)) = (ride, ribbons) else { return };
    let racers = &ride.race.racers;
    fit(&mut trails, racers.len());
    // A machine reset clears the track (`fx_trail_reset`).
    for k in crate::ride::machine_resets(&ride, &mut seen) {
        if let Some(t) = trails.trails.get_mut(k) {
            *t = Trail::default();
        }
    }
    let Trails { trails, colours, rand, .. } = &mut *trails;
    for (k, (trail, colour)) in trails.iter_mut().zip(colours.iter()).enumerate() {
        let Some(input) = racer_input(&ride, &ribbons, k, colour.0) else { continue };
        trail.step(&input, rand);
    }
}

/// What racer `k`'s track reads of the tick (`fx_trail_step`), with its
/// ground colour: none for a racer not yet drawn. (The `online` mod sends
/// it for a ghost's track: `crate::mods::online_fx`.)
pub(crate) fn racer_input(ride: &crate::ride::Ride, ribbons: &crate::fx::ribbon::Ribbons, k: usize, colour: [f32; 4]) -> Option<Input> {
    use ssx3_race::camera::Mode;
    let racer = ride.race.racers.get(k)?;
    {
        let b = &racer.board;
        let bones = ribbons.bones_at(k, b.pos)?;
        let driven = crate::nis::driven(ride, k);
        // The second bone table's rows carry the model's scale.
        let (x, z) = (bones.board_x * bones.scale, bones.board_z * bones.scale);
        let mode = b.physics_mode();
        let corners = if mode == Mode::Tumble {
            let lost = b.crash.as_ref().is_some_and(|c| c.board_lost);
            Input::tumble_corners(bones.hands, lost.then_some(bones.feet), bones.board, x, z)
        } else {
            let anim = racer.tricks.press.as_ref().map_or(0, |p| p.anim);
            Input::board_corners(bones.board, x, z, Input::press_end(b.press != 0, anim, b.stance()))
        };
        let mut input = Input {
            // Mode 0, or the tumble on the ground (its object's in-the-air
            // flag clear).
            marking: mode == Mode::Ground || (mode == Mode::Tumble && b.grounded),
            surface: b.ground.surface,
            tumbling: mode == Mode::Tumble,
            corners,
            velocity: b.vel,
            normal: b.normal,
            ground: b.ground.point,
            height: b.ground_mode.height,
            colour,
            interface: false,
        };
        // A racer a cinematic drives (physics mode 3, `fx_trail_on_snow`):
        // it marks with `+0xAD0` clear and `+0xAFC`, `+0xB00` set, from what
        // its interface's probe found and the actor step's velocity.
        if let Some(i) = driven {
            input = Input {
                marking: i.marks() && i.ground,
                surface: i.surface,
                tumbling: false,
                velocity: i.velocity,
                normal: i.normal,
                ground: i.point,
                height: i.height,
                interface: i.marks(),
                ..input
            };
        }
        Some(input)
    }
}

/// A vertex as the trail program takes it: place (Bevy metres), the
/// texture's (u, v), the colour (0–255, 128 as 1.0).
type TrailVertex = [f32; 9];

/// Floats as the GPU takes them.
fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// This frame's trails as triangle lists: the footprints, then the faces
/// (each pair of strips for every trail, `trails_draw_pair_each`).
#[derive(Resource, Default)]
struct ExtractedTrails {
    vertices: Vec<TrailVertex>,
    footprint: u32,
    texture: Option<AssetId<Image>>,
}

/// One strip pair's sections as triangles (the GS's strip: a₀ b₀ a₁, b₀ a₁ b₁, …).
fn strip_pair(trail: &Trail, (a, b): (usize, usize), start: usize, n: usize, out: &mut Vec<TrailVertex>) {
    let vertex = |strip: usize, (p, v): (ssx3_fx::trail::Point, f32)| -> TrailVertex {
        let at = crate::world::to_bevy(p.pos.to_array());
        let c = p.rgba.map(f32::from);
        [at.x, at.y, at.z, U[strip], v, c[0], c[1], c[2], c[3]]
    };
    let sa: Vec<TrailVertex> = trail.points(a, start, n).map(|p| vertex(a, p)).collect();
    let sb: Vec<TrailVertex> = trail.points(b, start, n).map(|p| vertex(b, p)).collect();
    for k in 0..n.saturating_sub(1) {
        out.extend_from_slice(&[sa[k], sb[k], sa[k + 1], sb[k], sa[k + 1], sb[k + 1]]);
    }
}

fn extract_trails(trails: Extract<Res<Trails>>, art: Extract<Option<Res<TrailArt>>>, mut out: ResMut<ExtractedTrails>) {
    out.vertices.clear();
    out.texture = art.as_ref().map(|a| a.0.id());
    let drawn: Vec<(&Trail, usize, usize)> = trails.trails.iter().chain(&trails.more).filter_map(|t| t.drawn().map(|(s, n)| (t, s, n.min(SECTIONS)))).collect();
    for &(t, start, n) in &drawn {
        strip_pair(t, FOOTPRINT, start, n, &mut out.vertices);
    }
    out.footprint = out.vertices.len() as u32;
    for face in FACES {
        for &(t, start, n) in &drawn {
            strip_pair(t, face, start, n, &mut out.vertices);
        }
    }
}

/// The trail program's passes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Pass {
    /// The footprint's alpha cleared, ZTST ALWAYS.
    Clear,
    /// Set where the footprint passes GEQUAL.
    Mark,
    /// The depth to the far plane where marked.
    Punch,
    /// The faces, writing their depth and marking where they draw.
    Faces,
    /// The first of the footprint's triangles at each sample to mark the
    /// frame's alpha (texel × vertex alpha 0x80 or more), where no face
    /// drew, each tested against the depth the scene and the triangles
    /// before it wrote (a copy of the view's): its place, kept by the blend.
    FixupOrder,
    /// The footprint textured where no face drew nor an earlier triangle
    /// of its own marked.
    Fixup,
}

/// The views' depth copied: the fixup layer's order starts from the scene's.
fn depth_usages(mut cameras: Query<&mut Camera3d>) {
    for mut camera in &mut cameras {
        let usage = bevy::render::render_resource::TextureUsages::COPY_SRC.bits();
        if camera.depth_texture_usages.0 & usage == 0 {
            camera.depth_texture_usages.0 |= usage;
        }
    }
}

#[derive(Resource)]
struct TrailPipeline {
    view_layout: BindGroupLayoutDescriptor,
    /// The marks (a sample each with MSAA) read in a shader, single-sampled
    /// and multisampled.
    mask_layout: [BindGroupLayoutDescriptor; 2],
    texture_layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(TrailPipeline {
        view_layout: BindGroupLayoutDescriptor::new("trail_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX, uniform_buffer_sized(false, Some(Mat4::min_size())))),
        mask_layout: [
            BindGroupLayoutDescriptor::new("trail_mask_layout", &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, texture_2d(TextureSampleType::Float { filterable: false }))),
            BindGroupLayoutDescriptor::new("trail_mask_layout_msaa", &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, texture_2d_multisampled(TextureSampleType::Float { filterable: false }))),
        ],
        texture_layout: BindGroupLayoutDescriptor::new(
            "trail_texture_layout",
            &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering))),
        ),
        shader: load_embedded_asset!(asset_server.as_ref(), "trail.wgsl"),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TrailKey {
    pass: Pass,
    format: TextureFormat,
    samples: u32,
}

impl SpecializedRenderPipeline for TrailPipeline {
    type Key = TrailKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let ms = usize::from(key.samples > 1);
        let (entry, compare, write, targets, extra): (&str, _, _, Vec<Option<ColorTargetState>>, _) = match key.pass {
            Pass::Clear => ("clear", CompareFunction::Always, false, vec![Some(ColorTargetState { format: MASK_FORMAT, blend: None, write_mask: ColorWrites::ALL })], None),
            Pass::Mark => ("mark", CompareFunction::GreaterEqual, false, vec![Some(ColorTargetState { format: MASK_FORMAT, blend: None, write_mask: ColorWrites::ALL })], None),
            Pass::Punch => ("punch", CompareFunction::Always, true, Vec::new(), Some(self.mask_layout[ms].clone())),
            Pass::Faces => (
                "face",
                CompareFunction::GreaterEqual,
                true,
                vec![
                    Some(ColorTargetState { format: key.format, blend: Some(BlendState::ALPHA_BLENDING), write_mask: ColorWrites::ALL }),
                    Some(ColorTargetState { format: MASK_FORMAT, blend: None, write_mask: ColorWrites::ALL }),
                ],
                Some(self.texture_layout.clone()),
            ),
            Pass::FixupOrder => {
                // Kept once marked: src × (1 − Ad) + dst × Ad.
                let keep = BlendComponent { src_factor: BlendFactor::OneMinusDstAlpha, dst_factor: BlendFactor::DstAlpha, operation: BlendOperation::Add };
                let target = ColorTargetState { format: FIRST_FORMAT, blend: Some(BlendState { color: keep, alpha: keep }), write_mask: ColorWrites::ALL };
                ("fixup_order", CompareFunction::GreaterEqual, true, vec![Some(target)], Some(self.texture_layout.clone()))
            }
            Pass::Fixup => ("fixup", CompareFunction::GreaterEqual, true, vec![Some(ColorTargetState { format: key.format, blend: Some(BlendState::ALPHA_BLENDING), write_mask: ColorWrites::ALL })], Some(self.texture_layout.clone())),
        };
        let mut layout = vec![self.view_layout.clone()];
        layout.extend(extra);
        if matches!(key.pass, Pass::Fixup | Pass::FixupOrder) {
            layout.push(self.mask_layout[ms].clone());
        }
        if key.pass == Pass::Fixup {
            layout.push(self.mask_layout[ms].clone());
        }
        let mut shader_defs: Vec<bevy::shader::ShaderDefVal> = match key.pass {
            Pass::Punch => vec!["PUNCH".into()],
            Pass::Faces => vec!["FACE".into()],
            Pass::FixupOrder => vec!["FACE".into(), "FIXUP".into(), "ORDER".into()],
            Pass::Fixup => vec!["FACE".into(), "FIXUP".into()],
            _ => Vec::new(),
        };
        if key.samples > 1 {
            shader_defs.push("MULTISAMPLED".into());
        }
        RenderPipelineDescriptor {
            label: Some("trail_pipeline".into()),
            layout,
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<TrailVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        VertexAttribute { format: VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 12, shader_location: 1 },
                        VertexAttribute { format: VertexFormat::Float32x4, offset: 20, shader_location: 2 },
                    ],
                }],
                shader_defs: shader_defs.clone(),
            },
            fragment: Some(FragmentState { shader: self.shader.clone(), entry_point: Some(entry.into()), targets, shader_defs }),
            primitive: PrimitiveState { cull_mode: None, ..default() },
            depth_stencil: Some(DepthStencilState { format: CORE_3D_DEPTH_FORMAT, depth_write_enabled: Some(write), depth_compare: Some(compare), stencil: StencilState::default(), bias: DepthBiasState::default() }),
            multisample: MultisampleState { count: key.samples, ..default() },
            ..default()
        }
    }
}

#[derive(Component)]
struct TrailPipelines([CachedRenderPipelineId; 6]);

/// The marks' own target: the frame's alpha (FBA) as the GS keeps it, a
/// channel of a texture the size of the view's frame, so that nothing else
/// drawn into the frame (another view's, a pass of Bevy's) can stand in its
/// place.
const MASK_FORMAT: TextureFormat = TextureFormat::R8Unorm;

/// The fixup layer's first marking triangle at a sample: its place in r
/// and g (11 bits each, exact in f16), marked in a.
const FIRST_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<TrailPipeline>>, pipeline: Res<TrailPipeline>, views: Query<(Entity, &ExtractedView, &Msaa), With<Camera3d>>) {
    for (entity, view, msaa) in &views {
        let ids = [Pass::Clear, Pass::Mark, Pass::Punch, Pass::Faces, Pass::FixupOrder, Pass::Fixup].map(|pass| pipelines.specialize(&pipeline_cache, &pipeline, TrailKey { pass, format: view.target_format, samples: msaa.samples() }));
        commands.entity(entity).insert(TrailPipelines(ids));
    }
}

/// What the passes read of a view.
type TrailView = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static TrailPipelines, Option<&'static bevy::render::camera::ExtractedCamera>, &'static bevy::render::view::Msaa);

#[allow(clippy::too_many_arguments)]
fn trail_pass(view: ViewQuery<TrailView>, trails: Res<ExtractedTrails>, trail_pipeline: Res<TrailPipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, mut texture_cache: ResMut<bevy::render::texture::TextureCache>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, mut ctx: RenderContext) {
    if trails.vertices.is_empty() {
        return;
    }
    let at = (view.entity(), 0);
    let (extracted, target, depth, ids, camera, msaa) = view.into_inner();
    let get = |k: usize| pipeline_cache.get_render_pipeline(ids.0[k]);
    let (Some(clear), Some(mark), Some(punch), Some(faces), Some(fixup_order), Some(fixup)) = (get(0), get(1), get(2), get(3), get(4), get(5)) else { return };
    let Some(texture) = trails.texture.and_then(|id| images.get(id)) else { return };
    let clip_from_world = extracted.clip_from_world.unwrap_or_else(|| extracted.clip_from_view * extracted.world_from_view.to_matrix().inverse());
    let device = ctx.render_device().clone();
    let view_buffer = kept.write(&device, &queue, at, "trail_view", BufferUsages::UNIFORM, &bytes(&clip_from_world.to_cols_array()), true);
    let vertices = kept.write(&device, &queue, at, "trail_vertices", BufferUsages::VERTEX, &bytes(trails.vertices.as_flattened()), false);
    let view_group = kept.group(at, "trail_view", &view_buffer, || device.create_bind_group(Some("trail_view"), &pipeline_cache.get_bind_group_layout(&trail_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding())));
    // The marks' targets, a sample each as the depth they're tested
    // against, read per sample (the GS tests each pixel's own).
    let size = target.main_texture().size();
    let samples = msaa.samples();
    let ms = usize::from(samples > 1);
    let mut cached = |label: &'static str, format: TextureFormat, copy: bool| {
        texture_cache.get(
            &device,
            bevy::render::render_resource::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: samples,
                dimension: TextureDimension::D2,
                format,
                usage: bevy::render::render_resource::TextureUsages::RENDER_ATTACHMENT
                    | if copy { bevy::render::render_resource::TextureUsages::COPY_DST } else { bevy::render::render_resource::TextureUsages::TEXTURE_BINDING },
                view_formats: &[],
            },
        )
    };
    // Two: the second pass's marks, and the faces' (FBA in the fourth),
    // which start clear (the third pass clears the marks it reads); and the
    // fixup layer's first marking triangle at each sample, found against a
    // copy of the depth.
    let mask = cached("trail_mask", MASK_FORMAT, false);
    let drawn = cached("trail_drawn", MASK_FORMAT, false);
    let first_mark = cached("trail_first_mark", FIRST_FORMAT, false);
    let order_depth = cached("trail_order_depth", CORE_3D_DEPTH_FORMAT, true);
    let layout = pipeline_cache.get_bind_group_layout(&trail_pipeline.mask_layout[ms]);
    let mask_group = device.create_bind_group(Some("trail_mask"), &layout, &BindGroupEntries::single(&mask.default_view));
    let drawn_group = device.create_bind_group(Some("trail_drawn"), &layout, &BindGroupEntries::single(&drawn.default_view));
    let first_group = device.create_bind_group(Some("trail_first_mark"), &layout, &BindGroupEntries::single(&first_mark.default_view));
    fn attachment(texture: &bevy::render::texture::CachedTexture) -> bevy::render::render_resource::RenderPassColorAttachment<'_> {
        let ops = bevy::render::render_resource::Operations { load: bevy::render::render_resource::LoadOp::Clear(Default::default()), store: StoreOp::Store };
        bevy::render::render_resource::RenderPassColorAttachment { view: &texture.default_view, depth_slice: None, resolve_target: None, ops }
    }
    let mask_attachment = attachment(&mask);
    let texture_group =
        device.create_bind_group(Some("trail_texture"), &pipeline_cache.get_bind_group_layout(&trail_pipeline.texture_layout), &BindGroupEntries::sequential((&texture.texture_view, &texture.sampler)));
    let (footprint, all) = (0..trails.footprint, 0..trails.vertices.len() as u32);
    {
        // The marks, resolved for the punch to read.
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("trail_mark"),
            color_attachments: &[Some(mask_attachment)],
            depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
            ..default()
        });
        crate::views::set_viewport(&mut pass, camera);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_bind_group(0, &view_group, &[]);
        pass.set_render_pipeline(clear);
        pass.draw(footprint.clone(), 0..1);
        pass.set_render_pipeline(mark);
        pass.draw(footprint.clone(), 0..1);
    }
    {
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some("trail_punch"), color_attachments: &[], depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)), ..default() });
        crate::views::set_viewport(&mut pass, camera);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_bind_group(0, &view_group, &[]);
        pass.set_bind_group(1, &mask_group, &[]);
        pass.set_render_pipeline(punch);
        pass.draw(footprint.clone(), 0..1);
    }
    {
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("trail_faces"),
            color_attachments: &[Some(target.get_color_attachment()), Some(attachment(&drawn))],
            depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
            ..default()
        });
        crate::views::set_viewport(&mut pass, camera);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_bind_group(0, &view_group, &[]);
        pass.set_bind_group(1, &texture_group, &[]);
        pass.set_render_pipeline(faces);
        pass.draw(trails.footprint..all.end, 0..1);
    }
    {
        // The fixup layer's triangles in turn (DATE against the alpha its
        // earlier ones wrote, GEQUAL against the depth they wrote): the
        // first to mark each sample.
        ctx.command_encoder().copy_texture_to_texture(depth.texture.as_image_copy(), order_depth.texture.as_image_copy(), size);
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("trail_fixup_order"),
            color_attachments: &[Some(attachment(&first_mark))],
            depth_stencil_attachment: Some(bevy::render::render_resource::RenderPassDepthStencilAttachment {
                view: &order_depth.default_view,
                depth_ops: Some(bevy::render::render_resource::Operations { load: bevy::render::render_resource::LoadOp::Load, store: StoreOp::Discard }),
                stencil_ops: None,
            }),
            ..default()
        });
        crate::views::set_viewport(&mut pass, camera);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_bind_group(0, &view_group, &[]);
        pass.set_bind_group(1, &texture_group, &[]);
        pass.set_bind_group(2, &drawn_group, &[]);
        pass.set_render_pipeline(fixup_order);
        pass.draw(footprint.clone(), 0..1);
    }
    {
        // The fixup layer, with the "Draw Fixup Layer" switch (gp+0x14F4, on).
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("trail_fixup"),
            color_attachments: &[Some(target.get_color_attachment())],
            depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
            ..default()
        });
        crate::views::set_viewport(&mut pass, camera);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_bind_group(0, &view_group, &[]);
        pass.set_bind_group(1, &texture_group, &[]);
        pass.set_bind_group(2, &drawn_group, &[]);
        pass.set_bind_group(3, &first_group, &[]);
        pass.set_render_pipeline(fixup);
        pass.draw(footprint, 0..1);
    }
}
