//! The `rail-magnet` mod's catch (`docs/mods.md`, `ssx3_mods::rail_magnet`):
//! tried only when the game's (`rail_find`) finds nothing, and only for a
//! rider the race gives it to ([`Board::magnet`]). None of it runs without
//! the mod.

use super::*;
use crate::rail::RailHit;

/// The mod's options as the catch takes them.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RailMagnet {
    /// The reach's capsule (its radius and half-length) × this.
    pub reach: f32,
    /// Every rail's nearest point in the near set tried, nearest first, not
    /// only the one nearest point (which a nearer rail masks).
    pub any_rail: bool,
    /// Off a rail the reach stays whole (the game shrinks it to −0.25 and
    /// regrows it over 0.6 s).
    pub recover: bool,
    /// A sphere of this radius (cm) at each rail's start that catches the
    /// board on contact, travelling into the rail.
    pub starts: Option<f32>,
    /// The spheres at the rails' ends too.
    pub ends: bool,
    /// On the snow, a rail up to this far (cm) above the board counts as at
    /// the board's height.
    pub lift: f32,
    /// The AI riders too (the race's to apply).
    pub ai: bool,
    /// Off a rail's end, the exit's vertical speed changed by up to this
    /// (cm/s) so the flight lands on a rail starting ahead
    /// ([`Board::magnet_aim`]); `None`, no aim.
    pub aim: Option<f32>,
    /// The flight's gravity rising and falling (cm/s², the race's
    /// [`Tuning::gravity_rise`], [`Tuning::gravity_fall`]), for the aim.
    #[serde(default = "game_gravity")]
    pub gravity: [f32; 2],
}

fn game_gravity() -> [f32; 2] {
    Tuning::GAME_GRAVITY
}

/// How far ahead (cm, along the travel) the aim looks for a rail.
const AIM_RANGE: f32 = 1500.0;

impl RailMagnet {
    /// What the race gives a rider: the players always, the AI with `ai`.
    pub fn for_rider(m: Option<RailMagnet>, human: bool) -> Option<RailMagnet> {
        m.filter(|m| human || m.ai)
    }

    /// The rail's ahead the aim would land on, off rail `left` at `at` with
    /// velocity `vel`: the nearest rail start (or end, with `ends`) ahead,
    /// within [`AIM_RANGE`] along the travel and 0.2 of that (and 50 cm)
    /// to the side, 8 m below to 3 m above, the rail running on the way the
    /// board goes; and the velocity that lands the board on it: the
    /// horizontal turned towards it at its speed, the vertical the one
    /// (within `aim` of the exit's) that meets the rail's height as the
    /// board gets there. `None` when no rail is ahead or it can't be met.
    pub fn aim_at(&self, world: &CollisionWorld, left: usize, at: Vec3, vel: Vec3) -> Option<(usize, Vec3, Vec3)> {
        let limit = self.aim?;
        let h = Vec3::new(vel.x, vel.y, 0.0);
        let speed = h.length();
        if speed < 300.0 {
            return None;
        }
        let fwd = h / speed;
        let mut best: Option<(usize, f32, bool)> = None;
        for r in world.rails.available() {
            let rail = &world.rails.rails[r];
            if r == left || rail.points.len() < 2 {
                continue;
            }
            let len = rail.length();
            let mut ends = vec![(rail.at(0.0), rail.tangent(0.0), false)];
            if self.ends {
                ends.push((rail.at(len), -rail.tangent(len), true));
            }
            for (p, inward, back) in ends {
                let d = p - at;
                let along = d.dot(fwd);
                let side = (Vec3::new(d.x, d.y, 0.0) - fwd * along).length();
                let runs = Vec3::new(inward.x, inward.y, 0.0).normalize_or_zero().dot(fwd);
                if (-100.0..=AIM_RANGE).contains(&along) && side <= 50.0 + 0.2 * along.max(0.0) && (-800.0..=300.0).contains(&d.z) && runs > 0.7 && best.is_none_or(|b| along < b.1) {
                    best = Some((r, along, back));
                }
            }
        }
        // A rail starting where the board is (within 1 m) goes on from the
        // one left: the catch takes it, no aim.
        let (rail, _, back) = best.filter(|b| 100.0 < b.1)?;
        // The rail's start, else (out of the aim's reach: fast, the board
        // leaves near it) up to 4 m along it, the first that can be met.
        let r = &world.rails.rails[rail];
        let reach = |target: Vec3| self.land_on(at, vel, target, speed, limit).map(|v| (rail, target, v));
        [0.0, 100.0, 200.0, 300.0, 400.0].into_iter().filter(|&s| s == 0.0 || s <= 0.5 * r.length()).find_map(|s| reach(r.at(if back { r.length() - s } else { s })))
    }

