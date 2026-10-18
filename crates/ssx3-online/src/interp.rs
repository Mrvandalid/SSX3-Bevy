//! A remote rider drawn between its snapshots: each peer's snapshots kept
//! by the sender's clock, and the rider shown as it was [`DELAY`] ms ago,
//! between the two snapshots around that moment. The sender's clock is
//! mapped onto ours by the quickest arrival seen (a packet that came fast
//! is the best measure of the offset; the estimate creeps up slowly so a
//! drift or a new route is followed). A packet lost or late leaves a wider
//! gap to blend over; past the newest snapshot the ghost is carried on by
//! its velocity for at most [`EXTRAPOLATE`] ms, then held; with nothing for
//! [`STALE`] ms it isn't drawn.

use std::collections::VecDeque;

use crate::msg::{BoardFx, Snapshot};

/// How far behind the newest news the ghost is drawn (ms): two or three
/// snapshots at 25 Hz, so one lost packet still leaves a pair around it.
pub const DELAY: f64 = 100.0;
/// How far past the newest snapshot the ghost is carried on (ms).
pub const EXTRAPOLATE: f64 = 150.0;
/// After this long without a snapshot (ms) the ghost isn't drawn.
pub const STALE: f64 = 2000.0;
/// The snapshots kept.
const KEEP: usize = 32;
/// How fast a slower arrival raises the clock offset (a share per packet).
const CREEP: f64 = 0.01;

/// One peer's snapshots ([module docs](self)).
#[derive(Debug, Default, Clone)]
pub struct Timeline {
    snaps: VecDeque<Snapshot>,
    /// Our clock minus theirs (ms).
    offset: Option<f64>,
    last_arrival: f64,
}

/// Whether `a` comes after `b`, counting across the wrap.
fn seq_after(a: u32, b: u32) -> bool {
    a != b && a.wrapping_sub(b) < u32::MAX / 2
}

impl Timeline {
    /// `s` arrived at our clock's `now` (ms); false when it is older than
    /// the newest (late or repeated) and dropped.
    pub fn push(&mut self, s: Snapshot, now: f64) -> bool {
        if let Some(last) = self.snaps.back()
            && !seq_after(s.seq, last.seq)
        {
            return false;
        }
        let sample = now - f64::from(s.time);
        self.offset = Some(match self.offset {
            Some(o) if sample >= o => o + (sample - o) * CREEP,
            _ => sample,
        });
        self.last_arrival = now;
        self.snaps.push_back(s);
        while self.snaps.len() > KEEP {
            self.snaps.pop_front();
        }
        true
    }

    /// The newest snapshot.
    pub fn newest(&self) -> Option<&Snapshot> {
        self.snaps.back()
    }

    /// How old the newest snapshot is at our clock's `now` (ms, its
    /// sender's moment on our clock).
    pub fn newest_age(&self, now: f64) -> Option<f64> {
        Some(now - self.offset? - f64::from(self.snaps.back()?.time))
    }

    /// Nothing heard for [`STALE`] ms.
    pub fn stale(&self, now: f64) -> bool {
        self.snaps.is_empty() || now - self.last_arrival > STALE
    }

    /// Where the rider is at our clock's `now` (ms) as well as we know: the
    /// newest snapshot's place carried on along its velocity for its age
    /// (at most [`EXTRAPOLATE`]), as bumping's contact takes its body
    /// (`crate::bump::body_now`); none when stale.
    pub fn place_now(&self, now: f64) -> Option<glam::Vec3> {
        if self.stale(now) {
            return None;
        }
        let s = self.snaps.back()?;
        let age = (self.newest_age(now)?.clamp(0.0, EXTRAPOLATE) / 1000.0) as f32;
        Some(s.pos + s.vel * age)
    }

