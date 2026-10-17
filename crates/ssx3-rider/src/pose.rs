//! The game's pose of a rider (`rider_pose`, `0x11EB98`; `docs/code/rider.md`)
//! and the body's collision spheres on it (`RiderSphereTree`): the skeleton
//! every rider shares, the clips' body and board channels as the blender
//! plays them (`anim_blend`), the lean's tilt, the board's ground alignment
//! and the leg IK. The physics poses what the spheres need; the viewer poses
//! the whole model the same way.

use glam::{Mat3, Mat4, Quat, Vec3};
use ssx3_formats::rider::{afl, mpf};

use crate::anim::{Clips, Inputs, Instance, Playing, Slots, blend, clip_length, frame_at, snap};

/// The clip whose first frame the game poses at setup to record where the
/// feet sit on the board: anim 5, riding.
pub const SETUP_CLIP: usize = 35;

/// The bones a layer-1 anim covers: every one, or a mask `rider_setup`
/// builds from a list of names (`0x310A10`; with part 7's `morph` bones,
/// which riding never drives) and the anim's start hands the controller
/// (`+0x20`) for that one anim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BoneMask {
    All,
    /// `Rider+0x8C0` (`0x457690`): lowerspine and up, both arms. The
    /// taunts (`rider_glances`).
    Spine,
    /// `Rider+0x8C8` (`0x457738`): upperspine and up, both arms. The
    /// reactions 0x13A and 0x13B (`rider_reaction`).
    Upper,
    /// `Rider+0x8D0` (`0x4577C8`): the neck, the head and both clavicles.
    /// The head checks (`rider_glances`).
    Head,
}

impl BoneMask {
    /// The masks with a list, in order (index [`BoneMask::index`]).
    pub const LISTED: [BoneMask; 3] = [BoneMask::Spine, BoneMask::Upper, BoneMask::Head];

    /// Its bones' names (none for [`BoneMask::All`]).
    pub fn names(self) -> &'static [&'static str] {
        const ARMS: [&str; 10] = ["clavicleleft", "bicepleft", "biceptwistleft", "forearmleft", "handleft", "clavicleright", "bicepright", "biceptwistright", "forearmright", "handright"];
        const SPINE: [&str; 15] = ["lowerspine", "middlespine", "upperspine", "neck", "head", ARMS[0], ARMS[1], ARMS[2], ARMS[3], ARMS[4], ARMS[5], ARMS[6], ARMS[7], ARMS[8], ARMS[9]];
        match self {
            BoneMask::All => &[],
            BoneMask::Spine => &SPINE,
            BoneMask::Upper => &SPINE[2..],
            BoneMask::Head => &["neck", "head", "clavicleleft", "clavicleright"],
        }
    }

    /// Whether it covers part 7's morph weights (the in-game hands'):
    /// `rider_setup` (`0x11C878`) ORs `model_bone_mask(model, 7, "morph")`
    /// (`0x310A10`: the part's morph bit, which `model_finish` `0x30D8F8`
    /// puts after every bone, at the bone count + the part's index among
    /// the morphing parts) into the spine's and the upper body's masks,
    /// not the head's; every bit for [`BoneMask::All`].
    pub fn morphs(self) -> bool {
        self != BoneMask::Head
    }

    /// Its place in [`BoneMask::LISTED`] (none for [`BoneMask::All`]).
    pub fn index(self) -> Option<usize> {
        BoneMask::LISTED.iter().position(|&m| m == self)
    }

    /// Each bone's membership, by the bones' names.
    pub fn of<'a>(self, names: impl IntoIterator<Item = &'a str>) -> Vec<bool> {
        names.into_iter().map(|n| self == BoneMask::All || self.names().iter().any(|m| n.eq_ignore_ascii_case(m))).collect()
    }
}

/// The body's collision spheres (`RiderSphereTree`, `rider_setup` state 6,
/// `0x329490`): each on a bone's joint, its radius in cm (not scaled by the
/// rider's size). The tree's bound is [`BOUND`] × the size about the first.
pub const SPHERES: [(&str, f32); 10] = [
    ("lowerspine", 25.0),
    ("head", 20.0),
    ("bicepleft", 15.0),
    ("forearmleft", 15.0),
    ("bicepright", 15.0),
    ("forearmright", 15.0),
    ("thighleft", 25.0),
    ("shinleft", 20.0),
    ("thighright", 25.0),
    ("shinright", 20.0),
];

/// The sphere tree's bound, × the rider's size (cm).
pub const BOUND: f32 = 92.0;

/// How many of [`SPHERES`] the body collides with, riding and in the air:
/// the tree's mask (`+0x28`, a bit per sphere, tested by the triangle test
/// `0x32A4F0`) is set to 3 around the collisions (the words at `0x4A0AA0`,
/// `air_touchdown`, and `0x4A0ADC`, `ground_post_step`; never written), so
/// the lower spine and the head; the limbs don't touch the world.
pub const COLLIDING: usize = 2;

/// Degrees of tilt per unit of lean, and the root's sideways shift per unit
/// (cm, times the model's size), from `rider_lean` (`docs/code/rider.md`).
pub const LEAN_DEGREES: f32 = 45.0;
/// Degrees of tilt about the side per unit of pitch (`Rider+0x208`).
pub const PITCH_DEGREES: f32 = 30.0;
pub const LEAN_SHIFT: f32 = 45.0;

