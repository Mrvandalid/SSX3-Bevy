//! Spawns a skinned rider from extracted part files: the parts and textures
//! of the rider's outfit as `rider_setup` loads them (`BOLTPS2.DAT`: the
//! items its character's record has worn, a new career's by default, or
//! every item of an override character, 10–16), at their highest detail.
//! The skeleton comes from the top (file id 0).

use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ssx3_formats::rider::{afl, bolt, mpf};
use ssx3_formats::ssh;

use crate::render::gs::RiderMaterial;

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
    /// The joints each layer-1 mask covers
    /// (`ssx3_rider::pose::BoneMask::LISTED`).
    pub masks: [Vec<bool>; 3],
    /// The parts with bones of their own (hair, antennae, backpacks), hung
    /// off the skeleton and posed by the flap anims ([`Flap`]).
    pub accessories: Vec<Accessory>,
    /// The joints whose frames the flap layers read (head, middlespine,
    /// hips: `Rider+0x8A8`, `+0x8AC`, `+0x89C`), and each one's model
    /// rotation in [`SETUP_CLIP`]'s first frame as setup poses it, plain and
    /// mirrored (`Rider+0x950`…`+0x9C0`, kept conjugated).
    pub flap_bones: [Option<usize>; 3],
    pub flap_rest: [[Quat; 3]; 2],
    /// The in-game hands' (model part 7's) morph keys: per key, the key
    /// whose value a mirrored clip gives it (`Part+0x40`, `mpf::Model::morph_ids`
    /// of the part's highest level: the left hand's nine and the right's
    /// swapped); empty without a morphing part 7.
    pub hand_ids: Vec<i32>,
    /// The slots a cinematic's actor hides when its byte `+0x06` asks
    /// (`rider_reset_for_run` `0x123640`, shown again by
    /// `rider_object_restart` `0x123B48`): those of the worn items with
    /// bit 0x40 (backpacks, wings, packs: [`bolt::Item::slot`]).
    pub nis_hide: Vec<i16>,
}

/// The in-game hands' morph weights as the blender left them (`Model+0x3C`
/// from part 7's first morph): the riding's, tricks' and crashes' clips'
/// part-7 channel blended over the anim layers ([`animate`]), which
/// [`morph_parts`] moves the hands' vertices by.
#[derive(Component, Default)]
pub struct HandMorphs(pub Vec<f32>);

/// A part's mesh at a level of detail (0 the highest, `…_H`; 1 `…_M`; 2
/// `…_L`) and the rider's root: `rider_draw` (`0x122448`) draws the model
/// at the level `rider_lod` gave it (`Rider+0x898`, `crate::render::in_view`).
#[derive(Component, Clone, Copy)]
pub struct RiderLevel {
    pub level: u8,
    pub root: Entity,
    /// The part's slot in the model: its file id.
    pub slot: i16,
}

/// Whether a part's slot is shown: `rider_setup`'s state 6 and
/// `rider_object_restart` (`0x123B48`) hide the cutscene parts' slots (5
/// the head, 6 the eyes, 8 the hands, 9 the right hand's dummy, 11 the PDA)
/// and show the in-game head and hands (4, 7); a cinematic's actor
/// (`rider_reset_for_run` `0x123640`, `docs/code/nis.md`) shows 5, 6, 8 and
/// 9 and hides 4 and 7 while it acts; the PDA (11, highest level only)
/// as its clips' markers leave it (`pda`, `crate::nis::Acting::pda`); and
/// while an actor's byte `+0x06` is set, its worn items' slots with bit
/// 0x40 hidden (`hidden`: [`Rider::nis_hide`]).
pub fn slot_shown(slot: i16, acting: bool, pda: bool, hidden: bool) -> bool {
    if acting && hidden {
        return false;
    }
    match slot {
        5 | 6 | 8 | 9 => acting,
        4 | 7 => !acting,
        11 => pda,
        _ => true,
    }
}

/// A part with bones of its own (a file id other than 0's): its joints,
/// parented as its bones say (to a skeleton bone or one of its own).
pub struct Accessory {
    pub file_id: u8,
    pub joints: Vec<Entity>,
    pub bones: Vec<mpf::Bone>,
}

/// The flap anims (`rider_cloth_flap`, `ssx3_rider::anim::flap_pick`): the
/// wind the race hands over, and what each of layers 3, 4 and 5 plays.
#[derive(Component, Default, Clone)]
pub struct Flap {
    /// The rider's velocity (game space, cm/s; the ground's is zero in the
    /// port) and whether it stalls (state 0xB).
    pub wind: Vec3,
    pub stall: bool,
    /// Until the next pick (s).
    pub wait: f32,
    pub layers: [FlapLayer; 3],
}

/// One flap layer: its pick of seven, and its clips as a layer track holds
/// them (`ssx3_rider::anim::Clips`: the new pick fading in over the others).
#[derive(Default, Clone)]
pub struct FlapLayer {
    pub pick: Option<usize>,
    pub clips: ssx3_rider::anim::Clips,
}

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

/// What a rider's blends read (`ssx3_rider::anim::Inputs`: the lean, the
/// brake, the mirror, the overlay…), as a component.
#[derive(Component, Default, Clone, Copy, Deref, DerefMut)]
pub struct Lean(pub ssx3_rider::anim::Inputs);

/// The lean's sideways shift per unit (cm, times the model's scale), from
/// `rider_lean` (`docs/code/rider.md`).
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

/// Model-space rotations of every bone for a clip's body channel, mirrored
/// by `mirror`'s rules if given.
fn model_rotations(bones: &[mpf::Bone], values: &[f32], mirror: Option<&Vec<Mirror>>) -> Vec<Quat> {
    let mut out: Vec<Quat> = Vec::with_capacity(bones.len());
    for (i, b) in bones.iter().enumerate() {
        let m = mirror.and_then(|m| m.get(i).copied()).filter(|m| m.partner < bones.len()).unwrap_or(Mirror::none(i));
        let r = values.get(3 + 3 * m.partner..6 + 3 * m.partner).map_or_else(
            || local_bind(b).rotation,
            |v| {
                let [x, y, z, w] = m.rotation(afl::quaternion([v[0], v[1], v[2]]));
                Quat::from_xyzw(x, y, z, w)
            },
        );
        let parent = b.parent.and_then(|(_, p)| out.get(p as usize).copied()).unwrap_or(Quat::IDENTITY);
        out.push(parent * r);
    }
    out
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

    /// The game's pose on the board after the clip (`rider_pose`), in the
    /// model's frame (model units): `lean` (about the board root's local
    /// place) and `stand` (about the root) as `rider_lean` turns the root,
    /// for a caller whose frame leaves them out (the anim viewer; riding
    /// draws the tick's root, `crate::ride::pose`, which has them, and
    /// passes none); aligns the board to the ground's normal (`normal`, in
    /// the frame before those turns) with weight `align`, moves it by
    /// `raise` (in that frame: the chatter's lift along `+0x370`), lowers it
    /// by the body's bump absorption, and holds the feet to it with the leg
    /// IK. Returns the tilt, a model-space matrix applied under the frame.
    #[allow(clippy::too_many_arguments)]
    pub fn pose_on_board(&self, board: &mut BoardPose, lean: Quat, stand: Quat, normal: Vec3, align: f32, raise: Vec3, absorb: f32, ik: f32, locals: &mut Query<&mut Transform>) -> Mat4 {
        let p = board.root.0;
        let rot = lean * stand;
        let tilt = Mat4::from_rotation_translation(rot.normalize(), p - lean * p);
        board.align_to(rot.inverse() * normal, align);
        board.root.0 += rot.inverse() * raise;
        // The body's bump absorption lifts the body, not the board
        // (`rider_pose`'s two roots): the board sits that much lower in the
        // model, which the caller lifts by it.
        board.root.0.z -= absorb;
        if ik > 0.0 {
            self.plant_feet(board, ik, locals);
        }
        tilt
    }

    /// Holds both feet to the board as the game does (`rider_pose` step 6,
    /// `rider_leg_ik`, `docs/code/rider.md`): each foot's target is
    /// `board_childg`'s model transform combined with the foot's setup offset.
    pub fn plant_feet(&self, board: &BoardPose, weight: f32, locals: &mut Query<&mut Transform>) {
        let (Some((left, right)), Some(on_board)) = (self.feet, self.foot_on_board) else { return };
        let (cp, cq) = board.child_model();
        for (foot, (op, oq)) in [(left, on_board[0]), (right, on_board[1])] {
            self.leg_ik(foot, cp + cq * op, cq * oq, weight, locals);
        }
    }

    /// The game's two-bone leg IK, transcribed from `rider_leg_ik` (`0x11F3D8`)
    /// at weight 1. The bone lengths are the shin's and foot's local X; the
    /// knee bends about the animated thigh's local Z by −acos of the law of
    /// cosines, then the thigh swings by the smallest rotation that points the
    /// foot at the target. The foot takes the target's rotation.
    fn leg_ik(&self, foot: usize, target: Vec3, target_rot: Quat, weight: f32, locals: &mut Query<&mut Transform>) {
        let Some(shin) = self.parents[foot] else { return };
        let Some(thigh) = self.parents[shin] else { return };
        let Some(mt) = self.model_matrix(thigh, locals) else { return };
        let (_, mut thigh_rot, hip) = mt.to_scale_rotation_translation();
        // Under weight 1 the foot goes only part way from the anim's
        // (`rider_leg_ik`, its rotation by `0x31B778`'s slerp).
        let (target, target_rot) = match self.model_matrix(foot, locals).filter(|_| weight < 1.0) {
            Some(m) => {
                let (_, r, p) = m.to_scale_rotation_translation();
                (p.lerp(target, weight), r.slerp(target_rot, weight))
            }
            None => (target, target_rot),
        };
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
    materials: &mut Assets<RiderMaterial>,
    images: &mut Assets<Image>,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    extracted: &Path,
    rider: &str,
    feet: Vec3,
    facing: Vec3,
) -> Result<(Entity, f32), String> {
    spawn_worn(commands, meshes, materials, images, bindposes, extracted, rider, None, feet, facing)
}

/// [`spawn`], the rider wearing the items `worn` (its profile's, flag
/// 0x10), or a new career's outfit for `None` ([`outfit`]).
#[allow(clippy::too_many_arguments)]
pub fn spawn_worn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<RiderMaterial>,
    images: &mut Assets<Image>,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    extracted: &Path,
    rider: &str,
    worn: Option<&[i16]>,
    feet: Vec3,
    facing: Vec3,
) -> Result<(Entity, f32), String> {
    spawn_model(commands, meshes, materials, images, bindposes, extracted, rider, worn, feet, facing, true, false)
}

