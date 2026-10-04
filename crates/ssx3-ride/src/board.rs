//! The board: one rider's movement, stepped at a fixed rate. Game space:
//! centimetres, cm/s, Z up.
//!
//! On the ground the forces and the turn are the game's own, transcribed from
//! its ground step (`docs/code/physics.md`, `ride_ground_step`), with its
//! surface records and curves (`crate::surface`): gravity, the edge (the
//! ground's push tilted by the lean), the side grip, the forward friction, the
//! crouch's push, the speed cap, and the heading turning toward the velocity
//! offset by the lean. In the air the flight is the game's (`air_substep`).
//! The rest is the port's own, measured in PCSX2 where `docs/tuning/board.md`
//! says so and guessed elsewhere: following the ground (the game floats the
//! board on a spring instead), landing, walls, the ollie, the start, boost and
//! rails. The board lands on anything not too steep, and a sphere around the
//! rider's body keeps it out of walls. Falling on to a rail (`crate::rail`)
//! catches it: the board grinds along it under the slope pull, leaves at its
//! end, and ollies off it. A crash (`crate::crash`) takes the board over
//! until the rider is up again: the game's tumble physics (mode 2).

use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec3};

use crate::collide::{CollisionWorld, Contact};
use crate::crash::{Crash, Outcome, Under};
use crate::lean::{Lean, Smoothed};
use crate::surface::{self, EDGE_HIGH, EDGE_LOW, KMH, SIDE_GRIP, STAT, TURN_DEGREES, TURN_GAIN};

#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    /// Gravity in the air while rising and while falling (cm/s²).
    pub gravity_rise: f32,
    pub gravity_fall: f32,
    /// Horizontal drag in the air (1/s): the velocity loses this share per second.
    pub air_drag: f32,
    /// No speed past this, anywhere (cm/s); the speed cap in the air.
    pub speed_cap: f32,
    /// The start: speed off the gate (cm/s), and a push for `start_push_time`
    /// seconds of `start_push_gain` × (`start_push_speed` − speed).
    pub start_speed: f32,
    pub start_push_gain: f32,
    pub start_push_speed: f32,
    pub start_push_time: f32,
    /// Spin rate in the air from the stick alone (rad/s).
    pub spin_rate: f32,
    /// How far the ground may fall away below the board's path in one step
    /// (cm) and still hold it. Larger is stickier; 0 is pure ballistics.
    pub stick: f32,
    /// The board follows the ground through a change of normal up to this
    /// angle per step (as a cosine); sharper is a wall.
    pub follow_cos: f32,
    /// Surfaces with a normal Z below this can't be landed on: they are walls.
    pub land_min_nz: f32,
    /// The rider's body for walls: a sphere this big, centred this high above the board (cm).
    pub body_radius: f32,
    pub body_height: f32,
    /// Share of the into-wall speed bounced back.
    pub wall_bounce: f32,
    /// A falling board catches a rail passing within this distance (cm), if
    /// it travels along the rail at least this much (cosine to the rail).
    pub rail_catch: f32,
    pub rail_min_cos: f32,
}

impl Default for Tuning {
    /// The game's where its code gives them (`docs/code/physics.md`), measured
    /// in PCSX2 where `docs/tuning/board.md` says so, guesses elsewhere.
    fn default() -> Self {
        Tuning {
            // `air_substep`: 14.1667 and 31.6667 cm/s per 60 Hz step (measured 852 and 1,902),
            // and 1/300 of the horizontal velocity per step.
            gravity_rise: 850.0,
            gravity_fall: 1900.0,
            air_drag: 0.2,
            speed_cap: 3333.33,
            start_speed: 585.0,
            start_push_gain: 2.2,
            start_push_speed: 1330.0,
            start_push_time: 2.0,
            // The stick alone doesn't spin the board in the air; spins come with tricks.
            spin_rate: 0.0,
            stick: 3.0,
            follow_cos: 0.82,
            land_min_nz: 0.35,
            body_radius: 35.0,
            body_height: 90.0,
            wall_bounce: 0.1,
            // Rails: guesses.
            rail_catch: 60.0,
            rail_min_cos: 0.35,
        }
    }
}

/// One step's controls. `steer` and `tuck`/`brake` are analogue.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    /// −1 (left) to 1 (right). The stick: it doesn't spin in the air (spins
    /// come from the D-pad, `crate::trick`).
    pub steer: f32,
    /// 0 to 1: the riding crouch (the game's tuck, an analogue field of the
    /// pad the AI sets; the player's control for it is unknown).
    pub tuck: f32,
    /// 0 to 1.
    pub brake: f32,
    /// Held to crouch, released to ollie.
    pub jump: bool,
    /// Held to boost.
    pub boost: bool,
}

/// What happened during a step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Events {
    pub jumped: bool,
    /// Left the ground without jumping (off a lip or crest).
    pub launched: bool,
    /// Touched down, with the speed into the ground (cm/s).
    pub landed: Option<f32>,
    /// Hit a wall, with the speed into it (cm/s); the hardest hit's normal,
    /// and its height on the rider's body above the feet (cm).
    pub wall: Option<f32>,
    pub wall_normal: Vec3,
    pub wall_height: f32,
    /// The hardest hit was on ground the board could land on (the game
    /// touches down on such a bank before the body meets it).
    pub wall_landable: bool,
    /// A crash ended: the rider got up (or was sent back), by the recover
    /// button if true.
    pub got_up: Option<bool>,
    /// A crash ended lying still, or on a surface with no getting up: back
    /// to the course (`0x116120`).
    pub respawn: bool,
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
    /// Seconds since the board touched down (the game's `machine+0x10`).
    pub ground_time: f32,
    /// Seconds the jump button has been held on the ground.
    pub charge: f32,
    /// The rider's lean (`crate::lean`): the edge, the side grip and the turn follow it.
    pub lean: Lean,
    /// The crouch (`Rider+0x220`, 0–1): up while an ollie charges.
    pub crouch: Smoothed,
    /// The brake (`Rider+0x214`, −1 to 1): the stick pulled back, signed by
    /// the lean's side as it starts.
    pub brake: Smoothed,
    /// The ground speed cap (`Rider+0x2E4`, cm/s), moving toward its target.
    pub cap: f32,
    /// Skating: riding slowly and steering hard (the game's anim 0x16).
    pub skating: bool,
    /// The boost (`Rider+0x2FC`): 0, or the strength picked from the meter
    /// when the button went down ([`boost_strength`]), held while it stays down.
    pub boost: f32,
    /// The surface type under the board (see [`crate::collide::Tri::surface`]).
    pub surface: u16,
    /// The rail being ground, if any; the board counts as grounded on it.
    pub rail: Option<Grind>,
    /// The rider's own stance, goofy or regular (`Rider+0x324`, from the
    /// character, [`goofy`]), and riding switch, turned from it (`Rider+0x320`
    /// ≠ `+0x324`): the board's nose is its tail.
    pub goofy: bool,
    pub switch: bool,
    /// The character (0 Moby … 9 Viggo, [`character`]), for its own Ubers.
    pub character: usize,
    /// A spin carried onto the ground from the air (`Rider+0x2DC`, rad/s,
    /// positive clockwise from above): the board turns on with it, without
    /// grip, to the next way it lines up with its travel.
    pub ground_spin: f32,
    /// The landing's anim (its clip in `basic.afl`), played out on the
    /// ground after a clean landing (`0x13A968`; category 10).
    pub landing_clip: Option<usize>,
    /// In the air, the air time at which the flight predicted at the takeoff
    /// comes down ([`Board::predict_landing`]).
    pub landing: Option<f32>,
    /// A crash under way (state 8): the board tumbles until the rider is up.
    pub crash: Option<Crash>,
    /// A rail just left, and the seconds before it may catch the board again.
    rail_ignore: Option<(usize, f32)>,
    jump_held: bool,
    /// Seconds before the ground may catch the board again after an ollie.
    lock: f32,
    /// Seconds of start push left.
    push: f32,
}