/// `rider_lean`'s turns of the root (`0x11FA10`), in the model's frame: the
/// pitch × 30° about X then the lean × 45° about Y (the turn about the
/// board root), and the handplant's tilt × 45° about X (about the root
/// itself).
pub fn tilts(lean: f32, pitch: f32, stand: f32) -> (Quat, Quat) {
    let lean = Quat::from_rotation_x(pitch * PITCH_DEGREES.to_radians()) * Quat::from_rotation_y(lean * LEAN_DEGREES.to_radians());
    (lean, Quat::from_rotation_x(stand * LEAN_DEGREES.to_radians()))
}

/// The frame a rider's model root is made in
/// ([`crate::board::Board::pose_frame`], [`leaned_root`]).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct RootFrame {
    /// The axes (columns: side, forward, up), turned round with the stance
    /// flag and across a rail, before the drawn rotation.
    pub rest: Mat3,
    /// The same after the drawn spin and flip.
    pub drawn: Mat3,
    /// `rider_lean`'s turns ([`tilts`]) in that turned frame.
    pub lean: Quat,
    pub stand: Quat,
    /// The lean's shift of the root (cm, world).
    pub shift: Vec3,
    /// The turn about the up from the board's frame to the turned one,
    /// which the game makes in the model's root bones (rad).
    pub root_turn: f32,
}

/// The model's root as `rider_pose` (`0x11EB98`) makes it, in the port's
/// frame (turned round with the stance flag, where the game turns the
/// model's root bones instead): in the air `air_apply_rotation`
/// (`0x134DD0`, called first, at `0x11EBE4`) turns the root by the drawn
/// rotation about `hips`, the hips' local place × the scale; then
/// `rider_lean` (`0x11FA10`, at `0x11EBF0`) turns that root by `lean`
/// (applied on the right, so about the drawn rider's own axes) about
/// `pivot`, `board_rootg`'s local place × the scale (it reads `Model+0x24`,
/// what the blender posed, so the lean leaves the board root where it
/// was), then by `stand` about the root itself. `rest` and `drawn` are the
/// frame's axes before and after the drawn rotation (as columns: side,
/// forward, up). Returns the root's offset from the rider's (shifted)
/// position and its rotation (the drawn rider's matrix, `+0x160`–`+0x180`,
/// before the stance's turn).
pub fn leaned_root(rest: Mat3, drawn: Mat3, lean: Quat, stand: Quat, pivot: Vec3, hips: Vec3) -> (Vec3, Mat3) {
    let leaned = drawn * Mat3::from_quat(lean);
    let rot = leaned * Mat3::from_quat(stand);
    (rest * hips - drawn * hips + drawn * pivot - leaned * pivot, rot)
}

/// How a bone plays a clip mirrored (`anim_blend`, `docs/code/anim.md`):
/// it takes its partner's channels (the bone record's u16 at +0x16, itself
/// for a bone on the middle), its rotation's components picked by the
/// record's table at +0x18 (k < 4 takes component k of x, y, z, w; k ≥ 4
/// takes component k − 4 negated), and its translation scaled by the
/// record's fourth vector.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mirror {
    pub partner: usize,
    pub table: [u8; 4],
    pub scale: Vec3,
}

impl Mirror {
    pub fn of(b: &mpf::Bone) -> Self {
        Mirror { partner: usize::try_from(b.mirror_partner).unwrap_or(0), table: b.mirror_table, scale: Vec3::new(b.scale[0], b.scale[1], b.scale[2]) }
    }

    /// No mirroring: the bone itself, as it is.
    pub fn none(partner: usize) -> Self {
        Mirror { partner, table: [0, 1, 2, 3], scale: Vec3::ONE }
    }

    pub fn rotation(&self, q: [f32; 4]) -> [f32; 4] {
        self.table.map(|k| if k < 4 { q[usize::from(k)] } else { -q[usize::from(k & 3)] })
    }
}

/// The game's slerp (`quat_slerp`, `0x31B778`, `rider_leg_ik`'s): b turned
/// round when a · b < 0; when 1 − a · b > 0.001 the angle θ = π/2 −
/// asin(a · b) and the weights sin((1 − t)θ) / sin θ and sin(tθ) / sin θ,
/// else 1 − t and t, a lerp left unnormalised. The game's sin and asin, in
/// the EE's arithmetic.
pub fn slerp(t: f32, a: Quat, b: Quat) -> Quat {
    use crate::fpu::{add, div, mul, sub};
    let d = add(add(add(mul(a.x, b.x), mul(a.y, b.y)), mul(a.z, b.z)), mul(a.w, b.w));
    let (b, d) = if d < 0.0 { (-b, -d) } else { (b, d) };
    // gp−0x2ED0, gp−0x2ECC.
    let (wa, wb) = if 0.001 < sub(1.0, d) {
        let theta = sub(std::f32::consts::FRAC_PI_2, crate::fpu::asin(d));
        let s = crate::fpu::sin(theta);
        (div(crate::fpu::sin(mul(sub(1.0, t), theta)), s), div(crate::fpu::sin(mul(t, theta)), s))
    } else {
        (sub(1.0, t), t)
    };
    let c = |x: f32, y: f32| add(mul(wa, x), mul(wb, y));
    Quat::from_xyzw(c(a.x, b.x), c(a.y, b.y), c(a.z, b.z), c(a.w, b.w))
}

