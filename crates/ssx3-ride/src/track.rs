//! Where a rider is in the race, as the game tracks it (`rider_track_update`,
//! `0x112338`, each tick after the physics): projected onto its own race
//! piece, which gives its distance to the finish; another piece chosen near
//! the piece's end, at a junction, or when well off it; and the piece's events
//! in range, of which a finish event finishes the rider (`docs/code/race.md`,
//! *The race line and the finish*).

use glam::Vec3;

use crate::ai::{AiPath, Event, nearest_boxes};

/// The probe's and the aim's distance ahead (`0x112588`).
const AHEAD: f32 = 796.0;
/// The runtime type of the finish event (the file's 0, through `0x444FD0`).
pub const FINISH: u32 = 1;

/// A race piece (`TrackPaths`, 0x3C bytes, vtable `0x480DB8`): its path and
/// its distance to the finish from its start (`+0x38`, header item 0).
#[derive(Debug, Clone)]
pub struct Piece {
    pub path: AiPath,
    pub to_finish: f32,
}

impl Piece {
    /// The piece's events in a range of distances from the finish
    /// (`0x269DB8`: turned into distances along, `+0x38` minus them, for
    /// `path_events_in`), at most 12.
    fn events_from_finish(&self, a: f32, b: f32) -> Vec<Event> {
        self.path.events_in(self.to_finish - a, self.to_finish - b).take(12).copied().collect()
    }

    /// Whether a junction lies in such a range (`0x269DE0`).
    fn junction_from_finish(&self, a: f32, b: f32) -> bool {
        self.path.junction_in(self.to_finish - a, self.to_finish - b)
    }
}

/// A rider's place on the race pieces.
#[derive(Debug, Clone, Default)]
pub struct Tracking {
    /// The piece (`Rider+0xAB4`) and its projection's cache (the "track path
    /// intersect info", `+0xAC0`).
    pub piece: usize,
    cache: Option<(usize, f32)>,
    /// The distance to the finish at the last projection (`+0x4D0`), and the
    /// least it has been (`+0x4D4`), which never rises.
    pub left: f32,
    pub least: f32,
    /// The piece's events in range at the last update (`+0x4DC`, count
    /// `+0x59C`).
    pub events: Vec<Event>,
}

impl Tracking {
    /// `rider_paths_start` (`0x112180`): the grid slot's piece, its cache
    /// cleared, the rider projected onto it; both distances to the finish
    /// the piece's less the distance along (the piece's whole when past it).
    pub fn start(pieces: &[Piece], piece: usize, pos: Vec3) -> Self {
        let mut t = Tracking { piece, ..Default::default() };
        if let Some(p) = pieces.get(piece) {
            let (s, _, _) = p.path.line.project_flat(pos, &mut t.cache);
            let left = if p.to_finish < s { p.to_finish } else { p.to_finish - s };
            (t.left, t.least) = (left, left);
        }
        t
    }

    /// `track_project` (`0x112FB0`): onto the piece (flat, from the cache),
    /// the distance to the finish now; with no progress the events at the
    /// least distance, else those passed since it, which then falls to the
    /// new distance. Returns the distance along and the distance off (x
    /// and y). (The checkpoints between, `rider_checkpoint`, aren't ported:
    /// they set `Rider+0xE8` and a back-end message.)
    fn project(&mut self, pieces: &[Piece], pos: Vec3) -> (f32, f32) {
        let p = &pieces[self.piece];
        let (s, _, off) = p.path.line.project_flat(pos, &mut self.cache);
        self.left = p.to_finish - s;
        if self.least <= self.left {
            self.events = p.events_from_finish(self.least, self.least);
        } else {
            self.events = p.events_from_finish(self.least, self.left);
            self.least = self.left;
        }
        (s, off)
    }

    /// `rider_track_update` (`0x112338`), at `pos` moving at `vel` on game
    /// tick `tick`. Before the finish (the least distance above 0): more
    /// than 500 cm off the piece on a 60th tick it chooses a piece; else
    /// within 200 cm of the piece's end another (not this one); else at a
    /// junction in range, one; a new piece is projected onto afresh.
    /// Returns whether a finish event is in range: `rider_track_event`
    /// (`0x10E5D8`) takes each event in range and each one just left, and a
    /// finish event (type 1) finishes a rider not yet finished.
    pub fn update(&mut self, pieces: &[Piece], pos: Vec3, vel: Vec3, tick: i64) -> bool {
        if pieces.is_empty() {
            return false;
        }
        let was = std::mem::take(&mut self.events);
        let (s, off) = self.project(pieces, pos);
        if 0.0 < self.least {
            let before = self.piece;
            let p = &pieces[self.piece];
            if off > 500.0 && tick % 60 == 0 {
                self.choose(pieces, pos, vel, false);
            } else if p.path.line.length() - 200.0 < s {
                self.choose(pieces, pos, vel, true);
            } else if p.junction_from_finish(self.least, self.left) {
                self.choose(pieces, pos, vel, false);
            }
            if self.piece != before {
                self.cache = None;
                self.project(pieces, pos);
            }
        }
        self.events.iter().chain(&was).any(|e| e.kind == FINISH)
    }

    /// `track_choose` (`0x1127F0`): from a probe 796 cm ahead along the
    /// velocity (the rider's place when still), of the three pieces nearest
    /// by their boxes (`track_paths_near`, `0x26AEA0`; with `other`, not
    /// this one) the one with the least sum of squared distances from the
    /// rider to the probe's nearest point and from the probe to the point
    /// 796 cm on; none under 10³⁷ keeps this one. This piece's cache is
    /// cleared when its projection lies more than 1,592 cm from where the
    /// distance to the finish puts it.
    fn choose(&mut self, pieces: &[Piece], pos: Vec3, vel: Vec3, other: bool) {
        let speed = vel.length();
        let probe = if speed == 0.0 { pos } else { pos + vel * (AHEAD / speed) };
        let mut best = (1e37f32, self.piece);
        for i in nearest_boxes(pieces.len(), |i| pieces[i].path.box_distance(probe), 3) {
            if other && i == self.piece {
                continue;
            }
            let p = &pieces[i];
            let (s, at, _) = p.path.line.project_flat(probe, &mut None);
            if i == self.piece && ((p.to_finish - self.left) - s).abs() > 1592.0 {
                self.cache = None;
            }
            let score = pos.distance_squared(at) + probe.distance_squared(p.path.line.at(s + AHEAD));
            if score < best.0 {
                best = (score, i);
            }
        }
        self.piece = best.1;
    }
}
