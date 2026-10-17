//! Physics mode 1, the air (`ride_air_step`): the landing predictor, the turn
//! toward the landing, the wall turn, the touchdown and the air's post-step.

use super::*;

/// The landing predictor (the AirPredictor at `Rider+0x788`): from the
/// takeoff it flies the flight ahead in stretches, each tested against the
/// world with one straight segment, a little more each tick, until it meets
/// ground the rider comes down on.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Predictor {
    /// `+0xAC`: 0 searching, 1 found, 2 searching again (past 60 s), 3 none.
    pub status: u8,
    /// The search's flight (`+0x50`, `+0x60`) and its time (`+0x98`; the
    /// landing's once found), and the time now (`+0xA0`), both from the
    /// start.
    pub(super) pos: Vec3,
    pub(super) vel: Vec3,
    pub time: f32,
    pub now: f32,
    /// The time of the flight's highest point (`+0x9C`): the search's time
    /// after the last of its steps that didn't lower the flight (0 from the
    /// start, `0x113198`; kept by a search again). The music's big air
    /// reads it.
    pub apex: f32,
    /// The landing: the point (`+0x00`), the velocity coming in (`+0x10`),
    /// the normal (`+0x20`) and the surface (`+0x90`).
    pub point: Vec3,
    pub dir: Vec3,
    pub normal: Vec3,
    pub surface: u16,
    /// The landing patch's flags (`+0x94`, [`CollisionWorld::patch_flags`]):
    /// 0xFFFF on an instance, searching again, or with none.
    pub flags: u16,
    /// The landing's patch: its id (`+0x30`) and the (u, v) the search's
    /// query reports there (`+0x34`, `+0x38`, the game's (s, t) as (v, u):
    /// the grid cell's centre, [`CollisionWorld::patch_cell`]); `None` (−1)
    /// from the start (`predictor_clear`) and when a landing is found on
    /// anything else or searching again. A restart leaves it, so a search
    /// given up keeps the last landing's (the effects read it with status
    /// 1 or 3: the ground colour in the air).
    pub patch: Option<(u32, f32, f32)>,
    /// The rider's own flight (`+0x70`, `+0x80`) and its time (`+0xA4`):
    /// set where the search starts or starts again, stepped in whole 1/60 s
    /// steps as the time now passes it (`air_predictor_step`), the rider's
    /// place and velocity in the air taken from it.
    pub flight_pos: Vec3,
    pub flight_vel: Vec3,
    pub flight_t: f32,
    /// The flight set (a start, a restart or a resume); a predictor never
    /// started takes the rider's own place and velocity as it first flies.
    pub flying: bool,
}

/// A step of the flight (`air_substep`, `0x1139A0`, 1/60 s): the position
/// takes the velocity × 0.016666668, which then gains its horizontal part
/// × −0.0033333336 (a drag of 1/300 a step) and gravity, −14.166667 a step
/// while rising, −31.666668 falling (850 and 1,900 cm/s²), held to the
/// speed cap; its speed. In the EE's arithmetic (VU0 macro ops and the
/// FPU, both rounding toward zero, [`crate::fpu`]): over a flight of a few
/// seconds rounding to nearest moves the search's segments by centimetres,
/// enough to miss what the game's meets (Metro City's flight at 4110, a
/// car's edge 21 cm above the snow; `docs/traces.md`). Its constants are
/// `f`'s ([`Tuning::flight_step`]: the game's at 60).
fn flight_substep(pos: &mut Vec3, vel: &mut Vec3, t: &Tuning, f: &FlightStep) -> f32 {
    use crate::fpu::{add, chop, mul};
    let step = f.step;
    *pos = Vec3::new(add(pos.x, mul(vel.x, step)), add(pos.y, mul(vel.y, step)), add(pos.z, mul(vel.z, step)));
    let drag = f.drag;
    let g = if 0.0 < vel.z { f.rise } else { f.fall };
    *vel = Vec3::new(add(vel.x, mul(vel.x, drag)), add(vel.y, mul(vel.y, drag)), add(vel.z, g));
    let squared = add(add(mul(vel.x, vel.x), mul(vel.y, vel.y)), mul(vel.z, vel.z));
    let speed = chop(f64::from(squared).sqrt());
    if t.speed_cap < speed {
        // The cap ÷ the length by the EE's `div.s` (`0x113A74`), rounded to
        // nearest, then `vmulx`.
        let s = crate::fpu::fdiv(t.speed_cap, speed);
        *vel = Vec3::new(mul(vel.x, s), mul(vel.y, s), mul(vel.z, s));
        return t.speed_cap;
    }
    speed
}

