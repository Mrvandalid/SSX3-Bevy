//! The RollerModifier (native 15, `native_roller` `0x2FCF78` →
//! `roller_add` `0x355880` → `rollermod_new` `0x35D538`; vtable
//! `0x48E9F0`): a knocked crash bag's rigid body. `docs/code/scripts.md`,
//! *Knocked objects*.
//!
//! The body keeps its centre of mass, its turn, its momentum and angular
//! momentum, and derives its velocities from them. Each tick
//! (`rollermod_tick`, `0x35E318`) it ages, rests when its energy has run
//! down, else integrates under gravity and a drag that grows with time,
//! then meets the slope through its sphere tree (`rollermod_collide`,
//! `0x35E890`). The world query is the caller's: [`Roller::tick`], then
//! [`Roller::collide`] with the contact of the tree placed at
//! [`Roller::matrix`].

use glam::{Mat3, Mat4, Quat, Vec3};

use crate::world::Touch;

/// The tick (`[gp−0x29F4]`, `[gp−0x29E0]`).
const DT: f32 = 1.0 / 60.0;
/// The bounce (`+0x14`, `[gp−0x2A04]`), the friction (`+0x18`,
/// `[gp−0x2A00]`) and the speed it bounces from (`+0x1C`, 10 km/h,
/// `[gp−0x29FC]`).
const RESTITUTION: f32 = 0.1;
const FRICTION: f32 = 0.4;
const BOUNCE_SPEED: f32 = 277.777_77;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Roller {
    /// The centre of mass in the world (`+0x30`) and the turn (`+0x40`).
    pub x: Vec3,
    pub q: Quat,
    /// Momentum and angular momentum (`+0x50`, `+0x60`).
    pub p: Vec3,
    pub l: Vec3,
    /// The mass (parameter 1, `+0x8`) and its inverse (`+0x70`).
    pub mass: f32,
    pub inv_mass: f32,
    /// The inverse inertia in the world (`+0x80`) and in the body
    /// (`+0x280`: half the sphere tree's).
    pub inv_inertia: Mat3,
    pub body_inv_inertia: Mat3,
    /// Velocity and spin (`+0xB0`, `+0xC0`).
    pub v: Vec3,
    pub w: Vec3,
    /// The centre of mass in the model (`+0x2B0`).
    pub com: Vec3,
    /// How deep a contact must go before it counts (`0x32C070`: half the
    /// tree's last level's radius).
    pub slack: f32,
    /// The energy's running average (`+0x4`), the clock (`+0x20`, s) and
    /// the drag (`+0x28`).
    pub energy: f32,
    pub clock: f32,
    pub drag: f32,
    /// The last triangle its query hit (`+0x2C0`), tried first next time.
    pub cache: Option<u32>,
}

impl Roller {
    /// A body for an instance at `matrix` (`rollermod_new`): its turn from
    /// the matrix (`0x31B210`), its centre of mass `com` placed by that
    /// turn applied twice (as `rollermod_matrix`, `0x35E238`, takes it
    /// back), half the tree's inverse inertia `inverse` (row-major), and
    /// the tree's last radius `last_radius`.
    pub fn new(matrix: Mat4, com: Vec3, inverse: [[f32; 3]; 3], last_radius: f32, mass: f32) -> Self {
        let r = Mat3::from_mat4(matrix);
        let r = Mat3::from_cols(r.x_axis.normalize_or_zero(), r.y_axis.normalize_or_zero(), r.z_axis.normalize_or_zero());
        let q = Quat::from_mat3(&r).normalize();
        let rot = Mat3::from_quat(q);
        let mut b = Roller {
            x: matrix.w_axis.truncate() + rot * (rot * com),
            q,
            p: Vec3::ZERO,
            l: Vec3::ZERO,
            mass,
            inv_mass: 1.0 / mass,
            inv_inertia: Mat3::IDENTITY,
            body_inv_inertia: Mat3::from_cols_array_2d(&inverse).transpose() * 0.5,
            v: Vec3::ZERO,
            w: Vec3::ZERO,
            com,
            slack: last_radius * 0.5,
            energy: 0.0,
            clock: 0.0,
            drag: 0.0,
            cache: None,
        };
        b.update_inertia();
        b.derive();
        b
    }

