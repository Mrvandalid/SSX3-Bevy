//! The sun, its lens flares and the light glows (`docs/code/effects.md`,
//! *The sun, glows and lens flares*; [`ssx3_fx::lens`]): each tick the
//! camera's Sun query at the eye; each frame the sun, its nine flares and
//! the glows on the world's halos laid out on the game's 512 × 512 frame,
//! drawn additively (Cs × As + Cd) after layer 7's snow, strips and sprites
//! (the glows are layer 7's last) and before the light glow and the screen
//! tint; the sun and its flares in layer 8's opaque bucket after the air
//! ribbon (kind 3) and the lens's drops (`crate::fx::splash`: kind 0 too,
//! whose textures 66 and 67 sort before the sun's 51–52 and the flares' 45;
//! `render_sort_key`: `renderer_sprite` and `renderer_billboards` leave the
//! default state's kind 0). The sun's and the near glows' alphas take their visibility: the
//! fraction of their test rectangles where the scene's depth lies no nearer
//! than them, measured after the frame from the port's depth buffer (as
//! `lensfx_after_frame` reads the GS's back with `lensfx_visibility`) and
//! drawn with on the next, kept per sun and per halo in each view (the
//! sun's zeroed off the screen, a halo's kept until it is read again); a far
//! glow is drawn where it is no farther than the scene.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::camera::Projection;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, storage_buffer_read_only_sized, storage_buffer_sized, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferInitDescriptor, BufferUsages, CachedComputePipelineId, CachedRenderPipelineId, ColorTargetState, ColorWrites, ComputePassDescriptor, ComputePipelineDescriptor,
    Extent3d, FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, SpecializedRenderPipeline, SpecializedRenderPipelines,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use ssx3_formats::world::halo::Halo;
use ssx3_fx::lens::{self, Sprite, SunQuery};

use crate::render::fog::{FogPass, Painters, view_places};
use crate::render::glow::GlowPass;
use crate::fx::snow::SnowPass;

/// Layer 8's sun and flares (the halos' pass follows, `crate::fx::spray`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct LensPass8;

pub struct LensPlugin;

impl Plugin for LensPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lens.wgsl");
        app.add_systems(OnEnter(crate::mode::AppState::Race), setup).add_systems(FixedUpdate, query_sun.in_set(crate::render::fog::PainterQueries)).add_systems(PostUpdate, (depth_usages, lay_out.after(bevy::transform::TransformSystems::Propagate)).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedLens>()
            .init_resource::<LensVisibility>()
            .init_gpu_resource::<SpecializedRenderPipelines<LensPipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, (prepare_pipelines, prepare_visibility).in_set(RenderSystems::Prepare))
            .add_systems(Core3d, lens_pass::<7>.in_set(Core3dSystems::PostProcess).after(FogPass).after(SnowPass).after(crate::fx::spray::SprayPass).before(crate::fx::ribbon::RibbonPass8).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Lens)))
            .add_systems(Core3d, lens_pass::<8>.in_set(Core3dSystems::PostProcess).in_set(LensPass8).after(crate::fx::splash::SplashPass).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Lens)));
    }
}

/// The world's halos (kind-7 blocks), the points the glows sit on.
#[derive(Resource, Default)]
pub struct Halos(pub Vec<Halo>);

/// Each view's camera's Sun query (effects records 6 and 7's `+0x14`) and
/// this frame's sprites in each view (`LensFX` keeps a sun and a glow queue
/// a view, `lensfx_objects_end` updating and drawing each), with the view's
/// viewport on the frame.
#[derive(Resource, Default)]
struct Lens {
    query: [SunQuery; 2],
    sprites: [Vec<LensSprite>; 2],
    /// This frame's read-backs in each view, measured after the frame.
    reads: [Vec<Read>; 2],
    viewport: [[f32; 4]; 2],
    /// Which race's visibilities (each race's start from 0, as the halos'
    /// `+0x40`, `+0x44` at load).
    generation: u32,
    /// The visibility slots: each view's sun, then each halo's two.
    slots: u32,
}

/// The visibility slot of view `v`'s sun (`LensFX+0x6070` + 0x210·v,
/// `+0x204`) and of halo `h` in it (the halo's `+0x40` + 4·v).
fn sun_slot(v: usize) -> u32 {
    v as u32
}