impl Predictor {
    /// Started (`0x1135B8`: `0x113198` clears it, `0x113618` sets the
    /// search going from here).
    pub fn start(pos: Vec3, vel: Vec3) -> Self {
        Predictor { pos, vel, normal: Vec3::Z, flags: 0xFFFF, flight_pos: pos, flight_vel: vel, flying: true, ..Predictor::default() }
    }

    /// For a replay resyncing in the air: the search as the game's stands,
    /// its time now `now` and its search `time` ahead (the game's `+0xA0`,
    /// `+0x98`), its flight carried on from the rider's `pos`, `vel` to
    /// that time in the search's own 1/60 s steps, so its next stretch
    /// starts where the game's does.
    pub fn resume(&mut self, pos: Vec3, vel: Vec3, now: f32, time: f32, t: &Tuning) {
        (self.status, self.pos, self.vel, self.now, self.time) = (0, pos, vel, now, now);
        (self.flight_pos, self.flight_vel, self.flight_t, self.flying) = (pos, vel, now, true);
        let f = t.flight_step();
        let step = if f == FlightStep::GAME { 1.0 / 60.0 } else { f.step };
        while self.time + 0.5 * step < time {
            self.time += step;
            let z = self.pos.z;
            flight_substep(&mut self.pos, &mut self.vel, t, &f);
            if z <= self.pos.z {
                self.apex = self.time;
            }
        }
    }

    /// The search again from here (`0x113618`): searching, its time now.
    fn restart(&mut self, pos: Vec3, vel: Vec3) {
        (self.status, self.pos, self.vel, self.time) = (0, pos, vel, self.now);
        (self.flight_pos, self.flight_vel, self.flying) = (pos, vel, true);
    }

