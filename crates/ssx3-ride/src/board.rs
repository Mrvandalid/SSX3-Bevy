//! The board: one rider's movement, stepped at a fixed rate. Game space:
//! centimetres, cm/s, Z up.
//!
//! The model is rebuilt by observation, not from the game's code (PLAN.md §1).
//! Every constant lives in [`Tuning`]; the defaults are first guesses until they
//! are measured against PCSX2 (`docs/tuning/board.md`).
//!
//! On the ground the board integrates gravity, snow friction and air drag,
//! carves (the edge turns sideways speed into speed along the board) and
//! follows the ground with a downward probe: where the ground falls away faster
//! than gravity pulls the board down, the board leaves it. In the air it falls,
//! spins and lands on anything not too steep. A sphere around the rider's body
//! keeps it out of walls.

use glam::{Quat, Vec3};

use crate::collide::{CollisionWorld, Contact};

#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    /// cm/s².
    pub gravity: f32,
    /// Snow friction: deceleration = friction × the normal part of gravity.
    pub friction: f32,
    /// Air drag: deceleration = drag × speed² (speed in cm/s).
    pub drag: f32,
    /// Drag multiplier at full tuck.
    pub tuck_drag: f32,
    /// Push along the board while tucking below `tuck_push_speed` (cm/s², cm/s).
    pub tuck_push: f32,
    pub tuck_push_speed: f32,
    /// Extra deceleration at full brake (cm/s²).
    pub brake: f32,
    /// Turn rate standing still, and at `turn_fade_speed` and above (rad/s).
    pub turn_rate_slow: f32,
    pub turn_rate_fast: f32,
    pub turn_fade_speed: f32,
    /// How fast the edge absorbs sideways speed (1/s).
    pub grip: f32,
    /// Share of the absorbed sideways speed given back along the board.
    pub carve_keep: f32,
    /// Ollie speed off the ground, uncharged and fully charged (cm/s).
    pub jump_speed: f32,
    pub jump_speed_charged: f32,
    /// Seconds of crouch for a full charge.
    pub charge_time: f32,
    /// Spin rate in the air (rad/s).
    pub spin_rate: f32,
    /// How far the ground may fall away below the board's path in one step
    /// (cm) and still hold it. Larger is stickier; 0 is pure ballistics.
    pub stick: f32,
    /// The board follows the ground through a change of normal up to this
    /// angle per step (as a cosine); sharper is a wall.
    pub follow_cos: f32,
    /// Surfaces with a normal Z below this can't be landed on: they are walls.
    pub land_min_nz: f32,
    /// Share of the speed into the ground at a landing given back along the
    /// slope (0 is plain physics: all of it is lost).
    pub land_keep: f32,
    /// The rider's body for walls: a sphere this big, centred this high above the board (cm).
    pub body_radius: f32,
    pub body_height: f32,
    /// Share of the into-wall speed bounced back.
    pub wall_bounce: f32,
}

impl Default for Tuning {
    /// Unmeasured first guesses; see `docs/tuning/board.md`.
    fn default() -> Self {
        Tuning {
            gravity: 1400.0,
            friction: 0.04,
            drag: 1.5e-4,
            tuck_drag: 0.7,
            tuck_push: 300.0,
            tuck_push_speed: 600.0,
            brake: 900.0,
            turn_rate_slow: 2.2,
            turn_rate_fast: 1.1,
            turn_fade_speed: 2500.0,
            grip: 6.0,
            carve_keep: 0.85,
            jump_speed: 420.0,
            jump_speed_charged: 650.0,
            charge_time: 0.6,
            spin_rate: 9.0,
            stick: 3.0,
            follow_cos: 0.82,
            land_min_nz: 0.35,
            land_keep: 0.5,
            body_radius: 35.0,
            body_height: 90.0,
            wall_bounce: 0.1,
        }
    }
}

/// One step's controls. `steer` and `tuck`/`brake` are analogue.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    /// −1 (left) to 1 (right). In the air, spins.
    pub steer: f32,
    /// 0 to 1: crouch for speed.
    pub tuck: f32,
    /// 0 to 1.
    pub brake: f32,
    /// Held to crouch, released to ollie.
    pub jump: bool,
}

