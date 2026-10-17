//! The `coyote-time` mod (`docs/mods.md`, `ssx3_mods::coyote_time`): a jump
//! let go just after the board left the ground without an ollie still kicks,
//! and (with `buffer`) one let go just before a touchdown kicks off the new
//! ground. The game gives neither: off a lip still crouching, the crouch
//! state goes on in the air and, let go, takes off with no kick
//! (`state_crouch_input`, `docs/code/physics.md`, *A late release*). Only a
//! rider the race gives the mod to ([`Board::coyote`]) notes anything; none
//! of it runs without the mod.

use super::*;

/// The mod's options as the board takes them, in ticks of 1/60 s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CoyoteTime {
    /// A release this many ticks after the leave at most still kicks.
    pub window: i32,
    /// A release this many ticks before the touchdown at most kicks off it
    /// (0: no buffering).
    pub buffer: i32,
    /// The AI riders too (the race's to apply).
    pub ai: bool,
}

impl CoyoteTime {
    /// What the race gives a rider: the players always, the AI with `ai`.
    pub fn for_rider(c: Option<CoyoteTime>, human: bool) -> Option<CoyoteTime> {
        c.filter(|c| human || c.ai)
    }
}

/// What the board left the ground with: the frame and velocity the
/// on-time ollie would have kicked from.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CoyoteLeave {
    pub tick: i32,
    pub vel: Vec3,
    pub normal: Vec3,
    pub fwd: Vec3,
    pub prev_normal: Vec3,
    pub section: u8,
    pub flags: u16,
}

/// The mod's state on a board.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CoyoteState {
    /// The last leave of the ground still crouching, while in the air.
    pub leave: Option<CoyoteLeave>,
    /// A jump held in the air state: the crouch it would have charged.
    pub held: crate::lean::Smoothed,
    /// The last release in the air: its tick and charge.
    pub release: Option<(i32, f32)>,
    /// In the air at the last step's start.
    pub air: bool,
    /// On the first step on the ground after the air: the touchdown's
    /// tick (the last step's).
    pub landed: Option<i32>,
}

impl Board {
    /// The leave of the ground with the jump held (the crouch state on in
    /// the air): the frame noted.
    pub(super) fn coyote_note_leave(&mut self) {
        if self.coyote.is_some() {
            self.coyote_state.leave = Some(CoyoteLeave {
                tick: self.ticks,
                vel: self.vel,
                normal: self.normal,
                fwd: self.ground.fwd,
                prev_normal: self.ground.prev_normal,
                section: self.ground.section,
                flags: self.ground.flags,
            });
        }
    }

    /// The crouch let go in the air with `charge`: within the window of the
    /// leave, the game's ollie (`rider_ollie`) worked out from the frame and
    /// velocity of the leave, what it adds put on the velocity now, the
    /// landing to cost what a jump's does; the landing predicted again.
    /// Whether it kicked; otherwise the release is noted for the buffer.
    pub(super) fn coyote_late_ollie(&mut self, charge: f32) -> bool {
        let Some(c) = self.coyote else { return false };
        let leave = self.coyote_state.leave.take();
        let late = leave.map(|l| self.ticks - l.tick);
        let Some(l) = leave.filter(|_| late.is_some_and(|k| 1 <= k && k <= c.window) && self.crash.is_none() && self.rail.is_none()) else {
            self.coyote_note_release(charge);
            return false;
        };
        let now = (self.vel, self.normal, self.ground.fwd, self.ground.prev_normal, self.ground.section, self.ground.flags, self.ticks);
        (self.vel, self.normal, self.ground.fwd, self.ground.prev_normal, self.ground.section, self.ground.flags, self.ticks) = (l.vel, l.normal, l.fwd, l.prev_normal, l.section, l.flags, l.tick);
        self.rider_ollie(charge);
        let added = self.vel - l.vel;
        (self.vel, self.normal, self.ground.fwd, self.ground.prev_normal, self.ground.section, self.ground.flags, self.ticks) = now;
        // What the velocity has fallen since the leave (against the leave's
        // normal) is undone, as a platformer's late jump: the kick comes out
        // as it would have on time; the rest of the change since is kept.
        let fallen = (self.vel - l.vel).dot(l.normal).min(0.0);
        self.vel += added - l.normal * fallen;
        let s = self.vel.length();
        if self.boosts.cap < s {
            self.vel *= self.boosts.cap / s;
        }
        // An ollie's leave notes its tick (`ground_leave`), so its landing
        // costs speed as a jump's.
        self.ground_mode.left_ground = l.tick;
        self.charge = 0.0;
        self.predict();
        true
    }