/// A bone's bind transform relative to its parent: translation then rotation
/// (`x, y, z, w`). The bone's fourth vector is not part of it: drawn over the
/// mesh, the skeleton only fits without it.
pub fn local_bind(b: &mpf::Bone) -> (Vec3, Quat) {
    let [x, y, z, w] = b.rotation;
    (Vec3::from(b.position), Quat::from_xyzw(x, y, z, w).normalize())
}

/// The board bones in model space (cm, Z up): `board_rootg`'s transform (a
/// root bone, so its local is its model transform) and `board_childg`'s local.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BoardPose {
    pub root: (Vec3, Quat),
    pub child: (Vec3, Quat),
}

impl BoardPose {
    /// From a clip's part-1 channel (translation and rotation for each bone),
    /// or the rest pose without one; mirrored with `mirror`'s rules.
    pub fn from_values(values: Option<&[f32]>, bind: &[(Vec3, Quat); 2], mirror: Option<&[Mirror; 2]>) -> Self {
        Self::from_part(values, mirror).unwrap_or(BoardPose { root: bind[0], child: bind[1] })
    }

    /// From a clip's part-1 channel, mirrored with `mirror`'s rules; none
    /// without one (the clip doesn't write the board's bones).
    pub fn from_part(values: Option<&[f32]>, mirror: Option<&[Mirror; 2]>) -> Option<Self> {
        let bone = |i: usize, v: &[f32]| {
            let m = mirror.map_or(Mirror::none(i), |m| m[i]);
            let s = &v[6 * m.partner.min(1)..];
            let [x, y, z, w] = m.rotation(afl::quaternion([s[3], s[4], s[5]]));
            (Vec3::new(s[0], s[1], s[2]) * m.scale, Quat::from_xyzw(x, y, z, w))
        };
        match values {
            Some(v) if v.len() >= 12 => Some(BoardPose { root: bone(0, v), child: bone(1, v) }),
            _ => None,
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

/// A pose of the skeleton: the hips' translation, every bone's local
/// rotation, and the board bones (none from a clip without the board's
/// part, which doesn't write them: the model keeps what it had).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Pose {
    pub hips: Vec3,
    pub rotations: Vec<Quat>,
    pub board: Option<BoardPose>,
}

/// Two board poses blended; one missing leaves the other's.
fn blend_board(a: Option<BoardPose>, b: Option<BoardPose>, w: f32) -> Option<BoardPose> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.blend(&b, w)),
        (a, b) => b.or(a),
    }
}

impl Pose {
    /// Blended as the game's blender does (`anim_blend`): translations
    /// lerped, rotations by normalised lerp the short way round.
    pub fn blend(&self, other: &Pose, w: f32) -> Pose {
        Pose {
            hips: self.hips.lerp(other.hips, w),
            rotations: self.rotations.iter().zip(&other.rotations).map(|(a, b)| a.lerp(*b, w)).collect(),
            board: blend_board(self.board, other.board, w),
        }
    }

    /// Through a motion's root transform (its root bones: the hips and the
    /// board root).
    pub fn rooted(self, root: crate::anim::Root) -> Pose {
        if root == crate::anim::Root::IDENTITY {
            return self;
        }
        let (hips, r0) = root.apply(self.hips, self.rotations.first().copied().unwrap_or(Quat::IDENTITY));
        let mut rotations = self.rotations;
        if let Some(r) = rotations.first_mut() {
            *r = r0;
        }
        let board = self.board.map(|b| BoardPose { root: root.apply(b.root.0, b.root.1), child: b.child });
        Pose { hips, rotations, board }
    }

}

/// The blender's values: each bone's rotation, then the hips'
/// translation (in a mask with the hips), then the board's bones (part 1,
/// in none of the masks).
impl Slots for Pose {
    fn slots(&self) -> usize {
        self.rotations.len() + 2
    }

    fn in_mask(&self, i: usize, mask: &[bool]) -> bool {
        let n = self.rotations.len();
        mask.get(if i == n { 0 } else { i }).copied().unwrap_or(false) && i <= n
    }

    fn lerp_slot(&mut self, i: usize, to: &Self, f: f32) {
        let n = self.rotations.len();
        match i.cmp(&n) {
            std::cmp::Ordering::Less => self.rotations[i] = self.rotations[i].lerp(to.rotations.get(i).copied().unwrap_or(Quat::IDENTITY), f),
            std::cmp::Ordering::Equal => self.hips = self.hips.lerp(to.hips, f),
            std::cmp::Ordering::Greater => self.board = blend_board(self.board, to.board, f),
        }
    }

    fn copy_slot(&mut self, i: usize, from: &Self) {
        let n = self.rotations.len();
        match i.cmp(&n) {
            std::cmp::Ordering::Less => self.rotations[i] = from.rotations.get(i).copied().unwrap_or(Quat::IDENTITY),
            std::cmp::Ordering::Equal => self.hips = from.hips,
            std::cmp::Ordering::Greater => self.board = from.board.or(self.board),
        }
    }

