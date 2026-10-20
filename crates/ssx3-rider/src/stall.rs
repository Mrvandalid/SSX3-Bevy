//! Stalls and handplants (state 0xB, `docs/code/stalls.md`): with the
//! Handplant button held near a stall spot ahead, the rider is carried to it
//! on a timed arc (physics mode 5), then plants on it, balanced on the stick
//! while the button stays held (a Handplant), or springs off at once (a
//! Handspring), and is launched off it (`arc_launch`).

use glam::{Quat, Vec3};

use crate::board::{Board, Events, Input, Tuning};
use crate::collide::CollisionWorld;

/// A stall spot found ahead (`rider_jump_to_target`, `0x107578`): the point,
/// the spot's direction the way the rider moves, the arc's time, and
/// whether the spot is flagged: its spline's flag bit 0, a rail too (the
/// hit's spline `+0x58`, its flags `+0x1C` & 1, which `phys_arc_setup` and
/// `state_stall_setup` keep).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Target {
    pub point: Vec3,
    pub tangent: Vec3,
    pub time: f32,
    pub flagged: bool,
}

/// `rider_jump_to_target`: the nearest stall spot within 300 cm of the point
/// 300 cm ahead (along the velocity, or the board below 27.8 cm/s), not
/// steeper than |z| 0.9 along it and not behind. In the air the rider must
/// not be falling faster than 555.6 cm/s, nor upside down, nor in a grab's
/// anim. The arc takes half of 1,388.9 / max(speed, 277.8), held to
/// 0.5–1.5 s.
pub fn find(world: &CollisionWorld, board: &Board, grabbing: bool) -> Option<Target> {
    if !board.grounded && (board.vel.z < -555.555_54 || board.air.drawn[1].cos() < 0.0 || grabbing) {
        return None;
    }
    let speed = board.vel.length();
    let dir = if speed > 27.777_779 { board.vel / speed } else { board.heading };
    let probe = board.pos + dir * 300.0;
    let hit = world.stalls.nearest(probe, 300.0, Some(&board.contacts.near))?;
    let tangent = hit.tangent;
    if tangent.z.abs() > 0.9 || hit.point.distance(probe) > 300.0 || board.vel.dot(hit.point - board.pos) < 0.0 {
        return None;
    }
    let time = (1388.8889 / speed.max(277.777_77)).clamp(0.5, 1.5) * 0.5;
    let tangent = if tangent.dot(board.vel) < 0.0 { -tangent } else { tangent };
    let flagged = world.stalls.rails[hit.rail].flags & crate::rail::RAIL != 0;
    Some(Target { point: hit.point, tangent, time, flagged })
}

/// A stall anim: its id, whether it turns the rider round, its clip and
/// frames, and its marker 1's frame.
pub type StallAnim = (u16, bool, usize, u16, Option<u16>);

/// The stall's anims by phase and its variant (table `0x459BC8`: the rider
/// facing along the spot or not): the anim, whether it turns the rider round
/// as it starts (`0x132FB8`), its clip and frames, and the frame of its
/// marker 1 (none: never passed). Phase 2's anim (update kind 9) poses one
/// of two clips by the balance's sign ([`HELD_POSE`]).
pub const ANIMS: [[StallAnim; 2]; 6] = [
    [(0x2C, false, 389, 21, None), (0x27, false, 383, 21, None)],
    [(0x2D, false, 391, 15, None), (0x28, false, 385, 15, None)],
    [(0x2E, true, 392, 21, None), (0x29, true, 386, 25, None)],
    [(0x2F, false, 393, 31, Some(17)), (0x2A, false, 387, 25, Some(16))],
    [(0x30, true, 394, 24, Some(22)), (0x2B, true, 388, 26, Some(21))],
    [(0x2F, false, 393, 31, Some(17)), (0x2A, false, 387, 25, Some(16))],
];

/// The held handplant's pose (`0x104660`): by the balance's sign, (positive,
/// negative) clips with their frames, scrubbed by its size.
pub const HELD_POSE: [[(usize, u16); 2]; 2] = [[(391, 15), (390, 16)], [(385, 15), (384, 15)]];

