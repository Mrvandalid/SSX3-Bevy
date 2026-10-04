//! Spawns a skinned rider from extracted part files: the parts of the rider's
//! default outfit (`BOLTPS2.DAT`, with the parts they bring along: Moby's
//! T-shirt) at their highest detail, each texture slot filled with the first
//! variant on disc. The skeleton comes from the top (file id 0).

use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ssx3_formats::rider::{afl, bolt, mpf};
use ssx3_formats::ssh;

/// The texture archive for each rider's file-name prefix.
const TEXTURE_ARCHIVES: [(&str, &str); 10] = [
    ("arielle", "ALLEGTXP"),
    ("elise", "ELISETXP"),
    ("grommet", "GRIFFTXP"),
    ("kaori", "KAORITXP"),
    ("mac", "MACTXP"),
    ("moby", "MOBYTXP"),
    ("rocco", "NATETXP"),
    ("psymon", "PSYMOTXP"),
    ("deiter", "VIGGOTXP"),
    ("zoe", "ZOETXP"),
];

/// The body slots, each a family of variants `{slot}A`, `{slot}B`, … A slot the
/// default outfit leaves empty takes the first variant that has geometry
/// (Mac's `TopA` is a 3-vertex placeholder).
const SLOTS: [&str; 5] = ["Top", "Bottom", "Boots", "Hands", "Head"];

/// Variants with fewer vertices than this at their highest detail are placeholders.
const PLACEHOLDER_VERTICES: usize = 50;

/// A spawned rider: its root and its joints, in skeleton order.
#[derive(Component)]
pub struct Rider {
    pub joints: Vec<Entity>,
    /// Each joint's parent joint (`None` for the hips).
    pub parents: Vec<Option<usize>>,
    /// The left and right foot joints, if the skeleton names them.
    pub feet: Option<(usize, usize)>,
    /// Each joint's bind rotation relative to its parent.
    pub bind: Vec<Quat>,
}

impl Rider {
    /// A joint's model-space transform (cm, Z up) from the joints' local transforms.
    fn model_matrix(&self, joint: usize, locals: &Query<&mut Transform>) -> Option<Mat4> {
        let mut m = Mat4::IDENTITY;
        let mut at = Some(joint);
        while let Some(i) = at {
            m = locals.get(self.joints[i]).ok()?.to_matrix() * m;
            at = self.parents[i];
        }
        Some(m)
    }

    /// Bends each leg so its ankle reaches `targets` (left, right; model space,
    /// cm), as the game does: it plays the clip for the body and places the legs
    /// by IK, both feet held to the board (`docs/formats/rider.md` §6). Two-bone
    /// IK on thigh and shin, bending in the plane the clip's knee points into;
    /// the foot keeps its bind rotation relative to the shin, as it does in the
    /// game's joint palette.
    pub fn plant_feet(&self, targets: (Vec3, Vec3), locals: &mut Query<&mut Transform>) {
        let Some((left, right)) = self.feet else { return };
        for (foot, target) in [(left, targets.0), (right, targets.1)] {
            let Some(shin) = self.parents[foot] else { continue };
            let Some(thigh) = self.parents[shin] else { continue };
            if let Ok(mut t) = locals.get_mut(self.joints[foot]) {
                t.rotation = self.bind[foot];
            }
            let (Some(mt), Some(ms), Some(mf)) = (self.model_matrix(thigh, locals), self.model_matrix(shin, locals), self.model_matrix(foot, locals)) else { continue };
            let (hip, knee, ankle) = (mt.w_axis.truncate(), ms.w_axis.truncate(), mf.w_axis.truncate());
            let (l1, l2) = (hip.distance(knee), knee.distance(ankle));
            let to_target = target - hip;
            let d = to_target.length().clamp((l1 - l2).abs() + 0.01, l1 + l2 - 0.01);
            let dir = to_target.normalize_or(Vec3::NEG_Z);
            // Bend towards where the clip's knee points (toe side if it's straight).
            let bend = (knee - hip) - dir * (knee - hip).dot(dir);
            let bend = bend.try_normalize().unwrap_or_else(|| (Vec3::X - dir * dir.x).normalize_or(Vec3::X));
            let cos = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
            let knee_goal = hip + dir * (l1 * cos) + bend * (l1 * (1.0 - cos * cos).sqrt());
            // Turn the thigh so the knee lands on its goal, then the shin so the ankle reaches the target.
            let turn = |joint: usize, from: Vec3, to: Vec3, locals: &mut Query<&mut Transform>| {
                let Some(m) = self.model_matrix(joint, locals) else { return };
                let parent = self.parents[joint].and_then(|p| self.model_matrix(p, locals)).map_or(Quat::IDENTITY, |pm| pm.to_scale_rotation_translation().1);
                let global = m.to_scale_rotation_translation().1;
                let delta = Quat::from_rotation_arc(from.normalize_or(Vec3::X), to.normalize_or(Vec3::X));
                if let Ok(mut t) = locals.get_mut(self.joints[joint]) {
                    t.rotation = (parent.inverse() * delta * global).normalize();
                }
            };
            turn(thigh, knee - hip, knee_goal - hip, locals);
            let (Some(ms), Some(mf)) = (self.model_matrix(shin, locals), self.model_matrix(foot, locals)) else { continue };
            let (knee, ankle) = (ms.w_axis.truncate(), mf.w_axis.truncate());
            turn(shin, ankle - knee, target - knee, locals);
        }
    }
}

