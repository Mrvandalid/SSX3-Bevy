//! Lines to ride: a location's race line as one polyline, and an autopilot
//! that steers a board along any line (the start of AI riders, and a way to
//! test the physics on the real courses without a player).

use glam::Vec3;
use ssx3_formats::world::aip;

use ssx3_rider::board::{Board, Input, flatten};

/// A polyline with distances along it (cm).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Line {
    pub points: Vec<Vec3>,
    /// `along[i]`: distance from the start to `points[i]`.
    pub along: Vec<f32>,
    /// A path's steps as the game holds them (a direction, unit in x and
    /// y, and a length along the ground), when the line is one
    /// ([`Line::from_steps`]); empty for a line made from points.
    pub steps: Vec<(Vec3, f32)>,
}

impl Line {
    /// A path through `points`, measured in the ground plane: the file's
    /// steps are a direction unit in x and y (its z the slope) and a length
    /// along the ground, so the game's distances along a path (`path_length`,
    /// `path_point_at`, the events' places) are horizontal.
    pub fn new(points: Vec<Vec3>) -> Self {
        let mut along = Vec::with_capacity(points.len());
        let mut d = 0.0;
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                d += (*p - points[i - 1]).truncate().length();
            }
            along.push(d);
        }
        Line { points, along, steps: Vec::new() }
    }

    /// A path from its start and steps as the game walks them: each point
    /// the last plus the step's direction × its length (`vmulx`, `vadd`),
    /// each distance along the last plus the length (`add.s`), as
    /// `path_project_cached` and `path_point_at` accumulate them.
    pub fn from_steps(start: Vec3, steps: &[[f32; 4]]) -> Self {
        use ssx3_rider::fpu::{add3, fadd, scale3};
        let steps: Vec<(Vec3, f32)> = steps.iter().map(|s| (Vec3::new(s[0], s[1], s[2]), s[3])).collect();
        let (mut points, mut along) = (vec![start], vec![0.0]);
        for &(d, len) in &steps {
            points.push(add3(*points.last().unwrap(), scale3(d, len)));
            along.push(fadd(*along.last().unwrap(), len));
        }
        Line { points, along, steps }
    }

    pub fn length(&self) -> f32 {
        self.along.last().copied().unwrap_or(0.0)
    }

    /// The point `s` cm along the line, clamped to its ends.
    pub fn at(&self, s: f32) -> Vec3 {
        if !self.steps.is_empty() {
            return self.point_at(s);
        }
        let Some(&last) = self.points.last() else { return Vec3::ZERO };
        let i = self.along.partition_point(|&a| a <= s);
        if i == 0 {
            return self.points[0];
        }
        if i >= self.points.len() {
            return last;
        }
        let (a, b) = (self.along[i - 1], self.along[i]);
        let k = if b > a { (s - a) / (b - a) } else { 0.0 };
        self.points[i - 1].lerp(self.points[i], k)
    }

    /// `path_point_at` (`0x26A848`): from the start, step by step, the
    /// distance left less each step's length (`sub.s`) until a step holds
    /// it, then that step's point plus its direction × what is left; past
    /// the end, the last point.
    fn point_at(&self, mut s: f32) -> Vec3 {
        use ssx3_rider::fpu::{add3, fsub, scale3};
        for (i, &(d, len)) in self.steps.iter().enumerate() {
            if s < len {
                return add3(self.points[i], scale3(d, s));
            }
            s = fsub(s, len);
        }
        *self.points.last().unwrap()
    }

    /// The unit direction of the line at `s`.
    pub fn direction(&self, s: f32) -> Vec3 {
        (self.at(s + 200.0) - self.at(s - 200.0)).normalize_or(Vec3::X)
    }

    /// The direction of the segment `s` lies on (the game's path segments
    /// are a direction and a length, `0x26A5E0`); the first or last past
    /// the ends.
    pub fn segment_direction(&self, s: f32) -> Vec3 {
        let n = self.points.len();
        if n < 2 {
            return Vec3::X;
        }
        let i = self.along.partition_point(|&a| a <= s).clamp(1, n - 1);
        (self.points[i] - self.points[i - 1]).normalize_or(Vec3::X)
    }

    /// The distance along the line of the point closest to `p`, searching
    /// within `window` cm of `hint`.
    /// `path_project_cached` (`0x26A360`) flat, as the riders follow their
    /// AI paths each tick (`rider_ai_path_update`): on each step (its
    /// direction d, unit in x and y, and its length along the ground) the
    /// distance in is the point's offset in x and y dotted with d, clamped
    /// to the step; the step whose point there lies nearest in x and y
    /// wins. With a cache (the step last
    /// found and its distance along) it starts there, stops at the first
    /// step holding the projection unclamped, and gives up 3,000 cm past
    /// the cached distance; without one it scans the whole line. Returns
    /// the distance along, the point on the line and the distance off it
    /// (x and y).
    pub fn project_flat(&self, p: Vec3, cache: &mut Option<(usize, f32)>) -> (f32, Vec3, f32) {
        if !self.steps.is_empty() {
            return self.project_steps(p, cache);
        }
        let (mut i, mut at, limit) = match *cache {
            Some((i, at)) => (i, at, at + 3000.0),
            None => (0, 0.0, f32::MAX),
        };
        let mut best = (1e37f32, 0.0, self.points.first().copied().unwrap_or(p));
        while i + 1 < self.points.len() {
            let a = self.points[i];
            let step = self.points[i + 1] - a;
            let len = step.truncate().length();
            let d = if len > 0.0 { step / len } else { Vec3::ZERO };
            let o = p - a;
            let t = o.x * d.x + o.y * d.y;
            let inside = t.clamp(0.0, len);
            let q = a + d * inside;
            let off = (p - q).truncate().length_squared();
            if off < best.0 {
                best = (off, at + inside, q);
                *cache = Some((i, at));
                if limit < f32::MAX && inside == t {
                    break;
                }
            }
            if limit < at {
                break;
            }
            at += len;
            i += 1;
        }
        (best.1, best.2, best.0.sqrt())
    }

    /// [`Self::project_flat`] on a path's own steps, op by op as
    /// `path_project_cached` (`0x26A360`, flat) does it: each step's
    /// projection t = o.x d.x + o.y d.y (`mul.s`, `add.s`), held to
    /// [0, the length], its point the step's start + d × that (`vmulx`,
    /// `vadd`), the distance² in x and y to it (`mul.s`, `add.s`); the
    /// distance along the step's start + the held t; the distance off the
    /// path (`+0x4C8`) the root of the nearest one's distance² (`sqrt.s`).
    fn project_steps(&self, p: Vec3, cache: &mut Option<(usize, f32)>) -> (f32, Vec3, f32) {
        use ssx3_rider::fpu::{add3, fadd, fsqrt, mul, scale3, sub3};
        let cached = cache.is_some();
        let (mut i, mut at, limit) = match *cache {
            Some((i, at)) => (i, at, fadd(at, 3000.0)),
            None => (0, 0.0, 1e37),
        };
        let (mut best, mut along, mut nearest) = (1e37f32, 0.0, p);
        while i < self.steps.len() {
            let (d, len) = self.steps[i];
            let start = self.points[i];
            let o = sub3(p, start);
            let t = fadd(mul(o.x, d.x), mul(o.y, d.y));
            let held = if 0.0 <= t { t.min(len) } else { 0.0 };
            let q = add3(start, scale3(d, held));
            let e = sub3(p, q);
            let off = fadd(mul(e.x, e.x), mul(e.y, e.y));
            if off < best {
                (best, along, nearest) = (off, fadd(at, held), q);
                *cache = Some((i, at));
                if cached && held == t {
                    break;
                }
            }
            if limit < at {
                break;
            }
            at = fadd(at, len);
            i += 1;
        }
        (along, nearest, fsqrt(best))
    }

    pub fn project(&self, p: Vec3, hint: f32, window: f32) -> f32 {
        let lo = self.along.partition_point(|&a| a < hint - window).saturating_sub(1);
        let hi = self.along.partition_point(|&a| a <= hint + window).min(self.points.len().saturating_sub(1));
        let mut best = (f32::MAX, hint.clamp(0.0, self.length()));
        for i in lo..hi {
            let (a, b) = (self.points[i], self.points[i + 1]);
            let ab = b - a;
            let k = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            let d = p.distance_squared(a + ab * k);
            if d < best.0 {
                best = (d, self.along[i] + k * (self.along[i + 1] - self.along[i]));
            }
        }
        best.1
    }
}

