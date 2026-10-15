//! The riders' shadows on the terrain ([`ssx3_fx::shadow`]; `rider_shadow`
//! `0x122898`, `bezier_draw_shadow_pass` `0x38CF98`): each frame the shadow
//! meshes of every racer in view (`crate::in_view`), posed as drawn, are
//! filled flat into its 128 × 128 texture seen from above (one square each
//! of a shared image), and the terrain patches its box reaches that the
//! camera sees at the 8 × 8 or mixed level are drawn again, tessellated as
//! the terrain is this frame (`crate::tess`), with the textures taken off
//! them ([`crate::gs::TerrainShadowMaterial`]).

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ssx3_formats::world::mesh;
use ssx3_fx::shadow::{self, Frame, SIZE};

use crate::gs::{TerrainShadowMaterial, TerrainShadowParams};
use crate::world::{TerrainKey, TerrainLooks};

pub struct ShadowPlugin;

impl Plugin for ShadowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(crate::mode::AppState::Race), make_atlas).add_systems(PostUpdate, cast.after(bevy::transform::TransformSystems::Propagate).after(crate::in_view::InViewSet).after(crate::tess::TessSet).before(bevy::asset::AssetEventSystems).in_set(crate::mode::RaceSystems));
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
    commands.insert_race_resource(Atlas(images.add(image)));
}

fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// A patch drawn again: its group and the shadows on it.
/// An overlay: its terrain's look, the shadows on it, and the view it is
/// drawn in (0 with one view; split screen's views each their own,
/// `rider_shadow_if_visible` from each view's `riders_draw`).
type OverlayKey = (TerrainKey, u32, u8);

/// The overlays drawn last frame.
#[derive(Default)]
struct Overlays {
    entities: HashMap<OverlayKey, (Entity, Handle<Mesh>, Handle<TerrainShadowMaterial>)>,
}

