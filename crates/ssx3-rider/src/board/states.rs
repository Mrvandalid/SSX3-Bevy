//! The state step (`rider_state_step`): the riding, crouch, fall, gate, reset
//! and finish states' inputs and aims, and the state objects Board owns for
//! the gate (6), the reset (9) and the finish (10).

use super::*;

/// The finish (state 10, `0x12C5C8`/`0x12C678`, its object at
/// `machine+0x360`): the rider brakes to a stop and stands.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Finish {
    /// `+0x00`: 0 braking, 1 settling, 2 the reaction, 3 standing.
    pub phase: u8,
    /// State 10 explicitly picked anim 0xB; phases 0/1 keep that pick
    /// rather than running the riding state's animation selector.
    pub braking: bool,
    /// Turning round (anim 0x15, clip 63) after riding backwards: its time.
    pub turning: Option<f32>,
    /// Standing (anim 4, clip 31): its time, and the controller's rate as
    /// it started, which it plays at.
    pub standing: f32,
    pub rate: f32,
}

/// Anim 0x15's length (clip 63, 15 frames).
pub const FINISH_TURN_TIME: f32 = 14.0 / 30.0;

/// A reset to the path (state 9, its object at `machine+0x350`): the kind
/// asked for (`+0x00` is set for kinds other than 0) and the progress
/// (`+0x04`, 0 to 1).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Reset {
    pub kind: u8,
    pub progress: f32,
}

/// The start gate (state 6: `0x12BE20` enters, `0x12BF68` steps): waiting,
/// the rider rocks on the stick (`0x12C230`); once the race starts the rock
/// rises to 1 and at 0.62 the rider pushes off (`0x12C408`), riding on when
/// it reaches 1. After a reset the same state waits for the stick forward
/// (`0x12C0C0`, anim 1 looping), then plays anim 2, pushing off at
/// 555.6 cm/s past its middle and riding on at its end (`0x12C130`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Gate {
    /// The rock (state `+0x10`): 0 leaning back, 0.31 at rest, 0.62
    /// forward, 1 gone. Anim 0 (clip 32, update kind 8) is posed at it.
    pub rock: f32,
    /// Time since the rock last moved, the rock where it last rose and fell,
    /// and whether the stick was forward.
    time: f32,
    hi: f32,
    lo: f32,
    forward: bool,
    /// The speed to push off at, once the race has started.
    push: Option<f32>,
    /// Pushed off: the board rides (physics mode 0).
    pub out: bool,
    /// After a reset: anim 2's time once the stick has gone forward.
    pub respawn: Option<Option<f32>>,
}

/// Anim 2's length (clip 34, 53 frames): the push off after a reset.
pub const RESPAWN_PUSH_TIME: f32 = 52.0 / 30.0;

/// Anim 0x16's length (clip 64, 36 frames, 35 × 0.033333335 as
/// `0x313978` takes it): skating ([`Anims::skate`]).
pub const SKATE_TIME: f32 = 35.0 / 30.0;

/// The flourish's length (clips 70 and 71, 21 frames).
pub const FLOURISH_TIME: f32 = 20.0 / 30.0;

impl Gate {
    fn new() -> Self {
        Gate { rock: 0.0, time: 0.0, hi: 0.0, lo: 0.0, forward: false, push: None, out: false, respawn: None }
    }

    /// Waiting (`0x12C230`): the rock aims at 0.62 with the stick forward,
    /// 0.31 at rest, 0 back, at max(0.9, 4.5 × the gap) a second.
    fn wait(&mut self, stick: f32, dt: f32) {
        let target = if stick > 0.0 { 0.62 } else if stick < 0.0 { 0.0 } else { 0.31 };
        let gap = (target - self.rock).abs();
        let rate = if gap >= 0.2 { gap * 4.5 } else { 0.9 };
        let old = self.rock;
        self.rock = crate::lean::approach(self.rock, target, rate * dt);
        self.time = crate::fpu::add(self.time, dt);
        if self.rock != old {
            self.time = 0.0;
            if old < self.rock {
                self.hi = self.rock;
            } else {
                self.lo = self.rock;
            }
        }
        self.forward = target > 0.5;
    }

    /// The race starts: the push off. With the stick forward and the rock
    /// moving within the last 0.4 s, (rise − fall) × 2027.8 × (1 − rock) /
    /// (time + 1), but at least 555.6 cm/s, which the formula can't pass
    /// (at most 507): every rider pushes off at 555.6.
    /// Still waiting at the gate (sub-state 0): not pushing off, not
    /// placed by a respawn.
    pub fn waiting(&self) -> bool {
        self.push.is_none() && self.respawn.is_none()
    }

    fn go(&mut self) {
        let timed = if self.forward && self.time < 0.4 { (self.hi - self.lo) * 2027.7778 * (1.0 - self.rock) / (self.time + 1.0) } else { 0.0 };
        self.push = Some(timed.max(555.555_54));
    }
}

impl Board {
    /// Seated in the riding state already running (a replay started
    /// mid-run, `ssx3_race::replay`): its last step was the riding
    /// state's, so `rider_rail_jump`'s `Rider+0x360` is 1 (only the
    /// state's entry clears it) and a jump held without a press crouches
    /// nothing.
    pub fn seat_riding(&mut self) {
        self.states.snow_last = true;
    }

    /// Waits at the start gate, rocking on the stick (forward positive).
    pub fn gate_wait(&mut self, stick: f32, dt: f32) {
        // The speed cap goes on (physics mode 3).
        self.speed_cap_toward(self.physics_mode());
        self.gate.get_or_insert_with(Gate::new).wait(stick, dt);
        self.ticks += 1;
    }

    /// Held at the gate after the race has started (a start delay, the
    /// rules' Head Start): the rock moves on the stick as while counting
    /// down (`gate_wait`); the speed cap and the tick are the physics
    /// step's, which waits at the gate.
    pub fn gate_hold(&mut self, stick: f32, dt: f32) {
        if let Some(g) = &mut self.gate {
            g.wait(stick, dt);
        }
    }

    /// The race starts: the rider leaves the gate ([`Gate`]).
    pub fn start(&mut self) {
        self.gate.get_or_insert_with(Gate::new).go();
    }

    /// Back to the path (`rider_reset_to_path`, `0x116120`): by request
    /// (kind 0: the reset button, or the AI's own) or for a reason (1 a
    /// reset surface, 2 a crash that ended lying still, …). The boost stops;
    /// state 9 and physics mode 3: the rider holds still behind a fade for
    /// 41 ticks, placed on its path half way ([`Events::placing`]).
    pub fn reset_to_path(&mut self, kind: u8) {
        self.states.reset_input_entry = false;
        self.leave_rail();
        (self.rails.off, self.rails.grind_kept) = (None, 0);
        (self.crash, self.stall, self.gate, self.fight, self.anim.wobble, self.finish) = (None, None, None, None, None, None);
        (self.boosts.boost, self.charge, self.fall.falling, self.states.crouch_air, self.fall.wait) = (0.0, 0.0, false, false, 0);
        (self.boosts.speed_boost, self.boosts.trick_boost) = (0.0, 0.0);
        self.reset = Some(Reset { kind, progress: 0.0 });
    }

    /// Out of a crash or a reset at once (resyncing to a game that rides
    /// on, `ssx3_race::replay`): their objects gone, nothing else stepped.
    pub fn clear_down(&mut self) {
        (self.crash, self.reset, self.crash_start.pending, self.tumble_mode.post) = (None, None, None, None);
        self.states.reset_input_entry = false;
    }

    /// `ResetPath` from the input state (`0x116120`): enter state 9 and
    /// frozen physics now, but its progress starts on the following tick.
    pub fn reset_from_input(&mut self) {
        // Riding/crouch/press check the finish before ResetPath; state 10
        // itself has no reset input (`0x131620`, `0x12E9B8`, `0x12FC80`).
        if self.finish_pending() || self.finish.is_some() {
            return;
        }
        self.reset_to_path(0);
        self.states.reset_input_entry = true;
    }

    /// A teleport (`rider_teleport`, `0x123210`, the phone booth and water
    /// tower beams): onto the ground at `point` ([`Board::placed`] with
    /// height 0), facing `dir`, moving along it at the speed it had.
    pub fn teleport(&mut self, world: &CollisionWorld, point: Vec3, dir: Vec3) {
        // `rider_teleport` sets physics mode 0 before it takes the speed
        // (`rider_set_physics_mode`, `0x1112B8`: the mode left, then entered,
        // even from mode 0): leaving the ground notes the step (`ground_leave`),
        // and coming on to it costs the speed for the time away
        // (`ground_enter`).
        let now = self.ticks;
        if self.physics_mode() == crate::board::Mode::Ground {
            self.ground_mode.left_ground = if self.ground_mode.left_ground == -1 { now - 500 } else { now };
        }
        self.ground_mode.touched = now;
        self.vel = crate::fpu::scale3(self.vel, ground_return_factor(now - self.ground_mode.left_ground));
        let speed = self.speed();
        let mut b = Board::placed(world, point, dir, 0.0);
        // The time scale (`+0x300`) `rider_place` sets to 1 (a fresh board's).
        (b.goofy, b.character, b.kick, b.launch, b.reset, b.human, b.tumble_mode.air, b.index) = (self.goofy, self.character, self.kick, self.launch, self.reset, self.human, self.tumble_mode.air, self.index);
        // What isn't the rider's riding state goes on too: its stats (the
        // profile's, which the getters read each time), its outfit's size,
        // the rules' and cheats' (No Knockdowns, the recover difficulty
        // `+0xB20`) and the course's section.
        (b.stats, b.outfit_size, b.no_knockdowns, b.recover_difficulty, b.ground.section) = (self.stats, self.outfit_size, self.no_knockdowns, self.recover_difficulty, self.ground.section);
        // The step count and the ground object's leave and touch ticks
        // (`+0x14`, `+0x10`) go on: `rider_place` and the machine's reset
        // (`0x111890`) leave them.
        (b.ticks, b.ground_mode.left_ground, b.ground_mode.touched) = (self.ticks, self.ground_mode.left_ground, self.ground_mode.touched);
        // The button code and `+0x308` (`rider_place` leaves them).
        (b.boosts.code, b.boosts.lets_go) = (self.boosts.code, self.boosts.lets_go);
        // `rider_place` clears `+0x2DC`, `+0x2E0` and the boost `+0x2FC` but
        // leaves the speed cap (`+0x2E4`) and the boost pads' times
        // (`+0x2E8`, `+0x2EC`).
        (b.boosts.cap, b.boosts.speed_boost, b.boosts.trick_boost) = (self.boosts.cap, self.boosts.speed_boost, self.boosts.trick_boost);
        b.vel = b.heading * speed;
        *self = b;
    }

    /// Half way through the reset (`0x12F398` → `rider_place` with 200 cm,
    /// then `0x11DF18`): 2 m over the ground at `point` ([`Board::placed`]),
    /// facing `dir` along the slope, moving forward at 833.3 cm/s level;
    /// everything else as new.
    pub fn place_on_path(&mut self, world: &CollisionWorld, point: Vec3, dir: Vec3) {
        let mut b = Board::placed(world, point, dir, 200.0);
        // The time scale (`+0x300`) `rider_place` sets to 1 (a fresh board's).
        (b.goofy, b.character, b.kick, b.launch, b.reset, b.human, b.tumble_mode.air, b.index) = (self.goofy, self.character, self.kick, self.launch, self.reset, self.human, self.tumble_mode.air, self.index);
        // What isn't the rider's riding state goes on too: its stats (the
        // profile's, which the getters read each time), its outfit's size,
        // the rules' and cheats' (No Knockdowns, the recover difficulty
        // `+0xB20`) and the course's section.
        (b.stats, b.outfit_size, b.no_knockdowns, b.recover_difficulty, b.ground.section) = (self.stats, self.outfit_size, self.no_knockdowns, self.recover_difficulty, self.ground.section);
        // The step count and the ground object's leave and touch ticks
        // (`+0x14`, `+0x10`) go on: `rider_place` and the machine's reset
        // (`0x111890`) leave them.
        (b.ticks, b.ground_mode.left_ground, b.ground_mode.touched) = (self.ticks, self.ground_mode.left_ground, self.ground_mode.touched);
        // The button code and `+0x308` (`rider_place` leaves them).
        (b.boosts.code, b.boosts.lets_go) = (self.boosts.code, self.boosts.lets_go);
        // The speed cap (`+0x2E4`) goes on too (`rider_place` leaves it; the
        // reset's entry cleared the boost pads' times).
        (b.boosts.cap, b.boosts.speed_boost, b.boosts.trick_boost) = (self.boosts.cap, self.boosts.speed_boost, self.boosts.trick_boost);
        // `0x11DF48`: the forward × 833.3334 (`vmulx`), its z then 0.
        let v = crate::fpu::scale3(b.heading, 833.3334);
        b.vel = Vec3::new(v.x, v.y, 0.0);
        // A reset midpoint defers smoothing until placement has cleared
        // the old records, as `state_reset` before `rider_smooth_values`.
        if b.reset.is_some() {
            b.smooth_reset_values();
        }
        *self = b;
    }

