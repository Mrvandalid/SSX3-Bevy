//! The frame and the root in the game's arithmetic: the physics frame's axes
//! and turns, the root as the pose and `rider_sync_frame` take it, the lean
//! folded in, and what the last pose hands back.

use super::*;

impl Board {
    /// The pose moved with the rider by what the post-step moved it (the
    /// touchdown's lift, the walls', objects' and riders' pushes): the
    /// anim override, which `rider_move` gathers and `0x121750` applies to
    /// the model (`model_translate`). The body's spheres, offsets from the
    /// board, follow on their own; the board root's place is the world's.
    pub fn follow_pose(&mut self) {
        let d = self.pos - self.posed.at;
        if let Some((at, _)) = &mut self.posed.bone_at {
            *at += d;
        }
        if let Some((at, _)) = &mut self.posed.hips_at {
            *at += d;
        }
        if let Some((at, _)) = &mut self.posed.child_at {
            *at += d;
        }
        self.posed.at = self.pos;
    }

    /// Step 13 of `ride_ground_step`: in contact (the probe's hit within 5
    /// cm of the probe point across the new normal, `Ground::probe_lateral`), the
    /// board's up turns toward the normal tipped up by half its Z, about
    /// their cross product, by asin(|axis|) × P[14] / 60 a step (a third of
    /// the way on snow), unless they're within 0.001.
    pub(super) fn align_up(&mut self, rate: f32) {
        // In the game's arithmetic (`0x13ED80`–`0x13EE98`): the normal
        // tipped up by half its Z (`vadd`), normalised (`vrsqrt`), × the
        // up (`vopmula`/`vopmsub`); past 0.001 long, normalised (`vdiv`)
        // and turned about by −asin(min(its length, 1)) × 1/60 × P[14].
        use crate::fpu::{add3, cross3, dot3, mul, scale3, vlen, vrecip, vrsqrt};
        let n = self.normal;
        let tipped = add3(n, Vec3::new(0.0, 0.0, mul(n.z, 0.5)));
        let target = scale3(tipped, vrsqrt(dot3(tipped, tipped)));
        let axis = cross3(target, self.up);
        let s = vlen(axis);
        if 0.001 < s {
            let axis = scale3(axis, vrecip(s));
            let angle = mul(mul(-crate::fpu::asin(s.min(1.0)), 0.016_666_668), rate);
            self.rider_rotate(angle, axis);
        }
    }

    /// The ground step's turn (steps 9 and 10, `rider_rotate`, `0x11DFE0`,
    /// at `0x13EB8C`): the whole frame turns about the ground's normal, so
    /// the board's up (`+0x1C0`), which trails the normal, turns with the
    /// heading; leaning into a carve that moved it a few thousandths of a
    /// radian a step from the port's, which turned the heading alone.
    pub(super) fn turn_frame(&mut self, n: Vec3, turn: f32) {
        // `0x13EB78`: none when the turn is 0.
        if turn != 0.0 {
            self.rider_rotate(turn, n);
        }
    }

    /// The root's rotation (`+0x120`): the game's as its last
    /// `rider_sync_frame` left it, while the frame is still the one that
    /// gave; else made from the frame (side = forward × up, forward, up).
    pub fn frame_quat(&self) -> Quat {
        match self.rot {
            Some((q, h, u)) if h == self.heading && u == self.up => q,
            _ => Quat::from_mat3(&glam::Mat3::from_cols(self.heading.cross(self.up), self.heading, self.up)).normalize(),
        }
    }

    /// `rider_rotate` (`0x11DFE0`): the root turned by `angle` about
    /// `axis`, r = (axis × sin(angle/2), cos(angle/2)) (`math_sincos`)
    /// applied before it, r ⊗ q in the VU0's order: xyz = (r q.w + q r.w) +
    /// r × q (`vmulaw`, `vmaddaw`, then `vmaddw` of the `vopmula`/`vopmsub`
    /// cross), w = ((r.w q.w − r.x q.x) − r.y q.y) − r.z q.z; then
    /// `rider_sync_frame`.
    pub fn rider_rotate(&mut self, angle: f32, axis: Vec3) {
        use crate::fpu::mul;
        let (s, c) = crate::fpu::sincos(mul(angle, 0.5));
        let r = Vec4::new(mul(s, axis.x), mul(s, axis.y), mul(s, axis.z), c);
        let q = crate::fpu::quat_mul(r, Vec4::from(self.frame_quat()));
        self.sync_frame(Quat::from_vec4(q));
    }