/// What happened during a step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Events {
    pub jumped: bool,
    /// Left the ground without jumping (off a lip or crest).
    pub launched: bool,
    /// Touched down, with the speed into the ground (cm/s).
    pub landed: Option<f32>,
    /// Hit a wall, with the speed into it (cm/s).
    pub wall: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    /// The point under the board's centre, on the ground while grounded.
    pub pos: Vec3,
    pub vel: Vec3,
    /// Unit vector along the board, nose first; in the ground plane while grounded.
    pub heading: Vec3,
    /// The ground normal while grounded; the last one in the air.
    pub normal: Vec3,
    pub grounded: bool,
    /// Seconds since the board left the ground; 0 while grounded.
    pub air_time: f32,
    /// Seconds the jump button has been held on the ground.
    pub charge: f32,
    /// The surface type under the board (see [`crate::collide::Tri::surface`]).
    pub surface: u16,
    jump_held: bool,
    /// Seconds before the ground may catch the board again after an ollie.
    lock: f32,
}

/// The ground probe starts this far above the board's path (cm) and reaches
/// this far below it.
const REACH_UP: f32 = 50.0;
const REACH_DOWN: f32 = 40.0;

impl Board {
    /// A board at rest on the ground below `pos` (searched from 10 m above to
    /// 100 m below), nose along `heading`. In the air if there is no ground.
    pub fn spawn(world: &CollisionWorld, pos: Vec3, heading: Vec3) -> Self {
        let mut b = Board {
            pos,
            vel: Vec3::ZERO,
            heading: heading.normalize_or(Vec3::X),
            normal: Vec3::Z,
            grounded: false,
            air_time: 0.0,
            charge: 0.0,
            surface: 0,
            jump_held: false,
            lock: 0.0,
        };
        if let Some(hit) = world.raycast(pos + Vec3::Z * 1000.0, Vec3::NEG_Z, 11_000.0) {
            b.pos = hit.point;
            b.normal = hit.normal;
            b.grounded = true;
            b.surface = world.tris[hit.tri as usize].surface;
            b.heading = flatten(b.heading, b.normal).unwrap_or(b.heading);
        }
        b
    }

    pub fn speed(&self) -> f32 {
        self.vel.length()
    }

    /// Advances `dt` seconds.
    pub fn step(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        let mut ev = Events::default();
        let steer = input.steer.clamp(-1.0, 1.0);
        let gravity = Vec3::NEG_Z * t.gravity;
        self.lock = (self.lock - dt).max(0.0);

        if self.grounded {
            let n = self.normal;
            let speed = self.vel.length();
            // Steering: right is clockwise seen from above the ground.
            let fade = (speed / t.turn_fade_speed).min(1.0);
            let rate = t.turn_rate_slow + (t.turn_rate_fast - t.turn_rate_slow) * fade;
            let h = flatten(self.heading, n).or_else(|| flatten(self.vel, n)).unwrap_or(self.heading);
            let h = Quat::from_axis_angle(n, -steer * rate * dt) * h;
            self.heading = h;

            let mut v = self.vel + gravity * dt;
            // Friction, drag and brake act against the motion along the ground.
            let along_ground = v - n * v.dot(n);
            let sp = along_ground.length();
            if sp > 1e-3 {
                let tuck = input.tuck.clamp(0.0, 1.0);
                let drag = t.drag * (1.0 + (t.tuck_drag - 1.0) * tuck) * sp * sp;
                let decel = t.friction * (-gravity.dot(n)).max(0.0) + drag + t.brake * input.brake.clamp(0.0, 1.0);
                v -= along_ground / sp * (decel * dt).min(sp);
            }
            let forward = if v.dot(h) >= 0.0 { h } else { -h };
            if input.tuck > 0.0 && sp < t.tuck_push_speed {
                v += forward * t.tuck_push * input.tuck.clamp(0.0, 1.0) * dt;
            }
            // Carving: the edge absorbs sideways speed and gives most of it back along the board.
            let side = v - h * v.dot(h) - n * v.dot(n);
            let absorbed = side * (1.0 - (-t.grip * dt).exp());
            v += forward * absorbed.length() * t.carve_keep - absorbed;

            // Ollie: crouch while held, jump on release.
            if input.jump {
                self.charge = (self.charge + dt).min(t.charge_time);
            } else if self.jump_held {
                let k = if t.charge_time > 0.0 { self.charge / t.charge_time } else { 1.0 };
                v += n * (t.jump_speed + (t.jump_speed_charged - t.jump_speed) * k);
                self.charge = 0.0;
                self.grounded = false;
                self.lock = 0.15;
                ev.jumped = true;
            }
            self.vel = v;
            let target = self.pos + v * dt;
            let target = self.walls(world, target, t, &mut ev);
            if self.grounded {
                if !self.follow_ground(world, target, t) {
                    self.grounded = false;
                    ev.launched = true;
                }
            } else {
                self.pos = target;
            }
        } else {
            self.air_time += dt;
            self.charge = 0.0;
            self.heading = Quat::from_rotation_z(-steer * t.spin_rate * dt) * self.heading;
            let sp = self.vel.length();
            let before = self.vel;
            self.vel += gravity * dt - self.vel * (t.drag * sp * dt).min(1.0);
            let start = self.pos;
            // Trapezoid: exact for a constant pull, so jump heights don't depend on the step.
            let target = self.walls(world, start + (before + self.vel) * 0.5 * dt, t, &mut ev);
            self.pos = target;
            if self.lock <= 0.0 {
                self.land(world, start, target, t, &mut ev);
            }
        }
        if self.grounded {
            self.air_time = 0.0;
        }
        self.jump_held = input.jump;
        ev
    }

