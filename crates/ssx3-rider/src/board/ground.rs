//! Physics mode 0, the ground (`ride_ground_step`, `docs/code/physics.md`):
//! its entry, the probe, the touchdown's landing, the speed cap and the
//! ground's post-step.

use super::*;

impl Board {
    /// The speed cap (`rider_speed_cap`, `0x11B3F8`, at the tick's start,
    /// by the physics mode, crouch, boost and stance the last tick left):
    /// in the air 3,333.3 cm/s; otherwise toward its target by 10% of the
    /// gap a 60 Hz step rising, 3% falling. Riding the target is the
    /// surface's row and the crouch's; in the other modes (a crash, a rail,
    /// the gate or a reset, a stall's arc) the fastest row, crouched. Switch
    /// without boost × 0.98. Past trick level 10 with boost (the button
    /// code's level 11) at least `+0x30C`.
    pub(super) fn speed_cap_step(&mut self, t: &Tuning) {
        // A rail caught at this state step's start: the tick began in the
        // mode it was caught from.
        let mode = self.states.caught_from.unwrap_or(self.physics_mode());
        if mode == crate::board::Mode::Air {
            self.boosts.cap = t.speed_cap;
        } else {
            self.speed_cap_toward(mode);
        }
        // Past level 10 with a boost (the button code's), at least
        // `+0x30C` (`0x11B628`, the air's too).
        if self.boosts.trick_level >= 11 && self.boosts.last > 0.0 {
            self.boosts.cap = self.boosts.boost_cap.max(self.boosts.cap);
        }
    }

    /// [`Board::speed_cap_step`] alone, as `rider_tick_begin` runs it for a
    /// rider whose step the race's flow holds (the set-up and the intro).
    pub fn speed_cap_tick(&mut self, t: &Tuning) {
        self.speed_cap_step(t);
    }

    /// [`Board::speed_cap_step`] off the air: the cap toward its target.
    pub(super) fn speed_cap_toward(&mut self, mode: crate::board::Mode) {
        use crate::board::Mode;
        let level = boost_level(self.boosts.last);
        let target = if mode == Mode::Ground { surface::cap_target(surface::surface(self.ground.surface), self.smooth.crouch.value, level, self.stats.speed()) } else { surface::cap_off_ground(level, self.stats.speed()) };
        let switched = self.switch && self.boosts.last <= 0.0;
        let target = if switched { crate::fpu::mul(target, 0.98) } else { target };
        // A tenth of the gap a tick rising, 3% falling, whatever the time
        // scale (`0x11B5FC`–`0x11B624`, in the EE's arithmetic).
        let keep: f32 = if target < self.boosts.cap { 0.97 } else { 0.9 };
        self.boosts.cap = crate::fpu::fadd(crate::fpu::mul(crate::fpu::fsub(1.0, keep), target), crate::fpu::mul(keep, self.boosts.cap));
    }

    /// Coming on to the ground (physics mode 0, `ground_enter`, `0x13C7A8`)
    /// on step `tick`: the spring's lengths set to the surface's (× the
    /// model's scale), and the speed lost by the steps since leaving it
    /// ([`Board::step_physics`]).
    pub(super) fn ground_enter(&mut self, tick: i32) {
        (self.ground_mode.touched, self.ground_mode.chatter) = (tick, 0.0);
        let su = surface::surface(self.ground.surface);
        let size = self.size();
        // `mul.s`, and the velocity × the factor by `vmulx`.
        self.ground_mode.spring = [crate::fpu::mul(size, su.spring[0]), crate::fpu::mul(size, su.spring[1])];
        self.vel = crate::fpu::scale3(self.vel, ground_return_factor(tick - self.ground_mode.left_ground));
    }