    /// The drawn rider's up (`+0x180`) as `rider_pose` (`0x11EB98`) makes
    /// it, op by op: the root's rotation (`+0x120`); in the air state
    /// `air_apply_rotation` (`0x134DD0`) turning it on the right by
    /// −(spin + its adjustment) about Z, then by the flip about
    /// (−(1 − share), share, 0) made unit (`vrsqrt`); `rider_lean`
    /// (`0x11FA10`) by the pitch (`+0x208`) × 0.52359885 about X and the
    /// lean (`+0x1F0`) × 0.78539824 about Y, each less twice the brake
    /// (`+0x214`) down to 0 (none when both are 0), then the stall's tilt
    /// (`+0x250`) × 0.78539824 about X; the matrix's third row from that
    /// rotation as the VU0 sums it (`0x11F328`: (2zx + 2yw, 2yz − 2xw,
    /// (1 − 2x²) − 2y²), not normalised).
    pub fn pose_up(&self) -> Vec3 {
        use crate::fpu::{add, mul, sub};
        let q = self.pose_root(None).1;
        let (x2, y2, z2) = (add(q.x, q.x), add(q.y, q.y), add(q.z, q.z));
        Vec3::new(add(add(0.0, mul(z2, q.x)), mul(y2, q.w)), sub(add(0.0, mul(y2, q.z)), mul(x2, q.w)), sub(sub(1.0, mul(x2, q.x)), mul(y2, q.y)))
    }

    /// The model's root as `rider_pose` makes it, op by op (the place
    /// `+0x110` and rotation `+0x120`): `air_apply_rotation` in the air
    /// state, about the hips' place (`hips`, the bone's local place × the
    /// scale; the root moves by q·h before the turns and by q′·(−h) after),
    /// then `rider_lean` about `pivot` (`board_rootg`'s local place × the
    /// scale) the same way, then the stall's tilt, then the lean's shift
    /// along the ground's side (`+0x3B0` × (the size × (the lean × 45))).
    /// Without a pivot (or hips) the place's moves are left out.
    /// `rider_pose`'s root (`0x11EB98` (1)) in the game's arithmetic: the
    /// root (`+0x110`, `+0x120`), turned by the drawn rotation about the
    /// hips (`air_apply_rotation`) and leaned about the board root
    /// (`rider_lean`): `board` and `hips` the two bones' local places ×
    /// the model's scale lanes, as the blender left them.
    pub fn posed_root(&self, board: Vec3, hips: Vec3) -> (Vec3, Vec4) {
        self.pose_root(Some((board, hips)))
    }

    pub(super) fn pose_root(&self, pivot: Option<(Vec3, Vec3)>) -> (Vec3, Vec4) {
        let q = Vec4::from(self.frame_quat());
        let p = self.pos;
        let (p, q) = if self.air.drawn != [0.0; 2] || self.air.posed { air_apply_rotation(p, q, pivot.map(|(_, h)| h), self.air.drawn, self.air.drawn_share) } else { (p, q) };
        self.lean_root(p, q, pivot.map(|(b, _)| b))
    }

    /// `rider_lean` (`0x11FA10`) on a root's place and rotation, op by op:
    /// the pitch and lean (each less twice the brake, down to 0) about the
    /// board root's local place × the scale (`pivot`; the root moves by
    /// q·b before the turns and by q′·(−b) after; none when both are 0),
    /// then the stall's tilt, then the lean's shift along the ground's side
    /// (`+0x3B0` × (the size × (the lean × 45))).
    pub(super) fn lean_root(&self, p: Vec3, q: Vec4, pivot: Option<Vec3>) -> (Vec3, Vec4) {
        self.lean_root_tilt(p, q, pivot, self.smooth.stall_tilt.value)
    }