    /// A stretch of the search (`0x113200`): the flight in 1/60 s steps
    /// until its velocity has turned more than 8.1° (cos 0.99) or past 81
    /// steps (270,000 / the speed cap), noting the time of each step that
    /// leaves it no lower (the highest point), then one segment from the end back
    /// to the start, 2% longer at each end: the hit whose fraction is
    /// nearest 1 (the segment's end, so the stretch's start: the first
    /// surface the flight meets), met moving into it, is the landing, its
    /// time backed off by the hit's share of the stretch and its velocity
    /// between the two ends.
    fn search(&mut self, world: &CollisionWorld, t: &Tuning) {
        // In the game's arithmetic, op by op (`0x113200`–`0x1135B0`).
        use crate::fpu::{add3, dot3, fadd, fdiv, fsub, mul, scale3, sub3, vrsqrt};
        let (start, v_start) = (self.pos, self.vel);
        let dir0 = scale3(v_start, vrsqrt(dot3(v_start, v_start)));
        let fs = t.flight_step();
        let budget = mul(fdiv(270_000.0, t.speed_cap), fs.stretch);
        let mut steps = 0.0;
        loop {
            let z = self.pos.z;
            self.time = fadd(self.time, fs.step);
            steps = fadd(steps, 1.0);
            let speed = flight_substep(&mut self.pos, &mut self.vel, t, &fs);
            if z <= self.pos.z {
                self.apex = self.time;
            }
            if budget < steps || dot3(dir0, self.vel) < mul(speed, 0.99) {
                break;
            }
        }
        let d = scale3(sub3(self.pos, start), 0.02);
        let (from, to) = (add3(self.pos, d), sub3(start, d));
        let seg = sub3(to, from);
        let len = from.distance(to);
        if len <= 0.0 {
            return;
        }
        // The query is two-sided: `0x32DBC8` clears its `+0x08`, so
        // `patch_segment_hit` and `mesh_query` skip no triangle by its
        // facing (the 1 it is passed is its `+0x00`, the fine grid). Of
        // the hits the query keeps the one whose fraction is nearest 1
        // (`0x335840`, `world_query_pick`), on a tie an instance's, then
        // the lower id; by its own facing (`Hit::outward`) it is a landing
        // if the flight meets its front, else the search goes on (det-g's
        // rider 2 at 5786, through the back of a patch before the fronts
        // below it; `docs/traces.md`). Searching again, the query meets
        // instances only, tagged parts and untagged (`0x337388`), never
        // the terrain.
        let mut hits = Vec::new();
        let again = self.status == 2;
        if again {
            world.raycast_all_instances(from, (to - from) / len, len, &mut hits);
        } else {
            world.raycast_all(from, (to - from) / len, len, &mut hits);
        }
        // A patch gives the query one hit, the first of its triangles met
        // in grid order (`world_query_pick`
        // with no cache, `patch_segment_hit`), each triangle as
        // `segquery_triangle` meets it (`0x32DF98`): the fraction, point
        // and stored normal in the game's arithmetic, and its own inside
        // test (the port's ray finds the candidates).
        let mut met: Vec<(f32, Hit)> = Vec::with_capacity(hits.len());
        for h in hits {
            match world.segquery_patch(h.tri, from, seg) {
                Some((f, point, n)) => met.push((f, Hit { point, normal: n, face_normal: n, outward: n, ..h })),
                None if world.patch_cell(&h).is_none() => met.push((h.t / len, h)),
                None => {}
            }
        }
        let mut kept: Vec<Hit> = met.iter().map(|(_, h)| *h).collect();
        world.one_hit_a_patch(&mut kept, from.min(to), from.max(to));
        met.retain(|(_, h)| kept.iter().any(|k| k.tri == h.tri && k.copy == h.copy));
        // `world_query_pick` (`0x336318`): the fraction nearest the
        // query's value, 1.
        if let Some((f, hit)) = world.pick_nearest(met, |(f, _)| *f, |(_, h)| h.tri, 1.0) {
            let normal = hit.outward;
            if dot3(d, normal) < 0.0 {
                self.point = hit.point;
                self.time = fsub(self.time, mul(steps, mul(f, fs.step)));
                self.dir = add3(scale3(v_start, f), scale3(self.vel, fsub(1.0, f)));
                (self.status, self.normal, self.surface) = if again { (3, Vec3::Z, 0xD) } else { (1, normal, world.tris[hit.tri as usize].surface) };
                self.flags = if again { 0xFFFF } else { world.patch_flags(hit.tri) };
                self.patch = if again { None } else { world.patch_cell(&hit) };
            }
        }
    }

    /// The search's part of a tick in the air (`air_predictor_step`,
    /// `0x113648`), from the rider's flight at `pos`, `vel`: past 60 s of
    /// search it starts again once (the second time, nothing); a landing
    /// passed 0.2 s ago without touching down is searched for again; while
    /// searching, a stretch, and more until the search is a tick ahead.
    pub fn step(&mut self, dt: f32, world: &CollisionWorld, t: &Tuning, pos: Vec3, vel: Vec3) -> (Vec3, Vec3) {
        self.search_step(dt, world, t, pos, vel);
        if !self.flying {
            (self.flight_pos, self.flight_vel, self.flight_t, self.flying) = (pos, vel, self.now, true);
        }
        let flown = self.fly(dt, t);
        self.now = crate::fpu::fadd(self.now, dt);
        flown
    }