/// [`spawn_worn`]; `race` also hands the race its anim bank
/// ([`Animation`]), which the front end's views (`crate::ui::rider_view`,
/// their own bank) don't. `front_end` dresses a front-end view's model as
/// `rider_view_dress_slots` (`0x19F7B8`) does: every slot of a worn item
/// shown (`0x30E888` clears them all, `0x30E940` shows each worn item's
/// four levels), so the cutscene head, eyes and hands the save's record
/// wears, with no in-game head and hands (the race's hand matches) and no
/// PDA (`bolt_game_setup`'s, the race's).
#[allow(clippy::too_many_arguments)]
pub fn spawn_model(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<RiderMaterial>,
    images: &mut Assets<Image>,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    extracted: &Path,
    rider: &str,
    worn: Option<&[i16]>,
    feet: Vec3,
    facing: Vec3,
    race: bool,
    front_end: bool,
) -> Result<(Entity, f32), String> {
    let char_dir = extracted.join("DATA/CHAR");
    let (look, prefix) = outfit(&char_dir, rider, worn, front_end)?;
    let rider = prefix.as_str();

    let mut parts = Vec::new();
    let mut lower = Vec::new();
    let mut skeleton = None;
    // Part files by lower-case name: the outfit data spells them in lower case.
    let files: std::collections::HashMap<String, PathBuf> = ssx3_formats::data::read_dir(char_dir.join("MDLPS2.BIG"))
        .map(|dir| dir.filter_map(|e| e.ok().map(|e| e.path())).map(|p| (p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase(), p)).collect())
        .unwrap_or_default();
    for (model, levels) in fixed_parts(&files, &look)? {
        if skeleton.is_none() && model.file_id == 0 && !model.bones.is_empty() {
            skeleton = Some(model.bones.clone());
        }
        parts.push(model);
        lower.push(levels);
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
    let animated = ssx3_formats::data::is_file(char_dir.join("ANM.BIG/data/char/basic.afl"));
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
    // The accessories' joints after the skeleton's, each under its parent
    // bone (a skeleton bone, or an earlier one of its own part).
    let mut binds = bind_pose(&skeleton);
    let mut skin: std::collections::HashMap<(u8, u8), (usize, Entity)> = (0..skeleton.len()).filter_map(|i| Some(((0, u8::try_from(i).ok()?), (i, joints[i])))).collect();
    let mut skin_joints = joints.clone();
    let mut accessories: Vec<Accessory> = Vec::new();
    for model in &parts {
        let Ok(file) = u8::try_from(model.file_id) else { continue };
        if file == 0 || model.bones.is_empty() || accessories.iter().any(|a| a.file_id == file) {
            continue;
        }
        let mut own = Vec::with_capacity(model.bones.len());
        for (k, b) in model.bones.iter().enumerate() {
            let parent = b.parent.and_then(|(f, i)| skin.get(&(u8::try_from(f).ok()?, u8::try_from(i).ok()?)).copied());
            let (entity, bind) = match parent {
                Some((i, e)) => (e, binds[i]),
                None => (root, Mat4::IDENTITY),
            };
            let joint = commands.spawn((local_bind(b), Name::new(b.name.clone()))).id();
            commands.entity(entity).add_child(joint);
            if let Ok(k) = u8::try_from(k) {
                skin.insert((file, k), (skin_joints.len(), joint));
            }
            binds.push(bind * local_bind(b).to_matrix());
            skin_joints.push(joint);
            own.push(joint);
        }
        accessories.push(Accessory { file_id: file, joints: own, bones: model.bones.clone() });
    }
    let inverse: Vec<Mat4> = binds.iter().map(|m| m.inverse()).collect();
    let inverse_bindposes = bindposes.add(SkinnedMeshInverseBindposes::from(inverse.clone()));
    // Up to four influences per vertex, by (part file, bone): the
    // skeleton's or an accessory's (a bone not found falls to the hips).
    let skin_of = |influences: &[Vec<mpf::Influence>]| -> (Vec<[u16; 4]>, Vec<[f32; 4]>) {
        let (mut idx, mut wts) = (Vec::with_capacity(influences.len()), Vec::with_capacity(influences.len()));
        for infl in influences {
            let mut i = [0u16; 4];
            let mut w = [0f32; 4];
            for (k, inf) in infl.iter().take(4).enumerate() {
                i[k] = skin.get(&(inf.file_id, inf.bone)).and_then(|&(j, _)| u16::try_from(j).ok()).unwrap_or(0);
                w[k] = inf.weight;
            }
            // As the palette sums them (`gfx_blend_bone_palette`): no
            // normalisation. A vertex without a list (none on the disc)
            // stays on its first joint.
            if infl.is_empty() {
                w[0] = 1.0;
            }
            idx.push(i);
            wts.push(w);
        }
        (idx, wts)
    };

    // Each slot's material and, blended, its failing pixels' (`RiderMaterial::failing`).
    let mut slot_materials: std::collections::HashMap<String, (Handle<RiderMaterial>, Option<Handle<RiderMaterial>>)> = Default::default();
    let textures = TextureFiles::load(&look.textures);
    // Each part at the three levels of detail; a part with none of its own
    // at a level keeps its highest there.
    let leveled = parts.iter().zip(&lower).enumerate().flat_map(|(p, (model, [middle, low]))| {
        [(0u8, p, model), (1, p, middle.as_ref().unwrap_or(model)), (2, p, low.as_ref().unwrap_or(model))]
    });
    // `smooth-riders` (`crate::mods::smooth_riders`): the highest level's
    // meshes, every part's together (their joins matched), refined, by
    // part and mesh; `None` with the mod off.
    let smoothed: Option<Vec<Vec<ssx3_mods::smooth_riders::Tris>>> = crate::mods::smooth_riders::current().map(|s| {
        let tris: Vec<_> = parts.iter().flat_map(|model| &model.meshes).map(|m| {
            let (joints, weights) = skin_of(&m.influences);
            // A morphing mesh's targets go through the refinement too, each
            // key's offsets (in the bytes' units) at every vertex.
            let morphs = if m.morphs.iter().any(|k| !k.is_empty()) {
                m.morphs
                    .iter()
                    .map(|key| {
                        let mut d = vec![[0.0f32; 3]; m.positions.len()];
                        for t in key {
                            if let Some(v) = d.get_mut(t.vertex as usize) {
                                let o = t.offset.map(f32::from);
                                *v = [v[0] + o[0], v[1] + o[1], v[2] + o[2]];
                            }
                        }
                        d
                    })
                    .collect()
            } else {
                Vec::new()
            };
            ssx3_mods::smooth_riders::Tris { positions: m.positions.clone(), normals: m.normals.clone(), uvs: m.uvs.clone(), joints, weights, indices: m.indices.clone(), morphs }
        }).collect();
        let start = std::time::Instant::now();
        let fine = ssx3_mods::smooth_riders::smooth(&tris, &s);
        let count = |t: &[ssx3_mods::smooth_riders::Tris]| t.iter().map(|t| t.indices.len() / 3).sum::<usize>();
        let verts = |t: &[ssx3_mods::smooth_riders::Tris]| t.iter().map(|t| t.positions.len()).sum::<usize>();
        info!("smooth-riders: {rider}: {} → {} triangles, {} → {} vertices, {:.1} ms", count(&tris), count(&fine), verts(&tris), verts(&fine), start.elapsed().as_secs_f64() * 1000.0);
        let mut fine = fine.into_iter();
        parts.iter().map(|model| model.meshes.iter().map(|_| fine.next().unwrap_or_default()).collect()).collect()
    });
    // The textures' ids for the draw records' order (`crate::render::gs_sort`):
    // `model_finish` looks the materials up level by level, part by part
    // (`texmgr_find`, by the name cut to four characters), each new name registered in a dynamic slot; taken
    // here as ascending in that order.
    let mut texture_ids: std::collections::HashMap<String, u16> = Default::default();
    // The model's slots in their ids' order (`model_finish`'s sort).
    let mut by_slot: Vec<(&mpf::Model, &[Option<mpf::Model>; 2])> = parts.iter().zip(&lower).collect();
    by_slot.sort_by_key(|(m, _)| m.file_id);
    for level in 0..3 {
        for &(model, [middle, low]) in &by_slot {
            let model = match level {
                0 => model,
                1 => middle.as_ref().unwrap_or(model),
                _ => low.as_ref().unwrap_or(model),
            };
            for name in &model.materials {
                let n = texture_ids.len() as u16;
                texture_ids.entry(name.chars().take(4).collect()).or_insert(n);
            }
        }
    }
    let mut order = 0u32;
    for (level, p, model) in leveled {
        for (k, m) in model.meshes.iter().enumerate() {
            let slot = model.materials.get(m.material).cloned().unwrap_or_default();
            let (material, failing) = slot_materials
                .entry(slot.clone())
                .or_insert_with(|| {
                    let texture = textures.upload(&slot, images);
                    if texture.is_none() {
                        warn!("{rider}: no texture for slot {slot}");
                    }
                    let material = RiderMaterial::new(texture, &slot).lit(&crate::render::rider_light::neutral());
                    let failing = material.failing().map(|f| materials.add(f));
                    (materials.add(material), failing)
                })
                .clone();
            // A morphing mesh's targets (on the `smooth-riders` mod's
            // refined mesh, its refined targets): its positions kept in the
            // main world to be moved ([`morph_parts`]).
            let smooth = smoothed.as_ref().filter(|_| level == 0).map(|f| &f[p][k]);
            let morphs = match smooth {
                Some(t) if !t.morphs.is_empty() => Some(Morphs::new(t.positions.clone(), t.morphs.iter().map(|d| d.iter().enumerate().filter(|(_, o)| **o != [0.0; 3]).map(|(v, &o)| (v as u32, o)).collect()).collect())),
                Some(_) => None,
                None => m.morphs.iter().any(|k| !k.is_empty()).then(|| Morphs::new(m.positions.clone(), m.morphs.iter().map(|key| key.iter().map(|t| (t.vertex, t.offset.map(f32::from))).collect()).collect())),
            };
            let usage = if morphs.is_some() { RenderAssetUsages::default() } else { RenderAssetUsages::RENDER_WORLD };
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usage);
            if let Some(t) = smooth {
                mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, t.positions.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, t.normals.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, t.uvs.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(t.joints.clone()));
                mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, t.weights.clone());
                mesh.insert_indices(Indices::U32(t.indices.clone()));
            } else {
                let (idx, wts) = skin_of(&m.influences);
                mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(idx));
                mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, wts);
                mesh.insert_indices(Indices::U32(m.indices.clone()));
            }
            let mesh = meshes.add(mesh);
            let skin = SkinnedMesh { inverse_bindposes: inverse_bindposes.clone(), joints: skin_joints.clone() };
            // Bevy's frustum test would take the part's box in its bind
            // pose, wherever the clip moves it (a cinematic's clips carry
            // the rider metres from its root): the game culls a rider only
            // by `rider_visible` (`crate::render::in_view`) and draws every triangle
            // in view, so the parts opt out.
            let cull = bevy::camera::visibility::NoFrustumCulling;
            // Every part sorts by the root bone (`crate::render::gs_sort`).
            let texture = crate::render::gs_sort::texture_bits(texture_ids.get(&slot.chars().take(4).collect::<String>()).map_or(-1, |&t| t as i16), -1);
            let sort = crate::render::gs_sort::SortPoint::rider(joints.first().copied().unwrap_or(root), texture, order);
            order += 1;
            // A blended part twice: its failing pixels drawn after it.
            // Only the highest level shows until a race draws the rider
            // (`crate::render::in_view`).
            let shown = if level == 0 && (front_end || slot_shown(model.file_id, false, false, false)) { Visibility::Inherited } else { Visibility::Hidden };
            let level = RiderLevel { level, root, slot: model.file_id };
            if let Some(failing) = failing {
                let child = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(failing), skin.clone(), cull.clone(), sort, level, shown)).id();
                commands.entity(root).add_child(child);
            }
            let child = commands.spawn((Mesh3d(mesh), MeshMaterial3d(material), skin, cull, sort, level, shown)).id();
            if let Some(morphs) = morphs {
                commands.entity(child).insert(morphs);
            }
            commands.entity(root).add_child(child);
        }
    }
    let parents = skeleton.iter().map(|b| b.parent.and_then(|(_, i)| usize::try_from(i).ok()).filter(|&i| i < skeleton.len())).collect();
    let foot = |side: &str| skeleton.iter().position(|b| b.name.to_ascii_lowercase().contains("foot") && b.name.to_ascii_lowercase().contains(side));
    let feet = foot("left").zip(foot("right"));
    // The board bones' rest transforms and mirroring, from the worn bindings part.
    let bindings = look
        .board
        .first()
        .and_then(|f| part_path(&char_dir, f))
        .and_then(|p| ssx3_formats::data::read(p).ok())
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
    let named = |name: &str| skeleton.iter().position(|b| b.name.eq_ignore_ascii_case(name));
    let flap_bones = [named("head"), named("middlespine"), named("hips")];
    let mut flap_rest = [[Quat::IDENTITY; 3]; 2];
    if animated {
        let data = ssx3_formats::data::read(char_dir.join("ANM.BIG/data/char/basic.afl")).map_err(|e| e.to_string())?.to_vec();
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
        // And the flap layers' bones in that frame (`rider_setup` keeps
        // them conjugated): plain, and again mirrored with the stance flag.
        if let Ok(bank) = afl::parse(&data)
            && let Ok(body) = bank.sample(SETUP_CLIP, 0, 0.0)
        {
            for (mirrored, rest) in flap_rest.iter_mut().enumerate() {
                let rotations = model_rotations(&skeleton, &body, (mirrored == 1).then_some(&mirror));
                for (r, bone) in rest.iter_mut().zip(flap_bones) {
                    *r = bone.and_then(|j| rotations.get(j).copied()).unwrap_or(Quat::IDENTITY);
                }
            }
        }
        if race {
            commands.insert_race_resource(Animation { data, clip: 0, time: 0.0, paused: false });
        }
    }
    // Each mask's bones, then whether it has part 7's morph bit (the
    // blender's [`Pose`] slot after the bones').
    let masks = ssx3_rider::pose::BoneMask::LISTED.map(|m| {
        let mut bones = m.of(skeleton.iter().map(|b| b.name.as_str()));
        bones.push(m.morphs());
        bones
    });
    let hand_ids = parts.iter().find(|m| m.file_id == HANDS_PART && !m.morph_ids.is_empty()).map_or_else(Vec::new, |m| m.morph_ids.clone());
    // The shadow meshes and the bones that bound the shadow
    // (`shadow_set_bones` `0x374820`: head, hands, feet, hips).
    let shadow = crate::render::shadow::ShadowCaster {
        parts: parts
            .iter()
            .flat_map(|model| model.shadow.iter().map(move |m| (model.file_id, m)))
            .map(|(part_id, m)| {
                let (joints, weights) = skin_of(&m.influences);
                crate::render::shadow::ShadowPart { part_id, positions: m.positions.iter().map(|&p| Vec3::from(p)).collect(), joints, weights, indices: m.indices.clone() }
            })
            .collect(),
        joints: skin_joints.clone(),
        inverse_binds: inverse,
        bones: ["head", "handleft", "handright", "footleft", "footright", "hips"].map(named),
    };
    commands.entity(root).insert((
        shadow,
        RiderMaterials(slot_materials.into_values().flat_map(|(m, f)| std::iter::once(m).chain(f)).collect()),
        Rider { joints, parents, feet, board_bind, foot_on_board, mirror, board_mirror, masks, accessories, flap_bones, flap_rest, hand_ids, nis_hide: look.nis_hide.clone() },
        HandMorphs::default(),
        BoardPose { root: board_bind[0], child: board_bind[1] },
        Flap::default(),
        WornEmitters(look.emitters.clone()),
    ));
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