    /// [`Board::lean_root`] with the stall's tilt given.
    pub(super) fn lean_root_tilt(&self, mut p: Vec3, mut q: Vec4, pivot: Option<Vec3>, tilt: f32) -> (Vec3, Vec4) {
        use crate::fpu::{add3, fadd, fsub, mul, quat_mul, quat_rotate, scale3, sincos};
        let turn = |q: Vec4, axis: Vec3, half: f32| {
            let (s, c) = sincos(half);
            quat_mul(q, Vec4::new(mul(s, axis.x), mul(s, axis.y), mul(s, axis.z), c))
        };
        let less = |v: f32| {
            let b = self.smooth.brake.value.abs();
            let d = fsub(v.abs(), fadd(b, b));
            if d < 0.0 {
                0.0
            } else if v < 0.0 {
                -d
            } else {
                d
            }
        };
        let (pitch, lean) = (less(self.smooth.pitch.value), less(self.smooth.lean.value));
        if lean != 0.0 || pitch != 0.0 {
            if let Some(b) = pivot {
                p = add3(p, quat_rotate(q, b));
            }
            q = turn(q, Vec3::X, mul(mul(pitch, 0.523_598_85), 0.5));
            q = turn(q, Vec3::Y, mul(mul(lean, 0.785_398_24), 0.5));
            if let Some(b) = pivot {
                p = add3(p, quat_rotate(q, scale3(b, -1.0)));
            }
        }
        if tilt != 0.0 {
            q = turn(q, Vec3::X, mul(mul(tilt, 0.785_398_24), 0.5));
        }
        p = add3(p, scale3(self.ground.side, mul(self.size(), mul(self.smooth.lean.value, 45.0))));
        (p, q)
    }

    /// `air_orient` (`0x121AA0`) on the root's rotation (`+0x120`), op by
    /// op: the up taken from the rotation as the EE sums it (2(zx + wy),
    /// 2(zy − wx), 1 − 2(x² + y²)), the target the rotation turned by
    /// `quat_rotate_between` from that up onto `n`; given a direction (not
    /// the zero vector), the target turned about `n` by −atan2 of the
    /// direction in its frame (x over y), so its forward points along it.
    /// The turn left is target ⊗ q̄: its angle 2(π/2 − asin |w|) (w held
    /// within ±1), its axis the vector over sin(angle/2), flipped for a
    /// negative w; under 0.00001 rad the X axis. The root turns by
    /// min(`cap`, angle × `f`) × 0.016666668 about it (r ⊗ q), and
    /// `rider_sync_frame`.
    pub(super) fn air_orient_root(&mut self, n: Vec3, dir: Vec3, f: f32, cap: f32) {
        use crate::fpu::{asin, atan2, fadd, fsub, mul, quat_mul, quat_rotate_between, quat_unrotate, scale3, sin, sincos, vrecip};
        use std::f32::consts::FRAC_PI_2;
        let q = Vec4::from(self.frame_quat());
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let sq = fadd(mul(x, x), mul(y, y));
        let a = fsub(mul(z, y), mul(w, x));
        let b = fadd(mul(z, x), mul(w, y));
        let up = Vec3::new(fadd(b, b), fadd(a, a), fsub(1.0, fadd(sq, sq)));
        let mut target = quat_rotate_between(q, up, n);
        if dir != Vec3::ZERO {
            let l = quat_unrotate(target, dir);
            let (s, c) = sincos(mul(-atan2(l.x, l.y), 0.5));
            target = quat_mul(Vec4::new(mul(s, n.x), mul(s, n.y), mul(s, n.z), c), target);
        }
        let d = quat_mul(target, Vec4::new(-x, -y, -z, w));
        let (angle, half) = if 0.0 < d.w {
            let t = fsub(FRAC_PI_2, asin(d.w.min(1.0)));
            (fadd(t, t), 0.5)
        } else {
            let t = fsub(FRAC_PI_2, asin(-d.w.max(-1.0)));
            (fadd(t, t), -0.5)
        };
        let axis = if 0.000_01 <= angle { scale3(d.truncate(), vrecip(sin(mul(angle, half)))) } else { Vec3::X };
        let step = mul(cap.min(mul(angle, f)), 0.016_666_668);
        let (s, c) = sincos(mul(step, 0.5));
        let r = quat_mul(Vec4::new(mul(s, axis.x), mul(s, axis.y), mul(s, axis.z), c), q);
        self.sync_frame(Quat::from_vec4(r));
    }

    /// `rider_sync_frame` (`0x11E098`): the rotation normalised (a
    /// four-lane dot, `vrsqrt`, `vmulq`), then the frame from it, as the
    /// VU0 sums each entry: side (1 − 2y² − 2z², 2xy + 2zw, 2zx − 2yw),
    /// forward (2xy − 2zw, 1 − 2z² − 2x², 2yz + 2xw), up (2zx + 2yw,
    /// 2yz − 2xw, 1 − 2x² − 2y²), each product of 2q's lanes.
    pub fn sync_frame(&mut self, q: Quat) {
        let (q, heading, up) = sync_frame_of(q);
        (self.heading, self.up) = (heading, up);
        self.rot = Some((q, heading, up));
    }

