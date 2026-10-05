//! Rails: the grindable splines (`docs/formats/world.md` §6), sampled into
//! polylines with a grid for nearest-point queries. Which splines are rails is
//! told from their names (`spline_ARA1_RAIL_wood_1003`, `spline_ARA1_EventRail_0`,
//! `spline_BRA1_railslides_0004`); no data flag for it has turned up.

use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3};
use ssx3_formats::world::{World, names};

/// Spacing of the polyline samples (cm).
const STEP: f32 = 25.0;
/// Grid cell size (cm).
const CELL: f32 = 1000.0;

/// Whether a spline's name marks something to grind: rails, slides, boxcars,
/// and the teeter logs. Animation and creature paths, handplant spots and
/// half-pipe curves aren't.
pub fn is_grindable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if n.contains("anim") || n.contains("path") {
        return false;
    }
    ["rail", "slide", "boxcar", "teeter", "rayle"].iter().any(|k| n.contains(k))
}

/// Whether a spline's name marks a stall spot (`crate::stall`): the
/// handplant spots and the half-pipes' top lips. The game finds them by a
/// flag (mask 2 in its spline query, `0x334148`) that isn't in the spline
/// blocks; the names stand in for it.
pub fn is_stall_spot(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("handplant") || n.contains("top_curve")
}

#[derive(Debug, Clone)]
pub struct Rail {
    pub name: String,
    pub location: u8,
    pub points: Vec<Vec3>,
    /// Distance along the rail at each point (cm).
    pub dist: Vec<f32>,
    /// The spline it came from (location, id), if one.
    pub spline: Option<(u8, u32)>,
}

impl Rail {
    pub fn new(name: String, location: u8, points: Vec<Vec3>) -> Self {
        let mut dist = vec![0.0; points.len()];
        for i in 1..points.len() {
            dist[i] = dist[i - 1] + points[i].distance(points[i - 1]);
        }
        Rail { name, location, points, dist, spline: None }
    }

    pub fn length(&self) -> f32 {
        self.dist.last().copied().unwrap_or(0.0)
    }

    fn segment(&self, s: f32) -> usize {
        self.dist.partition_point(|&d| d <= s).clamp(1, self.points.len().max(2) - 1) - 1
    }

    /// The point `s` cm along the rail, clamped to its ends.
    pub fn at(&self, s: f32) -> Vec3 {
        let i = self.segment(s);
        let (a, b) = (self.points[i], self.points[i + 1]);
        let len = self.dist[i + 1] - self.dist[i];
        if len <= 0.0 { a } else { a.lerp(b, ((s - self.dist[i]) / len).clamp(0.0, 1.0)) }
    }

    /// The unit direction of travel at `s`, from start to end.
    pub fn tangent(&self, s: f32) -> Vec3 {
        let i = self.segment(s);
        (self.points[i + 1] - self.points[i]).normalize_or(Vec3::X)
    }
}

/// The closest point of a rail to a query.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RailHit {
    pub rail: usize,
    /// Distance along the rail (cm).
    pub s: f32,
    pub point: Vec3,
    pub dist: f32,
}

#[derive(Default)]
pub struct Rails {
    pub rails: Vec<Rail>,
    grid: HashMap<(i32, i32), Vec<(u32, u32)>>,
    /// Rails a script moves (a RailModifier): left out of the grid, with
    /// their points where the spline put them, and where they were a tick
    /// ago.
    moving: HashMap<usize, Vec<Vec3>>,
    before: HashMap<usize, Vec<Vec3>>,
    /// Rails a script turned off (native 35): not found.
    off: std::collections::HashSet<usize>,
}