/// A race: the line to ride, where the finish is on it, and the grid.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Course {
    pub line: Line,
    /// Distance along the line to the finish (cm): where the last piece's
    /// distance to the finish runs out. The line runs on past it.
    pub finish: f32,
    /// Whether the finish is a line riders finish on: the last piece's
    /// finish event (type 0 in the file, the game's type 1 through the
    /// table at `0x444FD0`; `rider_track_event`, `0x10E5D8`). The trick and
    /// challenge spots have none, and the track never finishes a run there.
    pub finish_line: bool,
    /// Start slots: position and facing, in slot order (slot 0 is where the
    /// game put the player on Snow Jam).
    pub starts: Vec<(Vec3, Vec3)>,
    /// Checkpoints: position and the race's direction there.
    pub checkpoints: Vec<(Vec3, Vec3)>,
    /// The same records with their ids: the path manager's start records
    /// of kind 2 (the file's kind 1, `pathman_read_starts` `0x26B5A8` adding
    /// 1), which the transport puts the player on (`rider_reset_to_start`
    /// `0x11DE60` with kind 2 and the Mission interface's `+0x10`): id,
    /// place and direction, in the file's order.
    pub spots: Vec<(u32, Vec3, Vec3)>,
    /// The paths the AI follows (`crate::ai`); the race line alone where the
    /// location has none.
    pub ai: Vec<crate::ai::AiPath>,
    /// The race pieces each rider is tracked on ([`crate::track`]), and
    /// each start slot's piece (the start record's `+0x20`), in slot order.
    pub pieces: Vec<crate::track::Piece>,
    pub start_pieces: Vec<usize>,
    /// Each start slot's AI path (the start record's `+0x24`, the file's
    /// word at `+0x20`: `pathman_read_starts`, `0x26B5A8`), an index into
    /// [`Course::ai`], in slot order; `None` where it names no path the
    /// port keeps.
    pub start_paths: Vec<Option<usize>>,
    /// The timed checkpoints: the path manager's (int, float) pairs
    /// (`+0x18`, six fit; `0x26B500` from the block's third table, each
    /// record a float then a word): the seconds a slope style's
    /// checkpoint adds to the time limit and its distance to the finish
    /// (cm), which `track_project` (`0x112FB0`) watches the riders pass.
    pub checkpoint_times: Vec<(u32, f32)>,
}

