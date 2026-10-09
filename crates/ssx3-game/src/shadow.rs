//! The riders' shadows on the terrain ([`ssx3_fx::shadow`]; `rider_shadow`
//! `0x122898`, `bezier_draw_shadow_pass` `0x38CF98`): each frame the shadow
//! meshes of every racer in view (`crate::in_view`), posed as drawn, are
//! filled flat into its 128 × 128 texture seen from above (one square each
//! of a shared image), and the terrain patches its box reaches that the
//! camera sees at the 8 × 8 or mixed level are drawn again with the
//! textures taken off them ([`crate::gs::TerrainShadowMaterial`]).

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ssx3_formats::world::mesh;
use ssx3_fx::shadow::{self, Frame, SIZE};

use crate::gs::{TerrainShadowMaterial, TerrainShadowParams};
use crate::world::{TerrainKey, TerrainLooks, to_bevy};

pub struct ShadowPlugin;

impl Plugin for ShadowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_atlas).add_systems(PostUpdate, cast.after(bevy::transform::TransformSystems::Propagate).after(crate::in_view::InViewSet));
    }
}

/// The most shadows drawn (the race's six riders).
const MOST: usize = 6;

/// A shadow mesh: its part's id (the board and bindings are 1 and 2), its
/// positions in model space (cm) and the joints that move them.
pub struct ShadowPart {
    pub part_id: i16,
    pub positions: Vec<Vec3>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// A rider's shadow meshes, skinned like its model, and the joints that
/// bound the shadow (head, left and right hands, left and right feet, hips:
/// `Rider+0xAA8`'s, `shadow_set_bones` `0x374820`).
#[derive(Component)]
pub struct ShadowCaster {
    pub parts: Vec<ShadowPart>,
    pub joints: Vec<Entity>,
    pub inverse_binds: Vec<Mat4>,
    pub bones: [Option<usize>; 6],
}

/// A board's shadow meshes, in the board entity's space.
#[derive(Component)]
pub struct BoardShadow(pub Vec<ShadowPart>);

/// The shadow textures side by side, the GS's values.
#[derive(Resource)]
struct Atlas(Handle<Image>);

fn make_atlas(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = Image::new(
        Extent3d { width: (SIZE * MOST) as u32, height: SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        vec![0; SIZE * MOST * SIZE * 4],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    commands.insert_resource(Atlas(images.add(image)));
}

fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// A patch drawn again: its group and the shadows on it.
type OverlayKey = (TerrainKey, u32);

/// The overlays drawn last frame, and each patch's tessellation.
#[derive(Default)]
struct Overlays {
    entities: HashMap<OverlayKey, (Entity, Handle<Mesh>, Handle<TerrainShadowMaterial>)>,
    tessellated: HashMap<usize, mesh::MeshData>,
}

#[allow(clippy::too_many_arguments)]
fn cast(
    mut commands: Commands,
    ride: Option<Res<crate::ride::Ride>>,
    atlas: Option<Res<Atlas>>,
    terrain: Option<Res<crate::trail::Terrain>>,
    looks: Option<Res<TerrainLooks>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    riders: Query<(&ShadowCaster, &crate::ride::RacerIndex)>,
    boards: Query<(&BoardShadow, &crate::rider_light::BoardOf, &GlobalTransform)>,
    globals: Query<&GlobalTransform>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TerrainShadowMaterial>>,
    mut overlays: Local<Overlays>,
    passes: Res<crate::passes::Passes>,
    in_view: Res<crate::in_view::InView>,
) {
    let (Some(ride), Some(atlas), Some(terrain), Some(looks)) = (ride, atlas, terrain, looks) else { return };
    if !passes.on(crate::passes::Pass::Shadows) {
        for (_, (entity, _, _)) in overlays.entities.drain() {
            commands.entity(entity).despawn();
        }
        return;
    }
    let Some(eye) = cameras.iter().next().map(|c| game(c.translation())) else { return };
    let mut texels = vec![0u8; MOST * SIZE * SIZE];
    let mut frames: [Option<Frame>; MOST] = [None; MOST];
    for (caster, index) in &riders {
        let k = index.0;
        // Only a rider in view (`rider_shadow_if_visible`, `Rider+0xB18`).
        let Some(racer) = ride.race.racers.get(k).filter(|_| k < MOST && in_view.of(k)) else { continue };
        let skin: Vec<Mat4> = caster.joints.iter().zip(&caster.inverse_binds).map(|(&e, ib)| globals.get(e).map_or(Mat4::IDENTITY, |g| Mat4::from(g.affine())) * *ib).collect();
        let joint = |j: Option<usize>| j.and_then(|j| caster.joints.get(j)).and_then(|&e| globals.get(e).ok()).map(|g| game(g.translation()));
        let Some(bones) = caster.bones.iter().map(|&j| joint(j)).collect::<Option<Vec<Vec3>>>() else { continue };
        // The feet's midpoint (`Rider+0x918`, `+0x8E8`), the board's up
        // (`Rider+0x1C0`), the light straight down.
        let centre = (bones[3] + bones[4]) * 0.5;
        let frame = Frame::new(centre, racer.board.up, shadow::LIGHT, &bones);
        let on_ground = racer.board.physics_mode() == ssx3_ride::camera::Mode::Ground;
        let square = &mut texels[k * SIZE * SIZE..(k + 1) * SIZE * SIZE];
        // The model's parts in their ids' order, the board's among them.
        let mut drawn: Vec<(i16, Vec<Vec3>, &[u32])> = caster
            .parts
            .iter()
            .map(|p| {
                let world = p.positions.iter().zip(&p.joints).zip(&p.weights).map(|((&q, j), w)| {
                    let m = (0..4).fold(Mat4::ZERO, |acc, i| acc + skin.get(usize::from(j[i])).copied().unwrap_or(Mat4::IDENTITY) * w[i]);
                    game(m.transform_point3(q))
                });
                (p.part_id, world.collect(), p.indices.as_slice())
            })
            .collect();
        for (board, of, g) in &boards {
            if of.0 == k {
                let m = Mat4::from(g.affine());
                drawn.extend(board.0.iter().map(|p| (p.part_id, p.positions.iter().map(|&q| game(m.transform_point3(q))).collect(), p.indices.as_slice())));
            }
        }
        drawn.sort_by_key(|d| d.0);
        for (part_id, world, indices) in &drawn {
            let grey = shadow::grey(*part_id, on_ground);
            for t in indices.chunks_exact(3) {
                let at = |i: u32| world.get(i as usize).copied().unwrap_or(Vec3::ZERO);
                frame.fill(square, [at(t[0]), at(t[1]), at(t[2])], grey);
            }
        }
        frames[k] = Some(frame);
    }
    if let Some(mut image) = images.get_mut(&atlas.0)
        && let Some(data) = image.data.as_mut()
    {
        for y in 0..SIZE {
            for k in 0..MOST {
                for x in 0..SIZE {
                    let v = texels[k * SIZE * SIZE + y * SIZE + x];
                    let at = (y * SIZE * MOST + k * SIZE + x) * 4;
                    data[at..at + 4].copy_from_slice(&[v, v, v, 0x80]);
                }
            }
        }
    }
    // The patches each shadow reaches, by group and the shadows on them.
    let mut masks: HashMap<usize, u32> = HashMap::new();
    for (k, frame) in frames.iter().enumerate() {
        let Some(frame) = frame else { continue };
        let [a0, a1, b0, b1] = frame.bounds;
        let centre = frame.view.inverse().transform_point3(Vec3::new((a0 + a1) * 0.5, (b0 + b1) * 0.5, 0.0));
        let reach = ((a1 - a0).powi(2) + (b1 - b0).powi(2)).sqrt() * 0.5;
        for i in terrain.0.indices_near(centre, reach) {
            let Some(p) = terrain.0.patch(i) else { continue };
            if shadow::receives(p, eye) && frame.touches(Vec3::from(p.bounds_min), Vec3::from(p.bounds_max)) {
                *masks.entry(i).or_default() |= 1 << k;
            }
        }
    }
    let mut groups: HashMap<OverlayKey, Vec<usize>> = HashMap::new();
    for (&i, &mask) in &masks {
        if let Some(p) = terrain.0.patch(i) {
            groups.entry((TerrainLooks::key(p), mask)).or_default().push(i);
        }
    }
    let texture = std::array::from_fn(|k| frames[k].map_or(Mat4::ZERO, |f| f.texture));
    let mut seen = Vec::new();
    for (key, patches) in groups {
        let Some((tex, lightmap, params, env)) = looks.groups.get(&key.0) else { continue };
        let mut m = mesh::MeshData::default();
        for &i in &patches {
            let Some(p) = terrain.0.patch(i) else { continue };
            let t = overlays.tessellated.entry(i).or_insert_with(|| mesh::tessellate([p], looks.subdiv).pop().unwrap_or_default());
            let base = m.positions.len() as u32;
            m.positions.extend_from_slice(&t.positions);
            m.uvs.extend_from_slice(&t.uvs);
            m.lightmap_uvs.extend_from_slice(&t.lightmap_uvs);
            m.normals.extend_from_slice(&t.normals);
            m.indices.extend(t.indices.iter().map(|&j| base + j));
        }
        let mut bevy_mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        bevy_mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.iter().map(|&p| to_bevy(p).to_array()).collect::<Vec<_>>());
        bevy_mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs);
        bevy_mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, m.lightmap_uvs);
        if env.is_some() {
            // As the terrain's mesh: the environment pass's normals.
            bevy_mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.iter().map(|n| [n[0], n[2], -n[1]]).collect::<Vec<_>>());
        }
        bevy_mesh.insert_indices(Indices::U32(m.indices));
        let off = UVec4::new(u32::from(!passes.on(crate::passes::Pass::Lightmap)), u32::from(!passes.on(crate::passes::Pass::Env)), 0, 0);
        let params = TerrainShadowParams { clamp: params.clamp, env: params.env, off, mask: UVec4::new(key.1, 0, 0, 0), texture };
        match overlays.entities.get(&key) {
            Some((_, mesh_handle, material)) => {
                let _ = meshes.insert(mesh_handle, bevy_mesh);
                if let Some(mut mat) = materials.get_mut(material) {
                    mat.params = params;
                }
            }
            None => {
                let mesh_handle = meshes.add(bevy_mesh);
                let material = materials.add(TerrainShadowMaterial { params, texture: tex.clone(), lightmap: lightmap.clone(), shadows: atlas.0.clone(), env: env.clone() });
                let entity = commands.spawn((Mesh3d(mesh_handle.clone()), MeshMaterial3d(material.clone()))).id();
                overlays.entities.insert(key, (entity, mesh_handle, material));
            }
        }
        seen.push(key);
    }
    overlays.entities.retain(|key, (entity, _, _)| {
        let keep = seen.contains(key);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
}