    /// The finish state's controls each tick (`state_10_input`, `0x12C678`):
    /// the anim lean follows the lean at 1/30 a tick. Braking (0): riding
    /// backwards (no ground spin) it turns round first (anim 0x15); on the
    /// ground, anim 0xB, the lean aimed at ±0.1 its own way, no boost or
    /// ground spin; on ground flatter than 0.8 the velocity keeps 0.97 a
    /// tick and the brake aims at 1 until it's full or slower than
    /// 277.8 cm/s (then 1); steeper, it lets go. Settling (1): no crouch,
    /// brake or lean, the velocity keeps 0.93 a tick until the brake is
    /// under 0.2 and the lean 0 (then 2, anim 4, the win or lose reaction).
    /// The reaction (2) and standing (3): still; `Race` moves 2 on to 3
    /// once the reaction on layer 1 has played out.
    pub(super) fn finish_controls(&mut self, dt: f32) -> Input {
        let Some(mut f) = self.finish else { return Input::default() };
        (self.smooth.lean.anim_target, self.smooth.lean.anim_rate) = (self.smooth.lean.value, 1.0 / 30.0);
        match f.phase {
            0 => {
                let backwards = self.ground_spin == 0.0 && self.grounded && self.rail.is_none() && self.smooth.brake.value == 0.0 && self.vel.dot(self.heading) <= -111.111115;
                if f.turning.is_some() || backwards {
                    if f.turning.is_none() {
                        self.turn_round();
                    }
                    let t = crate::fpu::add(f.turning.unwrap_or(0.0), crate::fpu::mul(self.anim.rate, dt));
                    f.turning = (t < FINISH_TURN_TIME).then_some(t);
                    f.braking = false;
                    self.aim_crouch(0.0, 0.0, false);
                } else if self.grounded && self.rail.is_none() {
                    f.braking = true;
                    self.smooth.lean.aim(if self.smooth.lean.value > 0.0 { 0.1 } else { -0.1 }, self.ground.surface);
                    (self.boosts.boost, self.ground_spin) = (0.0, 0.0);
                    if self.normal.z >= 0.8 {
                        self.vel *= 0.97;
                        if self.smooth.brake.value.abs() != 1.0 && self.vel.length() >= 277.777_77 {
                            self.aim_crouch(0.0, 1.0, false);
                        } else {
                            f.phase = 1;
                        }
                    } else {
                        self.aim_crouch(0.0, 0.0, false);
                    }
                }
            }
            1 => {
                self.aim_crouch(0.0, 0.0, false);
                self.smooth.lean.release(self.ground.surface);
                self.vel *= 0.93;
                if self.smooth.brake.value.abs() < 0.2 && self.smooth.lean.value == 0.0 {
                    // Anim 4 starts at the controller's rate.
                    (f.phase, f.rate) = (2, self.anim.rate);
                }
            }
            // 2: still, the reaction playing (phase 3 once layer 1's id is
            // gone, `Race`); 3: still. In phase 2 the reaction starts at the
            // controller's rate 0.75, which is put back to 1 after
            // (`state_finish`).
            _ => {
                if f.phase == 2 {
                    self.anim.rate = 1.0;
                }
                self.vel = Vec3::ZERO;
                f.standing = crate::fpu::add(f.standing, crate::fpu::mul(f.rate, dt));
            }
        }
        self.finish = Some(f);
        Input::default()
    }

    pub fn respawn(&mut self) {
        self.vel = Vec3::ZERO;
        self.gate = Some(Gate { respawn: Some(None), ..Gate::new() });
        // `state_gate_enter` resets the anim controller.
        self.anim.rate = 1.0;
    }

    /// The rail catch (`rider_catch_rail`, which `state_air_input`,
    /// `state_ride_input`, `state_crouch_input`, `state_press` and the
    /// wobble's state step call first, after the finish and the reset;
    /// only state steps call it): at the start of the state step, before
    /// the attack, reaction and glances and the tricks' part of it, from the
    /// pose and the board the last tick left. Caught, the state step goes
    /// no further ([`StateFlags::caught_now`]) and the step's physics is the
    /// rail's. The riding state holding Handplant (`input.plant`, the pad
    /// word's bit 13) tries the handplant instead and catches nothing.
    /// (The fall catches in its own step, [`Board::ride_step`]; a stall's
    /// drop after its anim's marker 1, [`crate::stall`].) The port had
    /// caught in the air's post-step, a tick before the game (trace 7 at
    /// 883, 8583, 9983), and on the snow at the ground step's end, a tick
    /// after it (Peak 1 at 1711).
    pub fn state_catch(&mut self, world: &CollisionWorld, input: &Input) -> Events {
        use crate::board::Mode;
        let mut ev = Events::default();
        (self.states.caught_now, self.states.caught_from) = (false, None);
        let mode = self.physics_mode();
        let air = mode == Mode::Air && !self.fall.falling && self.stall.is_none() && self.finish.is_none();
        let riding = self.press == 0 && !self.states.jump_held && self.anim.wobble.is_none();
        let ground = mode == Mode::Ground && self.gate.is_none() && self.stall.is_none() && self.finish.is_none() && !self.finish_pending() && !(riding && input.plant);
        if air || ground {
            self.catch_rail(world, &mut ev);
            self.states.caught_now = self.rail.is_some();
            self.states.caught_from = self.states.caught_now.then_some(mode);
            // Off the snow on to the rail (`rider_set_physics_mode`): the
            // ground's leave (`ground_leave`) notes the step and aims the
            // alignment at 0 at 0.05 a tick, which this tick's smoothing
            // steps; the pitch it aims is zeroed by the rail's entry after.
            if self.states.caught_now && mode == Mode::Ground {
                self.ground_mode.left_ground = if self.ground_mode.left_ground == -1 { self.ticks - 500 } else { self.ticks };
                self.smooth.align.aim(0.0, 0.050_000_004);
            }
        }
        ev
    }