    /// A clean touchdown on the ground (`air_touchdown` setting physics
    /// mode 0, after it has taken the speed into the ground): mode 0's
    /// entry ([`Board::ground_enter`]) on the step just taken, in its
    /// post-step (the step count has moved on). Called by whoever decides
    /// the touchdown is no crash ([`crate::trick::Tricks`], `ride-sim`);
    /// once a step.
    pub fn touchdown_enter(&mut self) {
        let tick = self.ticks - 1;
        if self.grounded && self.rail.is_none() && self.crash.is_none() && self.ground_mode.touched != tick {
            self.ground_enter(tick);
        }
    }

    /// The ground's post-step (`ground_post_step`, which `phys_post_step`
    /// runs after the tick's pose), its body part: the walls through the
    /// sphere tree as this tick posed it (`ground_body_collide`, with the
    /// ground's normal, also on the step that leaves the ground, before the
    /// air's mode), skipped for an AI rider near its path.
    pub fn ground_post_step(&mut self, world: &CollisionWorld, t: &Tuning, ev: &mut Events) {
        // `rider_bounds` before the body's collision.
        if self.ground_mode.post {
            self.mark_bounds();
        }
        if self.ground_mode.post && !self.ai.near_path {
            self.walls(world, t, false, ev);
        }
        if self.ground_mode.post {
            // normalize(`+0x390` + 0.5 × the normal) in the VU0's arithmetic
            // (`0x13F2E4`–`0x13F354`: `vmulx`, `vadd`, `vrsqrt`, `vmulq`).
            use crate::fpu::{add3, dot3, scale3};
            let sum = add3(self.ground.board_normal, scale3(self.normal, 0.5));
            self.ground.board_normal = scale3(sum, crate::fpu::vrsqrt(dot3(sum, sum)));
        }
    }

    /// The ground probe (`ground_probe`, step 11) and leaving the ground
    /// (step 12): from the board at `target` moved sideways by the lean
    /// (45 × the scale × the lean, as `rider_lean` moves the root), down the
    /// old normal; the height above what it finds; off the ground with no
    /// contact or higher than P[4]. The probe sets the ground's fields
    /// before that test, so the board leaves with them: the hit's, or with
    /// none the normal +Z and surface 0. Then, before the test (`0x13EBF4`),
    /// off powder (and surface 13) by the new surface the velocity loses
    /// 40% of its part along the new normal (the change at most 40 cm/s
    /// down) and keeps its speed, whether the board stays or leaves. P[4]
    /// is from the surface record the step started with (`+0x438` as it
    /// was, `0x13D8F4`), not the probe's: riding from powder (30 cm) on to
    /// snow (2.7 cm), the board stays on for that step.
    /// The bounce's share and cap are `bounce` (the game's [`BOUNCE`]; a
    /// piece of a tick's, [`bounce_for`]).
    pub(super) fn probe(&mut self, world: &CollisionWorld, target: Vec3, rel: Vec3, bounce: (f32, f32)) -> bool {
        self.ground.prev_normal = self.normal;
        let leave = surface::surface(self.ground.surface).leave_height;
        let n = self.normal;
        // In VU0's arithmetic (`0x13D220`–`0x13D2D4`): the scale × (the lean
        // × 45) along the side, the segment's ends from there.
        use crate::fpu::{add3, mul, scale3};
        let at = add3(target, scale3(self.ground.side, mul(self.size(), mul(self.smooth.lean.value, 45.0))));
        let from = add3(at, scale3(n, -100.0));
        let to = add3(at, scale3(n, 200.0));
        // The query's segment (`0x32DBC8`'s `vsub`), which the refine
        // solves along.
        let seg = Vec3::new(crate::fpu::sub(to.x, from.x), crate::fpu::sub(to.y, from.y), crate::fpu::sub(to.z, from.z));
        self.pos = target;
        // From 100 below to 200 above, against the rider's near set
        // (`world_segment_hits` with the segments' cache): those within 73°
        // of the old normal first, then the one nearest 50 above, then an
        // instance's over a patch's and the lower id.
        let mut hits = Vec::new();
        world.near_segment_hits_along(&self.contacts.near, &mut self.contacts.segment_cache, from, n, 300.0, seg, &mut hits);
        let Some(hit) = hits.into_iter().min_by(|a, b| {
            let key = |h: &crate::collide::Hit| (h.outward.dot(n) < 0.3, (h.t - 150.0).abs(), world.pick_rank(h.tri));
            let (ka, kb) = (key(a), key(b));
            ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then(ka.2.cmp(&kb.2))
        }) else {
            (self.normal, self.ground.surface, self.ground.patch, self.ground.vel) = (Vec3::Z, 0, None, Vec3::ZERO);
            self.set_ground_side();
            self.ground_bounce(rel, bounce);
            return false;
        };
        self.ground.patch = world.patch_hit(&hit, from, seg).map(|(id, u, v, _)| (id, u, v));
        // The ground's velocity: its object's motion at the hit (`+0x154`).
        self.ground.vel = world.motion(hit.tri, hit.copy, hit.point);
        // The height and the lateral distance in VU0's arithmetic
        // (`0x13D750`–`0x13D7EC`): the probe point less the hit, along the
        // hit's normal.
        let off = crate::fpu::sub3(at, hit.point);
        let h = crate::fpu::dot3(off, hit.outward);
        let surface = world.tris[hit.tri as usize].surface;
        self.ground_mode.height = h;
        let across = crate::fpu::sub3(off, scale3(hit.outward, h));
        self.ground.probe_lateral = crate::fpu::sqrt(crate::fpu::dot3(across, across));
        self.normal = hit.outward;
        self.ground.point = hit.point;
        self.set_ground_side();
        self.ground.surface = surface;
        self.ground.location = world.tris[hit.tri as usize].location;
        let flags = world.patch_flags(hit.tri);
        if flags != 0xFFFF {
            self.ground.flags = flags;
        }
        self.ground_bounce(rel, bounce);
        // Higher than P[4] with `+0x308` 0 (the button code's), the
        // board stays on and the step ends there (`0x13ED4C`: only no
        // contact leaves then).
        if h > leave && !self.boosts.lets_go {
            self.ground_mode.held_on = true;
            return true;
        }
        h <= leave
    }