    /// A release in the air, for the buffer.
    fn coyote_note_release(&mut self, charge: f32) {
        if self.coyote.is_some_and(|c| c.buffer > 0) {
            self.coyote_state.release = Some((self.ticks, charge));
        }
    }

    /// Each air state step (not crouching): a held jump charges as the
    /// crouch state would (`rider_aim_crouch(1, 0)`), let go it is noted.
    pub(super) fn coyote_air_input(&mut self, jump: bool) {
        if self.coyote.is_none_or(|c| c.buffer <= 0) {
            return;
        }
        if jump {
            let h = &mut self.coyote_state.held;
            h.aim(1.0, crouch_rate(1.0, h.value));
            h.step();
        } else if self.states.jump_held {
            let charge = std::mem::take(&mut self.coyote_state.held).value;
            self.coyote_note_release(charge);
        }
    }

    /// On the riding state's first step after a touchdown, the jump not
    /// held: a release at most `buffer` ticks before the touchdown, its
    /// charge.
    pub(super) fn coyote_buffered(&mut self, jump: bool) -> Option<f32> {
        let c = self.coyote?;
        let (tick, charge) = self.coyote_state.release?;
        let landed = self.coyote_state.landed?;
        (!jump && self.press == 0 && landed - tick <= c.buffer).then(|| {
            self.coyote_state.release = None;
            charge
        })
    }

    /// At each step's start (the last step's post-steps, its touchdown,
    /// done): what no longer applies let go. On the ground, on a rail or
    /// crashed, the leave goes; on a rail, crashed, or on the ground for a
    /// second step, the release; the first step on the ground noted.
    pub(super) fn coyote_tidy(&mut self) {
        if self.coyote.is_none() {
            self.coyote_state = CoyoteState::default();
            return;
        }
        let gone = self.rail.is_some() || self.crash.is_some();
        if gone || self.grounded {
            self.coyote_state.leave = None;
            self.coyote_state.held = Default::default();
        }
        let was_air = std::mem::replace(&mut self.coyote_state.air, !self.grounded);
        self.coyote_state.landed = (self.grounded && was_air && !gone).then_some(self.ticks - 1);
        if gone || self.grounded && self.coyote_state.landed.is_none() {
            self.coyote_state.release = None;
        }
    }
}