    pub(super) fn step_states(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        self.states.ride_first = !std::mem::take(&mut self.states.snow_last);
        if !self.grounded || self.rail.is_some() || self.crash.is_some() {
            self.ground.board_normal_set = false;
        }
        self.ground_mode.drop = 0.0;
        self.ground_mode.post = false;
        // The boost pads' timers (`rider_meter_tick`, `0x1200D0`), down by a
        // step as the EE subtracts (to 0 within a step); the trick boost
        // only above a tick or out of physics mode 1, so a jump holds it
        // just under a tick (and the rotation doubled) until it ends.
        let down = |t: f32| if dt < t { crate::fpu::add(t, -dt) } else { 0.0 };
        self.boosts.speed_boost = down(self.boosts.speed_boost);
        if self.boosts.trick_boost > 1.0 / 60.0 || self.physics_mode() != crate::board::Mode::Air {
            self.boosts.trick_boost = down(self.boosts.trick_boost);
        }
        // The reset (state 9, `0x12F398`): its progress goes to 1 by 0.025 a
        // tick (× the time scale), summed as the EE sums (toward zero, so
        // 0.49999973 at the 20th): past 0.5 (the 21st tick, as trace 7's
        // reset) the rider is placed on its path; at 1 it falls (state 4,
        // physics mode 1).
        if let Some(mut r) = self.reset {
            if std::mem::take(&mut self.states.reset_input_entry) {
                let respawn = self.restart_reset_for_walls();
                self.smooth_reset_values();
                return Events { respawn, ..Events::default() };
            }
            let mut ev = Events::default();
            let rate = crate::fpu::mul(0.025, self.time_scale);
            let before = r.progress;
            r.progress = if crate::fpu::add(1.0, rate) < before {
                crate::fpu::add(before, -rate)
            } else if before < crate::fpu::add(1.0, -rate) {
                crate::fpu::add(before, rate)
            } else {
                1.0
            };
            ev.placing = before <= 0.5 && r.progress > 0.5;
            if r.progress == 1.0 {
                // Into the air with the flight predicted, as any launch.
                self.reset = None;
                self.grounded = false;
                self.enter_fall();
                (ev.reset_over, ev.launched) = (true, true);
                self.predict();
            } else {
                self.reset = Some(r);
            }
            // `rider_tick_checks` can re-enter state 9 (`0x111538` has no
            // same-state guard). At the midpoint, `rider_place` clears the
            // counts first; Race applies that placement on receiving this
            // event, so the old wall count must not restart this tick.
            if !ev.placing {
                // Completion enters air before the checks, admitting the
                // object/predictor thresholds too (`0x1210B0`). Air entry's
                // `predict` above has already cleared the old prediction.
                ev.respawn = if ev.reset_over { self.reset_if_stuck() } else { self.restart_reset_for_walls() };
            }
            // Placement clears these records before smoothing; its event
            // is applied by Race, so `place_on_path` finishes that phase.
            if !ev.placing {
                self.smooth_reset_values();
            }
            if ev.reset_over && !ev.respawn {
                // State 4 starts next tick. This tick still smooths the old
                // aims and runs the resulting air mode (`0x1211F8`,
                // `0x1216E0`), without reading the pad again.
                self.air_time = crate::fpu::add(self.air_time, dt);
                self.ground_time = 0.0;
                self.air_physics(world, t, dt);
                let speed = self.vel.length();
                if speed > t.speed_cap {
                    self.vel *= t.speed_cap / speed;
                }
            }
            return ev;
        }
        // Leaving the gate (`0x12C408`): the rock rises to 1 at 0.9/s with a
        // full crouch and no boost or steering; at 0.62 the push off.
        if let Some(mut g) = self.gate.filter(|g| g.respawn.is_some()) {
            let tuning = t;
            let t = match g.respawn.flatten() {
                Some(t) => t + dt,
                None if input.tuck > 0.0 => 0.0,
                None => return self.checked(Events::default()),
            };
            g.respawn = Some(Some(t));
            if !g.out && t / RESPAWN_PUSH_TIME > 0.5 {
                self.vel = self.heading * 555.555_54;
                self.ground_enter(self.ticks);
                g.out = true;
            }
            self.gate = (t < RESPAWN_PUSH_TIME).then_some(g);
            if !g.out {
                return self.checked(Events::default());
            }
            let off = Input { tuck: 1.0, ..Input::default() };
            return self.ride_step(&off, world, tuning, dt);
        }
        if let Some(mut g) = self.gate.filter(|g| g.push.is_some()) {
            g.rock = crate::lean::approach(g.rock, 1.0, 0.9 * dt);
            if !g.out && g.rock >= 0.62 {
                // The frame's forward × the push (`vmulx`, `0x12C4C8`).
                self.vel = crate::fpu::scale3(self.heading, g.push.unwrap_or(0.0));
                self.ground_enter(self.ticks);
                g.out = true;
            }
            self.gate = (g.rock < 1.0).then_some(g);
            self.anim.gate_rock = g.rock;
            self.anim.gate_out = self.gate.is_none();
            if !g.out {
                // The crouch aims at 1 from the first step of the rise
                // (`rider_aim_crouch(1, 0)`); pushed off, the ride does it.
                self.aim_crouch_and_brake(1.0, 0.0, false);
                return self.checked(Events::default());
            }
            let off = Input { tuck: 1.0, ..Input::default() };
            return self.ride_step(&off, world, t, dt);
        }
        if self.gate.is_some() {
            return self.checked(Events::default());
        }
        // A stall (state 0xB): the arc to the spot, the plant, the drop.
        if let Some(mut s) = self.stall.take() {
            let on_arc = !s.off && s.phase <= 2;
            let (mut ev, event, on) = s.step(self, input, world, t, dt);
            if on_arc {
                // `rider_smooth_values` (0x1211F8) still runs while the
                // arc/plant state skips ordinary riding physics.
                self.smooth.lean.coast();
                self.smooth.pitch.step();
            }
            // Reset by the checks (after the state step, before the arc
            // or the flight), the stall is gone.
            if ev.respawn {
                return ev;
            }
            if on {
                self.stall = Some(s);
            }
            ev.stall = (event != crate::stall::Event::None).then_some(event);
            ev.stalled = true;
            return ev;
        }
        // The Handplant button near a spot ahead, riding, falling or in the
        // air (`rider_jump_to_target`).
        let plants = input.plant
            && self.crash.is_none()
            && self.rail.is_none()
            && self.press == 0
            && self.anim.wobble.is_none()
            // The crouch state has no Handplant bit (the riding state's
            // plant comes before its jump, so a fresh jump doesn't stop it).
            && !(self.states.crouch_air || self.grounded && self.states.jump_held)
            && self.finish.is_none()
            && !self.finish_pending()
            && self.gate.is_none()
            && self.reset.is_none();
        // Each call reports first to the button code
        // (`fx_cheat_report_action(2)`), found or not.
        if plants {
            self.boosts.code.report(crate::button_code::JUMP_TO_TARGET);
        }
        if plants && let Some(target) = crate::stall::find(world, self, self.anim.grabbing) {
            let mut stall = crate::stall::Stall::start(self, target, self.vel.length());
            // `state_stall_enter` (0x1328B0), gp-0x756C:
            // 0x3D4CCCCE, one ulp above the usual 0.05 literal.
            (self.smooth.lean.target, self.smooth.lean.rate) = (0.0, 0.050000004);
            (self.smooth.lean.anim_target, self.smooth.lean.anim_rate) = (0.0, 0.050000004);
            self.smooth.lean.coast();
            self.smooth.pitch.step();
            // `state_stall_enter` (`0x1328B0`) plays its anim at a rate of
            // its own, then puts the controller's back to 1.
            self.anim.rate = 1.0;
            self.grounded = false;
            // The checks in physics mode 5, then the arc's first step.
            if self.reset_if_stuck_on_arc() {
                return Events { respawn: true, ..Events::default() };
            }
            stall.arc_step(self, dt);
            self.stall = Some(stall);
            return Events { stalled: true, ..Events::default() };
        }
        let mut got_up = None;
        if let Some(mut crash) = self.crash.take() {
            // `WipeoutRecover`: Square pressed.
            let press = input.recover;
            self.states.jump_held = input.jump;
            let mut vel = self.vel;
            let root = self.posed.hips_at.map(|h| h.0).zip(self.posed.bones.map(|b| b.bones[0].1));
            let board = self.board_world();
            let under = Under { airborne: !self.grounded, speed: self.vel.length(), normal: self.normal, surface: self.ground.surface, finished: self.finished, root, board, anim_rate: self.anim.rate };
            crash.difficulty = self.recover_difficulty;
            let was = crash.phase;
            let out = crash.step(press, &under, &mut vel, dt);
            self.vel = vel;
            if let Some((vel, spin, at)) = crash.board_launch.take() {
                self.launch_board(vel, spin, at);
            }
            // `phys_tumble_launch` (`0x136DE0`) at the crash anim's end: in
            // the tumble's air it starts the landing's search again
            // (`predictor_start` from the root and the velocity), where the
            // port had flown on with the search from before (det-h's rider
            // 1 at 6100: the new search meets another face).
            if was == crate::crash::Phase::Crash && crash.phase != was && !self.grounded {
                self.predict();
            }
            match out {
                Outcome::Down => {
                    // The checks after the crash state's step, tumbling
                    // in the air or not, before the tumble's physics.
                    self.crash = Some(crash);
                    if self.reset_if_stuck() {
                        return Events { respawn: true, recover_bonus: crash.bonus, ..Events::default() };
                    }
                    self.crash = None;
                    // `rider_smooth_values` (`0x1211F8`), every tick after
                    // the state step and the checks, before the physics:
                    // the board's alignment eases to the 0 the crash aimed
                    // it at (det-d's player from 5127: 0.95, 0.9, …).
                    self.smooth_reset_values();
                    let mut ev = self.tumble(&mut crash, world, t, dt);
                    ev.recover_bonus = crash.bonus;
                    self.crash = Some(crash);
                    return ev;
                }
                Outcome::Respawn => return Events { respawn: true, got_up: Some(crash.recovered), recover_bonus: crash.bonus, ..Events::default() },
                // Up: this step's physics is the ground's (or the air's);
                // the riding state steps from the next.
                Outcome::Ride | Outcome::Air => {
                    got_up = Some(crash.recovered);
                    self.states.got_up = out == Outcome::Ride;
                    // `crash_phase_get_up` sets physics mode 0 in the state
                    // step: `ground_enter` before this step's ground physics
                    // (the spring's lengths the surface's again; det-d's
                    // player at 2239 had pressed into the snow on the
                    // powder's from before the crash).
                    if out == Outcome::Ride {
                        self.ground_enter(self.ticks);
                    }
                }
            }
        }
        // Past the finish, a riding state (0, 1 or 2) gives way to the finish
        // state (`rider_check_finished`, `0x116378`; its entry `0x12C5C8`:
        // settling at once if already slower than 277.8 cm/s on ground
        // flatter than 0.8 without a ground spin).
        let mut finishing = false;
        if self.finish_pending() && got_up.is_none() {
            let settled = self.speed() <= 277.777_77 && self.ground_spin == 0.0 && self.normal.z >= 0.8;
            self.finish = Some(Finish { phase: if settled { 1 } else { 0 }, braking: false, turning: if settled { None } else { self.anim.turning }, standing: 0.0, rate: 1.0 });
            // The press state's leave clears the pressed end (`0x12FE98`),
            // after the finish check and before this tick's physics.
            self.press = 0;
            // State 10 replaces riding/crouch while its physics stays air.
            (self.fall.falling, self.states.crouch_air, self.fall.wait) = (false, false, 0);
            finishing = true;
        }
        let finish_input;
        let input = if finishing {
            // The old state returned after entering state 10. Its input
            // step runs from the next tick (`rider_check_finished`).
            finish_input = Input::default();
            &finish_input
        } else if self.finish.is_some() {
            finish_input = self.finish_controls(dt);
            &finish_input
        } else {
            input
        };
        let mut ev = self.ride_step_input(input, world, t, dt, self.finish.is_some());
        ev.finishing = finishing;
        if got_up.is_some() {
            ev.got_up = got_up;
            if !self.grounded {
                self.predict();
            }
        }
        ev
    }

    pub(crate) fn ride_step(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        self.ride_step_input(input, world, t, dt, false)
    }

    /// Represented `rider_smooth_values` records (`0x1211F8`), in their
    /// source order. Rates are per tick already, with no time-scale factor.
    pub(super) fn smooth_reset_values(&mut self) {
        self.smooth.lean.coast();
        self.smooth.pitch.step();
        self.smooth.brake.step();
        self.smooth.crouch.step();
        self.smooth.balance.step();
        self.smooth.grind_lean.step();
        self.smooth.reach.step();
        self.smooth.align.step();
    }

    /// `rider_smooth_values`' (`0x1211F8`) stall and press records
    /// (`+0x244`, `+0x250`, `+0x268`, `+0x274`, `+0x280`, in that order),
    /// every tick after the state step whatever the state, frozen reset
    /// ticks included: the press's step (in the tricks' state step) and the
    /// stall's only aim them. A state left since the last step has aimed
    /// them as its leave does (the stall's `0x132F98`: the balance at 0 at
    /// 0.05 a tick; the press's `state_press_leave` `0x12FE98`: the hold at
    /// 0 at 1/60, the depth at 0 at 1/30), so the next stall or press
    /// starts from what is left; `rider_place` clears them.
    pub fn smooth_press_stall(&mut self) {
        let s = &mut self.smooth;
        if s.stalling && self.stall.is_none() {
            s.stall_balance.aim(0.0, 0.05);
        }
        if s.pressing && !s.in_press {
            s.press_hold.aim(0.0, 1.0 / 60.0);
            s.press_depth.aim(0.0, 1.0 / 30.0);
        }
        (s.stalling, s.pressing) = (self.stall.is_some(), s.in_press);
        s.stall_balance.step();
        s.stall_tilt.step();
        s.press_depth.step();
        s.press_hold.step();
        s.press_pivot.step();
    }

    /// `rider_tick_checks` (`0x1210B0`), using the mode the state step left.
    pub(super) fn restart_reset_for_walls(&mut self) -> bool {
        self.states.checked_airborne = !self.grounded;
        if self.contacts.wall_count > 4.5 {
            self.reset_to_path(2);
            self.ground_mode.post = false;
            true
        } else {
            false
        }
    }

    /// Ordinary riding also checks the air-only object/predictor thresholds.
    /// In the air: physics mode 1, or tumbling in the air (the tumble's
    /// own flag, the machine's `+0x30`, whatever the crash state's phase).
    pub(super) fn stuck_for_checks(&self) -> bool {
        self.stuck_in(self.physics_mode() == crate::board::Mode::Air || self.crash.is_some() && !self.grounded)
    }

    pub(super) fn stuck_in(&self, airborne: bool) -> bool {
        let far = matches!(self.landing.predictor.status, 1 | 3) && self.landing.predictor.time_left() > 45.0;
        (self.contacts.wall_count > 4.5 || airborne && (self.contacts.object_count > 5.0 || far)) && self.reset.is_none()
    }

    pub(super) fn reset_if_stuck(&mut self) -> bool {
        let stuck = self.stuck_for_checks();
        self.reset_when(stuck)
    }

    /// The checks in a stall's arc (physics mode 5, not the air's): the
    /// wall count alone, the stall taken out while it steps.
    pub(crate) fn reset_if_stuck_on_arc(&mut self) -> bool {
        let stuck = self.stuck_in(false);
        self.reset_when(stuck)
    }

    /// The checks after a state step that returned early (the gate's).
    pub(super) fn checked(&mut self, mut ev: Events) -> Events {
        ev.respawn |= self.reset_if_stuck();
        ev
    }

    pub(super) fn reset_when(&mut self, stuck: bool) -> bool {
        self.states.checked_airborne = !self.grounded;
        if !stuck {
            return false;
        }
        self.reset_to_path(2);
        // The tick's physics and contacts are now frozen, not ground's.
        self.ground_mode.post = false;
        true
    }

    pub(super) fn ride_step_input(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32, returned: bool) -> Events {
        // The wobble (state 3) ends at the state step after its anim reaches
        // its end in the anim update ([`Board::wobble_advance`]): its aims
        // that step, then `anim_layer_at_end` and riding again
        // (`state_wobble`).
        // The end is the anim update's flag, not the time: a wobble revived
        // at its end (an instance still fading out, its time taken up)
        // ends only after its first advance (det-h 7076–7078).
        let over = self.anim.wobble.is_some() && self.anim.wobble_end;
        let ev = self.ride_step_aims(input, world, t, dt, returned);
        if over {
            self.anim.wobble = None;
            // Ending in the air (physics mode 1), into the fall (state 4,
            // `state_wobble` `0x12E778`); on the snow riding, on a rail
            // the grind.
            if self.physics_mode() == crate::board::Mode::Air {
                self.enter_fall();
            }
        }
        ev
    }

    /// The wobble's anim time, the anim update's (after the physics, before
    /// the pose), at the controller's rate it started at (unchanged on the
    /// snow); its end and its pose read it.
    /// Into the fall state (4) at another state's end in the air (a
    /// stall's drop played out, `state_stall_input`): its entry
    /// (`0x12F620`) takes (lean, crouch)'s direction and size for its lead
    /// and sets its attack flag; its own step from the next tick.
    pub fn enter_fall(&mut self) {
        (self.fall.falling, self.fall.wait, self.fall.attacks) = (true, 1, true);
        let (x, y) = (self.smooth.lean.value, self.smooth.crouch.value);
        self.fall.lead = Some((fall_angle(x, y), x.abs().max(y)));
    }

