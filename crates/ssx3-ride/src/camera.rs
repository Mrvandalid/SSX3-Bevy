//! The chase camera (`docs/code/camera.md`): the game's default chase
//! algorithms (DEFAULT_2/3/4, the Near, Mid and Far cameras; Mid is the
//! default, id 0x3D) run once a tick on a target, the rider's hips, then the
//! camera object keeps the camera clear of the ground (`0x15EE70`). Game
//! space throughout: cm, Z up.

use glam::Vec3;

use crate::collide::CollisionWorld;

/// How the rider moves (its physics mode, `rider_physics_mode`), as the
/// camera reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Ground,
    Air,
    Tumble,
    Frozen,
    Rail,
    Arc,
}


/// What the camera reads of its target (`RiderCameraTarget`, vtable
/// `0x45B3C8`): the hips bone's position (`0x11FF48`), the velocity, the
/// forward (`Rider+0x1B0`), the previous ground normal (`+0x380`), the
/// physics mode, the boost (`+0x2FC`), the crouch (`+0x220`) and the surface
/// (`+0x438`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub hips: Vec3,
    pub vel: Vec3,
    pub forward: Vec3,
    pub prev_normal: Vec3,
    pub mode: Mode,
    pub boost: f32,
    pub crouch: f32,
    pub surface: u16,
}

/// One chase algorithm's numbers (its method `+0x28`, e.g. `0x176E80` for
/// DEFAULT_3), by the stage that takes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// `0x1625D8`: the horizontal velocity's smoothing, k from p1 to p2 as
    /// the travel's |z| goes from p3 to p4 (p5–p8 on powder and surface 13).
    pub smooth: [f32; 8],
    /// `0x163080`: the distance p1, its growth p2 with the speed past p3
    /// (× its square root), the boost kick p4 decaying by p5 a tick, the
    /// smoothing growing p6 and shrinking p7.
    pub dist: [f32; 7],
    /// `0x1632E0`: the height: p1 × the speed past 50 km/h (× its square
    /// root) − p2, plus the larger of the tuck's p4 and the boost's p3;
    /// smoothed by p5.
    pub height: [f32; 5],
    /// `0x163420`: the field of view, p2 × π/4 (p1, p3 its speed and boost
    /// terms: none here), smoothed by p4 on the snow.
    pub fov: [f32; 4],
    /// `0x162C00`: the look-at's height over the hips, p1 + p2 at speed +
    /// p4 × boost + p3 × crouch, smoothed by p5.
    pub look: [f32; 5],
    /// `0x164710`: on a rail, the camera drawn to p1 above the line behind,
    /// smoothed by p2.
    pub rail: [f32; 2],
    /// The height term's starting value (method `+0x68`).
    pub height0: f32,
}

const SMOOTH: [f32; 8] = [0.271_361, 0.9, 0.294_207, 0.851_393, 0.85, 0.97, 0.1, 0.6];

/// DEFAULT_2 (id 0x3C, `0x176B80`): the Near camera.
pub const NEAR: Params = Params {
    smooth: SMOOTH,
    dist: [222.846, 5.9164, 76.6866, 5.25, 1.766_84, 0.923_978, 0.907_415],
    height: [5.748_74, 27.035, 8.820_35, 7.998_48, 0.978_392],
    fov: [0.0, 0.965_179, 1.0, 0.95],
    look: [57.041, 1.552_13, 10.3781, 10.0665, 0.924_191],
    rail: [120.86, 0.970_698],
    height0: 61.688,
};

/// DEFAULT_3 (id 0x3D, `0x176E80`): the Mid camera, the default.
pub const MID: Params = Params {
    smooth: SMOOTH,
    dist: [300.925, 11.5498, 76.6866, 10.7552, 1.766_84, 0.923_978, 0.907_415],
    height: [11.6788, 31.2256, 11.3924, 9.334_69, 0.978_392],
    fov: [0.0, 0.959_908, 1.0, 0.95],
    look: [31.1026, 0.374_691, 12.3327, 10.5891, 0.924_191],
    rail: [146.389, 0.970_698],
    height0: 61.688,
};

/// DEFAULT_4 (id 0x3E, `0x177180`): the Far camera.
pub const FAR: Params = Params {
    smooth: SMOOTH,
    dist: [505.798, 11.5498, 76.6866, 11.3819, 1.766_84, 0.923_978, 0.907_415],
    height: [13.0212, 98.8478, 12.2936, 13.0583, 0.978_392],
    fov: [0.0, 0.965_348, 1.0, 0.95],
    look: [50.027, 2.578_11, 13.9774, 10.7488, 0.924_191],
    rail: [167.947, 0.970_698],
    height0: 61.688,
};

