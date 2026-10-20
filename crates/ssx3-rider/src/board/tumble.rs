//! A crash (`rider_crash`) and physics mode 2, the tumble
//! (`docs/code/crash.md`): the frame's move, the tumble's steps and
//! post-steps, the lost board.

use super::*;

/// The board flying off on its own (`Rider+0x150` set): its transform
/// (`+0x130`, `+0x140`: the board bone's place and rotation) and the
/// tumble object's velocity and spin (`+0x10`, `+0x20`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LostBoard {
    pub pos: Vec3,
    pub rot: Quat,
    pub vel: Vec3,
    pub spin: Vec3,
}

impl LostBoard {
    /// `phys_lost_board_fly` (`0x136F30`): on by the velocity, which then
    /// gains (−0.2 vx, −0.2 vy, −1,800) a second, held to 3,333 cm/s; the
    /// spin slows by half a second and turns the rotation (q += ½ ω ⊗ q dt,
    /// renormalised).
    ///
    /// In the game's arithmetic (`0x136F30`): `dt` the step × 0.016666668;
    /// the place and velocity by `vmulx`/`vadd`, the drag by `mul.s`, the
    /// cap by `vsqrt` and `div.s`; the spin × (1 − dt × 0.5); the rotation
    /// gains ((ω q.w) × 0.5 + (ω × q) × 0.5, (−0.5 ω.x q.x − 0.5 ω.y q.y) −
    /// 0.5 ω.z q.z) × dt lane by lane by `add.s`, then `vrsqrt`.
    fn fly(&mut self, dt: f32) {
        use crate::fpu::{add, add3, cross3, fadd, fdiv, fsub, mul, scale3, vlen, vrsqrt};
        self.pos = add3(self.pos, scale3(self.vel, dt));
        let drag = Vec3::new(mul(self.vel.x, -0.2), mul(self.vel.y, -0.2), -1800.0);
        self.vel = add3(self.vel, scale3(drag, dt));
        let s = vlen(self.vel);
        if 3333.3335 < s {
            self.vel = scale3(self.vel, fdiv(3333.3335, s));
        }
        self.spin = scale3(self.spin, fsub(1.0, mul(dt, 0.5)));
        let (w, q) = (self.spin, glam::Vec4::from(self.rot));
        let c = cross3(w, q.truncate());
        let lane = |k: usize| add(mul(mul(w[k], q.w), 0.5), mul(c[k], 0.5));
        let dw = add(add(mul(-0.5, mul(q.x, w.x)), mul(-0.5, mul(q.y, w.y))), mul(-0.5, mul(q.z, w.z)));
        let d = glam::Vec4::new(lane(0), lane(1), lane(2), dw);
        let r = glam::Vec4::new(fadd(q.x, mul(d.x, dt)), fadd(q.y, mul(d.y, dt)), fadd(q.z, mul(d.z, dt)), fadd(q.w, mul(d.w, dt)));
        let l = add(add(add(mul(r.x, r.x), mul(r.y, r.y)), mul(r.z, r.z)), mul(r.w, r.w));
        let k = vrsqrt(l);
        self.rot = Quat::from_xyzw(mul(r.x, k), mul(r.y, k), mul(r.z, k), mul(r.w, k));
    }

    /// `lost_board_spheres` (`0x137550`): four spheres along the board's X
    /// at 70, 30, −30 and −70 cm × the model's `size`, 20 cm each
    /// (`0x457E20`). Their box is the one the rider's visibility test takes
    /// for the board (`ssx3_fx::view`).
    pub fn spheres(&self, size: f32) -> [(Vec3, f32); 4] {
        let x = self.rot * Vec3::X * size;
        [70.0, 30.0, -30.0, -70.0].map(|d| (self.pos + x * d, 20.0))
    }
}

