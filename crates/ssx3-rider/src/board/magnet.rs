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
}

impl RailMagnet {
    /// What the race gives a rider: the players always, the AI with `ai`.
    pub fn for_rider(m: Option<RailMagnet>, human: bool) -> Option<RailMagnet> {
        m.filter(|m| human || m.ai)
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