/// The travel-direction filter's coefficients (`+0x380`, `+0x384`, `+0x388`).
const FILTER: [f32; 3] = [0.011_394_5, 0.0, 0.001_278_51];

/// The chase camera: the algorithm's state (its object, 0x390 bytes) and
/// the camera object's ground clearance.
#[derive(Debug, Clone, PartialEq)]
pub struct Chase {
    pub params: Params,
    /// The camera (`+0x40`), the point it looks at (`+0x20`), the vertical
    /// field of view (rad, `+0x00`).
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    /// The last velocity worth keeping (`+0x1B0`) and the smoothed
    /// horizontal velocity (`+0x100`).
    saved_vel: Vec3,
    flat_vel: Vec3,
    /// The smoothed travel direction (`+0x80`), the last velocity (`+0x1C0`)
    /// and the filter on how fast it turns (`+0x340`…`+0x37C`).
    dir: Vec3,
    last_vel: Vec3,
    raw: [f32; 5],
    filtered: [f32; 5],
    residual: [f32; 5],
    slot: usize,
    /// The distance (`+0x1D0`), the boost kick and the boost last tick
    /// (`+0x1E8`, `+0x1EC`).
    dist: f32,
    kick: f32,
    last_boost: f32,
    /// The height term (`+0x1D4`) and its tuck part held in the air (`+0x204`).
    height: f32,
    tuck: f32,
    /// The field of view's scale (`+0x1DC`).
    fov_scale: f32,
    /// After a stall: the time since (`+0x1E0`) and the offset kept (`+0xB0`).
    arc_time: f32,
    arc_offset: Vec3,
    /// The look-at's height (`+0x1E4`) and its crouch part held in the air
    /// (`+0x208`).
    look_height: f32,
    look_crouch: f32,
    /// The rail pull (`+0xC0`).
    rail_pull: Vec3,
    /// The stopped camera (`+0x300`, `+0x248`, `+0x1A0`).
    stop_state: u8,
    stop_weight: f32,
    stop_offset: Vec3,
    /// The camera object's clearance offset (`+0x460`) and the last normal
    /// met (`+0x470`).
    lift: f32,
    lift_normal: Vec3,
    /// The camera as drawn: the algorithm's, lifted clear of the ground.
    pub view: Vec3,
}

/// smoothstep, held to 1.
fn ease(t: f32) -> f32 {
    let t2 = t * t;
    (t2 * 3.0 - 2.0 * t2 * t).min(1.0)
}

impl Chase {
    /// Activates the algorithm on a target (`0x166CD0`, then DEFAULT_3's
    /// `0x177050`): the direction tilted down behind the rider (559.7 cm
    /// along the forward, 300 down), the stopped camera half faded in on an
    /// offset 250 cm along the forward, then one step.
    pub fn new(params: Params, target: &Target) -> Self {
        let f = target.forward;
        let mut c = Chase {
            params,
            eye: target.hips - f * 300.0,
            look: target.hips,
            fov: params.fov[1] * std::f32::consts::FRAC_PI_4,
            saved_vel: f,
            flat_vel: Vec3::new(target.vel.x, target.vel.y, 0.0),
            dir: (f * 559.744 - Vec3::Z * 300.0).normalize_or(f),
            last_vel: f * 2.0,
            raw: [0.0; 5],
            filtered: [0.0; 5],
            residual: [0.0; 5],
            slot: 0,
            dist: params.dist[0],
            kick: 0.0,
            last_boost: 0.0,
            height: params.height0,
            tuck: 0.0,
            fov_scale: 1.0,
            arc_time: 10.0,
            arc_offset: Vec3::ZERO,
            look_height: 0.0,
            look_crouch: 0.0,
            rail_pull: Vec3::ZERO,
            stop_state: 1,
            stop_weight: 0.5,
            stop_offset: f * 250.0,
            lift: 0.0,
            lift_normal: Vec3::Z,
            view: target.hips - f * 300.0,
        };
        c.compute(target);
        c.view = c.eye;
        c
    }

    /// A tick: the algorithm (`0x162558` → its method `+0x28`), then the
    /// camera object's ground clearance (`0x15EE70`).
    pub fn step(&mut self, target: &Target, world: &CollisionWorld) {
        self.compute(target);
        self.clear_ground(world);
    }