    pub fn wobble_advance(&mut self, dt: f32) {
        if let Some((anim, t)) = &mut self.anim.wobble {
            *t = crate::fpu::add(*t, crate::fpu::mul(self.anim.rate, dt));
            self.anim.wobble_end = *t >= f32::from(crate::rivals::wobble_clip(*anim).1 - 1) / 30.0;
        }
    }

    /// The catch anim's step in the anim update (update kind 0: its time at
    /// its rate, summed as the EE sums it): gone on the step it reaches its
    /// length, off the rail, or with layer 2 `taken` by another anim since
    /// (a rail spin, a press, an Uber grind, the crouch: their anims fade it
    /// out, and what follows them is the grind anim).
    pub fn catch_advance(&mut self, dt: f32, taken: bool) {
        let on = self.rail.is_some() && !taken;
        self.anim.catch_anim = self.anim.catch_anim.filter(|_| on).map(|(t, rate)| (crate::fpu::add(t, crate::fpu::mul(rate, dt)), rate)).filter(|&(t, _)| t < CATCH_TIME);
    }

    pub(super) fn ride_step_aims(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32, returned: bool) -> Events {
        let mut ev = Events::default();
        // A get-up or the finish handover ended the state input step:
        // common smoothing and physics still run, without new aims.
        let up = std::mem::take(&mut self.states.got_up) || returned;
        let steer = input.steer.clamp(-1.0, 1.0);
        // On a rail the state step aims the balance at the stick
        // (`RailBalance`, no D-pad; within ±0.5 during a press;
        // `rider_aim_balance`, `0x113F38`) before the smoothing steps it
        // (`rider_smooth_values`): the stick moves it the same tick. Not
        // on the tick a rail is caught, whose catch comes in the step of
        // the state before.
        // Crouching on the rail (state 2, `state_crouch_input`) it aims at
        // `RailBalance` (word 1 bits 6–11) within ±0.5, except while the
        // turn round (anim 0x15) plays; the step that hands over to it
        // (the grind's or the press's `rider_rail_jump`, before their
        // balance) and the one letting go (the ollie) aim nothing.
        if self.rail.is_some() && self.finish.is_none() && !self.states.caught_now {
            let crouching = std::mem::take(&mut self.states.rail_crouch);
            self.states.rail_handing_over = input.jump && !crouching;
            if self.press != 0 {
                let reach = if std::mem::take(&mut self.states.press_entered) { 1.0 } else { 0.5 };
                self.aim_balance(input.stick().clamp(-reach, reach));
            } else if crouching {
                if input.jump && self.anim.turning.is_none() {
                    self.aim_balance(input.stick().clamp(-0.5, 0.5));
                }
            } else if !input.jump {
                self.aim_balance(input.stick().clamp(-1.0, 1.0));
            }
            // The grind anim's blend follows the last rail step's offset
            // share × 1.2 (to 0 during the catch anim, category 10), at 1/15
            // a tick (`state_grind`), before the smoothing steps it; a rail
            // spin aims it at 0 as it starts and leaves it while it plays.
            // Out of the grind state, pressing (1) or crouching (2) on the
            // rail, it aims at 0 at 1/15 a tick as the state's leave left it
            // (`0x132048`). On the tick the rail is caught the state step went
            // no further than the catch: none of the grind state's aims.
            // Letting the jump go crouching (state 2's ollie, `0x12E9B8`)
            // leaves the rail before any aim: the blend's goes on.
            if self.press != 0 || input.jump {
                self.smooth.grind_lean.aim(0.0, 1.0 / 15.0);
            } else if crouching {
            } else if !self.anim.rail_spin {
                let share = self.rail.map_or(0.0, |g| g.share);
                let aim = if self.anim.catch_anim.is_some() { 0.0 } else { crate::fpu::mul(share, 1.2).clamp(-1.0, 1.0) };
                self.smooth.grind_lean.aim(aim, 1.0 / 15.0);
            }
            self.states.rail_crouch = input.jump;
        } else {
            (self.states.rail_crouch, self.states.rail_handing_over) = (false, false);
        }
        self.smooth.balance.step();
        self.smooth.grind_lean.step();
        self.smooth.reach.step();
        // The pitch and the board's alignment step after the ollie below
        // (`rider_smooth_values` follows the whole state step); on a rail,
        // here.
        let stepped = self.rail.is_some();
        if stepped {
            self.smooth.pitch.step();
            self.smooth.align.step();
        }
        // The fall state (`state_fall`) catches a rail in its own step,
        // after `rider_attack` (a punch or block playing ends the step
        // first) and the handplant (before this, in [`Board::step`]); caught,
        // the step's physics is the rail's.
        if self.fall.falling && self.fall.wait < 2 && !self.grounded && !self.states.attacking && self.rail.is_none() {
            self.catch_rail(world, &mut ev);
        }
        // Letting the jump go crouching on a rail (state 2,
        // `state_crouch_input`, `0x12E9B8`), or the ollie out of a press on
        // it: `rider_ollie` with the crouch as it stands (along the rider's
        // up, mode 4), physics mode 1 set in the state step (the rail's
        // leave, `rail_leave`, then the air's entry and its landing search),
        // the lean and crouch aimed at 0; this step's physics is the air's,
        // so the next state step's catch meets the rail behind the rising
        // board.
        if stepped && !self.states.caught_now && self.finish.is_none() && (!input.jump && self.states.jump_held || std::mem::take(&mut self.states.ollie_out)) {
            let crouch = if self.press != 0 { 1.0 } else { self.smooth.crouch.value };
            self.rider_ollie(crouch);
            self.leave_rail();
            if self.press == 0 {
                self.smooth.lean.release(self.ground.surface);
                self.aim_crouch(0.0, 0.0, false);
            }
            self.predict();
            ev.jumped = true;
        }
        if let Some(g) = self.rail {
            if !stepped {
                self.smooth.pitch.step();
                self.smooth.align.step();
            }
            // The checks after the grind state's step, before the rail's
            // physics.
            if self.reset_if_stuck() {
                ev.respawn = true;
                return ev;
            }
            let caught = std::mem::take(&mut ev.landed);
            let surface = ev.rail_caught;
            let mut ev = self.grind(g, input, world, dt);
            ev.landed = ev.landed.or(caught);
            ev.rail_caught = ev.rail_caught.or(surface);
            self.states.jump_held = input.jump;
            return ev;
        }
        // Letting the jump go after crouching (or `OllieHeld` out of a
        // press): the ollie, in the state step, so this step's physics is
        // the air's.
        // The `coyote-time` mod's buffer: a jump let go just before the
        // touchdown, the ollie on the first step after it with its charge
        // (none without the mod).
        let buffered = if self.grounded && !up && self.finish.is_none() && self.anim.wobble.is_none() { self.coyote_buffered(input.jump) } else { None };
        if let Some(charge) = buffered {
            self.smooth.crouch.value = charge;
        }
        if self.grounded && !up && self.finish.is_none() && (!input.jump && self.states.jump_held || std::mem::take(&mut self.states.ollie_out) || buffered.is_some()) && self.anim.wobble.is_none() {
            self.ollie();
            ev.jumped = true;
        }
        if !stepped {
            self.smooth.pitch.step();
            self.smooth.align.step();
        }
        if self.grounded {
            self.ground_mode.post = true;
            let n = self.normal;
            let su = surface::surface(self.ground.surface);
            let mut fwd = flatten(self.heading, n).or_else(|| flatten(self.vel, n)).unwrap_or(self.heading);
            // Riding backwards faster than 4 km/h without braking turns the
            // stance round (`0x114CC0`, from the riding and crouching states,
            // each only with no ground spin, `+0x2DC`; the riding state skips
            // it while skating, the crouch on a rail's stance; the wobble,
            // state 3, never calls it). A press turns round only by its own
            // switch (`press_switch`).
            // Not while the turn round (anim 0x15) plays, which the riding
            // and crouching states hold, nor on the step the riding state
            // hands over to the crouch (before its anim part); switched, it
            // starts. A landing playing (category 10) holds it off in the
            // crouch only (`state_crouch_input`); the riding state turns
            // round over one (`state_ride_input` checks only anims 0x16 and
            // 0x15 first).
            // (`rider_rail_jump`: a press, or on the riding state's first
            // step the jump still held; a crouched landing stays crouching.)
            let first = self.states.ride_first && !self.states.crouch_air;
            let handing_over = input.jump && (!self.states.jump_held || first);
            let switched = !up && self.press == 0 && self.anim.skate.is_none() && self.anim.wobble.is_none() && self.anim.turning.is_none() && !(input.jump && self.landing_plays()) && !handing_over && self.ground_spin == 0.0 && self.smooth.brake.value == 0.0 && self.vel.dot(fwd) <= -111.111115;
            if switched {
                self.turn_round();
                fwd = -fwd;
                self.anim.turning = Some(0.0);
            }
            ev.crouch_switched = switched && input.jump;
            // During a press the lean is held in and there's no crouch or
            // brake (`state_press`); wobbling (state 3) neither, and the lean
            // follows the stick the way the board travels.
            let pressing = self.press != 0;
            let entered = std::mem::take(&mut self.states.press_entered);
            let wobbling = self.anim.wobble.is_some();
            let steer = if pressing {
                steer.clamp(-self.press_lean, self.press_lean)
            } else if wobbling && self.vel.dot(fwd) < 0.0 {
                -steer
            } else if self.states.attacking {
                // Punching or blocking, the riding state holds the stick
                // within ±0.5 (`state_ride_input` after `rider_attack`).
                steer.clamp(-0.5, 0.5)
            } else {
                steer
            };
            // The jump pressed while riding: the riding state hands over to
            // the crouch (state 2, `rider_rail_jump`) before its aims, so
            // this step the values move on toward the last ones.
            let crouching = handing_over && !pressing && !wobbling && !up;            self.states.snow_last = !pressing && !wobbling && !up;
            // Crouching for an ollie (state 2) the lean follows its own
            // field, and the state reads no brake.
            let charging = input.jump && !pressing && !wobbling;
            let steer = if charging { input.stick().clamp(-1.0, 1.0) } else { steer };
            // `rider_aim_crouch` reads the lean (`+0x1F0`) as the last
            // tick's smoothing left it: the aims all come before this tick's.
            let lean_before = self.smooth.lean.value;
            if entered || up {
                // The press's start, get-up's end or finish handover:
                // the riding state's aims skipped.
                if !returned {
                    self.anim.skate = None;
                }
                self.smooth.lean.coast();
                self.smooth.crouch.step();
                self.smooth.brake.step();
            } else if crouching {
                self.states.crouch_entered = true;
                // The crouch's entry (`0x12E980`) aims the anim lean at 0
                // and plays its prewind anim (`rider_anim_by_prewind`) over
                // a landing still playing, so the landing's category ends
                // before this step's physics.
                self.anim.skate = None;
                self.anim.landing_clip = None;
                // The prewind takes layer 2 from a turn round (0x15) still
                // playing too: the states' holds go by the anim current.
                self.anim.turning = None;
                self.smooth.lean.rest_anim();
                self.smooth.lean.coast();
                self.smooth.crouch.step();
                self.smooth.brake.step();
            } else if ev.crouch_switched {
                // The state's early return keeps the aims (negated by
                // the stance switch); common smoothing still runs.
                self.smooth.lean.coast();
            } else {
                // `state_ride_input`'s anim part aims the anim lean at the
                // lean, or at 0 while skating (anim 0x16), braking (`+0x214`)
                // or landing (category 10); crouching it stays at the
                // entry's 0; wobbling (`state_wobble`) it aims at 0 at 1/30.
                let anim = if charging || wobbling || self.anim.skate.is_some() || self.smooth.brake.value != 0.0 || self.landing_plays() {
                    crate::lean::AnimAim::Rest
                } else {
                    crate::lean::AnimAim::Lean
                };
                // `state_ride_input` aims the lean (`rider_aim_lean`,
                // `0x113E80`) before its anim part turns the stance round
                // (`rider_switch_if_backwards` at `0x1318EC`), whose switch
                // negates the target: the port turns round first, so the
                // stick's aim is taken the other way round on that step.
                let steer = if switched { -steer } else { steer };
                self.smooth.lean.ride_aims(steer, crate::fpu::vlen(self.vel), charging, anim, self.ground.surface);
                // While the turn round plays: riding, the anim lean and the
                // brake aim at 0 at 1/30 a step (after the state's aims);
                // crouching, the lean aims at 0. Then the values move.
                if self.anim.turning.is_some() && !self.landing_plays() {
                    if charging {
                        self.smooth.lean.release(self.ground.surface);
                    } else {
                        (self.smooth.lean.anim_target, self.smooth.lean.anim_rate) = (0.0, 1.0 / 30.0);
                    }
                }
                self.smooth.lean.coast();
            }
            if crouching || entered || up {
            } else if pressing || wobbling {
                // The press's and the wobble's anims take the skate's place.
                self.anim.skate = None;
                self.aim_crouch_and_brake(0.0, 0.0, false);
            } else {
                // `state_ride_input`: the aims, then by the anim playing:
                // skating, the crouch and brake aim at 0 at 1/30 a step, the
                // skate playing on; otherwise, with no brake (its value as
                // the last step left it) below 833.3 cm/s and the tuck (or the
                // jump) or the stick past 0.2, the skate starts, unless a
                // landing's anim plays or the stance just turned round. The
                // values move after (`rider_smooth_values`). The gate's push
                // off (state 6) rides through here for its physics but isn't
                // `state_ride_input`: no skate starts.
                let crouch = if input.jump { 1.0 } else { input.tuck.clamp(0.0, 1.0) };
                let braking = self.smooth.brake.value != 0.0;
                let brake = if charging { 0.0 } else { input.brake.clamp(0.0, 1.0) };
                if switched {
                    // `rider_aim_crouch` (`0x113F88`) also comes before the
                    // switch: backwards then, the lean unswitched, its brake
                    // target negated by the switch after.
                    self.aim_crouch_at(crouch, brake, true, -lean_before);
                    self.smooth.brake.target = -self.smooth.brake.target;
                } else {
                    self.aim_crouch_at(crouch, brake, self.vel.dot(fwd) < 0.0, lean_before);
                }
                if self.anim.turning.is_some() && !charging {
                    self.smooth.brake.aim(0.0, 1.0 / 30.0);
                }
                if self.anim.skate.is_some() {
                    self.smooth.crouch.aim(0.0, 1.0 / 30.0);
                    self.smooth.brake.aim(0.0, 1.0 / 30.0);
                } else if self.anim.flourish.is_some() {
                    self.smooth.brake.aim(0.0, 1.0 / 30.0);
                } else if self.gate.is_none() && !charging && !braking && !switched && self.anim.turning.is_none() && !self.landing_plays() && self.vel.length() < 833.3334 && (crouch > 0.0 || steer.abs() > 0.2) {
                    self.anim.skate = Some(0.0);
                }
                self.smooth.crouch.step();
                self.smooth.brake.step();
            }

            if self.reset_if_stuck() {
                ev.respawn = true;
                return ev;
            }
            // The forces and the integration (`ride_ground_step`
            // `0x13D874`–`0x13E144`), op by op in the game's order and
            // arithmetic: the EE's `add.s`, `mul.s`, `div.s` ([`fpu::fadd`]
            // …) and the VU0's vector ops ([`fpu::add3`], [`fpu::dot3`] …).
            use crate::fpu::{add3, cross3, curve, dot3, fadd, fdiv, fsub, mul, scale3, sub3, vlen};
            // The whole velocity held to the cap (`0x13D874`), its speed
            // kept for the edge's curves. Riding switch without boost, the
            // friction × 1.1147289.
            let switched = self.switch && self.boosts.boost == 0.0;
            let speed = vlen(self.vel);
            if self.boosts.cap < speed {
                self.vel = scale3(self.vel, fdiv(self.boosts.cap, speed));
            }
            // The spring's lengths toward the surface's × the model's scale,
            // at most 100 × dt a step (`0x13D8F8`).
            let size = self.size();
            let step = mul(dt, 100.0);
            for (k, &len) in su.spring.iter().enumerate() {
                let (value, target) = (self.ground_mode.spring[k], mul(size, len));
                self.ground_mode.spring[k] = if fadd(target, step) < value {
                    fsub(value, step)
                } else if value < fsub(target, step) {
                    fadd(value, step)
                } else {
                    target
                };
            }
            let (l1, l2) = (self.ground_mode.spring[0], self.ground_mode.spring[1]);
            // The velocity relative to the ground's (`+0x1E0` − `+0x3D0`),
            // split along the normal and the ground's forward and side as
            // the last probe left them (`+0x3A0`, `+0x3B0`).
            let g = self.ground.vel;
            let v0 = sub3(self.vel, g);
            let (ground_fwd, side) = (self.ground.fwd, self.ground.side);
            let vn = dot3(v0, n);
            let vf = dot3(v0, ground_fwd);
            let vs = dot3(v0, side);
            let l = -self.smooth.lean.value;
            let h = self.ground_mode.height;

            // The spring (`ground_spring`, `0x13C878`): above the ground a
            // weak pull, pressed in up to the first length P[0] × −h / it,
            // deeper rising to 3 × P[0] at the second; damped by P[7].
            let mut normal = if 0.0 < h {
                let f = mul(su.gravity, mul(h, -0.033_333));
                if 0.0 < vn { fsub(f, mul(su.damping, vn)) } else { f }
            } else if -l1 < h {
                fsub(fdiv(mul(-su.gravity, h), l1), mul(su.damping, vn))
            } else {
                let span = fsub(l2, l1);
                let deep = fadd(h.max(-l2), l1);
                fsub(mul(su.gravity, fsub(1.0, fdiv(fadd(deep, deep), span))), mul(su.damping, vn))
            };

            // The push (`ground_push`, `0x13C948`), none while braking nor
            // past the finish (`+0x470`). Its heading factor: 1 on a patch
            // with flag 0x10 (`+0x2D4`), else 1 − the angle from the
            // frame's forward to the line's direction (`+0x4CC`, wrapped to
            // ±π) ÷ 1.5707965, none beyond.
            let w = self.smooth.brake.value.abs();
            let section_scale = if self.ground.section > 16 { 0.499_995_1 } else { 1.0 };
            let push = if self.smooth.brake.value != 0.0 || self.finished {
                0.0
            } else {
                let along = if self.ground.flags & 0x10 != 0 {
                    1.0
                } else if let Some(line) = self.ai.line_angle {
                    let a = fsub(crate::fpu::atan2(self.heading.y, self.heading.x), line);
                    let turns = fadd(mul(a, 0.159_154_94), 0.5);
                    let mut whole = (turns as i32) as f32;
                    if turns < whole {
                        whole = fsub(whole, 1.0);
                    }
                    let off = fsub(a, mul(whole, 6.283_185_5)).abs();
                    if off < 1.570_796_5 { fsub(1.0, mul(off, fdiv(1.0, 1.570_796_5))) } else { 0.0 }
                } else {
                    0.0
                };
                let gain = if along <= 0.0 && self.ground.section > 16 { 0.0 } else { 1.0 };
                // The boost's thrust, only while riding nearly straight (a
                // speed boost pushes at least 5.5 × the heading factor),
                // more up a slope (the ground's forward's Z, `+0x3A8`).
                let mut drive = mul(self.boosts.boost, 0.169_971_3);
                if 0.0 < self.boosts.speed_boost {
                    drive = mul(along, 5.5).max(drive);
                }
                let mut sum = 0.0;
                if 0.0 < drive {
                    let straight = fsub(0.079_999_98, self.smooth.lean.value.abs());
                    if 0.0 < straight {
                        let drive = mul(drive, straight);
                        let slope = if 0.0 <= ground_fwd.z { fadd(mul(ground_fwd.z, 1052.7748), 2350.0) } else { 2350.0 };
                        sum = fadd(0.0, mul(drive, slope));
                    }
                }
                // Below the surface's push speed, toward it (at most 1,111
                // cm/s short) by the heading factor, at least 0.2 ×
                // 1.0004451 while skating; in sections 11–13 × |n.z|.
                let short = fsub(mul(mul(su.push_speed, section_scale), 27.777_779), vlen(self.vel));
                let mut gap = if short < 1111.1111 { short } else { 1111.1111 };
                if 0.0 < gap {
                    let skating = if self.anim.skate.is_some() { 0.2 } else { 0.0 };
                    if (11..=13).contains(&self.ground.section) {
                        gap = mul(gap, n.z.abs());
                    }
                    sum = fadd(sum, mul(along.max(mul(skating, 1.000_445_1)), gap));
                }
                mul(gain, fadd(mul(mul(su.push_gain, sum), section_scale), mul(self.smooth.crouch.value, 56.41298)))
            };

            // The friction (`ground_friction`, `0x13CCF0`): the surface's
            // curve by the forward speed, softer slow by the acceleration
            // stat; the brake's part on ground not steeper than 84°; on
            // powder by how deep the board sits; less moving up, more riding
            // switch, much more uphill on surface 13.
            let friction = {
                let soft = fdiv(1.0, fadd(mul(self.stats.acceleration(), 0.319_414_02), 1.0));
                let edging = fadd(mul(self.stats.edging(), 0.462_186_93), 1.0);
                let c = curve(&su.friction.0, mul(vf.abs(), 0.036));
                let m = fdiv(vf.abs(), 1666.6667);
                let m = if 0.0 <= m { m.min(1.0) } else { 0.0 };
                let c = mul(c, mul(1.0, fadd(mul(soft, fsub(1.0, m)), mul(1.0, m))));
                let steep = if 0.1 <= n.z {
                    if n.z <= 0.2 { fdiv(fsub(n.z, 0.1), 0.1) } else { 1.0 }
                } else {
                    0.0
                };
                let brake = mul(mul(mul(steep, mul(w, 3.000_420_8)), w), edging);
                let stop = mul(steep, mul(w, 999.96));
                let depth = if surface::is_powder(self.ground.surface) { fsub(0.5, fdiv(h, l2)) } else { 1.0 };
                let rising = fsub(self.vel.z, g.z);
                let up = if 0.0 < rising { 0.599_958_3 } else { 1.0 };
                let stance = if switched { 1.114_728_9 } else { 1.0 };
                let uphill = if 0.0 < vf && 0.0 < rising && self.ground.surface == 13 { 34.841_446 } else { 1.0 };
                mul(fsub(mul(mul(mul(mul(-vf, depth), fadd(c, brake)), up), stance), stop), uphill)
            };

            // The side grip (`ground_side_grip`, `0x13D028`): against the
            // side slip when the lean opposes it, less while boosting.
            let grip = if (vs < 0.0 && 0.0 < l) || (0.0 < vs && l < 0.0) {
                let g = mul(vs, if 0.0 < l { l } else { -l });
                let g = mul(mul(g, curve(&SIDE_GRIP.0, mul(vf.abs(), 0.036))), -su.side_grip);
                if 0.0 < self.boosts.boost { mul(g, fdiv(1.0, fadd(mul(self.boosts.boost, 4.008_637_4), 1.0))) } else { g }
            } else {
                0.0
            };
            if n.z < 0.0 && normal < 0.0 {
                normal = 0.0;
            }

            // The edge: the normal force, at most 2 × P[0], tilted toward
            // the side by θ (pressing harder by 1 / cos θ). The curves read
            // the whole velocity's speed as the step began, before the cap.
            let theta = {
                let (low, high) = (curve(&EDGE_LOW.0, mul(speed, 0.036)), curve(&EDGE_HIGH.0, mul(speed, 0.036)));
                let d = fsub(high, low);
                mul(mul(mul(su.edge_angle, fadd(low, fadd(mul(self.stats.edging(), d), d))), 0.017_453_294), l)
            };
            let (sin, cos) = crate::fpu::sincos(theta);
            let k = fdiv(normal.min(fadd(su.gravity, su.gravity)), cos);
            let tilted = add3(scale3(n, cos), scale3(side, sin));
            let edge = add3(scale3(n, fsub(normal, k)), scale3(tilted, k));
            let along = add3(edge, scale3(ground_fwd, fadd(friction, push)));
            let mut acc = add3(add3(along, scale3(side, grip)), Vec3::new(0.0, 0.0, -su.gravity));
            // With `+0x308` 0 (the button code's), 1000 more into the
            // ground along the normal (`0x13DDC4`).
            if !self.boosts.lets_go {
                acc = add3(acc, scale3(n, -1000.0));
            }

            // More than the second length into the ground (`0x13DE08`): the
            // board pushed out along the normal (at most 10 cm), the
            // velocity and acceleration losing what goes into it.
            let mut v = v0;
            let sunk = fadd(l2, h).max(-10.000_001);
            if sunk < 0.0 {
                self.pos = sub3(self.pos, scale3(n, sunk));
                self.ground_mode.height = fsub(self.ground_mode.height, sunk);
                if vn < 0.0 {
                    v = sub3(v, scale3(n, vn));
                    self.vel = add3(v, g);
                }
                let into = dot3(acc, n);
                if into < 0.0 {
                    acc = sub3(acc, scale3(n, into));
                }
            }
            // With `+0x308` 0, a board above the ground snapped down on to
            // it (`0x13DF30`): the place less the normal × the height.
            if !self.boosts.lets_go && self.ground_mode.height >= 0.0 {
                self.pos = sub3(self.pos, scale3(n, self.ground_mode.height));
                self.ground_mode.height = 0.0;
            }
            // Braking to a stop on gentle ground (`0x13DFE0`).
            let slow = dot3(v, v);
            // The drop's first height, before the move (`0x13DFBC`).
            if !std::mem::take(&mut self.ground.board_normal_set) {
                self.ground.board_normal = n;
            }
            self.ground.board_normal_set = true;
            let before = dot3(self.pos, self.ground.board_normal);
            if 0.5 < w && slow < 250_026.64 && 0.8661 < n.z {
                v = scale3(v, if slow < 2.0 { 0.0 } else { 0.9 });
                self.vel = add3(g, v);
                acc = Vec3::ZERO;
            }
            let moved = self.vel;
            // The integration (`0x13E0AC`–`0x13E120`): the place by the
            // velocity, then the velocity by the acceleration.
            let after = add3(self.pos, scale3(moved, dt));
            self.ground_mode.drop = fsub(before, dot3(after, self.ground.board_normal));
            // With the `logic-rate` mod the move and the probe in pieces
            // (all but the last here; the forces, the turn and the states
            // the tick's), else the game's one ([`Tuning::ground_substeps`]).
            let pieces = t.ground_substeps(self.ticks);
            let jump_held = input.jump && !wobbling;
            let (moved, last) = if pieces > 1 { self.ground_pieces(world, acc, dt, pieces, (jump_held, wobbling), &mut ev) } else { (moved, dt) };
            let whole = add3(moved, scale3(acc, last));
            // Relative to the ground again from here.
            let v = sub3(whole, g);

            // The turn (`0x13E22C`–`0x13E70C`), from the velocity after the
            // step: the heading turns toward the travel, offset inside it by
            // the lean, by a grip that grows with speed and across the fall
            // line. Against the ground's forward as the last probe left it
            // (`+0x3A0`).
            let speed = vlen(v);
            if 0.000_01 < speed && !(input.jump && n.z <= 0.65) {
                let slip = dot3(scale3(cross3(v, ground_fwd), crate::fpu::vrecip(speed)), n);
                let slip = if -1.0 <= slip { slip.min(1.0) } else { -1.0 };
                let kmh = mul(speed, 0.036);
                let degrees = curve(&TURN_DEGREES.0, kmh);
                let light = mul(fsub(1.0, mul(l, l)), 0.4);
                let crouched = fadd(mul(self.smooth.crouch.value, 0.995_568_1), 1.0);
                let lean = mul(fadd(mul(su.turn, light), 1.1), l);
                let aim = mul(fdiv(mul(lean, mul(degrees, 0.017_453_294)), crouched), curve(&TURN_GAIN.0, kmh));
                let mut yaw = fadd(-crate::fpu::asin(slip), aim);
                if dot3(v, ground_fwd) < 0.0 {
                    yaw = -yaw;
                }
                // Across the fall line: n × (n × Z) normalised, or the
                // frame's forward on flat ground.
                let across = cross3(n, Vec3::Z);
                let len = vlen(across);
                let e = if 0.001 < len { cross3(n, scale3(across, crate::fpu::vrecip(len))) } else { self.heading };
                let rate = mul(mul(mul(su.grip_growth, mul(speed, 0.000_001)), speed), dt).min(1.0);
                let lined = fdiv(dot3(v, e).abs(), speed);
                let side = if yaw <= 0.0 { -l } else { l };
                let grip = turn_grip(t, su.grip, speed, lined, side, rate);
                // No grip during a ground spin.
                let grip = if self.ground_spin != 0.0 { 0.0 } else { grip };
                let (turn, most) = (mul(yaw, grip), mul(dt, 6.283_186));
                let least = mul(dt, -6.283_186);
                let turn = if least <= turn { turn.min(most) } else { least };
                let turn = self.spin_on(turn, v, n, dt);
                self.turn_frame(n, turn);
            } else {
                let turn = self.spin_on(0.0, v, n, dt);
                self.turn_frame(n, turn);
            }

            // No jump while wobbling.
            let input = &if wobbling { Input { jump: false, ..*input } } else { *input };
            // Crouching while held; let go, the ollie ([`Board::ollie`]).
            if input.jump {
                self.charge += dt;
            }
            self.vel = whole;
            // The move and the ground's probe; the body's walls come in the
            // post-step, after the tick's pose ([`Board::ground_post_step`]).
            let target = crate::fpu::add3(self.pos, crate::fpu::scale3(moved, last));
            if self.grounded {
                if !self.probe(world, target, v, super::ground::bounce_for(pieces)) {
                    self.leave_ground(input.jump, wobbling, &mut ev);
                } else if !std::mem::take(&mut self.ground_mode.held_on) {
                    ev.surface_crash = self.ground.surface == 0x12;
                    ev.reset_ground = self.ground.flags & 2 != 0;
                    // Step 13, in contact: the hit within 5 cm of the probe
                    // point across the new normal.
                    if self.ground.probe_lateral < 5.0 {
                        self.align_up(su.align_rate);
                    }
                    // (A rail ridden on to is caught in the next state
                    // step: [`Board::state_catch`].)
                }
                // The step ends with `rider_sync_frame` (`0x13F11C`), on or
                // off the ground: the rotation normalised again.
                self.sync_frame(self.frame_quat());
            } else {
                self.pos = target;
            }
        } else {
            let old_air_time = self.air_time;
            self.air_time = crate::fpu::add(self.air_time, dt);
            self.charge = 0.0;
            // The `coyote-time` mod's buffer notes a jump let go in the air
            // (the crouch's own release, below, notes its own).
            if !self.states.crouch_air {
                self.coyote_air_input(input.jump);
            }
            if self.finish.is_some() {
                self.smooth.lean.coast();
                self.smooth.crouch.step();
                self.smooth.brake.step();
            } else if self.fall.falling && self.fall.wait == 2 {
                // The riding state's hand-over to the fall: no aims, the
                // smoothed values on toward their last ones. The fall's
                // entry (`0x12F620`) takes (lean, crouch)'s direction and
                // size for its lead.
                ev.falling = true;
                self.fall.wait = 1;
                let (x, y) = (self.smooth.lean.value, self.smooth.crouch.value);
                self.fall.lead = Some((fall_angle(x, y), x.abs().max(y)));
                self.smooth.lean.coast();
                self.smooth.crouch.step();
                self.smooth.brake.step();
            } else if self.fall.falling && self.states.attacking {
                // A punch or block playing, the fall state does nothing
                // more (`rider_attack` returned 1): no aims, no end; the
                // smoothed values on toward their last ones.
                ev.falling = true;
                self.fall.wait = 0;
                self.smooth.lean.coast();
                self.smooth.crouch.step();
                self.smooth.brake.step();
            } else if self.fall.falling {
                // The fall state (`state_fall`): the lean, its anim blend,
                // the crouch and the brake ease to 0 at 0.05 a tick (the
                // stick's direction from the start holds them only with a
                // grab combination held, not ported); then, the grab
                // capture over, the air state with its idle.
                ev.falling = true;
                self.fall.wait = 0;
                // Its end is checked before `rider_smooth_values` steps the
                // values after the state: on the last step's values.
                let eased = self.smooth.lean.value == 0.0 && self.smooth.crouch.value == 0.0 && self.smooth.brake.value == 0.0 && !self.fall.grab.0;
                // The stick leads the lean (`CruiseTurn`) and the crouch
                // (`CruiseCrouch`, 1 with `Handplant` held) while it keeps
                // within 90° of the entry's direction and past its size less
                // 0.5, and a grab taken at the first step stays held (none
                // taken, −1, is the capture's "not yet" too, and never ends
                // the lead); otherwise, and from then on, both aim at 0.
                if !self.fall.grab.0 && self.fall.grab.1.is_some_and(|g| g >= 0) {
                    self.fall.lead = None;
                }
                let (x, y) = (input.steer, if input.plant { 1.0 } else { input.tuck });
                let turn = |d: f32| d - (d * 0.159_154_94 + 0.5).floor() * std::f32::consts::TAU;
                let led = self.fall.lead.is_some_and(|(d, size)| (size - 0.5).max(0.0) < x.abs().max(y) && turn(fall_angle(x, y) - d).abs() <= 1.570_796_5);
                let (x, y) = if led { (x, y) } else { (0.0, 0.0) };
                if !led {
                    self.fall.lead = None;
                }
                // 0.05 a step, the aim's rate kept (the air state after it
                // coasts on toward the aim at it); the anim lean follows the
                // lean as it was.
                let step = 3.0 * dt;
                let was = self.smooth.lean.value;
                (self.smooth.lean.target, self.smooth.lean.rate) = (x, step);
                self.smooth.lean.value = crate::lean::approach(self.smooth.lean.value, x, step);
                (self.smooth.lean.anim_target, self.smooth.lean.anim_rate) = (was, step);
                self.smooth.lean.anim = crate::lean::approach(self.smooth.lean.anim, was, step);
                self.smooth.crouch.aim(y, step);
                self.smooth.brake.aim(0.0, step);
                self.smooth.crouch.step();
                self.smooth.brake.step();
                if eased {
                    self.fall.falling = false;
                    ev.fall_ended = true;
                }
            } else if self.states.crouch_air {
                // The crouch state in the air (`state_crouch_input`): held,
                // the crouch aimed at 1 with no brake and the lean at its own
                // field within ±0.5; let go, the takeoff into the air state
                // with the prewind, the lean and crouch aimed at 0, no kick.
                ev.crouching = true;
                if input.jump {
                    let turn = input.stick().clamp(-1.0, 1.0);
                    self.smooth.lean.ride(turn, crate::fpu::vlen(self.vel), true, crate::lean::AnimAim::Rest, self.ground.surface);
                    self.aim_crouch(1.0, 0.0, false);
                } else {
                    self.states.crouch_air = false;
                    ev.crouching = false;
                    ev.jumped = true;
                    // The `coyote-time` mod's late ollie (none without it).
                    let charge = self.smooth.crouch.value;
                    self.coyote_late_ollie(charge);
                    self.smooth.lean.release(self.ground.surface);
                    self.aim_crouch(0.0, 0.0, false);
                    self.smooth.lean.coast();
                }
                self.smooth.crouch.step();
                self.smooth.brake.step();
            } else if self.anim.wobble.is_some() {
                // Wobbling in the air (`state_wobble`, physics mode 1): the
                // lean and the crouch aimed at 0 (`rider_aim_lean(0)`,
                // `rider_aim_crouch(0, 0)`), the anim lean at 0 at
                // 0.033333335; then the values move.
                self.smooth.lean.release(self.ground.surface);
                self.aim_crouch(0.0, 0.0, false);
                (self.smooth.lean.anim_target, self.smooth.lean.anim_rate) = (0.0, 0.033_333_335);
                self.smooth.lean.coast();
                self.smooth.crouch.step();
                self.smooth.brake.step();
            } else {
                // The air state aims nothing: the lean, crouch and brake
                // move on toward their last aims (a jump's: 0).
                self.smooth.lean.coast();
                self.smooth.crouch.step();
                self.smooth.brake.step();
            }
            self.anim.skate = None;
            if self.reset_if_stuck() {
                self.air_time = old_air_time;
                ev.respawn = true;
                return ev;
            }
            self.air_physics(world, t, dt);
        }
        // The turn round plays on, once, on the snow (riding or crouching),
        // at the controller's rate it started at.
        if let Some(t) = self.anim.turning {
            let t = crate::fpu::add(t, crate::fpu::mul(self.anim.rate, dt));
            self.anim.turning = (self.grounded && self.rail.is_none() && self.crash.is_none() && self.press == 0 && t < FINISH_TURN_TIME).then_some(t);
        }
        if self.grounded {
            self.air_time = 0.0;
            self.ground_time = crate::fpu::add(self.ground_time, dt);
            self.landing.at = None;
            (self.fall.falling, self.states.crouch_air, self.fall.wait) = (false, false, 0);
        } else {
            self.ground_time = 0.0;
        }
        if (ev.launched || ev.crouching && self.air_time == 0.0) && !ev.jumped && !self.grounded {
            self.predict();
        }
        // The port's own bound on any speed off the air's flight (which
        // holds its own in `air_substep`, its `div.s` free to leave a float
        // over), measured as the VU0 does.
        let speed = crate::fpu::vlen(self.vel);
        if t.speed_cap < speed && self.physics_mode() != crate::board::Mode::Air {
            self.vel = crate::fpu::scale3(self.vel, crate::fpu::fdiv(t.speed_cap, speed));
        }
        self.states.jump_held = input.jump;
        ev
    }