    /// After the probe (`0x13EBF4`), on the ground's new surface unless
    /// powder or 13: the velocity relative to the old ground (`rel`, the
    /// step's after its integration) loses 40% of its part along the new
    /// normal (the change's Z at least −40 cm/s) and is put back to its
    /// speed; the velocity is that on the new ground's (`+0x3D0`, as the
    /// probe left it).
    pub(super) fn ground_bounce(&mut self, rel: Vec3, (share, cap): (f32, f32)) {
        if surface::is_powder(self.ground.surface) || self.ground.surface == 13 {
            return;
        }
        // In the game's arithmetic (`0x13EC18`–`0x13ED24`).
        use crate::fpu::{add3, dot3, fdiv, mul, scale3, vlen};
        let n = self.normal;
        let into = dot3(rel, n);
        let speed = vlen(rel);
        let mut lost = scale3(n, mul(into, share));
        if lost.z < cap {
            lost.z = cap;
        }
        let mut rel = add3(rel, lost);
        let len = vlen(rel);
        if len != 0.0 {
            rel = scale3(rel, fdiv(speed, len));
        }
        self.vel = add3(self.ground.vel, rel);
    }

    /// The touchdown (`air_touchdown`, `0x139C88`, after each air step).
    /// The contact (`air_contact`, `0x13A7B0`) is the hit nearest 30 cm
    /// above the posed `board_rootg` on a segment along the drawn up
    /// (`Rider+0x180`), 200 cm below the bone to 200 cm above it
    /// ([`Posed::bone`], the last pose's; the pick value 0.575); at or above
    /// the bone, with the board moving into the
    /// surface's outward side (the normal as the game's query reports it,
    /// so an overhang's underside met from below isn't landed on), it lands. A board the air anims hold up (the fall clips: 16–26
    /// cm over the root) lands with the root that far under the snow; the
    /// game leaves the root where it is unless deeper than the surface's long
    /// spring length (record float 6, unscaled), lifting it by the rest. The
    /// surface takes away its share of the speed into the ground and caps
    /// what's left (powder); none is given back along the slope. No slope is
    /// too steep. Without the anims the root stands in for the bone and is
    /// put on the surface. On a patch with flag bit 1 it's a reset instead
    /// (the surfaces' own reset float 17 is never set in a race).
    pub(super) fn land(&mut self, world: &CollisionWorld, ev: &mut Events) {
        use crate::fpu::{add3, dot3, fsub, scale3, sub3, vlen};
        // Along the rider's up now, through the board root as the last
        // pose left it.
        let (up, at) = match self.posed.bone_at {
            Some((at, up)) => (up, at),
            None => (self.normal, self.pos),
        };
        // `air_contact`'s pick (`world_segment_pick`, `0x333D98`, on the
        // rider's near set with the segments' cache): of the
        // segment's hits, the one whose fraction from the bottom is nearest
        // 0.575 (30 cm above the bone); on a tie an object's over the
        // terrain's, then the lower id. Below the bone (a fraction under
        // 0.5), no landing. On a patch the fraction is the flat triangle's,
        // which the refine onto the curved patch leaves as it was
        // ([`CollisionWorld::on_surface`]): the board lands where the grid
        // reaches it, up to a few cm before the curved snow does.
        // The segment (`0x13A7F8`–`0x13A870`): the bone ∓ the up × 200,
        // its own end − start the refine solves along.
        let reach = scale3(up, 200.0);
        let (from, to) = (sub3(at, reach), add3(at, reach));
        let seg = sub3(to, from);
        let mut hits = Vec::new();
        world.near_segment_hits_along(&self.contacts.near, &mut self.contacts.segment_cache, from, up, 400.0, seg, &mut hits);
        let Some(hit) = hits.into_iter().min_by(|a, b| {
            let key = |h: &crate::collide::Hit| ((h.t - 230.0).abs(), world.pick_rank(h.tri));
            let (ka, kb) = (key(a), key(b));
            ka.0.total_cmp(&kb.0).then(ka.1.cmp(&kb.1))
        }) else {
            return;
        };
        if hit.t < 200.0 {
            return;
        }
        // The surface's own outward normal, as the game's query reports it
        // (terrain: up on the snow); moving out of it (an overhang's
        // underside, met from below), no landing. Into it as it moves: its
        // object's motion at the hit (`air_contact` asks its `+0x154`).
        let n = hit.outward;
        let ground = world.motion(hit.tri, hit.copy, hit.point);
        let into = dot3(sub3(self.vel, ground), n);
        if into >= 0.0 {
            return;
        }
        // The speed at the touchdown (`0x139D54`), a clean landing's puff.
        let speed = vlen(self.vel);
        // Out of the air state (`state_air_exit`, from `air_touchdown` in
        // state 5): the drawn rotation into the frame, before the lift.
        // (Not the wobble's, state 3, nor the fall's or the crouch's.)
        if !self.fall.falling && !self.states.crouch_air && self.anim.wobble.is_none() {
            self.air_exit();
            self.air.exited = true;
        }
        // On a patch whose flags have bit 1 it's no landing but a fall back
        // to the path (`rider_reset_to_path(…, 1)`).
        let flags = world.patch_flags(hit.tri);
        // `air_touchdown` resets there (`0x139DD8`) and leaves, before
        // `rider_bounds` and the body's walls (`0x13A790`).
        if flags != 0xFFFF && flags & 2 != 0 {
            self.ground.flags = flags;
            ev.reset_ground = true;
            ev.reset_touchdown = true;
            self.reset_to_path(1);
            return;
        }
        self.ground.surface = world.tris[hit.tri as usize].surface;
        self.ground.point = hit.point;
        self.ground.vel = ground;
        self.ground.location = world.tris[hit.tri as usize].location;
        // The ground instance the effects sample: the patch landed on and
        // the (s, t) there, or none on anything else (`0x139E98`–`0x139ED8`:
        // `Rider+0x430` the patch's id or −1, `+0xAAC`, `+0xAB0`).
        self.ground.patch = world.patch_hit(&hit, from, seg).map(|(id, u, v, _)| (id, u, v));
        let s = surface::surface(self.ground.surface);
        // In the game's arithmetic (`0x139DE8`–`0x139F9C`, `0x13A0C0`–
        // `0x13A148`): the lift out by the depth past the spring's long
        // length, the velocity into the ground × the surface's share taken
        // away (n × −into, then × the share), what's left into it held to
        // the surface's most, the normal (and the last one, `+0x380`, with
        // it), the ground's forward and side, the height.
        let height = match self.posed.bone {
            Some(_) => {
                let depth = fsub(dot3(sub3(hit.point, self.pos), n), s.spring[1]);
                if 0.0 < depth {
                    self.rider_move(scale3(n, depth));
                }
                dot3(sub3(self.pos, hit.point), n)
            }
            None => {
                self.pos = hit.point;
                0.0
            }
        };
        self.vel = add3(self.vel, scale3(scale3(n, -into), s.land[0]));
        let left = -dot3(self.vel, n);
        if s.land[1] < left {
            self.vel = add3(self.vel, scale3(n, fsub(left, s.land[1])));
        }
        self.normal = n;
        self.ground.prev_normal = n;
        // The ground's forward and side (`+0x3A0`, `+0x3B0`) from the frame
        // as the air's exit left it and the hit's normal, which the first
        // ground step's probe moves sideways along by the lean.
        self.set_ground_side();
        self.grounded = true;
        self.ground_mode.height = height;
        // State 10's clean touchdown enters riding (`air_touchdown`), and
        // so does the wobble's (state 3 in the air): every state but the
        // Uber grind (0xC), the crouch (2) and an air press goes to riding
        // (`0x13A5D0`), whatever its anim (Intimidator's rider 2 at 479,
        // 30 ticks into the 47 of stumble 0x3A).
        self.finish = None;
        self.anim.wobble = None;
        ev.landed = Some(-into);
        ev.landing_puff = Some(PuffAsk { strength: speed, place: hit.point, normal: n });
    }