/// `rider_aim_crouch`'s rate toward `target` from `value` (`0x11400C`): a
/// tenth of the gap a tick, at least 0.010000183.
pub(super) fn crouch_rate(target: f32, value: f32) -> f32 {
    use crate::fpu::{fsub, mul};
    let gap = fsub(target, value).abs();
    if 0.1 <= gap { mul(gap, 0.10000183) } else { 0.010000183 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::Builder;

    const DT: f32 = 1.0 / 60.0;
    const EDGE: f32 = 2500.0;
    const ON: CoyoteTime = CoyoteTime { window: 6, buffer: 0, ai: false };

    /// A plateau at z 0 ending at x = `EDGE` (the lip), a floor `drop` below.
    fn lip(drop: f32) -> CollisionWorld {
        let h = 100_000.0;
        let quad = |x0: f32, x1: f32, z: f32| [Vec3::new(x0, -h, z), Vec3::new(x1, -h, z), Vec3::new(x1, h, z), Vec3::new(x0, h, z)];
        let mut b = Builder::default();
        b.add_mesh(&quad(-h, EDGE, 0.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.add_mesh(&quad(-h, h, -drop), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(2000.0)
    }

    fn rider(w: &CollisionWorld, coyote: Option<CoyoteTime>) -> Board {
        let mut b = Board::spawn(w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.coyote = coyote;
        b
    }

    /// The step the board leaves the plateau on, riding with `jump`.
    fn leave_step(w: &CollisionWorld, jump: bool) -> i32 {
        let t = Tuning::default();
        let mut b = rider(w, None);
        let input = Input { jump, ..Input::default() };
        (0..2000).find(|_| {
            b.step(&input, w, &t, DT);
            !b.grounded
        }).expect("never left")
    }

    /// Riding at the lip with the jump held from the start, let go on the
    /// step `late` after the leave's (0: on the leave's step, before its
    /// physics: on time): the apex above the plateau and how far past the
    /// lip the board falls back through its height.
    fn jump(coyote: Option<CoyoteTime>, late: i32) -> (f32, f32) {
        let w = lip(5000.0);
        let t = Tuning::default();
        let release = leave_step(&w, true) + late;
        let mut b = rider(&w, coyote);
        let mut top = 0f32;
        for step in 0..2000 {
            let ev = b.step(&Input { jump: step < release, ..Input::default() }, &w, &t, DT);
            if step == release {
                assert!(ev.jumped, "no takeoff at {step}");
            }
            top = top.max(b.pos.z);
            if step > release && b.pos.z < 0.0 && b.vel.z < 0.0 {
                return (top, b.pos.x - EDGE);
            }
        }
        panic!("never came down");
    }

    #[test]
    fn a_late_release_kicks_only_with_the_mod_and_within_its_window() {
        let (on_time, on_time_x) = jump(None, 0);
        assert!(on_time > 50.0, "on time: apex {on_time}");
        // The mod changes nothing on time.
        assert_eq!(jump(Some(ON), 0), (on_time, on_time_x));
        // Three steps late: the game's takeoff with no kick.
        let (off, _) = jump(None, 3);
        assert!(off < 1.0, "off, 3 late: apex {off}");
        // With the mod, close to the on-time jump (lower by the drop over
        // the steps late, a few cm).
        let (on, on_x) = jump(Some(ON), 3);
        assert!((on - on_time).abs() < 0.1 * on_time && on <= on_time, "on, 3 late: apex {on} vs {on_time}");
        assert!((on_x - on_time_x).abs() < 0.1 * on_time_x, "on, 3 late: length {on_x} vs {on_time_x}");
        assert!(jump(Some(ON), 6).0 > 0.8 * on_time);
        // Beyond the window: none.
        assert!(jump(Some(ON), 7).0 < 1.0);
        assert!(jump(Some(CoyoteTime { window: 2, ..ON }), 3).0 < 1.0);
    }

    /// Off the lip with nothing held, a floor 300 below; the jump held 30
    /// steps in the air and let go `early` steps before the touchdown's:
    /// whether the board is off the floor again within 3 steps of it.
    fn buffered(coyote: Option<CoyoteTime>, early: i32) -> bool {
        let w = lip(300.0);
        let t = Tuning::default();
        let mut dry = rider(&w, None);
        let mut was = true;
        let touchdown = (0..2000)
            .find(|_| {
                dry.step(&Input::default(), &w, &t, DT);
                let landed = !was && dry.grounded;
                was = dry.grounded;
                landed
            })
            .expect("never landed");
        let release = touchdown - early;
        let mut b = rider(&w, coyote);
        (0..touchdown + 4).any(|step| {
            let held = (release - 30..release).contains(&step) && !b.grounded;
            b.step(&Input { jump: held, ..Input::default() }, &w, &t, DT);
            step > touchdown && !b.grounded
        })
    }

    #[test]
    fn the_buffer_kicks_off_a_touchdown_only_when_asked() {
        assert!(!buffered(None, 3));
        assert!(!buffered(Some(ON), 3));
        let buffer = CoyoteTime { buffer: 6, ..ON };
        assert!(buffered(Some(buffer), 3));
        assert!(buffered(Some(buffer), 6));
        assert!(!buffered(Some(buffer), 9));
    }
}