    /// Off the ground at the probe: the ground post-step's
    /// `rider_ollie(−1)`, and the state the air goes on in (`jump`, the
    /// jump held, not while wobbling).
    fn leave_ground(&mut self, jump: bool, wobbling: bool, ev: &mut Events) {
        self.grounded = false;
        self.rider_ollie(-1.0);
        if jump && self.press == 0 {
            // Crouching, the crouch state goes on in the air (the
            // `coyote-time` mod notes the frame).
            self.states.crouch_air = true;
            self.coyote_note_leave();
            ev.crouching = true;
        } else if wobbling {
            // Wobbling, the wobble goes on in the air (`state_wobble` in
            // physics mode 1) until its anim ends, then the fall.
            ev.launched = true;
        } else {
            // Off the snow mid-press, the air state (`press_air`), not the
            // fall.
            self.fall.falling = self.press == 0;
            self.fall.wait = 2;
            ev.launched = true;
        }
    }

    /// The `logic-rate` mod's pieces of the riding state's move
    /// ([`Tuning::ground_substeps`]): all but the last of `pieces` equal
    /// parts of `dt`, each the place by the velocity, the velocity by the
    /// tick's acceleration `acc` and the ground's probe from there (its
    /// bounce shared out, [`super::ground::bounce_for`]; its contact's
    /// alignment and events left to the tick's last probe). Off the ground
    /// in one, the air's entry there and the rest of `dt` left to fly.
    /// The velocity and time the last piece moves by.
    fn ground_pieces(&mut self, world: &CollisionWorld, acc: Vec3, dt: f32, pieces: u32, (jump, wobbling): (bool, bool), ev: &mut Events) -> (Vec3, f32) {
        use crate::fpu::{add3, mul, scale3, sub3};
        let h = dt / pieces as f32;
        let bounce = super::ground::bounce_for(pieces);
        for k in 1..pieces {
            let moved = self.vel;
            let target = add3(self.pos, scale3(moved, h));
            let whole = add3(moved, scale3(acc, h));
            self.vel = whole;
            if !self.probe(world, target, sub3(whole, self.ground.vel), bounce) {
                self.leave_ground(jump, wobbling, ev);
                return (self.vel, mul(h, (pieces - k) as f32));
            }
            self.ground_mode.held_on = false;
        }
        (self.vel, h)
    }