impl Board {
    /// The tumble's turn toward the landing (`phys_tumble_air`, `0x137750`):
    /// `air_orient` on the root ([`Board::air_orient_root`]) onto the
    /// predictor's normal and direction (`+0x10`, `+0x20`), at most the
    /// time scale × 6.63 rad/s (`mul.s`), whatever the surface.
    pub(super) fn tumble_orient(&mut self) {
        let p = &self.landing.predictor;
        if !matches!(p.status, 1 | 3) {
            return;
        }
        let (n, d) = (p.normal, p.dir);
        self.air_orient_root(n, d, self.landing_fraction(), crate::fpu::mul(self.time_scale, 6.632_251_7));
    }

    /// The tumble on the ground stops below 50 cm/s once its contacts are
    /// done (`tumble_ground_post`, `0x138640`).
    pub(super) fn tumble_stop(&mut self) {
        if std::mem::take(&mut self.tumble_mode.stop) && self.vel.length() < 50.0 {
            self.vel = Vec3::ZERO;
        }
    }

    /// Advances `dt` seconds.
    /// Crashes with the game's anim `anim` (`0x10EB30`): off any rail, the
    /// lean, crouch, brake, boost and ground spin let go.
    /// `rider_crash`'s move of the rider's frame (`0x10EB30`): with the
    /// hips as the last pose had them (H, without the absorption's lift)
    /// and the crash anim's first frame's (S, in the model), the rider's
    /// frame becomes H ∘ S⁻¹, so the crash anim starts with its hips where
    /// they were; the lean is in it (`rider_lean` on the root first), the
    /// drawn turns none. The transform that keeps what plays where it was
    /// (`anim_transform_roots`), in the model's units.
    pub fn move_for_crash(&mut self, s: (Vec3, Quat)) -> Option<crate::anim::Root> {
        let root = self.crash_start.root.take();
        self.move_for_crash_root(s, root)
    }

    /// [`Board::move_for_crash`] off a rail, op by op in the VU0's
    /// arithmetic (`0x10EDD4`–`0x10F168`): S's inverse (q̄_S, −(q̄_S · t_S));
    /// q_D = q_H ⊗ q̄_S and t_D = q_H · S⁻¹.t + t_H, with H the hips' local
    /// transform (its place × the model's scale lanes; turned round by the
    /// stance flag's half turn of the roots, x and y negated and
    /// (0, 0, 1, 0) ⊗ q); the root (`root`, as `rider_crash` left it after
    /// `rider_lean`, else the frame as it stands) becomes (root.p + q · t_D,
    /// q ⊗ q_D), then `rider_sync_frame`; what plays takes
    /// (−(q̄_D · t_D), q̄_D) (`anim_transform_roots`).
    pub(super) fn move_for_crash_root(&mut self, s: (Vec3, Quat), root: Option<(Vec3, Vec4)>) -> Option<crate::anim::Root> {
        use crate::fpu::{add3, quat_mul, quat_rotate, scale3};
        let f = self.crash_start.last_frame?;
        let (p0, q0) = root.unwrap_or((self.pos, Vec4::from(self.frame_quat())));
        let conj = |q: Vec4| Vec4::new(-q.x, -q.y, -q.z, q.w);
        let s_inv = conj(Vec4::from(s.1));
        let s_inv_t = scale3(quat_rotate(s_inv, s.0), -1.0);
        // H as the blender left it (the stance flag's half turn of the
        // roots in it), its place × the scale's lanes.
        let (ht, hq) = (f.hips.0, Vec4::from(f.hips.1));
        let (q_d, t_d) = (quat_mul(hq, s_inv), add3(quat_rotate(hq, s_inv_t), Vec3::new(crate::fpu::mul(ht.x, f.scale), crate::fpu::mul(ht.y, f.scale), crate::fpu::mul(ht.z, f.scale))));
        let rot = quat_mul(q0, q_d);
        let pos = add3(quat_rotate(q0, t_d), p0);
        // What plays takes D⁻¹ (`anim_transform_roots`).
        let d_inv = conj(q_d);
        let keep = crate::anim::Root { offset: scale3(quat_rotate(d_inv, t_d), -1.0), rot: Quat::from_vec4(d_inv) };
        self.posed.at += pos - self.pos;
        // `rider_crash` sets the root (`+0x110`) itself, not by
        // `rider_move`: the sphere tree stays where the pose put it.
        if let Some(tree) = self.tree_now() {
            self.posed.tree = Some(tree);
        }
        self.pos = pos;
        self.posed.tree_at = pos;
        // H and S both hold the stance flag's half turn of the roots
        // (`anim_pose_once` plays the crash anim as the controller has it),
        // so D turns the frame round with the flag as the port's heading
        // is.
        self.sync_frame(Quat::from_vec4(rot));
        if !self.grounded {
            self.normal = self.up;
            self.predict();
        }
        (self.air.drawn, self.air.drawn_share) = ([0.0; 2], 0.0);
        Some(keep)
    }