pub use ssx3_rider::anim::{Playing, clip_length, frame_at};

/// A rider's own animation (`ssx3_rider::anim::Clips`), as a component.
/// Riding, the race picks and steps it (`external`: [`animate`] only poses
/// it); in the animation viewer it is stepped here.
#[derive(Component, Default, Deref, DerefMut)]
pub struct Clips {
    #[deref]
    pub anim: ssx3_rider::anim::Clips,
    pub external: bool,
}

/// A pose from the clips: the hips' translation (cm), each joint's rotation,
/// and the board bones (none from a clip without the board's part, which
/// doesn't write them: the model keeps what it had, `anim_blend`).
#[derive(Clone)]
pub(crate) struct Pose {
    pub(crate) hips: Vec3,
    pub(crate) rotations: Vec<Quat>,
    pub(crate) board: Option<BoardPose>,
    /// The in-game hands' morph weights (part 7's channel; none from a clip
    /// without it, which doesn't cover them, `anim_blend`).
    hands: Option<Vec<f32>>,
}

/// The model part of the in-game hands, whose morph weights the riding,
/// trick and crash clips of `basic.afl` drive (18 keys).
pub const HANDS_PART: i16 = 7;

/// Morph weights lerped toward `b` by `f`, lane by lane, as `anim_blend`
/// lerps a part's weights (`(1 − f)·w + f·v`); none taken as the other's.
fn lerp_hands(a: Option<&Vec<f32>>, b: Option<&Vec<f32>>, f: f32) -> Option<Vec<f32>> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.iter().zip(b).map(|(&x, &v)| (1.0 - f) * x + f * v).collect()),
        (a, b) => b.or(a).cloned(),
    }
}

/// Two board poses blended; one missing leaves the other's.
fn blend_board(a: Option<BoardPose>, b: Option<BoardPose>, w: f32) -> Option<BoardPose> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.blend(&b, w)),
        (a, b) => b.or(a),
    }
}

/// The blender's values (`ssx3_rider::anim::blend`), as
/// `ssx3_rider::pose::Pose` has them: each joint's rotation, then the
/// hips' translation (in a mask with the hips), then the board's bones (in
/// none of the masks), then the hands' morph weights (in a mask with part
/// 7's morph bit: the flag after its bones, [`Rider::masks`]). The weights
/// are one value to the blender as a bone is: `anim_blend` (`0x30EFD8`)
/// covers a part's morphs by the bit `model_finish` (`0x30D8F8`) gave it,
/// so they take the factor of the group holding that bit.
impl ssx3_rider::anim::Slots for Pose {
    fn slots(&self) -> usize {
        self.rotations.len() + 3
    }

    fn in_mask(&self, i: usize, mask: &[bool]) -> bool {
        let n = self.rotations.len();
        match i {
            _ if i < n => mask.get(i).copied().unwrap_or(false),
            _ if i == n => mask.first().copied().unwrap_or(false),
            _ if i == n + 2 => mask.get(n).copied().unwrap_or(false),
            _ => false,
        }
    }

    fn lerp_slot(&mut self, i: usize, to: &Self, f: f32) {
        let n = self.rotations.len();
        match i {
            _ if i < n => self.rotations[i] = self.rotations[i].lerp(to.rotations.get(i).copied().unwrap_or(Quat::IDENTITY), f),
            _ if i == n => self.hips = self.hips.lerp(to.hips, f),
            _ if i == n + 1 => self.board = blend_board(self.board, to.board, f),
            _ => self.hands = lerp_hands(self.hands.as_ref(), to.hands.as_ref(), f),
        }
    }

    fn copy_slot(&mut self, i: usize, from: &Self) {
        let n = self.rotations.len();
        match i {
            _ if i < n => self.rotations[i] = from.rotations.get(i).copied().unwrap_or(Quat::IDENTITY),
            _ if i == n => self.hips = from.hips,
            _ if i == n + 1 => self.board = from.board.or(self.board),
            _ => self.hands = from.hands.clone().or(self.hands.take()),
        }
    }

    fn writes(&self, i: usize) -> bool {
        let n = self.rotations.len();
        i <= n || (i == n + 1 && self.board.is_some()) || (i == n + 2 && self.hands.is_some())
    }
}