    /// The velocity that lands a flight from `at` on `target`: the
    /// horizontal `speed` towards it, the vertical within `limit` of
    /// `vel`'s that meets its height there; `None` if none does.
    fn land_on(&self, at: Vec3, vel: Vec3, target: Vec3, speed: f32, limit: f32) -> Option<Vec3> {
        let d = target - at;
        let dh = Vec3::new(d.x, d.y, 0.0);
        let to = dh.length();
        if to < 1.0 {
            return None;
        }
        let dir = dh / to;
        // The flight's steps (`air_substep`'s: the place by the old
        // velocity, then the horizontal drag and the gravity rising or
        // falling): the steps the horizontal takes to cover the distance
        // don't depend on the vertical, the height reached then rises with
        // the vertical speed, so halving finds it.
        let (mut steps, mut covered, mut hs) = (0u32, 0.0f32, speed);
        while covered < to {
            covered += hs / 60.0;
            hs -= hs / 300.0;
            steps += 1;
            if steps > 600 {
                return None;
            }
        }
        // The last step's share past the target.
        let over = (covered - to) / ((hs + hs / 299.0) / 60.0);
        let height = |vz: f32| {
            let (mut z, mut v, mut last) = (0.0f32, vz, 0.0f32);
            for _ in 0..steps {
                last = v / 60.0;
                z += last;
                v -= if 0.0 < v { self.gravity[0] } else { self.gravity[1] } / 60.0;
            }
            z - last * over
        };
        let (mut lo, mut hi) = (vel.z - limit, vel.z + limit);
        if height(lo) > d.z || height(hi) < d.z {
            return None;
        }
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if height(mid) < d.z { lo = mid } else { hi = mid }
        }
        Some(dir * speed + Vec3::Z * (0.5 * (lo + hi)))
    }
}

impl Board {
    /// The mod's catch: a start's sphere, else the rail points within 300 cm
    /// (each rail's nearest with `any_rail`, else the one nearest) not
    /// behind the board by 0.2 s of its travel and within the scaled reach,
    /// lowered by up to `lift` on the snow.
    pub(super) fn magnet_catch(&self, world: &CollisionWorld, m: &RailMagnet) -> Option<(RailHit, Vec3)> {
        let at = self.board_place();
        let speed = self.vel.length();
        let ahead = |p: Vec3| speed <= 0.001 || (p - at).dot(self.vel) >= -0.2 * speed;
        if let Some(r) = m.starts
            && let Some(hit) = self.magnet_end(world, at, r, m.ends)
        {
            return Some((hit, hit.tangent));
        }
        let near = Some(&self.contacts.near);
        let hits = if m.any_rail { world.rails.nearest_each(at, 300.0, near) } else { world.rails.nearest(at, 300.0, near).into_iter().collect() };
        hits.into_iter().find(|h| ahead(h.point) && self.magnet_reach(h, m)).map(|h| (h, h.tangent))
    }

    /// The nearest rail end within `radius` of the board that the board
    /// travels into (a start along the rail, an end against it).
    fn magnet_end(&self, world: &CollisionWorld, at: Vec3, radius: f32, ends: bool) -> Option<RailHit> {
        let mut best: Option<RailHit> = None;
        for r in world.rails.available() {
            let rail = &world.rails.rails[r];
            if rail.points.len() < 2 {
                continue;
            }
            let len = rail.length();
            let mut try_end = |s: f32, inward: Vec3| {
                let point = rail.at(s);
                let dist = point.distance(at);
                if dist <= radius && 0.0 < self.vel.dot(inward) && best.is_none_or(|b| dist < b.dist) {
                    best = Some(RailHit { rail: r, s, point, dist, tangent: rail.tangent(s) });
                }
            };
            try_end(0.0, rail.tangent(0.0));
            if ends {
                try_end(len, -rail.tangent(len));
            }
        }
        best
    }

    /// `rail_in_reach`'s capsule × the mod's reach, about the board bone
    /// raised by up to `lift` on the snow; the point alone (the mod has no
    /// use for the game's second test along the rail's line, which a
    /// larger capsule covers).
    fn magnet_reach(&self, hit: &RailHit, m: &RailMagnet) -> bool {
        let c = self.smooth.reach.value;
        let r = (50.0 * c + 30.0 * (1.0 - c)) * m.reach;
        let l = (170.0 * c + if self.press_side() != 0 { 50.0 } else { 100.0 } * (1.0 - c)) * m.reach;
        let half = (l - r).max(0.0);
        let x = self.board_axes_ee().map_or_else(|| self.board_axes().0, |(x, _, _)| x);
        let mut p = self.board_place();
        if self.physics_mode() == Mode::Ground {
            p.z += (hit.point.z - p.z).clamp(0.0, m.lift);
        }
        let along = x.dot(hit.point - p).clamp(-half, half);
        (p + x * along).distance(hit.point) <= r
    }

    /// The mod's aim, off rail `left`'s end into the air: the exit's
    /// velocity set to land on the rail ahead ([`RailMagnet::aim_at`]).
    pub(super) fn magnet_aim(&mut self, world: &CollisionWorld, left: usize) {
        let Some(m) = self.magnet else { return };
        if let Some((_, _, vel)) = m.aim_at(world, left, self.board_place(), self.vel) {
            self.vel = vel;
        }
    }

    /// The rider moved by `d` with the pose it last took (the mod's catch
    /// puts the board bone on the rail point).
    pub(super) fn magnet_move(&mut self, d: Vec3) {
        self.rider_move(d);
        for at in [self.posed.bone_at.as_mut().map(|b| &mut b.0), self.posed.hips_at.as_mut().map(|h| &mut h.0)].into_iter().flatten() {
            *at += d;
        }
        if let Some((at, _)) = &mut self.posed.child_at {
            *at += d;
        }
        self.posed.at += d;
    }
}