/// What a stall step tells the tricks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    None,
    /// Planted: 1 a Handplant (held), 2 a Handspring (`trick_stall_start`).
    Planted(u8),
    /// Off the spot: the sequence ends (`0x119C38`).
    Ended,
}

/// A stall under way (state 0xB, `state_stall_input`, `0x132A30`, with the
/// arc of physics mode 5, `0x138BA0`/`0x1391A8`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stall {
    /// `Rider+0x32C`: 1 reaching the spot, 2 planted and held, 3 a
    /// Handspring; 4–6 dropping off (4 and 5 by the way the rider leans,
    /// 6 upright off a spot with flag bit 0).
    pub phase: u8,
    /// Facing back along the spot (the arc's `+0x94`, the stance flag's
    /// xor): the anims' second variant.
    pub backwards: bool,
    /// The anim's time and rate.
    pub anim_time: f32,
    rate: f32,
    /// The state's time (`+0x00`), the stick smoothed at 3/s (`+0x04`), fast
    /// at the start (`+0x08`, over 2,222 cm/s: no Handplant), the spot's flag
    /// bit 0 (`+0x0C`: a spot that is a rail too, [`Target::flagged`]).
    time: f32,
    stick: f32,
    fast: bool,
    flag: bool,
    /// The arc: from, to, its time and time so far; the turn to the spot's
    /// facing (an axis and rad/s).
    from: Vec3,
    to: Vec3,
    arc: f32,
    arc_time: f32,
    axis: Vec3,
    turn: f32,
    /// The arc's `+0x40`: the unit direction from the head (the bone
    /// `Rider+0x8A8`, as the last pose left it) to the spot, which signs
    /// the launch across the spot.
    toward: Vec3,
    /// Off the spot: physics runs again (mode 1, or 0 on the ground).
    pub off: bool,
    /// The spot's tangent, the way the rider came (the camera's SPOKE
    /// stands back along it).
    pub tangent: Vec3,
    /// The velocity along the tangent at the jump (`+0x8C`), for the
    /// Handspring's launch.
    along: f32,
}

/// An anim's length (s) from its frames.
fn length(frames: u16) -> f32 {
    f32::from(frames - 1) / 30.0
}

impl Stall {
    /// Leaves for the spot (`rider_jump_to_target`): state 0xB, the arc
    /// (`0x138BA0`: from the board to the point in the target's time, turning
    /// the rider upright and along the spot, whichever way is nearer) and
    /// the approach anim, played at the rate that makes it last the arc
    /// (`state_stall_enter`, `0x1328B0`: its length / the arc's time), so the
    /// rider plants (or springs off) as it arrives.
    pub fn start(board: &Board, target: Target, fast_from: f32) -> Self {
        let along = Vec3::new(target.tangent.x, target.tangent.y, 0.0).normalize_or(board.heading);
        let ahead = Vec3::new(board.heading.x, board.heading.y, 0.0);
        let facing_back = ahead.dot(along) < 0.0;
        let aim = if facing_back { -along } else { along };
        // The rotation taking (heading, up) to (aim, Z).
        let up = board.normal.normalize_or(Vec3::Z);
        let fwd = (board.heading - up * board.heading.dot(up)).normalize_or(aim);
        let from = Quat::from_mat3(&glam::Mat3::from_cols(fwd, up.cross(fwd), up));
        let to = Quat::from_mat3(&glam::Mat3::from_cols(aim, Vec3::Z.cross(aim), Vec3::Z));
        let (axis, angle) = (to * from.inverse()).to_axis_angle();
        let backwards = facing_back != board.stance();
        Stall {
            phase: 1,
            backwards,
            anim_time: 0.0,
            rate: length(ANIMS[0][usize::from(backwards)].3) / target.time,
            time: 0.0,
            stick: 0.0,
            fast: fast_from > 2222.2222,
            flag: target.flagged,
            from: board.pos,
            to: target.point,
            arc: target.time,
            arc_time: 0.0,
            axis,
            turn: angle / target.time,
            toward: (target.point - board.posed.body.map_or(board.pos, |b| board.pos + b[1])).normalize_or_zero(),
            off: false,
            tangent: target.tangent,
            along: board.vel.dot(target.tangent.normalize_or(Vec3::X)),
        }
    }