    /// The ollie (`state_crouch_input` letting the jump go, or a press's
    /// ollie out, `press_ollie`), in the state step before the physics:
    /// `rider_ollie` with the crouch as it stands (a full one out of a
    /// press): the kick along the normal tipped forward, the speed held to
    /// the cap, the penalty for jumping soon after touching down; then, from
    /// the crouch, the lean and the crouch aimed at 0 once (the air leaves
    /// those aims be); the air's physics mode, the landing predicted.
    pub(super) fn ollie(&mut self) {
        let crouch = if self.press != 0 { 1.0 } else { self.smooth.crouch.value };
        self.rider_ollie(crouch);
        if self.press == 0 {
            self.smooth.lean.release(self.ground.surface);
            self.aim_crouch(0.0, 0.0, false);
        }
        (self.charge, self.grounded) = (0.0, false);
        self.anim.left_in_state = true;
        // The air's mode, set in the state step: `ground_leave` aims the
        // pitch and the board's alignment at 0, at 0.050000004 a tick
        // (gp−0x6FA8), before this tick's smoothing.
        self.smooth.pitch.aim(0.0, 0.050_000_004);
        self.smooth.align.aim(0.0, 0.050_000_004);
        self.predict();
    }

    /// `rider_ollie` (`0x114298`) with the crouch as it stands, or −1 for a
    /// fall off the ground or a rail. The kick: crouch² × the speed factor
    /// within 361.2–708.4 cm/s, a fall's 0.163 cm/s (and the step it left
    /// the ground −1, so the next landing costs nothing). On a rail it goes
    /// along the rider's up; otherwise along normalize(n + 0.2 × forward),
    /// but on ground steeper than 50° when moving up it with the board
    /// pointing up it: there, by how steep (to 70°) and how far the board
    /// points up, up to 0.95 of the velocity turns along the slope and half
    /// the kick goes along a blend toward the board's forward. Then, on
    /// ground flatter than about 69°, a kick that slowed the ride across
    /// gives some of that back by the speed against the cap (none below
    /// half of it, all of it from 0.7); the launch direction (the normal
    /// made level, X when flat); off a near-vertical wall the velocity into
    /// it goes, the rider moves 4 cm out and slows to 0.8 (not on material
    /// flag 0x20); the speed is held to the cap; a jump keeps the share of
    /// its velocity for how soon after touching down it comes, but in
    /// world sections 11–13; and `+0x5A4`, the camera's kick: the velocity
    /// along the normal by how square it runs to it.
    pub(super) fn rider_ollie(&mut self, crouch: f32) {
        // In the game's arithmetic, op by op (`0x114298`–`0x114C88`): the
        // EE's `mul.s`/`add.s`/`div.s` ([`crate::fpu::fadd`] …), the VU0's
        // vectors ([`crate::fpu::add3`] …, `vrsqrt` normalising).
        use crate::fpu::{add3, cos, cross3, dot3, fadd, fdiv, fsub, mul, scale3, sin, sub3, vlen, vrecip, vrsqrt};
        let unit = |v: Vec3| scale3(v, vrsqrt(dot3(v, v)));
        self.outbox.ollies = self.outbox.ollies.saturating_add(1);
        let n = self.normal;
        let v0 = self.vel;
        let speed = vlen(v0);
        let kick = if crouch < 0.0 {
            self.ground_mode.left_ground = -1;
            0.163_398_34
        } else {
            self.ollie_kick_at(crouch, speed)
        };
        let (cos_50, cos_70) = (cos(0.872_664_7), cos(1.221_730_6));
        if self.rail.is_some() {
            self.vel = add3(self.vel, scale3(self.up, kick));
        } else {
            let gfwd = self.ground.fwd;
            let span = fdiv(1.0, fsub(cos_70, cos_50));
            let dir = unit(add3(n, scale3(gfwd, 0.2)));
            let steep = mul(fsub(n.z, cos_50), span);
            if gfwd.z < 0.0 || steep < 0.0 || self.vel.z < 0.0 {
                self.vel = add3(self.vel, scale3(dir, kick));
            } else {
                // Up a slope steeper than 50°: part of the velocity turned
                // up the slope's line, by how far the ground's forward
                // climbs (0–20°), at most 0.95.
                let level = unit(Vec3::new(n.x, n.y, 0.0));
                let along = unit(sub3(gfwd, scale3(level, dot3(gfwd, level))));
                let turned = unit(sub3(self.vel, scale3(level, dot3(self.vel, level))));
                let s0 = sin(0.0);
                let s20 = sin(0.349_065_9);
                let share = mul(mul(steep, fsub(along.z, s0)), fdiv(1.0, fsub(s20, s0)));
                let share = if 0.0 <= share { share.min(0.95) } else { 0.0 };
                let keep = fsub(1.0, share);
                let up = unit(add3(scale3(dir, keep), scale3(along, share)));
                let kept = add3(scale3(self.vel, keep), scale3(turned, mul(share, speed)));
                self.vel = add3(kept, scale3(scale3(up, kick), 0.5));
            }
        }
        // Gentler than 70° (+ 0.02): what the kick took against the
        // velocity across the ground given back by how near the speed is to
        // the cap (none at half of it, all of it from 0.7 of it).
        if fadd(cos_70, 0.02) < n.z {
            let d = sub3(self.vel, v0);
            let (was, across) = (Vec3::new(v0.x, v0.y, 0.0), Vec3::new(d.x, d.y, 0.0));
            if dot3(was, across) < 0.0 {
                let (lo, hi) = (mul(self.boosts.cap, 0.5), mul(self.boosts.cap, 0.7));
                let back = if lo <= speed {
                    if speed <= hi { fdiv(fsub(speed, lo), fsub(hi, lo)) } else { 1.0 }
                } else {
                    0.0
                };
                self.vel = sub3(self.vel, scale3(across, back));
            }
        }
        // The launch direction and the wall test take the normal before the
        // last probe (`+0x380`).
        let old = self.ground.prev_normal;
        let level = Vec3::new(old.x, old.y, 0.0);
        self.launch = if 0.0 < level.x.abs() || 0.0 < level.y.abs() { scale3(level, vrecip(vlen(level))) } else { Vec3::X };
        if old.z < 0.05 && -0.05 < old.z {
            let l = self.launch;
            self.vel = sub3(self.vel, scale3(l, fdiv(dot3(self.vel, l), dot3(l, l))));
            self.pos = add3(self.pos, scale3(l, 4.0));
            if self.ground.flags & 0x20 == 0 {
                self.vel = scale3(self.vel, 0.799_975_6);
            }
        }
        let s = vlen(self.vel);
        if self.boosts.cap < s {
            self.vel = scale3(self.vel, fdiv(self.boosts.cap, s));
        }
        if 0.0 <= crouch && !(11..=13).contains(&self.ground.section) {
            self.vel = scale3(self.vel, ollie_keep(mul((self.ticks - self.ground_mode.touched) as f32, 0.016_666_668)));
        }
        // The kick's part along the ground (`+0x5A4`): the velocity along the
        // normal × |(Z × v)̂ × n|.
        let side = cross3(Vec3::Z, self.vel);
        let len = vlen(side);
        self.kick = if 0.0 < len {
            let side = scale3(side, fdiv(1.0, len));
            mul(dot3(self.vel, n), vlen(cross3(side, n)))
        } else {
            0.0
        };
    }

