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
    /// The board bones' rest transforms (`board_rootg`, `board_childg`), relative to their parents.
    pub board_bind: [(Vec3, Quat); 2],
    /// Each foot's transform in `board_childg`'s frame (left, right): where the
    /// leg IK puts it, recorded from [`SETUP_CLIP`]'s first frame as the game
    /// does in setup (`docs/code/rider.md`, `rider_setup`).
    pub foot_on_board: Option<[(Vec3, Quat); 2]>,
    /// How each joint plays a mirrored clip, and each board bone
    /// ([`Mirror`]).
    pub mirror: Vec<Mirror>,
    pub board_mirror: [Mirror; 2],
    /// The joints the reactions' bone mask covers (`Rider+0x8C8`, by name:
    /// upperspine, neck, head, both clavicles and arms).
    pub upper_body: Vec<bool>,
}

/// The bones of the mask at `Rider+0x8C8` (the game builds it from this list
/// of names, `0x310A10`).
const UPPER_BODY: [&str; 13] = [
    "upperspine",
    "neck",
    "head",
    "clavicleleft",
    "bicepleft",
    "biceptwistleft",
    "forearmleft",
    "handleft",
    "clavicleright",
    "bicepright",
    "biceptwistright",
    "forearmright",
    "handright",
];

/// How a bone plays a clip mirrored (`anim_blend`, `docs/code/anim.md`):
/// it takes its partner's channels (the bone record's u16 at +0x16, itself
/// for a bone on the middle), its rotation's components picked by the
/// record's table at +0x18 (k < 4 takes component k of x, y, z, w; k ≥ 4
/// takes component k − 4 negated), and its translation scaled by the
/// record's fourth vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    pub partner: usize,
    pub table: [u8; 4],
    pub scale: Vec3,
}

impl Mirror {
    fn of(b: &mpf::Bone) -> Self {
        Mirror { partner: usize::try_from(b.mirror_partner).unwrap_or(0), table: b.mirror_table, scale: Vec3::new(b.scale[0], b.scale[1], b.scale[2]) }
    }

    /// No mirroring: the bone itself, as it is.
    fn none(partner: usize) -> Self {
        Mirror { partner, table: [0, 1, 2, 3], scale: Vec3::ONE }
    }

    fn rotation(&self, q: [f32; 4]) -> [f32; 4] {
        self.table.map(|k| if k < 4 { q[usize::from(k)] } else { -q[usize::from(k & 3)] })
    }
}

/// The clip whose first frame the game poses at setup to record where the feet
/// sit on the board: anim 5, riding.
pub const SETUP_CLIP: usize = 35;

/// The rider's lean, −1 (hard left) to 1, as `ssx3_ride::lean` keeps it:
/// `tilt` (the game's `Rider+0x1F0`) tilts the rider about the board's root
/// bone, and `anim` (`+0x1FC`, trailing it) picks the blend of carving clips.
/// It also carries the brake (`+0x214`, signed by the lean's side), which
/// blends the brake clips.
#[derive(Component, Default, Clone, Copy)]
pub struct Lean {
    pub tilt: f32,
    pub anim: f32,
    pub brake: f32,
    /// Riding switch: the clips play mirrored (the game copies `Rider+0x320`
    /// to its controller's mirror flag, `rider_switch_stance`).
    pub mirror: bool,
    /// A clip laid over the rest by its weight (a grab's layer-1 overlay):
    /// (clip, time, weight).
    pub overlay: Option<(usize, f32, f32)>,
    /// The grind anim's blend (`Rider+0x238`), and a press hold's
    /// (clamp(2 × `+0x274` − 1, ±1)).
    pub grind: f32,
    pub press: f32,
}

/// Degrees of tilt per unit of lean, and the sideways shift per unit (cm,
/// times the model's scale), from `rider_lean` (`docs/code/rider.md`).
pub const LEAN_DEGREES: f32 = 45.0;
pub const LEAN_SHIFT: f32 = 45.0;

/// The board bones in model space (cm, Z up): `board_rootg`'s transform (a
/// root bone, so its local is its model transform) and `board_childg`'s local.
#[derive(Component, Clone, Copy, Debug)]
pub struct BoardPose {
    pub root: (Vec3, Quat),
    pub child: (Vec3, Quat),
}