    fn writes(&self, i: usize) -> bool {
        i <= self.rotations.len() || self.board.is_some()
    }
}

/// The skeleton every rider shares (the top part's, file 0: the same 22
/// bones for all ten), with the board bones' rest and mirroring, the
/// layer-1 masks, the feet's setup places on the board and the sphere
/// tree's bones.
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub bones: Vec<mpf::Bone>,
    pub parents: Vec<Option<usize>>,
    pub mirror: Vec<Mirror>,
    pub board_bind: [(Vec3, Quat); 2],
    pub board_mirror: [Mirror; 2],
    /// Each [`BoneMask::LISTED`] mask by bone.
    pub masks: [Vec<bool>; 3],
    /// The left and right foot bones.
    pub feet: Option<(usize, usize)>,
    /// Each foot's transform in `board_childg`'s frame (left, right): where
    /// the leg IK puts it, recorded from [`SETUP_CLIP`]'s first frame as the
    /// game does in setup (`rider_setup`).
    pub foot_on_board: Option<[(Vec3, Quat); 2]>,
    /// The bones of [`SPHERES`], in order.
    pub spheres: Option<[usize; 10]>,
}

impl Skeleton {
    /// From the skeleton's bones, the board bindings' (`board_BindingsA`)
    /// and the bank (for the feet's setup places).
    pub fn new(bones: Vec<mpf::Bone>, bindings: Option<&[mpf::Bone]>, bank: Option<&afl::Bank>) -> Self {
        let parents = bones.iter().map(|b| b.parent.and_then(|(_, i)| usize::try_from(i).ok()).filter(|&i| i < bones.len())).collect();
        let named = |name: &str| bones.iter().position(|b| b.name.eq_ignore_ascii_case(name));
        let foot = |side: &str| bones.iter().position(|b| b.name.to_ascii_lowercase().contains("foot") && b.name.to_ascii_lowercase().contains(side));
        let feet = foot("left").zip(foot("right"));
        let (board_bind, board_mirror) = match bindings {
            Some([r, c, ..]) => ([local_bind(r), local_bind(c)], [Mirror::of(r), Mirror::of(c)]),
            _ => ([(Vec3::ZERO, Quat::IDENTITY); 2], [Mirror::none(0), Mirror::none(1)]),
        };
        let mut sphere_bones = [0; 10];
        let mut all = true;
        for (k, (name, _)) in SPHERES.iter().enumerate() {
            match named(name) {
                Some(i) => sphere_bones[k] = i,
                None => all = false,
            }
        }
        let masks = BoneMask::LISTED.map(|m| m.of(bones.iter().map(|b| b.name.as_str())));
        let mirror = bones.iter().map(Mirror::of).collect();
        let mut s = Skeleton { bones, parents, mirror, board_bind, board_mirror, masks, feet, foot_on_board: None, spheres: all.then_some(sphere_bones) };
        // As the game's setup does: pose the riding clip's first frame and
        // record each foot in board_childg's frame.
        if let (Some(bank), Some((left, right))) = (bank, feet)
            && let Some(pose) = s.clip_pose(bank, SETUP_CLIP, 0.0, false)
        {
            let model = s.model(&pose);
            let (cp, cq) = pose.board.unwrap_or(BoardPose { root: s.board_bind[0], child: s.board_bind[1] }).child_model();
            let offset = |j: usize| {
                let (p, q) = model[j];
                (cq.inverse() * (p - cp), (cq.inverse() * q).normalize())
            };
            s.foot_on_board = Some([offset(left), offset(right)]);
        }
        s
    }

    /// One clip's pose at `frame`: its body channel and its board channel
    /// (part 1), mirrored when `mirror` (the hips the only body bone with a
    /// translation).
    pub fn clip_pose(&self, bank: &afl::Bank, clip: usize, frame: f32, mirror: bool) -> Option<Pose> {
        let v = bank.sample(clip, 0, frame).ok()?;
        let n = self.bones.len();
        if v.len() < 3 + 3 * n {
            return None;
        }
        let rule = |i: usize| if mirror { self.mirror.get(i).copied().filter(|m| m.partner < n).unwrap_or(Mirror::none(i)) } else { Mirror::none(i) };
        let rotations = (0..n)
            .map(|i| {
                let m = rule(i);
                let p = m.partner;
                let [x, y, z, w] = m.rotation(afl::quaternion([v[3 + 3 * p], v[4 + 3 * p], v[5 + 3 * p]]));
                Quat::from_xyzw(x, y, z, w)
            })
            .collect();
        let board = BoardPose::from_part(bank.sample_part(clip, 1, frame).as_deref(), mirror.then_some(&self.board_mirror));
        Some(Pose { hips: Vec3::new(v[0], v[1], v[2]) * rule(0).scale, rotations, board })
    }

    /// What `p` shows now, mirrored as it started. A lean blend samples
    /// sub-clip 0 at its time and sub-clip 1 at the same phase of its own
    /// length, and weighs them as the blender does ([`snap`]); a driven
    /// pair the same.
    pub fn playing_pose(&self, bank: &afl::Bank, p: &Playing, inputs: &Inputs) -> Option<Pose> {
        self.unrooted_pose(bank, p, inputs).map(|pose| pose.rooted(p.root))
    }