    /// `rider_hit_wall` (`0x105D98`), in tumble mode: retain the rider's
    /// velocity after collision response for the crash state's next step.
    /// Object contact handles the airborne predictor restart separately.
    pub(crate) fn record_tumble_hit(&mut self) {
        if self.reset.is_none() && let Some(c) = &mut self.crash {
            c.record_hit(self.vel);
        }
    }

    pub fn start_crash(&mut self, anim: u16) {
        // `rider_crash` clears `Rider+0x330` (`0x10EDAC`).
        self.air.press = 0;
        // The crash state's entry (`state_crash_enter`, `0x12CA30`): a
        // category 0x16 crash (0x169) sends the board off at once with the
        // rider's velocity and no spin, from its bone as the last pose had
        // it (the leg IK's weight 0).
        if crate::crash::clip(anim).is_some_and(|c| c.category == 0x16)
            && let Some(at) = self.board_world()
        {
            self.launch_board(self.vel, Vec3::ZERO, at);
            self.posed.ik_weight = 0.0;
        }
        // `rider_crash` first leaves the state (`0x11FEC8(rider, 0xD)`):
        // from the air's, its rotation into the frame (`state_air_exit`).
        // (Not again after the touchdown's own exit: state 0xD has none.)
        if self.physics_mode() == crate::board::Mode::Air && !self.fall.falling && !self.states.crouch_air && !self.air.exited {
            self.air_exit();
        }
        // Across a rail (grind stance 3, 4) the root turns back a quarter
        // about the frame's up, what plays with it, and the controller's
        // root is none again (`0x10EBE8`–`0x10ED54`, as `rail_off_stance`
        // on the snow); the stance is 0.
        let stance = self.grind_stance();
        let stance = if matches!(stance, 3 | 4) {
            self.rail_off_roots(stance, true);
            0
        } else {
            stance
        };
        // Then `rider_lean` on the root itself, about the board root bone's
        // local place × the scale as the last blend left it (turned round
        // with the stance flag, as the roots are), and `rider_sync_frame`,
        // before the lean and the rest are cleared.
        let pivot = self.posed.bone;
        let (p, q) = self.lean_root(self.pos, Vec4::from(self.frame_quat()), pivot);
        self.crash_start.root = Some((p, Vec4::from(sync_frame_of(Quat::from_vec4(q)).0)));
        // `tumble_enter` (`0x136C40`) by the mode the crash came from.
        let from_ground = self.physics_mode() == crate::board::Mode::Ground;
        self.crash_start.pending = Some(stance);
        self.leave_rail();
        (self.rails.off, self.rails.grind_kept) = (None, 0);
        (self.fight, self.anim.wobble) = (None, None);
        self.crash = Some(Crash::at_rate(anim, self.anim.rate));
        // `rider_crash` zeroes the lean's record (`+0x1F0`–`+0x1F8`; not
        // the riding anim's lean beside it, `+0x1FC`–`+0x204`, which goes on
        // toward its aim, so the riding blend fading under the crash anim
        // follows it), the pitch's (`+0x208`–`+0x210`), the stall's tilt
        // (`+0x250`–`+0x258`) and the board press (`+0x330`); the crouch
        // and the brake go on as they were (`0x10ED7C`–`0x10EDAC`).
        (self.smooth.lean.value, self.smooth.lean.target, self.smooth.lean.rate) = (0.0, 0.0, 0.0);
        self.smooth.pitch = Smoothed::default();
        self.smooth.stall_tilt = Smoothed::default();
        self.press = 0;
        (self.boosts.boost, self.charge, self.ground_spin, self.anim.skate) = (0.0, 0.0, 0.0, None);
        (self.anim.landing_clip, self.states.crouch_air, self.fall.falling, self.fall.wait) = (None, false, false, 0);
        // `state_crash_enter`: the boost timers (`+0x2E8`, `+0x2EC`) cleared.
        (self.boosts.speed_boost, self.boosts.trick_boost) = (0.0, 0.0);
        // From the ground's mode on the ground, the velocity's part along
        // the normal taken away; from any other in the air, the flight
        // predicted (again from where the crash's move puts the rider).
        if from_ground {
            // By the VU0 (`0x136CF8`–`0x136D3C`).
            use crate::fpu::{dot3, scale3, sub3};
            self.vel = sub3(self.vel, scale3(self.normal, dot3(self.vel, self.normal)));
        } else {
            self.grounded = false;
            self.normal = self.up;
            self.predict();
        }
    }