/// On a rail: which one (an index into `CollisionWorld::rails`), how far
/// along it (cm), and which way the board travels (1 from its start, −1 back).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grind {
    pub rail: usize,
    pub s: f32,
    pub dir: f32,
}

/// The ground probe starts this far above the board's path (cm) and reaches
/// this far below it.
const REACH_UP: f32 = 50.0;
const REACH_DOWN: f32 = 40.0;

impl Board {
    /// A board at rest on the ground below `pos` (searched from 10 m above to
    /// 100 m below), nose along `heading`. In the air if there is no ground.
    pub fn spawn(world: &CollisionWorld, pos: Vec3, heading: Vec3) -> Self {
        Board::spawn_below(world, pos, heading, 1000.0)
    }

    /// As [`Board::spawn`], searching from `above` cm over `pos`: a start slot
    /// lies on the snow, often under a roof (Snow Jam's press tower is 10 m up).
    pub fn spawn_below(world: &CollisionWorld, pos: Vec3, heading: Vec3, above: f32) -> Self {
        let mut b = Board {
            pos,
            vel: Vec3::ZERO,
            heading: heading.normalize_or(Vec3::X),
            normal: Vec3::Z,
            grounded: false,
            air_time: 0.0,
            ground_time: 0.0,
            charge: 0.0,
            lean: Lean::default(),
            crouch: Smoothed::default(),
            brake: Smoothed::default(),
            cap: surface::cap_target(surface::surface(0), 0.0, 0),
            skating: false,
            boost: 0.0,
            surface: 0,
            rail: None,
            goofy: false,
            switch: false,
            character: 0,
            ground_spin: 0.0,
            landing_clip: None,
            landing: None,
            crash: None,
            rail_ignore: None,
            jump_held: false,
            lock: 0.0,
            push: 0.0,
        };
        if let Some(hit) = world.raycast(pos + Vec3::Z * above, Vec3::NEG_Z, above + 10_000.0) {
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

    /// When the flight from here comes down (s), as the game's air predictor
    /// finds it (`air_predictor_step`, `docs/code/physics.md`): the same
    /// 1/60 s steps as the flight, searched for the first that meets the
    /// world after the first few, for up to 10 s.
    pub fn predict_landing(&self, world: &CollisionWorld, t: &Tuning) -> Option<f32> {
        let dt = 1.0 / 60.0;
        let (mut p, mut v) = (self.pos, self.vel);
        for step in 1..=600 {
            let g = if v.z > 0.0 { t.gravity_rise } else { t.gravity_fall };
            let next = p + v * dt;
            v += Vec3::new(-v.x * t.air_drag, -v.y * t.air_drag, -g) * dt;
            let d = next - p;
            let len = d.length();
            if step > 3 && len > 0.0 && world.raycast(p, d / len, len).is_some() {
                return Some(step as f32 * dt);
            }
            p = next;
        }
        None
    }

    /// The ground spin's step (`ride_ground_step`, after the turn): the angle
    /// θ from the board's nose to its travel in the ground plane (from its
    /// tail with the stance flag) sets what's left to turn in the spin's
    /// direction to the next line-up, nose or tail (π − θ the spin's way,
    /// else back by θ); while the spin is faster than π rad/s it's half a
    /// turn more, the spin easing off by 8.2 rad/s². Within 15° the spin
    /// stops; otherwise the board turns by what's left × 8.2 / (π/4) rad/s,
    /// at most 8.2, combined with the ordinary `turn`.
    fn spin_on(&mut self, turn: f32, v: Vec3, fwd: Vec3, n: Vec3, dt: f32) -> f32 {
        const RATE: f32 = 8.203049;
        let s = self.ground_spin;
        if s == 0.0 {
            return turn;
        }
        let rel = v - n * v.dot(n);
        let side = n.cross(fwd);
        let sign = if self.stance() { -1.0 } else { 1.0 };
        let theta = (sign * rel.dot(side)).atan2(sign * rel.dot(fwd));
        let mut left = if theta * s > 0.0 {
            let a = PI - theta;
            a - ((a / TAU) + 0.5).floor() * TAU
        } else {
            -theta
        };
        if s.abs() > PI {
            left += if left >= 0.0 { PI } else { -PI };
            self.ground_spin = if s > RATE * dt { s - RATE * dt } else if s < -RATE * dt { s + RATE * dt } else { 0.0 };
        }
        if left.abs() < 0.261799 {
            self.ground_spin = 0.0;
            return turn;
        }
        let spin = -dt * (left * RATE / std::f32::consts::FRAC_PI_4).clamp(-RATE, RATE);
        if spin < 0.0 && turn < 0.0 {
            turn.min(spin)
        } else if spin > 0.0 && turn > 0.0 {
            turn.max(spin)
        } else {
            turn + spin
        }
    }

    /// The stance flag (`Rider+0x320`): goofy and not switch, or regular and
    /// switch. It mirrors the clips, turns the model round on the board, and
    /// mirrors the side of the spins and leans the anims read.
    pub fn stance(&self) -> bool {
        self.goofy != self.switch
    }

    /// Turns the stance round (`rider_switch_stance`, `0x115168`): the board's
    /// frame turns 180° about the ground's normal, so its nose leads again,
    /// while the drawn rider stays as it was (the game turns the model's root
    /// round and mirrors its anims); the lean and brake change sides with it.
    pub fn switch_stance(&mut self) {
        self.heading = Quat::from_axis_angle(self.normal, PI) * self.heading;
        self.switch = !self.switch;
        self.lean.value = -self.lean.value;
        self.lean.target = -self.lean.target;
        self.lean.anim = -self.lean.anim;
        self.brake.value = -self.brake.value;
        self.brake.target = -self.brake.target;
    }

    /// Leaves the start gate: the push off and the start push that follows.
    pub fn start(&mut self, t: &Tuning) {
        self.vel = self.heading * t.start_speed;
        self.push = t.start_push_time;
    }

    /// Advances `dt` seconds.
    /// Crashes with the game's anim `anim` (`0x10EB30`): off any rail, the
    /// lean, crouch, brake, boost and ground spin let go.
    pub fn start_crash(&mut self, anim: u16) {
        self.leave_rail();
        self.crash = Some(Crash::new(anim));
        self.lean = Lean::default();
        self.crouch = Smoothed::default();
        self.brake = Smoothed::default();
        (self.boost, self.charge, self.ground_spin, self.skating) = (0.0, 0.0, 0.0, false);
        self.landing_clip = None;
    }

    /// A step: while crashed, the crash state and the tumble; otherwise riding.
    /// The jump button is the recover button while down.
    pub fn step(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        let mut got_up = None;
        if let Some(mut crash) = self.crash.take() {
            let press = input.jump && !self.jump_held;
            self.jump_held = input.jump;
            let mut vel = self.vel;
            let under = Under { airborne: !self.grounded, speed: self.vel.length(), normal: self.normal, surface: self.surface };
            let out = crash.step(press, &under, &mut vel, dt);
            self.vel = vel;
            match out {
                Outcome::Down => {
                    let ev = self.tumble(&mut crash, world, t, dt);
                    self.crash = Some(crash);
                    return ev;
                }
                Outcome::Respawn => return Events { respawn: true, got_up: Some(crash.recovered), ..Events::default() },
                // Up: this step rides (or flies) as usual.
                Outcome::Ride | Outcome::Air => got_up = Some(crash.recovered),
            }
        }
        let mut ev = self.ride_step(input, world, t, dt);
        if got_up.is_some() {
            ev.got_up = got_up;
            if !self.grounded {
                self.landing = self.predict_landing(world, t).map(|at| self.air_time + at);
            }
        }
        ev
    }

    /// The tumble (physics mode 2, `0x136E98`). On the ground
    /// (`0x137D18`): gravity of 1,800 cm/s² and a drag on the speed along
    /// the ground of (3 × the surface's friction at that speed + 1.5) × the
    /// ground's flatness (n.z + 0.3 within 0–1) per second, at most all of it
    /// in a step; a sliding tumble below 1,111 cm/s drags toward 40/s as it
    /// slows ((1 − 0.0009 × speed)⁴ of the way). The position takes the old
    /// velocity; the speed is held to 3,333 cm/s; the body turns toward its
    /// travel. Then the ground probe: below the ground by more than the
    /// surface's spring length (× 0.85) the board is put back to it, the speed
    /// into the ground taken away; less, a spring of 2,700 cm/s² at that depth
    /// pushes it out; more than 10 cm above, it's in the air. In the air
    /// (`0x137750`) it flies as a jump does, and its body's turn slows by 1.5/s.
    fn tumble(&mut self, crash: &mut Crash, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        let mut ev = Events::default();
        if self.grounded {
            let n = self.normal;
            let su = surface::surface(self.surface);
            let v = self.vel;
            if crash.spin > 0.001 {
                crash.spin += (v.length() * 0.0125 - crash.spin) * 5.0 * dt;
            }
            let planar = v - n * v.dot(n);
            let sp = planar.length();
            let mut k = su.friction.at(sp * KMH) * 3.0 + 1.5;
            if sp < 1111.11 && crash.brakes() {
                let a = (1.0 - sp * 0.0009).powi(4);
                k = a * 40.0 + (1.0 - a) * k;
            }
            let k = (k * (n.z + 0.3).clamp(0.0, 1.0)).min(1.0 / dt);
            let target = self.walls(world, self.pos + v * dt, t, &mut ev);
            self.vel += (Vec3::NEG_Z * 1800.0 - planar * k) * dt;
            let speed = self.vel.length();
            if speed > 3333.33 {
                self.vel *= 3333.33 / speed;
            }
            // `air_orient` toward the travel (the forward + 0.0036 × the
            // velocity), nose or tail, at min(2 × the angle, 6.63) rad/s.
            if let (Some(fwd), Some(aim)) = (flatten(self.heading, n), flatten(self.heading + self.vel * 0.0036, n)) {
                let aim = if aim.dot(fwd) < 0.0 { -aim } else { aim };
                let angle = fwd.cross(aim).dot(n).atan2(fwd.dot(aim));
                let step = (2.0 * angle.abs()).min(6.632252) * dt;
                self.heading = Quat::from_axis_angle(n, step.min(angle.abs()) * angle.signum()) * fwd;
            }
            self.pos = target;
            match world.raycast(target + n * REACH_UP, -n, REACH_UP + REACH_DOWN) {
                None => self.grounded = false,
                Some(hit) => {
                    let m = hit.normal;
                    let depth = 0.85 * su.spring[1];
                    let d = (target - hit.point).dot(m);
                    self.normal = m;
                    self.surface = world.tris[hit.tri as usize].surface;
                    if d < -depth {
                        self.vel -= m * self.vel.dot(m).min(0.0);
                        self.pos -= m * (d + depth);
                    } else if d < 0.0 {
                        self.vel += m * dt * (-2700.0 * d / depth - self.vel.dot(m));
                    } else if d > 10.0 {
                        self.vel -= m * self.vel.dot(m).min(0.0);
                        self.grounded = false;
                    }
                }
            }
        } else {
            crash.spin *= 1.0 - 1.5 * dt;
            let g = if self.vel.z > 0.0 { t.gravity_rise } else { t.gravity_fall };
            let start = self.pos;
            let moved = self.vel;
            self.vel += Vec3::new(-self.vel.x * t.air_drag, -self.vel.y * t.air_drag, -g) * dt;
            let target = self.walls(world, start + moved * dt, t, &mut ev);
            self.pos = target;
            let before = self.vel;
            let mut landed = Events::default();
            self.land(world, start, target, t, &mut landed);
            if landed.landed.is_some() {
                crash.impact = Some(before);
            }
        }
        if self.grounded {
            self.air_time = 0.0;
            self.ground_time += dt;
        } else {
            self.air_time += dt;
            self.ground_time = 0.0;
        }
        ev
    }

    fn ride_step(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        let mut ev = Events::default();
        let steer = input.steer.clamp(-1.0, 1.0);
        self.lock = (self.lock - dt).max(0.0);
        self.push = (self.push - dt).max(0.0);
        self.rail_ignore = self.rail_ignore.map(|(r, left)| (r, left - dt)).filter(|&(_, left)| left > 0.0);
        if let Some(g) = self.rail {
            let ev = self.grind(g, input, world, dt);
            self.jump_held = input.jump;
            return ev;
        }
        if self.grounded {
            let n = self.normal;
            let su = surface::surface(self.surface);
            let mut fwd = flatten(self.heading, n).or_else(|| flatten(self.vel, n)).unwrap_or(self.heading);
            // Riding backwards faster than 4 km/h without braking turns the
            // stance round (`0x114CC0`, from the riding and crouching states).
            if self.brake.value == 0.0 && self.vel.dot(fwd) <= -111.111 {
                self.switch_stance();
                fwd = -fwd;
            }
            self.lean.ride(steer, self.vel.length(), input.jump);
            self.aim_crouch_and_brake(if input.jump { 1.0 } else { input.tuck.clamp(0.0, 1.0) }, input.brake.clamp(0.0, 1.0), self.vel.dot(fwd) < 0.0);

            // The speed cap (`rider_speed_cap`): toward its target by 10% of the
            // gap per 60 Hz step rising, 3% falling. The whole velocity is held to it.
            // Riding switch without boost: × 0.98, and the friction × 1.115.
            let switched = self.switch && self.boost == 0.0;
            let target = surface::cap_target(su, self.crouch.value, boost_level(self.boost)) * if switched { 0.98 } else { 1.0 };
            let keep: f32 = if self.cap <= target { 0.9 } else { 0.97 };
            let keep = keep.powf(dt * 60.0);
            self.cap = (1.0 - keep) * target + keep * self.cap;
            let speed = self.vel.length();
            if speed > self.cap {
                self.vel *= self.cap / speed;
            }
            let v0 = self.vel;
            let side = n.cross(fwd);
            let l = -self.lean.value;
            let (vf, vs) = (v0.dot(fwd), v0.dot(side));

            // The edge: the ground's push tilted toward the side by θ. With the
            // board held on the ground, the normal force is the spring's at
            // equilibrium, where the tilt makes it press harder.
            let kmh = v0.length() * KMH;
            let (low, high) = (EDGE_LOW.at(kmh), EDGE_HIGH.at(kmh));
            let theta = (su.edge_angle * (low + (STAT + 1.0) * (high - low)) * l).to_radians();
            let press = su.gravity * n.z.max(0.0);
            let c = theta.cos();
            let k = if 2.0 - 1.0 / c > 0.0 && press / (2.0 - 1.0 / c) <= 2.0 * su.gravity { press / (2.0 - 1.0 / c) / c } else { 2.0 * su.gravity / c };
            let edge = side * (k * theta.sin());

            // Forward: the friction (`ground_friction`; on powder at half, the
            // board at the surface) and the crouch's push (`ground_push`).
            let w = self.brake.value.abs();
            let m = (vf.abs() / 1666.67).min(1.0);
            let soft = 1.0 / (1.0 + 0.319414 * STAT);
            let steep = ((n.z - 0.1) / 0.1).clamp(0.0, 1.0);
            let rising = if v0.z > 0.0 { 0.599958 } else { 1.0 };
            let depth = if surface::is_powder(self.surface) { 0.5 } else { 1.0 };
            let mut friction = -vf * depth * (su.friction.at(vf.abs() * KMH) * (soft * (1.0 - m) + m) + steep * 4.00864 * w * w * (1.0 + KMH * STAT)) * rising * if switched { 1.115 } else { 1.0 } - steep * w * 0.3;
            if vf > 0.0 && v0.z > 0.0 && self.surface == 13 {
                friction *= 34.8414;
            }
            // Riding slowly and steering hard, the rider skates (anim 0x16,
            // `state_ride_input`): a push toward the surface's push speed. The
            // game also turns it toward a direction (`Rider+0x4CC`, unread).
            self.skating = w == 0.0 && v0.length() < 833.333 && steer.abs() > 0.2;
            let skate = if self.skating { 0.2001 * (su.push_speed / KMH - v0.length()).clamp(0.0, 1111.11) } else { 0.0 };
            // The boost's thrust, only while riding nearly straight (|lean| < 0.08).
            let thrust = 0.169971 * self.boost * (0.08 - self.lean.value.abs()).max(0.0) * (2350.0 + 1052.77 * fwd.z.max(0.0));
            let push = if w == 0.0 { su.push_gain * (skate + thrust) + self.crouch.value * 56.413 } else { 0.0 };

            // The side grip (`ground_side_grip`): against the side slip, when the lean opposes it.
            let grip = if (vs < 0.0 && l > 0.0) || (vs > 0.0 && l < 0.0) { -su.side_grip * SIDE_GRIP.at(vf.abs() * KMH) * l.abs() * vs } else { 0.0 };

            let mut acc = Vec3::NEG_Z * su.gravity + edge + fwd * (friction + push) + side * grip;
            // The port's own: the start push (measured).
            let forward = if v0.dot(fwd) >= 0.0 { fwd } else { -fwd };
            let sp = (v0 - n * v0.dot(n)).length();
            if self.push > 0.0 && sp < t.start_push_speed {
                acc += forward * t.start_push_gain * (t.start_push_speed - sp);
            }
            // Braking to a stop on gentle ground (step 6).
            let mut v = v0;
            if w > 0.5 && v.length_squared() < 250_027.0 && n.z > 0.8661 {
                v *= if v.length_squared() < 2.0 { 0.0 } else { 0.9 };
                acc = Vec3::ZERO;
            }
            let moved = v;
            v += acc * dt;

            // The turn (step 9), from the velocity after the step: the heading
            // turns toward the travel, offset inside it by the lean, by a grip
            // that grows with speed and across the fall line.
            let speed = v.length();
            if speed > 1e-5 && !(input.jump && n.z <= 0.65) {
                let slip = (v.cross(fwd) / speed).dot(n).clamp(-1.0, 1.0).asin();
                let kmh = speed * KMH;
                let mut yaw = -slip + (su.turn * (1.0 - l * l) * 0.4 + 1.1) * l * TURN_DEGREES.at(kmh).to_radians() / (self.crouch.value * 0.995568 + 1.0) * TURN_GAIN.at(kmh);
                if v.dot(fwd) < 0.0 {
                    yaw = -yaw;
                }
                let across = n.cross(Vec3::Z);
                let e = if across.length() > 0.001 { n.cross(across / across.length()) } else { fwd };
                let q = (su.grip[1] + ((speed / 555.556).min(1.0) * (0.5 - v.dot(e).abs() / speed) * 2.0 * su.grip[0]).max(0.0)).min(1.0);
                let floor = 0.9 * if yaw <= 0.0 { -l } else { l };
                // No grip during a ground spin.
                let grip = if self.ground_spin != 0.0 { 0.0 } else { (su.grip_growth * speed * speed * 1e-6 * dt).min(1.0) * if q <= floor { floor } else { q } };
                let turn = (yaw * grip).clamp(-TAU * dt, TAU * dt);
                let turn = self.spin_on(turn, v, fwd, n, dt);
                self.heading = Quat::from_axis_angle(n, turn) * fwd;
            } else {
                let turn = self.spin_on(0.0, v, fwd, n, dt);
                self.heading = Quat::from_axis_angle(n, turn) * fwd;
            }

            // Ollie: crouch while held, jump on release (`rider_ollie`): the
            // kick along the normal tipped forward, then the speed cap, then
            // the penalty for jumping soon after touching down.
            if input.jump {
                self.charge += dt;
            } else if self.jump_held {
                // The ground still holds the board this step: kick from the ground plane.
                v -= n * v.dot(n).min(0.0);
                v += (n + fwd * 0.2).normalize() * self.ollie_kick(v.length());
                if v.length() > self.cap {
                    v *= self.cap / v.length();
                }
                v *= ollie_keep(self.ground_time);
                self.charge = 0.0;
                self.grounded = false;
                self.lock = 0.15;
                ev.jumped = true;
            }
            self.vel = v;
            let start = self.pos;
            let target = self.pos + moved * dt;
            let target = self.walls(world, target, t, &mut ev);
            if self.grounded {
                if !self.follow_ground(world, target, t) {
                    self.grounded = false;
                    ev.launched = true;
                } else {
                    // Riding into a rail that starts flush with the snow.
                    self.catch_rail(world, start, t, &mut ev);
                }
            } else {
                self.pos = target;
            }
        } else {
            self.air_time += dt;
            self.charge = 0.0;
            self.lean.air();
            self.aim_crouch_and_brake(0.0, 0.0, false);
            self.skating = false;
            self.cap = t.speed_cap;
            self.heading = Quat::from_rotation_z(-steer * t.spin_rate * dt) * self.heading;
            // The game's flight (`air_substep`): the position takes the old
            // velocity; gravity is weaker while rising than falling, and a
            // horizontal drag.
            let g = if self.vel.z > 0.0 { t.gravity_rise } else { t.gravity_fall };
            let start = self.pos;
            let moved = self.vel;
            self.vel += Vec3::new(-self.vel.x * t.air_drag, -self.vel.y * t.air_drag, -g) * dt;
            let target = self.walls(world, start + moved * dt, t, &mut ev);
            self.pos = target;
            if self.lock <= 0.0 {
                self.land(world, start, target, t, &mut ev);
                if !self.grounded {
                    self.catch_rail(world, start, t, &mut ev);
                }
            }
        }
        if self.grounded {
            self.air_time = 0.0;
            self.ground_time += dt;
            self.landing = None;
        } else {
            self.ground_time = 0.0;
        }
        if (ev.jumped || ev.launched) && !self.grounded {
            self.landing = self.predict_landing(world, t).map(|at| self.air_time + at);
        }
        let speed = self.vel.length();
        if speed > t.speed_cap {
            self.vel *= t.speed_cap / speed;
        }
        self.jump_held = input.jump;
        ev
    }

    /// The ollie's kick (`rider_ollie`, `0x114298`): crouch² × a factor
    /// growing with speed up to 35 km/h, within [361.2, 708.4] cm/s.
    fn ollie_kick(&self, speed: f32) -> f32 {
        let factor = if speed < 972.181 { speed * 0.357147 + 361.203 } else { 708.414 };
        let c = self.crouch.value;
        (c * c * factor).clamp(361.203, 708.414)
    }

    /// `rider_aim_crouch` (`0x113F88`): aims the crouch at `crouch` and the
    /// brake at `brake`, each cancelling the other, then steps both. No brake
    /// while crouching or riding backwards.
    fn aim_crouch_and_brake(&mut self, crouch: f32, brake: f32, backward: bool) {
        if crouch > 0.0 && self.brake.value != 0.0 {
            self.brake.aim(0.0, 0.0416624);
        } else if brake > 0.0 && self.crouch.value != 0.0 {
            self.crouch.aim(0.0, 0.100002);
        } else {
            let gap = (crouch - self.crouch.value).abs();
            self.crouch.aim(crouch, if gap >= 0.1 { gap * 0.100002 } else { 0.0100002 });
            let brake = if self.crouch.value > 0.0 || backward { 0.0 } else { brake };
            // Negative when braking starts while leaning left, and stays so.
            let (w, lean) = (self.brake.value, self.lean.value);
            let positive = (w.abs() > 0.1 || lean >= 0.0) && (w >= -0.1 || lean >= 0.1);
            let brake = if positive { brake } else { -brake };
            self.brake.aim(brake, (brake - w).abs().clamp(0.1, 1.0) * 0.0416624);
        }
        self.crouch.step();
        self.brake.step();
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
        self.surface = world.tris[hit.tri as usize].surface;
        // The game's touchdown (`air_touchdown`): the surface takes away its
        // share of the speed into the ground, and caps what's left (powder);
        // none is given back along the slope.
        let land = surface::surface(self.surface).land;
        self.vel -= hit.normal * (into * land[0]);
        let left = self.vel.dot(hit.normal);
        if -left > land[1] {
            self.vel -= hit.normal * (left + land[1]);
        }
        self.normal = hit.normal;
        self.grounded = true;
        if let Some(h) = flatten(self.heading, hit.normal) {
            self.heading = h;
        }
        ev.landed = Some(-into);
    }

    /// Catches a rail passing within reach of this step's motion from `start`,
    /// if the board travels along it and comes on to it from above: falling in
    /// the air, or on the ground where the rail is at most `rail_catch` above
    /// the snow (the start of a rail that rises out of it).
    fn catch_rail(&mut self, world: &CollisionWorld, start: Vec3, t: &Tuning, ev: &mut Events) {
        let grounded = self.grounded;
        if !grounded && self.vel.z > 0.0 {
            return;
        }
        for p in [(start + self.pos) * 0.5, self.pos] {
            let Some(hit) = world.rails.nearest(p, t.rail_catch) else { continue };
            // On the ground, the rail must not be under the snow either.
            let below = if grounded { p.z - hit.point.z > 15.0 } else { false };
            if self.rail_ignore.is_some_and(|(r, _)| r == hit.rail) || start.z < hit.point.z - 15.0 && !grounded || below {
                continue;
            }
            let tan = world.rails.rails[hit.rail].tangent(hit.s);
            let along = self.vel.dot(tan);
            if along.abs() < t.rail_min_cos * self.vel.truncate().length() {
                continue;
            }
            let dir = if along < 0.0 { -1.0 } else { 1.0 };
            // Only the speed along the rail is kept (`rider_catch_rail`).
            let lost = (self.vel - tan * along).length();
            self.vel = tan * dir * along.abs();
            self.pos = hit.point;
            self.rail = Some(Grind { rail: hit.rail, s: hit.s, dir });
            self.grounded = true;
            self.normal = (Vec3::Z - tan * tan.z).normalize_or(Vec3::Z);
            self.heading = tan * dir;
            if !grounded {
                ev.landed = Some(lost);
            }
            return;
        }
    }

    /// A step on a rail: the slope pull, friction and drag along it, boost, and
    /// leaving it at an end or with an ollie.
    fn grind(&mut self, g: Grind, input: &Input, world: &CollisionWorld, dt: f32) -> Events {
        let mut ev = Events::default();
        let rail = &world.rails.rails[g.rail];
        let mut dir = g.dir;
        let tan = rail.tangent(g.s) * dir;
        let mut v = self.vel.dot(tan).max(0.0);
        // The game's rail step (`rail_step`): gravity of 980 cm/s² along the
        // rail, no friction, boost thrusting 2,450 × its strength, and the
        // speed cap off the ground. (Its balance and the board's tilt on the
        // rail aren't modelled.) `tan.z` is the sine of the rail's slope the
        // way the board travels.
        v += (-980.0 * tan.z + 2450.0 * self.boost) * dt;
        let target = surface::cap_off_ground(boost_level(self.boost));
        let keep: f32 = if self.cap <= target { 0.9 } else { 0.97 };
        let keep = keep.powf(dt * 60.0);
        self.cap = (1.0 - keep) * target + keep * self.cap;
        v = v.min(self.cap);
        if v < 0.0 {
            // Stalled on an uphill rail: slide back down it.
            dir = -dir;
            v = -v;
        }
        let s = g.s + dir * v * dt;
        let end = s.clamp(0.0, rail.length());
        let tan = rail.tangent(end) * dir;
        self.vel = tan * v;
        self.heading = tan;
        self.normal = (Vec3::Z - tan * tan.z).normalize_or(Vec3::Z);
        if s != end {
            // Off the end, with the game's pop of 277.8 cm/s.
            self.pos = rail.at(end) + tan * (s - end).abs();
            self.vel += tan * 277.778;
            self.leave_rail();
            ev.launched = true;
            return ev;
        }
        self.pos = rail.at(s);
        self.rail = Some(Grind { rail: g.rail, s, dir });
        self.aim_crouch_and_brake(if input.jump { 1.0 } else { 0.0 }, 0.0, false);
        if input.jump {
            self.charge += dt;
        } else if self.jump_held {
            // On a rail the kick is along the board's up (`rider_ollie`, mode 4).
            self.vel += Vec3::Z * self.ollie_kick(self.vel.length());
            self.leave_rail();
            self.lock = 0.15;
            ev.jumped = true;
        }
        ev
    }

    /// Drops off the rail being ground, into the air.
    pub fn leave_rail(&mut self) {
        if let Some(g) = self.rail.take() {
            self.rail_ignore = Some((g.rail, 0.4));
            self.grounded = false;
            self.charge = 0.0;
        }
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
                if -into > ev.wall.unwrap_or(0.0) {
                    ev.wall = Some(-into);
                    ev.wall_normal = c.normal;
                    ev.wall_height = t.body_height - t.body_radius * c.normal.dot(up);
                    ev.wall_landable = c.normal.z >= t.land_min_nz;
                }
            }
        }
        target
    }
}

