//! Physics mode 4, the rails (`docs/code/rails.md`): the reach, the catch,
//! the grind step, the rail's posts and body collision, the way off.

use super::*;

/// On a rail (`docs/code/rails.md`): the rail last found and where along
/// it, the way the board travels along it, and the rail step's state.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Grind {
    pub rail: usize,
    pub s: f32,
    /// The rail's direction the board travels (`+0x00`).
    pub dir: Vec3,
    /// Seconds on the rail (`+0x14`).
    pub time: f32,
    /// The rider's tilt about the rail (`+0x10`, rad), and the offset's share
    /// that sets it, −1 to 1 (`+0x18`; the grind anim's blend follows it).
    pub tilt: f32,
    pub share: f32,
    /// The rider's yaw against the rail, from the catch (`+0x1C`).
    pub yaw: f32,
    /// The grind stance (`Rider+0x328`): 1 nose first, 2 tail first, 3 and 4
    /// across the rail.
    pub stance: u8,
    /// Caught from the air: the catch anim plays first.
    pub from_air: bool,
}

/// The catch anims' length (anims 0x44–0x46, 26 frames: 25 × 1/30 as the
/// game takes it, toward zero), after which the grind anims play.
pub const CATCH_TIME: f32 = 25.0 * crate::anim::FRAME_TIME;

/// The rail's up (`rail_up`, `0x13BD80`), in the VU0's arithmetic: with
/// |d.z| up to 0.92, the world up made square to the rail direction `d`
/// (Z − d × d.z, × `vrsqrt` of its length²), turned (`vmulx` −1) to the
/// side of the frame's up `up`; on a steeper rail a = up × d made unit, b =
/// d × a, and b cos(tilt) − a sin(tilt) (`math_sincos` of the step's tilt).
fn rail_up(d: Vec3, up: Vec3, tilt: f32) -> Vec3 {
    use crate::fpu::{cross3, dot3, scale3, sincos, sub3, vrsqrt};
    let (s, c) = sincos(tilt);
    if d.z.abs() <= 0.92 {
        let u = sub3(Vec3::Z, scale3(d, d.z));
        let u = scale3(u, vrsqrt(dot3(u, u)));
        if dot3(u, up) < 0.0 { scale3(u, -1.0) } else { u }
    } else {
        let a = cross3(up, d);
        let a = scale3(a, vrsqrt(dot3(a, a)));
        sub3(scale3(cross3(d, a), c), scale3(a, s))
    }
}

impl Board {
    /// Whether the board reaches the rail point `hit` (`rail_in_reach`,
    /// `0x1086B8`): a capsule along the board, radius r = 50c + 30(1 − c),
    /// out to ±(L − r) with L = 170c + 100(1 − c), c the reach `+0x25C`; or,
    /// failing the point, where the rail's line passes closest to the board.
    /// In the game's arithmetic: r and L by `mul.s`/`add.s`, the board's X
    /// axis from the bone's rotation ([`Board::board_axes_ee`]), the dots,
    /// moves and lengths by the VU0 (`vsqrt`, the line's 1 / sin² by `vdiv`).
    pub(super) fn in_reach(&self, world: &CollisionWorld, hit: &RailHit, tan: Vec3) -> bool {
        use crate::fpu::{add3, dot3, fadd, fsub, mul, scale3, sub3, vlen, vrecip};
        let c = self.smooth.reach.value;
        let c1 = fsub(1.0, c);
        let r = fadd(mul(c, 50.0), mul(c1, 30.0));
        let l = fadd(mul(c, 170.0), mul(c1, if self.press_side() != 0 { 50.0 } else { 100.0 }));
        let (lo, hi) = (fsub(r, l), fsub(l, r));
        let clamp = |v: f32| if lo <= v { if v < hi { v } else { hi } } else { lo };
        let x = self.board_axes_ee().map_or_else(|| self.board_axes().0, |(x, _, _)| x);
        let p = self.board_place();
        let along = clamp(dot3(x, sub3(hit.point, p)));
        if vlen(sub3(add3(p, scale3(x, along)), hit.point)) <= r {
            return true;
        }
        let t = dot3(tan, x);
        let sin2 = fsub(1.0, mul(t, t));
        if sin2 < 0.001 {
            return false;
        }
        let k = clamp(dot3(scale3(sub3(p, hit.point), vrecip(sin2)), sub3(scale3(tan, t), x)));
        let q = add3(p, scale3(x, k));
        world.rails.nearest(q, 300.0, Some(&self.contacts.near)).is_some_and(|h| vlen(sub3(q, h.point)) <= r)
    }