    /// The tumble (physics mode 2, `0x136E98`). On the ground
    /// (`0x137D18`): gravity of 1,800 cm/s² and a drag on the speed along
    /// the ground of (3 × the surface's friction at that speed + 1.5) × the
    /// ground's flatness (n.z + 0.3 within 0–1) per second, at most all of it
    /// in a step; a sliding tumble below 1,111 cm/s drags toward 40/s as it
    /// slows ((1 − 0.0009 × speed)⁴ of the way). The position takes the old
    /// velocity; the speed is held to 3,333 cm/s; the body turns toward its
    /// travel. Then the ground probe ([`Board::tumble_probe`], onto the
    /// curved patch) and the height above it (`+0x454`): below the ground
    /// by more than the
    /// surface's spring length (× 0.85) the board is put back to it, the speed
    /// into the ground taken away; less, a spring of 2,700 cm/s² at that depth
    /// pushes it out; more than 10 cm above, it's in the air. In the air
    /// (`0x137750`) it flies as a jump does, and its body's turn slows by 1.5/s.
    pub(super) fn tumble(&mut self, crash: &mut Crash, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        let mut ev = Events::default();
        // First the lost board's flight (`phys_lost_board_fly`).
        if let Some(b) = &mut self.lost_board {
            b.fly(crate::fpu::mul(self.time_scale, 0.016_666_668));
        }
        if self.grounded {
            // Op by op in the game's arithmetic (`0x137D18`–`0x1381CC`).
            use crate::fpu::{add3, curve, dot3, fadd, fdiv, fsub, mul, scale3, sub3, vlen, vrsqrt};
            let n = self.normal;
            let su = surface::surface(self.ground.surface);
            let v = self.vel;
            let s = crash.spin;
            if 0.001 < s {
                crash.spin = fadd(s, mul(mul(fsub(mul(vlen(v), 0.0125), s), 5.0), dt));
            }
            // The friction takes the velocity relative to the ground's
            // (`+0x3D0`) in the ground plane.
            let rel = sub3(v, self.ground.vel);
            let planar = sub3(rel, scale3(n, dot3(rel, n)));
            let sp = vlen(planar);
            let mut k = fadd(mul(curve(&su.friction.0, mul(sp, 0.036)), 3.0), 1.5);
            // Without the board (`+0x150`) or in a sliding tumble.
            if sp < 1111.1111 && (crash.brakes() || self.lost_board.is_some()) {
                let a = fsub(1.0, mul(sp, 0.000_900_000_04));
                let a = mul(a, a);
                let a = mul(a, a);
                k = fadd(mul(a, 40.0), mul(fsub(1.0, a), k));
            }
            let flat = fadd(n.z, 0.3);
            let flat = if 0.0 <= flat { flat.min(1.0) } else { 0.0 };
            let most = fdiv(1.0, dt);
            let k = mul(k, flat);
            let k = if most < k { most } else { k };
            // (0, 0, 1) × −1,800 + the planar velocity × −k.
            let acc = add3(Vec3::new(-0.0, -0.0, -1800.0), scale3(planar, -k));
            self.pos = add3(self.pos, scale3(v, dt));
            self.vel = add3(v, scale3(acc, dt));
            let speed = vlen(self.vel);
            if 3333.3335 < speed {
                self.vel = scale3(self.vel, fdiv(3333.3335, speed));
            }
            // `air_orient` of the rider's frame (its own up, not the
            // ground's) onto the ground's normal and toward the travel (the
            // forward + 0.0036 × the velocity, `vrsqrt`), at min(2 × the
            // angle, 6.63) rad/s × the time scale.
            let aim = add3(self.heading, scale3(self.vel, 0.003_600_000_2));
            let aim = scale3(aim, vrsqrt(dot3(aim, aim)));
            self.air_orient_root(n, aim, fadd(self.time_scale, self.time_scale), mul(self.time_scale, 6.632_251_7));
            let target = self.pos;
            // The probe (`tumble_probe`) along the ground's normal as it was.
            match self.tumble_probe(world, n) {
                None => self.grounded = false,
                Some(hit) => {
                    let m = hit.outward;
                    // The surface's second spring length × the model's
                    // scale (record float 6 × `+0x140`).
                    let depth = mul(self.size(), su.spring[1]);
                    let d = dot3(sub3(target, hit.point), m);
                    // The height (`+0x454`), before the depth's correction:
                    // what the ground step's spring reads when the get-up
                    // hands over to riding.
                    self.ground_mode.height = d;
                    self.normal = m;
                    self.ground.surface = world.tris[hit.tri as usize].surface;
                    self.ground.point = hit.point;
                    // The ground's velocity, the hit's object's motion
                    // (`tumble_probe` asks its `+0x154`).
                    let ground = world.motion(hit.tri, hit.copy, hit.point);
                    self.ground.vel = ground;
                    self.ground.location = world.tris[hit.tri as usize].location;
                    let flags = world.patch_flags(hit.tri);
                    if flags != 0xFFFF {
                        self.ground.flags = flags;
                    }
                    ev.reset_ground = self.ground.flags & 2 != 0;
                    // Under the ground the tumble asks a puff at the hit
                    // (`0x138454`): put back to it, of the ground's own
                    // speed (the hit's `+0x20`); within the spring, of the
                    // rider's speed.
                    if d < -depth {
                        let strength = vlen(ground);
                        let vn = dot3(self.vel, m);
                        if vn < 0.0 {
                            self.vel = sub3(self.vel, scale3(m, vn));
                        }
                        self.pos = sub3(self.pos, scale3(m, fadd(d, depth)));
                        self.outbox.puffs.push(PuffAsk { strength, place: hit.point, normal: m });
                    } else if d < 0.0 {
                        self.outbox.puffs.push(PuffAsk { strength: vlen(self.vel), place: hit.point, normal: m });
                        let push = mul(dt, fsub(fdiv(mul(d, -2700.0), depth), dot3(self.vel, m)));
                        self.vel = add3(self.vel, scale3(m, push));
                    } else if d > 10.0 {
                        let vn = dot3(self.vel, m);
                        if vn < 0.0 {
                            self.vel = sub3(self.vel, scale3(m, vn));
                        }
                        self.grounded = false;
                    }
                }
            }
            // Off the ground, the flight predicted.
            if !self.grounded {
                self.predict();
            }
            // The step ends with `rider_sync_frame` (`0x138610`).
            self.sync_frame(self.frame_quat());
        } else {
            // The flight (`phys_tumble_air`): the landing searched on and
            // turned toward, as a jump's; the body's turn slows by 1.5/s.
            // The port's air normal is the rider's frame (the game's
            // `+0x370` keeps the touchdown's; nothing compared reads it).
            self.normal = self.up;
            // The place and velocity the predictor's flight's
            // (`air_predictor_step`).
            let (start, moved) = (self.pos, self.vel);
            let (place, vel) = self.landing.predictor.step(dt, world, t, start, moved);
            self.vel = vel;
            self.sync_prediction();
            self.pos = place;
            self.tumble_orient();
            // The spin × (1 − dt × 1.5) (`mul.s`, `sub.s`), then
            // `rider_sync_frame`.
            crash.spin = crate::fpu::mul(crash.spin, crate::fpu::fsub(1.0, crate::fpu::mul(dt, 1.5)));
            self.sync_frame(self.frame_quat());
            self.normal = self.up;
        }
        // The body against the world comes in the post-step, after the
        // tick's pose (`tumble_post`).
        self.tumble_mode.post = Some(dt);
        self.tumble_mode.air = !self.grounded;
        ev
    }