    /// The root's rotation a frame was made from: of the rotations within
    /// `ulps` floats a lane of the one the axes make, the nearest (fewest
    /// floats in all) that `rider_sync_frame` turns into exactly that
    /// forward and up, as it leaves it (normalised). For a replay that has the frame but not the
    /// rotation (`replay`'s other riders): the step then turns the root the
    /// game turned, where the axes' own rotation sits a float off.
    pub fn root_of_frame(fwd: Vec3, up: Vec3, ulps: i32) -> Option<Quat> {
        let q0 = Vec4::from(Quat::from_mat3(&glam::Mat3::from_cols(fwd.cross(up), fwd, up)).normalize());
        let nudge = |v: f32, n: i32| f32::from_bits((v.to_bits() as i32).wrapping_add(if v < 0.0 { -n } else { n }) as u32);
        let r = -ulps..=ulps;
        let mut best: Option<(i32, Quat)> = None;
        for a in r.clone() {
            for b in r.clone() {
                for c in r.clone() {
                    for d in r.clone() {
                        let far = a.abs() + b.abs() + c.abs() + d.abs();
                        if best.is_some_and(|(f, _)| f <= far) {
                            continue;
                        }
                        let q = Quat::from_xyzw(nudge(q0.x, a), nudge(q0.y, b), nudge(q0.z, c), nudge(q0.w, d));
                        let (q, h, u) = sync_frame_of(q);
                        if h.to_array().map(f32::to_bits) == fwd.to_array().map(f32::to_bits) && u.to_array().map(f32::to_bits) == up.to_array().map(f32::to_bits) {
                            best = Some((far, q));
                        }
                    }
                }
            }
        }
        best.map(|(_, q)| q)
    }

    /// The game's board normal (`+0x390`) at a resync; on the snow the
    /// next ground step eases it on rather than starting it again.
    pub fn take_board_normal(&mut self, n: Vec3) {
        self.ground.board_normal = n;
        self.ground.board_normal_set = self.grounded && self.rail.is_none() && self.crash.is_none();
    }

    /// The model's size (`+0x140`, `rider_size` `0x14EFA8`): an outfit's,
    /// else its character's ([`SIZES`] × 0.01 in the EE's arithmetic).
    pub fn size(&self) -> f32 {
        self.outfit_size.unwrap_or_else(|| crate::fpu::mul(f32::from(SIZES.get(self.character).copied().unwrap_or(85)), 0.01))
    }

    /// The ground normal as the game's word holds it (`Rider+0x370`): on a
    /// rail (physics mode 4) the rail's up ([`Rails::normal`]), which the
    /// rail step sets and the catch leaves as the ground's; otherwise
    /// [`Board::normal`]. `rider_pose` raises the board along it.
    pub fn ground_normal(&self) -> Vec3 {
        if matches!(self.physics_mode(), crate::board::Mode::Rail) { self.rails.normal } else { self.normal }
    }

    /// Where the last pose put the board root in the world, if posed.
    pub fn posed_board_root(&self) -> Option<Vec3> {
        self.posed.bone_at.map(|(at, _)| at)
    }

    /// Where the board is drawn: the posed board root, or the lost board
    /// while it flies on its own (`Rider+0x150`), as the traces' `board`
    /// shows it (trace 13's crash at 7473: the column moves with the lost
    /// board's flight, at its velocity and through its bounces, apart from
    /// the rider).
    pub fn drawn_board_place(&self) -> Option<Vec3> {
        match self.lost_board {
            Some(l) => Some(l.pos),
            None => self.posed_board_root(),
        }
    }

    /// The frame `rider_pose` (`0x11EB98`) turns the model's root in, in
    /// the port's terms ([`crate::pose::RootFrame`]): the root's rotation
    /// (`+0x120`: the board's up, `+0x1C0`, with the heading square to it),
    /// turned round with the stance flag and across a rail, before and
    /// after the drawn spin and flip; `rider_lean`'s turns (`0x11FA10`: the
    /// lean and the pitch as the pose is made, `+0x1F0` and `+0x208`, each
    /// less twice the brake down to 0, and the handplant's tilt), taken from
    /// the game's root into that turned frame; and the lean's shift along
    /// the board's side in the ground's plane (`+0x3B0`, × 45 × the model's
    /// size × the lean).
    pub fn pose_frame(&self) -> crate::pose::RootFrame {
        self.pose_frame_with_tilt(self.smooth.stall_tilt.value)
    }