    /// The flight's part (`0x113804`–`0x1138FC`): the time left, the time
    /// now less the flight's plus the step (`sub.s`, `add.s`), flown in
    /// whole 1/60 s steps (`air_substep`); over 0.01 of a step left, a step
    /// more flown aside and the place and velocity its share (× 59.999996)
    /// of the way to it (`vmulx`, `vadd`), else the flight's own.
    fn fly(&mut self, dt: f32, t: &Tuning) -> (Vec3, Vec3) {
        use crate::fpu::{add3, fadd, fsub, mul, scale3};
        let fs = t.flight_step();
        let mut left = fadd(fsub(self.now, self.flight_t), dt);
        while fs.step <= left {
            left = fsub(left, fs.step);
            flight_substep(&mut self.flight_pos, &mut self.flight_vel, t, &fs);
            self.flight_t = fadd(self.flight_t, fs.step);
        }
        if fs.aside < left {
            let (mut p, mut v) = (self.flight_pos, self.flight_vel);
            flight_substep(&mut p, &mut v, t, &fs);
            let f = mul(left, fs.per_second);
            let g = fsub(1.0, f);
            (add3(scale3(p, f), scale3(self.flight_pos, g)), add3(scale3(v, f), scale3(self.flight_vel, g)))
        } else {
            (self.flight_pos, self.flight_vel)
        }
    }

    /// [`Predictor::step`]'s search.
    fn search_step(&mut self, dt: f32, world: &CollisionWorld, t: &Tuning, pos: Vec3, vel: Vec3) {
        if self.time > 60.0 {
            if self.status == 2 {
                (self.status, self.point, self.dir, self.normal, self.surface) = (3, Vec3::ZERO, Vec3::X, Vec3::Z, 0xD);
            } else {
                self.restart(pos, vel);
                self.status = 2;
            }
        } else {
            if self.status == 1 && crate::fpu::fsub(self.time, self.now) < -0.2 {
                self.restart(pos, vel);
            }
            if matches!(self.status, 0 | 2) {
                let s = self.status;
                self.search(world, t);
                while self.status == s && self.time < crate::fpu::fadd(self.now, dt) {
                    self.search(world, t);
                }
            }
        }
    }

    /// The time to the landing, or to how far the search has got
    /// (`+0x98` − `+0xA0`; what the AI and the camera read).
    pub fn time_left(&self) -> f32 {
        self.time - self.now
    }
}

impl Board {
    /// The landing predictor started from here (`0x1135B8`: at every
    /// takeoff and change of physics mode), nothing searched yet.
    pub fn predict(&mut self) {
        self.landing.predictor = Predictor::start(self.pos, self.vel);
        self.sync_prediction();
    }

    /// As [`Board::predict`] but from 5 cm above the root, then up to
    /// `searches` stretches searched at once (`0x139548`, the drop from a
    /// stall spot: 8).
    pub fn predict_ahead(&mut self, world: &CollisionWorld, t: &Tuning, searches: usize) {
        self.landing.predictor = Predictor::start(self.pos + Vec3::Z * 5.0, self.vel);
        for _ in 0..searches {
            if self.landing.predictor.status != 0 {
                break;
            }
            self.landing.predictor.search(world, t);
        }
        self.sync_prediction();
    }

    /// The landing as found: its air time, normal, direction and surface.
    pub(super) fn sync_prediction(&mut self) {
        let p = &self.landing.predictor;
        (self.landing.at, self.landing.predicted) = if p.status == 1 { (Some(p.time), Some((p.normal, p.dir, p.surface))) } else { (None, None) };
    }