    /// Keeps the board on the ground at `target`, the end of this step's
    /// motion. Returns false if the ground fell away (the board is airborne at `target`).
    fn follow_ground(&mut self, world: &CollisionWorld, target: Vec3, t: &Tuning) -> bool {
        let n = self.normal;
        let Some(hit) = world.raycast(target + n * REACH_UP, -n, REACH_UP + REACH_DOWN) else {
            self.pos = target;
            return false;
        };
        let gap = (target - hit.point).dot(hit.normal);
        if gap > t.stick || hit.normal.dot(n) < t.follow_cos {
            self.pos = target;
            return false;
        }
        self.pos = hit.point;
        self.normal = hit.normal;
        self.surface = world.tris[hit.tri as usize].surface;
        // The old ground holds the board up: drop the speed into it. Then turn
        // what's left into the new ground plane: a gentle bend keeps the speed,
        // a sharp one loses the part that goes into the new ground.
        let v = self.vel - n * self.vel.dot(n).min(0.0);
        let into = v.dot(hit.normal);
        let flat = v - hit.normal * into;
        self.vel = if -into > 0.25 * v.length() { flat } else { flat.normalize_or_zero() * v.length() };
        if let Some(h) = flatten(self.heading, hit.normal) {
            self.heading = h;
        }
        true
    }

    /// Lands if the motion from `start` to `end` crossed walkable ground.
    fn land(&mut self, world: &CollisionWorld, start: Vec3, end: Vec3, t: &Tuning, ev: &mut Events) {
        let d = end - start;
        let len = d.length();
        // Also look a little below the end, so a board skimming the ground lands.
        let probe = if len > 1e-3 { world.raycast(start + d / len * 0.5, d / len, len) } else { None };
        let probe = probe.or_else(|| world.raycast(end + Vec3::Z * 5.0, Vec3::NEG_Z, 5.0 + t.stick));
        let Some(hit) = probe else { return };
        if hit.normal.z < t.land_min_nz {
            return;
        }
        let into = self.vel.dot(hit.normal);
        if into > 0.0 {
            return;
        }
        self.pos = hit.point;
        self.vel -= hit.normal * into;
        if let Some(dir) = self.vel.try_normalize() {
            self.vel += dir * -into * t.land_keep;
        }
        self.normal = hit.normal;
        self.surface = world.tris[hit.tri as usize].surface;
        self.grounded = true;
        if let Some(h) = flatten(self.heading, hit.normal) {
            self.heading = h;
        }
        ev.landed = Some(-into);
    }