    /// The ollie's kick (`rider_ollie`, `0x114298`): crouch² × a factor
    /// growing with speed up to 35 km/h, within [361.2, 708.4] cm/s, in
    /// the EE's arithmetic.
    pub(super) fn ollie_kick_at(&self, c: f32, speed: f32) -> f32 {
        use crate::fpu::{fadd, mul};
        let factor = if speed < 972.180_85 { fadd(mul(speed, 0.357_146_68), 361.203_13) } else { 708.414_25 };
        let k = mul(mul(c, c), factor);
        if 361.203_13 <= k { k.min(708.414_25) } else { 361.203_13 }
    }

    /// [`Board::aim_crouch`], then both values step (`rider_smooth_values`).
    pub(super) fn aim_crouch_and_brake(&mut self, crouch: f32, brake: f32, backward: bool) {
        self.aim_crouch(crouch, brake, backward);
        self.smooth.crouch.step();
        self.smooth.brake.step();
    }

    /// `rider_aim_crouch` (`0x113F88`): aims the crouch at `crouch` and the
    /// brake at `brake`, each cancelling the other. No brake while crouching
    /// or riding backwards.
    pub(super) fn aim_crouch(&mut self, crouch: f32, brake: f32, backward: bool) {
        self.aim_crouch_at(crouch, brake, backward, self.smooth.lean.value);
    }

