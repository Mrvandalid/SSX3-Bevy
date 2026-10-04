//! Loads `bam.ssb` and spawns the terrain (one mesh per texture) and the
//! splines (drawn as gizmos every frame).

use bevy::asset::RenderAssetUsages;
use bevy::camera::Projection;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use ssx3_formats::world::{self, mesh, texture};

use crate::Args;
use crate::flycam::FlyCam;

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load).add_systems(Update, (draw_splines, screenshot));
    }
}

/// Game space is centimetres with Z up; Bevy is metres with Y up.
pub fn to_bevy(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[2], -p[1]) / 100.0
}

/// Polylines sampled from the splines, already in Bevy space, with a colour per location.
#[derive(Resource, Default)]
struct Splines(Vec<(Color, Vec<Vec3>)>);

fn load(
    mut commands: Commands,
    args: Res<Args>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let started = std::time::Instant::now();
    let bytes = std::fs::read(&args.world).unwrap_or_else(|e| panic!("{}: {e} (run ssx3-extract first, or pass --world)", args.world));
    let tracks = args.tracks.clone();
    let w = world::World::load(&bytes, |t| tracks.as_ref().is_none_or(|ts| ts.contains(&t))).expect("bam.ssb parses");
    info!("{} patches, {} splines, {} textures", w.patches.len(), w.splines.len(), w.textures.len());

    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for (_, p) in &w.patches {
        for c in [p.bounds_min, p.bounds_max] {
            lo = lo.min(to_bevy(c));
            hi = hi.max(to_bevy(c));
        }
    }

    // Lightmaps decoded once; patches index them by resource id.
    let lightmaps: std::collections::HashMap<i16, texture::Texture> = w
        .lightmaps
        .iter()
        .filter_map(|(&rid, b)| Some((i16::try_from(rid).ok()?, texture::decode(b).ok()?)))
        .collect();
    let lit = args.plain;

    let (mut vertices, mut masked) = (0, 0);
    for m in mesh::tessellate(w.patches.iter().map(|(_, p)| p), args.subdiv) {
        vertices += m.positions.len();
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.iter().map(|&p| to_bevy(p).to_array()).collect::<Vec<_>>());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.iter().map(|&n| (to_bevy(n) * 100.0).to_array()).collect::<Vec<_>>());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, m.lightmap_uvs.clone());
        if !lit {
            let colours: Vec<[f32; 4]> =
                m.lightmaps.iter().zip(&m.lightmap_uvs).map(|(id, &uv)| lightmap_colour(lightmaps.get(id), uv)).collect();
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
        }
        mesh.insert_indices(Indices::U32(m.indices.clone()));

        let tex = u32::try_from(m.texture).ok().filter(|_| !args.plain).and_then(|rid| w.textures.get(&rid)).and_then(|b| texture::decode(b).ok());
        let (base_color_texture, alpha_mode) = match tex {
            Some(t) => {
                let alpha = if t.rgba.chunks_exact(4).any(|px| px[3] < 250) { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque };
                masked += usize::from(matches!(alpha, AlphaMode::Mask(_)));
                (Some(images.add(to_image(t))), alpha)
            }
            None => (None, AlphaMode::Opaque),
        };
        let material = materials.add(StandardMaterial {
            base_color_texture,
            alpha_mode,
            perceptual_roughness: 0.95,
            // The PS2 draws terrain as texture × lightmap, with no dynamic light.
            unlit: !lit,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material)));
    }

    let mut splines = Splines::default();
    for (track, s) in &w.splines {
        let colour = Color::hsl((f32::from(*track) * 47.0) % 360.0, 0.9, 0.55);
        let points = s.segments.iter().flat_map(|seg| (0..8).map(move |k| to_bevy(seg.eval(k as f32 / 8.0)))).chain(
            s.segments.last().map(|seg| to_bevy(seg.eval(1.0))),
        );
        splines.0.push((colour, points.collect()));
    }
    commands.insert_resource(splines);

    let centre = (lo + hi) / 2.0;
    let overview = (centre + Vec3::new(0.0, (hi.y - lo.y) * 0.6 + 200.0, (hi.z - lo.z) * 0.6 + 200.0), centre);
    let (from, to) = args.follow.and_then(|t| follow_view(&w, t)).unwrap_or(overview);
    let (cam, transform) = FlyCam::looking_at(args.at.unwrap_or(from), args.look.unwrap_or(to));
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { far: 40_000.0, near: 0.5, ..default() }),
        // Unlit colours are final; tonemapping would shift them.
        if lit { Tonemapping::default() } else { Tonemapping::None },
        transform,
        cam,
    ));
    if lit {
        commands.spawn((
            DirectionalLight { illuminance: 8_000.0, ..default() },
            Transform::default().looking_to(Vec3::new(-0.4, -1.0, -0.3), Vec3::Y),
        ));
        commands.insert_resource(GlobalAmbientLight { brightness: 1_500.0, ..default() });
    }
    info!("bounds {lo} .. {hi}; {vertices} vertices; {masked} masked materials; loaded in {:.1?}", started.elapsed());
}