    /// `rail_face` (`0x115358`): facing along the rail in grind stance
    /// `stance`. Stance 2 with the stance flag clear, 1 with it set, 3 and
    /// 4 with it set turn half round ([`Board::half_turn`]); then across
    /// the rail the root turns a quarter about the frame's up
    /// (`rider_rotate`: π/2 in 4, −π/2 in 3; the model's roots turned back,
    /// [`Board::rail_model_heading`]).
    pub(super) fn rail_face(&mut self, stance: u8) {
        let flag = self.stance();
        if (stance == 2 && !flag) || (stance != 2 && flag) {
            self.half_turn();
        }
        let a = match stance {
            4 => FRAC_PI_2,
            3 => -FRAC_PI_2,
            _ => return,
        };
        self.rider_rotate(a, self.up);
        // The roots turned back by the same (`anim_turn_roots`) and the
        // controller's root that quarter (`math_sincos(−a / 2)` about Z).
        let quarter = crate::anim::Root::turn(a);
        self.anim.roots.push(crate::anim::RootOp { flag: self.stance(), turn: Some(a), controller: quarter, turned: None });
    }

    /// The controller's root back to none across a rail (`rail_off_stance`
    /// in the air, the rail ollie: `math_sincos(−0)` about Z), what plays
    /// keeping its turn; on the snow (`rail_off_stance` in physics mode 0)
    /// the root turned back a quarter about the frame's up (`rider_rotate`:
    /// π/2 from stance 3, −π/2 from 4) and what plays with it.
    pub(crate) fn rail_off_roots(&mut self, stance: u8, on_snow: bool) {
        let a = match stance {
            3 => FRAC_PI_2,
            4 => -FRAC_PI_2,
            _ => return,
        };
        let turn = on_snow.then(|| {
            self.rider_rotate(a, self.up);
            a
        });
        self.anim.roots.push(crate::anim::RootOp { flag: self.stance(), turn, controller: crate::anim::Root::turn(0.0), turned: None });
    }

    /// The rail to catch, if one (`rail_find`, `0x108A48`): the nearest
    /// within 300 cm, not behind the board by more than 0.2 s of its travel,
    /// not mid-grab ([`Anims::rail_block`]), and in reach; and its tangent.
    /// With the `rail-magnet` mod ([`Board::magnet`]), failing the game's
    /// catch, the mod's ([`Board::magnet_catch`]); the flag says the rider
    /// is to be moved on to the rail point.
    pub(super) fn rail_to_catch(&self, world: &CollisionWorld) -> Option<(crate::rail::RailHit, Vec3, bool)> {
        if self.anim.rail_block || self.crash.is_some() {
            return None;
        }
        let game = self.rail_find(world);
        match (game, &self.magnet) {
            (None, Some(m)) => self.magnet_catch(world, m).map(|(h, t)| (h, t, true)),
            _ => game.map(|(h, t)| (h, t, false)),
        }
    }

    /// `rail_find` past its mode and grab tests: the nearest rail point, not
    /// behind, in reach.
    fn rail_find(&self, world: &CollisionWorld) -> Option<(crate::rail::RailHit, Vec3)> {
        use crate::fpu::{dot3, mul, sub3, vlen};
        let at = self.board_place();
        let hit = world.rails.nearest(at, 300.0, Some(&self.contacts.near))?;
        let speed = vlen(self.vel);
        if 0.001 < speed && dot3(sub3(hit.point, at), self.vel) < mul(speed, -0.2) {
            return None;
        }
        let tan = hit.tangent;
        self.in_reach(world, &hit, tan).then_some((hit, tan))
    }

    /// The grind stance (`Rider+0x328`): the rail's, else as kept off it.
    pub fn grind_stance(&self) -> u8 {
        self.rail.map_or(self.rails.grind_kept, |g| g.stance)
    }

    /// The heading the model faces before its drawn turns: across the rail
    /// in grind stances 3 and 4, on the rail or off it while the stance is
    /// kept (the anims' root turn lasts until `rail_off_stance` or the
    /// crash turns it back: an Uber grind in the air keeps it).
    pub fn rail_model_heading(&self) -> Vec3 {
        self.model_heading_in(self.grind_stance())
    }