    fn unrooted_pose(&self, bank: &afl::Bank, p: &Playing, inputs: &Inputs) -> Option<Pose> {
        let Some(blend) = p.blend else {
            let a = self.clip_pose(bank, p.clip, frame_at(bank, p.clip, p.time, p.looping)?, p.mirror);
            // A driven pair (update kind 11): the weights snapped and renormalised as the blender does.
            return match p.second {
                Some((clip, time, w)) => {
                    let (w0, w1) = (snap(1.0 - w), snap(w));
                    if w1 == 0.0 {
                        return a;
                    }
                    let b = self.clip_pose(bank, clip, frame_at(bank, clip, time, true)?, p.mirror)?;
                    match a {
                        Some(a) if w0 > 0.0 => Some(a.blend(&b, w1 / (w0 + w1))),
                        _ => Some(b),
                    }
                }
                None => a,
            };
        };
        let (first, second, w) = blend.pair(inputs);
        let (w0, w1) = (snap(w), snap(1.0 - w));
        let phase = (p.time / clip_length(bank, first)).rem_euclid(1.0);
        let a = self.clip_pose(bank, first, phase * clip_length(bank, first) * afl::FPS, p.mirror)?;
        if w1 == 0.0 {
            return Some(a);
        }
        let b = self.clip_pose(bank, second, phase * clip_length(bank, second) * afl::FPS, p.mirror)?;
        Some(a.blend(&b, w1 / (w0 + w1)))
    }

    /// What `p` gives the blender (`anim_track_instances`): each active
    /// sub-clip its own instance, with its share of the motion's weight
    /// (`anim_sub_weight`: the motion's × the sub-clip's), in sub-clip
    /// order, each through the motion's root transform. A lean blend's
    /// sub-clip 1 at the same phase of its own length as sub-clip 0.
    pub fn playing_instances(&self, bank: &afl::Bank, p: &Playing, inputs: &Inputs) -> Vec<(f32, Pose)> {
        let mut out = Vec::with_capacity(2);
        let mut push = |w: f32, pose: Option<Pose>| {
            if let Some(pose) = pose {
                out.push((w, pose.rooted(p.root)));
            }
        };
        match p.blend {
            None => {
                let a = frame_at(bank, p.clip, p.time, p.looping).and_then(|f| self.clip_pose(bank, p.clip, f, p.mirror));
                match p.second {
                    // A driven pair (update kind 11): sub-clip 1 its weight.
                    Some((clip, time, w)) => {
                        push(1.0 - w, a);
                        push(w, frame_at(bank, clip, time, true).and_then(|f| self.clip_pose(bank, clip, f, p.mirror)));
                    }
                    None => push(1.0, a),
                }
            }
            Some(blend) => {
                let (first, second, w) = blend.pair(inputs);
                let phase = (p.time / clip_length(bank, first)).rem_euclid(1.0);
                push(w, self.clip_pose(bank, first, phase * clip_length(bank, first) * afl::FPS, p.mirror));
                push(1.0 - w, self.clip_pose(bank, second, phase * clip_length(bank, second) * afl::FPS, p.mirror));
            }
        }
        out
    }

    /// The pose a rider's anims make, as the blender makes it ([`blend`]):
    /// layer 0's hold of a wound-up punch or held block over the spine and
    /// arms; over layer 1's grab overlays, punch or block (and those it was
    /// started over, fading out), and reactions or glances (over the bones
    /// of their masks); over layer 2's motions.
    pub fn anim_pose(&self, bank: &afl::Bank, clips: &Clips, inputs: &Inputs) -> Option<Pose> {
        // A punch's or block's own mirror flag, as it started (over the
        // spine and arms its root transform moves no root bone).
        let clip_pose = |clip: usize, time: f32, looping: bool, mirror: bool| frame_at(bank, clip, time, looping).and_then(|f| self.clip_pose(bank, clip, f, mirror));
        let spine = &self.masks[BoneMask::Spine.index().unwrap_or(0)][..];
        let mut xs = Vec::new();
        if let Some((clip, time, w)) = inputs.fight[1]
            && let Some(pose) = clip_pose(clip, time, true, inputs.fight_mirror[1])
        {
            xs.push(Instance { layer: 0, weight: w, pose, mask: Some(spine) });
        }
        // Layer 1, newest first on its track (each instance's place in it,
        // [`Clips::next_layer1`]): the grabs' overlays, punches and blocks,
        // reactions and glances.
        let mut layer1 = Vec::new();
        for o in &clips.overlays {
            // Its own mirror flag and root transform, as a motion's.
            if let Some(pose) = frame_at(bank, o.clip, o.time, true).and_then(|f| self.clip_pose(bank, o.clip, f, o.mirror)) {
                layer1.push((o.seq, Instance { layer: 1, weight: o.weight, pose: pose.rooted(o.root), mask: None }));
            }
        }
        let mirrors = [inputs.fight_mirror[0], inputs.fight_faded_mirror[0], inputs.fight_faded_mirror[1]];
        for ((&(clip, time, w), &mirror), &seq) in inputs.fight[..1].iter().chain(&inputs.fight_faded).zip(&mirrors).zip(&inputs.fight_seq).filter_map(|((x, m), s)| x.as_ref().map(|x| ((x, m), s))) {
            if let Some(pose) = clip_pose(clip, time, false, mirror) {
                layer1.push((seq, Instance { layer: 1, weight: w, pose, mask: Some(spine) }));
            }
        }
        for r in clips.reaction.iter().chain(&clips.reaction_faded) {
            // Its own mirror flag and root transform, as an overlay's.
            if let Some(pose) = frame_at(bank, r.clip, r.time, false).and_then(|f| self.clip_pose(bank, r.clip, f, r.mirror)) {
                let mask = r.mask.index().map(|m| &self.masks[m][..]);
                layer1.push((r.seq, Instance { layer: 1, weight: r.weight(clip_length(bank, r.clip)), pose: pose.rooted(r.root), mask }));
            }
        }
        layer1.sort_by_key(|&(seq, _)| std::cmp::Reverse(seq));
        xs.extend(layer1.into_iter().map(|(_, x)| x));
        // Each motion's sub-clips as instances of their own.
        for (w, p) in clips.layer().filter(|(w, _)| *w >= 0.03) {
            for (sub, pose) in self.playing_instances(bank, p, inputs) {
                xs.push(Instance { layer: 2, weight: w * sub, pose, mask: None });
            }
        }
        blend(&xs).or_else(|| (!clips.empty).then(|| self.playing_pose(bank, &clips.current, inputs)).flatten())
    }