impl BoardPose {
    /// From a clip's part-1 channel (translation and rotation for each bone),
    /// or the rest pose without one; mirrored with `mirror`'s rules.
    pub fn from_values(values: Option<&[f32]>, bind: &[(Vec3, Quat); 2], mirror: Option<&[Mirror; 2]>) -> Self {
        let bone = |i: usize, v: &[f32]| {
            let m = mirror.map_or(Mirror::none(i), |m| m[i]);
            let s = &v[6 * m.partner.min(1)..];
            let [x, y, z, w] = m.rotation(afl::quaternion([s[3], s[4], s[5]]));
            (Vec3::new(s[0], s[1], s[2]) * m.scale, Quat::from_xyzw(x, y, z, w))
        };
        match values {
            Some(v) if v.len() >= 12 => BoardPose { root: bone(0, v), child: bone(1, v) },
            _ => BoardPose { root: bind[0], child: bind[1] },
        }
    }

    /// `board_childg` in model space.
    pub fn child_model(&self) -> (Vec3, Quat) {
        (self.root.0 + self.root.1 * self.child.0, self.root.1 * self.child.1)
    }

    /// Blended as the game's blender does: translations lerped, rotations
    /// by normalised lerp the short way round.
    pub fn blend(&self, other: &BoardPose, w: f32) -> BoardPose {
        BoardPose {
            root: (self.root.0.lerp(other.root.0, w), self.root.1.lerp(other.root.1, w)),
            child: (self.child.0.lerp(other.child.0, w), self.child.1.lerp(other.child.1, w)),
        }
    }

    /// The game's ground alignment of the board (`rider_pose` step 5): turn
    /// `board_rootg` about `n` × its X axis (the board's length) by `weight` ×
    /// (90° − the angle between them), so at weight 1 the board lies in the
    /// plane normal to `n`.
    pub fn align_to(&mut self, n: Vec3, weight: f32) {
        if weight == 0.0 {
            return;
        }
        let x = self.root.1 * Vec3::X;
        let axis = n.cross(x);
        let s = axis.length();
        if s <= 1e-6 {
            return;
        }
        let a = s.min(1.0).asin();
        let angle = if n.dot(x) < 0.0 { (a - std::f32::consts::FRAC_PI_2) * weight } else { (std::f32::consts::FRAC_PI_2 - a) * weight };
        self.root.1 = (Quat::from_axis_angle(axis / s, angle) * self.root.1).normalize();
    }

    /// The transform that skins the board's meshes (all weighted to
    /// `board_childg`): its posed model transform times its inverse rest one.
    pub fn board_matrix(&self, bind: &[(Vec3, Quat); 2]) -> Mat4 {
        let rest = Mat4::from_rotation_translation(bind[0].1, bind[0].0) * Mat4::from_rotation_translation(bind[1].1, bind[1].0);
        let (p, q) = self.child_model();
        Mat4::from_rotation_translation(q, p) * rest.inverse()
    }
}