    /// A rail it can't catch is a post (`rider_rail_obstacle`, `0x106F78`;
    /// first in the instance contact, not on a rail): the nearest rail
    /// within 300 cm of the hips, not behind them by more than 0.2 s of
    /// travel; the hips moved along their own Y axis toward it, by at most
    /// 50 cm; within 50 cm of it, and with no catch to be had (`rail_find`,
    /// only riding or in the air), the rider moves out to 50 cm square to
    /// the rail (and to the ground's normal on the ground), the velocity
    /// gains that way the closing speed plus 55.6 cm/s, on the ground it
    /// turns off (`rider_wall_turn`), and it's a wall hit (`rider_hit_wall`)
    /// at the speed along the rail. Without a pose (no hips), nothing.
    pub fn rail_obstacle(&mut self, world: &CollisionWorld, ev: &mut Events, rand: &mut crate::rand::Rand) -> bool {
        use crate::board::Mode;
        // Not in physics mode 4, which the rail's post-step keeps until
        // after the contact, the tick the rider leaves it too.
        if self.rail.is_some() || self.rails.post.is_some() {
            return false;
        }
        // In the game's arithmetic throughout (`0x106FA8`–`0x1074A4`): the
        // hips' Y axis from their rotation (2(xy − wz), 1 − 2(z² + x²),
        // 2(yz + wx)) by `mul.s`/`add.s`; the distances and dots by the
        // VU0.
        use crate::fpu::{add3, dot3, fadd, fsub, mul, scale3, sub3, vlen, vrecip};
        let Some((hips, _)) = self.posed.hips_at else { return false };
        let Some(q) = self.posed.bones.map(|b| b.bones[0].1) else { return false };
        let (x, yq, z, w) = (q.x, q.y, q.z, q.w);
        let sq = fadd(mul(z, z), mul(x, x));
        let yz = fadd(mul(yq, z), mul(w, x));
        let xy = fsub(mul(yq, x), mul(w, z));
        let y = Vec3::new(fadd(xy, xy), fsub(1.0, fadd(sq, sq)), fadd(yz, yz));
        let Some(hit) = world.rails.nearest(hips, 300.0, Some(&self.contacts.near)) else { return false };
        let speed = vlen(self.vel);
        if 0.001 < speed && dot3(sub3(hit.point, hips), self.vel) < mul(speed, -0.2) {
            return false;
        }
        let c = dot3(y, sub3(hit.point, hips));
        let c = if -50.0 <= c { c.min(50.0) } else { -50.0 };
        let d = sub3(add3(hips, scale3(y, c)), hit.point);
        if 50.0 < vlen(d) || (matches!(self.physics_mode(), Mode::Ground | Mode::Air) && self.rail_to_catch(world).is_some()) {
            return false;
        }
        let mut t = hit.tangent;
        let mut along = dot3(self.vel, t);
        if along < 0.0 {
            along = -along;
            t = scale3(t, -1.0);
        }
        let a = sub3(hips, hit.point);
        let mut p = sub3(a, scale3(t, dot3(a, t)));
        if self.on_ground() {
            p = sub3(p, scale3(self.normal, dot3(p, self.normal)));
        }
        let l = vlen(p);
        let p = if l < 0.001 { t } else { scale3(p, vrecip(l)) };
        let dist = dot3(d, p);
        if dist < 50.0 {
            self.rider_move(scale3(p, fsub(50.0, dist)));
        }
        // The rail's object's motion at the hit (its `+0x154`).
        let moving = world.rail_motion(hit.rail, hit.point);
        let before = self.vel;
        self.vel = add3(self.vel, scale3(p, fadd(dot3(p, sub3(moving, self.vel)).max(0.0), 55.555_557)));
        // Its object is told of the push, the change of velocity turned
        // round × the tick rate (its `+0x15C`).
        if world.rails.owner(hit.rail).is_some() {
            self.outbox.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Rail(hit.rail), point: hit.point, force: (before - self.vel) * 60.0 });
        }
        if self.physics_mode() == Mode::Ground {
            self.wall_turn(p);
        }
        // `rider_hit_wall`: the wall count, then a crash by the speed along
        // the rail (`Events::wall`), or the bump.
        self.contacts.wall_count += 1.0 - p.dot(self.contacts.last_wall).max(0.0);
        self.contacts.last_wall = p;
        // In the air (physics mode 1), and in the tumble's air, the landing's
        // search starts again (`rider_hit_wall`, `predictor_start`).
        if self.post_mode() == Mode::Air || self.crash.is_some() && !self.grounded {
            self.predict();
        }
        if along <= 0.0 {
            crate::rivals::bump(self, p, 0.0, rand);
        } else {
            let height = self.hit_height(hit.point, self.pos);
            ev.wall_hits[0] = Some(WallHit { into: along, normal: p, point: hit.point, height });
            if along >= ev.wall.unwrap_or(0.0) {
                (ev.wall, ev.wall_normal, ev.wall_point, ev.wall_height, ev.wall_landable) = (Some(along), p, hit.point, height, false);
            }
        }
        true
    }

    /// Catches a rail (`rider_catch_rail`, `0x106848`): the nearest within
    /// 300 cm, not behind the board by more than 0.2 s of its travel, not
    /// mid-grab, and in reach. The speed along it, at least 555.6 cm/s but
    /// no more than the speed, goes along it, the vertical part × 0.1. The
    /// grind stance by the board's angle to it; from the air the jump lands
    /// (`ev.landed`).
    pub(crate) fn catch_rail(&mut self, world: &CollisionWorld, ev: &mut Events) {
        use crate::fpu::{dot3, mul, scale3, sub3, vlen};
        let Some((hit, tan, snap)) = self.rail_to_catch(world) else { return };
        if snap {
            // The `rail-magnet` mod's catch: the board bone on to the rail
            // point, the rider and its pose with it.
            self.magnet_move(hit.point - self.board_place());
        }
        // In the game's arithmetic (`0x106848`–`0x106A34`): the speed along
        // the rail (the VU0's dot, its tangent turned by `vmulx` −1 when the
        // travel runs against it), at least 555.55554, no more than the
        // speed (`vsqrt`); the velocity the tangent × it, z × 0.1 by `mul.s`.
        let mut d = tan;
        let mut along = dot3(self.vel, tan);
        if along < 0.0 {
            along = -along;
            d = scale3(tan, -1.0);
        }
        let keep = if 555.555_54 < along { along } else { 555.555_54 };
        let speed = vlen(self.vel);
        let keep = if keep < speed { keep } else { speed };
        let before = self.vel;
        self.vel = scale3(d, keep);
        self.vel.z = mul(self.vel.z, 0.1);
        // A rail a script's object holds is told of the catch: the change
        // of velocity, turned round (its `+0x15C`).
        if world.rails.owner(hit.rail).is_some() {
            self.outbox.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Rail(hit.rail), point: hit.point, force: scale3(sub3(self.vel, before), -1.0) });
        }
        // The grind stance: 1 nose first, 2 tail first, 3 and 4 across. In
        // the press state by the stance flag; with a press otherwise (the
        // air state's, `+0x330`), nose first within 1.5707965; in an Uber
        // grind across (`0x106B6C`). The board bone's axes from its rotation
        // and θ = atan2(Z · d, X · d) as the routine writes it.
        let (x, yz, z) = self.board_axes_ee().unwrap_or_else(|| {
            let (x, y, z) = self.board_axes();
            (x, y.z, z)
        });
        let (dz, dx) = (dot3(z, d), dot3(x, d));
        let theta = crate::fpu::atan2(dz, dx);
        let stance = if self.press != 0 {
            if self.stance() { 2 } else { 1 }
        } else if self.air.press != 0 {
            if theta.abs() <= 1.570_796_5 { 1 } else { 2 }
        } else if self.anim.uber_grind {
            3
        } else if yz < 0.0 {
            if dz < 0.0 { 4 } else { 3 }
        } else if 2.617_994 < theta.abs() {
            2
        } else if theta.abs() < 0.523_598_85 {
            1
        } else if theta < -0.523_598_85 {
            4
        } else {
            3
        };
        // Physics mode 4's entry (`rail_mode_enter`, `0x13AD20`), before the
        // rider faces along the rail: `rider_lean` on the root itself and
        // `rider_sync_frame` (the lean's shift and turn folded into the place
        // and the frame, whose up the rail step turns from), then the lean,
        // the pitch and the handplant's tilt (values, rates, targets) and the
        // spin carried onto the ground zeroed, the reach aimed at 0. The
        // crouch, the brake and the riding anim's lean go on.
        if self.rail.is_none() {
            // The ground normal (`+0x370`) stays the one before, which the
            // fold leaves, until a rail step in reach sets the rail's.
            self.rails.normal = self.normal;
            self.fold_lean();
            // The root kept for the body's stuck timer, which starts at 0
            // (the step's `+0x30`, `+0x40`).
            self.rails.stuck = (self.pos, 0.0);
            (self.smooth.lean.value, self.smooth.lean.rate, self.smooth.lean.target) = (0.0, 0.0, 0.0);
            self.smooth.pitch = Smoothed::default();
            self.smooth.stall_tilt = Smoothed::default();
            self.ground_spin = 0.0;
            self.smooth.reach.aim(0.0, 0.050_000_004);
        }
        // The state left for 0xD (`0x11FEC8(rider, 0xD)` at `0x106D8C`,
        // after the mode's entry and before `rail_face`): from the air
        // state, its exit (`state_air_exit`) turns the root by the drawn
        // spin and flip (`air_apply_rotation` about the hips), as the
        // touchdown's does. A 720 caught on a rail turns it by 4π in the
        // EE's floats, a few floats off the frame (det-i's rider 4 at 1931).
        if !self.grounded && !self.fall.falling && !self.states.crouch_air && self.anim.wobble.is_none() && !self.anim.uber_grind && self.stall.is_none() {
            self.air_exit();
        }
        // The grind state's entry (`0x131D08`; a press caught on to the rail
        // goes to the press state instead): the riding anim's lean aimed at
        // 0 at 1/15 a tick (`+0x204`, `+0x200`).
        if self.press == 0 && self.air.press == 0 && !self.anim.uber_grind {
            (self.smooth.lean.anim_target, self.smooth.lean.anim_rate) = (0.0, 1.0 / 15.0);
        }
        // Facing along the rail (`rail_face`, from states 0, 4, 5 and 0xB:
        // not in an Uber grind, which keeps its facing).
        if !self.anim.uber_grind {
            self.rail_face(stance);
            self.normal = self.up;
        }
        // The rail step's yaw (`rail_step_enter`, `0x13ADC0`): the frame's
        // forward against the rail, atan2(f · (r × d), f · d) (r the rail's
        // up with no tilt yet), within ±0.78539824.
        let r = rail_up(d, self.up, 0.0);
        let e = crate::fpu::cross3(r, d);
        let yaw = crate::fpu::atan2(dot3(self.heading, e), dot3(self.heading, d));
        let yaw = if -0.785_398_24 <= yaw { if yaw < 0.785_398_24 { yaw } else { 0.785_398_24 } } else { -0.785_398_24 };
        let caught_in_air = !self.grounded;
        // Caught from the ground: mode 0 left in the state step.
        self.anim.left_in_state |= !caught_in_air;
        // From the air its catch anim, at the controller's rate (the grind
        // state's entry: an Uber grind plays its own, `crate::trick`).
        self.anim.catch_anim = (caught_in_air && !self.anim.uber_grind).then_some((0.0, self.anim.rate));
        self.rail = Some(Grind { rail: hit.rail, s: hit.s, dir: d, time: 0.0, tilt: 0.0, share: 0.0, yaw, stance, from_air: caught_in_air });
        // The hit's surface to the sound object, as physics mode 4 is set.
        ev.rail_caught = Some(world.rails.rails[hit.rail].surface);
        self.grounded = true;
        // The state is the grind's now (state 7): a fall caught is over.
        (self.fall.falling, self.fall.wait) = (false, 0);
        if caught_in_air {
            ev.landed = Some((before - self.vel).length());
            // `rider_land_tricks`'s puff: the speed kept along the rail, at
            // the rail point, along the rail.
            ev.landing_puff = Some(PuffAsk { strength: keep, place: hit.point, normal: d });
        }
    }

    /// A step on a rail (`rail_step`, `0x13AF28`; `docs/code/rails.md`): the
    /// velocity turned on to the rail at 30/s, gravity's pull along it and
    /// boost; the rider drawn up to it; the drift across it, which the
    /// balance holds; the tilt. Out of reach, a pop away from it and into
    /// the air. Jump to crouch, let go to ollie off along the rider's up.
    pub(super) fn grind(&mut self, mut g: Grind, input: &Input, world: &CollisionWorld, dt: f32) -> Events {
        let mut ev = Events::default();
        // The riding anim's lean goes on toward its aim (`rider_smooth_values`).
        if self.finish.is_some() {
            self.smooth.lean.coast();
            self.smooth.crouch.step();
            self.smooth.brake.step();
        } else {
            self.smooth.lean.anim = crate::lean::approach(self.smooth.lean.anim, self.smooth.lean.anim_target, self.smooth.lean.anim_rate);
        }
        // In the game's arithmetic throughout (`0x13AF28`–`0x13BD50`): the
        // VU0's dots, moves and lengths, the EE's `mul.s`/`add.s`/`div.s`,
        // dt the time scale × 0.016666668.
        use crate::fpu::{add3, cross3, dot3, fadd, fdiv, fsub, mul, scale3, sincos, sub3, vlen, vrecip, vrsqrt};
        let _ = dt;
        let dt = mul(self.time_scale, 0.016_666_668);
        if self.anim.uber_grind {
            g.yaw = 0.0;
        }
        let speed = vlen(self.vel);
        if self.boosts.cap < speed {
            self.vel = scale3(self.vel, fdiv(self.boosts.cap, speed));
        }
        let mut on = false;
        // The nearest rail point within 300 cm of the board bone.
        if let Some(hit) = world.rails.nearest(self.board_place(), 300.0, Some(&self.contacts.near)) {
            // The surface is the rail's (`Rider+0x438`), in reach or not.
            self.ground.surface = world.rails.rails[hit.rail].surface;
            self.ground.point = hit.point;
            // The rail's velocity, its object's motion at the hit (`+0x154`,
            // into `Rider+0x3D0`).
            self.ground.vel = world.rail_motion(hit.rail, hit.point);
            let speed = vlen(self.vel);
            let q = if 555.555_54 <= speed { mul(speed, 0.000_900_000_04) } else { 0.5 };
            if g.time < 0.6 {
                self.smooth.reach.value = 2.0;
            }
            let tan = hit.tangent;
            if self.in_reach(world, &hit, tan) {
                on = true;
                g.rail = hit.rail;
                g.s = hit.s;
                g.time = fadd(g.time, dt);
                // A moving rail (a script's) carries the rider: the rules
                // below take the velocity relative to its point's, its
                // object's motion at the hit (`+0x154`), which is added back
                // after (`rail_step`, `Rider+0x3D0`).
                let carry = self.ground.vel;
                let v = sub3(self.vel, carry);
                let mut along = dot3(v, tan);
                let mut d = tan;
                if along < 0.0 {
                    along = -along;
                    d = scale3(tan, -1.0);
                }
                g.dir = d;
                // The frame's side and up (`+0x1A0`, `+0x1C0`).
                let (side, up) = (self.frame_side(), self.up);
                // The offsets from the posed board bone, as the search's.
                let off = sub3(hit.point, self.board_place());
                let lim = mul(dt, 1000.0);
                let o = dot3(side, off);
                let u = dot3(off, up);
                // Drawn up to the rail along the rider's up, at most 1,000 cm/s.
                let u = if -lim <= u { if u < lim { u } else { lim } } else { -lim };
                self.pos = add3(self.pos, scale3(up, u));
                // The velocity turns on to the rail at 30/s, keeping its speed.
                let a = scale3(d, along);
                let speed = vlen(v);
                let t30 = mul(dt, 30.0);
                let mut w = add3(scale3(a, t30), scale3(v, fsub(1.0, t30)));
                let l = vlen(w);
                if 0.001 < l {
                    w = scale3(w, fdiv(speed, l));
                }
                self.vel = add3(w, carry);
                // Gravity along the rail ((0, 0, −980) · d along d, less a × 0),
                // and boost.
                let mut acc = sub3(scale3(d, dot3(Vec3::new(0.0, 0.0, -980.0), d)), scale3(a, 0.0));
                if 0.0 < self.boosts.boost {
                    acc = add3(acc, scale3(d, mul(self.boosts.boost, if along <= 0.0 { -2450.0 } else { 2450.0 })));
                }
                // The rail's object bears the rider's weight, (0, 0, −980)
                // at the hit (its `+0x15C`).
                if world.rails.owner(hit.rail).is_some() {
                    self.outbox.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Rail(hit.rail), point: hit.point, force: Vec3::new(0.0, 0.0, -980.0) });
                }
                self.vel = add3(self.vel, scale3(acc, dt));
                self.pos = add3(self.pos, scale3(self.vel, dt));
                // The drift: drawn in within 2.5 cm, pushed out beyond, unless
                // the balance holds it.
                let p = if 0.5 <= q { if q < 2.0 { q } else { 2.0 } } else { 0.5 };
                let b = if up.z < 0.0 { -self.smooth.balance.value } else { self.smooth.balance.value };
                let push = mul(mul(b, p), 180.0);
                let sideways = matches!(g.stance, 3 | 4);
                let k = if g.time < 0.6 || 0.92 < d.z.abs() {
                    -5.0
                } else {
                    let k: f32 = if sideways { 1.8 } else { 0.3 };
                    let k = if world.rails.rails[hit.rail].flags & crate::rail::PUSHED != 0 {
                        fadd(k, k)
                    } else if o.abs() < 2.5 {
                        if k < -1.0 { k } else { -1.0 }
                    } else {
                        k
                    };
                    mul(k, fdiv(1.0, fadd(mul(self.stats.stability(), 1.650_076_2), 1.0)))
                };
                let o2 = if 0.0 <= k { if -20.0 <= o { if o < 20.0 { o } else { 20.0 } } else { -20.0 } } else { o };
                let m = fdiv(1.0, mul(q, q));
                let m = if 1.0 <= m { if m < 4.0 { m } else { 4.0 } } else { 1.0 };
                let mut drift = fsub(push, mul(mul(o2, k), m));
                if up.z < 0.0 && o.abs() < 20.0 {
                    drift = if 0.0 < o { if drift < -360.0 { drift } else { -360.0 } } else if 360.0 < drift { drift } else { 360.0 };
                }
                self.pos = add3(self.pos, scale3(side, mul(drift, dt)));
                // The tilt by the offset, and the rider faced along the rail.
                let (scale, tilt, yaw) = if sideways { (0.014_285_714, 0.523_598_85, 0.698_131_8) } else { (0.033_333_335, 0.349_065_9, 0.349_065_9) };
                let s = mul(o, scale);
                g.share = if -1.0 <= s { if s < 1.0 { s } else { 1.0 } } else { -1.0 };
                let aim = mul(g.share, tilt);
                let yaw = if -yaw <= g.yaw { if g.yaw < yaw { g.yaw } else { yaw } } else { -yaw };
                let aim = if up.z < 0.0 { -aim } else { aim };
                let r = mul(dt, 300.0);
                g.tilt = if fadd(aim, r) < g.tilt {
                    fsub(g.tilt, r)
                } else if g.tilt < fsub(aim, r) {
                    fadd(g.tilt, r)
                } else {
                    aim
                };
                let (st, ct) = sincos(g.tilt);
                let rail = rail_up(d, up, g.tilt);
                // The ground normal (`+0x370`) is the rail's up.
                self.rails.normal = rail;
                let e = cross3(rail, d);
                let tilted = add3(scale3(rail, ct), scale3(e, st));
                let (sy, cy) = sincos(yaw);
                let f = sub3(scale3(e, cy), scale3(d, sy));
                let aim = cross3(f, tilted);
                let aim = scale3(aim, vrsqrt(dot3(aim, aim)));
                // `air_orient` at 15/s when facing the aim, down to 1/s facing away.
                let w = fadd(mul(dot3(aim, self.heading), 0.5), 0.5);
                self.air_orient_root(tilted, aim, mul(fadd(mul(w, 15.0), fsub(1.0, w)), self.time_scale), 1e10);
            } else {
                // Out of reach: a pop of 277.8 cm/s away from the rail (the
                // board bone less the rail point; along the rail's tangent
                // there, when that lies mostly along it).
                let off = sub3(self.board_place(), hit.point);
                let l = vlen(off);
                let mut n = tan;
                if 0.001 <= l {
                    let u = scale3(off, vrecip(l));
                    if dot3(u, tan).abs() <= 0.5 {
                        n = u;
                    }
                }
                let into = dot3(self.vel, n);
                if into < 0.0 {
                    let s = vlen(self.vel);
                    n = if s < 0.001 {
                        tan
                    } else {
                        let w = sub3(n, scale3(self.vel, fdiv(into, s)));
                        let l = vlen(w);
                        if 0.001 < l { scale3(w, vrecip(l)) } else { scale3(self.vel, vrecip(s)) }
                    };
                }
                self.vel = add3(self.vel, scale3(n, 277.777_77));
            }
        }
        // `rider_sync_frame` at the step's end, whatever it did.
        self.sync_frame(self.frame_quat());
        self.normal = self.up;
        // The post-step is the rail's (`rail_post_step`), whether or not the
        // rider stays on.
        self.rails.post = Some(g.dir);
        if !on {
            // The post-step (`0x13BFA8`): the balance let go, `rider_ollie(−1)`
            // (0.163 cm/s along the up), and into the air. Its contacts
            // come first, in mode 4: mode 1's entry, which starts the
            // landing's search (`air_enter`), and the cap come after them
            // ([`Board::post_step`]).
            self.smooth.balance.aim(0.0, 1.0 / 30.0);
            // Out of reach the step writes no ground normal: `+0x370` keeps
            // the rail's up from the last step on it (det-h 3911).
            self.normal = self.rails.normal;
            self.rider_ollie(-1.0);
            self.leave_rail();
            // The `rail-magnet` mod's aim at the rail ahead (its `aim`).
            self.magnet_aim(world, g.rail);
            if self.finish.is_some() {
                // Mode 4's post-step enters air physics without changing
                // state 10 (`0x13BFA8`). No rail-off input transition.
            } else if input.jump {
                // Crouching on it (state 2), the crouch goes on in the air;
                // its state step aimed it this tick as on the rail
                // (`state_crouch_input` before `rider_smooth_values`).
                if !self.states.caught_now && !self.states.rail_handing_over {
                    self.aim_crouch_and_brake(1.0, 0.0, false);
                }
                self.states.crouch_air = true;
                ev.crouching = true;
            } else {
                // The grind state's next step takes the rider off the rail
                // (`Tricks::state_input`).
                self.rails.off = Some((g.stance, None));
                ev.launched = true;
            }
            return ev;
        }
        if self.finish.is_some() {
            self.rail = Some(g);
            return ev;
        }
        self.rail = Some(g);
        if self.states.caught_now || std::mem::take(&mut self.states.rail_handing_over) {
            self.smooth.crouch.step();
            self.smooth.brake.step();
            if !self.states.caught_now && input.jump {
                self.charge += dt;
                // The grind state's jump (`rider_rail_jump`) enters the
                // crouch state in this tick's state step, its anim with it.
                self.states.crouch_entered = true;
            }
        } else {
            self.aim_crouch_and_brake(if input.jump { 1.0 } else { 0.0 }, 0.0, false);
            if input.jump {
                self.charge += dt;
            }
        }
        // The ollie off it comes in the state step, before this
        // ([`Board::ride_step_aims`]). The rail's post-step (`0x13BFA8`)
        // holds the speed to the cap, after its contacts
        // ([`Board::post_step`]).
        ev
    }

    /// The balance (`0x113F38`): `+0x22C` aims at the stick at
    /// clamp(7 × the gap, 0.1, 8) per second.
    /// In the EE's arithmetic: |stick − balance| × 7 by `sub.s`/`mul.s`,
    /// held within 0.1–8, × 0.016666668.
    pub(super) fn aim_balance(&mut self, stick: f32) {
        use crate::fpu::{fsub, mul};
        let r = mul(fsub(stick, self.smooth.balance.value).abs(), 7.0);
        let r = if 0.1 <= r { if r < 8.0 { r } else { 8.0 } } else { 0.1 };
        self.smooth.balance.aim(stick, mul(r, 0.016_666_668));
    }

    /// The AI's balance on a rail (`ai_grind`, `0x10AED8`): twice the
    /// rider's side axis's z, within ±1, pressed beyond 0.1.
    pub fn ai_balance(&self) -> f32 {
        let side = self.heading.cross(self.normal);
        let b = (2.0 * side.z).clamp(-1.0, 1.0);
        if b.abs() > 0.1 { b } else { 0.0 }
    }

    /// The grind state's leave (`rider_state_leave` → `0x132048`), for
    /// any state it hands over to: the grind anim's blend (`+0x238`) aims
    /// at 0 at 1/15 a tick, so the grind anim fading out under what comes
    /// next eases to its centre clip. `was` is the state before the step
    /// that may have left it ([`crate::pad_word::rider_state`]); `uber`,
    /// in an Uber grind now.
    pub fn grind_state_left(&mut self, was: u8, uber: bool) {
        if was == 7 && crate::pad_word::rider_state(self, uber) != 7 {
            self.smooth.grind_lean.aim(0.0, 1.0 / 15.0);
        }
    }

    /// Drops off the rail being ground, into the air.
    pub fn leave_rail(&mut self) {
        if let Some(g) = self.rail.take() {
            self.rails.grind_kept = g.stance;
            self.grounded = false;
            self.charge = 0.0;
            // Mode 4's leave (`rail_leave`, `0x13C5A0`): the reach starts
            // small and grows over 0.6 s; a landing leaves it alone. (The
            // `rail-magnet` mod's `recover`: whole at once.)
            self.smooth.reach = if self.magnet.is_some_and(|m| m.recover) { Smoothed { value: 1.0, target: 1.0, rate: 1.0 / 30.0 } } else { Smoothed { value: -0.25, target: 1.0, rate: 1.0 / 30.0 } };
        }
    }

    /// The rail's body collision (`rail_body_collide`, `0x13C140`), in the
    /// rail's post-step after the instance contact, on the rail or leaving
    /// it, not resetting (state 9). The body's sphere tree with the mask 3
    /// (the lower spine and the head) against the near set with the body's
    /// cache (`ridertree_query_new` with the human flag, `world_segment_pick`:
    /// the human player's deepest hit, an AI rider's shallowest), no floor
    /// left out (the query's `+0x08` clear). A hit whose normal n meets the
    /// ground normal g (the rail's up, [`Rails::normal`]) at −0.9999 or
    /// more, taken square to g when it points into it (n · g < 0), pushes
    /// the rider out by n × 1.1 × the depth (`rider_move`, then synced; no
    /// object asked its motion). The stuck timer (the step's `+0x30`,
    /// `+0x40`): moved more than 2 cm since the last hit's root, it
    /// restarts, else it gains 1/60, and past 0.5 s the velocity becomes the
    /// rider's forward (`+0x1B0`) at 1,111.1 cm/s, along the wall unless it
    /// points into it (forward · n < −0.999); the root is kept. Then with
    /// the speed into the wall v_in = −n · v at 0 or more, the velocity
    /// gains n × (v_in + b), b = max(v_in / 2, 27.8), and the hit goes to
    /// `rider_hit_wall` with b as its speed (the record's `+0x30`, which the
    /// crash's rules read: returned as [`Events`]' wall), after the wall
    /// count (`+0x3F0`, `+0x3E0`) it keeps here. Without a pose (the
    /// tools), nothing: the port's one sphere would meet the snow under a
    /// low rail, floors not being left out.
    pub fn rail_body_collide(&mut self, world: &CollisionWorld) -> Option<Events> {
        let body = self.tree_now()?;
        if self.reset.is_some() {
            return None;
        }
        let spheres: [(Vec3, f32); crate::pose::COLLIDING] = std::array::from_fn(|k| (body[k], crate::pose::SPHERES[k].1));
        let bound = (spheres[0].0, crate::fpu::mul(crate::pose::BOUND, self.size()));
        let c = world.near_body_contact(&self.contacts.near, &mut self.contacts.body_cache, &spheres, bound, Vec3::ZERO, self.human)?;
        let g = self.rails.normal;
        let along = g.dot(c.normal);
        if along < -0.9999 {
            return None;
        }
        let n = if along < 0.0 { (c.normal - g * along).normalize_or(c.normal) } else { c.normal };
        self.rider_move(n * 1.1 * c.depth);
        let (kept, time) = self.rails.stuck;
        let time = if kept.distance(self.pos) > 2.0 { 0.0 } else { time + 0.016_666_668 };
        self.rails.stuck = (self.pos, time);
        if time > 0.5 {
            // The frame's forward: on a rail, along it in every grind
            // stance (`rail_face` turns the frame a quarter from a board
            // across it).
            let forward = self.heading;
            let f = forward.dot(n);
            let along_wall = if f < -0.999 { forward } else { (forward - n * f).normalize_or(forward) };
            self.vel = along_wall * 1_111.111_1;
        }
        let into = -n.dot(self.vel);
        if into < 0.0 {
            return None;
        }
        let b = (into * 0.5).max(27.777_779);
        self.vel += n * (into + b);
        self.contacts.wall_count += 1.0 - n.dot(self.contacts.last_wall).max(0.0);
        self.contacts.last_wall = n;
        Some(Events { wall: Some(b), wall_normal: n, wall_point: c.point, wall_height: self.hit_height(c.point, self.pos), ..Events::default() })
    }
}