impl Course {
    /// The AI path `rider_paths_start` (`0x112180`) puts the rider of
    /// grid slot `k` on: its start record's (`pathman_find_start(…, 1, k)`,
    /// else the first record's).
    pub fn start_path(&self, k: usize) -> Option<usize> {
        self.start_paths.get(k).or(self.start_paths.first()).copied().flatten()
    }

    /// `pathman_find_start(…, 2, id)` (`0x26B308`): the kind-2 record with
    /// that id, else the table's first record (taken here as the first
    /// start slot, the file's kinds being kept apart; else the first
    /// kind-2 record).
    pub fn spot(&self, id: u32) -> Option<(Vec3, Vec3)> {
        self.spots.iter().find(|s| s.0 == id).map(|s| (s.1, s.2)).or_else(|| self.starts.first().copied()).or_else(|| self.spots.first().map(|s| (s.1, s.2)))
    }

    /// A course from a line alone (tests, locations without paths).
    pub fn from_line(line: Line, finish: f32) -> Self {
        let ai = vec![crate::ai::AiPath::of_line(line.clone())];
        // One piece, finishing on a finish event from the finish on.
        let mut path = crate::ai::AiPath::of_line(line.clone());
        path.events.push(crate::ai::Event { kind: crate::track::FINISH, value: 0, start: finish, end: line.length() });
        let pieces = vec![crate::track::Piece { path, to_finish: finish }];
        Course { line, finish, finish_line: true, starts: Vec::new(), checkpoints: Vec::new(), spots: Vec::new(), ai, pieces, start_pieces: Vec::new(), start_paths: Vec::new(), checkpoint_times: Vec::new() }
    }
}