fn halo_slot(h: usize, v: usize) -> u32 {
    2 + 2 * h as u32 + v as u32
}

/// A read-back after the frame (`lensfx_after_frame`): into `slot` the
/// visibility over `test` at `point` (Bevy metres); with no test, a 0 (the
/// sun off the screen, which `sun_update` zeroes).
#[derive(Clone, Copy)]
struct Read {
    slot: u32,
    test: Option<lens::DepthTest>,
    point: Vec3,
}

/// A sprite to draw: the fx crate's, its corners on the frame, and how its
/// alpha comes: the visibility in `slot` as the last frame's read left it,
/// or (no slot) depth tested at `point` (Bevy metres).
#[derive(Clone, Copy)]
struct LensSprite {
    sprite: Sprite,
    slot: Option<u32>,
    point: Vec3,
}

/// The textures `LensFX` draws with (`data/textures/effects.ssh`), in the
/// shader's order.
const TEXTURES: [&str; 5] = ["lens", "sun1", "sun2", "shal", "mhal"];

#[derive(Resource)]
struct LensArt([Handle<Image>; 5]);

fn setup(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    static RACES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    commands.insert_race_resource(Lens { generation: RACES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, ..default() });
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/EFFECTS.SSH")) else { return };
    let decoded = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default();
    let mut handles = Vec::new();
    for name in TEXTURES {
        let Some(k) = decoded.iter().position(|i| i.short_name == name) else { return };
        let img = &decoded[k];
        let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba.clone(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
        handles.push(crate::mods::hd::add_effect(&mut images, image, || crate::mods::hd::texture_key("EFFECTS.SSH", k)));
    }
    if let Ok(handles) = handles.try_into() {
        commands.insert_race_resource(LensArt(handles));
    }
}

/// Each view's camera's Sun query at its eye, on the location of the last
/// patch your rider stood on (gp+0x788), as the fog's.
fn query_sun(mut seen: Local<u32>, ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<Painters>>, cameras: Query<&Transform, crate::views::MainView>, lens: Option<ResMut<Lens>>, args: Res<crate::Args>) {
    let (Some(painters), Some(mut lens)) = (painters, lens) else { return };
    if crate::render::fog::queries_restarted(ride.as_deref(), &mut seen) {
        lens.query.iter_mut().for_each(|q| q.restart());
    }
    for (query, place) in lens.query.iter_mut().zip(view_places(&ride, &cameras, &args)) {
        let Some((eye, location)) = place else { continue };
        query.at(painters.0.get(&location), eye.0, eye.1);
    }
}

/// A Bevy vector in game axes (x, y, z) = Bevy (x, −z, y).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// `lensfx_view_update` for each view drawn: the sun and the glows of the
/// halos on the screen (the first [`lens::GLOWS`]), on the camera's planes
/// (the game's near plane, 30 cm, and its far one; 30,000 cm for the free
/// camera), placed on the 512 × 512 frame through the view's viewport (the
/// left or right half with two views). The flares' alpha takes view 6's
/// flare value whichever view draws (`sun_draw_flares`).
/// The sprites' corners take whole frame pixels only at the authentic
/// render scale (the game's frame); finer, unrounded
/// ([`lens::Camera::whole_pixels`]).
#[allow(clippy::type_complexity)]
fn lay_out(cameras: Query<(&Camera, &GlobalTransform, &Projection, Has<crate::views::SecondView>), Or<(crate::views::MainView, With<crate::views::SecondView>)>>, lens_state: Option<ResMut<Lens>>, halos: Option<Res<Halos>>, frame: Res<crate::render::present::Frame>) {
    let Some(mut state) = lens_state else { return };
    let state = &mut *state;
    for s in &mut state.sprites {
        s.clear();
    }
    for r in &mut state.reads {
        r.clear();
    }
    state.slots = halo_slot(halos.as_ref().map_or(0, |h| h.0.len()), 0);
    let two = cameras.iter().any(|(c, _, _, second)| second && c.is_active);
    let half = lens::FRAME * 0.5;
    let mut first = true;
    for (camera, transform, projection, second) in &cameras {
        if second && !camera.is_active || !second && !std::mem::take(&mut first) {
            continue;
        }
        let v = usize::from(second);
        let viewport = match (two, second) {
            (false, _) => lens::VIEWPORT,
            (true, false) => [0.0, 0.0, half, lens::FRAME],
            (true, true) => [half, 0.0, half, lens::FRAME],
        };
        let far = match projection {
            Projection::Custom(c) => c.get::<crate::render::projection::Clipped>().map_or(30000.0, |p| p.far * 100.0),
            _ => 30000.0,
        };
        let clip_from_world = camera.clip_from_view() * transform.to_matrix().inverse();
        let view = lens::Camera {
            eye: game(transform.translation()) * 100.0,
            right: game(transform.right().into()),
            up: game(transform.up().into()),
            forward: game(transform.forward().into()),
            near: 30.0,
            far,
            to_clip: |p: Vec3| clip_from_world * crate::world::to_bevy(p.to_array()).extend(1.0),
            viewport,
            whole_pixels: frame.nearest,
        };
        let mut sprites = Vec::new();
        let mut reads = Vec::new();
        let sun = &state.query[v].sun;
        match lens::sun(sun, state.query[0].sun.flare, &view) {
            Some(draw) => {
                let point = crate::world::to_bevy(draw.point.to_array());
                sprites.extend(draw.sprites.into_iter().map(|sprite| LensSprite { sprite, slot: Some(sun_slot(v)), point }));
                reads.push(Read { slot: sun_slot(v), test: Some(draw.test), point });
            }
            // `sun_update`: off the screen, the visibility zeroed (no sun,
            // texture −1, leaves it).
            None if sun.texture != -1 => reads.push(Read { slot: sun_slot(v), test: None, point: Vec3::ZERO }),
            None => {}
        }
        if let Some(halos) = &halos {
            for (h, g) in halos.0.iter().enumerate().filter_map(|(h, halo)| Some((h, lens::glow(halo, &view)?))).take(lens::GLOWS) {
                let point = crate::world::to_bevy(g.point.to_array());
                let slot = g.test.map(|_| halo_slot(h, v));
                if let Some(test) = g.test {
                    reads.push(Read { slot: halo_slot(h, v), test: Some(test), point });
                }
                let s = LensSprite { sprite: g.sprite, slot, point };
                // `renderer_billboards` with a count of 2: the quad twice.
                sprites.extend([s, s]);
            }
        }
        state.sprites[v] = sprites;
        state.reads[v] = reads;
        state.viewport[v] = viewport;
    }
}

/// The pass reads the scene's depth.
fn depth_usages(mut cameras: Query<&mut Camera3d>, lens: Option<Res<Lens>>) {
    if lens.is_none() {
        return;
    }
    for mut camera in &mut cameras {
        if camera.depth_texture_usages.0 & TextureUsages::TEXTURE_BINDING.bits() == 0 {
            camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        }
    }
}

/// A sprite corner: its place (NDC), (u, v), R, G, B as the GS's bytes, the
/// alpha's two factors, the texture, its visibility slot (−1: depth tested
/// at its point instead) and its point (Bevy metres).
type LensVertex = [f32; 14];

/// A read-back: the test and read rectangles (frame pixels; a test 0 wide
/// writes 0), the point (Bevy metres) and the slot.
type LensRead = [f32; 12];

#[derive(Resource, Default)]
struct ExtractedLens {
    /// Each view's, and its viewport on the frame.
    vertices: [Vec<LensVertex>; 2],
    /// Where each view's glows (layer 7) start: the sun and the flares
    /// (layer 8) come first.
    glows_from: [u32; 2],
    reads: [Vec<LensRead>; 2],
    viewport: [[f32; 4]; 2],
    textures: Option<[AssetId<Image>; 5]>,
    generation: u32,
    slots: u32,
}

fn extract(state: Extract<Option<Res<Lens>>>, art: Extract<Option<Res<LensArt>>>, mut out: ResMut<ExtractedLens>) {
    for v in &mut out.vertices {
        v.clear();
    }
    for r in &mut out.reads {
        r.clear();
    }
    out.textures = art.as_ref().map(|a| a.0.each_ref().map(|h| h.id()));
    let Some(state) = state.as_ref() else { return };
    out.viewport = state.viewport;
    out.generation = state.generation;
    out.slots = state.slots;
    for (out, reads) in out.reads.iter_mut().zip(&state.reads) {
        out.extend(reads.iter().map(|r| {
            let (test, read) = r.test.map_or(([0.0; 4], [0.0; 4]), |t| (t.test, t.read));
            [test[0], test[1], test[2], test[3], read[0], read[1], read[2], read[3], r.point.x, r.point.y, r.point.z, r.slot as f32]
        }));
    }
    let mut glows_from = [u32::MAX; 2];
    for (view, (out, (sprites, [vx, vy, vw, vh]))) in out.vertices.iter_mut().zip(state.sprites.iter().zip(state.viewport)).enumerate() {
        for s in sprites {
            let sp = &s.sprite;
            if s.slot != Some(sun_slot(view)) && glows_from[view] == u32::MAX {
                glows_from[view] = out.len() as u32;
            }
            let texture = TEXTURES.iter().position(|&t| t == sp.texture).unwrap_or(0) as f32;
            let [r, g, b] = sp.rgb.map(f32::from);
            let slot = s.slot.map_or(-1.0, |s| s as f32);
            let uv = [sp.uv[0], Vec2::new(sp.uv[1].x, sp.uv[0].y), Vec2::new(sp.uv[0].x, sp.uv[1].y), sp.uv[1]];
            let v = |k: usize| {
                // Frame pixels (y down) to the view's NDC.
                let c = sp.corners[k];
                [(c.x - vx) / vw * 2.0 - 1.0, 1.0 - (c.y - vy) / vh * 2.0, uv[k].x, uv[k].y, r, g, b, sp.alpha[0], sp.alpha[1], texture, slot, s.point.x, s.point.y, s.point.z]
            };
            out.extend_from_slice(&[v(0), v(1), v(2), v(1), v(3), v(2)]);
        }
    }
    for (v, g) in glows_from.into_iter().enumerate() {
        out.glows_from[v] = if g == u32::MAX { out.vertices[v].len() as u32 } else { g };
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// The visibilities, one float a slot, kept from frame to frame on the GPU:
/// each frame's sprites draw with what the last frame's reads left.
#[derive(Resource, Default)]
struct LensVisibility {
    buffer: Option<bevy::render::render_resource::Buffer>,
    generation: u32,
    slots: u32,
}

/// A new race (or more halos) starts the visibilities from 0.
fn prepare_visibility(state: Res<ExtractedLens>, mut vis: ResMut<LensVisibility>, device: Res<bevy::render::renderer::RenderDevice>) {
    if state.slots == 0 || vis.buffer.is_some() && vis.generation == state.generation && vis.slots >= state.slots {
        return;
    }
    let zeros = vec![0u8; state.slots as usize * 4];
    vis.buffer = Some(device.create_buffer_with_data(&BufferInitDescriptor { label: Some("lens_visibility"), contents: &zeros, usage: BufferUsages::STORAGE }));
    vis.generation = state.generation;
    vis.slots = state.slots;
}

#[derive(Resource)]
struct LensPipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    texture_layout_msaa: BindGroupLayoutDescriptor,
    read_layout: BindGroupLayoutDescriptor,
    read_layout_msaa: BindGroupLayoutDescriptor,
    /// The read-back without and with MSAA.
    read: [CachedComputePipelineId; 2],
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>, pipeline_cache: Res<PipelineCache>) {
    let tex = || texture_2d(TextureSampleType::Float { filterable: true });
    let uniform = || uniform_buffer_sized(false, Some(std::num::NonZeroU64::new(96).unwrap()));
    let floats = |n: u64| Some(std::num::NonZeroU64::new(n * 4).unwrap());
    let reads = |depth| BindGroupLayoutEntries::sequential(ShaderStages::COMPUTE, (uniform(), depth, storage_buffer_read_only_sized(false, floats(12)), storage_buffer_sized(false, floats(1))));
    let read_layout = BindGroupLayoutDescriptor::new("lens_read_layout", &reads(texture_depth_2d()));
    let read_layout_msaa = BindGroupLayoutDescriptor::new("lens_read_layout_msaa", &reads(texture_depth_2d_multisampled()));
    let shader = load_embedded_asset!(asset_server.as_ref(), "lens.wgsl");
    let read = |layout: &BindGroupLayoutDescriptor, defs: Vec<ShaderDefVal>| {
        pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor { label: Some("lens_read".into()), layout: vec![layout.clone()], shader: shader.clone(), shader_defs: defs, entry_point: Some("read_back".into()), ..default() })
    };
    let read = [read(&read_layout, vec!["READ".into()]), read(&read_layout_msaa, vec!["READ".into(), "MULTISAMPLED".into()])];
    let textures = |depth| BindGroupLayoutEntries::sequential(ShaderStages::VERTEX_FRAGMENT, (tex(), tex(), tex(), tex(), tex(), sampler(SamplerBindingType::Filtering), depth));
    commands.insert_resource(LensPipeline {
        view_layout: BindGroupLayoutDescriptor::new("lens_view_layout", &BindGroupLayoutEntries::sequential(ShaderStages::VERTEX_FRAGMENT, (uniform(), storage_buffer_read_only_sized(false, floats(1))))),
        texture_layout: BindGroupLayoutDescriptor::new("lens_texture_layout", &textures(texture_depth_2d())),
        texture_layout_msaa: BindGroupLayoutDescriptor::new("lens_texture_layout_msaa", &textures(texture_depth_2d_multisampled())),
        read_layout,
        read_layout_msaa,
        read,
        shader,
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct LensKey {
    format: TextureFormat,
    /// The depth texture's samples (the pass draws into the resolved frame).
    samples: u32,
}

impl SpecializedRenderPipeline for LensPipeline {
    type Key = LensKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        // Cs × As + Cd (the shader gives Cs × As); the frame's alpha kept.
        let add = BlendState {
            color: BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
            alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
        };
        let (texture_layout, shader_defs): (_, Vec<ShaderDefVal>) =
            if key.samples > 1 { (self.texture_layout_msaa.clone(), vec!["MULTISAMPLED".into()]) } else { (self.texture_layout.clone(), Vec::new()) };
        let attribute = |format, offset: usize, shader_location| VertexAttribute { format, offset: offset as u64 * 4, shader_location };
        RenderPipelineDescriptor {
            label: Some("lens_pipeline".into()),
            layout: vec![self.view_layout.clone(), texture_layout],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<LensVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        attribute(VertexFormat::Float32x2, 0, 0),
                        attribute(VertexFormat::Float32x2, 2, 1),
                        attribute(VertexFormat::Float32x3, 4, 2),
                        attribute(VertexFormat::Float32x2, 7, 3),
                        attribute(VertexFormat::Float32, 9, 4),
                        attribute(VertexFormat::Float32, 10, 5),
                        attribute(VertexFormat::Float32x3, 11, 6),
                    ],
                }],
                shader_defs: shader_defs.clone(),
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("fragment".into()),
                shader_defs,
                targets: vec![Some(ColorTargetState { format: key.format, blend: Some(add), write_mask: ColorWrites::ALL })],
            }),
            primitive: PrimitiveState { cull_mode: None, ..default() },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            ..default()
        }
    }
}