    /// The camera too near its target, or lost: put back 200 cm behind and
    /// 50 cm up (`0x1681C0`, after each stage).
    fn sanity(&mut self, target: &Target) {
        if self.look.distance(self.eye) < 20.0 {
            self.eye = target.hips - target.forward * 200.0 + Vec3::Z * 50.0;
            self.look = target.hips;
        }
    }

    /// The algorithm's stages (DEFAULT_3's `0x176E80`; the others differ
    /// only in their numbers).
    fn compute(&mut self, t: &Target) {
        let p = self.params;
        let (air, arc, rail) = (t.mode == Mode::Air, t.mode == Mode::Arc, t.mode == Mode::Rail);

        // `0x1625D8`: the velocity kept above 27.8 cm/s; its horizontal part
        // smoothed, harder the steeper the travel (and on powder by other
        // numbers); with the vertical part, the camera's velocity.
        let mut v = t.vel;
        if v.length() < 27.777_8 {
            v = self.saved_vel;
        }
        self.saved_vel = v;
        let mut flat = Vec3::new(v.x, v.y, 0.0);
        let rise = Vec3::new(0.0, 0.0, v.z);
        let vdir = v.normalize_or_zero();
        let s = &p.smooth;
        let (k0, k1, z0, z1) = if matches!(t.surface, 2 | 3 | 13) { (s[4], s[5], s[6], s[7]) } else { (s[0], s[1], s[2], s[3]) };
        let tz = ((vdir.z.abs() - z0) / (z1 - z0)).clamp(0.0, 1.0);
        let k = k0 + (k1 - k0) * tz;
        if air && flat.length() < 27.777_8 {
            flat = self.flat_vel;
        }
        self.flat_vel = self.flat_vel * k + flat * (1.0 - k);
        let vel = self.flat_vel + rise;
        let speed = vel.length();

        // `0x162BF0`: the look-at starts at the hips.
        self.look = t.hips;

        // `0x162CE8`: the travel direction follows the camera's velocity,
        // faster the more it has been turning (a filtered angle).
        if speed > 27.777_8 {
            let mut v = t.vel;
            if v.length_squared() < 1.0 {
                v = self.last_vel;
            }
            self.last_vel = v;
            let m = self.dir.length() * v.length();
            let theta = if m < 0.001 { 0.0 } else { std::f32::consts::FRAC_PI_2 - (self.dir.dot(v) / m).clamp(-1.0, 1.0).asin() };
            let x = (theta - 0.190_825).max(0.0);
            let i = self.slot;
            let (y_prev, x_prev) = (self.filtered[(i + 4) % 5], self.raw[(i + 4) % 5]);
            let sum: f32 = self.residual.iter().sum();
            self.raw[i] = x;
            let y = y_prev + (x - y_prev) * FILTER[0] + sum * FILTER[1] + (x_prev - x) * FILTER[2];
            self.filtered[i] = y;
            self.residual[i] = x - y;
            self.slot = (i + 1) % 5;
            let w = (1.0 - (y * 2.521_41).clamp(0.0, 1.0)) * 0.039_464_1 + 0.955_527;
            self.dir = self.dir * w + vel / speed * (1.0 - w);
        }
        let dir = self.dir.normalize_or(t.forward);

        // `0x163080`: the distance, longer with speed (and a boost kick),
        // the camera behind the hips along the travel.
        let d = &p.dist;
        let over = (speed - d[2]).max(0.0);
        let far = d[0].max(d[0] + d[1] * over * 1e-4 * over.sqrt());
        if self.last_boost < t.boost {
            self.kick = d[3] * t.boost.sqrt();
        }
        let b = (self.kick - d[4]).max(0.0);
        (self.last_boost, self.kick) = (t.boost, b);
        let want = (5.0 * d[0]).min(far) + b;
        let k = if want < self.dist { d[6] } else { d[5] };
        self.dist = k * self.dist + (1.0 - k) * want;
        self.eye = self.look - dir * self.dist;
        self.sanity(t);

        // `0x1632E0`: the height: up at low speed, down at speed, lower
        // tucked at speed or boosting.
        let h = &p.height;
        let over = (speed - 1388.89).max(0.0);
        let ramp = ((speed - 833.333) / 833.333).clamp(0.0, 1.0);
        let tuck = if !air { ramp * ramp * h[3] * (t.crouch - 0.5) } else { self.tuck };
        self.tuck = tuck;
        let boost = h[2] * t.boost.sqrt();
        let want = h[0] * over * 1e-4 * over.sqrt() - h[1] + tuck.max(boost);
        self.height = h[4] * self.height + (1.0 - h[4]) * want;
        self.eye.z -= self.height;
        self.sanity(t);

        // `0x163420`: the field of view.
        let f = &p.fov;
        let k = match t.mode {
            Mode::Air => 1.0,
            Mode::Ground => f[3],
            _ => 0.999,
        };
        self.fov_scale = k * self.fov_scale + (1.0 - k) * (f[0] * speed * 1e-7 * speed + 1.0 + (f[2] - 1.0) * t.boost);
        self.fov = f[1] * std::f32::consts::FRAC_PI_4 * self.fov_scale;
        self.sanity(t);

        // `0x1634C0`: after a stall the camera comes back from where the
        // stall left it over 2 s.
        if !arc {
            if self.arc_time < 5.0 {
                self.arc_time += 1.0 / 60.0;
                if self.arc_time < 2.003_68 {
                    let s = ease(self.arc_time / 2.003_68);
                    self.eye = (self.look - self.arc_offset) * (1.0 - s) + self.eye * s;
                }
            }
        } else {
            self.arc_offset = self.look - self.eye;
            self.arc_time = 0.0;
        }
        self.sanity(t);

        // `0x162C00`: the look-at above the hips.
        let l = &p.look;
        let x = ((speed - 1388.89).max(0.0) * 0.000_514_286).min(1.0);
        let crouch = if !air { t.crouch } else { self.look_crouch };
        self.look_crouch = crouch;
        self.look_height = l[4] * self.look_height + (1.0 - l[4]) * (l[0] + x * l[1] + t.boost * l[3] + l[2] * crouch);
        self.look.z += self.look_height;
        self.sanity(t);

        // `0x163668` (its takeoff and landing bumps not ported): never
        // nearer than 50 cm.
        let d = self.look.distance(self.eye);
        if d < 50.0 {
            self.eye = self.look - (self.look - self.eye).normalize_or(dir) * 50.0;
        }
        self.sanity(t);

        // `0x164710`: on a rail, drawn toward the line behind, raised.
        let r = &p.rail;
        let pull = if rail && speed > 0.0 {
            let d = self.look.distance(self.eye);
            self.look - vel / speed * d + Vec3::Z * r[0] - self.eye
        } else {
            Vec3::ZERO
        };
        self.rail_pull = r[1] * self.rail_pull + (1.0 - r[1]) * pull;
        self.eye += self.rail_pull;
        self.sanity(t);

        // `0x164418`: slower than 15 km/h on the snow, the camera holds its
        // offset and looks at the hips, fading in and out over 1.5 s.
        let slow = speed * 0.036 < 15.0 && !air && !arc;
        match (self.stop_state, slow) {
            (3, true) => (self.stop_state, self.stop_weight, self.stop_offset) = (0, 0.0, self.look - self.eye),
            (2, false) => (self.stop_state, self.stop_weight) = (1, 1.0),
            (0, false) => self.stop_state = 1,
            (1, true) => self.stop_state = 0,
            _ => {}
        }
        match self.stop_state {
            0 => {
                self.stop_weight = (self.stop_weight + (1.0 / 60.0) / 1.5).min(1.0);
                if self.stop_weight == 1.0 {
                    self.stop_state = 2;
                }
            }
            1 => {
                self.stop_weight = (self.stop_weight - (1.0 / 60.0) / 1.5).max(0.0);
                if self.stop_weight == 0.0 {
                    self.stop_state = 3;
                }
            }
            _ => {}
        }
        if self.stop_state != 3 {
            let s = ease(self.stop_weight);
            let now = self.look - self.eye;
            let mut o = now * (1.0 - s) + self.stop_offset * s;
            let len = o.length();
            if len > 0.0 {
                o *= (now.length() * 0.5 + len * 0.5) / len;
            }
            self.look = self.look * (1.0 - s) + t.hips * s;
            self.eye = self.look - o;
        }
        self.sanity(t);
    }