    /// Turning toward the landing (`ride_air_step` step 4): with a landing
    /// predicted on a patch whose flags have bit 3, not on surface 0x12 nor
    /// an instance (flags 0xFFFF; the surface record's float 17, a reset
    /// surface, is never set in a race), [`Board::air_orient`] at most
    /// 1.396 rad/s. Only the up turns, unless the landing is steep (its
    /// normal's z under 0.3) or the flight left a stall's arc, and never
    /// while spinning (the adjustment past 5°); then the forward also turns
    /// onto the landing's direction (or its reverse, whichever is nearer).
    pub(super) fn orient_to_landing(&mut self) {
        let p = &self.landing.predictor;
        if !matches!(p.status, 1 | 3) || p.surface == 0x12 || p.flags == 0xFFFF || p.flags & 8 == 0 {
            return;
        }
        let (n, d) = (p.normal, p.dir);
        // The direction's test (`0x139BE4`) sums the VU0's lanes.
        let dir = if !self.air.spinning && (n.z < 0.3 || self.air.from_arc) {
            if crate::fpu::dot3(d, self.heading) < 0.0 { crate::fpu::scale3(d, -1.0) } else { d }
        } else {
            Vec3::ZERO
        };
        // `air_orient` turns the root quaternion +0x120, independently
        // of the drawn-up copy that `ride_air_step` left in +0x370, at
        // most 1.3962636 rad/s × the time scale (`gp−0x71C8`).
        self.air_orient_root(n, dir, self.landing_fraction(), crate::fpu::mul(self.time_scale, 1.396_263_6));
    }

    /// The share of the turn left a second (`ride_air_step`, `0x139B14`):
    /// the time scale over the time to the landing (`div.s`), or the time
    /// scale × 59.999996 (`gp−0x71CC`) once less than 0.016666668 is left
    /// (or it's past).
    pub(super) fn landing_fraction(&self) -> f32 {
        let left = crate::fpu::fsub(self.landing.predictor.time, self.landing.predictor.now);
        if 0.016_666_668 <= left { crate::fpu::fdiv(self.time_scale, left) } else { crate::fpu::mul(self.time_scale, 59.999_996) }
    }

    /// `rider_wall_turn_check` (`0x114DB8`): with a landing predicted, the
    /// rider would come down facing against it. N and D are the landing's
    /// normal and direction (on surface 0x12 the rider's up and velocity);
    /// with the rider's up on N's side, its forward along the velocity at
    /// most 277.8 cm/s and along N at most 0.9, and the forward in N's plane
    /// not along D's part in it.
    /// `rider_wall_turn` (`0x1065B0`), on the ground against a wall or an
    /// object with normal `n`: with t = up × n (normalised) and w = up × t
    /// (into it), the heading's angle θ from w toward t; it turns about the
    /// up away from the wall, at most 20° a call, until |θ| reaches 110°.
    ///
    /// Op by op (`0x1065CC`–`0x106808`): the up is the frame's (`+0x1C0`),
    /// t by `vopmula`/`vopmsub` and `vrsqrt` (the zero vector staying zero:
    /// the VU0's 1/√0 is its largest float), θ = atan2(forward · t,
    /// forward · w) with the frame's forward (`+0x1B0`); the turn r goes
    /// on the root's rotation on the right, q ⊗ (up × sin(−r/2), cos(−r/2))
    /// (`math_sincos`), and every caller then `rider_sync_frame`s it,
    /// which this does.
    pub fn wall_turn(&mut self, n: Vec3) {
        use crate::fpu::{atan2, cross3, dot3, fsub, mul, quat_mul, scale3, sincos, vrsqrt};
        const TURNED: f32 = 1.919_862_4;
        const STEP: f32 = 0.349_065_9;
        let up = self.up;
        let t = cross3(up, n);
        let tt = dot3(t, t);
        let t = if tt == 0.0 { Vec3::ZERO } else { scale3(t, vrsqrt(tt)) };
        let w = cross3(up, t);
        let theta = atan2(dot3(self.heading, t), dot3(self.heading, w));
        let r = if 0.0 < theta {
            let f = fsub(TURNED, theta);
            if 0.0 <= f { f.min(STEP) } else { 0.0 }
        } else {
            let f = fsub(-TURNED, theta);
            if -STEP <= f { f.min(0.0) } else { -STEP }
        };
        let mut q = Vec4::from(self.frame_quat());
        if r != 0.0 {
            let (s, c) = sincos(mul(-r, 0.5));
            q = quat_mul(q, Vec4::new(mul(s, up.x), mul(s, up.y), mul(s, up.z), c));
        }
        self.sync_frame(Quat::from_vec4(q));
    }