impl Pose {
    /// Blended as the game's blender does (`anim_blend`): translations
    /// lerped, rotations by normalised lerp the short way round.
    fn blend(&self, other: &Pose, w: f32) -> Pose {
        Pose {
            hips: self.hips.lerp(other.hips, w),
            rotations: self.rotations.iter().zip(&other.rotations).map(|(a, b)| a.lerp(*b, w)).collect(),
            board: blend_board(self.board, other.board, w),
            hands: lerp_hands(self.hands.as_ref(), other.hands.as_ref(), w),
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
    // A clip without the board's part (the gate's, crash 0x169's) leaves
    // the board's bones as they were.
    let board = bank.sample_part(clip, 1, frame).filter(|v| v.len() >= 12).map(|v| BoardPose::from_values(Some(&v), &rider.board_bind, mirror.then_some(&rider.board_mirror)));
    // The hands' morph weights (`anim_blend` `0x30EFD8`): the part's
    // channel, a value a key; a mirrored instance's key k takes value
    // `Part+0x40[k]` (the other hand's), an unmirrored one's as they are.
    let hands = bank.sample_part(clip, HANDS_PART as u8, frame).map(|v| match (mirror, rider.hand_ids.is_empty()) {
        (true, false) => rider.hand_ids.iter().map(|&k| usize::try_from(k).ok().and_then(|k| v.get(k)).copied().unwrap_or(0.0)).collect(),
        _ => v,
    });
    Some(Pose { hips: Vec3::new(v[0], v[1], v[2]) * rule(0).scale, rotations, board, hands })
}

/// What `p` shows now. A lean blend samples sub-clip 0 at its time and
/// sub-clip 1 at the same phase of its own length, and weighs them as the
/// blender does: below 0.03 counts as 0 and from 0.97 as 1.
fn playing_pose(bank: &afl::Bank, rider: &Rider, p: &Playing, lean: &Lean) -> Option<Pose> {
    // Through the motion's root transform (its root bones: the hips and the
    // board root), as the blender puts it.
    Some(rooted(unrooted_pose(bank, rider, p, lean)?, p.root))
}

/// `pose` through a root transform (its root bones: the hips and the
/// board root).
fn rooted(mut pose: Pose, root: ssx3_rider::anim::Root) -> Pose {
    if root != ssx3_rider::anim::Root::IDENTITY {
        let r0 = pose.rotations.first().copied().unwrap_or(Quat::IDENTITY);
        let (hips, r0) = root.apply(pose.hips, r0);
        pose.hips = hips;
        if let Some(r) = pose.rotations.first_mut() {
            *r = r0;
        }
        if let Some(b) = &mut pose.board {
            b.root = root.apply(b.root.0, b.root.1);
        }
    }
    pose
}

/// What `p` gives the blender (`anim_track_instances`), as
/// `ssx3_rider::pose::Skeleton::playing_instances` gives it: each sub-clip
/// its own instance with its share of the motion's weight, rooted.
fn playing_instances(bank: &afl::Bank, rider: &Rider, p: &Playing, lean: &Lean) -> Vec<(f32, Pose)> {
    let mut out = Vec::with_capacity(2);
    let mut push = |w: f32, pose: Option<Pose>| {
        if let Some(pose) = pose {
            out.push((w, rooted(pose, p.root)));
        }
    };
    match p.blend {
        None => {
            let a = frame_at(bank, p.clip, p.time, p.looping).and_then(|f| clip_pose(bank, rider, p.clip, f, p.mirror));
            match p.second {
                Some((clip, time, w)) => {
                    push(1.0 - w, a);
                    push(w, frame_at(bank, clip, time, true).and_then(|f| clip_pose(bank, rider, clip, f, p.mirror)));
                }
                None => push(1.0, a),
            }
        }
        Some(blend) => {
            let (first, second, w) = blend.pair(lean);
            let phase = (p.time / clip_length(bank, first)).rem_euclid(1.0);
            push(w, clip_pose(bank, rider, first, phase * clip_length(bank, first) * afl::FPS, p.mirror));
            push(1.0 - w, clip_pose(bank, rider, second, phase * clip_length(bank, second) * afl::FPS, p.mirror));
        }
    }
    out
}

/// The layer-2 instances of `clips`' motions, each sub-clip its own.
fn layer2_instances<'a>(bank: &afl::Bank, rider: &Rider, clips: &ssx3_rider::anim::Clips, lean: &Lean) -> Vec<ssx3_rider::anim::Instance<'a, Pose>> {
    clips
        .layer()
        .filter(|(w, _)| *w >= 0.03)
        .flat_map(|(w, p)| playing_instances(bank, rider, p, lean).into_iter().map(move |(sub, pose)| ssx3_rider::anim::Instance { layer: 2, weight: w * sub, pose, mask: None }))
        .collect()
}

fn unrooted_pose(bank: &afl::Bank, rider: &Rider, p: &Playing, lean: &Lean) -> Option<Pose> {
    let snap = |w: f32| if w < 0.03 { 0.0 } else if w >= 0.97 { 1.0 } else { w };
    let Some(blend) = p.blend else {
        let a = clip_pose(bank, rider, p.clip, frame_at(bank, p.clip, p.time, p.looping)?, p.mirror);
        // A driven pair (update kind 11): the weights snapped and renormalised as the blender does.
        return match p.second {
            Some((clip, time, w)) => {
                let (w0, w1) = (snap(1.0 - w), snap(w));
                if w1 == 0.0 {
                    return a;
                }
                let b = clip_pose(bank, rider, clip, frame_at(bank, clip, time, true)?, p.mirror)?;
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
    let a = clip_pose(bank, rider, first, phase * clip_length(bank, first) * afl::FPS, p.mirror)?;
    if w1 == 0.0 {
        return Some(a);
    }
    let b = clip_pose(bank, rider, second, phase * clip_length(bank, second) * afl::FPS, p.mirror)?;
    Some(a.blend(&b, w1 / (w0 + w1)))
}

/// What [`animate`] reads and writes for each rider.
type Animated = (Entity, &'static Rider, Option<&'static mut Clips>, Option<&'static mut BoardPose>, Option<&'static Lean>, Option<&'static mut Flap>, Option<&'static crate::ride::RacerIndex>, Option<&'static mut HandMorphs>);

/// Samples the current clip's skeleton channel and poses every rider: hip
/// translation (cm) from the first three values, then a rotation per bone.
/// A rider with [`Clips`] plays its own, its layers blended as the game's
/// blender blends them (`ssx3_rider::anim::blend`, as
/// `ssx3_rider::pose::Skeleton::anim_pose` does). A racer last drawn at the
/// farthest level of detail (`Rider+0xB1C`, `crate::render::in_view`) has its
/// accessories at rest. While riding, the arrows and Space steer and jump,
/// so `,`/`.` step clips and P pauses.
#[allow(clippy::too_many_arguments)]
pub fn animate(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    riding: Option<Res<crate::ride::Ride>>,
    viewer: Option<Res<crate::ui::anim_viewer::Viewer>>,
    in_view: Option<Res<crate::render::in_view::InView>>,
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
    for (entity, rider, mut clips, board, lean, flap, index, hands) in &mut riders {
        let lean = lean.copied().unwrap_or_default();
        // The viewer's own clips step here (the race's step with the race).
        if let Some(c) = clips.as_deref_mut()
            && !c.external
        {
            c.anim.step(&bank, dt, 1.0, &lean);
            if let Some(mut r) = c.reaction {
                c.reaction = r.step(dt, clip_length(&bank, r.clip)).then_some(r);
            }
        }
        // A racer a cinematic drives (`Rider+0xAC4`) is posed by what its
        // actor step plays, anim 5 or the script's clip (`rider_actor_step` `0x124788`: on a fresh
        // controller, unmirrored, its roots unturned; `crate::nis::Acting`),
        // which `rider_pose` leaves as it is: in state 0xD no leg IK, and
        // the lean and the board's alignment cleared by its begin
        // (`rider_reset_for_run`, `0x123640`; `docs/code/nis.md`).
        if let Some(pose) = acting_pose(riding.as_deref(), index, rider, &bank) {
            if let Some(mut b) = board
                && let Some(p) = pose.board
            {
                *b = p;
            }
            for (i, &joint) in rider.joints.iter().enumerate() {
                let Ok(mut t) = joints.get_mut(joint) else { continue };
                t.rotation = pose.rotations[i];
                if i == 0 {
                    t.translation = pose.hips;
                }
            }
            // The hands' part hidden while acting ([`slot_shown`]): out of
            // the model's mask, their weights zeroed.
            if let Some(mut h) = hands {
                h.0.fill(0.0);
            }
            continue;
        }
        use ssx3_rider::anim::Instance;
        let at = |clip: usize, time: f32, looping: bool, mirror: bool| frame_at(&bank, clip, time, looping).and_then(|f| clip_pose(&bank, rider, clip, f, mirror));
        let spine = &rider.masks[ssx3_rider::pose::BoneMask::Spine.index().unwrap_or(0)][..];
        let mut xs = Vec::new();
        // Layer 0: a wound-up punch's or held block's hold, over the spine
        // and arms.
        if let Some((clip, time, w)) = lean.fight[1]
            && let Some(pose) = at(clip, time, true, lean.fight_mirror[1])
        {
            xs.push(Instance { layer: 0, weight: w, pose, mask: Some(spine) });
        }
        // Layer 1, newest first: the grabs' overlays; a punch or block and
        // those it was started over, fading out (the spine and arms);
        // reactions or glances over the bones of their masks.
        // In their places on the layer's track, newest first
        // (`ssx3_rider::anim::Clips::next_layer1`).
        let mut layer1 = Vec::new();
        for o in clips.as_deref().map_or(&[][..], |c| &c.overlays[..]) {
            // Its own mirror flag and root transform.
            if let Some(pose) = frame_at(&bank, o.clip, o.time, true).and_then(|f| clip_pose(&bank, rider, o.clip, f, o.mirror)) {
                layer1.push((o.seq, Instance { layer: 1, weight: o.weight, pose: rooted(pose, o.root), mask: None }));
            }
        }
        // Each with the mirror flag it started with (`anim_start_clip`).
        let mirrors = [lean.fight_mirror[0], lean.fight_faded_mirror[0], lean.fight_faded_mirror[1]];
        for ((&(clip, time, w), &mirror), &seq) in lean.fight[..1].iter().chain(&lean.fight_faded).zip(&mirrors).zip(&lean.fight_seq).filter_map(|((x, m), s)| x.as_ref().map(|x| ((x, m), s))) {
            if let Some(pose) = at(clip, time, false, mirror) {
                layer1.push((seq, Instance { layer: 1, weight: w, pose, mask: Some(spine) }));
            }
        }
        for r in clips.as_deref().into_iter().flat_map(|c| c.reaction.iter().chain(&c.reaction_faded)) {
            // Its own mirror flag and root transform, as an overlay's.
            if let Some(pose) = frame_at(&bank, r.clip, r.time, false).and_then(|f| clip_pose(&bank, rider, r.clip, f, r.mirror)) {
                let mask = r.mask.index().map(|m| &rider.masks[m][..]);
                layer1.push((r.seq, Instance { layer: 1, weight: r.weight(clip_length(&bank, r.clip)), pose: rooted(pose, r.root), mask }));
            }
        }
        layer1.sort_by_key(|&(seq, _)| std::cmp::Reverse(seq));
        xs.extend(layer1.into_iter().map(|(_, x)| x));
        // Layer 2: the motions, newest first (or the clip being browsed).
        match clips.as_deref() {
            Some(c) => xs.extend(layer2_instances(&bank, rider, c, &lean)),
            None => xs.extend(global_frame.and_then(|f| clip_pose(&bank, rider, global, f, lean.mirror)).map(|pose| Instance { layer: 2, weight: 1.0, pose, mask: None })),
        }
        // `+0xB1C`: the blend keeps to the body's and the board's bones.
        let body_only = index.zip(in_view.as_deref()).is_some_and(|(k, v)| v.drawn(k.0).body_only);
        let blended = ssx3_rider::anim::blend(&xs);
        // The hands' morph weights: blended with the bones (`anim_blend`,
        // [`Pose`]'s last slot), and zeroed when no instance of weight
        // covers part 7's morph bit (the clip's part, its mask) or the
        // blend keeps to the body and board (`+0x158`).
        if let Some(mut h) = hands {
            let n = rider.joints.len();
            let covered = !body_only && xs.iter().any(|x| x.weight >= 0.03 && x.pose.hands.is_some() && x.mask.is_none_or(|m| m.get(n).copied().unwrap_or(false)));
            h.0 = blended.as_ref().and_then(|p| p.hands.clone()).filter(|_| covered).unwrap_or_default();
        }
        let pose = blended.or_else(|| clips.as_deref().and_then(|c| playing_pose(&bank, rider, &c.current, &lean)));
        let Some(pose) = pose else { continue };
        if let Some(mut b) = board
            && let Some(p) = pose.board
        {
            *b = p;
        }
        for (i, &joint) in rider.joints.iter().enumerate() {
            let Ok(mut t) = joints.get_mut(joint) else { continue };
            t.rotation = pose.rotations[i];
            if i == 0 {
                t.translation = pose.hips;
            }
        }
        if let Some(mut f) = flap {
            flap_step(&bank, entity, rider, &mut f, lean.mirror, dt, body_only, &mut joints);
        }
    }
}

/// Poses `rider`'s joints from the motions on its layer 2 alone, in
/// `bank` (`anim_update` on a front-end view's controller, which plays
/// nothing on the other layers), and gives the board bones' pose; none
/// when nothing plays.
pub fn pose_layer2(bank: &afl::Bank, rider: &Rider, clips: &ssx3_rider::anim::Clips, joints: &mut Query<&mut Transform>) -> Option<BoardPose> {
    let lean = Lean::default();
    let xs = layer2_instances(bank, rider, clips, &lean);
    let pose = ssx3_rider::anim::blend(&xs).or_else(|| playing_pose(bank, rider, &clips.current, &lean))?;
    for (i, &joint) in rider.joints.iter().enumerate() {
        let Ok(mut t) = joints.get_mut(joint) else { continue };
        t.rotation = pose.rotations[i];
        if i == 0 {
            t.translation = pose.hips;
        }
    }
    Some(pose.board.unwrap_or(BoardPose { root: rider.board_bind[0], child: rider.board_bind[1] }))
}

/// The pose of a racer acting in a cinematic (`crate::nis::Acting`): what
/// its controller plays on layer 2, unmirrored and its roots unturned (the
/// begin's controller reset): anim 5 (riding at the cleared lean, from the
/// rider's own bank `own`) or a clip of the script's bank, started as anim
/// 0x1B0 (`anim_play_key`), whose record (`0x4494D0`: update kind 2)
/// loops it; while a blend runs, faded in over what played before.
pub(crate) fn acting_pose(ride: Option<&crate::ride::Ride>, index: Option<&crate::ride::RacerIndex>, rider: &Rider, own: &afl::Bank) -> Option<Pose> {
    let ride = ride?;
    let a = ride.cine.acting.get(index?.0)?.as_ref()?;
    let script = ride.cine.banks.get(&a.script).and_then(|d| afl::parse(d).ok());
    let pose = |p: &crate::nis::Play| match *p {
        crate::nis::Play::Ride(time) => {
            let (motion, _) = ssx3_rider::anim::clips::RIDE;
            let p = Playing { clip: motion.centre(), looping: true, blend: Some(motion), time, ..Playing::default() };
            playing_pose(own, rider, &p, &Lean::default())
        }
        crate::nis::Play::Clip { clip, time, .. } => {
            let bank = script.as_ref()?;
            clip_pose(bank, rider, clip, frame_at(bank, clip, time, true)?, false)
        }
    };
    // The layer's instances by their fade records, newest first.
    use ssx3_rider::anim::Instance;
    let xs: Vec<_> = a.layer().filter(|(w, _)| *w >= 0.03).filter_map(|(w, p)| Some(Instance { layer: 2, weight: w, pose: pose(&p)?, mask: None })).collect();
    ssx3_rider::anim::blend(&xs).or_else(|| pose(&a.play))
}

/// A morphing part's mesh (material group type 256: the PDA, a cutscene's
/// hands and heads; `ssx3_formats::rider::mpf::Morph`): its base positions,
/// its targets, the part's morph weights as the blender left them
/// (`Model+0x3C` from the part's first morph `Part+8`) and those its
/// positions were last moved by.
#[derive(Component)]
pub struct Morphs {
    base: Vec<[f32; 3]>,
    /// Per key, the vertices it moves and their offsets in the bytes'
    /// units (`mpf::Morph`'s, or a refined mesh's between them).
    keys: Vec<Vec<(u32, [f32; 3])>>,
    weights: Vec<f32>,
    drawn: Vec<f32>,
}

impl Morphs {
    fn new(base: Vec<[f32; 3]>, keys: Vec<Vec<(u32, [f32; 3])>>) -> Self {
        let n = keys.len();
        Morphs { base, keys, weights: vec![0.0; n], drawn: vec![0.0; n] }
    }
}

/// An acting racer's morph weights for model part `part` (`anim_blend`
/// `0x30EFD8`, read 2026-10-17): a morphing part takes the channel of its
/// part id as its weights, one value a key (`Part+0x4C` of them), and is
/// covered like a bone by the instances whose clip has that channel, while
/// the model's mask has the part (shown, `model_part_show`): over the
/// actor's layer 2, newest first, each instance from 0.03 adds its weight
/// to the sum and sets the weights toward its values by its weight ÷ the
/// sum (from 0.97 outright, below 0.03 not at all), lane by lane; weights
/// no instance set outright are zeroed. An unmirrored clip's values go in
/// as they are.
fn acting_morphs(ride: &crate::ride::Ride, index: usize, part: u8, shown: bool, weights: &mut [f32]) {
    let Some(a) = ride.cine.acting.get(index).and_then(Option::as_ref) else {
        weights.fill(0.0);
        return;
    };
    let script = ride.cine.banks.get(&a.script).and_then(|d| afl::parse(d).ok());
    // Anim 5 (the rider's own bank) drives no cutscene part.
    let values = |p: &crate::nis::Play| match *p {
        crate::nis::Play::Ride(_) => None,
        crate::nis::Play::Clip { clip, time, .. } => {
            let bank = script.as_ref()?;
            bank.sample_part(clip, part, frame_at(bank, clip, time, true)?)
        }
    };
    let snap = |f: f32| if f < 0.03 { 0.0 } else if 0.97 <= f { 1.0 } else { f };
    let insts: Vec<(crate::nis::Play, f32)> = a.layer().map(|(w, p)| (p, w)).collect();
    let (mut sum, mut written) = (0.0f32, false);
    for (play, w) in insts {
        if w < 0.03 || !shown {
            continue;
        }
        let Some(v) = values(&play) else { continue };
        sum += w;
        let f = snap(w / sum);
        if f == 1.0 {
            for (k, x) in weights.iter_mut().enumerate() {
                *x = v.get(k).copied().unwrap_or(0.0);
            }
            written = true;
        } else if f != 0.0 {
            for (k, x) in weights.iter_mut().enumerate() {
                *x = (1.0 - f) * *x + f * v.get(k).copied().unwrap_or(0.0);
            }
        }
    }
    if !written {
        weights.fill(0.0);
    }
}

/// Moves each morphing part's vertices by its weights as the game draws
/// them (`gfx_draw_character` `0x37A150`, `mpf::morph_weights_drawn`: each
/// key's target after its chunk, pair 75 adding the offsets × the weight ×
/// 12800 ÷ 32768 to the positions before pair 115 skins them): the weights
/// an acting racer's clip gives ([`acting_morphs`]); the in-game hands'
/// (part 7) those the rider's own clips blend to ([`HandMorphs`], from
/// [`animate`]); a racer not acting at 0, the base shape.
pub fn morph_parts(ride: Option<Res<crate::ride::Ride>>, riders: Query<(Option<&crate::ride::RacerIndex>, Option<&HandMorphs>)>, mut parts: Query<(&RiderLevel, &Mesh3d, &mut Morphs)>, mut meshes: ResMut<Assets<Mesh>>) {
    for (level, mesh, mut m) in &mut parts {
        let m = &mut *m;
        let (index, hands) = riders.get(level.root).unwrap_or((None, None));
        match (hands.filter(|_| level.slot == HANDS_PART), ride.as_deref(), index, u8::try_from(level.slot)) {
            (Some(h), ..) => {
                for (k, w) in m.weights.iter_mut().enumerate() {
                    *w = h.0.get(k).copied().unwrap_or(0.0);
                }
            }
            (None, Some(ride), Some(index), Ok(part)) => {
                let a = ride.cine.acting.get(index.0).and_then(Option::as_ref);
                let shown = slot_shown(level.slot, a.is_some(), a.is_some_and(|a| a.pda), false);
                acting_morphs(ride, index.0, part, shown, &mut m.weights);
            }
            _ => m.weights.fill(0.0),
        }
        let drawn = mpf::morph_weights_drawn(&m.weights);
        if drawn == m.drawn {
            continue;
        }
        let mut positions = m.base.clone();
        for (key, &w) in m.keys.iter().zip(&drawn) {
            if w == 0.0 {
                continue;
            }
            for &(vertex, offset) in key {
                if let Some(p) = positions.get_mut(vertex as usize) {
                    let d = mpf::morph_offset_of(offset, w);
                    *p = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                }
            }
        }
        if let Some(mut mesh) = meshes.get_mut(&mesh.0) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        }
        m.drawn = drawn;
    }
}

/// The flap anims (`rider_cloth_flap`, `0x120378`): steps each layer at the
/// rate the speed sets, picks again every sixth tick from the wind in each
/// layer bone's frame (relative to its pose at setup; turned round with the
/// stance flag, as the game turns the controller's root), and poses the
/// accessories from the clips that drive their parts; with `body_only`
/// (`Rider+0xB1C`: the blend masked to parts 0 and 1, `anim_blend`) at
/// their rest instead, the layers stepping on.
#[allow(clippy::too_many_arguments)]
fn flap_step(bank: &afl::Bank, entity: Entity, rider: &Rider, f: &mut Flap, mirror: bool, dt: f32, body_only: bool, joints: &mut Query<&mut Transform>) {
    use ssx3_rider::anim::{FLAP_BLEND, FLAP_CLIPS, FLAP_EVERY, Inputs, average, flap_pick, flap_rate};
    let speed = f.wind.length();
    let rate = flap_rate(speed);
    f.wait -= dt;
    let pick = f.wait <= 0.0;
    if pick {
        f.wait = (f.wait + FLAP_EVERY).max(0.0);
    }
    let root = joints.get(entity).map_or(Quat::IDENTITY, |t| t.rotation);
    // Game space (Z up) to Bevy's (Y up); in a stall the wind blows down.
    let wind = f.wind + if f.stall { Vec3::Z * 1000.0 } else { Vec3::ZERO };
    let wind = Vec3::new(wind.x, wind.z, -wind.y);
    for (l, layer) in f.layers.iter_mut().enumerate() {
        layer.clips.step(bank, dt, rate, &Inputs::default());
        if !pick {
            continue;
        }
        let bone = rider.flap_bones[l].map_or(Quat::IDENTITY, |j| rider.model_rotation(j, joints));
        let frame = root * bone * rider.flap_rest[usize::from(mirror)][l].inverse();
        let mut w = frame.inverse() * wind;
        if mirror {
            w.x = -w.x;
            w.y = -w.y;
        }
        let k = flap_pick(speed, f.stall, w);
        if layer.pick != Some(k) {
            // The first pick on an empty layer plays at once.
            let blend = if layer.pick.is_some() { FLAP_BLEND } else { 0.0 };
            layer.clips.switch(Playing { clip: FLAP_CLIPS[l] + k, looping: true, ..Default::default() }, blend);
            layer.pick = Some(k);
        }
    }
    for a in &rider.accessories {
        if body_only {
            // No instance writes them: each bone's rest.
            for (&joint, b) in a.joints.iter().zip(&a.bones) {
                if let Ok(mut t) = joints.get_mut(joint) {
                    *t = local_bind(b);
                }
            }
            continue;
        }
        let sample = |clip: usize, time: f32| frame_at(bank, clip, time, true).and_then(|fr| bank.sample_part(clip, a.file_id, fr));
        // The layer whose clips drive this part, its clips averaged by weight.
        let Some(layer) = f.layers.iter().find(|layer| layer.pick.is_some() && sample(layer.clips.current.clip, 0.0).is_some()) else { continue };
        let locals = layer.clips.layer().filter(|(w, _)| *w > 0.0).filter_map(|(w, p)| Some((w, accessory_locals(a, &sample(p.clip, p.time)?, mirror))));
        let Some(locals) = average(locals, |a, b, k| {
            a.into_iter()
                .zip(b)
                .map(|((at, ar), (bt, br))| {
                    let t = match (at, bt) {
                        (Some(x), Some(y)) => Some(x.lerp(y, k)),
                        (x, y) => y.or(x),
                    };
                    let r = match (ar, br) {
                        (Some(x), Some(y)) => Some(x.lerp(y, k)),
                        (x, y) => y.or(x),
                    };
                    (t, r)
                })
                .collect()
        }) else {
            continue;
        };
        for (&joint, (tr, rot)) in a.joints.iter().zip(locals) {
            let Ok(mut t) = joints.get_mut(joint) else { continue };
            if let Some(tr) = tr {
                t.translation = tr;
            }
            if let Some(rot) = rot {
                t.rotation = rot;
            }
        }
    }
}

/// An accessory part's channel as local transforms, bone by bone: a
/// translation if the bone takes one (flag bit 0), then a rotation (bit 1).
/// Mirrored, each bone takes its partner's, as the skeleton does.
fn accessory_locals(a: &Accessory, values: &[f32], mirror: bool) -> Vec<(Option<Vec3>, Option<Quat>)> {
    let mut at = Vec::with_capacity(a.bones.len());
    let mut n = 0;
    for b in &a.bones {
        at.push(n);
        n += 3 * usize::from(b.flags & 1) + 3 * usize::from(b.flags >> 1 & 1);
    }
    (0..a.bones.len())
        .map(|k| {
            let m = if mirror { Some(Mirror::of(&a.bones[k])).filter(|m| m.partner < a.bones.len()).unwrap_or(Mirror::none(k)) } else { Mirror::none(k) };
            let b = &a.bones[m.partner];
            let i = at[m.partner];
            let (tr, i) = if b.flags & 1 != 0 { (values.get(i..i + 3).map(|v| Vec3::new(v[0], v[1], v[2]) * m.scale), i + 3) } else { (None, i) };
            let rot = if b.flags & 2 != 0 {
                values.get(i..i + 3).map(|v| {
                    let [x, y, z, w] = m.rotation(afl::quaternion([v[0], v[1], v[2]]));
                    Quat::from_xyzw(x, y, z, w)
                })
            } else {
                None
            };
            (tr, rot)
        })
        .collect()
}

/// Skeleton lines (parent to child, on top of everything) for every rider, from
/// the live joint transforms: the skeleton's, the accessories' hung off it,
/// and the board's (`board_rootg` to `board_childg`, from its [`BoardPose`]
/// in the model's space).
#[derive(Default, Reflect, bevy::gizmos::config::GizmoConfigGroup)]
pub struct SkeletonGizmos;

/// The skeletons shown while the Debug tab's Bones is on (`crate::ui::debug`:
/// B, `--bones`, `[debug] bones`), the trace view's too.
pub fn show_skeleton(settings: Res<crate::settings::Settings>, mut store: ResMut<bevy::gizmos::config::GizmoConfigStore>) {
    let on = settings.debug_view().bones;
    let (config, _) = store.config_mut::<SkeletonGizmos>();
    config.depth_bias = -1.0;
    config.line.width = 3.0;
    config.enabled = on;
}


pub fn draw_skeleton(riders: Query<(&Rider, &BoardPose, &GlobalTransform)>, parents: Query<&ChildOf>, globals: Query<&GlobalTransform>, mut gizmos: Gizmos<SkeletonGizmos>) {
    let red = Color::srgb(1.0, 0.2, 0.2);
    for (rider, board, model) in &riders {
        let joints: Vec<Entity> = rider.joints.iter().chain(rider.accessories.iter().flat_map(|a| &a.joints)).copied().collect();
        for &joint in &joints {
            let (Ok(parent), Ok(here)) = (parents.get(joint), globals.get(joint)) else { continue };
            if let (true, Ok(there)) = (joints.contains(&parent.parent()), globals.get(parent.parent())) {
                gizmos.line(there.translation(), here.translation(), red);
            }
        }
        gizmos.line(model.transform_point(board.root.0), model.transform_point(board.child_model().0), red);
    }
}

/// Meshes with their materials, ready to spawn as children.
pub type Pieces = Vec<(Handle<Mesh>, Handle<RiderMaterial>)>;

/// [`Pieces`] each with its level of detail.
pub type LeveledPieces = Vec<(Handle<Mesh>, Handle<RiderMaterial>, u8)>;

/// The materials a rider's model or board is drawn with, which take its
/// light set each frame (`crate::render::rider_light`).
#[derive(Component)]
pub struct RiderMaterials(pub Vec<Handle<RiderMaterial>>);

/// A rider's board parts' models (`rider_attach_models` on the worn board
/// items' files: the bindings, `board_BindingsA`…`P`, and the deck,
/// `board_BoardFlexA`…`P`), as [`Outfit::pick`] picks them.
fn board_models(char_dir: &Path, look: &Outfit) -> Result<Vec<mpf::Model>, String> {
    Ok(board_levels(char_dir, look)?.into_iter().filter(|(level, _)| *level == 0).map(|(_, m)| m).collect())
}

/// [`board_models`] at each level of detail: the highest (0) as picked, the
/// middle and lowest (`…_M`, `…_L`) the worn items name in the same file, a
/// file with none of its own at a level keeping its highest there (as the
/// body's parts, [`fixed_parts`]).
fn board_levels(char_dir: &Path, look: &Outfit) -> Result<Vec<(u8, mpf::Model)>, String> {
    let mut out = Vec::new();
    for file in &look.board {
        let path = part_path(char_dir, file).ok_or(format!("{file} not on disc"))?;
        let bytes = ssx3_formats::data::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let models = mpf::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let names: Vec<&[String; 4]> = look.slots.iter().filter(|(f, _)| f == file).map(|(_, n)| n).collect();
        let at = |level: usize| names.iter().find_map(|n| models.iter().find(|m| !n[level].is_empty() && m.name == n[level])).cloned();
        let (middle, low) = (at(1), at(2));
        let Some(high) = look.pick(models) else { continue };
        out.push((1, middle.unwrap_or_else(|| high.clone())));
        out.push((2, low.unwrap_or_else(|| high.clone())));
        out.push((0, high));
    }
    out.sort_by_key(|(level, _)| *level);
    Ok(out)
}

/// A board's mesh at a level of detail, drawn at its rider's
/// (`crate::render::in_view`): the board is a part of the game's model, which
/// `rider_draw` draws at one level.
#[derive(Component, Clone, Copy)]
pub struct BoardLevel(pub u8);

/// A rider's board: the worn board items' deck and bindings (a new
/// career's `board_BoardFlexA` and `board_BindingsA`; the skateboard's,
/// the surfboard's… as the outfit's board item brings them on through its
/// links), drawn unskinned in the board's own space (cm, Z up, the deck
/// along X), each material with its slot's image ([`TextureFiles::slot`]:
/// the board graphic, `{rider}_bord_…`, holds `bord`).
pub fn board(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<RiderMaterial>,
    images: &mut Assets<Image>,
    extracted: &Path,
    rider: &str,
    worn: Option<&[i16]>,
) -> Result<Pieces, String> {
    Ok(board_leveled(meshes, materials, images, extracted, rider, worn)?.into_iter().filter(|(_, _, level)| *level == 0).map(|(m, mat, _)| (m, mat)).collect())
}

/// [`board`] at every level of detail, each piece with its level.
pub fn board_leveled(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<RiderMaterial>,
    images: &mut Assets<Image>,
    extracted: &Path,
    rider: &str,
    worn: Option<&[i16]>,
) -> Result<LeveledPieces, String> {
    let char_dir = extracted.join("DATA/CHAR");
    // Opaque: the board graphic's alpha (0–99 of 255, mean 13 on Zoe's) isn't
    // transparency; with `board_enviro.ssh` beside it, probably a reflection mask.
    // The outfit's board graphic (`worn`'s, or a new career's).
    let (look, _) = outfit(&char_dir, rider, worn, false)?;
    let textures = TextureFiles::load(&look.textures);
    let mut slots: std::collections::HashMap<String, Handle<RiderMaterial>> = Default::default();
    let mut out = Vec::new();
    // `smooth-riders` with its `boards` option: the highest level's meshes
    // refined together (`crate::mods::smooth_riders`).
    let smooth = crate::mods::smooth_riders::current().filter(|s| s.boards);
    for (level, model) in board_levels(&char_dir, &look)? {
        let fine = smooth.filter(|_| level == 0).map(|s| {
            let tris: Vec<_> = model.meshes.iter().map(|m| ssx3_mods::smooth_riders::Tris { positions: m.positions.clone(), normals: m.normals.clone(), uvs: m.uvs.clone(), indices: m.indices.clone(), ..Default::default() }).collect();
            ssx3_mods::smooth_riders::smooth(&tris, &s)
        });
        for (k, m) in model.meshes.iter().enumerate() {
            let slot = model.materials.get(m.material).cloned().unwrap_or_default();
            let material = slots
                .entry(slot.clone())
                .or_insert_with(|| {
                    let texture = textures.upload(&slot, images);
                    materials.add(RiderMaterial::new(texture, &slot).lit(&crate::render::rider_light::neutral()))
                })
                .clone();
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
            if let Some(t) = fine.as_ref().and_then(|f| f.get(k)) {
                mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, t.positions.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, t.normals.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, t.uvs.clone());
                mesh.insert_indices(Indices::U32(t.indices.clone()));
            } else {
                mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
                mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs.clone());
                mesh.insert_indices(Indices::U32(m.indices.clone()));
            }
            out.push((meshes.add(mesh), material, level));
        }
    }
    Ok(out)
}

/// A part at its highest level of detail (with its shadow meshes) and its
/// middle and lowest.
type Leveled = (mpf::Model, [Option<mpf::Model>; 2]);

/// The drawn parts (`look.parts`, each its picked model carrying its shadow
/// meshes) with their blend lists fixed up as `model_finish` fixes them
/// (`ssx3_formats::rider::blend`): the model's slots, every worn item's
/// four levels (the cutscene parts and the board's among them), sorted by
/// their ids, each level's lists merged through the history and matched in
/// the palette. A part the port loads in place of a cutscene part (the
/// in-game head and hands, [`outfit`]) is a slot of its own at its id, its
/// first model alone (its shadow meshes as [`Outfit::pick`] gives them,
/// unmerged). Each with its middle and lowest levels of detail (`…_M`,
/// `…_L`, fixed up alike; none for a substitute), which `rider_draw` draws
/// by the rider's level ([`RiderLevel`]).
fn fixed_parts(files: &std::collections::HashMap<String, PathBuf>, look: &Outfit) -> Result<Vec<Leveled>, String> {
    use ssx3_formats::rider::blend;
    let mut cache: std::collections::HashMap<&str, Vec<mpf::Model>> = Default::default();
    for name in look.slots.iter().map(|(f, _)| f).chain(&look.parts) {
        let Some(path) = files.get(name) else { continue };
        if cache.contains_key(name.as_str()) {
            continue;
        }
        let bytes = ssx3_formats::data::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        cache.insert(name, mpf::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let named = |models: &[mpf::Model], n: &str| models.iter().find(|m| !n.is_empty() && m.name == n).cloned();
    // (part file, a substitute's) and the slot.
    let mut slots: Vec<(String, bool, blend::Slot)> = Vec::new();
    // `model_attach_lod` (`0x30D5E0`): a model goes to the slot of its file
    // id, made by the first attached (its bone count `+0x44` the first's
    // `+0x4A`; the items' levels go H, M, L, shadow); a later item's model
    // of that id takes its level's place in the slot.
    let mut add = |file: &str, substitute: bool, levels: [Option<mpf::Model>; 4]| {
        let Some(first) = levels.iter().flatten().next() else { return };
        let (id, bones) = (first.file_id, first.bones.len());
        if let Some((_, _, slot)) = slots.iter_mut().find(|(_, _, s)| s.id == id) {
            for (have, new) in slot.levels.iter_mut().zip(levels) {
                if new.is_some() {
                    *have = new;
                }
            }
            return;
        }
        slots.push((file.to_string(), substitute, blend::Slot { id, bones, levels }));
    };
    for (file, names) in &look.slots {
        if let Some(models) = cache.get(file.as_str()) {
            add(file, false, names.clone().map(|n| named(models, &n)));
        }
    }
    for part in &look.parts {
        if look.slots.iter().any(|(f, _)| f == part) {
            continue;
        }
        if let Some(first) = cache.get(part.as_str()).and_then(|m| m.first()) {
            let mut first = first.clone();
            first.shadow.clear();
            add(part, true, [Some(first), None, None, None]);
        }
    }
    // `model_finish`'s `qsort` by `0x30D8B8` (the first id less the second):
    // slots of one id in its order, not the items'.
    ssx3_formats::qsort::qsort(&mut slots, &|(_, _, a): &(String, bool, blend::Slot), (_, _, b): &(String, bool, blend::Slot)| a.id.cmp(&b.id));
    let mut fix: Vec<blend::Slot> = slots.iter_mut().map(|(_, _, s)| blend::Slot { id: s.id, bones: s.bones, levels: std::mem::take(&mut s.levels) }).collect();
    blend::fixup(&mut fix, &mut blend::History::default());
    let mut out = Vec::new();
    for part in &look.parts {
        let Some(k) = slots.iter().position(|(f, _, _)| f == part) else { continue };
        let (_, substitute, _) = slots[k];
        let [high, middle, low, shadow] = &fix[k].levels;
        let Some(mut model) = high.clone() else {
            out.extend(cache.get(part.as_str()).cloned().and_then(|m| look.pick(m)).map(|m| (m, [None, None])));
            continue;
        };
        model.shadow = if substitute {
            cache.get(part.as_str()).cloned().and_then(|m| look.pick(m)).map(|m| m.shadow).unwrap_or_default()
        } else {
            shadow.as_ref().map(|s| s.shadow.clone()).unwrap_or_default()
        };
        out.push((model, [middle.clone(), low.clone()]));
    }
    Ok(out)
}

/// A part file's highest level of detail (its first), carrying the part's
/// shadow meshes (its `_Shdw` level's).
fn highest_with_shadow(models: Vec<mpf::Model>) -> Option<mpf::Model> {
    let shadow: Vec<mpf::Mesh> = models.iter().flat_map(|m| m.shadow.iter().cloned()).collect();
    let mut first = models.into_iter().next()?;
    first.shadow = shadow;
    Some(first)
}

/// The board's shadow meshes (the worn deck's and bindings' `_Shdw`
/// levels, [`board_models`]), unskinned in the board's own space as
/// [`board`]'s meshes are.
pub fn board_shadow(extracted: &Path, rider: &str, worn: Option<&[i16]>) -> Vec<crate::render::shadow::ShadowPart> {
    let char_dir = extracted.join("DATA/CHAR");
    let Ok((look, _)) = outfit(&char_dir, rider, worn, false) else { return Vec::new() };
    let mut out = Vec::new();
    for model in board_models(&char_dir, &look).unwrap_or_default() {
        for m in &model.shadow {
            let n = m.positions.len();
            out.push(crate::render::shadow::ShadowPart { part_id: model.file_id, positions: m.positions.iter().map(|&p| Vec3::from(p)).collect(), joints: vec![[0; 4]; n], weights: vec![[1.0, 0.0, 0.0, 0.0]; n], indices: m.indices.clone() });
        }
    }
    out
}

/// The extra characters 10–29 a rider can draw (an AI seat's 10–16 from
/// `gmhandler_seat_shuffle`, the player's cheat character any of them), by
/// their part files' prefix in the outfit data.
pub const EXTRA_RIDERS: [&str; 20] = [
    "brodi", "eddie", "jp", "luther", "marisol", "marty", "seeiah", "hiro", "jurgen", "luthern", "stretch", "bessy", "bunny", "churchill", "skel", "snowman", "yeti", "unknown", "beaver", "abom",
];

/// A rider's name as the port passes it around: a character's file prefix
/// (`mac`), or an override character's worn over a base character's,
/// `brodi@zoe` (`gmhandler_seat_heat`: a seat of 10–16 is the player's
/// character with that override). An override without a base rides as Zoe,
/// the port's default character.
pub fn dressed(over: &str, base: &str) -> String {
    format!("{over}@{base}")
}

/// The base character's prefix of a rider's name: what it rides as (its
/// character's stance, stats and anims).
pub fn base_of(name: &str) -> &str {
    match name.split_once('@') {
        Some((_, base)) => base,
        None if EXTRA_RIDERS.contains(&name) => "zoe",
        None => name,
    }
}

/// The override character of a rider's name (10–16 for [`EXTRA_RIDERS`]),
/// 0 for none.
pub fn override_of(name: &str) -> i32 {
    let drawn = name.split_once('@').map_or(name, |(o, _)| o);
    EXTRA_RIDERS.iter().position(|&r| r == drawn).map_or(0, |k| k as i32 + 10)
}

/// What a rider loads (`rider_setup`'s state 1): the part files and the
/// texture files of its outfit, and the models its items name.
struct Outfit {
    /// Part files, lower case: the body's (the board's apart, [`Self::board`]).
    parts: Vec<String>,
    /// The board's part files (`board_bindings…`, `board_boardflex…`), the
    /// bindings first: the worn board items'.
    board: Vec<String>,
    /// Every worn item's model names at the highest level of detail (its
    /// `+0x18`, `…_H`) and at its shadow level (`+0x24`, `…_Shdw`).
    high: Vec<String>,
    shadow: Vec<String>,
    /// Texture files: the archive's directory and the file, sorted by name
    /// as the load list is (`qsort` with `0x11B678`).
    textures: Vec<PathBuf>,
    /// Every worn item's part file (lower case, as written: the cutscene
    /// parts and the board's too) and its four model names, H, M, L and
    /// the shadow's (`+0x18`…`+0x24`): the model's slots as the game loads
    /// them, for the blend lists' fix-up ([`fixed_parts`]).
    slots: Vec<(String, [String; 4])>,
    /// The worn items' slots a cinematic's actor may hide ([`Rider::nis_hide`]).
    nis_hide: Vec<i16>,
    /// The worn items' emitters ([`WornEmitters`]).
    emitters: Vec<(i8, [i8; 2])>,
}

/// A rider's worn items' emitters, in the character's item order (bytes
/// 0x11–0x13, `BOLTPS2.DAT`): what `fx_outfit_emitters_sync` (`0x2EC9E0`)
/// walks, the items `0x14D998` gives (for characters 0–9 those the
/// rider's record wears, flag 0x10; for 10 and on all).
#[derive(Component, Clone, Default)]
pub struct WornEmitters(pub Vec<(i8, [i8; 2])>);

impl Outfit {
    /// A part file's models as `rider_attach_models` (`0x11C138`) attaches
    /// them: every worn item's model names looked up in the file (by name,
    /// `0x314928`), the highest level's and the shadow's. A cutscene part
    /// the port swaps for its in-game file (below) names none of them, and
    /// takes the file's first model and its shadows.
    fn pick(&self, models: Vec<mpf::Model>) -> Option<mpf::Model> {
        let shadow: Vec<mpf::Mesh> = models.iter().filter(|m| self.shadow.contains(&m.name)).flat_map(|m| m.shadow.iter().cloned()).collect();
        match models.iter().position(|m| self.high.contains(&m.name)) {
            Some(k) => {
                let mut first = models.into_iter().nth(k)?;
                first.shadow = shadow;
                Some(first)
            }
            None => highest_with_shadow(models),
        }
    }
}

/// A rider's outfit (`rider_outfit_items` `0x11BBE8`, `rider_outfit_textures`
/// `0x11BD60`, `rider_outfit_files` `0x11BE88`). With an override (`rider`
/// `brodi@zoe`, the slot's `0x14A0B0`) every item of the override
/// character, each item's part file and its texture name as written (the
/// override's items list the textures, `othertxp.big|brodi_Body_A01.ssh`);
/// without, the items of its own character worn (`worn`, the profile's as
/// a race wears them, `ssx3_save::race_worn`; or a new career's,
/// `ssx3_save::new_career_outfit`, which is what the AI's bank, 2, holds
/// from boot, worn the same way), each item's part file and its texture
/// named by `bolt_texture_name` (`0x14B988`), the `$$$` filled from the
/// other worn items of its kind. Head and hands come as cutscene parts
/// (`…_nis`); the game loads them with the eyes and the right hand's dummy
/// and hides their slots ([`slot_shown`]) but in a cinematic. The in-game
/// head and hands are the items the hand matches wear in a race
/// (`bolt_game_setup`: Head 86 for the cutscene head 84, the hands 126 or
/// 130 for 124); a race's model dressed without them (an override's) takes
/// the in-game file beside each cutscene part. The front end's views
/// (`front_end`) wear the record's items alone, the cutscene head and hands
/// shown (`rider_view_dress_slots` `0x19F7B8`). The PDA
/// (item 4, `board_PDA_NIS`, slot 11) is worn by every base character in a
/// race (`bolt_game_setup`, [`PDA_ITEM`]) and shown as a cinematic's clips
/// say ([`slot_shown`]). The board's parts
/// are the worn board items' (spawned on their own, [`board`]).
/// The PDA's outfit item (id 4 of every character, `board_PDA_NIS.mpf`),
/// which `bolt_game_setup` (`0x14D068`) puts on in every record.
const PDA_ITEM: i16 = 4;

/// What `drawn` wears (`rider_outfit_items` `0x11BBE8`) and its items'
/// texture names (`bolt_texture_name`, or an override's as written).
fn worn_items<'a>(b: &'a bolt::Bolt, drawn: &str, worn: Option<&[i16]>, front_end: bool) -> Result<(Vec<&'a bolt::Item>, Vec<String>), String> {
    let character = b.character(drawn).ok_or(format!("unknown rider {drawn}"))?;
    Ok(if character >= 10 {
        let items: Vec<&bolt::Item> = b.items_of(character).collect();
        let textures = items.iter().filter(|i| !i.texture_path.is_empty()).map(|i| i.texture_path.clone()).collect();
        (items, textures)
    } else {
        let mut worn: Vec<i16> = match worn {
            Some(w) => w.to_vec(),
            None => ssx3_save::race_worn(&b.hands, character, &ssx3_save::new_career_outfit(b, character)),
        };
        // `bolt_game_setup` (`0x14D068`, as the race's module loads): the
        // item with id 4, the PDA, worn by every character of the three
        // banks. Not the front end's views, which dress the save's record
        // (`rider_view_dress_slots` `0x19F7B8`).
        if !front_end && !worn.contains(&PDA_ITEM) {
            worn.push(PDA_ITEM);
        }
        let items: Vec<&bolt::Item> = b.items_of(character).filter(|i| worn.contains(&i.id)).collect();
        let textures = items.iter().filter_map(|i| b.texture_name(i, |id| worn.contains(&id))).collect();
        (items, textures)
    })
}

/// The ticks `rider_setup` (`0x11C298`) takes for a computer rider
/// (`riders_setup_step` `0x1296F8` steps it once a tick): state 0–2 in the
/// first, which starts the first ten of its load list's reads (the worn
/// items' part files, then their texture files, each once:
/// `rider_outfit_textures`, `rider_outfit_files`), one more for each
/// further ten (a tick's poll finds the last batch in and starts the next:
/// the console's reads done by the next tick, as the port's are), one that
/// finds the last in (state 3), one for states 3, 5 and 4, one for state 6
/// and `rider_restart`. A computer rider wears a new career's outfit
/// (`worn` none).
pub fn setup_ticks(extracted: &Path, rider: &str) -> u32 {
    let char_dir = extracted.join("DATA/CHAR");
    let Ok(data) = ssx3_formats::data::read(char_dir.join("BOLTPS2.DAT")) else { return 4 };
    let Ok(b) = bolt::parse(&data) else { return 4 };
    let drawn = rider.split_once('@').map_or(rider, |(o, _)| o);
    let Ok((items, textures)) = worn_items(&b, drawn, None, false) else { return 4 };
    let mut files: Vec<String> = Vec::new();
    for f in items.iter().filter_map(|i| i.part_file()).chain(textures.iter().map(String::as_str)) {
        let f = f.to_ascii_lowercase();
        if !files.contains(&f) {
            files.push(f);
        }
    }
    3 + (files.len() as u32).div_ceil(10).max(1)
}

fn outfit(char_dir: &Path, rider: &str, worn: Option<&[i16]>, front_end: bool) -> Result<(Outfit, String), String> {
    let data = ssx3_formats::data::read(char_dir.join("BOLTPS2.DAT")).map_err(|e| format!("BOLTPS2.DAT: {e}"))?;
    let b = bolt::parse(&data).map_err(|e| e.to_string())?;
    let drawn = rider.split_once('@').map_or(rider, |(o, _)| o);
    let (items, textures) = worn_items(&b, drawn, worn, front_end)?;
    let mut parts: Vec<String> = Vec::new();
    let mut board: Vec<String> = Vec::new();
    for item in &items {
        let Some(file) = item.part_file().map(str::to_ascii_lowercase) else { continue };
        // The PDA (`board_PDA_NIS.mpf`, file 11) is a part of the
        // rider's model, held in the right hand.
        if file.starts_with("board_") && !file.contains("_nis") {
            if !board.contains(&file) {
                board.push(file);
            }
            continue;
        }
        // A cutscene head or hands (slot 5 or 8) without its in-game
        // item worn (slot 4 or 7; a race's are, by the hand matches,
        // `ssx3_save::race_worn`): the in-game file beside it first.
        let in_game = file.replace("_nis.mpf", ".mpf");
        let in_game_worn = items.iter().any(|i| i.slot == item.slot - 1 && i.part_file().is_some_and(|f| !f.to_ascii_lowercase().contains("_nis")));
        if !front_end && in_game != file && !in_game_worn && !file.starts_with("board_") && !file.contains("_eyes") && !file.contains("_dummy") && !parts.contains(&in_game) {
            parts.push(in_game);
        }
        if !parts.contains(&file) {
            parts.push(file);
        }
    }
    // The bindings first: they carry the board's bones.
    board.sort_by_key(|f| !f.contains("bindings"));
    let high = items.iter().map(|i| i.models[0].clone()).filter(|n| !n.is_empty()).collect();
    let shadow = items.iter().map(|i| i.models[3].clone()).filter(|n| !n.is_empty()).collect();
    let slots = items.iter().filter_map(|i| Some((i.part_file()?.to_ascii_lowercase(), i.models.clone()))).collect();
    // `rider_reset_for_run`'s walk of the character's items (`0x123640`):
    // a slot (byte 0x10) of a worn one (its record's flag 0x10) with bit
    // 0x40.
    let nis_hide = items.iter().filter(|i| i.slot >= 0 && i.flags & 0x40 != 0).map(|i| i16::from(i.slot)).collect();
    // `data/char/mactxp.big|mac_Suit_A01_A02.ssh`: the extracted archive's
    // directory and the file, by name whatever its case.
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for t in textures {
        let Some((archive, file)) = t.rsplit_once('|') else { continue };
        let dir = char_dir.join(archive.rsplit('/').next().unwrap_or(archive).to_ascii_uppercase());
        let Ok(entries) = ssx3_formats::data::read_dir(&dir) else { continue };
        match entries.filter_map(|e| e.ok().map(|e| e.path())).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(file))) {
            Some(path) if !files.iter().any(|(_, p)| *p == path) => files.push((t.clone(), path)),
            Some(_) => {}
            None => debug!("{rider}: texture {t} not on disc"),
        }
    }
    // The load list's order: its names compared without case (`0x11B678`,
    // `stricmp` `0x41A678`, which lowers both), `archive|file` as written.
    files.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    let textures = files.into_iter().map(|(_, p)| p).collect();
    let emitters = items.iter().map(|i| (i.emitter, i.emitter_bones)).collect();
    Ok((Outfit { parts, board, high, shadow, textures, slots, nis_hide, emitters }, drawn.to_string()))
}

/// A part file in `MDLPS2.BIG` by its lower-case name, whatever its case on disc.
fn part_path(char_dir: &Path, name: &str) -> Option<PathBuf> {
    ssx3_formats::data::read_dir(char_dir.join("MDLPS2.BIG")).ok()?.filter_map(|e| e.ok().map(|e| e.path())).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)))
}