    /// [`Board::aim_crouch`] with the lean it reads (`+0x1F0`).
    pub(super) fn aim_crouch_at(&mut self, crouch: f32, brake: f32, backward: bool, lean: f32) {
        if crouch > 0.0 && self.smooth.brake.value != 0.0 {
            self.smooth.brake.aim(0.0, 0.041662414);
        } else if brake > 0.0 && self.smooth.crouch.value != 0.0 {
            self.smooth.crouch.aim(0.0, 0.10000183);
        } else {
            // In the EE's arithmetic (`0x11400C`–`0x11412C`).
            use crate::fpu::{fsub, mul};
            self.smooth.crouch.aim(crouch, super::coyote::crouch_rate(crouch, self.smooth.crouch.value));
            let brake = if self.smooth.crouch.value > 0.0 || backward { 0.0 } else { brake };
            // Negative when braking starts while leaning left, and stays so.
            let w = self.smooth.brake.value;
            let positive = (w.abs() > 0.1 || lean >= 0.0) && (w >= -0.1 || lean >= 0.1);
            let brake = if positive { brake } else { -brake };
            let gap = fsub(brake, w).abs();
            self.smooth.brake.aim(brake, mul(if 0.1 <= gap { gap.min(1.0) } else { 0.1 }, 0.041662414));
        }
    }

    /// Whether a landing's anim plays (category 10, on the ground: clip 151
    /// for 25 frames, the others 30), which keeps the skate and the
    /// flourish from starting and the anim lean at 0.
    pub fn landing_plays(&self) -> bool {
        self.anim.landing_clip.is_some_and(|clip| {
            let length = crate::anim::landing_length(clip);
            self.grounded && self.anim.landing_anim.map_or(self.ground_time < length, |t| t.is_some_and(|t| t < length))
        })
    }

    /// Whether this step's state boosts (`rider_boost` given the button):
    /// riding, pressing, crouching for a jump (off the ground too) and
    /// grinding, and wobbling; the air, the fall, a crash, the gate, a
    /// reset, a stall and the finish call it with nothing held.
    pub fn boosting(&self) -> bool {
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        free && !self.fall.falling && (self.grounded || self.states.crouch_air || self.rail.is_some() || self.press != 0)
    }

    /// This step's state is the riding state's hand-over to the fall
    /// (`0x131CC0`, early in `state_ride_input`, which then returns before
    /// `rider_boost`): the boost is left as it stands, no meter taken.
    pub fn handing_to_fall(&self) -> bool {
        self.fall.falling && self.fall.wait == 2 && !self.grounded && self.finish.is_none()
    }

    /// The riding/crouch states' first check (`rider_check_finished`, 0x116378),
    /// before attacks, reactions, jumps and new aims. A punch does not
    /// postpone the handover. State 7 (ordinary grinding) has no finish check.
    pub fn finish_pending(&self) -> bool {
        self.finished && self.finish.is_none()
            && (if self.rail.is_some() { self.press != 0 || self.states.jump_held }
                else { self.grounded || self.press != 0 || self.states.crouch_air || self.fall.falling && self.fall.wait == 2 })
            && self.crash.is_none() && self.gate.is_none() && self.reset.is_none()
            && self.stall.is_none() && self.anim.wobble.is_none() && !self.states.got_up
    }

    /// Whether this step's state looks round at the other riders
    /// (`0x115D48`, [`crate::glance`]): riding (`state_ride_input`),
    /// pressing (`state_press`) or grinding (`state_grind`, `0x131D30`). On
    /// a rail neither the crouch (state 2: the jump held, or pressed, which
    /// `rider_rail_jump` hands over to it before the glances) nor the
    /// wobble (state 3) looks round.
    pub fn glances(&self, input: &Input) -> bool {
        if self.finish_pending() {
            return false;
        }
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        // The crouch's step letting the jump go (the ollie off the rail)
        // is still the crouch state's: no glances (Peak 1 at 1754).
        let grinding = (self.rail.is_some() || self.grind_waiting()) && !input.jump && !self.states.rail_crouch && self.anim.wobble.is_none();
        free && (grinding || (self.rail.is_none() && self.grounded && self.press != 0)) || self.riding(input)
    }

    /// Let go by the rail with the grind state still waiting on a rail
    /// spin's marker 0 (`0x132770` returns 0): this step the grind state
    /// goes on past its leave to its jump, Uber check, boost, balance,
    /// reaction and glances (`state_grind`), as on the rail.
    pub fn grind_waiting(&self) -> bool {
        self.rail.is_none() && !self.grounded && !self.states.crouch_air && !self.fall.falling
            && self.rails.off.is_some_and(|(_, spin)| spin.is_some_and(|(anim, t)| t < f32::from(crate::trick::RAIL_SPIN_FRAMES[usize::from(anim - 0x31)].1) / 30.0))
    }

    /// Whether the rider is in the riding state now, as a step's parts
    /// change it: leaving it for any but the fall (`state_ride_leave`,
    /// `0x131C30`), or the fall for any but riding (`0x12FB68`), lets a held
    /// punch or block go (its hold stopped over 0.1 s, it at rate 1 again).
    pub fn leave_riding(&mut self, riding: bool) {
        if (self.states.riding_state || self.states.fall_state) && !riding && !self.fall.falling
            && let Some(f) = self.fight.as_mut().filter(|f| f.on_layer())
        {
            f.let_go();
        }
        (self.states.riding_state, self.states.fall_state) = (riding, self.fall.falling);
    }

    /// Whether this step is the riding state's (state 0): on the ground,
    /// not pressing, wobbling, on a rail, nor letting the jump go into a
    /// crouch or crouching for one.
    /// The jump of the riding, press and grind states (`rider_rail_jump`,
    /// `0x1162C8`, states 0, 1 and 7) for a pad with `JumpPressed`: it
    /// hands over to the crouch (state 2) on the press, or on `JumpHeld`
    /// only while `Rider+0x360` is 0 (each of the three states' entry
    /// clears it; the call sets it to 1 on every step it doesn't hand
    /// over). A jump held on without either hands nothing over: the state
    /// goes on, and its let-go jumps nothing; so it is taken off, the
    /// riding state's crouch still aimed at 1 and its brake at 0 by it (a
    /// full tuck, no brake). The
    /// Uber grind (`uber`, state 12) doesn't call it.
    pub fn rider_rail_jump(&mut self, input: Input, uber: bool) -> Input {
        self.states.jump_handed = false;
        let Some(pressed) = input.jump_pressed else { return input };
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none() && self.anim.wobble.is_none() && !uber;
        // The state stepping: the press (on the snow or a rail) or the
        // grind, neither crouching already (the jump held into it).
        let state = if !free || self.states.jump_held || self.states.crouch_air || !self.grounded && self.rail.is_none() {
            0
        } else if self.press != 0 {
            1
        } else if self.rail.is_some() {
            7
        } else {
            0
        };
        if state != 0 {
            let first = self.states.jump_latch != state;
            let hands_over = input.jump && (pressed || first);
            self.states.jump_latch = if hands_over { 0 } else { state };
            self.states.jump_handed = hands_over;
            return if input.jump && !hands_over { Input { jump: false, ..input } } else { input };
        }
        self.states.jump_latch = 0;
        let first = !self.states.snow_last && !self.states.crouch_air;
        let riding = self.riding(&Input { jump: false, ..input }) && !self.states.crouch_air;
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        let rides = free && self.rail.is_none() && self.grounded && self.press == 0 && self.anim.wobble.is_none() && !self.states.crouch_air && !self.states.got_up;
        self.states.jump_handed = rides && input.jump && (pressed || first);
        // Held on into the riding state, the jump still aims its crouch at 1
        // with no brake: `state_ride_input` (`0x131620`), once
        // `rider_rail_jump` hasn't handed over, takes `JumpHeld` (bit 15) as
        // the crouch 1 and the brake 0 (the free ride's trace
        // `fr2ev-a-free.csv`, ticks 204–206: the crouch's aim 1 in state 0,
        // the button held since before the trace). A full tuck and no
        // brake carry it.
        if riding && input.jump && !pressed && !first { Input { jump: false, tuck: 1.0, brake: 0.0, ..input } } else { input }
    }

    /// This step's `rider_rail_jump` handed over to the crouch.
    pub fn jump_handed(&self) -> bool {
        self.states.jump_handed
    }

    pub fn riding(&self, input: &Input) -> bool {
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        free && self.rail.is_none() && self.grounded && self.press == 0 && self.anim.wobble.is_none() && !input.jump && !self.states.jump_held
    }

    /// Whether this step's riding state tosses the flourish's coin
    /// (`state_ride_input`, its anim part): riding on the ground, not
    /// pressing, wobbling or crouching for a jump, nor skating, landing or
    /// already flourishing, nor turning the stance round; no brake, not
    /// about to skate (below 833.3 cm/s with the tuck or the stick past
    /// 0.2), off surface 4; and the anim lean past 0.6 with the board's side
    /// steeper than 0.7 (carving hard across a steep slope). On heads (the
    /// draw's low bit clear) the flourish plays ([`Board::flourish_by`]).
    pub fn flourish_toss(&self, input: &Input) -> bool {
        if self.finish_pending() {
            return false;
        }
        let riding = self.grounded && self.rail.is_none() && self.crash.is_none() && self.press == 0 && self.anim.wobble.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        if !riding || input.jump || self.states.jump_held || self.anim.skate.is_some() || self.landing_plays() || self.anim.flourish.is_some() || self.anim.turning.is_some() || self.smooth.brake.value != 0.0 {
            return false;
        }
        let n = self.normal;
        let fwd = flatten(self.heading, n).or_else(|| flatten(self.vel, n)).unwrap_or(self.heading);
        if self.ground_spin == 0.0 && self.vel.dot(fwd) <= -111.111115 {
            return false;
        }
        let speed = self.vel.length();
        let steer = if self.states.attacking { input.steer.clamp(-0.5, 0.5) } else { input.steer };
        if speed < 833.3334 && (input.tuck > 0.0 || steer.abs() > 0.2) {
            return false;
        }
        self.ground.surface != 4 && self.smooth.lean.anim.abs() > 0.6 && n.cross(fwd).normalize_or_zero().z.abs() > 0.7
    }

    /// The flourish started by the coin (anim 0x11 for an anim lean to the
    /// right, the stance flag turning it round, else 0x10).
    pub fn flourish_by(&mut self) {
        let lean = if self.stance() { -self.smooth.lean.anim } else { self.smooth.lean.anim };
        self.anim.flourish = Some((if lean < 0.0 { 0x10 } else { 0x11 }, 0.0));
    }
}

/// The riding turn's grip (`0x13E2B4`–`0x13E4E8`, step 9 of
/// `docs/code/physics.md`): `rate` (the growth with speed) × q, where
/// q = min(1, floor + max(0, min(1, speed / 555.56) × (0.5 − `lined`) × 2·gain))
/// grows from the floor straight down the fall line (`lined` = 1) to 1 across
/// it, or × 0.9·`side` when the lean turns the same way (`side`, the lean
/// signed by the turn) and that is more. `grip` is the surface's (gain,
/// floor). The floor and the 0.9 come through `t` (the game's by default;
/// the `carve` mod sets them), the lean's grip held to 1 above 0.9.
pub fn turn_grip(t: &Tuning, grip: [f32; 2], speed: f32, lined: f32, side: f32, rate: f32) -> f32 {
    use crate::fpu::{fadd, fdiv, fsub, mul};
    let q = mul(mul(fdiv(speed, 555.555_54).min(1.0), fsub(0.5, lined)), fadd(grip[0], grip[0])).max(0.0);
    let q = fadd(t.turn_grip_floor.unwrap_or(grip[1]), q).min(1.0);
    let bite = mul(side, t.turn_lean_bite);
    if q <= bite {
        if 1.0 < bite { rate } else { mul(mul(rate, t.turn_lean_bite), side) }
    } else {
        mul(rate, q)
    }
}