    /// Where the instance is drawn and collides (`rollermod_matrix`,
    /// `0x35E238`): its turn, at the centre of mass less the model's
    /// centre of mass turned twice.
    pub fn matrix(&self) -> Mat4 {
        let rot = Mat3::from_quat(self.q);
        Mat4::from_rotation_translation(self.q, self.x - rot * (rot * self.com))
    }

    /// The touching rider's kick (`rollermod_kick`, `0x35D8B0`, with the
    /// touch): half the speed into it along the rider's way, and up by
    /// 5000 / mass + 100 (at most 600); a spin of ten times the normal.
    /// The energy starts at P·v + L·ω.
    pub fn kick(&mut self, t: &Touch) {
        self.drag = 0.0;
        let up = (5000.0 / self.mass + 100.0).min(600.0);
        self.v = t.dir * t.speed / 2.0 + Vec3::new(0.0, 0.0, up);
        self.p = self.v / self.inv_mass;
        self.w = t.normal * 10.0;
        self.l = self.inv_inertia.inverse() * self.w;
        self.energy = self.p.dot(self.v) + self.l.dot(self.w);
    }

    /// The tick up to the collision (`rollermod_tick`). The clock runs; at
    /// 11 s the body is still, and from 16 s it sinks 10 cm a tick. Before
    /// that the energy's average takes 5% of (P·v + L·ω) / mass a tick; under
    /// 10,000, or at 10 s, the body comes to rest (the clock to 11).
    /// Otherwise the drag decays by a sixth and, at ten times it, at most
    /// 2, times 2 × clock + 1, slows both momenta; gravity pulls; and it
    /// integrates a step (`body_integrate`, `0x35CE08`). Returns whether it
    /// moved, so the collision follows.
    pub fn tick(&mut self) -> bool {
        self.clock += DT;
        if self.clock >= 11.0 {
            if self.clock >= 16.0 {
                self.x.z -= 10.0;
            }
            return false;
        }
        let m = if self.inv_mass == 0.0 { -1.0 } else { 1.0 / self.inv_mass };
        self.energy = self.energy * 0.95 + (self.p.dot(self.v) + self.l.dot(self.w)) * 0.05 / m;
        if self.energy < 10_000.0 || self.clock >= 10.0 {
            self.clock = 11.0;
            (self.p, self.l) = (Vec3::ZERO, Vec3::ZERO);
            self.derive();
            return false;
        }
        self.drag *= 0.833_333_3;
        let d = (self.drag * 10.0).clamp(0.0, 2.0) * (2.0 * self.clock + 1.0);
        let force = Vec3::new(0.0, 0.0, -980.0 / self.inv_mass) - self.p * d;
        let torque = -self.l * d;
        self.x += self.v * DT;
        let spin = Quat::from_xyzw(self.w.x, self.w.y, self.w.z, 0.0) * self.q * 0.5;
        self.q = (self.q + spin * DT).normalize();
        self.p += force * DT;
        self.l += torque * DT;
        self.update_inertia();
        self.derive();
        true
    }

    /// The contact with the slope after a tick (`rollermod_collide`): the
    /// tree's hit `(point, normal, depth)`, if any. Deeper than the slack,
    /// the body is pushed out to 2 cm short of it and both momenta lose
    /// 2.5%; then, if the contact point moves into the slope, an impulse
    /// there (bouncing only at 277.8 cm/s or more), the drag grows by a
    /// tick, and past 5 s the clock jumps to 10 (rest on the next tick).
    pub fn collide(&mut self, hit: Option<(Vec3, Vec3, f32)>) {
        let Some((point, n, depth)) = hit else { return };
        let pen = depth - self.slack;
        if pen <= 0.0 {
            return;
        }
        self.x += n * (pen + 2.0);
        self.l *= 0.975;
        self.w = self.inv_inertia * self.l;
        self.v *= 0.975;
        self.p = self.v / self.inv_mass;
        let r = point - self.x;
        if (self.v + self.w.cross(r)).dot(n) < 0.0 {
            let e = if self.v.length() >= BOUNCE_SPEED { RESTITUTION } else { 0.0 };
            self.impulse(e, FRICTION, point, n);
            self.drag += DT;
            if self.clock > 5.0 {
                self.clock = 10.0;
            }
        }
    }