/// A bone's bind transform relative to its parent: translation then rotation
/// (`x, y, z, w`). The bone's fourth vector is not part of it: drawn over the
/// mesh, the skeleton only fits without it.
fn local_bind(b: &mpf::Bone) -> Transform {
    let [x, y, z, w] = b.rotation;
    Transform::from_translation(Vec3::from(b.position)).with_rotation(Quat::from_xyzw(x, y, z, w).normalize())
}

/// Model-space bind matrices, parent before child.
fn bind_pose(bones: &[mpf::Bone]) -> Vec<Mat4> {
    let mut world: Vec<Mat4> = Vec::with_capacity(bones.len());
    for b in bones {
        let parent = b.parent.and_then(|(_, i)| world.get(i as usize).copied()).unwrap_or(Mat4::IDENTITY);
        world.push(parent * local_bind(b).to_matrix());
    }
    world
}

/// Spawns `rider` standing at `feet` (Bevy space), facing `facing`. Returns the
/// rider's root entity and height in metres, or an error naming what's missing.
#[allow(clippy::too_many_arguments)]
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    extracted: &Path,
    rider: &str,
    feet: Vec3,
    facing: Vec3,
) -> Result<(Entity, f32), String> {
    let char_dir = extracted.join("DATA/CHAR");
    let archive = TEXTURE_ARCHIVES.iter().find(|(p, _)| *p == rider).map(|(_, a)| *a).ok_or(format!("unknown rider {rider}"))?;
    let textures_dir = char_dir.join(format!("{archive}.BIG"));

    let mut parts = Vec::new();
    let mut skeleton = None;
    // Part files by lower-case name: the outfit data spells them in lower case.
    let files: std::collections::HashMap<String, PathBuf> = std::fs::read_dir(char_dir.join("MDLPS2.BIG"))
        .map(|dir| dir.filter_map(|e| e.ok().map(|e| e.path())).map(|p| (p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase(), p)).collect())
        .unwrap_or_default();
    let outfit = default_parts(&char_dir, rider);
    for name in &outfit {
        let Some(path) = files.get(name) else { continue };
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let models = mpf::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let Some(model) = models.into_iter().next() else { continue };
        if skeleton.is_none() && model.file_id == 0 && !model.bones.is_empty() {
            skeleton = Some(model.bones.clone());
        }
        parts.push(model);
    }
    for slot in SLOTS {
        let lower = format!("{rider}_{}", slot.to_ascii_lowercase());
        if outfit.iter().any(|p| p.starts_with(&lower)) {
            continue;
        }
        let mut chosen = None;
        for letter in 'A'..='Z' {
            let path = char_dir.join("MDLPS2.BIG").join(format!("{rider}_{slot}{letter}.mpf"));
            let Ok(bytes) = std::fs::read(&path) else { break };
            let models = mpf::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            // The first level of detail is the highest.
            let Some(model) = models.into_iter().next() else { continue };
            // The skeleton lives in the first top, placeholder or not.
            if skeleton.is_none() && model.file_id == 0 && !model.bones.is_empty() {
                skeleton = Some(model.bones.clone());
            }
            if model.meshes.iter().map(|m| m.positions.len()).sum::<usize>() >= PLACEHOLDER_VERTICES {
                chosen = Some(model);
                break;
            }
        }
        parts.extend(chosen);
    }
    let skeleton = skeleton.ok_or("no part carries the skeleton")?;

    // Model space is cm with Z up and the hips at the origin. The root maps it to
    // Bevy (metres, Y up) and stands the feet on the ground.
    let lowest = parts.iter().flat_map(|m| &m.meshes).flat_map(|m| &m.positions).map(|p| p[2]).fold(f32::MAX, f32::min);
    let highest = parts.iter().flat_map(|m| &m.meshes).flat_map(|m| &m.positions).map(|p| p[2]).fold(f32::MIN, f32::max);
    let axes = Mat4::from_cols(Vec4::new(0.01, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, -0.01, 0.0), Vec4::new(0.0, 0.01, 0.0, 0.0), Vec4::W);
    let yaw = (-facing.x).atan2(-facing.z);
    // An animated rider's hips carry their own height (about 90 cm above the feet),
    // so the root sits on the ground; in the bind pose the hips are at the origin.
    let animated = char_dir.join("ANM.BIG/data/char/basic.afl").is_file();
    let lift = if animated { 0.0 } else { -lowest };
    let place = Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), feet) * axes * Mat4::from_translation(Vec3::new(0.0, 0.0, lift));
    let root = commands.spawn((Transform::from_matrix(place), Visibility::default())).id();

    // Joints: one entity per bone, parented like the bones, starting in the bind pose.
    let mut joints: Vec<Entity> = Vec::with_capacity(skeleton.len());
    for b in &skeleton {
        let parent = b.parent.and_then(|(_, i)| joints.get(i as usize).copied()).unwrap_or(root);
        let joint = commands.spawn((local_bind(b), Name::new(b.name.clone()))).id();
        commands.entity(parent).add_child(joint);
        joints.push(joint);
    }
    let inverse: Vec<Mat4> = bind_pose(&skeleton).iter().map(|m| m.inverse()).collect();
    let inverse_bindposes = bindposes.add(SkinnedMeshInverseBindposes::from(inverse));

    let mut slot_materials: std::collections::HashMap<String, Handle<StandardMaterial>> = Default::default();
    for model in &parts {
        for m in &model.meshes {
            let slot = model.materials.get(m.material).cloned().unwrap_or_default();
            let material = slot_materials
                .entry(slot.clone())
                .or_insert_with(|| {
                    let (texture, alpha) = slot_texture(&textures_dir, rider, &slot)
                        .map(|(img, alpha)| (Some(images.add(img)), alpha))
                        .unwrap_or((None, AlphaMode::Opaque));
                    materials.add(StandardMaterial {
                        base_color_texture: texture,
                        alpha_mode: alpha,
                        // Riders are lit by the game's lights; until those are known,
                        // draw them unlit like the rest of the scene.
                        unlit: true,
                        cull_mode: None,
                        double_sided: true,
                        ..default()
                    })
                })
                .clone();
            // Up to four influences per vertex, by bone list position in the skeleton
            // (bones from other parts' files are not wired up yet: they fall to the hips).
            let (mut idx, mut wts) = (Vec::with_capacity(m.influences.len()), Vec::with_capacity(m.influences.len()));
            for infl in &m.influences {
                let mut i = [0u16; 4];
                let mut w = [0f32; 4];
                for (k, inf) in infl.iter().take(4).enumerate() {
                    i[k] = if inf.file_id == 0 && usize::from(inf.bone) < skeleton.len() { u16::from(inf.bone) } else { 0 };
                    w[k] = inf.weight;
                }
                let sum: f32 = w.iter().sum();
                if sum > 0.0 {
                    w.iter_mut().for_each(|x| *x /= sum);
                } else {
                    w[0] = 1.0;
                }
                idx.push(i);
                wts.push(w);
            }
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs.clone());
            mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(idx));
            mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, wts);
            mesh.insert_indices(Indices::U32(m.indices.clone()));
            let child = commands
                .spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(material),
                    SkinnedMesh { inverse_bindposes: inverse_bindposes.clone(), joints: joints.clone() },
                ))
                .id();
            commands.entity(root).add_child(child);
        }
    }
    let parents = skeleton.iter().map(|b| b.parent.and_then(|(_, i)| usize::try_from(i).ok()).filter(|&i| i < skeleton.len())).collect();
    let foot = |side: &str| skeleton.iter().position(|b| b.name.to_ascii_lowercase().contains("foot") && b.name.to_ascii_lowercase().contains(side));
    let feet = foot("left").zip(foot("right"));
    let bind = skeleton.iter().map(|b| local_bind(b).rotation).collect();
    commands.entity(root).insert(Rider { joints, parents, feet, bind });
    if animated {
        let data = std::fs::read(char_dir.join("ANM.BIG/data/char/basic.afl")).map_err(|e| e.to_string())?;
        commands.insert_resource(Animation { data, clip: 0, time: 0.0, paused: false });
    }
    Ok((root, (highest - lowest) / 100.0))
}