/// The texture files' images, decoded once each (`ssh::decode_raw`), with
/// their files.
struct TextureFiles(Vec<(PathBuf, Vec<ssh::Image>)>);

impl TextureFiles {
    fn load(files: &[PathBuf]) -> Self {
        Self(files.iter().map(|p| (p.clone(), ssx3_formats::data::read(p).ok().and_then(|d| ssh::decode_raw(&d).ok()).unwrap_or_default())).collect())
    }

    /// [`TextureFiles::slot`]'s image uploaded (the hd-textures mod's seam,
    /// `crate::mods::hd`: the image's file and its index there are its key).
    fn upload(&self, slot: &str, images: &mut Assets<Image>) -> Option<Handle<Image>> {
        let (path, k, image) = self.find(slot)?;
        Some(crate::mods::hd::add(images, image, || crate::mods::hd::key(path, k), crate::mods::hd::Use::Raw { gs_lod: false }))
    }

    /// The image a material slot (`suit`, `head`, …) draws with, as the
    /// model's texture manager binds it (`charmodel_fixup` `0x386240` →
    /// `0x369190`): the material's name cut to four characters, then the
    /// first of the model's texture files, in the load list's order (state
    /// 3 hands them to the model, `0x30D898`, and `0x30D8F8` to the manager,
    /// `0x369358`), holding an image of that name (`0x3B3450`: the image's
    /// long name, its `0x70` block, when it has one, else its four-character
    /// name; `strcmp`, so case counts). Brodi's `brodi_body_a01.ssh` holds
    /// `suit`. Decoded with the GS's values (alpha 0x80 for 1.0;
    /// [`ssh::decode_raw`]).
    #[cfg(test)]
    fn slot(&self, slot: &str) -> Option<Image> {
        self.find(slot).map(|(_, _, image)| image)
    }