    /// An impulse at `point` against normal `n` (`body_contact`,
    /// `0x35CF68`): with friction `f`, first one along the sliding that
    /// takes f × its speed out of it (if it slides over 0.001), after which
    /// a point no longer moving in is left alone; then one along `n` that
    /// turns the speed in to `e` × it out.
    fn impulse(&mut self, e: f32, f: f32, point: Vec3, n: Vec3) {
        let r = point - self.x;
        let mut vn = (self.v + self.w.cross(r)).dot(n);
        if f != 0.0 {
            let slide = self.v + self.w.cross(r) - n * vn;
            let speed = slide.length();
            if speed > 0.001 {
                let t = slide / speed;
                let j = -f * speed / (self.inv_mass + t.dot((self.inv_inertia * r.cross(t)).cross(r)));
                self.apply(r, t * j);
                vn = (self.v + self.w.cross(r)).dot(n);
                if vn > 0.0 {
                    return;
                }
            }
        }
        let j = -(e + 1.0) * vn / (self.inv_mass + n.dot((self.inv_inertia * r.cross(n)).cross(r)));
        self.apply(r, n * j);
    }

    /// An impulse `j` at `r` from the centre of mass (`body_apply`,
    /// `0x35D3D0`).
    fn apply(&mut self, r: Vec3, j: Vec3) {
        self.p += j;
        self.l += r.cross(j);
        self.derive();
    }

    /// Velocity and spin from the momenta (`body_derive`, `0x35CD50`).
    fn derive(&mut self) {
        self.v = self.p * self.inv_mass;
        self.w = self.inv_inertia * self.l;
    }

    /// The world's inverse inertia, R I⁻¹ Rᵀ (`body_inertia`, `0x35DD10`).
    fn update_inertia(&mut self) {
        let rot = Mat3::from_quat(self.q);
        self.inv_inertia = rot * self.body_inv_inertia * rot.transpose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crash bag's numbers: one sphere 135.9 cm round, its centre of mass
    /// (28.4, 17.1, 0) off the origin, inertia 7384.3 about each axis.
    fn bag(at: Vec3) -> Roller {
        let i = 1.0 / 7384.3;
        Roller::new(Mat4::from_translation(at), Vec3::new(28.37, 17.08, 0.0), [[i, 0.0, 0.0], [0.0, i, 0.0], [0.0, 0.0, i]], 88.44, 1.0)
    }

    #[test]
    fn a_kick_sends_it_up_and_along() {
        let mut b = bag(Vec3::ZERO);
        assert!((b.matrix().w_axis.truncate()).length() < 1e-3, "drawn where it stood");
        let t = Touch { point: Vec3::ZERO, dir: Vec3::X, normal: -Vec3::X, speed: 2000.0 };
        b.kick(&t);
        assert_eq!(b.v, Vec3::new(1000.0, 0.0, 600.0));
        assert!((b.w - Vec3::new(-10.0, 0.0, 0.0)).length() < 1e-3);
        // Without a slope it rises, then falls under gravity.
        let z0 = b.x.z;
        for _ in 0..30 {
            assert!(b.tick());
        }
        assert!(b.x.z > z0 + 100.0 && b.v.z < 600.0 - 400.0, "{:?} {:?}", b.x, b.v);
    }

    #[test]
    fn it_lands_rolls_and_comes_to_rest() {
        let mut b = bag(Vec3::new(0.0, 0.0, 100.0));
        b.kick(&Touch { point: Vec3::ZERO, dir: Vec3::X, normal: Vec3::Y, speed: 1500.0 });
        let mut ticks = 0;
        // Flat ground at z = 0: the sphere's centre is the centre of mass.
        while ticks < 1200 && b.clock < 11.0 {
            if b.tick() {
                let c = b.x;
                let depth = 135.87 - c.z;
                b.collide((depth > 0.0).then(|| (Vec3::new(c.x, c.y, 0.0), Vec3::Z, depth)));
            }
            ticks += 1;
        }
        assert!(b.clock >= 11.0 && ticks < 1200, "rests ({ticks} ticks)");
        assert!(b.x.x > 300.0, "rolled on {:?}", b.x);
        // It sits 2 cm short of half the last radius in the ground or above.
        assert!(b.x.z > 135.87 - 44.22 - 1.0 && b.x.z < 140.0, "{:?}", b.x);
        // Five seconds after resting it sinks.
        let z = b.x.z;
        for _ in 0..400 {
            b.tick();
        }
        assert!(b.x.z < z - 100.0);
    }
}