    pub(super) fn pose_frame_with_tilt(&self, tilt: f32) -> crate::pose::RootFrame {
        let heading = self.rail_model_heading();
        let drawn = crate::crash::Axes::drawn(heading, self.up, self.air.drawn[0], self.air.drawn[1], self.air.drawn_share);
        let rest = crate::crash::Axes::drawn(heading, self.up, 0.0, 0.0, 0.0);
        let turn = if self.stance() { -1.0 } else { 1.0 };
        let cols = |a: &crate::crash::Axes| Mat3::from_cols(a.side * turn, a.forward * turn, a.up);
        // The turn the game makes in the model's root bones instead: about
        // the up, from the board's frame to the turned one.
        let plain = crate::crash::Axes::drawn(self.heading, self.up, 0.0, 0.0, 0.0).forward;
        let turned = rest.forward * turn;
        let root_turn = plain.cross(turned).dot(rest.up).atan2(plain.dot(turned));
        let less = |v: f32| v.signum() * (v.abs() - 2.0 * self.smooth.brake.value.abs()).max(0.0);
        let (lean, stand) = crate::pose::tilts(less(self.smooth.lean.value), less(self.smooth.pitch.value), tilt);
        let z = Quat::from_rotation_z(root_turn);
        crate::pose::RootFrame {
            rest: cols(&rest),
            drawn: cols(&drawn),
            lean: (z.inverse() * lean * z).normalize(),
            stand: (z.inverse() * stand * z).normalize(),
            shift: self.ground.side * (crate::pose::LEAN_SHIFT * self.size() * self.smooth.lean.value),
            root_turn,
        }
    }

    /// `rider_lean` (`0x11FA10`) on the rider's root itself, then
    /// `rider_sync_frame`, as the rail's entry calls them (`0x13AD20`): the
    /// place takes the lean's shift and its turn about the board root (as
    /// the last pose left it), the frame the turn, the frame's up becoming
    /// the up the rail step turns from.
    /// In the game's arithmetic: `rider_lean` on the root (place `+0x110`,
    /// rotation `+0x120`, [`Board::lean_root`]) and `rider_sync_frame`.
    pub(super) fn fold_lean(&mut self) {
        let (p, q) = self.lean_root(self.pos, Vec4::from(self.frame_quat()), self.posed.bone);
        self.pos = p;
        self.sync_frame(Quat::from_vec4(q));
        self.normal = self.up;
    }

    pub(super) fn fold_lean_with_tilt(&mut self, tilt: f32) {
        let f = self.pose_frame_with_tilt(tilt);
        let p = self.posed.bone.unwrap_or(Vec3::ZERO);
        let (at, _) = crate::pose::leaned_root(f.rest, f.rest, f.lean, f.stand, p, Vec3::ZERO);
        self.pos += f.shift + at;
        let turn = Quat::from_mat3(&(f.rest * Mat3::from_quat(f.lean * f.stand) * f.rest.transpose())).normalize();
        self.heading = (turn * self.heading).normalize();
        self.up = (turn * self.up).normalize();
        self.normal = self.up;
    }

    /// `state_stall_input` (0x132A30): fold the current pose before
    /// clearing lean, pitch and plant tilt. The animation lean is kept.
    pub(crate) fn release_stall_lean(&mut self, tilt: f32) {
        self.fold_lean_with_tilt(tilt);
        (self.smooth.lean.value, self.smooth.lean.target, self.smooth.lean.rate) = (0.0, 0.0, 0.0);
        self.smooth.pitch = Smoothed::default();
    }