    /// The launch off the spot by the phase (`arc_launch`, `0x139548`,
    /// given to the rider as its velocity by the mode's leave, `arc_leave`
    /// `0x139178`), with t the spot's tangent and s the horizontal across it
    /// signed toward the way the head was from the spot (`+0x40`): a
    /// Handspring keeps 0.7 × the velocity along t at the jump and is pushed
    /// back across by 2 km/h; off one way by 5 km/h across toward that side,
    /// off the other away from it; off upright (a flagged spot) t × 833.3
    /// cm/s with 416.7 more upward. Flagged spots push harder (15 km/h
    /// across; upward 10 km/h for a Handspring, 5 off a side).
    fn launch(&self) -> Vec3 {
        const KMH: f32 = 27.777_779;
        let t = self.tangent.normalize_or(Vec3::X);
        let s = Vec3::Z.cross(t).normalize_or(Vec3::Y);
        let side = s.dot(self.toward);
        let across = if self.flag { 15.0 } else { 5.0 } * KMH;
        // Off one way s toward the head's side unless behind it, off the
        // other away from it unless ahead (`arc_launch`'s tests: < 0, > 0).
        let toward = if side < 0.0 { -s } else { s };
        let away = if side > 0.0 { -s } else { s };
        // The upward part is set, not added: a Handspring's 0 or 10 km/h
        // whatever the tangent's own.
        let up = |v: Vec3, z: f32| Vec3::new(v.x, v.y, z);
        match self.phase {
            3 => up(t * (0.7 * self.along) - toward * (if self.flag { 15.0 } else { 2.0 } * KMH), if self.flag { 10.0 } else { 0.0 } * KMH),
            4 => up(toward * across, if self.flag { 5.0 } else { 0.0 } * KMH),
            5 => up(away * across, if self.flag { 5.0 } else { 0.0 } * KMH),
            6 => t * 833.3334 + Vec3::Z * 416.6667,
            _ => Vec3::ZERO,
        }
    }

    /// The anim playing: its id, clip and seconds into it (the held one
    /// posed by the balance, `Board::smooth`'s `stall_balance`).
    pub fn anim(&self, board: &Board) -> (u16, usize, f32) {
        let balance = board.smooth.stall_balance.value;
        let (id, _, clip, frames, _) = ANIMS[usize::from(self.phase - 1)][usize::from(self.backwards)];
        if self.phase == 2 {
            let (clip, frames) = HELD_POSE[usize::from(self.backwards)][usize::from(balance < 0.0)];
            return (id, clip, balance.abs().min(1.0) * length(frames));
        }
        (id, clip, self.anim_time.min(length(frames)))
    }

    /// Plays phase `phase`'s anim (`stall_play_anim`, `0x132FB8`): for
    /// the anims that need it the rider turns half a turn about its up
    /// (the rotation premultiplied by the pure quaternion of `+0x1C0`), and
    /// the anims playing turn back by π in their roots (`anim_turn_roots`,
    /// done where the anim is started, [`Stall::turns`]), so the rider
    /// drawn stays as it was until the new anim takes over.
    fn play(&mut self, phase: u8, board: &mut Board) {
        self.phase = phase;
        (self.anim_time, self.rate) = (0.0, 1.0);
        if self.turns() {
            let up = board.normal.normalize_or(Vec3::Z);
            board.heading = up * (2.0 * board.heading.dot(up)) - board.heading;
        }
    }

    /// Whether the phase's anim turned the rider round as it started
    /// ([`Stall::play`]): the anim's start turns the anims playing by π
    /// about their roots' Z (`anim_turn_roots(gp−0x7548)`).
    pub fn turns(&self) -> bool {
        ANIMS[usize::from(self.phase - 1)][usize::from(self.backwards)].1
    }

