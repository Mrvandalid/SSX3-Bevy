//! The sun, its lens flares and the light glows (`docs/code/effects.md`,
//! *The sun, glows and lens flares*; [`ssx3_fx::lens`]): each tick the
//! camera's Sun query at the eye; each frame the sun, its nine flares and
//! the glows on the world's halos laid out on the game's 512 × 512 frame,
//! drawn additively (Cs × As + Cd) after the falling snow (the glows are
//! layer 7's last, the sun layer 8) and before the light glow and the screen
//! tint. The sun's and the near glows' alphas take the fraction of their
//! test rectangles where the scene's depth lies no nearer than them, read in
//! the shader from the port's depth buffer (`lensfx_visibility` reads the
//! GS's after the frame); a far glow is drawn where it is no farther than
//! the scene.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::camera::Projection;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferInitDescriptor, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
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

use crate::fog::{FogPass, Painters, view_places};
use crate::glow::GlowPass;
use crate::snow::SnowPass;

pub struct LensPlugin;

impl Plugin for LensPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lens.wgsl");
        app.add_systems(OnEnter(crate::mode::AppState::Race), setup).add_systems(FixedUpdate, query_sun).add_systems(PostUpdate, (depth_usages, lay_out.after(bevy::transform::TransformSystems::Propagate)).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedLens>()
            .init_gpu_resource::<SpecializedRenderPipelines<LensPipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, lens_pass.in_set(Core3dSystems::PostProcess).after(FogPass).after(SnowPass).before(GlowPass).run_if(crate::passes::on(crate::passes::Pass::Lens)));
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
    viewport: [[f32; 4]; 2],
}