    /// The pose's board root (`crate::anim`, after each step): its place in
    /// the model (× the model's scale: X side, Y forward, Z up, before the
    /// stance's turn), and where `rider_pose` puts it in the world: a root
    /// bone, it takes the model's root ([`crate::pose::leaned_root`]), which
    /// the drawn rotation turned about the hips, then `rider_lean` about the
    /// board root itself, and shifted; then the chatter's raise along
    /// the ground's normal. With it, the drawn rider's up (`+0x180`). The
    /// game's model holds the bones the last pose left (`rider_pose`, after
    /// the physics), so the air's touchdown, the post-step's, meets the
    /// ground through that point and along that up (`air_contact`,
    /// `0x13A7B0`).
    pub fn pose_bone(&mut self, bone: Option<Vec3>) {
        self.posed.bone = bone;
        self.posed.at = self.pos;
        // In the game's arithmetic but across a rail's grind stance (3, 4:
        // the model's roots turned a quarter, `anim_turn_roots`), `model_fk`
        // (`0x30FF28`) placing the root bone: the leaned root's place + its
        // rotation applied to the bone's local place. The stance flag's
        // half turn of the roots (`anim_turn_roots` with (0, 0, ±1, 0))
        // takes the locals' x and y negated, exactly.
        // `bone` and the hips' pivot are as the blender left them, the
        // stance flag's half turn of the roots in them.
        if let Some(b) = bone.filter(|_| !matches!(self.grind_stance(), 3 | 4)) {
            use crate::fpu::{add3, quat_rotate, scale3};
            let (p, q) = self.pose_root(Some((b, self.posed.hips_pivot)));
            let raise = if self.smooth.align.value != 0.0 && 0.0 < self.ground_mode.raise { scale3(scale3(self.ground_normal(), self.ground_mode.raise), self.smooth.align.value) } else { Vec3::ZERO };
            self.posed.bone_at = Some((add3(add3(quat_rotate(q, b), p), raise), self.pose_up()));
            return;
        }
        let turned = |v: Vec3| if self.stance() { Vec3::new(-v.x, -v.y, v.z) } else { v };
        self.posed.bone_at = bone.map(|b| {
            let f = self.pose_frame();
            let b = turned(b);
            let (root, rot) = crate::pose::leaned_root(f.rest, f.drawn, f.lean, f.stand, b, turned(self.posed.hips_pivot));
            // The chatter's raise along the ground normal (`rider_pose`).
            let raise = self.ground_normal() * (self.ground_mode.raise.max(0.0) * self.smooth.align.value);
            (self.pos + f.shift + root + rot * b + raise, rot.z_axis)
        });
    }

    /// The sphere tree's centres now: as posed and moved with the rider
    /// (`rider_move`), or, with the root set from elsewhere since (a
    /// replay's resync), carried by the root's move.
    pub fn tree_now(&self) -> Option<[Vec3; 10]> {
        let tree = self.posed.tree?;
        Some(if self.posed.tree_at == self.pos { tree } else { tree.map(|c| c + (self.pos - self.posed.tree_at)) })
    }

    /// The pose as the game made it ([`crate::anim::Library::pose_exact`]):
    /// the sphere tree's centres (the bones of `spheres`), the hips, the
    /// board root (its local place × the scale and its place in the world),
    /// the drawn matrix (the leaned root), the model's frame and bones.
    pub fn take_pose(&mut self, e: &crate::anim::Exact, spheres: &[usize; 10], absorb: f32) {
        use crate::model::{BOARD_CHILD, BOARD_ROOT, BONES};
        let at = |i: usize| e.world[i].0.truncate();
        let rot = |i: usize| Quat::from_vec4(e.world[i].1);
        let tree = spheres.map(at);
        self.posed.tree = Some(tree);
        self.posed.tree_at = self.pos;
        self.posed.body = Some(tree.map(|c| c - self.pos));
        let hips_y = rot(0) * Vec3::Y;
        self.posed.hips_at = Some((at(0), hips_y));
        self.posed.child_at = Some((at(BOARD_CHILD), rot(BOARD_CHILD)));
        self.posed.hips = Some((at(0) - self.pos, hips_y));
        self.posed.board_rot = Some(rot(BOARD_ROOT));
        let (p, q) = e.root;
        (self.posed.model_rot, self.posed.model_at) = (Some(Quat::from_vec4(q)), Some(p));
        self.posed.drawn_up = Some(self.pose_up());
        let lift = crate::fpu::quat_rotate(q, Vec3::new(0.0, 0.0, absorb));
        let axes = Quat::from_mat3(&self.pose_frame().drawn).normalize();
        let hips = (e.locals.t[0].truncate(), Quat::from_vec4(e.locals.r[0]));
        self.crash_start.last_frame = Some(crate::pose::Frame { at: p - self.pos, rot: Quat::from_vec4(q), lift, scale: self.size(), hips, axes });
        let mut bones = crate::pose::Bones { bones: [(Vec3::ZERO, Quat::IDENTITY); crate::pose::BONES], board_child: (at(BOARD_CHILD) - self.pos, rot(BOARD_CHILD)) };
        for (i, slot) in bones.bones.iter_mut().enumerate().take(BONES.min(crate::pose::BONES)) {
            *slot = (at(i) - self.pos, rot(i));
        }
        self.posed.bones = Some(bones);
        self.posed.hips_pivot = e.hips_local;
        self.posed.bone = Some(e.board_local);
        self.posed.at = self.pos;
        self.posed.bone_at = Some((at(BOARD_ROOT), self.pose_up()));
    }