/// The boost's strength when the button goes down (`rider_boost`,
/// `0x114130`), by the meter (0–1): 1 above 2/3, 0.625 above 1/3, else 0.25.
pub fn boost_strength(meter: f32) -> f32 {
    if meter > 0.666667 {
        1.0
    } else if meter > 0.333333 {
        0.625
    } else {
        0.25
    }
}

/// The speed cap's boost level for a boost strength (`rider_speed_cap`).
fn boost_level(boost: f32) -> usize {
    match boost {
        b if b < 0.1 => 0,
        b if b < 0.4 => 1,
        b if b < 0.8 => 2,
        _ => 3,
    }
}

/// The share of its velocity an ollie keeps, by the seconds since the board
/// touched down: 0.694 within 0.539 s, rising to all of it by 1.35 s (`rider_ollie`).
fn ollie_keep(ground_time: f32) -> f32 {
    if ground_time > 0.538887 {
        let x = ((ground_time - 0.538887) * 1.23267).min(1.0);
        x + (1.0 - x) * 0.693988
    } else {
        0.693988
    }
}

/// `v` projected onto the plane with unit normal `n`, normalised; `None` if `v` is (nearly) along `n`.
pub fn flatten(v: Vec3, n: Vec3) -> Option<Vec3> {
    let f = v - n * v.dot(n);
    (f.length_squared() > 1e-8).then(|| f.normalize())
}