#[derive(Component)]
struct LensPipelineId(CachedRenderPipelineId);

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<LensPipeline>>, pipeline: Res<LensPipeline>, views: Query<(Entity, &ExtractedView, &Msaa)>) {
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(&pipeline_cache, &pipeline, LensKey { format: view.target_format, samples: msaa.samples() });
        commands.entity(entity).insert(LensPipelineId(id));
    }
}

/// What the pass reads of a view.
type LensView = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static LensPipelineId, &'static Msaa, Option<&'static bevy::render::camera::ExtractedCamera>, Has<crate::views::SecondView>);

/// `lensfx_view_draw`, then `lensfx_after_frame`: the sprites drawn with the
/// visibilities the last frame's reads left, then this frame's reads.
#[allow(clippy::too_many_arguments)]
/// Layer 7's part (the glows) or layer 8's (the sun and its flares, then
/// the read-backs, after every draw that reads the visibilities).
fn lens_pass<const LAYER: u8>(
    view: ViewQuery<LensView>,
    state: Res<ExtractedLens>,
    vis: Res<LensVisibility>,
    lens_pipeline: Res<LensPipeline>,
    pipeline_cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<bevy::render::renderer::RenderQueue>,
    mut kept: ResMut<crate::render::pass_buffers::PassBuffers>,
    mut ctx: RenderContext,
) {
    let at = (view.entity(), u32::from(LAYER));
    let (extracted, target, depth, id, msaa, camera, second) = view.into_inner();
    let v = usize::from(second);
    let glows = (state.glows_from[v] as usize).min(state.vertices[v].len());
    let (vertices, reads) = if LAYER == 7 { (&state.vertices[v][glows..], &[][..]) } else { (&state.vertices[v][..glows], &state.reads[v][..]) };
    let Some(vis_buffer) = &vis.buffer else { return };
    if vertices.is_empty() && reads.is_empty() {
        return;
    }
    let clip_from_world = extracted.clip_from_world.unwrap_or_else(|| extracted.clip_from_view * extracted.world_from_view.to_matrix().inverse());
    let device = ctx.render_device().clone();
    // The view's matrix, its viewport on the frame and that viewport's
    // texels in the depth texture (none: all of it).
    let mut uniform = clip_from_world.to_cols_array().to_vec();
    uniform.extend_from_slice(&state.viewport[v]);
    uniform.extend_from_slice(&match camera.and_then(|c| c.viewport.as_ref()) {
        Some(r) => [r.physical_position.x as f32, r.physical_position.y as f32, r.physical_size.x as f32, r.physical_size.y as f32],
        None => [0.0; 4],
    });
    let view_buffer = kept.write(&device, &queue, at, "lens_view", BufferUsages::UNIFORM, &bytes(&uniform), true);
    let multisampled = msaa.samples() > 1;
    if !vertices.is_empty()
        && let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0)
        && let Some(ids) = state.textures
        && let Some(t) = ids.iter().map(|&id| images.get(id)).collect::<Option<Vec<_>>>()
    {
        let buffer = kept.write(&device, &queue, at, "lens_vertices", BufferUsages::VERTEX, &bytes(vertices.as_flattened()), false);
        let view_group = device.create_bind_group(Some("lens_view"), &pipeline_cache.get_bind_group_layout(&lens_pipeline.view_layout), &BindGroupEntries::sequential((view_buffer.as_entire_binding(), vis_buffer.as_entire_binding())));
        let layout = if multisampled { &lens_pipeline.texture_layout_msaa } else { &lens_pipeline.texture_layout };
        let texture_group = device.create_bind_group(
            Some("lens_texture"),
            &pipeline_cache.get_bind_group_layout(layout),
            &BindGroupEntries::sequential((&t[0].texture_view, &t[1].texture_view, &t[2].texture_view, &t[3].texture_view, &t[4].texture_view, &t[0].sampler, depth.view())),
        );
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some("lens"), color_attachments: &[Some(target.get_unsampled_color_attachment())], ..default() });
        crate::views::set_viewport(&mut pass, camera);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.set_bind_group(0, &view_group, &[]);
        pass.set_bind_group(1, &texture_group, &[]);
        pass.set_render_pipeline(pipeline);
        pass.draw(0..vertices.len() as u32, 0..1);
    }
    let Some(read) = pipeline_cache.get_compute_pipeline(lens_pipeline.read[usize::from(multisampled)]) else { return };
    if reads.is_empty() {
        return;
    }
    let read_buffer = kept.write(&device, &queue, at, "lens_reads", BufferUsages::STORAGE, &bytes(reads.as_flattened()), true);
    let layout = if multisampled { &lens_pipeline.read_layout_msaa } else { &lens_pipeline.read_layout };
    let group = device.create_bind_group(
        Some("lens_read"),
        &pipeline_cache.get_bind_group_layout(layout),
        &BindGroupEntries::sequential((view_buffer.as_entire_binding(), depth.view(), read_buffer.as_entire_binding(), vis_buffer.as_entire_binding())),
    );
    let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor { label: Some("lens_read"), timestamp_writes: None });
    pass.set_pipeline(read);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups((reads.len() as u32).div_ceil(64), 1, 1);
}