    /// The board bone's axes (`docs/code/rails.md`): X along the board, its
    /// nose (the frame's forward, the other way with the stance flag, and on
    /// a rail turned by the grind stance's root: +90° in 3, −90° in 4), Y its
    /// up, Z = X × Y across it. In the air the frame is turned by the drawn
    /// spin and flip.
    pub(super) fn board_axes(&self) -> (Vec3, Vec3, Vec3) {
        // The posed board bone's axes, as `rail_find` and the catch read
        // them (`Rider+0x8A0`); without a pose, the board's frame.
        if let Some(q) = self.posed.board_rot.filter(|_| self.posed.bone_at.is_some()) {
            return (q * Vec3::X, q * Vec3::Y, q * Vec3::Z);
        }
        let (spin, flip, share) = if self.grounded { (0.0, 0.0, 0.0) } else { (self.air.drawn[0], self.air.drawn[1], self.air.drawn_share) };
        let axes = crate::crash::Axes::drawn(self.heading, self.normal, spin, flip, share);
        let mut x = if self.stance() { -axes.forward } else { axes.forward };
        match self.rail.map(|g| g.stance) {
            Some(3) => x = Quat::from_axis_angle(axes.up, FRAC_PI_2) * x,
            Some(4) => x = Quat::from_axis_angle(axes.up, -FRAC_PI_2) * x,
            _ => {}
        }
        (x, axes.up, x.cross(axes.up))
    }

    /// The posed board bone's axes as `rail_find`, `rail_in_reach` and the
    /// catch make them from its rotation (x, y, z, w), by `mul.s`/`add.s`:
    /// X (1 − 2(y² + z²), 2(xy + wz), 2(xz − wy)), Y's z 2(yz + wx), Z
    /// (2(zx + wy), 2(zy − wx), 1 − 2(x² + y²)). None without a pose.
    pub(super) fn board_axes_ee(&self) -> Option<(Vec3, f32, Vec3)> {
        use crate::fpu::{fadd, fsub, mul};
        let q = self.posed.board_rot.filter(|_| self.posed.bone_at.is_some())?;
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let s = fadd(mul(y, y), mul(z, z));
        let a = fsub(mul(x, z), mul(w, y));
        let b = fadd(mul(x, y), mul(w, z));
        let xa = Vec3::new(fsub(1.0, fadd(s, s)), fadd(b, b), fadd(a, a));
        let c = fadd(mul(y, z), mul(w, x));
        let s = fadd(mul(x, x), mul(y, y));
        let e = fsub(mul(z, y), mul(w, x));
        let f = fadd(mul(z, x), mul(w, y));
        Some((xa, fadd(c, c), Vec3::new(fadd(f, f), fadd(e, e), fsub(1.0, fadd(s, s)))))
    }

    /// The frame's side and forward (`+0x1A0`, `+0x1B0`) as the last
    /// `rider_sync_frame` left them, while the frame is still the one that
    /// gave; else the forward as [`Board::frame_forward`] makes it and the
    /// side from it.
    pub fn frame_axes(&self) -> (Vec3, Vec3) {
        match self.rot {
            Some((_, h, u)) if h == self.heading && u == self.up => (self.frame_side(), h),
            _ => {
                let f = self.frame_forward();
                (f.cross(self.up), f)
            }
        }
    }

    /// The frame's side (`+0x1A0`) as `rider_sync_frame` (`0x11E098`) makes
    /// it from the root's rotation: (1 − 2y² − 2z², 2xy + 2zw, 2zx − 2yw),
    /// each product of 2q's lanes, summed by the VU0.
    pub fn frame_side(&self) -> Vec3 {
        use crate::fpu::{add, mul, sub};
        let v = Vec4::from(self.frame_quat());
        let (x, y, z, w) = (v.x, v.y, v.z, v.w);
        let (x2, y2, z2) = (add(x, x), add(y, y), add(z, z));
        Vec3::new(sub(sub(1.0, mul(y2, y)), mul(z2, z)), add(mul(x, y2), mul(z2, w)), sub(mul(z, x2), mul(y2, w)))
    }