impl Rails {
    pub fn new(rails: Vec<Rail>) -> Self {
        let mut grid: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
        for (r, rail) in rails.iter().enumerate() {
            for i in 0..rail.points.len().saturating_sub(1) {
                let (a, b) = (rail.points[i].truncate(), rail.points[i + 1].truncate());
                let (lo, hi) = (cell(a.min(b)), cell(a.max(b)));
                for x in lo.0..=hi.0 {
                    for y in lo.1..=hi.1 {
                        grid.entry((x, y)).or_default().push((r as u32, i as u32));
                    }
                }
            }
        }
        Rails { rails, grid, moving: HashMap::new(), before: HashMap::new(), off: Default::default() }
    }

    /// Makes a spline's rail one a script moves (a RailModifier): the rail
    /// already made of it, or a new one from `points`. Returns its index.
    pub fn attach(&mut self, spline: (u8, u32), name: &str, points: Vec<Vec3>) -> usize {
        let k = match self.rails.iter().position(|r| r.spline == Some(spline)) {
            Some(k) => k,
            None => {
                let mut r = Rail::new(name.to_string(), spline.0, points);
                r.spline = Some(spline);
                self.rails.push(r);
                self.rails.len() - 1
            }
        };
        self.moving.entry(k).or_insert_with(|| self.rails[k].points.clone());
        k
    }

    /// Moves an attached rail (a tick's move): `to_now` from where its
    /// spline put it.
    pub fn move_rail(&mut self, k: usize, to_now: Mat4) {
        if let Some(built) = self.moving.get(&k) {
            let now = built.iter().map(|p| to_now.transform_point3(*p)).collect();
            self.before.insert(k, std::mem::replace(&mut self.rails[k].points, now));
        }
    }

    /// The velocity of a rail's point `s` along it (cm/s): its last tick's
    /// move, zero for rails that stay put (`anim_rail_motion`, `0x34E160`,
    /// gives the game's from its object's motion).
    pub fn velocity(&self, k: usize, s: f32) -> Vec3 {
        match self.before.get(&k) {
            Some(before) if before.len() == self.rails[k].points.len() => {
                let then = Rail { points: before.clone(), ..self.rails[k].clone() };
                (self.rails[k].at(s) - then.at(s)) / crate::sim::DT
            }
            _ => Vec3::ZERO,
        }
    }

    /// Turns the rails made of a spline off or back on (native 35).
    pub fn set_off(&mut self, spline: (u8, u32), off: bool) {
        for k in (0..self.rails.len()).filter(|&k| self.rails[k].spline == Some(spline)) {
            if off {
                self.off.insert(k);
            } else {
                self.off.remove(&k);
            }
        }
    }

    /// The attached rail made of a spline, if one.
    pub fn attached(&self, spline: (u8, u32)) -> Option<usize> {
        self.moving.keys().copied().find(|&k| self.rails[k].spline == Some(spline))
    }

    /// The nearest rail point within `radius` of `p`.
    pub fn nearest(&self, p: Vec3, radius: f32) -> Option<RailHit> {
        let (lo, hi) = (cell(p.truncate() - Vec2::splat(radius)), cell(p.truncate() + Vec2::splat(radius)));
        let mut best: Option<RailHit> = None;
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for &(r, i) in self.grid.get(&(x, y)).into_iter().flatten() {
                    if !self.moving.contains_key(&(r as usize)) && !self.off.contains(&(r as usize)) {
                        self.segment_hit(r as usize, i as usize, p, radius, &mut best);
                    }
                }
            }
        }
        for &r in self.moving.keys().filter(|r| !self.off.contains(r)) {
            for i in 0..self.rails[r].points.len().saturating_sub(1) {
                self.segment_hit(r, i, p, radius, &mut best);
            }
        }
        best
    }

    fn segment_hit(&self, r: usize, i: usize, p: Vec3, radius: f32, best: &mut Option<RailHit>) {
        let rail = &self.rails[r];
        let (a, b) = (rail.points[i], rail.points[i + 1]);
        let ab = b - a;
        let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        let q = a + ab * t;
        let d = q.distance(p);
        if d <= radius && best.is_none_or(|h| d < h.dist) {
            *best = Some(RailHit { rail: r, s: rail.dist[i] + ab.length() * t, point: q, dist: d });
        }
    }
}