    /// The arc's step (`0x1391A8`): eased out to the spot, turning at a
    /// steady rate, the velocity the arc's average as its entry set it
    /// (`arc_enter`: (spot − root) / (T/2)); there, at rest. The first runs
    /// in the tick the stall starts (`rider_jump_to_target` sets physics
    /// mode 5 in the state step, before the physics).
    pub(crate) fn arc_step(&mut self, board: &mut Board, dt: f32) {
        self.arc_time = crate::fpu::add(self.arc_time, dt);
        if self.arc_time <= self.arc {
            let f = self.arc_time / self.arc;
            board.pos = self.from + (self.from - self.to) * (f * (f - 2.0));
            let q = Quat::from_axis_angle(self.axis, self.turn * dt);
            (board.heading, board.normal) = ((q * board.heading).normalize(), (q * board.normal).normalize());
            board.vel = (self.to - self.from) / self.arc;
        } else {
            board.pos = self.to;
            board.vel = Vec3::ZERO;
        }
    }

    /// A step: the phase (`state_stall_input`), then on the spot the arc
    /// (`phys_arc_step`, physics mode 5, which the state step comes
    /// before); off it the board's physics with no input, until the anim
    /// lets go.
    pub fn step(&mut self, board: &mut Board, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> (Events, Event, bool) {
        let out = self.state_step(board, input, world, t, dt);
        // The tick's checks (`rider_tick_checks`) after the state step, in
        // physics mode 5 on the spot (off it the ride step makes them).
        if board.reset.is_some() {
            return (Events { respawn: true, ..out.0 }, Event::None, false);
        }
        if !self.off {
            if board.reset_if_stuck_on_arc() {
                return (Events { respawn: true, ..out.0 }, Event::None, false);
            }
            self.arc_step(board, dt);
        }
        out
    }

    fn state_step(&mut self, board: &mut Board, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> (Events, Event, bool) {
        let mut event = Event::None;
        match self.phase {
            1 => {
                // The anim's time at its rate, summed as the EE sums it
                // (`anim_track_advance`), on the exact test.
                self.anim_time = crate::fpu::add(self.anim_time, crate::fpu::mul(self.rate, dt));
                if self.anim_time >= length(ANIMS[0][usize::from(self.backwards)].3) {
                    let (phase, kind) = if !input.plant || self.fast { (3, 2) } else { (2, 1) };
                    self.play(phase, board);
                    self.time = 0.0;
                    event = Event::Planted(kind);
                }
                (Events::default(), event, true)
            }
            2 => {
                self.time = crate::fpu::add(self.time, dt);
                let tilt = board.smooth.stall_tilt.value;
                if input.plant && tilt.abs() < 1.0 {
                    self.balance_step(board, input.stick(), dt);
                    return (Events::default(), event, true);
                }
                // Let go or down: off by the way it leans (6 upright off a
                // flagged spot), the lean and balances let go.
                let phase = if self.flag && tilt.abs() < 0.25 {
                    6
                } else if tilt < -0.05 {
                    4
                } else {
                    5
                };
                // `state_stall_input` (0x132A30) folds lean, pitch and
                // plant tilt into the root, then clears those triples.
                // Animation lean and the handplant balance are retained.
                board.release_stall_lean(tilt);
                board.smooth.stall_tilt = crate::lean::Smoothed::default();
                self.play(phase, board);
                (Events::default(), event, true)
            }
            _ => {
                if !self.off {
                    // Off the spot: the sequence ends and the rider is
                    // launched off it (physics mode 1, `arc_launch`).
                    self.off = true;
                    event = Event::Ended;
                    board.vel = self.launch();
                    board.grounded = false;
                    board.air_time = 0.0;
                    board.predict_ahead(world, t, 8);
                    board.air.from_arc = true;
                }
                // Past the anim's marker 1 (as the last anim update left it),
                // the state's own rail catch (`rider_catch_rail`), before
                // the physics, which is then the rail's.
                let (_, _, _, frames, marker) = ANIMS[usize::from(self.phase - 1)][usize::from(self.backwards)];
                let passed = marker.is_some_and(|m| self.anim_time >= f32::from(m) / 30.0);
                let mut caught = Events::default();
                if passed && !board.grounded && board.rail.is_none() {
                    board.catch_rail(world, &mut caught);
                }
                let mut ev = board.ride_step(&Input::default(), world, t, dt);
                ev.landed = ev.landed.or(caught.landed);
                ev.landing_puff = ev.landing_puff.or(caught.landing_puff);
                ev.rail_caught = ev.rail_caught.or(caught.rail_caught);
                if !passed {
                    // Before marker 1 in the air, the anim's rate meets the
                    // landing (0.5–2).
                    if let Some(at) = board.landing.at.filter(|_| !board.grounded)
                        && at > board.air_time
                    {
                        self.rate = ((length(frames) - self.anim_time) / (at - board.air_time)).clamp(0.5, 2.0);
                    }
                } else if board.rail.is_some() || board.grounded {
                    // On a rail, or on the snow: riding (the soft landing).
                    if board.grounded && board.rail.is_none() {
                        (board.anim.landing_id, board.anim.landing_clip, board.anim.landing_anim) = (Some(0x3D), Some(151), None);
                    }
                    return (ev, event, false);
                }
                self.anim_time = crate::fpu::add(self.anim_time, crate::fpu::mul(self.rate, dt));
                if self.anim_time >= length(frames) {
                    // Played out: in the air the fall (state 4), on the
                    // snow riding.
                    if board.grounded && board.rail.is_none() {
                        (board.anim.landing_id, board.anim.landing_clip, board.anim.landing_anim) = (Some(0x3D), Some(151), None);
                    } else if !board.grounded && board.rail.is_none() {
                        board.enter_fall();
                    }
                    return (ev, event, false);
                }
                (ev, event, true)
            }
        }
    }

    /// Held (`state_stall_input`, phase 2): the balance follows the stick
    /// (`HandplantBalance`, reversed riding switch and facing back) at 5/s;
    /// the tilt falls toward the stick's side (smoothed at 3/s; with it
    /// centred, after 0.5 s, toward the side it leans), faster the longer
    /// the plant and the further it leans: (1–4 + 0.5–1.5 × |tilt|)/s, the
    /// higher rates reached over 5 s.
    /// Both are the rider's smoothed records (`Board::smooth`), aimed here
    /// and moved after the state step (`Board::smooth_press_stall`).
    fn balance_step(&mut self, board: &mut Board, steer: f32, dt: f32) {
        let mut stick = steer.clamp(-1.0, 1.0);
        if board.stance() {
            stick = -stick;
        }
        if self.backwards {
            stick = -stick;
        }
        board.smooth.stall_balance.aim(stick, 5.0 * dt);
        let tilt = board.smooth.stall_tilt.value;
        self.stick = crate::lean::approach(self.stick, stick, 3.0 * dt);
        let side = if self.stick < 0.0 {
            -1.0
        } else if self.stick > 0.0 {
            1.0
        } else if self.time > 0.501_338_4 || tilt != 0.0 {
            if tilt < 0.0 { -1.0 } else { 1.0 }
        } else {
            0.0
        };
        let k = (self.time * 0.199_991_32).min(1.0);
        let a = tilt.abs();
        let rate = ((k * 5.5 + (1.0 - k) * 1.5) * a + (k * 4.0 + (1.0 - k)) * (1.0 - a)) * dt;
        board.smooth.stall_tilt.aim(side, rate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::Builder;
    use crate::rail::{RAIL, Rail, Rails, STALL_SPOT};

    /// Flat snow with a stall spot (a lip along Y, a spot only) 150 cm up
    /// at x = 450.
    fn world() -> CollisionWorld {
        world_with(STALL_SPOT)
    }

    /// The same with the spot's spline flags.
    fn world_with(flags: u16) -> CollisionWorld {
        let mut b = Builder::default();
        let h = 5000.0;
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let mut w = b.build(800.0);
        let mut spot = Rail::new("spline_X_handplant01".into(), 0, vec![Vec3::new(450.0, -500.0, 150.0), Vec3::new(450.0, 500.0, 150.0)]);
        spot.flags = flags;
        w.stalls = Rails::new(vec![spot]);
        w
    }

    fn rider(w: &CollisionWorld) -> Board {
        let mut b = Board::spawn(w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        b
    }

    #[test]
    fn a_spot_ahead_is_found_and_reached_on_the_arc() {
        let w = world();
        let b = rider(&w);
        let target = find(&w, &b, false).expect("the lip ahead");
        assert!((target.point - Vec3::new(450.0, 0.0, 150.0)).length() < 1.0);
        assert!((target.time - 0.6944).abs() < 1e-3, "{}", target.time);
        // A spot only is unflagged; one that is a rail too is flagged.
        assert!(!target.flagged);
        assert!(find(&world_with(RAIL | STALL_SPOT), &b, false).unwrap().flagged);
        // Behind or out of reach: none.
        let mut away = rider(&w);
        away.vel = -away.vel;
        assert!(find(&w, &away, false).is_none());
    }

    #[test]
    fn entry_and_held_plant_keep_smoothing_lean_and_pitch() {
        let (w, t) = (world(), Tuning::default());
        let mut b = rider(&w);
        b.smooth.lean.value = 0.5;
        b.smooth.lean.anim = -0.5;
        b.smooth.lean.target = 1.0;
        b.smooth.lean.anim_target = -1.0;
        b.smooth.pitch = crate::lean::Smoothed { value: 0.5, target: 0.0, rate: 0.050000004 };
        let held = Input { plant: true, ..Input::default() };
        b.step(&held, &w, &t, 1.0 / 60.0);
        let rate = f32::from_bits(0x3D4CCCCE);
        assert_eq!((b.smooth.lean.target, b.smooth.lean.anim_target), (0.0, 0.0));
        assert_eq!((b.smooth.lean.rate, b.smooth.lean.anim_rate), (rate, rate));
        // Each step in the EE's `sub.s`/`add.s` (`rider_smooth_values`).
        let (less, more) = (|v: f32| crate::fpu::fsub(v, rate), |v: f32| crate::fpu::fadd(v, rate));
        assert_eq!((b.smooth.lean.value, b.smooth.lean.anim, b.smooth.pitch.value), (less(0.5), more(-0.5), less(0.5)));
        b.step(&held, &w, &t, 1.0 / 60.0);
        assert_eq!(b.smooth.lean.value, less(less(0.5)));
        let s = b.stall.as_mut().unwrap();
        s.phase = 2;
        s.arc_time = s.arc + 1.0;
        b.smooth.lean.value = 0.5;
        b.smooth.lean.anim = -0.5;
        b.step(&held, &w, &t, 1.0 / 60.0);
        assert_eq!((b.smooth.lean.value, b.smooth.lean.anim), (less(0.5), more(-0.5)));
        assert_eq!(b.stall.unwrap().phase, 2);
    }

    #[test]
    fn spring_and_drop_smooth_only_once_in_their_air_step() {
        let (w, t) = (world(), Tuning::default());
        for phase in 3..=6 {
            let mut b = rider(&w);
            let target = find(&w, &b, false).unwrap();
            let mut s = Stall::start(&b, target, b.vel.length());
            s.phase = phase;
            s.arc_time = s.arc + 1.0;
            b.pos = s.to;
            b.grounded = false;
            b.smooth.lean.anim = 0.5;
            b.smooth.lean.anim_rate = 0.050000004;
            b.smooth.pitch = crate::lean::Smoothed { value: 0.5, target: 0.0, rate: 0.050000004 };
            b.stall = Some(s);
            for n in 1..=2 {
                b.step(&Input::default(), &w, &t, 1.0 / 60.0);
                let expected = (0..n).fold(0.5, |v, _| crate::fpu::fsub(v, 0.050000004));
                assert_eq!(b.smooth.lean.anim, expected, "phase {phase}, step {n}");
                assert_eq!(b.smooth.pitch.value, expected, "phase {phase}, step {n}");
            }
        }
    }

    #[test]
    fn letting_go_folds_plant_tilt_and_keeps_animation_lean_and_balance() {
        let (w, t) = (world(), Tuning::default());
        let mut b = rider(&w);
        let target = find(&w, &b, false).unwrap();
        let mut s = Stall::start(&b, target, b.vel.length());
        s.phase = 2;
        s.arc_time = s.arc + 1.0;
        b.smooth.stall_tilt.value = -0.5;
        b.smooth.stall_balance = crate::lean::Smoothed { value: 0.25, target: 0.25, rate: 0.0 };
        b.pos = s.to;
        b.vel = Vec3::ZERO;
        b.smooth.lean.value = 0.25;
        b.smooth.lean.anim = 0.5;
        b.smooth.lean.anim_target = 0.0;
        b.smooth.lean.anim_rate = 0.050000004;
        b.smooth.pitch = crate::lean::Smoothed { value: 0.25, target: 0.5, rate: 0.1 };
        b.stall = Some(s);
        let f = b.pose_frame();
        let turn = Quat::from_mat3(&(f.rest * glam::Mat3::from_quat(f.lean * f.stand) * f.rest.transpose())).normalize();
        let expected_up = turn * b.up;
        let old_pos = b.pos;
        b.step(&Input::default(), &w, &t, 1.0 / 60.0);
        assert!((b.up - expected_up).length() < 1e-6);
        // The fold's shift goes into the root in the state step, and the
        // arc's step after it puts the root back on the spot
        // (`phys_arc_step` `0x1391A8`, past T/2).
        assert!(f.shift.length() > 1e-3 && (b.pos - old_pos).length() < 1e-4);
        assert_eq!((b.smooth.lean.value, b.smooth.lean.target, b.smooth.lean.rate), (0.0, 0.0, 0.0));
        assert_eq!(b.smooth.pitch, crate::lean::Smoothed::default());
        assert_eq!((b.smooth.lean.anim_target, b.smooth.lean.anim_rate), (0.0, 0.050000004));
        assert_eq!(b.smooth.lean.anim, crate::fpu::fsub(0.5, 0.050000004));
        let s = b.stall.unwrap();
        assert_eq!((s.phase, b.smooth.stall_tilt, b.smooth.stall_balance.value), (4, crate::lean::Smoothed::default(), 0.25));
    }

    #[test]
    fn held_it_plants_and_balances_let_go_it_drops_away() {
        let (w, t) = (world(), Tuning::default());
        let mut b = rider(&w);
        let held = Input { plant: true, ..Input::default() };
        b.step(&held, &w, &t, 1.0 / 60.0);
        assert!(b.stall.is_some(), "the jump to the spot");
        let mut planted = None;
        for _ in 0..60 {
            let ev = b.step(&held, &w, &t, 1.0 / 60.0);
            planted = planted.or(ev.stall);
        }
        let s = b.stall.expect("still planted");
        assert_eq!((s.phase, planted), (2, Some(Event::Planted(1))));
        assert!((b.pos - Vec3::new(450.0, 0.0, 150.0)).length() < 1.0 && b.vel == Vec3::ZERO);
        // Untended, the tilt falls over within a few seconds and it drops.
        let mut ended = false;
        for _ in 0..600 {
            let input = if ended { Input::default() } else { held };
            ended |= b.step(&input, &w, &t, 1.0 / 60.0).stall == Some(Event::Ended);
        }
        assert!(ended && b.stall.is_none() && b.grounded, "{:?}", b.stall);
    }

    #[test]
    fn a_handplant_scores_by_the_second_and_is_named() {
        let mut rand = crate::rand::Rand::default();
        use crate::trick::{Landing, TrickInput, Tricks};
        let (w, t) = (world(), Tuning::default());
        let (mut b, mut tricks) = (rider(&w), Tricks::default());
        let held = Input { plant: true, ..Input::default() };
        let mut scored = None;
        for i in 0..200 {
            // Held 1.5 s on the spot, then let go.
            let input = if i < 130 { held } else { Input::default() };
            let ev = b.step(&input, &w, &t, 1.0 / 60.0);
            let l = tricks.step(&mut b, &ev, &TrickInput::default(), 1.0 / 60.0, &mut rand);
            if ev.stall == Some(Event::Ended) {
                scored = l;
            }
        }
        // 500 on planting, 500 a second held (about a second before the
        // untended tilt falls over).
        let Some(Landing::Clean(points, name)) = scored else { panic!("{scored:?}") };
        assert_eq!(name, "Handplant");
        assert!((900..=1400).contains(&points), "{points}");
    }

    #[test]
    fn let_go_before_the_plant_it_springs_off() {
        let (w, t) = (world(), Tuning::default());
        let mut b = rider(&w);
        b.step(&Input { plant: true, ..Input::default() }, &w, &t, 1.0 / 60.0);
        let (mut planted, mut launch) = (None, None);
        for _ in 0..120 {
            match b.step(&Input::default(), &w, &t, 1.0 / 60.0).stall {
                Some(Event::Ended) => launch = launch.or(Some(b.vel)),
                Some(e @ Event::Planted(_)) => planted = planted.or(Some(e)),
                _ => {}
            }
        }
        assert_eq!(planted, Some(Event::Planted(2)));
        // Off the spot it's launched (`arc_launch`): across the spot (the
        // jump had no speed along it), back the way it came at 2 km/h.
        let v = launch.expect("off the spot");
        assert!((v.x + 55.555557).abs() < 1.0 && v.y.abs() < 1e-3, "{v:?}");
    }

    /// The reach anim lasts the arc (`state_stall_enter`): faster, the plant
    /// comes sooner.
    #[test]
    fn the_plant_comes_as_the_arc_arrives() {
        let (w, t) = (world(), Tuning::default());
        let held = Input { plant: true, ..Input::default() };
        for speed in [600.0, 2000.0] {
            let mut b = rider(&w);
            b.vel = Vec3::X * speed;
            let arc = find(&w, &b, false).unwrap().time;
            b.step(&held, &w, &t, 1.0 / 60.0);
            let mut ticks = 0;
            while b.step(&held, &w, &t, 1.0 / 60.0).stall.is_none() {
                ticks += 1;
                assert!(ticks < 120);
            }
            assert!((ticks as f32 / 60.0 - arc).abs() <= 1.0 / 60.0, "{speed}: {ticks} ticks for {arc} s");
        }
    }

    /// On a spot that is a rail too (flag bit 0), let go upright the rider
    /// goes off upright (phase 6): along the spot at 30 km/h, 15 km/h up.
    #[test]
    fn off_a_flagged_spot_upright_it_goes_on_along_it() {
        let (w, t) = (world_with(RAIL | STALL_SPOT), Tuning::default());
        let mut b = rider(&w);
        // Coming in along the spot a little (it runs along Y).
        b.vel = Vec3::new(1000.0, 200.0, 0.0);
        let held = Input { plant: true, ..Input::default() };
        b.step(&held, &w, &t, 1.0 / 60.0);
        let mut planted = false;
        while !planted {
            planted = b.step(&held, &w, &t, 1.0 / 60.0).stall == Some(Event::Planted(1));
        }
        // Let go at once, the tilt still under 0.25: off upright.
        let mut launch = None;
        for _ in 0..3 {
            if b.step(&Input::default(), &w, &t, 1.0 / 60.0).stall == Some(Event::Ended) {
                launch = Some(b.vel);
            }
        }
        assert_eq!(b.stall.map(|s| s.phase), Some(6));
        // (As the tick's flight leaves it: gravity and the air's drag.)
        let v = launch.expect("off the spot");
        assert!((v.y - 833.3334).abs() < 5.0 && (395.0..416.7).contains(&v.z) && v.x.abs() < 1e-3, "{v:?}");
    }
}