    /// The wall turn on the frame (`rider_wall_turn_check` turning,
    /// `0x114DB8`): the root moves by twice the hips bone's local
    /// translation (× the model's scale, its height dropped) turned by the
    /// root's rotation (`+0x120`: along its side and forward), the stance
    /// switches (`rider_switch_stance`; the root itself doesn't turn, so
    /// with the π the air adds to the drawn spin the drawn rider turns round
    /// to face the landing) and the predictor starts again from there. The
    /// game turns the model round in its root bones (`anim_turn_roots`), so
    /// its hips' translation holds that turn, as the pose's pivot does.
    pub fn wall_turn_round(&mut self) {
        // In the game's arithmetic (`0x115030`–`0x115120`): the hips' local
        // place (the stance's half turn of the roots in it) with its height
        // 0, × 2 (`vmulx`), turned by the root's rotation, added to the
        // place; then `rider_sync_frame` on the rotation as it stands.
        use crate::fpu::{add3, quat_rotate, scale3};
        let h = self.posed.hips_pivot;
        let h = Vec3::new(h.x, h.y, 0.0);
        let q = Vec4::from(self.frame_quat());
        self.pos = add3(self.pos, quat_rotate(q, scale3(h, 2.0)));
        self.sync_frame(Quat::from_vec4(q));
        self.switch_stance();
        self.predict();
    }

    /// `rider_wall_turn_check` (`0x114DB8`): with a landing predicted (N
    /// its normal, D its direction; on surface 0x12 the drawn up and the
    /// velocity), whether the drawn rider (`Rider+0x180` up, `+0x170`
    /// forward: the last pose's, the trick's rotation in it) would come down
    /// facing against the landing (the last pose's matrix, the lean's tilt
    /// in it; without a pose, the frame turned by the drawn rotation): up
    /// on N's side, forward along the
    /// velocity at most 277.8 cm/s and along N at most 0.9, and its part in
    /// N's plane not along D's. The game's air state checks before the
    /// physics, so the frame, velocity and landing are those before this
    /// step's ([`StateFlags::before_physics`]).
    pub fn wall_turn_check(&self) -> bool {
        let (heading, normal, vel, predicted) = self.states.before_physics;
        let Some((n, d, surface)) = predicted else { return false };
        let drawn = self.posed.model_rot.map_or_else(|| crate::crash::Axes::drawn(heading, normal, self.air.drawn[0], self.air.drawn[1], self.air.drawn_share), crate::crash::Axes::model);
        let up = drawn.up;
        let (n, d) = if surface == 0x12 { (up, vel) } else { (n, d) };
        let fwd = drawn.forward;
        if up.dot(n) < 0.0 || fwd.dot(vel) > 277.777_77 {
            return false;
        }
        let g = fwd.dot(n);
        if g > 0.9 {
            return false;
        }
        // (A direction with no part in the plane would make the game's
        // normalising divide by zero: no turn.)
        let (a, b) = (fwd - n * g, d - n * d.dot(n));
        a.length() > 1e-3 && b.length() > 1e-3 && a.dot(b) <= 0.0
    }