    /// [`TextureFiles::slot`]'s image, its file and its index there.
    fn find(&self, slot: &str) -> Option<(&Path, usize, Image)> {
        let key: String = slot.chars().take(4).collect();
        let (path, k, img) = self.0.iter().find_map(|(path, images)| images.iter().position(|i| i.name() == key).map(|k| (path, k, &images[k])))?;
        Some((path, k, Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba.clone(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `extracted/DATA/CHAR` of the checkout (`SSX3_ROOT` for a worktree).
    fn char_dir() -> Option<PathBuf> {
        let root = std::env::var_os("SSX3_ROOT").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), PathBuf::from);
        Some(root.join("extracted/DATA/CHAR")).filter(|d| d.join("BOLTPS2.DAT").is_file())
    }

    /// The board is the worn board items': a new career's deck and bindings
    /// A; Mac's "Skateboard Deck" graphic (219) equipped (`0x14AFB0`)
    /// brings the skateboard (192, its link) and its deck (193), which take
    /// the snow board's place (flag bit 0 on 192: its siblings come off),
    /// and stays on.
    #[test]
    fn the_board_follows_the_worn_board_items() {
        let Some(dir) = char_dir() else { return };
        let (look, _) = outfit(&dir, "mac", None, false).unwrap();
        assert_eq!(look.board, ["board_bindingsa.mpf", "board_boardflexa.mpf"]);
        let b = bolt::parse(&ssx3_formats::data::read(dir.join("BOLTPS2.DAT")).unwrap()).unwrap();
        let mut worn: Vec<i16> = ssx3_save::new_career_outfit(&b, 3).iter().filter(|i| i.worn()).map(|i| i.id as i16).collect();
        b.equip(3, 219, true, &mut worn);
        let (look, _) = outfit(&dir, "mac", Some(&worn), false).unwrap();
        assert_eq!(look.board, ["board_bindingsc.mpf", "board_boardflexc.mpf"]);
        // Its graphic, `mac_bord_C01.ssh`, holds the deck's `bord`.
        assert!(look.textures.iter().any(|p| p.to_string_lossy().to_ascii_lowercase().ends_with("mac_bord_c01.ssh")), "{:?}", look.textures);
        assert!(TextureFiles::load(&look.textures).slot("bord").is_some());
    }

    /// A computer rider's set-up takes its ticks: four and one more for each
    /// ten files of its load list past the first ten.
    #[test]
    fn a_computer_riders_set_up_takes_its_ticks() {
        let Some(dir) = char_dir() else { return };
        let extracted = dir.parent().and_then(Path::parent).unwrap();
        for (rider, ticks) in [("mac", 6), ("zoe", 5), ("psymon", 5), ("brodi@zoe", 5)] {
            assert_eq!(setup_ticks(extracted, rider), ticks, "{rider}");
        }
    }

    /// A race's outfit wears the hand matches' in-game head and hands
    /// (`bolt_game_setup`): Zoe's cutscene hands (124) bring her hands B
    /// (130), so the in-game file beside the cutscene part (hands A) isn't
    /// loaded; every character's head (86).
    #[test]
    fn a_race_wears_the_hand_matches() {
        let Some(dir) = char_dir() else { return };
        let (look, _) = outfit(&dir, "zoe", None, false).unwrap();
        assert!(look.parts.iter().any(|p| p == "zoe_handsb.mpf"), "{:?}", look.parts);
        assert!(!look.parts.iter().any(|p| p == "zoe_handsa.mpf"), "{:?}", look.parts);
        assert!(look.high.iter().any(|n| n == "HeadA_H") && look.high.iter().any(|n| n == "HandsB_H"), "{:?}", look.high);
    }

    /// A front-end view wears the record's items alone
    /// (`rider_view_dress_slots`): the cutscene head and hands, no in-game
    /// ones beside them and no PDA.
    #[test]
    fn the_front_end_wears_the_record_alone() {
        let Some(dir) = char_dir() else { return };
        let b = bolt::parse(&ssx3_formats::data::read(dir.join("BOLTPS2.DAT")).unwrap()).unwrap();
        let worn: Vec<i16> = ssx3_save::new_career_outfit(&b, 3).iter().filter(|i| i.worn()).map(|i| i.id as i16).collect();
        let (look, _) = outfit(&dir, "mac", Some(&worn), true).unwrap();
        assert!(look.parts.iter().any(|p| p.contains("_nis")), "{:?}", look.parts);
        assert!(!look.parts.iter().any(|p| p == "mac_heada.mpf" || p == "board_pda_nis.mpf"), "{:?}", look.parts);
    }

    /// The emitters come from the items the rider wears: a new career's
    /// carry none; the Flaming Head (233, type 1 on the head) put on carries
    /// its own (`fx_outfit_emitters_sync`).
    #[test]
    fn the_emitters_follow_the_worn_items() {
        let Some(dir) = char_dir() else { return };
        let (look, _) = outfit(&dir, "mac", None, false).unwrap();
        assert!(look.emitters.iter().all(|&(t, _)| t == -1), "{:?}", look.emitters);
        let b = bolt::parse(&ssx3_formats::data::read(dir.join("BOLTPS2.DAT")).unwrap()).unwrap();
        let mut worn: Vec<i16> = ssx3_save::new_career_outfit(&b, 3).iter().filter(|i| i.worn()).map(|i| i.id as i16).collect();
        b.equip(3, 233, true, &mut worn);
        let (look, _) = outfit(&dir, "mac", Some(&worn), false).unwrap();
        let kinds: Vec<i8> = look.emitters.iter().map(|&(t, _)| t).filter(|&t| t != -1).collect();
        assert_eq!(kinds, [1]);
    }

    /// A material takes the first texture file (in the load list's order)
    /// holding an image of its name cut to four characters: Brodi's `suit`
    /// is in `brodi_Body_A01.ssh`.
    #[test]
    fn a_material_binds_by_its_four_character_name() {
        let Some(dir) = char_dir() else { return };
        let (look, _) = outfit(&dir, "brodi@zoe", None, false).unwrap();
        let t = TextureFiles::load(&look.textures);
        assert!(t.slot("suit").is_some() && t.slot("suitcase").is_some() && t.slot("head").is_some());
        assert!(t.slot("SUIT").is_none());
    }

    /// The blend lists' fix-up (`model_finish`): every list keeps its bones,
    /// and the weights the merge copies differ from the file's by at most
    /// the history's tolerances (0.10, 0.20, 0.20); some do change.
    /// Each part's lower levels of detail (`…_M`, `…_L`) as fixed up: as
    /// many skinned parts as the highest, their meshes over the same
    /// height (within the highest grown by 15 cm) with weights on the same bones' files.
    #[test]
    fn the_lower_levels_cover_the_highest() {
        let Some(dir) = char_dir() else { return };
        let files: std::collections::HashMap<String, PathBuf> =
            std::fs::read_dir(dir.join("MDLPS2.BIG")).unwrap().filter_map(|e| e.ok().map(|e| e.path())).map(|p| (p.file_name().unwrap().to_string_lossy().to_ascii_lowercase(), p)).collect();
        let span = |m: &mpf::Model| {
            let z = m.meshes.iter().flat_map(|m| &m.positions).map(|p| p[2]);
            (z.clone().fold(f32::MAX, f32::min), z.fold(f32::MIN, f32::max))
        };
        let mut levels = 0;
        for rider in ["mac", "zoe", "kaori", "psymon", "moby", "elise"] {
            let (look, _) = outfit(&dir, rider, None, false).unwrap();
            for (high, lower) in fixed_parts(&files, &look).unwrap() {
                for m in lower.iter().flatten() {
                    levels += 1;
                    assert!(!m.meshes.is_empty(), "{rider} {}: no meshes", m.name);
                    let (a, b) = (span(&high), span(m));
                    assert!(b.0 > a.0 - 15.0 && b.1 < a.1 + 15.0 && b.0 < b.1, "{rider} {} {:?} against {} {:?}", m.name, b, high.name, a);
                    for inf in m.meshes.iter().flat_map(|m| &m.influences).flatten() {
                        assert!(inf.file_id == 0 || i16::from(inf.file_id) == high.file_id, "{rider} {}: bone of file {}", m.name, inf.file_id);
                    }
                }
            }
        }
        assert!(levels > 0);
        eprintln!("{levels} lower levels");
    }

    #[test]
    fn the_fixup_merges_near_lists() {
        let Some(dir) = char_dir() else { return };
        let files: std::collections::HashMap<String, PathBuf> =
            std::fs::read_dir(dir.join("MDLPS2.BIG")).unwrap().filter_map(|e| e.ok().map(|e| e.path())).map(|p| (p.file_name().unwrap().to_string_lossy().to_ascii_lowercase(), p)).collect();
        let (mut lists, mut changed) = (0, 0);
        for rider in ["mac", "zoe", "kaori", "psymon"] {
            let (look, _) = outfit(&dir, rider, None, false).unwrap();
            let fixed = fixed_parts(&files, &look).unwrap();
            assert_eq!(fixed.len(), look.parts.iter().filter(|p| files.contains_key(*p)).count());
            for (name, (model, _)) in look.parts.iter().filter(|p| files.contains_key(*p)).zip(&fixed) {
                let raw = look.pick(mpf::parse(&ssx3_formats::data::read(&files[name]).unwrap()).unwrap()).unwrap();
                for (a, b) in model.meshes.iter().flat_map(|m| &m.influences).zip(raw.meshes.iter().flat_map(|m| &m.influences)) {
                    lists += 1;
                    assert_eq!(a.iter().map(|i| (i.file_id, i.bone)).collect::<Vec<_>>(), b.iter().map(|i| (i.file_id, i.bone)).collect::<Vec<_>>());
                    let most = a.iter().zip(b).map(|(x, y)| (x.weight - y.weight).abs()).fold(0.0, f32::max);
                    assert!(most <= 0.2 + 1e-6, "{rider} {name}: {a:?} from {b:?}");
                    changed += usize::from(most > 0.0);
                }
            }
        }
        assert!(changed > 0 && changed * 5 < lists, "{changed} of {lists} vertices");
        eprintln!("{changed} of {lists} vertices take merged weights");
    }
}