    /// Every bone's model transform (cm, Z up): the hips take the pose's
    /// translation, the others their bind translation; rotations the pose's.
    pub fn model(&self, pose: &Pose) -> Vec<(Vec3, Quat)> {
        let mut out: Vec<(Vec3, Quat)> = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            let t = if i == 0 { pose.hips } else { local_bind(b).0 };
            let r = pose.rotations.get(i).copied().unwrap_or(Quat::IDENTITY);
            let (pt, pr) = self.parents[i].and_then(|p| out.get(p).copied()).unwrap_or((Vec3::ZERO, Quat::IDENTITY));
            out.push((pt + pr * t, pr * r));
        }
        out
    }

    /// Holds both feet to the board as the game does (`rider_pose` step 6,
    /// `rider_leg_ik`): each foot's target is `board_childg`'s model
    /// transform combined with the foot's setup place; the legs' local
    /// rotations in `pose` take the IK's.
    pub fn plant_feet(&self, pose: &mut Pose, board: &BoardPose, weight: f32) {
        let (Some((left, right)), Some(on_board)) = (self.feet, self.foot_on_board) else { return };
        if weight <= 0.0 {
            return;
        }
        let (cp, cq) = board.child_model();
        for (foot, (op, oq)) in [(left, on_board[0]), (right, on_board[1])] {
            let model = self.model(pose);
            // Under weight 1 the foot goes only part way from the anim's
            // (`rider_leg_ik`, its rotation by `0x31B778`'s slerp).
            let (target, rot) = (cp + cq * op, cq * oq);
            let (target, rot) = if weight < 1.0 { (model[foot].0.lerp(target, weight), slerp(weight, model[foot].1, rot)) } else { (target, rot) };
            if let Some((thigh, [t, s, f])) = self.leg_ik(&model, foot, target, rot) {
                let shin = self.parents[foot].unwrap_or(foot);
                (pose.rotations[thigh], pose.rotations[shin], pose.rotations[foot]) = (t, s, f);
            }
        }
    }

    /// The game's two-bone leg IK, transcribed from `rider_leg_ik`
    /// (`0x11F3D8`) at weight 1: the thigh and its local rotations for the
    /// thigh, shin and foot. The bone lengths are the shin's and foot's local
    /// X; the knee bends about the animated thigh's local Z by −acos of the
    /// law of cosines, then the thigh swings by the smallest rotation that
    /// points the foot at the target. The foot takes the target's rotation.
    pub fn leg_ik(&self, model: &[(Vec3, Quat)], foot: usize, target: Vec3, target_rot: Quat) -> Option<(usize, [Quat; 3])> {
        let shin = self.parents[foot]?;
        let thigh = self.parents[shin]?;
        let (hip, mut thigh_rot) = model[thigh];
        let (l1, l2) = (local_bind(&self.bones[shin]).0.x, local_bind(&self.bones[foot]).0.x);
        let c = ((target.distance_squared(hip) - l1 * l1 - l2 * l2) * 0.5 / (l1 * l2)).clamp(-1.0, 1.0);
        let knee = Quat::from_rotation_z(c.asin() - std::f32::consts::FRAC_PI_2);
        let reached = hip + thigh_rot * Vec3::X * l1 + (thigh_rot * knee) * Vec3::X * l2;
        let (a, b) = ((reached - hip).normalize_or(Vec3::X), (target - hip).normalize_or(Vec3::X));
        let axis = a.cross(b);
        let s = axis.length();
        if s > 1e-5 {
            thigh_rot = Quat::from_axis_angle(axis / s, s.min(1.0).asin()) * thigh_rot;
        }
        let parent_rot = self.parents[thigh].map_or(Quat::IDENTITY, |p| model[p].1);
        let shin_rot = thigh_rot * knee;
        Some((thigh, [(parent_rot.inverse() * thigh_rot).normalize(), knee, (shin_rot.inverse() * target_rot).normalize()]))
    }

    /// The body's sphere centres (cm, world, from the board's position) as
    /// the game poses them (`rider_pose`): the anims' pose, the board
    /// aligned to the ground by `align` (1 riding, 0.7 in the air) and the
    /// legs held to it, all tilted by the lean about the board's root bone
    /// and scaled by the model's size, in the rider's frame at its root.
    /// The body's sphere centres, and the hips (bone 0, `Rider+0x89C`):
    /// where they are and their own Y axis, all in the world from the
    /// board's position; and the hips' place in the model (× the scale),
    /// the point the air's drawn rotation turns the frame about
    /// (`air_apply_rotation`, `0x134DD0`).
    pub fn body(&self, bank: &afl::Bank, clips: &Clips, inputs: &Inputs, f: &BodyFrame) -> Option<Body> {
        let bones = self.spheres?;
        let p = self.posed(bank, clips, inputs, f)?;
        Some(Body { spheres: bones.map(|b| p.places[b]), hips: (p.places[0], p.hips_y), pivot: p.pivot, board: p.board, model: p.model, at: p.at, frame: p.frame, board_local: p.board_local, bones: p.bones })
    }

    /// Every bone of the model posed as [`Skeleton::body`] poses it (cm,
    /// world, from the board's position), the hips' own Y axis, the hips'
    /// place in the model × the scale, and `board_rootg`'s rotation in the
    /// world (aligned to the ground and tilted with the model: X along the
    /// board, Y its up).
    pub fn posed(&self, bank: &afl::Bank, clips: &Clips, inputs: &Inputs, f: &BodyFrame) -> Option<Posed> {
        let mut pose = self.anim_pose(bank, clips, inputs)?;
        // With no instance writing the board's bones the model keeps them
        // as the last pose left them (`Model+0x24`), at first the rest.
        let local = pose.board.or(f.board_kept).unwrap_or(BoardPose { root: self.board_bind[0], child: self.board_bind[1] });
        pose.board = Some(local);
        let mut board = local;
        // The drawn rotation about the hips' local place
        // (`air_apply_rotation`), then `rider_lean` (`0x11FA10`) about the
        // board root's, in that order ([`leaned_root`]).
        let (lean, stand) = (f.lean, f.stand);
        let axes = Mat3::from_cols(f.side, f.forward, f.up);
        // The hips' local place × the model's scale lanes (`mul.s`), as
        // `air_apply_rotation` and the wall turn take it.
        let h = crate::fpu::scale3(pose.hips, f.scale);
        let (root, rot) = leaned_root(f.rest, axes, lean, stand, board.root.0 * f.scale, h);
        let root = f.root + root;
        board.align_to(rot.transpose() * f.normal, f.align);
        // The board below the body by the absorption, in the model's space,
        // for the legs to reach; every bone is then lifted by it.
        board.root.0.z -= f.absorb / f.scale;
        self.plant_feet(&mut pose, &board, f.ik);
        let model = self.model(&pose);
        let place = |p: Vec3| root + rot * (p * f.scale);
        let lift = rot * Vec3::Z * f.absorb;
        let hips_y = (rot * (model[0].1 * Vec3::Y)).normalize_or_zero();
        let q = Quat::from_mat3(&rot).normalize();
        let board_rot = (q * board.root.1).normalize();
        // The game turns the model round (the stance flag) and across a rail
        // (grind stance 3, 4) in its roots (`anim_turn_roots`), not in the
        // drawn matrix: turned back.
        let model_rot = (q * Quat::from_rotation_z(-f.root_turn)).normalize();
        let frame = Frame { at: root, rot: q, lift, scale: f.scale, hips: model[0], axes: Quat::from_mat3(&axes).normalize() };
        let places: Vec<Vec3> = model.iter().map(|m| place(m.0) + lift).collect();
        // Each bone's matrix as the pose leaves it (`Model+0x30`, the
        // effects' reads): its place, and its rotation in the world; and
        // `board_childg`'s, from the board as aligned for the legs.
        let mut bones = Bones { bones: [(Vec3::ZERO, Quat::IDENTITY); BONES], board_child: (Vec3::ZERO, Quat::IDENTITY) };
        for (slot, (m, &at)) in bones.bones.iter_mut().zip(model.iter().zip(&places)) {
            *slot = (at, (q * m.1).normalize());
        }
        let (cp, cq) = board.child_model();
        bones.board_child = (place(cp) + lift, (q * cq).normalize());
        Some(Posed { places, hips_y, pivot: h, board: board_rot, model: model_rot, at: root, frame, board_local: local, bones })
    }
}