/// A sprite to draw: the fx crate's, its corners on the frame, and how its
/// alpha comes: read back over `test` at `point` (Bevy metres), or depth
/// tested at `point`.
#[derive(Clone, Copy)]
struct LensSprite {
    sprite: Sprite,
    test: Option<lens::DepthTest>,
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
    commands.insert_race_resource(Lens::default());
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = std::fs::read(extracted.join("DATA/TEXTURES/EFFECTS.SSH")) else { return };
    let decoded = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default();
    let mut handles = Vec::new();
    for name in TEXTURES {
        let Some(img) = decoded.iter().find(|i| i.short_name == name) else { return };
        let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba.clone(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
        handles.push(images.add(image));
    }
    if let Ok(handles) = handles.try_into() {
        commands.insert_race_resource(LensArt(handles));
    }
}

/// Each view's camera's Sun query at its eye, on the location of the last
/// patch your rider stood on (gp+0x788), as the fog's.
fn query_sun(ride: Option<Res<crate::ride::Ride>>, painters: Option<Res<Painters>>, cameras: Query<&Transform, crate::views::MainView>, lens: Option<ResMut<Lens>>, args: Res<crate::Args>) {
    let (Some(painters), Some(mut lens)) = (painters, lens) else { return };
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
#[allow(clippy::type_complexity)]
fn lay_out(cameras: Query<(&Camera, &GlobalTransform, &Projection, Has<crate::views::SecondView>), Or<(crate::views::MainView, With<crate::views::SecondView>)>>, lens_state: Option<ResMut<Lens>>, halos: Option<Res<Halos>>) {
    let Some(mut state) = lens_state else { return };
    let state = &mut *state;
    for s in &mut state.sprites {
        s.clear();
    }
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
            Projection::Custom(c) => c.get::<crate::projection::Clipped>().map_or(30000.0, |p| p.far * 100.0),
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
        };
        let mut sprites = Vec::new();
        if let Some(sun) = lens::sun(&state.query[v].sun, state.query[0].sun.flare, &view) {
            let point = crate::world::to_bevy(sun.point.to_array());
            sprites.extend(sun.sprites.into_iter().map(|sprite| LensSprite { sprite, test: Some(sun.test), point }));
        }
        if let Some(halos) = &halos {
            for g in halos.0.iter().filter_map(|h| lens::glow(h, &view)).take(lens::GLOWS) {
                let s = LensSprite { sprite: g.sprite, test: g.test, point: crate::world::to_bevy(g.point.to_array()) };
                // `renderer_billboards` with a count of 2: the quad twice.
                sprites.extend([s, s]);
            }
        }
        state.sprites[v] = sprites;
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
/// alpha's two factors, the texture, whether it is read back, the test and
/// read rectangles (frame pixels) and its point (Bevy metres).
type LensVertex = [f32; 22];

#[derive(Resource, Default)]
struct ExtractedLens {
    /// Each view's, and its viewport on the frame.
    vertices: [Vec<LensVertex>; 2],
    viewport: [[f32; 4]; 2],
    textures: Option<[AssetId<Image>; 5]>,
}

fn extract(state: Extract<Option<Res<Lens>>>, art: Extract<Option<Res<LensArt>>>, mut out: ResMut<ExtractedLens>) {
    for v in &mut out.vertices {
        v.clear();
    }
    out.textures = art.as_ref().map(|a| a.0.each_ref().map(|h| h.id()));
    let Some(state) = state.as_ref() else { return };
    out.viewport = state.viewport;
    for (out, (sprites, [vx, vy, vw, vh])) in out.vertices.iter_mut().zip(state.sprites.iter().zip(state.viewport)) {
    for s in sprites {
        let sp = &s.sprite;
        let texture = TEXTURES.iter().position(|&t| t == sp.texture).unwrap_or(0) as f32;
        let [r, g, b] = sp.rgb.map(f32::from);
        let (mode, test, read) = match s.test {
            Some(t) => (1.0, t.test, t.read),
            None => (0.0, [0.0; 4], [0.0; 4]),
        };
        let uv = [sp.uv[0], Vec2::new(sp.uv[1].x, sp.uv[0].y), Vec2::new(sp.uv[0].x, sp.uv[1].y), sp.uv[1]];
        let v = |k: usize| {
            // Frame pixels (y down) to the view's NDC.
            let c = sp.corners[k];
            [
                (c.x - vx) / vw * 2.0 - 1.0,
                1.0 - (c.y - vy) / vh * 2.0,
                uv[k].x,
                uv[k].y,
                r,
                g,
                b,
                sp.alpha[0],
                sp.alpha[1],
                texture,
                mode,
                test[0],
                test[1],
                test[2],
                test[3],
                read[0],
                read[1],
                read[2],
                read[3],
                s.point.x,
                s.point.y,
                s.point.z,
            ]
        };
        out.extend_from_slice(&[v(0), v(1), v(2), v(1), v(3), v(2)]);
    }
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[derive(Resource)]
struct LensPipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    texture_layout_msaa: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    let tex = || texture_2d(TextureSampleType::Float { filterable: true });
    let textures = |depth| BindGroupLayoutEntries::sequential(ShaderStages::VERTEX_FRAGMENT, (tex(), tex(), tex(), tex(), tex(), sampler(SamplerBindingType::Filtering), depth));
    commands.insert_resource(LensPipeline {
        view_layout: BindGroupLayoutDescriptor::new("lens_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX, uniform_buffer_sized(false, Some(std::num::NonZeroU64::new(96).unwrap())))),
        texture_layout: BindGroupLayoutDescriptor::new("lens_texture_layout", &textures(texture_depth_2d())),
        texture_layout_msaa: BindGroupLayoutDescriptor::new("lens_texture_layout_msaa", &textures(texture_depth_2d_multisampled())),
        shader: load_embedded_asset!(asset_server.as_ref(), "lens.wgsl"),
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
                        attribute(VertexFormat::Float32x4, 11, 6),
                        attribute(VertexFormat::Float32x4, 15, 7),
                        attribute(VertexFormat::Float32x3, 19, 8),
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

fn lens_pass(view: ViewQuery<LensView>, state: Res<ExtractedLens>, lens_pipeline: Res<LensPipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, mut ctx: RenderContext) {
    let (extracted, target, depth, id, msaa, camera, second) = view.into_inner();
    let v = usize::from(second);
    let vertices = &state.vertices[v];
    if vertices.is_empty() {
        return;
    }
    let Some(pipeline) = pipeline_cache.get_render_pipeline(id.0) else { return };
    let Some(ids) = state.textures else { return };
    let Some(t) = ids.iter().map(|&id| images.get(id)).collect::<Option<Vec<_>>>() else { return };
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
    let view_buffer = device.create_buffer_with_data(&BufferInitDescriptor { label: Some("lens_view"), contents: &bytes(&uniform), usage: BufferUsages::UNIFORM });
    let buffer = device.create_buffer_with_data(&BufferInitDescriptor { label: Some("lens_vertices"), contents: &bytes(vertices.as_flattened()), usage: BufferUsages::VERTEX });
    let view_group = device.create_bind_group(Some("lens_view"), &pipeline_cache.get_bind_group_layout(&lens_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding()));
    let layout = if msaa.samples() > 1 { &lens_pipeline.texture_layout_msaa } else { &lens_pipeline.texture_layout };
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