#[allow(clippy::too_many_arguments)]
fn cast(
    mut commands: Commands,
    ride: Option<Res<crate::ride::Ride>>,
    atlas: Option<Res<Atlas>>,
    terrain: Option<Res<crate::trail::Terrain>>,
    // The `soft-seams` mod's table and arrays (`crate::soft_seams`).
    (looks, seams): (Option<Res<TerrainLooks>>, Option<Res<crate::soft_seams::Seams>>),
    tess: Option<Res<crate::tess::TerrainTess>>,
    riders: Query<(&ShadowCaster, &crate::ride::RacerIndex)>,
    boards: Query<(&BoardShadow, &crate::rider_light::BoardOf, &GlobalTransform)>,
    globals: Query<&GlobalTransform>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TerrainShadowMaterial>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut overlays: Local<crate::mode::Fresh<Overlays>>,
    passes: Res<crate::passes::Passes>,
    (in_view, split, args): (Res<crate::in_view::InView>, Res<crate::in_view::SplitDraw>, Res<crate::Args>),
) {
    let overlays = overlays.get(&race_epoch);
    let (Some(ride), Some(atlas), Some(terrain), Some(looks), Some(tess), Some(seams)) = (ride, atlas, terrain, looks, tess, seams) else { return };
    // With the mod on (or `smooth-lightmaps`, for its tiles), the overlays'
    // vertices carry their patch for its seam.
    let blend = seams.on() || crate::mods::on(&args, ssx3_mods::Mod::SmoothLightmaps);
    let arrays = seams.arrays();
    if !passes.on(crate::passes::Pass::Shadows) {
        for (_, (entity, _, _)) in overlays.entities.drain() {
            commands.entity(entity).despawn();
        }
        return;
    }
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
        // A cinematic's actor: the up of the frame `rider_actor_step` syncs
        // (`rider_sync_frame` of `+0x120`), in physics mode 3, so its board
        // greyed as off the ground (`rider_reset_for_run`, `0x123640`).
        let acting = ride.cine.acting.get(k).and_then(Option::as_ref);
        let up = acting.map_or(racer.board.up, |a| a.axes().2);
        let frame = Frame::new(centre, up, shadow::LIGHT, &bones);
        let on_ground = acting.is_none() && racer.board.physics_mode() == ssx3_ride::camera::Mode::Ground;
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
    // The patches each shadow reaches, by group and the shadows on them,
    // for each view: in split screen a view draws the shadows of the
    // riders in it on the patches its own lists take.
    let views = if split.on { 2 } else { 1 };
    let mut groups: HashMap<OverlayKey, Vec<usize>> = HashMap::new();
    for v in 0..views {
        let mut masks: HashMap<usize, u32> = HashMap::new();
        for (k, frame) in frames.iter().enumerate() {
            let Some(frame) = frame.filter(|_| split.shows(v, k)) else { continue };
            let [a0, a1, b0, b1] = frame.bounds;
            let centre = frame.view.inverse().transform_point3(Vec3::new((a0 + a1) * 0.5, (b0 + b1) * 0.5, 0.0));
            let reach = ((a1 - a0).powi(2) + (b1 - b0).powi(2)).sqrt() * 0.5;
            for i in terrain.0.indices_near(centre, reach) {
                let Some(p) = terrain.0.patch(i) else { continue };
                // The patches drawn from the 8 × 8 and mixed lists this
                // frame (`crate::tess`; `bezier_patch_shadow_mask`).
                if tess.takes_shadows_in(v, i) && frame.touches(Vec3::from(p.bounds_min), Vec3::from(p.bounds_max)) {
                    *masks.entry(i).or_default() |= 1 << k;
                }
            }
        }
        for (&i, &mask) in &masks {
            if let Some(p) = terrain.0.patch(i) {
                groups.entry((TerrainLooks::key(p), mask, v as u8)).or_default().push(i);
            }
        }
    }
    let texture = std::array::from_fn(|k| frames[k].map_or(Mat4::ZERO, |f| f.texture));
    let mut seen = Vec::new();
    for (key, patches) in groups {
        let Some((tex, lightmap, params, env)) = looks.groups.get(&key.0) else { continue };
        // The patches as the terrain's cells have them this frame: the same
        // vertices and cuts, so the depths match the terrain's exactly.
        let mut m = mesh::MeshData::default();
        let mut owner = Vec::new();
        for &i in &patches {
            if let Some(p) = terrain.0.patch(i) {
                tess.fine.append(&mut m, i, p, tess.lod_in(usize::from(key.2), i), env.is_some());
                if blend {
                    owner.resize(m.positions.len(), i as u32);
                }
            }
        }
        let mut bevy_mesh = crate::tess::terrain_mesh(m, env.is_some());
        if blend {
            bevy_mesh.insert_attribute(crate::gs::ATTRIBUTE_PATCH, owner);
        }
        let off = UVec4::new(u32::from(!passes.on(crate::passes::Pass::Lightmap)), u32::from(!passes.on(crate::passes::Pass::Env)), 0, 0);
        let params = TerrainShadowParams { clamp: params.clamp, env: params.env, off, mask: UVec4::new(key.1, 0, 0, 0), texture, lod: params.lod };
        match overlays.entities.get(&key) {
            Some((_, mesh_handle, material)) => {
                let _ = meshes.insert(mesh_handle, bevy_mesh);
                if let Some(mut mat) = materials.get_mut(material) {
                    mat.params = params;
                    if mat.seam_0 != arrays[0] {
                        crate::soft_seams::SeamBindings::set_arrays(&mut *mat, arrays.clone());
                    }
                }
            }
            None => {
                let mesh_handle = meshes.add(bevy_mesh);
                let [seam_0, seam_1, seam_2, seam_3] = arrays.clone();
                let material = materials.add(TerrainShadowMaterial { params, texture: tex.clone(), lightmap: lightmap.clone(), shadows: atlas.0.clone(), env: env.clone(), seams: seams.buffer.clone(), seam_0, seam_1, seam_2, seam_3, sharp: crate::looks::SHARP_SAMPLER, looks: crate::looks::LOOKS, lightmap_rects: crate::looks::LIGHTMAP_RECTS });
                let mut entity = commands.spawn((Mesh3d(mesh_handle.clone()), MeshMaterial3d(material.clone()), crate::mesh_changes::DynamicMesh));
                if split.on {
                    entity.insert(crate::views::view_layer(usize::from(key.2)));
                }
                let entity = entity.id();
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