/// What a rider's pose gives the physics ([`Skeleton::body`]): the body's
/// sphere centres and the hips (their place and own Y axis), all from the
/// board's position; the hips' place in the model × the scale, which the
/// drawn rotation turns about; and the board bone's rotation in the world.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Body {
    pub spheres: [Vec3; 10],
    pub hips: (Vec3, Vec3),
    pub pivot: Vec3,
    pub board: Quat,
    /// The model root's rotation in the world (the drawn rider's matrix,
    /// `Rider+0x160`–`+0x180`: the frame, its air rotation and the lean's
    /// tilt; X the side, Y forward, Z up).
    pub model: Quat,
    /// The model root's place, from the board's position (the matrix's
    /// translation, `+0x190`, less the position).
    pub at: Vec3,
    /// The model's frame as posed.
    pub frame: Frame,
    /// The board bones' locals as the blender left them (`Model+0x24`),
    /// for the next pose to keep where no instance writes them.
    pub board_local: BoardPose,
    /// The bones' matrices as posed ([`Bones`]).
    pub bones: Bones,
}

/// The skeleton's bones every rider shares.
pub const BONES: usize = 22;

/// The posed model's matrices the effects read in the tick that made them
/// (`rider_pose` before phase 11: the first bone table, `Model+0x30`, and
/// `board_childg` in the second): each skeleton bone's place (cm, world,
/// from the board's position) and rotation in the world (its axes; the
/// model's size not in them), and `board_childg`'s.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bones {
    pub bones: [(Vec3, Quat); BONES],
    pub board_child: (Vec3, Quat),
}