/// The light at `uv` (bilinear) as a vertex colour.
///
/// The lightmap channels are not RGB: R and G carry the same sun shadows (R ≈
/// 1.25 G), B is a sparse mask and A a soft ambient term (`docs/formats/world.md`).
/// Until the game's combination is known, the light is the mean of R (sun) and
/// A (ambient) as grey, with 0x80 as 1.0 like PS2 modulation, converted from
/// gamma to linear (`^2.2`). No lightmap means 1.0. This is a stand-in.
fn lightmap_colour(lm: Option<&texture::Texture>, uv: [f32; 2]) -> [f32; 4] {
    let Some(lm) = lm else { return [1.0; 4] };
    let (w, h) = (lm.width as usize, lm.height as usize);
    let texel = |x: isize, y: isize| -> f32 {
        let (x, y) = (x.clamp(0, w as isize - 1) as usize, y.clamp(0, h as isize - 1) as usize);
        let i = (y * w + x) * 4;
        (f32::from(lm.rgba[i]) + f32::from(lm.rgba[i + 3])) / 2.0
    };
    let (fx, fy) = (uv[0] * w as f32 - 0.5, uv[1] * h as f32 - 0.5);
    let (x0, y0) = (fx.floor() as isize, fy.floor() as isize);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let top = texel(x0, y0) * (1.0 - tx) + texel(x0 + 1, y0) * tx;
    let bottom = texel(x0, y0 + 1) * (1.0 - tx) + texel(x0 + 1, y0 + 1) * tx;
    let l = ((top * (1.0 - ty) + bottom * ty) / 128.0).powf(2.2);
    [l, l, l, 1.0]
}

/// A view down the longest spline of a location: from above its start, looking along it.
fn follow_view(w: &world::World, track: u8) -> Option<(Vec3, Vec3)> {
    let (_, s) = w.splines.iter().filter(|(t, _)| *t == track).max_by_key(|(_, s)| s.segments.len())?;
    let start = to_bevy(s.segments.first()?.eval(0.0));
    let ahead = to_bevy(s.segments.get(2).or(s.segments.last())?.eval(1.0));
    let dir = (ahead - start).normalize_or(Vec3::NEG_Z);
    Some((start - dir * 25.0 + Vec3::Y * 12.0, ahead))
}

// The repeating sampler is the app-wide default (see `main`): one sampler per
// image, ~800 of them, silently stopped the terrain from drawing.
fn to_image(t: texture::Texture) -> Image {
    Image::new(
        Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        t.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn draw_splines(splines: Res<Splines>, mut gizmos: Gizmos) {
    for (colour, points) in &splines.0 {
        gizmos.linestrip(points.iter().copied(), *colour);
    }
}

/// With `--screenshot`, saves frame 60 to the given file and exits.
fn screenshot(mut commands: Commands, args: Res<Args>, mut frame: Local<u32>) {
    let Some(path) = &args.screenshot else { return };
    *frame += 1;
    if *frame == 60 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()))
            .observe(|_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            });
    }
}