/// The animation bank and what is playing. Arrow keys step clips, Space pauses.
#[derive(Resource)]
pub struct Animation {
    pub data: Vec<u8>,
    pub clip: usize,
    pub time: f32,
    pub paused: bool,
}

/// A rider's own clips while riding (`crate::ride` picks them): what plays,
/// and what it is fading from. Riders without one play [`Animation`]'s clip.
#[derive(Component, Default)]
pub struct Clips {
    pub current: Playing,
    pub previous: Option<Playing>,
    /// Seconds into the crossfade from `previous`, and its length.
    pub fade: f32,
    pub fade_time: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playing {
    pub clip: usize,
    /// Seconds since it started.
    pub time: f32,
    /// Loops, or holds its last frame.
    pub looping: bool,
}

impl Clips {
    /// Starts `clip`, crossfading over `fade_time` seconds; nothing if it's already playing.
    pub fn play(&mut self, clip: usize, looping: bool, fade_time: f32) {
        if self.current.clip == clip {
            return;
        }
        self.previous = Some(self.current);
        self.current = Playing { clip, time: 0.0, looping };
        self.fade = 0.0;
        self.fade_time = fade_time;
    }
}

/// A clip's skeleton channel at `time` seconds, looped or held at its end.
fn sample(bank: &afl::Bank, p: &Playing) -> Option<Vec<f32>> {
    let c = bank.clips.get(p.clip)?;
    let frames = f32::from(c.frames.max(1));
    let frame = p.time * afl::FPS;
    let frame = if p.looping { frame % frames } else { frame.min(frames - 1.0) };
    bank.sample(p.clip, 0, frame).ok()
}

/// Samples the current clip's skeleton channel and poses every rider: hip
/// translation (cm) from the first three values, then a rotation per bone.
/// A rider with [`Clips`] plays its own, crossfading between them (rotations
/// slerped, the hips lerped). While riding, the arrows and Space steer and
/// jump, so `,`/`.` step clips and P pauses.
pub fn animate(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    riding: Option<Res<crate::ride::Ride>>,
    viewer: Option<Res<crate::anim_viewer::Viewer>>,
    anim: Option<ResMut<Animation>>,
    mut riders: Query<(&Rider, Option<&mut Clips>)>,
    mut joints: Query<&mut Transform>,
) {
    let Some(mut anim) = anim else { return };
    let Animation { data, clip, time: elapsed, paused } = &mut *anim;
    let Ok(bank) = afl::parse(data) else { return };
    let count = bank.clips.len();
    let step = |c: usize, d: isize| (c as isize + d).rem_euclid(count as isize) as usize;
    let (next, prev, pause) = match riding {
        Some(_) => (KeyCode::Period, KeyCode::Comma, KeyCode::KeyP),
        None => (KeyCode::ArrowRight, KeyCode::ArrowLeft, KeyCode::Space),
    };
    let mut changed = false;
    // The animation viewer has its own keys.
    let keys_on = viewer.is_none();
    if keys_on && keys.just_pressed(next) {
        *clip = step(*clip, 1);
        changed = true;
    }
    if keys_on && keys.just_pressed(prev) {
        *clip = step(*clip, -1);
        changed = true;
    }
    if changed {
        *elapsed = 0.0;
        let c = &bank.clips[*clip];
        info!("clip {} of {count}: hash {:#010x}, {} frames, {} channels", *clip, c.hash, c.frames, c.channels);
    }
    if keys_on && keys.just_pressed(pause) {
        *paused = !*paused;
    }
    let dt = if *paused { 0.0 } else { time.delta_secs() * viewer.as_ref().map_or(1.0, |v| v.speed) };
    *elapsed += dt;
    let global = Playing { clip: (*clip).min(count.saturating_sub(1)), time: *elapsed, looping: true };
    let global_values = sample(&bank, &global);
    for (rider, clips) in &mut riders {
        // This rider's pose, and the one it fades from with the weight of the new one.
        let (values, from) = match clips {
            Some(mut c) => {
                c.current.time += dt;
                c.fade += dt;
                if let Some(p) = c.previous.as_mut() {
                    p.time += dt;
                }
                if c.fade >= c.fade_time {
                    c.previous = None;
                }
                let weight = if c.fade_time > 0.0 { (c.fade / c.fade_time).clamp(0.0, 1.0) } else { 1.0 };
                (sample(&bank, &c.current), c.previous.and_then(|p| sample(&bank, &p)).map(|v| (v, weight)))
            }
            None => (global_values.clone(), None),
        };
        let Some(values) = values else { continue };
        if values.len() < 3 + 3 * rider.joints.len() {
            continue;
        }
        let rotation = |v: &[f32], i: usize| {
            let [x, y, z, w] = afl::quaternion([v[3 + 3 * i], v[4 + 3 * i], v[5 + 3 * i]]);
            Quat::from_xyzw(x, y, z, w)
        };
        for (i, &joint) in rider.joints.iter().enumerate() {
            let Ok(mut t) = joints.get_mut(joint) else { continue };
            let mut r = rotation(&values, i);
            let mut hips = Vec3::new(values[0], values[1], values[2]);
            if let Some((old, w)) = &from
                && old.len() >= values.len()
            {
                r = rotation(old, i).slerp(r, *w);
                hips = Vec3::new(old[0], old[1], old[2]).lerp(hips, *w);
            }
            t.rotation = r;
            if i == 0 {
                t.translation = hips;
            }
        }
    }
}

/// Skeleton lines (parent to child, on top of everything) for every rider, from
/// the live joint transforms.
#[derive(Default, Reflect, bevy::gizmos::config::GizmoConfigGroup)]
pub struct SkeletonGizmos;

pub fn configure_skeleton_gizmos(mut store: ResMut<bevy::gizmos::config::GizmoConfigStore>, args: Res<crate::Args>) {
    let (config, _) = store.config_mut::<SkeletonGizmos>();
    config.depth_bias = -1.0;
    config.line.width = 3.0;
    config.enabled = args.bones; // toggled with B
}

pub fn toggle_skeleton(keys: Res<ButtonInput<KeyCode>>, mut store: ResMut<bevy::gizmos::config::GizmoConfigStore>) {
    if keys.just_pressed(KeyCode::KeyB) {
        let (config, _) = store.config_mut::<SkeletonGizmos>();
        config.enabled = !config.enabled;
    }
}

pub fn draw_skeleton(riders: Query<&Rider>, parents: Query<&ChildOf>, globals: Query<&GlobalTransform>, mut gizmos: Gizmos<SkeletonGizmos>) {
    for rider in &riders {
        for &joint in &rider.joints {
            let (Ok(parent), Ok(here)) = (parents.get(joint), globals.get(joint)) else { continue };
            if let (true, Ok(there)) = (rider.joints.contains(&parent.parent()), globals.get(parent.parent())) {
                gizmos.line(there.translation(), here.translation(), Color::srgb(1.0, 0.2, 0.2));
            }
        }
    }
}

/// Meshes with their materials, ready to spawn as children.
pub type Pieces = Vec<(Handle<Mesh>, Handle<StandardMaterial>)>;

/// A rider's board: the deck (`board_BoardFlexA`) and bindings
/// (`board_BindingsA`), drawn unskinned in the board's own space (cm, Z up,
/// the deck along X), with the rider's first board graphic (`{rider}_bord_…`).
pub fn board(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    extracted: &Path,
    rider: &str,
) -> Result<Pieces, String> {
    let char_dir = extracted.join("DATA/CHAR");
    let archive = TEXTURE_ARCHIVES.iter().find(|(p, _)| *p == rider).map(|(_, a)| *a).ok_or(format!("unknown rider {rider}"))?;
    // Opaque: the board graphic's alpha (0–99 of 255, mean 13 on Zoe's) isn't
    // transparency; with `board_enviro.ssh` beside it, probably a reflection mask.
    let texture = slot_texture(&char_dir.join(format!("{archive}.BIG")), rider, "bord").map(|(img, _)| images.add(img));
    let material = materials.add(StandardMaterial { base_color_texture: texture, alpha_mode: AlphaMode::Opaque, unlit: true, cull_mode: None, double_sided: true, ..default() });
    let mut out = Vec::new();
    for file in ["board_BoardFlexA", "board_BindingsA"] {
        let path = char_dir.join("MDLPS2.BIG").join(format!("{file}.mpf"));
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let models = mpf::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        for m in models.iter().take(1).flat_map(|m| &m.meshes) {
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs.clone());
            mesh.insert_indices(Indices::U32(m.indices.clone()));
            out.push((meshes.add(mesh), material.clone()));
        }
    }
    Ok(out)
}