fn cell(p: Vec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

/// Every grindable spline of the world, sampled every [`STEP`] cm.
pub fn from_world(w: &World, names: &names::Names) -> Rails {
    from_world_by(w, names, is_grindable)
}

/// Every spline of the world whose name `keep` passes, sampled every
/// [`STEP`] cm.
pub fn from_world_by(w: &World, names: &names::Names, keep: fn(&str) -> bool) -> Rails {
    let by_id = names.by_id(names::list::SPLINES);
    let rails = w
        .splines
        .iter()
        .filter_map(|(location, rid, s)| {
            let name = by_id.get(&(*location, *rid))?;
            if !keep(name) {
                return None;
            }
            let points = sample(s);
            (points.len() >= 2).then(|| {
                let mut r = Rail::new(name.to_string(), *location, points);
                r.spline = Some((*location, *rid));
                r
            })
        })
        .collect();
    Rails::new(rails)
}

/// A spline as rail points, every [`STEP`] cm along each segment.
pub fn sample(s: &ssx3_formats::world::spline::Spline) -> Vec<Vec3> {
    let mut points = Vec::new();
    for seg in &s.segments {
        let n = (seg.length / STEP).ceil().max(1.0) as usize;
        let first = usize::from(!points.is_empty());
        points.extend((first..=n).map(|k| Vec3::from(seg.eval(k as f32 / n as f32))));
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An attached rail moved 10 cm in a tick runs at 600 cm/s; one that
    /// stays put, at 0.
    #[test]
    fn moving_rails_have_a_velocity() {
        let mut rails = Rails::new(vec![Rail::new("still".into(), 0, vec![Vec3::ZERO, Vec3::X * 500.0])]);
        let k = rails.attach((8, 3), "moving", vec![Vec3::new(0.0, 100.0, 0.0), Vec3::new(500.0, 100.0, 0.0)]);
        assert_eq!(rails.velocity(0, 100.0), Vec3::ZERO);
        rails.move_rail(k, Mat4::from_translation(Vec3::new(0.0, 0.0, 10.0)));
        assert!((rails.velocity(k, 250.0) - Vec3::new(0.0, 0.0, 600.0)).length() < 1e-2);
        let hit = rails.nearest(Vec3::new(250.0, 100.0, 15.0), 50.0).unwrap();
        assert_eq!(hit.rail, k);
    }

    #[test]
    fn names_tell_rails_from_paths() {
        for n in ["spline_ARA1_RAIL_wood_1003", "spline_ARA1_EventRail_0", "spline_BRA1_railslides_0004", "spline_ASS1_boxcar_0001", "spline_ARA1_logbreakteeter_1000"] {
            assert!(is_grindable(n), "{n}");
        }
        for n in ["spline_ARA1_logbreakteeteranim_1000", "spline_BHP1_handplant_01", "spline_ASS1_top_curve01", "spline_EBC1_ezrocketpath_0001"] {
            assert!(!is_grindable(n), "{n}");
        }
    }

    #[test]
    fn nearest_point_and_position_along() {
        let rail = Rail::new("r".into(), 0, vec![Vec3::ZERO, Vec3::new(1000.0, 0.0, 0.0), Vec3::new(1000.0, 1000.0, 0.0)]);
        assert_eq!(rail.length(), 2000.0);
        assert_eq!(rail.at(1500.0), Vec3::new(1000.0, 500.0, 0.0));
        assert_eq!(rail.tangent(1500.0), Vec3::Y);
        let rails = Rails::new(vec![rail]);
        let hit = rails.nearest(Vec3::new(400.0, 30.0, 40.0), 100.0).unwrap();
        assert!((hit.s - 400.0).abs() < 1e-3 && (hit.dist - 50.0).abs() < 1e-3, "{hit:?}");
        assert!(rails.nearest(Vec3::new(400.0, 300.0, 0.0), 100.0).is_none());
    }
}