/// Model-space transforms (cm, Z up) of every bone for a clip's body channel:
/// the hips take the clip's translation, the others their bind translation;
/// rotations from the clip.
fn model_pose(bones: &[mpf::Bone], values: &[f32]) -> Vec<(Vec3, Quat)> {
    let mut out: Vec<(Vec3, Quat)> = Vec::with_capacity(bones.len());
    for (i, b) in bones.iter().enumerate() {
        let t = if i == 0 && values.len() >= 3 { Vec3::new(values[0], values[1], values[2]) } else { Vec3::from(b.position) };
        let r = values.get(3 + 3 * i..6 + 3 * i).map_or_else(
            || local_bind(b).rotation,
            |v| {
                let [x, y, z, w] = afl::quaternion([v[0], v[1], v[2]]);
                Quat::from_xyzw(x, y, z, w)
            },
        );
        let (pt, pr) = b.parent.and_then(|(_, p)| out.get(p as usize).copied()).unwrap_or((Vec3::ZERO, Quat::IDENTITY));
        out.push((pt + pr * t, pr * r));
    }
    out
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

    fn model_rotation(&self, joint: usize, locals: &Query<&mut Transform>) -> Quat {
        self.model_matrix(joint, locals).map_or(Quat::IDENTITY, |m| m.to_scale_rotation_translation().1)
    }

    /// The game's pose on the board after the clip (`rider_pose`): tilts the
    /// rider by `lean` about the board's root bone (`rider_lean`), aligns the
    /// board to the ground with weight `align`, and holds the feet to it with
    /// the leg IK. Returns the tilt, a model-space matrix applied under the
    /// root; the sideways shift that goes with it is world space, left to the caller.
    pub fn pose_on_board(&self, board: &mut BoardPose, lean: f32, align: f32, ik: bool, locals: &mut Query<&mut Transform>) -> Mat4 {
        let p = board.root.0;
        let r = Quat::from_rotation_y(lean * LEAN_DEGREES.to_radians());
        let tilt = Mat4::from_translation(p) * Mat4::from_quat(r) * Mat4::from_translation(-p);
        // The ground normal, in the tilted model space.
        board.align_to(r.inverse() * Vec3::Z, align);
        if ik {
            self.plant_feet(board, locals);
        }
        tilt
    }

    /// Holds both feet to the board as the game does (`rider_pose` step 6,
    /// `rider_leg_ik`, `docs/code/rider.md`): each foot's target is
    /// `board_childg`'s model transform combined with the foot's setup offset.
    pub fn plant_feet(&self, board: &BoardPose, locals: &mut Query<&mut Transform>) {
        let (Some((left, right)), Some(on_board)) = (self.feet, self.foot_on_board) else { return };
        let (cp, cq) = board.child_model();
        for (foot, (op, oq)) in [(left, on_board[0]), (right, on_board[1])] {
            self.leg_ik(foot, cp + cq * op, cq * oq, locals);
        }
    }

    /// The game's two-bone leg IK, transcribed from `rider_leg_ik` (`0x11F3D8`)
    /// at weight 1. The bone lengths are the shin's and foot's local X; the
    /// knee bends about the animated thigh's local Z by −acos of the law of
    /// cosines, then the thigh swings by the smallest rotation that points the
    /// foot at the target. The foot takes the target's rotation.
    fn leg_ik(&self, foot: usize, target: Vec3, target_rot: Quat, locals: &mut Query<&mut Transform>) {
        let Some(shin) = self.parents[foot] else { return };
        let Some(thigh) = self.parents[shin] else { return };
        let Some(mt) = self.model_matrix(thigh, locals) else { return };
        let (_, mut thigh_rot, hip) = mt.to_scale_rotation_translation();
        let (Ok(ts), Ok(tf)) = (locals.get(self.joints[shin]), locals.get(self.joints[foot])) else { return };
        let (l1, l2) = (ts.translation.x, tf.translation.x);
        let c = ((target.distance_squared(hip) - l1 * l1 - l2 * l2) * 0.5 / (l1 * l2)).clamp(-1.0, 1.0);
        let knee = Quat::from_rotation_z(c.asin() - std::f32::consts::FRAC_PI_2);
        let reached = hip + thigh_rot * Vec3::X * l1 + (thigh_rot * knee) * Vec3::X * l2;
        let (a, b) = ((reached - hip).normalize_or(Vec3::X), (target - hip).normalize_or(Vec3::X));
        let axis = a.cross(b);
        let s = axis.length();
        if s > 1e-5 {
            thigh_rot = Quat::from_axis_angle(axis / s, s.min(1.0).asin()) * thigh_rot;
        }
        let parent_rot = self.parents[thigh].map_or(Quat::IDENTITY, |p| self.model_rotation(p, locals));
        let shin_rot = thigh_rot * knee;
        if let Ok(mut t) = locals.get_mut(self.joints[thigh]) {
            t.rotation = (parent_rot.inverse() * thigh_rot).normalize();
        }
        if let Ok(mut t) = locals.get_mut(self.joints[shin]) {
            t.rotation = knee;
        }
        if let Ok(mut t) = locals.get_mut(self.joints[foot]) {
            t.rotation = (shin_rot.inverse() * target_rot).normalize();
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
    // The board bones' rest transforms and mirroring, from the bindings part.
    let bindings = std::fs::read(char_dir.join("MDLPS2.BIG/board_BindingsA.mpf"))
        .ok()
        .and_then(|b| mpf::parse(&b).ok())
        .and_then(|m| m.into_iter().next())
        .filter(|m| m.bones.len() >= 2);
    let board_bind = bindings.as_ref().map_or([(Vec3::ZERO, Quat::IDENTITY); 2], |m| {
        let t = |b: &mpf::Bone| {
            let l = local_bind(b);
            (l.translation, l.rotation)
        };
        [t(&m.bones[0]), t(&m.bones[1])]
    });
    let board_mirror = bindings.as_ref().map_or([Mirror::none(0), Mirror::none(1)], |m| [Mirror::of(&m.bones[0]), Mirror::of(&m.bones[1])]);
    let mirror = skeleton.iter().map(Mirror::of).collect();
    let mut foot_on_board = None;
    if animated {
        let data = std::fs::read(char_dir.join("ANM.BIG/data/char/basic.afl")).map_err(|e| e.to_string())?;
        // As the game's setup does: pose the riding clip's first frame and
        // record each foot in board_childg's frame.
        if let (Ok(bank), Some((left, right))) = (afl::parse(&data), feet)
            && let Ok(body) = bank.sample(SETUP_CLIP, 0, 0.0)
        {
            let pose = model_pose(&skeleton, &body);
            let board = BoardPose::from_values(bank.sample_part(SETUP_CLIP, 1, 0.0).as_deref(), &board_bind, None);
            let (cp, cq) = board.child_model();
            let offset = |j: usize| {
                let (p, q) = pose[j];
                (cq.inverse() * (p - cp), (cq.inverse() * q).normalize())
            };
            foot_on_board = Some([offset(left), offset(right)]);
        }
        commands.insert_resource(Animation { data, clip: 0, time: 0.0, paused: false });
    }
    let upper_body = skeleton.iter().map(|b| UPPER_BODY.iter().any(|n| b.name.eq_ignore_ascii_case(n))).collect();
    commands.entity(root).insert((Rider { joints, parents, feet, board_bind, foot_on_board, mirror, board_mirror, upper_body }, BoardPose { root: board_bind[0], child: board_bind[1] }));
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

/// A rider's own animation while riding (`crate::ride` picks it): what plays,
/// and what it is fading from. Riders without one play [`Animation`]'s clip.
#[derive(Component, Default)]
pub struct Clips {
    pub current: Playing,
    pub previous: Option<Playing>,
    /// Seconds into the crossfade from `previous`, and its length.
    pub fade: f32,
    pub fade_time: f32,
    /// A reaction playing on layer 1 (`ssx3_ride::reaction`).
    pub reaction: Option<Reaction>,
}

/// A reaction on layer 1: its clip, its time (s) and rate, the seconds since
/// it started, and whether only the upper body takes it. It goes at its end
/// (end behaviour 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reaction {
    pub clip: usize,
    pub time: f32,
    pub rate: f32,
    pub age: f32,
    pub upper: bool,
}

impl Reaction {
    pub fn new(clip: usize, rate: f32, upper: bool) -> Self {
        Reaction { clip, time: 0.0, rate, age: 0.0, upper }
    }

    /// Its weight (`anim_fade_step`, `anim_sub_weight`): faded in from 0 over
    /// 0.23 s, held under (length − time) / 0.33 near the end.
    fn weight(&self, length: f32) -> f32 {
        use ssx3_ride::reaction::{FADE_IN, FADE_OUT};
        (self.age / FADE_IN).min((length - self.time) / FADE_OUT).clamp(0.0, 1.0)
    }
}

/// What a rider plays: one clip, or a lean blend of five.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Clip { clip: usize, looping: bool },
    /// The game's update kind 4 (`docs/code/anim.md`): five clips from hard
    /// left to hard right, two neighbours blended by the animation's lean ([`lean_pair`]).
    Lean([usize; 5]),
    /// Update kind 6: three clips (negative, centre, positive) blended by the
    /// brake, negated in a regular stance ([`brake_pair`]).
    Brake([usize; 3]),
    /// Update kind 5: three clips (negative, centre, positive) by the grind
    /// blend `Rider+0x238`, negated with the stance flag (`0x104238`).
    Grind([usize; 3]),
    /// Update kind 15: a press hold's three clips by its depth (`0x1046B0`).
    Hold([usize; 3]),
    /// Update kind 3: three clips (negative, centre, positive) blended by the
    /// animation's lean the same way.
    Lean3([usize; 3]),
}

impl Motion {
    /// A blend's centre clip, where it starts.
    fn centre(&self) -> usize {
        match *self {
            Motion::Clip { clip, .. } => clip,
            Motion::Lean(c) => c[2],
            Motion::Brake(c) | Motion::Lean3(c) | Motion::Grind(c) | Motion::Hold(c) => c[1],
        }
    }

    /// A blend's two clips and the first one's weight now (`Motion::Clip`: the
    /// clip alone). The handlers negate the lean with the stance flag
    /// (`Rider+0x320`), and the brake without it.
    pub fn pair(&self, lean: &Lean) -> (usize, usize, f32) {
        let side = if lean.mirror { -1.0 } else { 1.0 };
        match *self {
            Motion::Clip { clip, .. } => (clip, clip, 1.0),
            Motion::Lean(c) => lean_pair(c, side * lean.anim),
            Motion::Brake(c) => brake_pair(c, -side * lean.brake),
            Motion::Lean3(c) => brake_pair(c, side * lean.anim),
            Motion::Grind(c) => brake_pair(c, side * lean.grind),
            Motion::Hold(c) => brake_pair(c, lean.press),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playing {
    /// The clip, or for a lean blend its sub-clip 0, whose time `time` is.
    pub clip: usize,
    /// Seconds since it started.
    pub time: f32,
    /// Loops, or holds its last frame.
    pub looping: bool,
    /// The blend (`Motion::Lean` or `Motion::Brake`), if it is one.
    pub blend: Option<Motion>,
    /// Its time is set from outside ([`Clips::drive`]) rather than advanced,
    /// under this key (which anim it is).
    pub driven: Option<u32>,
    /// A second clip blended under it at its own time and weight (the
    /// game's update kind 11), when driven.
    pub second: Option<(usize, f32, f32)>,
}

impl Clips {
    /// Starts `motion`, crossfading over `fade_time` seconds; nothing if it's already playing.
    pub fn start(&mut self, motion: Motion, fade_time: f32) {
        let next = match motion {
            Motion::Clip { clip, looping } => Playing { clip, time: 0.0, looping, blend: None, driven: None, second: None },
            m => Playing { clip: m.centre(), time: 0.0, looping: true, blend: Some(m), driven: None, second: None },
        };
        let same = match next.blend {
            Some(_) => self.current.blend == next.blend,
            None => self.current.blend.is_none() && self.current.clip == next.clip && self.current.driven.is_none(),
        };
        if same {
            return;
        }
        self.previous = Some(self.current);
        self.current = next;
        self.fade = 0.0;
        self.fade_time = fade_time;
    }
}

impl Clips {
    /// Plays `clip` at `time` seconds (with `second` blended under it), as
    /// something else keeps the time (a grab's or the air state's anim,
    /// `ssx3_ride::trick`), crossfading over `fade_time` when `key` (the
    /// anim) changes.
    pub fn drive(&mut self, key: u32, clip: usize, time: f32, second: Option<(usize, f32, f32)>, fade_time: f32) {
        if self.current.driven != Some(key) {
            self.previous = Some(self.current);
            self.fade = 0.0;
            self.fade_time = fade_time;
        }
        self.current = Playing { clip, time, looping: false, blend: None, driven: Some(key), second };
    }
}

/// Update kind 4 (`0x103E28`): the two neighbouring clips of five (hard left
/// … hard right) for the animation's lean `p`, −1 to 1, as (sub-clip 0,
/// sub-clip 1, sub-clip 0's weight). Sub-clip 1 weighs the rest.
pub fn lean_pair(c: [usize; 5], p: f32) -> (usize, usize, f32) {
    if p > 0.5 {
        (c[4], c[3], 2.0 * (p - 0.5))
    } else if p > 0.0 {
        (c[3], c[2], 2.0 * p)
    } else if p > -0.5 {
        (c[2], c[1], 2.0 * p + 1.0)
    } else {
        (c[1], c[0], 2.0 * (p + 1.0))
    }
}

/// Update kind 6's blend (`anim_kind_lean3`, `0x103CC8`): the centre at
/// weight 1 − |p|, with the positive clip for p > 0, else the negative one.
pub fn brake_pair(c: [usize; 3], p: f32) -> (usize, usize, f32) {
    (c[1], if p > 0.0 { c[2] } else { c[0] }, 1.0 - p.abs())
}

/// A clip's length in seconds as the game counts it: its loop period, from
/// the first frame to the last.
fn clip_length(bank: &afl::Bank, clip: usize) -> f32 {
    bank.clips.get(clip).map_or(1.0, |c| f32::from(c.frames.max(2) - 1) / afl::FPS)
}

/// Advances `p` by `dt` seconds. For a lean blend, sub-clip 0 changes with
/// the lean, keeping its phase (`0x103E28`).
fn advance(bank: &afl::Bank, p: &mut Playing, dt: f32, lean: &Lean) {
    if p.driven.is_some() {
        return;
    }
    if let Some(blend) = p.blend {
        let (first, _, _) = blend.pair(lean);
        if first != p.clip {
            p.time *= clip_length(bank, first) / clip_length(bank, p.clip);
            p.clip = first;
        }
    }
    p.time += dt;
}

/// A clip's frame at `time` seconds, looped or held at its end.
fn frame_at(bank: &afl::Bank, clip: usize, time: f32, looping: bool) -> Option<f32> {
    let c = bank.clips.get(clip)?;
    let last = f32::from(c.frames.max(1) - 1);
    let frame = time * afl::FPS;
    Some(if looping && last > 0.0 { frame.rem_euclid(last) } else { frame.min(last) })
}

/// A pose from the clips: the hips' translation (cm), each joint's rotation,
/// and the board bones.
#[derive(Clone)]
struct Pose {
    hips: Vec3,
    rotations: Vec<Quat>,
    board: BoardPose,
}

impl Pose {
    /// Blended as the game's blender does (`anim_blend`): translations
    /// lerped, rotations by normalised lerp the short way round.
    /// As [`Pose::blend`], only the joints in `mask` (their rotations; the
    /// hips' translation and the board stay).
    fn blend_masked(&self, other: &Pose, w: f32, mask: &[bool]) -> Pose {
        let rotations = self.rotations.iter().zip(&other.rotations).enumerate().map(|(i, (a, b))| if mask.get(i).copied().unwrap_or(false) { a.lerp(*b, w) } else { *a }).collect();
        Pose { hips: self.hips, rotations, board: self.board }
    }

    fn blend(&self, other: &Pose, w: f32) -> Pose {
        Pose {
            hips: self.hips.lerp(other.hips, w),
            rotations: self.rotations.iter().zip(&other.rotations).map(|(a, b)| a.lerp(*b, w)).collect(),
            board: self.board.blend(&other.board, w),
        }
    }
}

/// One clip's pose at `frame`: its body channel and its board channel (part
/// 1), mirrored when `mirror` (the hips the only body bone with a translation).
fn clip_pose(bank: &afl::Bank, rider: &Rider, clip: usize, frame: f32, mirror: bool) -> Option<Pose> {
    let v = bank.sample(clip, 0, frame).ok()?;
    let n = rider.joints.len();
    if v.len() < 3 + 3 * n {
        return None;
    }
    let rule = |i: usize| if mirror { rider.mirror.get(i).copied().filter(|m| m.partner < n).unwrap_or(Mirror::none(i)) } else { Mirror::none(i) };
    let rotations = (0..n)
        .map(|i| {
            let m = rule(i);
            let p = m.partner;
            let [x, y, z, w] = m.rotation(afl::quaternion([v[3 + 3 * p], v[4 + 3 * p], v[5 + 3 * p]]));
            Quat::from_xyzw(x, y, z, w)
        })
        .collect();
    let board = BoardPose::from_values(bank.sample_part(clip, 1, frame).as_deref(), &rider.board_bind, mirror.then_some(&rider.board_mirror));
    Some(Pose { hips: Vec3::new(v[0], v[1], v[2]) * rule(0).scale, rotations, board })
}

/// What `p` shows now. A lean blend samples sub-clip 0 at its time and
/// sub-clip 1 at the same phase of its own length, and weighs them as the
/// blender does: below 0.03 counts as 0 and from 0.97 as 1.
fn playing_pose(bank: &afl::Bank, rider: &Rider, p: &Playing, lean: &Lean) -> Option<Pose> {
    let snap = |w: f32| if w < 0.03 { 0.0 } else if w >= 0.97 { 1.0 } else { w };
    let Some(blend) = p.blend else {
        let a = clip_pose(bank, rider, p.clip, frame_at(bank, p.clip, p.time, p.looping)?, lean.mirror);
        // A driven pair (update kind 11): the weights snapped and renormalised as the blender does.
        return match p.second {
            Some((clip, time, w)) => {
                let (w0, w1) = (snap(1.0 - w), snap(w));
                if w1 == 0.0 {
                    return a;
                }
                let b = clip_pose(bank, rider, clip, frame_at(bank, clip, time, true)?, lean.mirror)?;
                match a {
                    Some(a) if w0 > 0.0 => Some(a.blend(&b, w1 / (w0 + w1))),
                    _ => Some(b),
                }
            }
            None => a,
        };
    };
    let (first, second, w) = blend.pair(lean);
    let (w0, w1) = (snap(w), snap(1.0 - w));
    let phase = (p.time / clip_length(bank, first)).rem_euclid(1.0);
    let a = clip_pose(bank, rider, first, phase * clip_length(bank, first) * afl::FPS, lean.mirror)?;
    if w1 == 0.0 {
        return Some(a);
    }
    let b = clip_pose(bank, rider, second, phase * clip_length(bank, second) * afl::FPS, lean.mirror)?;
    Some(a.blend(&b, w1 / (w0 + w1)))
}

/// What [`animate`] reads and writes for each rider.
type Animated = (&'static Rider, Option<&'static mut Clips>, Option<&'static mut BoardPose>, Option<&'static Lean>);

/// Samples the current clip's skeleton channel and poses every rider: hip
/// translation (cm) from the first three values, then a rotation per bone.
/// A rider with [`Clips`] plays its own, crossfading between them as the
/// game's blender does. While riding, the arrows and Space steer and
/// jump, so `,`/`.` step clips and P pauses.
pub fn animate(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    riding: Option<Res<crate::ride::Ride>>,
    viewer: Option<Res<crate::anim_viewer::Viewer>>,
    anim: Option<ResMut<Animation>>,
    mut riders: Query<Animated>,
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
    let global = (*clip).min(count.saturating_sub(1));
    let global_frame = frame_at(&bank, global, *elapsed, true);
    for (rider, mut clips, board, lean) in &mut riders {
        let lean = lean.copied().unwrap_or_default();
        let pose = match clips.as_deref_mut() {
            Some(c) => {
                advance(&bank, &mut c.current, dt, &lean);
                c.fade += dt;
                if let Some(p) = c.previous.as_mut() {
                    advance(&bank, p, dt, &lean);
                }
                if c.fade >= c.fade_time {
                    c.previous = None;
                }
                // Crossfading from the previous motion, blended the same way.
                let weight = if c.fade_time > 0.0 { (c.fade / c.fade_time).clamp(0.0, 1.0) } else { 1.0 };
                let now = playing_pose(&bank, rider, &c.current, &lean);
                match (c.previous.and_then(|p| playing_pose(&bank, rider, &p, &lean)), now) {
                    (Some(old), Some(now)) => Some(old.blend(&now, weight)),
                    (_, now) => now,
                }
            }
            None => global_frame.and_then(|f| clip_pose(&bank, rider, global, f, lean.mirror)),
        };
        let Some(mut pose) = pose else { continue };
        // A higher layer covers the lower by its weight (`anim_blend`).
        if let Some((clip, time, w)) = lean.overlay
            && let Some(over) = frame_at(&bank, clip, time, true).and_then(|f| clip_pose(&bank, rider, clip, f, lean.mirror))
        {
            let w = if w < 0.03 { 0.0 } else if w >= 0.97 { 1.0 } else { w };
            pose = pose.blend(&over, w);
        }
        // A reaction on layer 1, over the upper body or all of it.
        if let Some(c) = clips.as_deref_mut()
            && let Some(mut r) = c.reaction
        {
            let length = clip_length(&bank, r.clip);
            r.time += dt * r.rate;
            r.age += dt;
            c.reaction = (r.time < length).then_some(r);
            if let Some(over) = frame_at(&bank, r.clip, r.time, false).and_then(|f| clip_pose(&bank, rider, r.clip, f, lean.mirror)) {
                let w = r.weight(length);
                let w = if w < 0.03 { 0.0 } else if w >= 0.97 { 1.0 } else { w };
                pose = if r.upper { pose.blend_masked(&over, w, &rider.upper_body) } else { pose.blend(&over, w) };
            }
        }
        if let Some(mut b) = board {
            *b = pose.board;
        }
        for (i, &joint) in rider.joints.iter().enumerate() {
            let Ok(mut t) = joints.get_mut(joint) else { continue };
            t.rotation = pose.rotations[i];
            if i == 0 {
                t.translation = pose.hips;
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