/// The part files of `rider`'s default outfit, lower case. Head and hands come
/// as cutscene parts (`…_nis`) with the in-game part beside them under the same
/// name without `_nis`; cutscene-only parts (eyes, the right-hand dummy) and the
/// board (spawned on its own) are left out. Empty without the outfit data.
fn default_parts(char_dir: &Path, rider: &str) -> Vec<String> {
    let Some(b) = std::fs::read(char_dir.join("BOLTPS2.DAT")).ok().and_then(|d| bolt::parse(&d).ok()) else { return Vec::new() };
    let Some(character) = b.character(rider) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for item in b.default_outfit(character) {
        let Some(file) = item.part_file().map(str::to_ascii_lowercase) else { continue };
        if file.starts_with("board_") || file.contains("_eyes") || file.contains("_dummy") {
            continue;
        }
        let file = file.replace("_nis.mpf", ".mpf");
        if !out.contains(&file) {
            out.push(file);
        }
    }
    out
}

/// The first texture file for `slot` (`{rider}_{slot}_….ssh`, sorted), decoded,
/// with the image whose name is the slot.
fn slot_texture(dir: &Path, rider: &str, slot: &str) -> Option<(Image, AlphaMode)> {
    let prefix = format!("{rider}_{slot}_");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ssh") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&prefix)))
        .collect();
    files.sort();
    let images = ssh::decode(&std::fs::read(files.first()?).ok()?).ok()?;
    let img = images.iter().find(|i| i.short_name == slot).or(images.first())?;
    let alpha = if img.rgba.chunks_exact(4).any(|p| p[3] < 250) { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque };
    Some((
        Image::new(
            Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
            TextureDimension::D2,
            img.rgba.clone(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        ),
        alpha,
    ))
}