/// A location's race line as one polyline. It starts with the piece the start
/// slots lie on (or, without slots, the piece farthest from the finish: the
/// pieces before the start slots' are a lead-in); each next piece starts within 10 m of the last one's end
/// in x and y, as the game measures how far off a path a rider is (gaps
/// reach 5.5 m; on location 6 the last piece starts 21 m below a drop) and is closer to the finish by at least half the last
/// one's length. (A piece's distance to the finish drops by its length along
/// the ground to the next, 75–95% of its 3D length: the paths are measured
/// in the ground plane, [`Line::new`].) Where the line branches near the finish, the nearest
/// branch is taken. The finish lies on the last piece, at its distance to the
/// finish from its start, where its finish event is if it has one.
pub fn race_line(paths: &aip::Paths) -> Option<Course> {
    let pieces: Vec<(&aip::Path, Line)> =
        paths.track.iter().filter(|p| p.points.len() >= 2).map(|p| (p, Line::new(p.points.iter().map(|&q| Vec3::from(q)).collect()))).collect();
    let on_grid = paths.starts.first().and_then(|m| paths.track.get(m.piece as usize)).and_then(|p| pieces.iter().position(|(q, _)| std::ptr::eq(*q, p)));
    let start = on_grid.or_else(|| (0..pieces.len()).max_by(|&a, &b| pieces[a].0.to_finish.total_cmp(&pieces[b].0.to_finish)))?;
    let mut points = pieces[start].1.points.clone();
    let mut used = vec![false; pieces.len()];
    // `offset`: where the current piece starts along the line; `drawn`: the line's length so far.
    let (mut at, mut offset, mut drawn) = (start, 0.0, pieces[start].1.length());
    loop {
        used[at] = true;
        let end = *points.last().unwrap();
        let limit = pieces[at].0.to_finish - pieces[at].1.length() * 0.5;
        let gap = |i: usize| pieces[i].1.points[0].truncate().distance(end.truncate());
        let fits = |i: usize| !used[i] && gap(i) < 1000.0 && pieces[i].0.to_finish < limit;
        let Some(next) = (0..pieces.len()).filter(|&i| fits(i)).min_by(|&a, &b| gap(a).total_cmp(&gap(b))) else { break };
        offset = drawn;
        for &p in pieces[next].1.points.iter().skip(1) {
            drawn += (p - *points.last().unwrap()).truncate().length();
            points.push(p);
        }
        at = next;
    }
    let line = Line::new(points);
    let finish = (offset + pieces[at].0.to_finish.min(pieces[at].1.length())).min(line.length());
    let finish_line = pieces[at].0.events.iter().any(|e| e.0 == 0);
    let marker = |m: &aip::Marker| (Vec3::from(m.position), Vec3::from(m.direction));
    let mut starts = paths.starts.clone();
    starts.sort_by_key(|m| m.index);
    // The AI paths with a line, and where each of the file's went.
    let mut ai_index = Vec::with_capacity(paths.ai.len());
    let mut ai: Vec<crate::ai::AiPath> = Vec::new();
    for p in &paths.ai {
        ai_index.push(crate::ai::AiPath::new(p).map(|path| {
            ai.push(path);
            ai.len() - 1
        }));
    }
    let start_paths = starts.iter().map(|m| ai_index.get(m.order as usize).copied().flatten()).collect();
    if ai.is_empty() {
        ai.push(crate::ai::AiPath::of_line(line.clone()));
    }
    // The pieces with a line, and where each of the file's went.
    let mut index = Vec::with_capacity(paths.track.len());
    let mut track = Vec::new();
    for p in &paths.track {
        index.push(track.len());
        if let Some(path) = crate::ai::AiPath::new(p) {
            track.push(crate::track::Piece { path, to_finish: p.to_finish });
        }
    }
    let start_pieces = starts.iter().map(|m| index.get(m.piece as usize).copied().unwrap_or(0).min(track.len().saturating_sub(1))).collect();
    let spots = paths.checkpoints.iter().map(|m| (m.index, Vec3::from(m.position), Vec3::from(m.direction))).collect();
    let checkpoint_times = paths
        .table8
        .iter()
        .take(6)
        .map(|r| (u32::from_le_bytes([r[4], r[5], r[6], r[7]]), f32::from_le_bytes([r[0], r[1], r[2], r[3]])))
        .collect();
    Some(Course { line, finish, finish_line, starts: starts.iter().map(marker).collect(), checkpoints: paths.checkpoints.iter().map(marker).collect(), spots, ai, pieces: track, start_pieces, start_paths, checkpoint_times })
}