/// The model posed ([`Skeleton::posed`]).
pub struct Posed {
    /// Every bone's place (cm, world, from the board's position).
    pub places: Vec<Vec3>,
    /// The hips' own Y axis.
    pub hips_y: Vec3,
    /// The hips' place in the model × the scale.
    pub pivot: Vec3,
    /// `board_rootg`'s rotation in the world.
    pub board: Quat,
    /// The model root's rotation in the world ([`Body::model`]).
    pub model: Quat,
    /// The model root's place, from the board's position ([`Body::at`]).
    pub at: Vec3,
    /// The model's frame as posed ([`Frame`]).
    pub frame: Frame,
    /// The board bones' locals ([`Body::board_local`]).
    pub board_local: BoardPose,
    /// The bones' matrices ([`Body::bones`]).
    pub bones: Bones,
}

/// The model's frame as posed: a bone's world place (from the board's
/// position) is `at + rot · (p × scale) + lift` for its model place p
/// (`lift` the bump absorption's); and the hips' (the root bone's) model
/// transform, before the scale.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    pub at: Vec3,
    pub rot: Quat,
    pub lift: Vec3,
    pub scale: f32,
    pub hips: (Vec3, Quat),
    /// The frame's axes without the lean's tilt (the board's frame turned
    /// round with the stance flag, the drawn turns in it).
    pub axes: Quat,
}

/// Where and how the model stands, for [`Skeleton::body`]: its axes in the
/// world (X the side, Y the board's nose, Z up; turned round with the stance
/// flag), the root's offset from the board's position (the lean's shift and
/// the body's bump absorption), the lean's tilt (in the turned frame), the
/// model's size, the ground's normal and the board's alignment weight.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct BodyFrame {
    pub side: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    /// The frame's axes before the air's drawn rotation (side, forward,
    /// up), which turns the frame about the hips ([`Skeleton::body`]).
    pub rest: Mat3,
    pub root: Vec3,
    /// The body's bump absorption (`+0x2C8`, cm): `rider_pose` moves the
    /// body's root along the leaned root's Z by it; the board's root stays
    /// (`model_fk` takes a second root without it), so the legs reach down
    /// to the board and the world matrix (`+0x190`) leaves it out.
    pub absorb: f32,
    /// `rider_lean`'s turns ([`tilts`]: the pitch and lean, about the board
    /// root; the handplant's tilt, about the root), taken into the turned
    /// frame (by `root_turn`).
    pub lean: Quat,
    pub stand: Quat,
    pub scale: f32,
    pub normal: Vec3,
    pub align: f32,
    /// The leg IK's weight (`Rider+0x318`, [`crate::board::Posed::ik_weight`]).
    pub ik: f32,
    /// How far the frame is turned about its up from the board's (the
    /// stance flag's half turn, a rail's quarter): the turn the game makes
    /// in the model's roots instead (rad).
    pub root_turn: f32,
    /// The board bones' locals the last pose left in the model
    /// ([`Body::board_local`]), which a pose with no instance writing them
    /// keeps.
    pub board_kept: Option<BoardPose>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Instance, blend};

    #[test]
    fn a_clip_without_the_board_part_leaves_the_board_to_the_others() {
        let board = |x: f32| Some(BoardPose { root: (Vec3::new(x, 0.0, 0.0), Quat::IDENTITY), child: (Vec3::ZERO, Quat::IDENTITY) });
        let pose = |board| Pose { hips: Vec3::ZERO, rotations: vec![Quat::IDENTITY], board };
        // Over a motion with the part, one without it at half weight: the
        // board is the lower one's alone, not halfway to anything.
        let xs = [Instance { layer: 1, weight: 0.5, pose: pose(None), mask: None }, Instance { layer: 2, weight: 1.0, pose: pose(board(4.0)), mask: None }];
        assert_eq!(blend(&xs).and_then(|p| p.board), board(4.0));
        // None writing it: none, for the model to keep what it had.
        let xs = [Instance { layer: 2, weight: 1.0, pose: pose(None), mask: None }];
        assert_eq!(blend(&xs).map(|p| p.board), Some(None));
    }
}