    /// The camera object's ground clearance (`0x15EE70`): a vertical probe
    /// through the camera (±300 × s, 50 cm to one side, s = 1 / max(0.05,
    /// the view's flatness)) keeps it 50 × s clear of the surface below and
    /// of a ceiling above, and lifts it out of ground it has sunk into (by
    /// up to 150 cm); the offset decays by 0.97 a tick, and the camera keeps
    /// its distance to the look-at.
    fn clear_ground(&mut self, world: &CollisionWorld) {
        let p = self.eye + Vec3::Z * self.lift;
        let d = self.look - p;
        let (len, flat) = (d.length(), Vec3::new(d.x, d.y, 0.0).length());
        let keep = self.look.distance(self.eye);
        let ratio = flat / (flat * flat + len * len).sqrt().max(1e-6);
        let s = 1.0 / ratio.max(0.05);
        let (reach, clear) = (s * 300.0, s * 50.0);
        let side = d.cross(Vec3::Z);
        let sign = if self.lift_normal.dot(side) > 0.0 { -1.0 } else { 1.0 };
        let off = side.normalize_or_zero() * (sign * 50.0);
        let top = p + Vec3::Z * reach + off;
        if let Some(hit) = world.raycast(top, Vec3::NEG_Z, 2.0 * reach) {
            let t = hit.t / (2.0 * reach);
            let n = hit.outward;
            if t > 0.5 {
                let below = reach * (2.0 * t - 1.0);
                if n.z <= 0.0 {
                    let drop = below + clear;
                    self.lift -= if drop > 150.0 { 0.0 } else { drop };
                } else {
                    self.lift += (clear - below).max(0.0);
                }
            } else {
                let above = reach * (1.0 - 2.0 * t);
                if n.z > 0.0 {
                    let rise = above + clear;
                    self.lift += if rise > 150.0 { 0.0 } else { rise };
                } else {
                    self.lift -= (clear - above).max(0.0);
                }
            }
            self.lift_normal = n;
        }
        let lifted = self.eye + Vec3::Z * self.lift;
        self.view = self.look - (self.look - lifted).normalize_or(Vec3::Z) * keep;
        self.lift *= 0.97;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::Builder;

    fn flat_world() -> CollisionWorld {
        let mut b = Builder::default();
        let h = 100_000.0;
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(4000.0)
    }

    fn riding(at: Vec3, speed: f32) -> Target {
        Target { hips: at + Vec3::Z * 90.0, vel: Vec3::X * speed, forward: Vec3::X, prev_normal: Vec3::Z, mode: Mode::Ground, boost: 0.0, crouch: 0.0, surface: 0 }
    }

    #[test]
    fn behind_and_above_at_the_mid_distance() {
        let w = flat_world();
        let mut t = riding(Vec3::ZERO, 1000.0);
        let mut c = Chase::new(MID, &t);
        for _ in 0..600 {
            t.hips += t.vel / 60.0;
            c.step(&t, &w);
        }
        let back = t.hips - c.eye;
        // 333 cm behind at 10 m/s (300.9 + 11.55 × 923^1.5 / 10⁴), 31 cm up
        // (the start's downward tilt still fading), looking 31 cm over the hips.
        assert!((back.x - 333.3).abs() < 2.0 && back.y.abs() < 1.0, "{back:?}");
        assert!((31.0..40.0).contains(&(c.eye.z - t.hips.z)), "{}", c.eye.z - t.hips.z);
        assert!((c.look.z - (t.hips.z + 31.1)).abs() < 1.0);
        assert!((c.fov - 0.753_9).abs() < 1e-3);
        assert!(c.view.z >= c.eye.z - 1e-3);
    }

    #[test]
    fn faster_is_farther_and_lower() {
        let w = flat_world();
        let (mut slow, mut fast) = (riding(Vec3::ZERO, 1000.0), riding(Vec3::ZERO, 3000.0));
        let (mut a, mut b) = (Chase::new(MID, &slow), Chase::new(MID, &fast));
        for _ in 0..600 {
            slow.hips += slow.vel / 60.0;
            fast.hips += fast.vel / 60.0;
            a.step(&slow, &w);
            b.step(&fast, &w);
        }
        let (da, db) = (slow.hips.x - a.eye.x, fast.hips.x - b.eye.x);
        assert!(db > da + 100.0, "{da} {db}");
        assert!(b.eye.z - fast.hips.z < a.eye.z - slow.hips.z, "lower at speed");
    }

    #[test]
    fn the_camera_keeps_clear_of_the_ground() {
        let w = flat_world();
        // Hips low over the snow: the plain eye would sit in the ground.
        let mut t = riding(Vec3::new(0.0, 0.0, -80.0), 3000.0);
        let mut c = Chase::new(FAR, &t);
        for _ in 0..300 {
            t.hips += t.vel / 60.0;
            c.step(&t, &w);
        }
        assert!(c.view.z > 30.0, "{:?} {:?}", c.eye, c.view);
    }
}