    /// The rider to draw at our clock's `now` (ms), none when stale.
    pub fn sample(&self, now: f64) -> Option<Snapshot> {
        if self.stale(now) {
            return None;
        }
        let t = now - self.offset? - DELAY;
        let first = self.snaps.front()?;
        let last = self.snaps.back()?;
        if t <= f64::from(first.time) {
            return Some(first.clone());
        }
        if t >= f64::from(last.time) {
            let ahead = ((t - f64::from(last.time)).min(EXTRAPOLATE) / 1000.0) as f32;
            let mut s = last.clone();
            s.pos += s.vel * ahead;
            return Some(s);
        }
        let i = self.snaps.iter().position(|s| f64::from(s.time) > t)?;
        let (a, b) = (&self.snaps[i - 1], &self.snaps[i]);
        let span = f64::from(b.time) - f64::from(a.time);
        let w = if span > 0.0 { ((t - f64::from(a.time)) / span) as f32 } else { 1.0 };
        Some(blend(a, b, w))
    }
}

/// `a` and `b` blended by `w` (0: `a`): places lerped, rotations slerped
/// the short way. A change of skeleton between them (another rider) or of
/// location snaps at the half.
pub fn blend(a: &Snapshot, b: &Snapshot, w: f32) -> Snapshot {
    let near = if w < 0.5 { a } else { b };
    if a.joints.len() != b.joints.len() || a.location != b.location {
        return near.clone();
    }
    let slerp = |x: glam::Quat, y: glam::Quat| {
        let x = if x.dot(y) < 0.0 { -x } else { x };
        x.slerp(y, w).normalize()
    };
    Snapshot {
        seq: b.seq,
        time: (f64::from(a.time) + (f64::from(b.time) - f64::from(a.time)) * f64::from(w)) as u32,
        location: b.location,
        shown: near.shown,
        pos: a.pos.lerp(b.pos, w),
        rot: slerp(a.rot, b.rot),
        scale: a.scale + (b.scale - a.scale) * w,
        vel: a.vel.lerp(b.vel, w),
        hips: a.hips.lerp(b.hips, w),
        joints: a.joints.iter().zip(&b.joints).map(|(&x, &y)| slerp(x, y)).collect(),
        board_pos: a.board_pos.lerp(b.board_pos, w),
        board_rot: slerp(a.board_rot, b.board_rot),
        board_scale: a.board_scale + (b.board_scale - a.board_scale) * w,
        fx: blend_fx(a.fx.as_deref(), b.fx.as_deref(), w).map(Box::new),
        // Bumping reads the newest body, carried on to now
        // (`crate::bump::body_now`), never a drawn one.
        body: None,
        immune: false,
    }
}