    /// Pushes the body sphere at `target` out of walls (contacts that don't
    /// face the way the ground does) and takes the into-wall speed away.
    /// Returns the corrected position.
    fn walls(&mut self, world: &CollisionWorld, mut target: Vec3, t: &Tuning, ev: &mut Events) -> Vec3 {
        let up = if self.grounded { self.normal } else { Vec3::Z };
        let mut contacts: Vec<Contact> = Vec::new();
        for _ in 0..3 {
            world.overlap_sphere(target + up * t.body_height, t.body_radius, &mut contacts);
            let Some(c) = contacts.iter().find(|c| c.normal.dot(up) < 0.5) else { break };
            target += c.normal * c.depth;
            let into = self.vel.dot(c.normal);
            if into < 0.0 {
                self.vel -= c.normal * into * (1.0 + t.wall_bounce);
                ev.wall = Some(ev.wall.unwrap_or(0.0).max(-into));
            }
        }
        target
    }
}

/// `v` projected onto the plane with unit normal `n`, normalised; `None` if `v` is (nearly) along `n`.
pub fn flatten(v: Vec3, n: Vec3) -> Option<Vec3> {
    let f = v - n * v.dot(n);
    (f.length_squared() > 1e-8).then(|| f.normalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::Builder;

    const DT: f32 = 1.0 / 60.0;

    /// A plane through the origin sloping down along +X by `degrees`, 4 km square.
    fn slope(degrees: f32) -> CollisionWorld {
        let (s, c) = degrees.to_radians().sin_cos();
        let h = 200_000.0;
        let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
        let mut b = Builder::default();
        b.add_mesh(&[p(-h, -h), p(h, -h), p(h, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(2000.0)
    }

    fn frictionless() -> Tuning {
        Tuning { friction: 0.0, drag: 0.0, ..Tuning::default() }
    }

    #[test]
    fn slides_down_a_slope_at_g_sin_theta() {
        let (w, t) = (slope(20.0), frictionless());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        assert!(b.grounded);
        for _ in 0..120 {
            b.step(&Input::default(), &w, &t, DT);
        }
        let expected = t.gravity * 20f32.to_radians().sin() * 2.0;
        assert!(b.grounded, "left the plane");
        assert!((b.speed() - expected).abs() < expected * 0.01, "speed {} vs {expected}", b.speed());
        let off = (b.pos.z + b.pos.x * 20f32.to_radians().tan()).abs();
        assert!(off < 0.5, "{off} cm off the plane");
    }

    #[test]
    fn drag_gives_a_terminal_speed() {
        let w = slope(25.0);
        let t = Tuning::default();
        let x = -150_000.0;
        let mut b = Board::spawn(&w, Vec3::new(x, 0.0, -x * 25f32.to_radians().tan()), Vec3::X);
        assert!(b.grounded);
        let mut last = 0.0;
        for i in 0..60 * 25 {
            b.step(&Input::default(), &w, &t, DT);
            if i == 60 * 20 {
                last = b.speed();
            }
        }
        let g = t.gravity;
        let (s, c) = 25f32.to_radians().sin_cos();
        let terminal = ((g * s - t.friction * g * c) / t.drag).sqrt();
        assert!((b.speed() - terminal).abs() < terminal * 0.02, "{} vs {terminal}", b.speed());
        assert!((b.speed() - last).abs() < terminal * 0.01, "still accelerating");
    }

    #[test]
    fn ollie_height_and_air_time_follow_the_jump_speed() {
        let w = slope(0.0);
        let t = Tuning { charge_time: 0.0, ..frictionless() };
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let (press, release) = (Input { jump: true, ..Input::default() }, Input::default());
        b.step(&press, &w, &t, DT);
        let ev = b.step(&release, &w, &t, DT);
        assert!(ev.jumped && !b.grounded);
        let (mut top, mut air) = (0f32, DT);
        while !b.grounded {
            top = top.max(b.pos.z);
            b.step(&release, &w, &t, DT);
            air += DT;
            assert!(air < 5.0);
        }
        let v = t.jump_speed_charged;
        let (h, flight) = (v * v / (2.0 * t.gravity), 2.0 * v / t.gravity);
        assert!((top - h).abs() < h * 0.03, "apex {top} vs {h}");
        assert!((air - flight).abs() < 3.0 * DT, "air time {air} vs {flight}");
    }

    #[test]
    fn flies_off_a_kicker_and_lands_below() {
        // A 30° ramp up to a lip 2 m high, then a drop to flat ground.
        let mut b = Builder::default();
        let ramp_len = 200.0 / 30f32.to_radians().tan();
        let p = [
            Vec3::new(-5000.0, -2000.0, 0.0),
            Vec3::new(0.0, -2000.0, 0.0),
            Vec3::new(0.0, 2000.0, 0.0),
            Vec3::new(-5000.0, 2000.0, 0.0),
            Vec3::new(ramp_len, -2000.0, 200.0),
            Vec3::new(ramp_len, 2000.0, 200.0),
        ];
        b.add_mesh(&p, None, [[0, 1, 2], [0, 2, 3], [1, 4, 5], [1, 5, 2]], 0, 0, 0);
        let floor = [Vec3::new(ramp_len, -2000.0, -300.0), Vec3::new(20_000.0, -2000.0, -300.0), Vec3::new(20_000.0, 2000.0, -300.0), Vec3::new(ramp_len, 2000.0, -300.0)];
        b.add_mesh(&floor, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(1000.0);
        let t = frictionless();
        let mut b = Board::spawn(&w, Vec3::new(-3000.0, 0.0, 0.0), Vec3::X);
        b.vel = Vec3::X * 1500.0;
        let (mut launched_at, mut landed) = (None, false);
        for _ in 0..600 {
            let ev = b.step(&Input::default(), &w, &t, DT);
            if ev.launched {
                launched_at = Some(b.pos);
            }
            if ev.landed.is_some() {
                landed = true;
                break;
            }
        }
        let at = launched_at.expect("never left the ramp");
        assert!((at.x - ramp_len).abs() < 30.0, "launched at x = {}", at.x);
        assert!(landed && (b.pos.z + 300.0).abs() < 1.0, "landed at {:?}", b.pos);
        assert!(b.pos.x > ramp_len + 300.0, "the jump carried {} cm", b.pos.x - ramp_len);
    }

    #[test]
    fn a_wall_stops_the_rider() {
        let mut b = Builder::default();
        let ground = [Vec3::new(-5000.0, -5000.0, 0.0), Vec3::new(5000.0, -5000.0, 0.0), Vec3::new(5000.0, 5000.0, 0.0), Vec3::new(-5000.0, 5000.0, 0.0)];
        b.add_mesh(&ground, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let wall = [Vec3::new(1000.0, -5000.0, -100.0), Vec3::new(1000.0, 5000.0, -100.0), Vec3::new(1000.0, 5000.0, 1000.0), Vec3::new(1000.0, -5000.0, 1000.0)];
        b.add_mesh(&wall, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(1000.0);
        let t = frictionless();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut hit = false;
        for _ in 0..180 {
            hit |= b.step(&Input::default(), &w, &t, DT).wall.is_some();
        }
        assert!(hit, "no wall event");
        assert!(b.pos.x <= 1000.0 - t.body_radius + 1.0, "went through: x = {}", b.pos.x);
        assert!(b.vel.x <= 1.0, "still pushing into the wall: {}", b.vel.x);
    }

    #[test]
    fn carving_turns_the_velocity_with_the_board() {
        let w = slope(10.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = b.heading * 1500.0;
        let right = Input { steer: 1.0, ..Input::default() };
        for _ in 0..30 {
            b.step(&right, &w, &t, DT);
        }
        // Turning right on a slope facing +X swings the nose towards −Y.
        assert!(b.heading.y < -0.2, "heading {:?}", b.heading);
        let lag = b.vel.normalize().angle_between(b.heading);
        assert!(lag < 0.35, "velocity trails the board by {lag} rad");
        assert!(b.speed() > 1150.0, "carving lost too much: {}", b.speed());
    }
}