/// Whether a character rides goofy, by its files' name (`moby`, `arielle`,
/// …): the flag in its profile record (0x88 bytes each, the flag at
/// `0x5303B4` + character × 0x88), which setup copies to `Rider+0x324`
/// (`0x11D390` → `0x14EF70`). Moby, Allegra (Arielle), Elise and Psymon
/// ride goofy; Kaori, Mac, Zoe, Griff, Nate and Viggo regular.
pub fn goofy(character: &str) -> bool {
    matches!(character.to_ascii_lowercase().as_str(), "moby" | "arielle" | "allegra" | "elise" | "psymon")
}

/// A character's number by its files' name, as the game's tables order
/// them (the profile records, the Uber choices): 0 Moby, 1 Kaori, 2
/// Allegra (Arielle), 3 Mac, 4 Zoe, 5 Griff (`grommet`), 6 Elise, 7 Nate
/// (`rocco`), 8 Psymon, 9 Viggo (`deiter`).
pub fn character(name: &str) -> Option<usize> {
    let n = name.to_ascii_lowercase();
    ["moby", "kaori", "arielle", "mac", "zoe", "grommet", "elise", "rocco", "psymon", "deiter"].iter().position(|&c| c == n).or(match n.as_str() {
        "allegra" => Some(2),
        "griff" => Some(5),
        "nate" => Some(7),
        "viggo" => Some(9),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::Builder;
    use crate::surface::{KMH, STAT};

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

    /// Snow's forward deceleration at speed `v` (cm/s) along the board, no lean,
    /// no brake (`ground_friction`).
    fn snow_friction(v: f32) -> f32 {
        let m = (v / 1666.67).min(1.0);
        let soft = 1.0 / (1.0 + 0.319414 * STAT);
        v * surface::surface(0).friction.at(v * KMH) * (soft * (1.0 - m) + m)
    }

    #[test]
    fn a_ground_spin_turns_the_board_on_to_its_travel() {
        let (w, t) = (slope(0.0), Tuning::default());
        // Moving along +X, the nose 60° to the left, spinning clockwise.
        let mut b = Board::spawn(&w, Vec3::ZERO, Quat::from_rotation_z(std::f32::consts::FRAC_PI_3) * Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.ground_spin = std::f32::consts::FRAC_PI_2;
        for _ in 0..60 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert_eq!(b.ground_spin, 0.0);
        let off = b.vel.truncate().angle_to(b.heading.truncate()).abs();
        assert!(off < 0.3, "{off}");
    }

    #[test]
    fn goofy_riders_have_the_stance_flag_until_they_ride_switch() {
        assert!(goofy("moby") && goofy("Psymon") && !goofy("zoe") && !goofy("mac"));
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.goofy = true;
        assert!(b.stance());
        b.switch_stance();
        assert!(b.switch && !b.stance());
    }

    #[test]
    fn slides_down_a_slope_under_gravity_and_friction() {
        let (w, t) = (slope(20.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        assert!(b.grounded);
        let pull = surface::surface(0).gravity * 20f32.to_radians().sin();
        let mut expected = 0.0;
        for _ in 0..120 {
            b.step(&Input::default(), &w, &t, DT);
            expected += (pull - snow_friction(expected)) * DT;
        }
        assert!(b.grounded, "left the plane");
        assert!((b.speed() - expected).abs() < expected * 0.01, "speed {} vs {expected}", b.speed());
        let off = (b.pos.z + b.pos.x * 20f32.to_radians().tan()).abs();
        assert!(off < 0.5, "{off} cm off the plane");
    }

    #[test]
    fn friction_gives_a_terminal_speed_below_the_cap() {
        let w = slope(8.0);
        let t = Tuning::default();
        let x = -150_000.0;
        let mut b = Board::spawn(&w, Vec3::new(x, 0.0, -x * 8f32.to_radians().tan()), Vec3::X);
        assert!(b.grounded);
        let mut last = 0.0;
        for i in 0..60 * 40 {
            b.step(&Input::default(), &w, &t, DT);
            if i == 60 * 30 {
                last = b.speed();
            }
        }
        // Where the friction balances the pull.
        let pull = surface::surface(0).gravity * 8f32.to_radians().sin();
        let (mut lo, mut hi) = (0.0, 3000.0);
        for _ in 0..50 {
            let mid = (lo + hi) / 2.0;
            if snow_friction(mid) < pull { lo = mid } else { hi = mid }
        }
        assert!(lo < surface::cap_target(surface::surface(0), 0.0, 0));
        assert!((b.speed() - lo).abs() < lo * 0.02, "{} vs {lo}", b.speed());
        assert!((b.speed() - last).abs() < lo * 0.01, "still accelerating");
    }

    #[test]
    fn the_ground_caps_speed_and_bleeds_off_the_excess() {
        let t = Tuning::default();
        let cap = surface::cap_target(surface::surface(0), 0.0, 0);
        // Steep enough to pass the cap without one.
        let w = slope(30.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        for _ in 0..60 * 10 {
            b.step(&Input::default(), &w, &t, DT);
        }
        // Held to the cap at the start of each step, as in the game; the step's
        // acceleration comes after.
        assert!((0.0..10.0).contains(&(b.speed() - cap)), "{} vs {cap}", b.speed());
        // Landing fast (the cap is the air's), the cap falls 3% of the gap a step.
        b.vel = b.heading * 3000.0;
        b.cap = t.speed_cap;
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
        }
        let expected = cap + (t.speed_cap - cap) * 0.97f32.powi(30);
        assert!((b.speed() - expected).abs() < 15.0, "{} vs {expected}", b.speed());
    }

    #[test]
    fn ollie_height_and_air_time_follow_the_kick() {
        let w = slope(0.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let (press, release) = (Input { jump: true, ..Input::default() }, Input::default());
        // A full crouch from a standstill (the kick's floor there), held long
        // enough to escape the penalty for jumping just after touching down.
        for _ in 0..120 {
            b.step(&press, &w, &t, DT);
        }
        let ev = b.step(&release, &w, &t, DT);
        assert!(ev.jumped && !b.grounded);
        let (mut top, mut air) = (0f32, DT);
        while !b.grounded {
            top = top.max(b.pos.z);
            b.step(&release, &w, &t, DT);
            air += DT;
            assert!(air < 5.0);
        }
        // Along the normal tipped forward by 0.2: the vertical part.
        let v = 361.203 / 1.04f32.sqrt();
        // Stepped as the game steps (the position takes the old velocity), the
        // apex is half a step's rise above the continuous one.
        let h = v * v / (2.0 * t.gravity_rise) + v * DT / 2.0;
        let flight = v / t.gravity_rise + (2.0 * h / t.gravity_fall).sqrt();
        assert!((top - h).abs() < h * 0.04, "apex {top} vs {h}");
        assert!((air - flight).abs() < 3.0 * DT, "air time {air} vs {flight}");
    }

    #[test]
    fn a_full_charge_at_speed_kicks_harder_and_an_early_ollie_loses_speed() {
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.ground_time = 5.0;
        b.vel = b.heading * 1500.0;
        b.crouch.value = 1.0;
        assert!((b.ollie_kick(1500.0) - 708.414).abs() < 0.01);
        assert!((b.ollie_kick(500.0) - (500.0 * 0.357147 + 361.203)).abs() < 0.01);
        assert_eq!(ollie_keep(0.3), 0.693988);
        assert_eq!(ollie_keep(2.0), 1.0);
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
        let t = Tuning::default();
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
        let t = Tuning::default();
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
    fn boost_lifts_the_ground_cap() {
        // Measured: boosting, the speed rose to 2,763–2,768 cm/s and held.
        let t = Tuning::default();
        let w = slope(30.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.boost = boost_strength(1.0);
        let boost = Input { boost: true, ..Input::default() };
        for _ in 0..60 * 10 {
            b.step(&boost, &w, &t, DT);
        }
        let lifted = surface::cap_target(surface::surface(0), 0.0, 3);
        assert!((lifted - 2763.0).abs() < 1.0, "{lifted}");
        assert!((0.0..10.0).contains(&(b.speed() - lifted)), "boosting: {}", b.speed());
        b.boost = 0.0;
        for _ in 0..60 * 3 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert!(b.speed() < surface::cap_target(surface::surface(0), 0.0, 0) + 20.0, "after letting go: {}", b.speed());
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

    #[test]
    fn a_full_lock_carve_matches_the_measured_turn() {
        // Measured: ~2.1 rad/s at 20–22 m/s, the board ~11° inside the travel.
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = b.heading * 2100.0;
        let right = Input { steer: 1.0, ..Input::default() };
        for _ in 0..30 {
            b.step(&right, &w, &t, DT);
        }
        let (before, speed) = (b.vel.normalize(), b.speed());
        for _ in 0..30 {
            b.step(&right, &w, &t, DT);
        }
        let rate = before.angle_between(b.vel.normalize()) / 0.5;
        assert!(b.vel.cross(before).z > 0.0, "turned left");
        assert!((1.6..2.6).contains(&rate), "{rate} rad/s at {speed} cm/s");
        let inside = b.vel.normalize().angle_between(b.heading).to_degrees();
        assert!((6.0..16.0).contains(&inside), "board {inside}° inside the travel");
    }

    /// Flat ground with a 20 m rail along +X, 50 cm up, dropping `drop` cm
    /// over its length.
    fn railed(drop: f32) -> CollisionWorld {
        use crate::rail::{Rail, Rails};
        let mut w = slope(0.0);
        w.rails = Rails::new(vec![Rail::new("rail".into(), 0, vec![Vec3::new(0.0, 0.0, 50.0), Vec3::new(2000.0, 0.0, 50.0 - drop)])]);
        w
    }

    /// A board falling on to the rail's start from 1 m up at `vel`.
    fn drop_on(w: &CollisionWorld, vel: Vec3) -> (Board, Events) {
        let mut b = Board::spawn(w, Vec3::new(-50.0, 0.0, 150.0), Vec3::X);
        b.grounded = false;
        b.pos = Vec3::new(100.0, 0.0, 150.0) - vel * 0.25;
        b.vel = vel;
        let t = Tuning::default();
        let mut caught = Events::default();
        for _ in 0..60 {
            let ev = b.step(&Input::default(), w, &t, DT);
            if b.rail.is_some() {
                caught = ev;
                break;
            }
        }
        (b, caught)
    }

    #[test]
    fn grinds_a_rail_and_leaves_at_its_end() {
        let (w, t) = (railed(400.0), Tuning::default());
        let (mut b, ev) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        assert!(b.rail.is_some() && b.grounded && ev.landed.is_some(), "not caught: {b:?}");
        let speed = b.speed();
        let mut left = None;
        for k in 0..600 {
            let ev = b.step(&Input::default(), &w, &t, DT);
            if b.rail.is_none() {
                left = Some((k, ev));
                break;
            }
            assert!((b.pos.y).abs() < 1e-3, "off the rail: {:?}", b.pos);
        }
        let (_, ev) = left.expect("never left the rail");
        assert!(ev.launched && !b.grounded && b.pos.x > 2000.0, "{ev:?} {:?}", b.pos);
        // Downhill at 11.5°, the slope pull outweighs the friction.
        assert!(b.speed() > speed, "{} -> {}", speed, b.speed());
    }

    #[test]
    fn ollies_off_a_rail() {
        let (w, t) = (railed(0.0), Tuning::default());
        let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        assert!(b.rail.is_some());
        b.step(&Input { jump: true, ..Input::default() }, &w, &t, DT);
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.jumped && b.rail.is_none() && b.vel.z > 300.0, "{ev:?} {:?}", b.vel);
        // It doesn't catch the same rail again on the way down.
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
            assert!(b.rail.is_none());
        }
    }

    #[test]
    fn crossing_a_rail_does_not_catch_it() {
        let w = railed(0.0);
        let (b, _) = drop_on(&w, Vec3::new(0.0, 1000.0, -200.0));
        assert!(b.rail.is_none());
    }

    #[test]
    fn rides_on_to_a_rail_rising_out_of_the_snow() {
        use crate::rail::{Rail, Rails};
        let t = Tuning::default();
        let mut w = slope(0.0);
        // Flush with the snow at x = 500, 2 m up 10 m further on.
        w.rails = Rails::new(vec![Rail::new("rail".into(), 0, vec![Vec3::new(500.0, 0.0, -5.0), Vec3::new(1500.0, 0.0, 200.0)])]);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert!(b.rail.is_some(), "rode past it: {b:?}");
        // Beside it, the board rides by.
        let mut b = Board::spawn(&w, Vec3::new(0.0, 150.0, 0.0), Vec3::X);
        b.vel = Vec3::X * 1500.0;
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
            assert!(b.rail.is_none());
        }
    }
}