    /// The root turned half round about the frame's up (`rail_face`): the
    /// rotation (up, 0) ⊗ q in the VU0's order, `rider_sync_frame`, then
    /// `rider_switch_stance`.
    pub(super) fn half_turn(&mut self) {
        let up = self.up;
        let q = crate::fpu::quat_mul(Vec4::new(up.x, up.y, up.z, 0.0), Vec4::from(self.frame_quat()));
        self.sync_frame(Quat::from_vec4(q));
        self.switch_stance();
    }

    /// The heading the model faces by: on a rail across it (grind stances
    /// 3 and 4) the frame faces along the rail and the model's root is
    /// turned back a quarter, +90° or −90° about the up (`rail_face`), so
    /// the board stays across; otherwise the board's.
    /// A hit's height (`rider_hit_wall`): along the drawn model's up above
    /// its place (`+0x180`, `+0x190`, the last pose's); without a pose,
    /// along the board's up above `from`.
    pub fn hit_height(&self, point: Vec3, from: Vec3) -> f32 {
        match (self.posed.model_at, self.posed.model_rot) {
            (Some(at), Some(q)) => (point - at).dot(q * Vec3::Z),
            _ => (point - from).dot(self.up),
        }
    }

    /// The heading turned across a rail as grind stance `stance` turns the
    /// model (3 a quarter turn left, 4 right, others none).
    pub(super) fn model_heading_in(&self, stance: u8) -> Vec3 {
        let turn = match stance {
            3 => FRAC_PI_2,
            4 => -FRAC_PI_2,
            _ => return self.heading,
        };
        Quat::from_axis_angle(self.up, turn) * self.heading
    }

    /// The model's forward in the world before its drawn turns: the rail's
    /// model heading square to the frame's up, turned round with the stance
    /// flag (across the rail in grind stances 3 and 4).
    pub fn model_forward(&self) -> Vec3 {
        let h = self.rail_model_heading();
        let f = (h - self.up * h.dot(self.up)).normalize_or(h);
        if self.stance() { -f } else { f }
    }

    /// The frame's forward (`Rider+0x1B0`): the heading square to the
    /// frame's up. On the ground the port keeps the heading in the ground's
    /// plane, the frame's forward laid flat on it (the ground step's
    /// `flatten`, the replay's seat), while the game's frame pitches with
    /// its up: the forward is the heading moved along the ground's normal
    /// until square to the up, the flattening undone (moved along the up
    /// instead it turned up to a degree off the game's on a side slope,
    /// trace 13's rider 3 at 1915). Elsewhere the heading moved along the
    /// up. On a rail it lies along the rail
    /// in every grind stance (`rail_face` turns the frame a quarter from a
    /// board across it, the model's root turned back). What the glances,
    /// the AI's rows and `rider_bounds`' box take it from (the bearing as
    /// atan2 of its y and x).
    pub fn frame_forward(&self) -> Vec3 {
        let h = self.heading;
        let along_n = self.normal.dot(self.up);
        if self.grounded && self.rail.is_none() && along_n > 0.01 {
            return (h - self.normal * (h.dot(self.up) / along_n)).normalize_or(h);
        }
        (h - self.up * h.dot(self.up)).normalize_or(h)
    }

    /// The posed board bone's place (`Rider+0x8A0`, which `rail_find`
    /// searches from), the board's position without a pose.
    pub(super) fn board_place(&self) -> Vec3 {
        self.posed.bone_at.map_or(self.pos, |(at, _)| at)
    }

    /// `rider_move` (`0x106538`): the root moved by `d`, and with it the
    /// sphere tree (the port's spheres are offsets from it) and the box the
    /// near set is next gathered in (`+0x400`, `+0x410`, [`Contacts::bounds`]).
    /// Every push of the post-step moves the rider by it: the touchdown,
    /// the air's, the ground's, the rail's and the tumble's body, the
    /// instance push, the rail post and the riders' contact.
    pub(crate) fn rider_move(&mut self, d: Vec3) {
        self.pos = crate::fpu::add3(self.pos, d);
        if let Some(tree) = &mut self.posed.tree {
            tree.iter_mut().for_each(|c| *c = crate::fpu::add3(*c, d));
            self.posed.tree_at = crate::fpu::add3(self.posed.tree_at, d);
        }
        self.contacts.bounds = (self.contacts.bounds.0 + d, self.contacts.bounds.1 + d);
    }
}