    /// The ground spin's step (`ride_ground_step`, after the turn): the angle
    /// θ from the board's nose to its travel in the ground plane (from its
    /// tail with the stance flag) sets what's left to turn in the spin's
    /// direction to the next line-up, nose or tail (π − θ the spin's way,
    /// else back by θ); while the spin is faster than π rad/s it's half a
    /// turn more, the spin easing off by 8.2 rad/s². Within 15° the spin
    /// stops; otherwise the board turns by what's left × 8.2 / (π/4) rad/s,
    /// at most 8.2, combined with the ordinary `turn`.
    ///
    /// Op by op (`0x13E710`–`0x13EA64`): the velocity's part in the ground
    /// plane (`v − n (v · n)`, the VU0's), θ = atan2 of its dots with the
    /// ground's side and forward as the last probe left them (`+0x3B0`,
    /// `+0x3A0`; both negated with the stance flag); the wrap of π − θ by
    /// (a × 0.15915494 + 0.5) floored (`cvt.w.s`, less 1 when above) ×
    /// 6.2831855; the rate's share × (8.203049 / 0.78539824), held to
    /// ±8.203049, × −dt; all in the EE's `add.s`/`mul.s`/`div.s`.
    pub(super) fn spin_on(&mut self, turn: f32, v: Vec3, n: Vec3, dt: f32) -> f32 {
        use crate::fpu::{dot3, fadd, fdiv, fsub, mul, scale3, sub3};
        const RATE: f32 = 8.203_049;
        let s = self.ground_spin;
        if s == 0.0 {
            return turn;
        }
        let rel = sub3(v, scale3(n, dot3(v, n)));
        let (x, y) = (dot3(rel, self.ground.fwd), dot3(rel, self.ground.side));
        let (x, y) = if self.stance() { (-x, -y) } else { (x, y) };
        let theta = crate::fpu::atan2(y, x);
        let mut left = if 0.0 < mul(theta, s) {
            let a = fsub(PI, theta);
            let k = fadd(mul(a, 0.159_154_94), 0.5);
            let mut f = k.trunc();
            if k < f {
                f = fsub(f, 1.0);
            }
            fsub(a, mul(f, 6.283_185_5))
        } else {
            -theta
        };
        if PI < s.abs() {
            left = if left < 0.0 { fadd(left, -PI) } else { fadd(left, PI) };
            let step = mul(RATE, dt);
            self.ground_spin = if step < s {
                fsub(s, step)
            } else if s < -step {
                fadd(s, step)
            } else {
                0.0
            };
        }
        if left.abs() < 0.261_799_42 {
            self.ground_spin = 0.0;
            return turn;
        }
        let rate = mul(left, fdiv(RATE, 0.785_398_24));
        let rate = if -RATE <= rate { rate.min(RATE) } else { -RATE };
        let spin = mul(-dt, rate);
        if spin < 0.0 && turn < 0.0 {
            turn.min(spin)
        } else if 0.0 < spin && 0.0 < turn {
            turn.max(spin)
        } else {
            fadd(turn, spin)
        }
    }

    /// The air's post-step (`air_touchdown`, which `phys_post_step` runs at
    /// `0x121750`, after the tick's pose): the touchdown through the board
    /// root as this tick posed it (`air_contact`), then the body's walls
    /// (`air_body_collide`, the air's response even when just down). A rail
    /// in reach is caught in the next state step ([`Board::state_catch`]).
    pub fn air_post_step(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32, ev: &mut Events) {
        if self.air_touchdown(world, t, ev) {
            self.air_post_walls(world, t, dt, ev);
        }
    }

    /// The air's post-step up to the touchdown ([`Board::air_post_step`]):
    /// the tumble's or the rail's post-step, or the touchdown; whether the
    /// air's post-step goes on to the body's walls
    /// ([`Board::air_post_walls`]). The touchdown's tricks (its crash
    /// checks, `rider_crash` among them) come between, as `air_touchdown`
    /// runs them before `rider_bounds` and `air_body_collide`
    /// (`0x13A530`, `0x13A724`, `0x13A744`).
    pub fn air_touchdown(&mut self, world: &CollisionWorld, t: &Tuning, ev: &mut Events) -> bool {
        self.air.exited = false;
        if let Some(dt) = self.tumble_mode.post.take() {
            self.tumble_post_step(world, t, dt);
            // `tumble_ground_post`, `tumble_air_post`: `rider_bounds` after
            // the body's push.
            self.mark_bounds();
        } else if self.rails.post.is_some() || self.physics_mode() == crate::board::Mode::Arc {
            // `rail_post_step` begins with `rider_bounds`; the arc's
            // post-step (`0x139528`) is nothing else.
            self.mark_bounds();
        }
        if !std::mem::take(&mut self.air.post) {
            return false;
        }
        self.land(world, ev);
        !ev.reset_touchdown
    }