    /// The speed held to the cap (`+0x2E4`).
    pub(super) fn hold_to_cap(&mut self) {
        // In the game's arithmetic (`rail_post_step`'s end, `0x13BFA8`, as
        // the ground's): the VU0's length, the EE's quotient, `vmulx`.
        use crate::fpu::{fdiv, scale3, vlen};
        let speed = vlen(self.vel);
        if self.boosts.cap < speed {
            self.vel = scale3(self.vel, fdiv(self.boosts.cap, speed));
        }
    }
}

/// The bounce after the probe (`0x13EC18`): the share of the velocity into
/// the new normal added (−0.4) and the least Z of that change (−40 cm/s).
pub(super) const BOUNCE: (f32, f32) = (-0.4, -40.0);

/// The bounce for a piece of a tick (the `logic-rate` mod's,
/// [`Tuning::ground_substeps`]): what stays of the speed into the ground
/// over `pieces` probes as over the game's one, 0.6^(1/pieces) a probe, and
/// the cap shared out between them. [`BOUNCE`] for 1.
pub(super) fn bounce_for(pieces: u32) -> (f32, f32) {
    if pieces <= 1 {
        return BOUNCE;
    }
    let p = f64::from(pieces);
    let kept = (1.0 + f64::from(BOUNCE.0)).powf(1.0 / p);
    ((kept - 1.0) as f32, (f64::from(BOUNCE.1) / p) as f32)
}
