//! The light points ([`ssx3_fx::points`]; `docs/code/effects-2.md`, *The
//! light points*): the world's particle instances, the octree's type-7
//! objects, filed by each view's draw test with its occluders
//! (`crate::render::in_view::ViewOccluders`) from the loaded locations, laid out as
//! `glowman_add` does and drawn the farthest first as `fog0` sprites facing
//! the screen, half a side the point's size at its depth, MODULATEd by its
//! colour and fade, blended (Cs − Cd) × As + Cd, depth-tested GREATER
//! without writing it: on the game's layer 7 in the sorted bucket with the
//! depth key 0x3FF, so after the depth fog and the flag-8 models at that
//! key (`crate::render::gs_layer7`'s far band: the models' kind 3 outranks the
//! default state's kind 0 the points' state keeps) and before the nearer
//! ones, the falling snow,
//! the strips and the sprites. They share the falling snow's pipeline
//! (`crate::fx::snow::sprites_pass`).

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{Extent3d, PipelineCache, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use ssx3_fx::octree::Octree;
use ssx3_fx::points::{Object, Sprite};

use crate::mode::RaceCommands;
use crate::fx::snow::{SnowPipeline, SnowVertex, SnowView};

pub struct PointsPlugin;

impl Plugin for PointsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(crate::mode::AppState::Race), setup)
            .add_systems(PostUpdate, (depth_usages, lay_out.after(crate::render::in_view::InViewSet)).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app.init_resource::<ExtractedPoints>().add_systems(ExtractSchedule, extract).add_systems(
            Core3d,
            points_pass
                .in_set(Core3dSystems::PostProcess)
                .after(crate::render::fog::FogPass)
                .after(crate::render::gs_layer7::Layer7FarPass)
                .after(crate::fx::spray::ScriptSpritesPass)
                .before(crate::render::gs_layer7::Layer7Pass)
                .before(crate::fx::snow::SnowPass)
                .before(crate::render::glow::GlowPass)
                .run_if(crate::render::passes::on(crate::render::passes::Pass::Particles)),
        );
    }
}

/// The world's type-7 objects (kind-5 blocks with their kind-4 models), by
/// location, in load order, and their octree.
#[derive(Resource)]
pub struct PointObjects {
    pub locations: Vec<u8>,
    pub objects: Vec<Object>,
    tree: Octree<u32>,
}

impl PointObjects {
    pub fn new(w: &ssx3_formats::world::World, roots: &ssx3_fx::octree::Roots) -> Self {
        let (mut locations, mut objects) = (Vec::new(), Vec::new());
        for (location, inst) in &w.particle_instances {
            let groups = w.particle_models.get(&inst.model).map(|m| m.groups.clone()).unwrap_or_default();
            locations.push(*location);
            objects.push(Object { matrix: inst.matrix, bounds: ssx3_fx::points::bounds(inst.bounds.0, inst.bounds.1, inst.sphere), groups });
        }
        let tree = ssx3_fx::points::tree_in(roots, &objects);
        PointObjects { locations, objects, tree }
    }
}

/// This frame's sprites, a list a view.
#[derive(Resource, Default)]
struct Points([Vec<Sprite>; 2]);

/// `fog0` (`data/textures/particle.ssh`, the renderer's texture 4,
/// `gfx+0xF60`), with the GS's values.
#[derive(Resource)]
struct PointsArt(Handle<Image>);

fn setup(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    commands.insert_race_resource(Points::default());
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/PARTICLE.SSH")) else { return };
    let Some((k, img)) = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default().into_iter().enumerate().find(|(_, i)| i.short_name == "fog0") else { return };
    let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    commands.insert_race_resource(PointsArt(crate::mods::hd::add_effect(&mut images, image, || crate::mods::hd::texture_key("PARTICLE.SSH", k))));
}

/// Each view's draw: the objects of the loaded locations filed for its view
/// and occluders, laid out and sorted (`world_draw_object7_list`,
/// `glowman_add`, `glowman_draw`).
fn lay_out(objects: Option<Res<PointObjects>>, views: Res<crate::render::in_view::ViewOccluders>, stream: Option<Res<crate::world::stream::WorldStream>>, points: Option<ResMut<Points>>) {
    let (Some(objects), Some(mut points)) = (objects, points) else { return };
    let loaded = |k: u32| {
        let l = objects.locations[k as usize];
        stream.as_ref().is_none_or(|s| s.streaming.cache.location_is_loaded(usize::from(l)))
    };
    let first = views.1.as_ref().map(|v| (&views.0, v));
    let second = views.2.as_ref().map(|(o, v)| (o, v));
    for (out, view) in points.0.iter_mut().zip([first, second]) {
        out.clear();
        if let Some((occluders, view)) = view {
            *out = ssx3_fx::points::frame(&objects.tree, &objects.objects, loaded, view, occluders);
        }
    }
}

/// The pass reads the scene's depth for its test.
fn depth_usages(mut cameras: Query<&mut Camera3d>, points: Option<Res<Points>>) {
    if points.is_none() {
        return;
    }
    for mut camera in &mut cameras {
        if camera.depth_texture_usages.0 & TextureUsages::TEXTURE_BINDING.bits() == 0 {
            camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        }
    }
}

#[derive(Resource, Default)]
struct ExtractedPoints {
    vertices: [Vec<SnowVertex>; 2],
    texture: Option<AssetId<Image>>,
}

fn extract(points: Extract<Option<Res<Points>>>, art: Extract<Option<Res<PointsArt>>>, mut out: ResMut<ExtractedPoints>) {
    for v in &mut out.vertices {
        v.clear();
    }
    out.texture = art.as_ref().map(|a| a.0.id());
    let Some(points) = points.as_ref() else { return };
    for (out, sprites) in out.vertices.iter_mut().zip(&points.0) {
        for s in sprites {
            let p = crate::world::to_bevy(s.centre.to_array());
            let [r, g, b, a] = s.rgba.map(f32::from);
            let half = s.half / 100.0;
            // `fx_points_draw`'s sprite: ST (0, 0) at its top left, (1, 1)
            // at its bottom right.
            let v = |cx: f32, cy: f32, u: f32, w: f32| [p.x, p.y, p.z, cx, cy, u, w, r, g, b, a, half, 0.0];
            let (tl, tr, bl, br) = (v(-1.0, 1.0, 0.0, 0.0), v(1.0, 1.0, 1.0, 0.0), v(-1.0, -1.0, 0.0, 1.0), v(1.0, -1.0, 1.0, 1.0));
            out.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn points_pass(view: ViewQuery<SnowView>, points: Res<ExtractedPoints>, pipeline: Res<SnowPipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, ctx: RenderContext) {
    // Apart from the snowfall's, which `sprites_pass` also draws.
    let at = (view.entity(), 1);
    let view = view.into_inner();
    let vertices = &points.vertices[usize::from(view.6)];
    crate::fx::snow::sprites_pass("light points", view, vertices, [0.0; 4], points.texture, &pipeline, &pipeline_cache, &images, (at, &mut kept, &queue), ctx);
}