    /// The air's post-step after the touchdown and its tricks
    /// ([`Board::air_touchdown`]): `rider_bounds`, the body's walls, and a
    /// board down as the step's end leaves it.
    pub fn air_post_walls(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32, ev: &mut Events) {
        // `air_touchdown`: `rider_bounds` after the touchdown, before the
        // body's collision.
        self.mark_bounds();
        self.walls(world, t, true, ev);
        // (A rail is caught in the next state step: [`Board::state_catch`].)
        if self.grounded {
            // Down: as the step's end leaves a board on the ground.
            self.air_time = 0.0;
            self.ground_time = crate::fpu::add(self.ground_time, dt);
            self.landing.at = None;
            // The crouch state (2) stays on the snow (the touchdown changes
            // the physics mode, not the state): its next step is the
            // crouch's, not the riding state's first, so the landing anim
            // the touchdown started plays on (`state_crouch_input` leaves a
            // category-10 anim alone). That step's end clears the flag.
            (self.fall.falling, self.fall.wait) = (false, 0);
        }
    }

    /// Air physics after the state and checks (`ride_air_step`, `0x139A70`).
    /// Callers advance time and smooth aims; this does not run state input.
    pub(super) fn air_physics(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32) {
        // Copy the previous pose's drawn up +0x180 into normal +0x370;
        // keep the physics frame separate and clear ground velocity.
        self.normal = self.posed.drawn_up.or(self.posed.model_rot.map(|q| q * Vec3::Z)).unwrap_or(self.up);
        self.ground.vel = Vec3::ZERO;
        // `air_substep`: position uses the old velocity; weaker gravity
        // rising, horizontal drag, then predictor search and orientation.
        // The place and velocity the predictor's own flight's
        // (`air_predictor_step`): from where the search last started, so a
        // change since that didn't start it again (the ground post-step's
        // cap) goes.
        let (start, moved) = (self.pos, self.vel);
        let (place, vel) = self.landing.predictor.step(dt, world, t, start, moved);
        self.vel = vel;
        self.sync_prediction();
        self.orient_to_landing();
        // `rider_sync_frame` again at the step's end (`0x139C64`).
        self.sync_frame(self.frame_quat());
        self.pos = place;
        // Touchdown and body walls run after this tick's pose.
        self.air.post = true;
    }

    /// `state_air_exit`'s `air_apply_rotation` on the root (`0x134DD0`,
    /// then `rider_sync_frame`): the frame takes the drawn spin and flip for
    /// good, turned about the hips as the pose turns the model, so the
    /// root moves by the pivot's change; what the last pose placed stays
    /// where it is in the world (the model isn't moved: no `rider_move`).
    pub fn air_exit(&mut self) {
        // In the game's arithmetic (`air_apply_rotation` on `+0x110`,
        // `+0x120`, then `rider_sync_frame`), the hips' local place turned
        // with the stance's half turn of the roots, as the pose's; the
        // share eased once more (`exit_share`).
        let h = self.posed.hips_pivot;
        let (p, q) = air_apply_rotation(self.pos, Vec4::from(self.frame_quat()), Some(h), self.air.drawn, self.air.exit_share);
        let d = crate::fpu::sub3(p, self.pos);
        self.pos = p;
        self.sync_frame(Quat::from_vec4(q));
        self.posed.at += d;
        if let Some(body) = &mut self.posed.body {
            body.iter_mut().for_each(|s| *s -= d);
        }
        if let Some((hips, _)) = &mut self.posed.hips {
            *hips -= d;
        }
        if let Some(f) = &mut self.crash_start.last_frame {
            f.at -= d;
        }
        // The normal (`+0x370`) stays the drawn up the air step left in it.
        (self.air.drawn, self.air.drawn_share) = ([0.0; 2], 0.0);
    }

    /// The heading made square to the ground, as the port rides it, after
    /// a clean landing (the game's frame is left as the air's exit made it
    /// and eases on the ground).
    pub fn flatten_heading(&mut self) {
        if let Some(h) = flatten(self.heading, self.normal) {
            self.heading = h;
        }
    }
}