/// The race of `location` (its path block with id 0), if it has one.
pub fn course(w: &ssx3_formats::world::World, location: u8) -> Option<Course> {
    let (_, _, paths) = w.paths.iter().find(|(loc, rid, p)| *loc == location && *rid == 0 && !p.track.is_empty())?;
    race_line(paths)
}

/// Steers a board along a line: aims at a point ahead on the line. (The
/// game's own AI is `crate::ai`.)
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Autopilot {
    pub line: Line,
    /// Progress along the line (cm).
    pub s: f32,
    /// Look-ahead: this far, plus `ahead_time` seconds at the current speed (cm, s).
    pub ahead: f32,
    pub ahead_time: f32,
    /// Steering per radian of heading error.
    pub gain: f32,
    /// A lane: aim this far to the right of the line (cm; negative is left).
    pub offset: f32,
}

impl Autopilot {
    pub fn new(line: Line) -> Self {
        Autopilot { line, s: 0.0, ahead: 1000.0, ahead_time: 0.6, gain: 2.5, offset: 0.0 }
    }

    pub fn input(&mut self, b: &Board) -> Input {
        self.s = self.line.project(b.pos, self.s, 5000.0);
        let at = self.s + self.ahead + b.speed() * self.ahead_time;
        let right = self.line.direction(at).cross(Vec3::Z).normalize_or_zero();
        let target = self.line.at(at) + right * self.offset;
        let up = if b.grounded { b.normal } else { Vec3::Z };
        let (Some(want), Some(h)) = (flatten(target - b.pos, up), flatten(b.heading, up)) else { return Input::default() };
        // Riding backwards, the board's tail leads.
        let h = if b.vel.dot(h) < 0.0 { -h } else { h };
        // Positive when the target is to the left (counter-clockwise about `up`).
        let error = h.cross(want).dot(up).atan2(h.dot(want));
        let steer = if b.grounded { (-error * self.gain).clamp(-1.0, 1.0) } else { 0.0 };
        Input { steer, ..Input::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_lookup_and_projection() {
        let l = Line::new(vec![Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(100.0, 100.0, 0.0)]);
        assert_eq!(l.length(), 200.0);
        assert!(l.at(150.0).distance(Vec3::new(100.0, 50.0, 0.0)) < 1e-4);
        assert!(l.at(-5.0) == Vec3::ZERO && l.at(500.0) == Vec3::new(100.0, 100.0, 0.0));
        assert!((l.project(Vec3::new(60.0, -30.0, 5.0), 0.0, 1000.0) - 60.0).abs() < 1e-3);
        assert!((l.project(Vec3::new(130.0, 70.0, 0.0), 0.0, 1000.0) - 170.0).abs() < 1e-3);
    }

    /// On a wide 12° slope, the autopilot rides an S-shaped line within a few metres.
    #[test]
    fn autopilot_follows_a_curving_line() {
        use ssx3_rider::board::Tuning;
        use ssx3_rider::collide::Builder;
        let (s, c) = 12f32.to_radians().sin_cos();
        let h = 200_000.0;
        let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
        let mut b = Builder::default();
        b.add_mesh(&[p(-h, -h), p(h, -h), p(h, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let points: Vec<Vec3> = (0..=300).map(|i| {
            let x = i as f32 * 400.0;
            p(x, 3000.0 * (x / 15_000.0).sin())
        }).collect();
        let mut pilot = Autopilot::new(Line::new(points));
        let t = Tuning::default();
        let mut board = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let mut worst: f32 = 0.0;
        for _ in 0..60 * 120 {
            let input = pilot.input(&board);
            board.step(&input, &w, &t, 1.0 / 60.0);
            let off = board.pos.distance(pilot.line.at(pilot.s));
            if pilot.s > 3000.0 {
                worst = worst.max(off);
            }
            if pilot.s >= pilot.line.length() - 100.0 {
                break;
            }
        }
        assert!(pilot.s >= pilot.line.length() - 2000.0, "only {:.0} of {:.0} cm", pilot.s, pilot.line.length());
        assert!(worst < 600.0, "strayed {worst:.0} cm from the line");
    }
}
