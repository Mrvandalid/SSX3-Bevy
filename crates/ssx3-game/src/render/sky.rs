//! The sky (`docs/code/render.md`, *The sky*): the one instance of the
//! race's sky location ([`ssx3_fx::sky`]), drawn by the `SkyBox`
//! (`skybox_draw`, `0x3535D8`) rather than by the world's lists: at the
//! camera's eye (the identity moved to the view's camera position, so the
//! instance's own rotation is not used), scaled by the instance's scale
//! (`gfx_draw_model`), with Z writes off and ZTST ALWAYS on layer 0, before
//! anything else ([`crate::render::gs::SkyMaterial`]). The model is a small dome
//! (1.5 m across) with a ring of mountain panels inside it, so drawing order
//! alone makes the backdrop.

use std::cmp::Reverse;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use ssx3_formats::world::{self, model};

use crate::render::gs::{ModelState, SkyMaterial};
use crate::world::TextureCache;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, (follow_camera, show_skybox).before(TransformSystems::Propagate).in_set(crate::mode::RaceSystems));
    }
}

/// The sky's root: at the camera, scaled by the instance's scale; the
/// sky location it is.
#[derive(Component)]
pub struct Sky(pub u8);

/// Spawns the sky location's first instance (`skybox_set_location`,
/// `0x3537B8`: the location's first instance block) as the sky. Its meshes
/// carry the instance's own colours (a sky location has no scripts, so no
/// instance is lit) and go down in the order the draw records sort them
/// (`render_sort_key`, `0x363D08`, all on layer 0 and of kind 3): opaque,
/// then alpha-tested, then sorted (the same depth key for every mesh, all at
/// the instance's origin), each bucket by texture, highest first; ties in
/// the model's mesh order.
///
/// Every sky location is spawned at the load, `shown` the race's; the
/// `SkyBox` shows the one the skies' hand-over gives it ([`show_skybox`]).
pub(crate) fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<SkyMaterial>, images: &mut Assets<Image>, textures: &mut TextureCache, w: &world::World, (location, shown): (u8, bool)) {
    let Some((_, inst)) = w.instances.iter().find(|(l, _)| *l == location) else {
        warn!("sky location {location} has no instance");
        return;
    };
    let Some(m) = w.models.get(&inst.model) else { return };
    let axes = crate::world::axes();
    // (bucket, texture, mesh order) and the mesh's parts.
    let mut parts = Vec::new();
    let mut first = 0;
    for (k, obj) in m.objects.iter().enumerate() {
        let to_bevy = axes * crate::world::object_to_model(m, k);
        for (j, mesh) in obj.meshes.iter().enumerate().filter(|(_, mesh)| !mesh.indices.is_empty()) {
            let material_id = m.materials.get(mesh.material);
            let texture = material_id.and_then(|id| w.materials.get(id)).copied().unwrap_or(-1);
            let flags = material_id.and_then(|id| w.material_flags.get(id)).copied().unwrap_or(1);
            let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
            out.insert_attribute(Mesh::ATTRIBUTE_POSITION, mesh.positions.iter().map(|&p| to_bevy.transform_point3(Vec3::from(p)).to_array()).collect::<Vec<_>>());
            if let Some(c) = inst.colours.get(first + j).filter(|c| c.len() == mesh.positions.len()) {
                out.insert_attribute(Mesh::ATTRIBUTE_COLOR, c.iter().map(|&v| model::unpack_rgba5551(v).map(|x| f32::from(x) / 255.0)).collect::<Vec<[f32; 4]>>());
            }
            out.insert_attribute(Mesh::ATTRIBUTE_UV_0, mesh.uvs.clone());
            out.insert_indices(Indices::U32(mesh.indices.clone()));
            let state = ModelState::of(flags, mesh.flags);
            let bucket = match (state.blend, state.aref) {
                (false, _) => 0,
                (true, Some(92)) => 1,
                _ => 2,
            };
            parts.push(((bucket, Reverse(texture), parts.len()), out, texture, flags, mesh.flags));
        }
        first += obj.meshes.len();
    }
    parts.sort_by_key(|p| p.0);
    let root = commands.spawn((Transform::from_scale(Vec3::splat(inst.scale)), if shown { Visibility::Inherited } else { Visibility::Hidden }, Sky(location))).id();
    for (order, (_, mesh, texture, flags, mesh_flags)) in parts.into_iter().enumerate() {
        let lod = textures.lod(texture, w, images);
        let texture = textures.image(texture, w, images);
        let mut material = SkyMaterial::new(texture, flags, mesh_flags, order as u32);
        material.params.lod.x = lod;
        let material = materials.add(material);
        let child = commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material), NoFrustumCulling)).id();
        commands.entity(root).add_child(child);
    }
    info!("sky: location {location}, instance {:?}", inst.id);
}

/// The `SkyBox`'s location (`skybox_set_location`, `0x3537B8`, as the
/// skies' hand-over `0x22DE88` calls it: `ssx3_fx::stream::Sections`'s
/// `skybox`) shown, the others hidden. Only in a race: the mountain viewer
/// (`--follow`, no race, so no event load gives the `SkyBox` a location)
/// keeps the sky [`spawn`] showed, that of the event riding the location
/// it looks at.
fn show_skybox(stream: Option<Res<crate::world::stream::WorldStream>>, ride: Option<Res<crate::ride::Ride>>, mut skies: Query<(&Sky, &mut Visibility)>) {
    let (Some(stream), Some(_)) = (stream, ride) else { return };
    let at = stream.streaming.sections.skybox;
    for (sky, mut v) in &mut skies {
        let want = if at == Some(usize::from(sky.0)) { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            if want == Visibility::Inherited {
                info!("sky: location {}", sky.0);
            }
            *v = want;
        }
    }
}

/// Keeps the sky at the camera's eye (`0x2D1948(0x2D1980())`: the camera of
/// the view being drawn, its position `+0x20`), after the camera moved.
fn follow_camera(cameras: Query<&Transform, (crate::views::MainView, Without<Sky>)>, mut skies: Query<&mut Transform, With<Sky>>) {
    let Some(eye) = cameras.iter().next().map(|t| t.translation) else { return };
    for mut t in &mut skies {
        t.translation = eye;
    }
}