    /// The board's bone the crash reads (`board_childg`, `Rider+0x8A4`:
    /// `state_crash_enter` and `crash_phase_anim`), its place and rotation
    /// in the world as the last pose had them.
    pub(super) fn board_world(&self) -> Option<(Vec3, Quat)> {
        self.posed.child_at
    }

    /// `lost_board_launch` (`0x136D40`): the board off on its own at its
    /// bone's transform, with a velocity and spin; the velocity's part
    /// along the ground normal taken away when the tumble object was on the
    /// ground.
    pub(super) fn launch_board(&mut self, vel: Vec3, spin: Vec3, at: (Vec3, Quat)) {
        use crate::fpu::{dot3, scale3, sub3};
        let vel = if self.tumble_mode.air { vel } else { sub3(vel, scale3(self.normal, dot3(self.normal, vel))) };
        self.lost_board = Some(LostBoard { pos: at.0, rot: at.1, vel, spin });
    }

    /// `lost_board_collide` (`0x137138`, first in the tumble's post-step):
    /// the board's four spheres (`lost_board_spheres`, `0x137550`: along
    /// its X at ±70 and ±30 cm × the model's size, 20 cm each, bound 90 ×
    /// the size) against the world (`world_query_pick`, no near set: its
    /// query's human flag is clear whoever rides, `li a2, 1` at
    /// `0x137180`, so the patches' coarse grid and the shallowest hit,
    /// [`CollisionWorld::world_body_contact`]). On a hit it moves out by 1.1 × the
    /// depth; coming in faster than 555.6 cm/s or on a face steeper than
    /// n.z 0.8 it bounces (v gains n × (the speed in + max(half of it,
    /// 27.8))), its spin × 0.85, and below 4π rad/s kicked at random (an
    /// elevation in ±π/2, a heading in ±π and 45–180°/s, three draws);
    /// otherwise it stops dead.
    pub fn lost_board_collide(&mut self, world: &CollisionWorld, rand: &mut crate::rand::Rand) {
        let Some(mut b) = self.lost_board else { return };
        let size = self.size();
        let spheres = b.spheres(size);
        let Some(c) = world.world_body_contact(&spheres, (b.pos, 90.0 * size), Vec3::ZERO, false) else { return };
        let n = c.normal;
        b.pos += n * (c.depth * 1.1);
        let into = -n.dot(b.vel);
        // The hit's object is told (its `+0x15C`): the bounce's change of
        // velocity × the tick rate × −0.05, or the velocity it stops dead
        // from × the tick rate × 0.05.
        let mut tell = |force: Vec3| {
            if let Some(source) = world.source(c.tri) {
                self.outbox.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Part(source), point: c.point, force });
            }
        };
        if into >= 555.55554 || n.z < 0.8 {
            let dv = n * (into + (into * 0.5).max(27.777779));
            b.vel += dv;
            tell(dv * (60.0 * -0.05));
            b.spin *= 0.85;
            if b.spin.length() < 12.566372 {
                let up = rand.range(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
                let round = rand.range(-PI, PI);
                let rate = rand.range(45.0, 180.0) * 0.017453294;
                b.spin += Vec3::new(up.cos() * round.sin(), up.cos() * round.cos(), up.sin()) * rate;
            }
        } else {
            tell(b.vel * (60.0 * 0.05));
            (b.vel, b.spin) = (Vec3::ZERO, Vec3::ZERO);
        }
        self.lost_board = Some(b);
    }

    /// `tumble_post` (`0x136EE0`), after the tick's pose: the body against
    /// the world on the ground (`tumble_ground_post`) or in the air
    /// (`tumble_air_post`, an impact for the crash state when it lands).
    pub(super) fn tumble_post_step(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32) {
        if self.grounded {
            self.tumble_ground_post(world, t);
        } else {
            let before = self.vel;
            if self.tumble_air_post(world, t)
                && let Some(c) = &mut self.crash
            {
                c.impact = Some(before);
            }
        }
        if self.grounded {
            self.air_time = 0.0;
            self.ground_time = crate::fpu::add(self.ground_time, dt);
        } else {
            self.air_time = crate::fpu::add(self.air_time, dt);
            self.ground_time = 0.0;
        }
    }

    /// The tumble's body on the ground (`tumble_ground_post`, `0x138640`):
    /// the sphere tree against the near set, floors within 0.8 of the
    /// ground's normal left out, the patches' coarse grid and the
    /// shallowest hit for every rider; a hit pointing into the ground is
    /// taken square to it (straight down, nothing); out by 1.1 × the depth,
    /// and coming in (or still) the velocity gains n × (the speed in +
    /// clamp(half of it, 27.8, 555.6)). Below 50 cm/s the velocity stops,
    /// after the contacts that follow (`rider_bounds`,
    /// `rider_instance_contact`, `rider_contact`: [`Board::post_step`]).
    pub(super) fn tumble_ground_post(&mut self, world: &CollisionWorld, t: &Tuning) {
        let (spheres, bound) = crate::object::spheres(self, t);
        // Its query is made with 1 (`li a2, 1` at `0x138644`), whoever
        // rides: the human flag clear, as the AI riders' body queries.
        if let Some(c) = world.near_body_contact(&self.contacts.near, &mut self.contacts.body_cache, &spheres, bound, self.normal, false) {
            let g = self.normal;
            let along = c.normal.dot(g);
            if along > -0.9999 {
                let n = if along < 0.0 { (c.normal - g * along).normalize_or(c.normal) } else { c.normal };
                self.rider_move(n * (c.depth * 1.1));
                // Into it as it moves (its `+0x154` asked).
                let into = -n.dot(self.vel - world.motion(c.tri, c.copy, c.point));
                if into >= 0.0 {
                    self.vel += n * (into + (into * 0.5).clamp(27.777_78, 555.555_54));
                }
            }
        }
        self.tumble_mode.stop = true;
    }

    /// `tumble_probe` (`0x138960`), the tumble's ground probe on the ground
    /// (along the ground's normal) and at a hit in the air (along the hit's):
    /// a segment from 200 cm behind the root to 200 cm before it along
    /// `dir`, type 2, onto the curved patch, its hit by `world_segment_pick`
    /// (the fraction nearest 0.575, the flat triangle's, then an instance's
    /// over a patch's and the lower id). A hit's patch, or none, becomes
    /// the ground the effects sample (`+0x430`, `+0xAAC`, `+0xAB0`:
    /// [`Ground::patch`]); with no hit it stays.
    pub(super) fn tumble_probe(&mut self, world: &CollisionWorld, dir: Vec3) -> Option<crate::collide::Hit> {
        // The ends in VU0's arithmetic (`0x1389A0`–`0x1389FC`): the root ∓
        // dir × 200; the query's segment their difference (`0x32DBC8`).
        use crate::fpu::{add3, scale3, sub3};
        let mut hits = Vec::new();
        let from = sub3(self.pos, scale3(dir, 200.0));
        let to = add3(self.pos, scale3(dir, 200.0));
        let seg = sub3(to, from);
        world.near_segment_hits_along(&self.contacts.near, &mut self.contacts.segment_cache, from, dir, 400.0, seg, &mut hits);
        let hit = hits.into_iter().min_by(|a, b| (a.t / 400.0 - 0.575).abs().total_cmp(&(b.t / 400.0 - 0.575).abs()).then(world.pick_rank(a.tri).cmp(&world.pick_rank(b.tri))))?;
        self.ground.patch = world.patch_hit(&hit, from, seg).map(|(id, u, v, _)| (id, u, v));
        Some(hit)
    }

    /// The tumble's body in the air (`tumble_air_post`, `0x137860`): the
    /// sphere tree against the world (the human player's deepest hit, an AI
    /// rider's shallowest); on a hit, the probe (`tumble_probe`,
    /// `0x138960`: a segment from 200 cm behind the root to 200 cm before
    /// it along the hit's normal, onto the curved patch, the hit nearest
    /// 0.575 of the way) finding ground at 0.4 of the way or more, the
    /// rider moving into it with its root within 10 cm of it: the
    /// touchdown, the speed into the ground taken away and the root lifted
    /// on to it (true). Otherwise out by 1.1 × the depth, and with no
    /// ground found or ground steep to the hit (the two normals' dot under
    /// 0.9) the speed into the hit goes; the flight is predicted again.
    pub(super) fn tumble_air_post(&mut self, world: &CollisionWorld, t: &Tuning) -> bool {
        let (spheres, bound) = crate::object::spheres(self, t);
        let Some(c) = world.near_body_contact(&self.contacts.near, &mut self.contacts.body_cache, &spheres, bound, Vec3::ZERO, self.human) else { return false };
        let nh = c.normal;
        let ground = self.tumble_probe(world, nh);
        if let Some(g) = ground {
            let flags = world.patch_flags(g.tri);
            if flags != 0xFFFF {
                self.ground.flags = flags;
            }
            // In the VU0's arithmetic (`0x137918`–`0x137B98`): the speed
            // into the ground and the height by `vmul` dots; the velocity
            // + n × −into (`vmulx`, `vadd`); under the snow, lifted by
            // n × −h (`rider_move`). The frame stays as it was.
            use crate::fpu::{add3, dot3, scale3, sub3};
            let n = g.outward;
            let into = dot3(self.vel, n);
            let h = dot3(sub3(self.pos, g.point), n);
            if g.t >= 160.0 && into <= 0.0 && h <= 10.0 {
                self.landing.predictor = Predictor::start(self.pos, self.vel);
                self.sync_prediction();
                // A puff of the speed into the ground at the hit (`0x1379D4`).
                self.outbox.puffs.push(PuffAsk { strength: into.abs(), place: g.point, normal: n });
                (self.normal, self.ground.surface, self.ground_mode.height, self.ground.point) = (n, world.tris[g.tri as usize].surface, h, g.point);
                self.ground.vel = world.motion(g.tri, g.copy, g.point);
                self.vel = add3(self.vel, scale3(n, -into));
                if h < 0.0 {
                    self.rider_move(scale3(n, -h));
                }
                self.grounded = true;
                return true;
            }
        }
        // Pushed out by (nh × 1.1) × the depth (`0x137BA8`–`0x137BE8`); the
        // speed into it taken off (`vmulx`, `vsub`).
        use crate::fpu::{dot3, scale3, sub3};
        self.rider_move(scale3(scale3(nh, 1.1), c.depth));
        if ground.is_none_or(|g| dot3(g.outward, nh) < 0.9) {
            let into = dot3(nh, self.vel);
            if into < 0.0 {
                self.vel = sub3(self.vel, scale3(nh, into));
            }
        }
        self.predict();
        false
    }
}