/// The board's effects' state between two snapshots: its places and
/// amounts lerped, its modes and flags the nearer's, the puffs `b`'s (each
/// snapshot's asked for once, as the newer is reached: `crate`'s users
/// take them by `seq`).
fn blend_fx(a: Option<&BoardFx>, b: Option<&BoardFx>, w: f32) -> Option<BoardFx> {
    let (a, b) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        _ => return if w < 0.5 { a.cloned() } else { b.cloned() },
    };
    let near = if w < 0.5 { a } else { b };
    let f = |x: f32, y: f32| x + (y - x) * w;
    Some(BoardFx {
        lean: f(a.lean, b.lean),
        brake: f(a.brake, b.brake),
        hold: f(a.hold, b.hold),
        height: f(a.height, b.height),
        velocity: a.velocity.lerp(b.velocity, w),
        normal: a.normal.lerp(b.normal, w).normalize_or(near.normal),
        side: a.side.lerp(b.side, w).normalize_or(near.side),
        up: a.up.lerp(b.up, w).normalize_or(near.up),
        ground: a.ground.lerp(b.ground, w),
        corners: std::array::from_fn(|k| a.corners[k].lerp(b.corners[k], w)),
        colour: std::array::from_fn(|k| f(a.colour[k], b.colour[k])),
        wake: match (a.wake, b.wake) {
            (Some(x), Some(y)) => Some(x.lerp(y, w)),
            _ => near.wake,
        },
        puffs: b.puffs.clone(),
        ..near.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};

    /// A rider moving 10 m/s along x, its snapshots every 40 ms from its
    /// clock's `t0`.
    fn at(seq: u32, time: u32) -> Snapshot {
        let x = time as f32 / 100.0;
        Snapshot { seq, time, pos: Vec3::new(x, 0.0, 0.0), vel: Vec3::new(10.0, 0.0, 0.0), rot: Quat::from_rotation_y(x * 0.01), joints: vec![Quat::from_rotation_x(x * 0.01); 3], ..Default::default() }
    }

    #[test]
    fn drawn_a_delay_behind_between_two_snapshots() {
        let mut tl = Timeline::default();
        // Their clock 5000 ms behind ours, 30 ms in flight.
        for k in 0..10u32 {
            assert!(tl.push(at(k, 1000 + k * 40), 6030.0 + f64::from(k * 40)));
        }
        // The offset is 5030 ms: at our 6410 the ghost is drawn at their
        // 6410 − 5030 − DELAY = 1280.
        let s = tl.sample(6410.0).unwrap();
        assert!((s.pos.x - 12.8).abs() < 1e-3, "{}", s.pos.x);
        assert!(s.joints[0].dot(Quat::from_rotation_x(0.128)).abs() > 0.999_99);
    }

    #[test]
    fn a_lost_packet_is_blended_over_and_a_late_one_dropped() {
        let mut tl = Timeline::default();
        for k in [0u32, 1, 2, 4, 5] {
            tl.push(at(k, k * 40), f64::from(k * 40) + 20.0);
        }
        // Snapshot 3 (120 ms) lost: 130 ms lies between 2 and 4.
        let s = tl.sample(130.0 + 20.0 + DELAY).unwrap();
        assert!((s.pos.x - 1.3).abs() < 1e-3);
        // 3 turning up now is older than 5: dropped.
        assert!(!tl.push(at(3, 120), 400.0));
        assert!(!tl.push(at(5, 200), 400.0));
    }

    #[test]
    fn carried_on_past_the_newest_then_held_then_gone() {
        let mut tl = Timeline::default();
        tl.push(at(0, 0), 0.0);
        tl.push(at(1, 40), 40.0);
        // 50 ms past the newest: carried 0.5 m on.
        let s = tl.sample(40.0 + DELAY + 50.0).unwrap();
        assert!((s.pos.x - 0.9).abs() < 1e-4, "{}", s.pos.x);
        // Far past: held at EXTRAPOLATE.
        let s = tl.sample(40.0 + DELAY + 1000.0).unwrap();
        assert!((s.pos.x - (0.4 + EXTRAPOLATE as f32 / 100.0)).abs() < 1e-4);
        assert!(tl.sample(40.0 + STALE + 1.0).is_none());
    }

    #[test]
    fn the_place_now_is_the_newest_carried_to_now() {
        let mut tl = Timeline::default();
        tl.push(at(0, 0), 20.0);
        tl.push(at(1, 40), 60.0);
        // Its clock 20 ms behind ours: at our 110 the newest (40) is 50 ms
        // old, carried 0.5 m on; the drawn ghost is DELAY behind.
        let now = tl.place_now(110.0).unwrap();
        assert!((now.x - 0.9).abs() < 1e-4, "{}", now.x);
        assert!((tl.place_now(200.0).unwrap().x - tl.sample(200.0).unwrap().pos.x - DELAY as f32 / 100.0).abs() < 1e-4);
        // Carried at most EXTRAPOLATE.
        assert!((tl.place_now(1000.0).unwrap().x - (0.4 + EXTRAPOLATE as f32 / 100.0)).abs() < 1e-4);
        assert!(tl.place_now(60.0 + STALE + 1.0).is_none());
    }

    #[test]
    fn the_offset_takes_the_quickest_arrival() {
        let mut tl = Timeline::default();
        // Jitter: in flight 80 ms, then 20, then 60.
        tl.push(at(0, 0), 80.0);
        tl.push(at(1, 40), 60.0);
        tl.push(at(2, 80), 140.0);
        // The offset is about 20 (crept a little toward 60).
        let o = tl.offset.unwrap();
        assert!((20.0..21.0).contains(&o), "{o}");
    }

    #[test]
    fn another_skeleton_snaps_at_the_half() {
        let (a, mut b) = (at(0, 0), at(1, 40));
        b.joints.push(Quat::IDENTITY);
        assert_eq!(blend(&a, &b, 0.4).joints.len(), 3);
        assert_eq!(blend(&a, &b, 0.6).joints.len(), 4);
    }

    #[test]
    fn seq_wraps() {
        assert!(seq_after(0, u32::MAX));
        assert!(!seq_after(u32::MAX, 0));
    }
}
