//! The board: one rider's movement, stepped at a fixed rate. Game space:
//! centimetres, cm/s, Z up.
//!
//! On the ground the forces and the turn are the game's own, transcribed from
//! its ground step (`docs/code/physics.md`, `ride_ground_step`), with its
//! surface records and curves (`crate::surface`): gravity, the edge (the
//! ground's push tilted by the lean), the side grip, the forward friction, the
//! crouch's push, the speed cap, and the heading turning toward the velocity
//! offset by the lean. In the air the flight is the game's (`air_substep`).
//! The rest is the port's own, measured in PCSX2 where `docs/tuning/board.md`
//! says so and guessed elsewhere: following the ground (the game floats the
//! board on a spring instead), landing, walls, the ollie, the start, boost and
//! rails. The board lands on anything not too steep, and a sphere around the
//! rider's body keeps it out of walls. Falling on to a rail (`crate::rail`)
//! catches it: the board grinds along it under the slope pull, leaves at its
//! end, and ollies off it. A crash (`crate::crash`) takes the board over
//! until the rider is up again: the game's tumble physics (mode 2).

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{Mat3, Quat, Vec3, Vec4};

use crate::collide::{CollisionWorld, Contact, Hit};
use crate::crash::{Crash, Outcome, Under};
use crate::lean::{Lean, Smoothed};
use crate::rail::RailHit;
use crate::stats::Stats;
use crate::surface::{self, EDGE_HIGH, EDGE_LOW, SIDE_GRIP, TURN_DEGREES, TURN_GAIN};

/// The step the game crate uses too.
pub const DT: f32 = 1.0 / 60.0;

/// How the rider moves (its physics mode, `rider_physics_mode`), as the
/// camera reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Ground,
    Air,
    Tumble,
    Frozen,
    Rail,
    Arc,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    /// Gravity in the air while rising and while falling (cm/s²).
    pub gravity_rise: f32,
    pub gravity_fall: f32,
    /// Horizontal drag in the air (1/s): the velocity loses this share per second.
    pub air_drag: f32,
    /// No speed past this, anywhere (cm/s); the speed cap in the air.
    pub speed_cap: f32,
    /// How far below the end of an air step a landing still finds the
    /// ground (cm).
    pub stick: f32,
    /// Surfaces with a normal Z below this can't be landed on: they are walls.
    pub land_min_nz: f32,
    /// The rider's body for walls: a sphere this big, centred this high above the board (cm).
    pub body_radius: f32,
    pub body_height: f32,
}

impl Default for Tuning {
    /// The game's where its code gives them (`docs/code/physics.md`), measured
    /// in PCSX2 where `docs/tuning/board.md` says so, guesses elsewhere.
    fn default() -> Self {
        Tuning {
            // `air_substep`: 14.1667 and 31.6667 cm/s per 60 Hz step (measured 852 and 1,902),
            // and 1/300 of the horizontal velocity per step.
            gravity_rise: 850.0,
            gravity_fall: 1900.0,
            air_drag: 0.2,
            speed_cap: 3333.3335,
            // The stick alone doesn't spin the board in the air; spins come with tricks.
            stick: 3.0,
            land_min_nz: 0.35,
            body_radius: 35.0,
            body_height: 90.0,
            // Rails: guesses.
        }
    }
}

/// An analogue control as the states read it: every controller writes it
/// into a 6-bit field of the pad words as (int)(v × 31), cut toward zero
/// (the player's `player_make_input`, `0x127998`; the AI's alike, as
/// `ai_strategy_cruise`), and the states take the field × 1/31 in the EE's
/// arithmetic ([`crate::fpu::pad_field`]).
pub fn pad_field(v: f32) -> f32 {
    crate::fpu::pad_field(v)
}


/// The direction of a (lean, crouch) pair as `state_fall` takes it:
/// atan(crouch / lean) turned into the quadrant, ±π/2 along the crouch,
/// 0 for none.
fn fall_angle(x: f32, y: f32) -> f32 {
    crate::fpu::atan2(y, x)
}

/// One step's controls. `steer` and `tuck`/`brake` are analogue.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    /// −1 (left) to 1 (right). The stick: it doesn't spin in the air (spins
    /// come from the D-pad, `crate::trick`).
    pub steer: f32,
    /// 0 to 1: the riding crouch (the game's tuck, an analogue field of the
    /// pad the AI sets; the player's control for it is unknown).
    pub tuck: f32,
    /// 0 to 1.
    pub brake: f32,
    /// Held to crouch, released to ollie.
    pub jump: bool,
    /// `JumpPressed`, the pad's debounced press (no edge within 3 ticks
    /// of the last, `inputpad_update`), which the riding state hands over
    /// to the crouch on ([`Board::rider_rail_jump`]); none where the
    /// controls give no such edge (the AI writes the press with the jump
    /// held, `0xC000`, and the tools), which crouch on the jump's own rise.
    pub jump_pressed: Option<bool>,
    /// The left stick's x without the D-pad: `PrewindTurn`, the lean while
    /// crouching for an ollie (the D-pad prewinds then), and with the same
    /// binding `RailBalance` and `HandplantBalance` (the D-pad spins on a
    /// rail); none, the steer (the AI writes its crouching steer and its
    /// balance there). See [`Input::stick`].
    pub charge_turn: Option<f32>,
    /// Held to boost.
    pub boost: bool,
    /// `WipeoutRecover` (Square pressed: the pad's edge, which waits 3
    /// ticks after the last one, `inputpad_update`), the crash state's
    /// recover button (`state_crash`'s bit 13). Not the boost's own edge:
    /// tapped fast, the button's value comes on a tick or more before its
    /// press does (trace 14 at 8201, 9926).
    pub recover: bool,
    /// `Handplant` held (Circle): a stall on a spot ahead ([`crate::stall`]).
    pub plant: bool,
}

impl Input {
    /// The left stick's x (`PrewindTurn`, `RailBalance`,
    /// `HandplantBalance`), else the steer.
    pub fn stick(&self) -> f32 {
        self.charge_turn.unwrap_or(self.steer)
    }

    /// The analogue controls through the pad's fields ([`pad_field`]).
    pub fn pad_fields(self) -> Input {
        Input { steer: pad_field(self.steer), tuck: pad_field(self.tuck), brake: pad_field(self.brake), charge_turn: self.charge_turn.map(pad_field), ..self }
    }
}

/// The board flying off on its own (`Rider+0x150` set): its transform
/// (`+0x130`, `+0x140`: the board bone's place and rotation) and the
/// tumble object's velocity and spin (`+0x10`, `+0x20`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LostBoard {
    pub pos: Vec3,
    pub rot: Quat,
    pub vel: Vec3,
    pub spin: Vec3,
}

impl LostBoard {
    /// `phys_lost_board_fly` (`0x136F30`): on by the velocity, which then
    /// gains (−0.2 vx, −0.2 vy, −1,800) a second, held to 3,333 cm/s; the
    /// spin slows by half a second and turns the rotation (q += ½ ω ⊗ q dt,
    /// renormalised).
    ///
    /// In the game's arithmetic (`0x136F30`): `dt` the step × 0.016666668;
    /// the place and velocity by `vmulx`/`vadd`, the drag by `mul.s`, the
    /// cap by `vsqrt` and `div.s`; the spin × (1 − dt × 0.5); the rotation
    /// gains ((ω q.w) × 0.5 + (ω × q) × 0.5, (−0.5 ω.x q.x − 0.5 ω.y q.y) −
    /// 0.5 ω.z q.z) × dt lane by lane by `add.s`, then `vrsqrt`.
    fn fly(&mut self, dt: f32) {
        use crate::fpu::{add, add3, cross3, fadd, fdiv, fsub, mul, scale3, vlen, vrsqrt};
        self.pos = add3(self.pos, scale3(self.vel, dt));
        let drag = Vec3::new(mul(self.vel.x, -0.2), mul(self.vel.y, -0.2), -1800.0);
        self.vel = add3(self.vel, scale3(drag, dt));
        let s = vlen(self.vel);
        if 3333.3335 < s {
            self.vel = scale3(self.vel, fdiv(3333.3335, s));
        }
        self.spin = scale3(self.spin, fsub(1.0, mul(dt, 0.5)));
        let (w, q) = (self.spin, glam::Vec4::from(self.rot));
        let c = cross3(w, q.truncate());
        let lane = |k: usize| add(mul(mul(w[k], q.w), 0.5), mul(c[k], 0.5));
        let dw = add(add(mul(-0.5, mul(q.x, w.x)), mul(-0.5, mul(q.y, w.y))), mul(-0.5, mul(q.z, w.z)));
        let d = glam::Vec4::new(lane(0), lane(1), lane(2), dw);
        let r = glam::Vec4::new(fadd(q.x, mul(d.x, dt)), fadd(q.y, mul(d.y, dt)), fadd(q.z, mul(d.z, dt)), fadd(q.w, mul(d.w, dt)));
        let l = add(add(add(mul(r.x, r.x), mul(r.y, r.y)), mul(r.z, r.z)), mul(r.w, r.w));
        let k = vrsqrt(l);
        self.rot = Quat::from_xyzw(mul(r.x, k), mul(r.y, k), mul(r.z, k), mul(r.w, k));
    }

    /// `lost_board_spheres` (`0x137550`): four spheres along the board's X
    /// at 70, 30, −30 and −70 cm × the model's `size`, 20 cm each
    /// (`0x457E20`). Their box is the one the rider's visibility test takes
    /// for the board (`ssx3_fx::view`).
    pub fn spheres(&self, size: f32) -> [(Vec3, f32); 4] {
        let x = self.rot * Vec3::X * size;
        [70.0, 30.0, -30.0, -70.0].map(|d| (self.pos + x * d, 20.0))
    }
}

/// A snow puff the rider's code asks of its spray (`0x111AA0`, which hands
/// it to `fx_spray_request_puff` as not the spray's own landing test; the
/// effects' `ssx3_fx::spray::Spray::request_puff` takes it or not): its
/// strength (cm/s), place and normal (cm, game axes). The surface the game
/// passes too is kept by the spray (`+0x110`) and read by nothing.
///
/// Asked by `rider_crash` (`0x10EB30`, every crash, from its caller's
/// record: `+0x00` the place, `+0x20` the normal, `+0x30` the strength), by
/// `rider_land_tricks` (`0x10E910`: a clean touchdown, a landing on an
/// object, a rail caught from the air) and by the tumble's touchdowns
/// (`tumble_air_post` `0x1379D4`, `phys_tumble_ground` `0x138454`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PuffAsk {
    pub strength: f32,
    pub place: Vec3,
    pub normal: Vec3,
}

/// A hit `rider_hit_wall` judges: the speed into it, its normal, its point
/// and its height on the rider ([`Events::wall`] and the rest).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallHit {
    pub into: f32,
    pub normal: Vec3,
    pub point: Vec3,
    pub height: f32,
}

impl WallHit {
    /// As the step's events for the crash rules.
    pub fn events(&self) -> Events {
        Events { wall: Some(self.into), wall_normal: self.normal, wall_point: self.point, wall_height: self.height, ..Events::default() }
    }
}

/// What happened during a step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Events {
    pub jumped: bool,
    /// Left the ground without jumping (off a lip or crest).
    pub launched: bool,
    /// Touched down, with the speed into the ground (cm/s).
    pub landed: Option<f32>,
    /// The landing's puff, should it land clean (`rider_land_tricks`): at
    /// a touchdown the speed at it (`air_touchdown` `0x139D54`, before the
    /// surface takes its share) at the contact's point and normal; at a
    /// rail caught from the air the speed kept along the rail at the rail
    /// point, its normal the rail's direction (`rider_catch_rail`, its
    /// stack record's `+0x10`). A crash at the touchdown asks with the
    /// speed into the ground instead (`rider_crash`).
    pub landing_puff: Option<PuffAsk>,
    /// Caught a rail (from the snow or the air): the rail's surface, which
    /// `rider_catch_rail` hands the sound object (`+0x598C`, `0x106D0C`).
    pub rail_caught: Option<u16>,
    /// Hit a wall, with the speed into it (cm/s); the hardest hit's normal,
    /// its point, and its height on the rider's body above the feet (cm).
    pub wall: Option<f32>,
    pub wall_normal: Vec3,
    pub wall_point: Vec3,
    pub wall_height: f32,
    /// The hardest hit was on ground the board could land on (the game
    /// touches down on such a bank before the body meets it).
    pub wall_landable: bool,
    /// The contact's own `rider_hit_wall` calls, in their order: a rail
    /// it can't catch (`rider_rail_obstacle`) and a solid object's push
    /// (`rider_instance_push`), each judged on its own hit whatever the
    /// step's hardest (`wall`) is ([`crate::trick::Tricks::object_wall`]).
    pub wall_hits: [Option<WallHit>; 2],
    /// Come down on an object in the air and bounced off its top
    /// ([`crate::object::Push::Landed`]), at this speed (cm/s): the jump
    /// lands and a new one starts.
    pub object_landed: Option<f32>,
    /// That landing's puff (`rider_land_tricks` from `rider_instance_push`):
    /// that speed, at the hit's point and normal.
    pub object_puff: Option<PuffAsk>,
    /// A crash ended: the rider got up (or was sent back), recovered (by
    /// the button, or past the finish) if true.
    pub got_up: Option<bool>,
    /// The recover bonus (`rider_recover_bonus`, as a get-up or a reset
    /// starts, recovered: by the button or past the finish): the meter +
    /// 0.1 and its message.
    pub recover_bonus: bool,
    /// A crash ended lying still, or on a surface with no getting up, or
    /// the wall count passed 4.5 ([`Board::wall_count`]): back to the course
    /// (`0x116120`, kind 2).
    pub respawn: bool,
    /// Half way through a reset to the path (state 9): place the rider on
    /// its path now ([`Board::place_on_path`]); and the reset ended (the
    /// fall state from here).
    pub placing: bool,
    pub reset_over: bool,
    /// The finish state (10) began this step: the tricks bank the sequence.
    pub finishing: bool,
    /// A stall planted or ended (`crate::stall`), and whether the step was
    /// the stall state's (no air tricks, no touchdown).
    pub stall: Option<crate::stall::Event>,
    pub stalled: bool,
    /// The step was the fall state's (state 4: off the ground without a
    /// jump; no air tricks), or the riding state's hand-over to it, and the
    /// fall gave way to the air state (5) this step.
    pub falling: bool,
    pub fall_ended: bool,
    /// The step was the crouch state's off the ground (state 2 in the air:
    /// no air tricks, no touchdown's scoring).
    pub crouching: bool,
    /// `state_crouch_input` started the switch-round clip and returned
    /// before setting lean or prewind aims (`0x12ECA4`–`0x12ECD0`).
    pub crouch_switched: bool,
    /// On the snow on surface 0x12 (the ground post-step, `0x13F178`): a
    /// crash, anim 0x168.
    pub surface_crash: bool,
    /// On ground whose patch flags have bit 1 (the ground post-step, the
    /// touchdown, the tumble on the ground: `rider_reset_to_path(…, 1)`):
    /// back to the path, as a reset hull sends it.
    pub reset_ground: bool,
    /// The touchdown's ground was such a patch: the reset begun there
    /// (`air_touchdown`, `0x139DD8`), before the body's walls.
    pub reset_touchdown: bool,
    /// The instance part the contact took, for its impact sound
    /// ([`crate::object::contact`]).
    pub impact: Option<crate::object::Impact>,
}

impl Events {
    /// Takes `hit`'s wall when it is as hard as the step's hardest so far
    /// (what the sounds and the tools read; each hit's own crash rules
    /// take its record).
    pub fn keep_wall(&mut self, hit: &Events) {
        if let Some(into) = hit.wall
            && into >= self.wall.unwrap_or(0.0)
        {
            (self.wall, self.wall_normal, self.wall_point, self.wall_height, self.wall_landable) = (Some(into), hit.wall_normal, hit.wall_point, hit.wall_height, hit.wall_landable);
        }
    }

    /// Takes the state step's rail catch ([`Board::state_catch`]) into the
    /// step's events: the landing on to the rail, its puff and the rail's
    /// surface.
    pub fn take_catch(&mut self, caught: &Events) {
        if caught.rail_caught.is_some() {
            (self.landed, self.landing_puff, self.rail_caught) = (caught.landed, caught.landing_puff, caught.rail_caught);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    /// The point under the board's centre, on the ground while grounded.
    pub pos: Vec3,
    /// The rules' No Knockdowns (`0x5302D0` bit 5, which `rider_knock`
    /// reads; a copy of the race's global here, [`crate::rules`]).
    pub no_knockdowns: bool,
    /// The recover difficulty (`Rider+0xB20`: 1 as built, 2 with the
    /// bragging rights' fast recovery, `rider_apply_cheats`), which the
    /// crash's recover button reads.
    pub recover_difficulty: u8,
    pub vel: Vec3,
    /// Unit vector along the board, nose first; in the ground plane while grounded.
    pub heading: Vec3,
    /// The ground normal while grounded; in riding air physics, the
    /// previous pose's drawn up (`Rider+0x180` copied to `+0x370`).
    pub normal: Vec3,
    /// The board's side in the ground's plane (`Rider+0x3B0`): the ground
    /// normal × the frame's forward made square to it, set by each ground
    /// probe once it has the normal, at a placement, and negated by a
    /// stance switch; held in the air. The lean moves the root along it
    /// (`rider_lean`: 45 × the scale × the lean), and the probe's point.
    pub ground_side: Vec3,
    /// The board's forward in the ground's plane (`Rider+0x3A0`), set and
    /// negated with [`Board::ground_side`]. The ground step splits the
    /// velocity along these two and pushes along them (steps 3 and 4), not
    /// along the frame as it stands at the step's start (the up's turn,
    /// step 13, comes after the probe that set them).
    pub ground_fwd: Vec3,
    /// The physics frame's own up (`Rider+0x1C0`): riding, it
    /// turns toward the ground normal step by step ([`Board::align_up`]);
    /// in the air it takes off with the ground's, turns toward the landing
    /// ([`Board::orient_to_landing`]) and is the axis the touchdown tests
    /// along, landing with its own; on rails, crashed, stalled, at the gate
    /// and resetting, [`Board::normal`].
    pub up: Vec3,
    /// The root's rotation (`+0x120`) as the game's last `rider_sync_frame`
    /// left it, with the forward and up it gave: the frame's own while
    /// [`Board::heading`] and [`Board::up`] are still those
    /// ([`Board::frame_quat`]).
    pub rot: Option<(Quat, Vec3, Vec3)>,
    pub grounded: bool,
    /// Seconds since the board left the ground; 0 while grounded.
    pub air_time: f32,
    /// Seconds on the ground since touching down (a rail counts as ground).
    pub ground_time: f32,
    /// Seconds the jump button has been held on the ground.
    pub charge: f32,
    /// The rider's lean (`crate::lean`): the edge, the side grip and the turn follow it.
    pub lean: Lean,
    /// The crouch (`Rider+0x220`, 0–1): up while an ollie charges.
    pub crouch: Smoothed,
    /// The brake (`Rider+0x214`, −1 to 1): the stick pulled back, signed by
    /// the lean's side as it starts.
    pub brake: Smoothed,
    /// The ground speed cap (`Rider+0x2E4`, cm/s), moving toward its target.
    pub cap: f32,
    /// Skating (the game's anim 0x16, clip 64 played once): the time into
    /// it. The riding state starts it below 833.3 cm/s with the tuck or the
    /// stick past 0.2 and no brake; while it plays the crouch and brake aim
    /// at 0 and the push toward the race line is at least 0.2 of the gap.
    pub skate: Option<f32>,
    /// The flourish (anims 0x10 and 0x11, clips 70 and 71, category 5,
    /// played once): its anim and the time into it. The riding state starts
    /// it on a coin toss ([`Board::flourish_toss`]); while it plays the
    /// brake aims at 0 at 1/30 and no skate starts.
    pub flourish: Option<(u16, f32)>,
    /// The boost (`Rider+0x2FC`): 0, or the strength picked from the meter
    /// when the button went down ([`boost_strength`]), held while it stays down.
    pub boost: f32,
    /// A speed boost's and a trick boost's time left (s; `Rider+0x2E8`,
    /// `+0x2EC`), from the world's boost pads (native 27). Counted down by
    /// `rider_meter_tick` (`0x1200D0`): the first always, the second while
    /// over a tick or off the ground.
    pub speed_boost: f32,
    pub trick_boost: f32,
    /// The trick level as the speed cap reads it (`+0x2F4`, the tricks'
    /// [`crate::trick::Tricks::level`], set before each step).
    pub trick_level: u8,
    /// `+0x308` (1 as the rider is made, `rider_construct`): 0 only with
    /// the button code entered and its toggle clear
    /// ([`crate::button_code`]), when the ground step presses the board
    /// down 1000 more along the normal, snaps it to the ground and leaves
    /// the ground only with nothing under it.
    pub lets_go: bool,
    /// `+0x30C`, `+0x310`, `+0x314` (4,000, 0.18, 0.015, as the rider is
    /// made): the speed cap and the speed level 11 pulls toward with a
    /// boost, and its pulls on the heading and on the speed
    /// ([`crate::button_code::step`]).
    pub boost_cap: f32,
    pub heading_pull: f32,
    pub boost_pull: f32,
    /// The button code (`machine+0xD20`).
    pub code: crate::button_code::ButtonCode,
    /// The probe found the ground higher than P[4] with `+0x308` 0: the
    /// ground step ends there, on the ground.
    held_on: bool,
    /// The surface type under the board (see [`crate::collide::Tri::surface`]),
    /// and the location of the ground's object (the low byte of its id,
    /// `Rider+0x430`, as the probes leave it).
    pub surface: u16,
    pub location: u8,
    /// The ground's section (`Rider+0x434`): the location's place among
    /// the section records ([`crate::collide::CollisionWorld::section`]),
    /// taken each tick in phase 9 (`rider_tick_effects`, `0x1218D0`); 49
    /// (the debug track's record) from the constructor (`rider_construct`)
    /// until then. The push halves past section 16 and goes by the slope
    /// in 11–13 (`ground_push`); the ollie keeps its speed in 11–13.
    pub section: u8,
    /// The ground patch's flags (`Rider+0x2D4`, the patch's `+0x0A`, which
    /// the ground probe, the touchdown and the tumble's probe copy; left as
    /// they were on anything but a patch): bit 1 sends the rider back to its
    /// path ([`Events::reset_ground`]).
    pub ground_flags: u16,
    /// The ground under the board when it is a terrain patch, as the ground
    /// probe, the touchdown (`air_touchdown`) or the tumble's
    /// (`Board::tumble_probe`) last found it: the
    /// patch's id and the hit's (u, v) on it (the
    /// game's ground instance `Rider+0x430` and (s, t) `+0xAAC`, `+0xAB0`,
    /// where the effects sample the ground colour); `None` on anything else
    /// or no ground.
    pub ground_patch: Option<(u32, f32, f32)>,
    /// The ground point (`Rider+0x460`): the point of the hit the ground
    /// was last taken from, with its normal and surface (the probe's,
    /// `ground_probe`; the touchdown's, `air_touchdown`; the tumble's,
    /// `tumble_air_post` and `phys_tumble_ground`; the rail point,
    /// `rail_step`), or the rider's place (`rider_place`); it stays through
    /// the air. (`0x1242B0`, not read, sets it with the normal and surface
    /// too.) The effects ask the WorldPainter at its (x, y)
    /// (`rider_tick_effects` `0x1218D0`), and the trail lays its marks on
    /// the plane through it.
    pub ground_point: Vec3,
    /// The ground's velocity (`Rider+0x3D0`): the hit's object's motion
    /// (its `+0x154`, [`CollisionWorld::motion`]) where the ground was
    /// taken from (the probe, the touchdown, the tumble's probe; the rail
    /// step's rail), zero off any object, in the air (`ride_air_step`) and
    /// at a placing (`rider_place`). The ground step and the tumble's work
    /// in the velocity relative to it.
    pub ground_vel: Vec3,
    /// The rail being ground, if any; the board counts as grounded on it.
    pub rail: Option<Grind>,
    /// The rail balance (`Rider+0x22C`, −1 to 1): the stick on a rail.
    pub balance: Smoothed,
    /// The grind anim's blend (`Rider+0x238`, −1 to 1): it follows the
    /// board's offset from the rail.
    pub grind_lean: Smoothed,
    /// The rider's pitch (`Rider+0x208`, lean a: 30° a unit about the
    /// side, `rider_lean`): back on powder by the speed (ground step 14),
    /// else 0; and the board's ground-alignment weight (`+0x2BC`, ground
    /// step 15: 1 riding, 0 in powder, landings, a flourish, the skate and
    /// the gate's push off). Leaving the ground both ease to 0 at 0.05 a
    /// tick (`ground_leave`); `rider_place` clears them.
    pub pitch: Smoothed,
    pub align: Smoothed,
    /// The board's chatter (ground step 16): its phase (the ground object's
    /// `+0x00`, cleared by `ground_enter`) and the raise it gives
    /// (`Rider+0x31C`, cm), which the pose moves the board root by along
    /// the ground normal, times the alignment weight, while it's positive.
    pub chatter: f32,
    pub raise: f32,
    /// The rail reach (`Rider+0x25C`): how far the board reaches for a rail
    /// ([`Board::in_reach`]).
    pub reach: Smoothed,
    /// The rotation the tricks draw (spin, flip; set by `Tricks` each step):
    /// the board's axes in the air.
    pub drawn: [f32; 2],
    /// In the air state (5) at the pose: `rider_pose` turns the root by
    /// the drawn rotation (`air_apply_rotation`) even when it is none.
    pub air_posed: bool,
    /// A grab's anim forbids catching a rail (set by `Tricks`).
    pub rail_block: bool,
    /// A board press (`Rider+0x330`): 0 none, 1 the nose, 2 the tail
    /// ([`crate::press`]); and how far the lean (on a rail the balance) may
    /// go meanwhile.
    pub press: u8,
    /// `Rider+0x330` outside the press state: the air state sets it each
    /// tick from `BoardPress` ([`crate::air::press_side`]); it stays through
    /// the states that don't touch it (the fall, a stall) until a press
    /// state's start takes it over, a crash or `rider_place` clears it. A
    /// touchdown or a rail caught with it lands into the press.
    pub air_press: u8,
    /// The tumble's ground post-step ran this tick: its stop under 50 cm/s
    /// waits for the contacts ([`Board::post_step`]).
    tumble_stop: bool,
    /// In an Uber grind (state 0xC, `crate::trick`): a rail caught takes
    /// grind stance 3 and the rider keeps facing as it did
    /// (`rider_catch_rail` faces the rider only from states 0, 4, 5, 0xB).
    pub uber_grind: bool,
    pub press_lean: f32,
    /// The press state's step (run before this one, `Tricks::press_input`)
    /// asks for the ollie out (`press_ollie`: `rider_ollie` with a full
    /// crouch, in the state step), or started a press from the riding state
    /// (`rider_board_press` ends `state_ride_input` before its aims, so the
    /// lean, crouch and brake move on toward their last aims; on a rail the
    /// grind state's balance came first, at its full reach).
    pub ollie_out: bool,
    pub press_entered: bool,
    /// A rail spin's anim plays (category 14, set by `Tricks`): the grind
    /// state leaves the grind blend's aim be.
    pub rail_spin: bool,
    /// The catch anim (0x44–0x46) a rail caught from the air started
    /// (`rider_catch_rail`, `anim_start_clip`): its time, at the anim
    /// controller's rate when it started ([`Board::anim_rate`]); gone once
    /// it plays out (end behaviour 6: the grind anim), or once another anim
    /// takes layer 2 ([`Board::catch_advance`]).
    pub catch_anim: Option<(f32, f32)>,
    /// A punch or block (`crate::rivals`), a wobble after a knock (state 3:
    /// its anim and seconds into it), and the rider who last hit this one
    /// (`Rider+0xF8`).
    pub fight: Option<crate::rivals::Fight>,
    /// `rider_ollie`'s calls not yet taken (each posts the world scripts'
    /// ollie event, `wscript_post_ollie`; the race takes them in the step,
    /// `ssx3_race::race::RaceEvents::scripts`).
    pub ollies: u8,
    /// A crash started whose frame move ([`Board::move_for_crash`]) is
    /// still to come, with the grind stance as the crash found it (the
    /// model's turn across a rail, which the last pose had in its roots),
    /// and the model's frame as the last pose had it.
    pub crash_move: Option<u8>,
    /// The root (`+0x110`, `+0x120`) as `rider_crash` leaves it before the
    /// move: the lean baked in (`rider_lean`) and normalised
    /// (`rider_sync_frame`), taken while the lean still stands.
    pub crash_root: Option<(Vec3, Vec4)>,
    pub last_frame: Option<crate::pose::Frame>,
    /// This step's `rider_attack` found a punch or block playing (its
    /// return): the riding state then holds the stick within ±0.5, the
    /// fall does nothing more that step.
    pub attacking: bool,
    /// The fall's attack flag (`state_fall`'s `+0x08`): set on its entry,
    /// kept while either attack button stays held.
    pub fall_attacks: bool,
    /// In the riding state, and in the fall, as of the last check
    /// ([`Board::leave_riding`]).
    pub riding_state: bool,
    pub fall_state: bool,
    pub wobble: Option<(u16, f32)>,
    pub hit_by: Option<usize>,
    /// The spring's two lengths (`machine+0x04`, `+0x08`) and the board's
    /// height above the ground (`Rider+0x454`; negative pressed in).
    pub spring: [f32; 2],
    pub height: f32,
    /// The step's physics ran on the ground (mode 0), so its post-step
    /// collides the body ([`Board::ground_post_step`]) and holds the speed
    /// to the cap ([`Board::post_step`]).
    ground_post: bool,
    /// The boost as the last step left it (`Rider+0x2FC` at the tick's
    /// start, which the speed cap reads).
    boost_last: f32,
    /// The rider's time scale (`Rider+0x300`: its steps run dt × it), which
    /// the AI's rubber band moves (`ai::time_scale`) by at most 0.05/s.
    pub time_scale: f32,
    /// The rider's own stance, goofy or regular (`Rider+0x324`, from the
    /// character, [`goofy`]), and riding switch, turned from it (`Rider+0x320`
    /// ≠ `+0x324`): the board's nose is its tail.
    pub goofy: bool,
    pub switch: bool,
    /// The character (0 Moby … 9 Viggo, [`character`]), for its own Ubers.
    pub character: usize,
    /// Its seven stats as the race reads them ([`crate::stats`]): its
    /// profile's for a human, its peak's for an AI rider.
    pub stats: Stats,
    /// A spin carried onto the ground from the air (`Rider+0x2DC`, rad/s,
    /// positive clockwise from above): the board turns on with it, without
    /// grip, to the next way it lines up with its travel.
    pub ground_spin: f32,
    /// The last ollie's `+0x5A4` (cm/s: the velocity after it along the
    /// normal, by how square it runs to it; near 0 for a fall) and the old
    /// ground normal's horizontal direction (`+0x3C0`, X when flat): the
    /// camera's takeoff bump and quarter-pipe pivot.
    pub kick: f32,
    pub launch: Vec3,
    /// A reset to the path under way (state 9, [`Board::reset_to_path`]).
    pub reset: Option<Reset>,
    /// An input state entered reset this tick and returned before state 9
    /// could run its own progress step.
    reset_input_entry: bool,
    /// An AI rider within 50 cm of its path and of its height (`Rider+0x4C8`,
    /// `+0x498`): the ground step's body collision passes it by
    /// (`ground_body_collide`).
    pub near_path: bool,
    /// Past the finish (`Rider+0x470` set by the race), and the finish
    /// state (10) once a riding state has given way to it.
    pub finished: bool,
    pub finish: Option<Finish>,
    /// The landing's anim (its clip in `basic.afl`), played out on the
    /// ground after a clean landing (`0x13A968`; category 10).
    pub landing_clip: Option<usize>,
    /// Its anim id (`0x13A968`: 0x3D–0x43; 0x3D and 0x3E both play clip
    /// 151), which an older instance must share to be revived.
    pub landing_id: Option<u16>,
    /// What the anims last chose on layer 2, when the board has anims
    /// ([`crate::anim::note_landing`]): the landing clip's own time while
    /// it is the current instance, else `None`. Ground step 15 reads the
    /// current anim's category (10 for a landing), which ends in the anim
    /// update as the clip plays out.
    pub landing_anim: Option<Option<f32>>,
    /// In the air, the air time at which the flight predicted at the takeoff
    /// comes down ([`Board::predict_landing`]).
    pub landing: Option<f32>,
    /// How far the root moved against the board's normal in this step's
    /// integration on the ground (cm; `ride_ground_step` step 8, which the
    /// body's bump absorption reads, [`crate::anim::Anim::body`]); 0 off it.
    pub drop: f32,
    /// The body's sphere centres (`RiderSphereTree`, [`crate::pose`]) as
    /// offsets from the root, from the last pose; without them the port's
    /// one sphere stands in.
    pub body: Option<[Vec3; 10]>,
    /// The hips bone (`Rider+0x89C`) from the same pose: its offset from
    /// the root and its own Y axis, which the rail posts test
    /// ([`Board::rail_obstacle`]).
    pub hips: Option<(Vec3, Vec3)>,
    /// The sphere tree's centres in the world (`RiderSphereTree`: the posed
    /// bones' places, `0x3295A8`), moved with the rider by `rider_move`
    /// (`0x329608`) until the next pose: what the walls, the instances and
    /// the bumps meet.
    pub tree: Option<[Vec3; 10]>,
    /// The root's place the tree was posed at, moved with it by
    /// `rider_move`: where the root has been set otherwise (a replay's
    /// resync), the tree follows it ([`Board::tree_now`]).
    pub tree_at: Vec3,
    /// The hips bone in the world as the last pose left it: its place and
    /// its own Y axis.
    pub hips_at: Option<(Vec3, Vec3)>,
    /// `board_childg` in the world as the last pose left it (place,
    /// rotation).
    pub child_at: Option<(Vec3, Quat)>,
    /// The human player's: its body takes the deepest contact, an AI's the
    /// shallowest (`0x32F388`), of the fine grid's triangles where an AI
    /// rider's meets the coarse grid's (`ridertree_query_new`, `0x32F118`).
    pub human: bool,
    /// The rider's index in the race's list (`Rider+0x86C`: the players
    /// first, then the AI riders): its near set is gathered when the tick
    /// and it agree modulo 3 ([`Board::tick_begin`]).
    pub index: u32,
    /// The rider's box (`Rider+0x400`, `+0x410`), from its last post-step
    /// or placing (`rider_bounds`, [`crate::collide::rider_bounds`]).
    pub bounds: (Vec3, Vec3),
    /// The patches and instances near the rider (`Rider+0x860`), which its
    /// own queries meet ([`crate::collide::NearSet`]).
    pub near: crate::collide::NearSet,
    /// The triangles its segments (`Rider+0x864`) and its body's sphere
    /// tree (`+0x868`) last met on a patch, tried first next time
    /// ([`crate::collide::PatchCache`]); `rider_place` clears both.
    pub segment_cache: crate::collide::PatchCache,
    pub body_cache: crate::collide::PatchCache,
    /// The size an outfit gives the rider (`rider_size` by the slot's
    /// outfit kind: 1.0 for kind 13, …), for a rider not in its own.
    pub outfit_size: Option<f32>,
    /// The last wall's normal (`Rider+0x3E0`, fading by 0.98 a tick) and
    /// the wall count (`+0x3F0`, by 0.956): each wall hit adds
    /// 1 − max(0, n · the last normal), and past 4.5 the rider goes back to
    /// its path, the player too (`rider_tick_checks`, `docs/code/main.md`;
    /// `rider_hit_wall`, `docs/code/crash.md`).
    pub last_wall: Vec3,
    pub wall_count: f32,
    /// Off the ground as the tick's checks found the rider (after the
    /// state step, before the physics), for the meter's tick in them
    /// ([`crate::trick::Tricks::meter_tick`]).
    pub checked_airborne: bool,
    /// The object count (`Rider+0x3F4`, fading by 0.97833 a tick): pushed
    /// out of an object in the air below 833.3 cm/s adds (2.5 − up · n) ×
    /// max(n.z, 0.2) (`rider_instance_push`, [`crate::object`]); past 5 in
    /// the air the rider goes back to its path.
    pub object_count: f32,
    /// The step count (`game_tick`, `0x1298C8`: the riders' manager's
    /// `+0x08`, counting from the countdown's start, which the steps at the
    /// gate count too), and the step the board last left the ground
    /// (physics mode 0; `ground_leave`, `0x13F410`, the machine's `+0x14`;
    /// −1 after a fall, `rider_ollie(−1)`). Coming back to the ground costs
    /// speed by how long it was away ([`Board::step`]); a leave step ahead
    /// of the count, as the game's restart leaves it, counts as just now.
    pub ticks: i32,
    pub left_ground: i32,
    /// The step the board last came on to the ground (physics mode 0,
    /// `ground_enter`, the machine's `+0x10`; a rail's catch doesn't
    /// count): the ollie keeps less of its speed within 0.81 s of it.
    pub touched: i32,
    /// The ground normal before the last probe or touchdown (`Rider+0x380`,
    /// which `ground_probe` and `air_touchdown` copy from `+0x370` before
    /// they set it): the ollie's launch direction and wall test read it.
    pub prev_normal: Vec3,
    /// How far the last ground probe's hit lies from the probe point across
    /// the new normal (`ground_probe`'s third argument, `sp+0x148`): the
    /// segment runs along the old normal, so a hit on ground tilted from it
    /// lies to the side by its distance × the sine between them. Step 13
    /// aligns the board only within 5 cm (`0x13ED68`).
    pub probe_lateral: f32,
    /// A crash under way (state 8): the board tumbles until the rider is up.
    pub crash: Option<Crash>,
    pub(crate) jump_held: bool,
    /// At the start gate (state 6), until the rider rides off.
    pub gate: Option<Gate>,
    /// In the fall state (state 4, `state_fall`, `0x12F730`): off the ground
    /// without a jump, until the lean, crouch and brake have eased to 0.
    pub falling: bool,
    /// Steps until the fall state's own step: 2 as the board leaves the
    /// ground in the riding state's step; 1 after the next, in which the
    /// riding state only hands over to the fall (`0x131CC0`, early in
    /// `state_ride_input`, which then returns) and the smoothed values
    /// step on toward their last aims; 0 once `state_fall` has run, its
    /// aims, its anim and the AI's fall controller (`ai_make_input` picks
    /// the controller by the state before the state's step).
    pub fall_wait: u8,
    /// The fall's grab capture (`state_fall`'s `+0x0C`, `+0x10`): pending,
    /// and the grab combination taken at its first step; while pending the
    /// fall doesn't end (`Tricks::state_input` keeps it).
    pub fall_grab: (bool, Option<i8>),
    /// The fall's lead (`state_fall`'s `+0x00`, `+0x04`): the direction and
    /// size of (lean, crouch) at its entry, which the stick must keep to
    /// lead them; none once it hasn't (`+0x04` −1).
    pub fall_lead: Option<(f32, f32)>,
    /// Turning round after riding switch (anim 0x15, clip 63, played once
    /// from the switch: `state_ride_input`, `state_crouch_input`): its time.
    pub turning: Option<f32>,
    /// The last step was the riding or crouching state's on the snow, and
    /// this one is the riding state's first (`Rider+0x360` still 0: a jump
    /// held from before starts the crouch, `rider_rail_jump`).
    snow_last: bool,
    ride_first: bool,
    /// `Rider+0x360` for the press (1) and grind (7) states: the state
    /// whose step last called `rider_rail_jump` without handing over (it
    /// sets the word to 1), 0 for neither. Each state's entry clears the
    /// word, so a rider seen in another state since has it 0 again.
    jump_latch: u8,
    /// The last step on a rail was the crouch's (state 2): the jump held
    /// there, after the step that handed over to it.
    rail_crouch: bool,
    /// This step on a rail hands over to the crouch (the grind's or the
    /// press's `rider_rail_jump`, which returns before the state's aims):
    /// the crouch isn't aimed, only moved on toward its last aim.
    rail_handing_over: bool,
    /// This step the crash state got up on the ground (`crash_phase_get_up`:
    /// state 0 and physics mode 0 set from the crash's own step): the
    /// ground's physics runs, the riding state's step (its aims, the
    /// ollie, the turn round, the skate) only from the next.
    got_up: bool,
    /// The normal the board aligns to (`Rider+0x390`): the ground's as the
    /// board comes on to the snow (`ground_enter`), then eased toward it
    /// each ground post-step (half the ground normal added, normalised);
    /// the bump absorption's drop and the pose's board alignment read it.
    pub board_normal: Vec3,
    board_normal_set: bool,
    /// Off the ground still crouching for a jump (state 2 in physics mode
    /// 1): leaving the ground with the jump held doesn't end the crouch
    /// state, which charges on in the air and, let go, takes off into the
    /// air state with its prewind but no kick (`state_crouch_input` calls
    /// `rider_ollie` only when not already in the air).
    pub crouch_air: bool,
    /// The predicted landing's normal, direction and surface
    /// ([`Board::predict`]).
    pub predicted: Option<(Vec3, Vec3, u16)>,
    /// The frame (heading, normal), the velocity and the predicted landing
    /// before this step's physics, which the game's state step reads (it
    /// runs before the physics, the drawn rider being the last pose's),
    /// where the port's tricks step after it: the wall turn's check.
    pub before_physics: (Vec3, Vec3, Vec3, Option<(Vec3, Vec3, u16)>),
    /// The air's post-step is due ([`Board::air_post_step`]).
    pub air_post: bool,
    /// The touchdown left the air state this post-step (`air_touchdown`
    /// moves state 5 on to 0xD, `0x139D70`), so a crash it begins leaves
    /// 0xD, which has no exit, not the air's again.
    pub air_exited: bool,
    /// The board flying off on its own, from an Uber crash or crash 0x168
    /// until the rider is placed again ([`LostBoard`]).
    pub lost_board: Option<LostBoard>,
    /// What this tick told world objects (their vtable's `+0x15C`): the
    /// catch, a rail's weight, a post's and the lost board's hits, for the
    /// scripts to take (`ssx3_race::scripted::Scripts::push_objects`); the
    /// race clears them each tick.
    pub pushes: Vec<crate::object::ObjectPush>,
    /// The instances the last instance contact's query hit (`Rider+0x5B8`,
    /// written by `rider_instance_contact` `0x105398`): what the rider's
    /// interface `+0x1C` answers "touching" for (a Boost's riders, native
    /// 65).
    pub hit_instances: Vec<ssx3_formats::world::model::ObjectId>,
    /// The anim controller's rate (`+0x1C`), which every anim started
    /// takes as its own (`anim_start_clip`, `0x311C28`: into the
    /// instance's `+0x90`): 1 from `anim_controller_reset` (`0x311778`:
    /// `rider_place`, `state_gate_enter`, the restarts); the air state
    /// sets it for the spin starts, the finishes and the landing approach
    /// and puts it back to 1 once it has played one, but not when the anim
    /// it picks is the one playing, so a spin start picked again leaves it
    /// set (`state_air_input`, [`crate::air::Rotation::choose_at`]); the
    /// stall's and the finish's entries set it around an anim and put it
    /// back to 1. Every anim started takes it (`crate::anim::Clips::rate`,
    /// the air anims, reactions, glances, punches, the crash's, and the
    /// timers of the anims the board and the tricks keep), save those whose
    /// start sets a rate of its own; crash 0x168's launch reads it too.
    pub anim_rate: f32,
    /// This tick's physics was the rail step's (mode 4), with the rail
    /// step's direction (`machine+0xB0`): the post-step's instance contact
    /// (`rail_post_step`, `0x13BFA8`) takes its hit's normal along it.
    pub rail_post: Option<Vec3>,
    /// The ground normal on a rail (`Rider+0x370`): the rail's up
    /// (`rail_up`, untilted) as the rail step last set it in reach, from
    /// the board's [`Board::normal`] at the catch; the rail's body collision
    /// takes its walls square to it ([`Board::rail_body_collide`]).
    pub rail_normal: Vec3,
    /// A rail caught at this tick's state step's start
    /// ([`Board::state_catch`]): the rest of the state step is skipped (the
    /// tricks' air state, the rail's balance aim), and the speed cap, set
    /// at the tick's start, is the air's. Cleared after the step.
    pub caught_now: bool,
    /// The physics mode a rail caught at this tick's state step's start was
    /// caught from, the one the tick began in (the speed cap's, set by
    /// `rider_tick_begin` before the state step). Cleared after the step.
    pub caught_from: Option<crate::board::Mode>,
    /// The rail step's root kept at its last body hit and the time it has
    /// stuck there (the machine's `+0x30`, `+0x40`; `rail_mode_enter`
    /// keeps the root and zeroes the time).
    pub rail_stuck: (Vec3, f32),
    /// The tumble object's "in the air" (its `+0x00`), kept between
    /// crashes, which a board's launch reads before the next tumble's
    /// entry sets it.
    pub tumble_air: bool,
    /// The tumble's post-step is due, with the step's time
    /// ([`Board::air_post_step`]).
    pub tumble_post: Option<f32>,
    /// The snow puffs the rider's code asked of its spray this tick, in
    /// order ([`PuffAsk`]); the race empties them as each tick starts.
    pub puffs: Vec<PuffAsk>,
    /// Where the board was as the pose was made ([`Board::follow_pose`]).
    pub posed_at: Vec3,
    /// The posed board bone's rotation in the world (`board_rootg`, X
    /// along the board, Y its up), from the last pose.
    pub board_rot: Option<Quat>,
    /// The drawn rider's matrix (`Rider+0x160`–`+0x180`, as `rider_pose`
    /// writes it), from the last pose: X the side, Y forward, Z up.
    pub model_rot: Option<Quat>,
    /// That matrix's up (`+0x180`) in the game's arithmetic
    /// ([`Board::pose_up`]), from the last pose: what the air step takes as
    /// its normal.
    pub drawn_up: Option<Vec3>,
    /// The drawn model's place in the world as the last pose left it
    /// (`+0x190`: the feet a hit's height is measured from).
    pub model_at: Option<Vec3>,
    /// The bones' matrices as the last pose left them, for the effects
    /// (`crate::pose::Bones`).
    pub posed_bones: Option<crate::pose::Bones>,
    /// The leg IK's weight (`Rider+0x318`, `rider_ik_weight`, in the tick's
    /// checks): to 0 at 0.05 a tick while layer 2 plays a category
    /// 0x14–0x1A anim (the Ubers, the Uber grind, the crashes without the
    /// board), else to 1; at 0 the pose holds no foot to the board.
    pub ik_weight: f32,
    /// The landing predictor ([`Predictor`]).
    pub predictor: Predictor,
    /// The air state's spin adjustment is past 5° (`machine+0x258`; set by
    /// `Tricks`): the turn toward the landing leaves the forward alone.
    pub air_spinning: bool,
    /// The flight left a stall's arc (`air_enter`'s `+0x00`, the old mode 5):
    /// the turn toward the landing turns the forward too.
    pub from_arc: bool,
    /// Let go by the rail step in the air, still in the grind state
    /// (`0x132770`'s wait): the grind stance (`+0x328`), and the rail spin's
    /// anim and time if one plays on (`Tricks` steps it and takes the exit).
    pub rail_off: Option<(u8, Option<(u16, f32)>)>,
    /// The grind stance kept off the rail (`Rider+0x328`), until the
    /// takeoff, the rail's way off or the touchdown clears it: the crouch's
    /// and the takeoff's anims take their column by it ([`Board::grind_stance`]).
    pub grind_kept: u8,
    /// The changes the state steps made to the anim controller's roots
    /// this tick, for the pose to take in order (`rail_face`'s quarter, the
    /// way back off the rail: [`crate::anim::RootOp`]).
    pub anim_roots: Vec<crate::anim::RootOp>,
    /// The crouch entered this tick (the riding or grind state's jump,
    /// `rider_rail_jump`): its anim starts in the state step.
    pub crouch_entered: bool,
    /// A stall on a spot (state 0xB, [`crate::stall`]).
    pub stall: Option<crate::stall::Stall>,
    /// A grab's anim plays (categories 0x12–0x14; set by `Tricks`): no
    /// stall from the air.
    pub grabbing: bool,
    /// The race line's direction here (`Rider+0x4CC`, an angle in the game),
    /// which the skating push needs; set by the race each step.
    pub line_dir: Option<Vec3>,
    /// The same as the game holds it (`+0x4CC`): the angle of the step from
    /// the nearest point on the path to the target, as
    /// `rider_ai_path_update` takes it (`0x11273C`); the push reads it.
    pub line_angle: Option<f32>,
    /// `board_rootg` in the rider's model frame (cm, × the model's scale:
    /// X side, Y forward, Z up) as the last pose put it (`crate::anim`; set
    /// by the race after each step), which the air touchdown tests; none
    /// without the anims, when the root stands in for it.
    pub bone: Option<Vec3>,
    /// Where the last pose put the board root in the world, and the drawn
    /// rider's up then (`Rider+0x180`), which the air's touchdown meets the
    /// ground with ([`Board::pose_bone`]).
    bone_at: Option<(Vec3, Vec3)>,
    /// The drawn flip's axis's share of the forward ([`crate::air::Rotation::share`]).
    pub drawn_share: f32,
    /// The share as the air state's exit applies the rotation, eased once
    /// more (`air_apply_rotation` eases it each call).
    pub exit_share: f32,
    /// The hips' place in the model (× its scale), from the last pose: the
    /// point the air's drawn rotation turns the frame about.
    pub hips_pivot: Vec3,
}

/// The landing predictor (the AirPredictor at `Rider+0x788`): from the
/// takeoff it flies the flight ahead in stretches, each tested against the
/// world with one straight segment, a little more each tick, until it meets
/// ground the rider comes down on.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Predictor {
    /// `+0xAC`: 0 searching, 1 found, 2 searching again (past 60 s), 3 none.
    pub status: u8,
    /// The search's flight (`+0x50`, `+0x60`) and its time (`+0x98`; the
    /// landing's once found), and the time now (`+0xA0`), both from the
    /// start.
    pos: Vec3,
    vel: Vec3,
    pub time: f32,
    pub now: f32,
    /// The time of the flight's highest point (`+0x9C`): the search's time
    /// after the last of its steps that didn't lower the flight (0 from the
    /// start, `0x113198`; kept by a search again). The music's big air
    /// reads it.
    pub apex: f32,
    /// The landing: the point (`+0x00`), the velocity coming in (`+0x10`),
    /// the normal (`+0x20`) and the surface (`+0x90`).
    pub point: Vec3,
    pub dir: Vec3,
    pub normal: Vec3,
    pub surface: u16,
    /// The landing patch's flags (`+0x94`, [`CollisionWorld::patch_flags`]):
    /// 0xFFFF on an instance, searching again, or with none.
    pub flags: u16,
    /// The landing's patch: its id (`+0x30`) and the (u, v) the search's
    /// query reports there (`+0x34`, `+0x38`, the game's (s, t) as (v, u):
    /// the grid cell's centre, [`CollisionWorld::patch_cell`]); `None` (−1)
    /// from the start (`predictor_clear`) and when a landing is found on
    /// anything else or searching again. A restart leaves it, so a search
    /// given up keeps the last landing's (the effects read it with status
    /// 1 or 3: the ground colour in the air).
    pub patch: Option<(u32, f32, f32)>,
    /// The rider's own flight (`+0x70`, `+0x80`) and its time (`+0xA4`):
    /// set where the search starts or starts again, stepped in whole 1/60 s
    /// steps as the time now passes it (`air_predictor_step`), the rider's
    /// place and velocity in the air taken from it.
    pub flight_pos: Vec3,
    pub flight_vel: Vec3,
    pub flight_t: f32,
    /// The flight set (a start, a restart or a resume); a predictor never
    /// started takes the rider's own place and velocity as it first flies.
    pub flying: bool,
}

/// A step of the flight (`air_substep`, `0x1139A0`, 1/60 s): the position
/// takes the velocity × 0.016666668, which then gains its horizontal part
/// × −0.0033333336 (a drag of 1/300 a step) and gravity, −14.166667 a step
/// while rising, −31.666668 falling (850 and 1,900 cm/s²), held to the
/// speed cap; its speed. In the EE's arithmetic (VU0 macro ops and the
/// FPU, both rounding toward zero, [`crate::fpu`]): over a flight of a few
/// seconds rounding to nearest moves the search's segments by centimetres,
/// enough to miss what the game's meets (Metro City's flight at 4110, a
/// car's edge 21 cm above the snow; `docs/traces.md`).
fn flight_substep(pos: &mut Vec3, vel: &mut Vec3, t: &Tuning) -> f32 {
    use crate::fpu::{add, chop, mul};
    let step = 0.016_666_668;
    *pos = Vec3::new(add(pos.x, mul(vel.x, step)), add(pos.y, mul(vel.y, step)), add(pos.z, mul(vel.z, step)));
    let drag = -0.003_333_333_6;
    let g = if 0.0 < vel.z { -14.166_667 } else { -31.666_668 };
    *vel = Vec3::new(add(vel.x, mul(vel.x, drag)), add(vel.y, mul(vel.y, drag)), add(vel.z, g));
    let squared = add(add(mul(vel.x, vel.x), mul(vel.y, vel.y)), mul(vel.z, vel.z));
    let speed = chop(f64::from(squared).sqrt());
    if t.speed_cap < speed {
        // The cap ÷ the length by the EE's `div.s` (`0x113A74`), rounded to
        // nearest, then `vmulx`.
        let s = crate::fpu::fdiv(t.speed_cap, speed);
        *vel = Vec3::new(mul(vel.x, s), mul(vel.y, s), mul(vel.z, s));
        return t.speed_cap;
    }
    speed
}

impl Predictor {
    /// Started (`0x1135B8`: `0x113198` clears it, `0x113618` sets the
    /// search going from here).
    pub fn start(pos: Vec3, vel: Vec3) -> Self {
        Predictor { pos, vel, normal: Vec3::Z, flags: 0xFFFF, flight_pos: pos, flight_vel: vel, flying: true, ..Predictor::default() }
    }

    /// For a replay resyncing in the air: the search as the game's stands,
    /// its time now `now` and its search `time` ahead (the game's `+0xA0`,
    /// `+0x98`), its flight carried on from the rider's `pos`, `vel` to
    /// that time in the search's own 1/60 s steps, so its next stretch
    /// starts where the game's does.
    pub fn resume(&mut self, pos: Vec3, vel: Vec3, now: f32, time: f32, t: &Tuning) {
        (self.status, self.pos, self.vel, self.now, self.time) = (0, pos, vel, now, now);
        (self.flight_pos, self.flight_vel, self.flight_t, self.flying) = (pos, vel, now, true);
        while self.time + 0.5 / 60.0 < time {
            self.time += 1.0 / 60.0;
            let z = self.pos.z;
            flight_substep(&mut self.pos, &mut self.vel, t);
            if z <= self.pos.z {
                self.apex = self.time;
            }
        }
    }

    /// The search again from here (`0x113618`): searching, its time now.
    fn restart(&mut self, pos: Vec3, vel: Vec3) {
        (self.status, self.pos, self.vel, self.time) = (0, pos, vel, self.now);
        (self.flight_pos, self.flight_vel, self.flying) = (pos, vel, true);
    }

    /// A stretch of the search (`0x113200`): the flight in 1/60 s steps
    /// until its velocity has turned more than 8.1° (cos 0.99) or past 81
    /// steps (270,000 / the speed cap), noting the time of each step that
    /// leaves it no lower (the highest point), then one segment from the end back
    /// to the start, 2% longer at each end: the hit whose fraction is
    /// nearest 1 (the segment's end, so the stretch's start: the first
    /// surface the flight meets), met moving into it, is the landing, its
    /// time backed off by the hit's share of the stretch and its velocity
    /// between the two ends.
    fn search(&mut self, world: &CollisionWorld, t: &Tuning) {
        // In the game's arithmetic, op by op (`0x113200`–`0x1135B0`).
        use crate::fpu::{add3, dot3, fadd, fdiv, fsub, mul, scale3, sub3, vrsqrt};
        let (start, v_start) = (self.pos, self.vel);
        let dir0 = scale3(v_start, vrsqrt(dot3(v_start, v_start)));
        let budget = fdiv(270_000.0, t.speed_cap);
        let mut steps = 0.0;
        loop {
            let z = self.pos.z;
            self.time = fadd(self.time, 0.016_666_668);
            steps = fadd(steps, 1.0);
            let speed = flight_substep(&mut self.pos, &mut self.vel, t);
            if z <= self.pos.z {
                self.apex = self.time;
            }
            if budget < steps || dot3(dir0, self.vel) < mul(speed, 0.99) {
                break;
            }
        }
        let d = scale3(sub3(self.pos, start), 0.02);
        let (from, to) = (add3(self.pos, d), sub3(start, d));
        let seg = sub3(to, from);
        let len = from.distance(to);
        if len <= 0.0 {
            return;
        }
        // The query is one-sided (`0x32DBC8` with 1; `patch_segment_hit`
        // skips a triangle facing the stretch's way past 0.8): a surface the
        // flight would leave through nearly head-on isn't met. Of the rest
        // the query keeps the one whose fraction is nearest 1 (`0x335840`),
        // on a tie an instance's, then the lower id; by its own facing
        // (`Hit::outward`) it is a landing if the flight meets its front. (Taking the normal on
        // whichever side the ray met it once turned a rider skimming a steep
        // slope upside down toward a far surface's back, so that it never
        // touched down and fell through.) Searching again, the query meets
        // instances only, tagged parts and untagged (`0x337388`), never the
        // terrain.
        let mut hits = Vec::new();
        let way = (self.pos - start).normalize_or_zero();
        let again = self.status == 2;
        if again {
            world.raycast_all_instances(from, (to - from) / len, len, &mut hits);
        } else {
            world.raycast_all(from, (to - from) / len, len, &mut hits);
        }
        // A patch gives the query one hit, the first of its triangles met
        // in grid order once the skipped ones are out (`world_query_pick`
        // with no cache, `patch_segment_hit`), each triangle as
        // `segquery_triangle` meets it (`0x32DF98`): the fraction, point
        // and stored normal in the game's arithmetic, and its own inside
        // test (the port's ray finds the candidates).
        let mut met: Vec<(f32, Hit)> = Vec::with_capacity(hits.len());
        for h in hits {
            match world.segquery_patch(h.tri, from, seg) {
                Some((f, point, n)) => met.push((f, Hit { point, normal: n, face_normal: n, outward: n, ..h })),
                None if world.patch_cell(&h).is_none() => met.push((h.t / len, h)),
                None => {}
            }
        }
        met.retain(|(_, h)| way.dot(h.outward) <= 0.8);
        let mut kept: Vec<Hit> = met.iter().map(|(_, h)| *h).collect();
        world.one_hit_a_patch(&mut kept);
        met.retain(|(_, h)| kept.iter().any(|k| k.tri == h.tri && k.copy == h.copy));
        // `world_query_pick` (`0x336318`): the fraction nearest the
        // query's value, 1.
        if let Some((f, hit)) = world.pick_nearest(met, |(f, _)| *f, |(_, h)| h.tri, 1.0) {
            let normal = hit.outward;
            if dot3(d, normal) < 0.0 {
                self.point = hit.point;
                self.time = fsub(self.time, mul(steps, mul(f, 0.016_666_668)));
                self.dir = add3(scale3(v_start, f), scale3(self.vel, fsub(1.0, f)));
                (self.status, self.normal, self.surface) = if again { (3, Vec3::Z, 0xD) } else { (1, normal, world.tris[hit.tri as usize].surface) };
                self.flags = if again { 0xFFFF } else { world.patch_flags(hit.tri) };
                self.patch = if again { None } else { world.patch_cell(&hit) };
            }
        }
    }

    /// The search's part of a tick in the air (`air_predictor_step`,
    /// `0x113648`), from the rider's flight at `pos`, `vel`: past 60 s of
    /// search it starts again once (the second time, nothing); a landing
    /// passed 0.2 s ago without touching down is searched for again; while
    /// searching, a stretch, and more until the search is a tick ahead.
    pub fn step(&mut self, dt: f32, world: &CollisionWorld, t: &Tuning, pos: Vec3, vel: Vec3) -> (Vec3, Vec3) {
        self.search_step(dt, world, t, pos, vel);
        if !self.flying {
            (self.flight_pos, self.flight_vel, self.flight_t, self.flying) = (pos, vel, self.now, true);
        }
        let flown = self.fly(dt, t);
        self.now = crate::fpu::fadd(self.now, dt);
        flown
    }

    /// The flight's part (`0x113804`–`0x1138FC`): the time left, the time
    /// now less the flight's plus the step (`sub.s`, `add.s`), flown in
    /// whole 1/60 s steps (`air_substep`); over 0.01 of a step left, a step
    /// more flown aside and the place and velocity its share (× 59.999996)
    /// of the way to it (`vmulx`, `vadd`), else the flight's own.
    fn fly(&mut self, dt: f32, t: &Tuning) -> (Vec3, Vec3) {
        use crate::fpu::{add3, fadd, fsub, mul, scale3};
        const STEP: f32 = 0.016_666_668;
        let mut left = fadd(fsub(self.now, self.flight_t), dt);
        while STEP <= left {
            left = fsub(left, STEP);
            flight_substep(&mut self.flight_pos, &mut self.flight_vel, t);
            self.flight_t = fadd(self.flight_t, STEP);
        }
        if 0.01 < left {
            let (mut p, mut v) = (self.flight_pos, self.flight_vel);
            flight_substep(&mut p, &mut v, t);
            let f = mul(left, 59.999_996);
            let g = fsub(1.0, f);
            (add3(scale3(p, f), scale3(self.flight_pos, g)), add3(scale3(v, f), scale3(self.flight_vel, g)))
        } else {
            (self.flight_pos, self.flight_vel)
        }
    }

    /// [`Predictor::step`]'s search.
    fn search_step(&mut self, dt: f32, world: &CollisionWorld, t: &Tuning, pos: Vec3, vel: Vec3) {
        if self.time > 60.0 {
            if self.status == 2 {
                (self.status, self.point, self.dir, self.normal, self.surface) = (3, Vec3::ZERO, Vec3::X, Vec3::Z, 0xD);
            } else {
                self.restart(pos, vel);
                self.status = 2;
            }
        } else {
            if self.status == 1 && crate::fpu::fsub(self.time, self.now) < -0.2 {
                self.restart(pos, vel);
            }
            if matches!(self.status, 0 | 2) {
                let s = self.status;
                self.search(world, t);
                while self.status == s && self.time < crate::fpu::fadd(self.now, dt) {
                    self.search(world, t);
                }
            }
        }
    }

    /// The time to the landing, or to how far the search has got
    /// (`+0x98` − `+0xA0`; what the AI and the camera read).
    pub fn time_left(&self) -> f32 {
        self.time - self.now
    }
}

/// The finish (state 10, `0x12C5C8`/`0x12C678`, its object at
/// `machine+0x360`): the rider brakes to a stop and stands.
#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, Copy, PartialEq)]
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
/// `0x313978` takes it): skating ([`Board::skate`]).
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

/// On a rail (`docs/code/rails.md`): the rail last found and where along
/// it, the way the board travels along it, and the rail step's state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grind {
    pub rail: usize,
    pub s: f32,
    /// The rail's direction the board travels (`+0x00`).
    pub dir: Vec3,
    /// Seconds on the rail (`+0x14`).
    pub time: f32,
    /// The rider's tilt about the rail (`+0x10`, rad), and the offset's share
    /// that sets it, −1 to 1 (`+0x18`; the grind anim's blend follows it).
    pub tilt: f32,
    pub share: f32,
    /// The rider's yaw against the rail, from the catch (`+0x1C`).
    pub yaw: f32,
    /// The grind stance (`Rider+0x328`): 1 nose first, 2 tail first, 3 and 4
    /// across the rail.
    pub stance: u8,
    /// Caught from the air: the catch anim plays first.
    pub from_air: bool,
}

/// Each character's size in hundredths (the character table `charDB.dbl`'s
/// `+0x48`), Moby to Viggo: the model's scale (`+0x140`, `rider_size`
/// `0x14EFA8`) is it × 0.01, for the AI riders as for the player (trace 6's
/// six riders all held their character's). It scales the pose, the
/// spring's lengths and the lean's shift.
pub const SIZES: [u8; 10] = [94, 80, 83, 85, 85, 70, 96, 100, 92, 89];

/// The size an override character gives its rider (`rider_size`
/// `0x14EFA8`, by the slot's override, `0x14A0B0`): 10 Brodi 0.98, 11 Eddie
/// and 14 Marisol 0.85, 13, 18, 19, 21 1.0, 15 Marty and 17 0.75, 20 1.2,
/// 22 and 23 1.3, 26 1.5, 28 0.7, 29 2.0, any other 0.9; none for no
/// override (0), whose rider takes its character's ([`SIZES`]). The game
/// skips the player's override in World Circuit (slot 0 with the set-up's
/// mode 0), which the caller decides.
pub fn override_size(kind: i32) -> Option<f32> {
    Some(match kind {
        0 => return None,
        10 => 0.98,
        11 | 14 => 0.85,
        13 | 18 | 19 | 21 => 1.0,
        15 | 17 => 0.75,
        20 => 1.2,
        22 | 23 => 1.3,
        26 => 1.5,
        28 => 0.7,
        29 => 2.0,
        _ => 0.9,
    })
}

/// The catch anims' length (anims 0x44–0x46, 26 frames: 25 × 1/30 as the
/// game takes it, toward zero), after which the grind anims play.
pub const CATCH_TIME: f32 = 25.0 * crate::anim::FRAME_TIME;

impl Board {
    /// A board at rest on the ground below `pos` (searched from 10 m above to
    /// 100 m below), nose along `heading`. In the air if there is no ground.
    pub fn spawn(world: &CollisionWorld, pos: Vec3, heading: Vec3) -> Self {
        Board::spawn_below(world, pos, heading, 1000.0)
    }

    /// As [`Board::spawn`], searching from `above` cm over `pos`: a start slot
    /// lies on the snow, often under a roof (Snow Jam's press tower is 10 m up).
    pub fn spawn_below(world: &CollisionWorld, pos: Vec3, heading: Vec3, above: f32) -> Self {
        let mut b = Board::fresh(pos, heading);
        if let Some(hit) = world.raycast(pos + Vec3::Z * above, Vec3::NEG_Z, above + 10_000.0) {
            b.pos = hit.point;
            b.normal = hit.normal;
            b.grounded = true;
            b.surface = world.tris[hit.tri as usize].surface;
            b.heading = flatten(b.heading, b.normal).unwrap_or(b.heading);
            b.set_ground_side();
        }
        // Its near set, as `rider_setup` gathers it.
        b.mark_bounds();
        b.gather_near(world);
        b
    }

    /// Placed (`rider_place`, `0x11D660`, with a height ≥ 0): the ground
    /// from one segment up from 70 m below `point` to 2 m above it (query
    /// kind 2, onto the curved patch), the hit nearest 0.979 of the way
    /// (50 cm above `point`) winning, and the rider `height` over it, or
    /// over `point` with no hit; its frame turned from upright onto the
    /// ground's normal, the nose along `dir` seen from above; the surface
    /// (`+0x438`) and the height (`+0x454`) 0 (`0x11DAE0`), whatever the
    /// ground, until the next probe. Its box
    /// there (`rider_bounds`, the frame's up the ground's normal) and its
    /// near set gathered in it (`world_collect_near`), its patch caches
    /// clear.
    pub fn placed(world: &CollisionWorld, point: Vec3, dir: Vec3, height: f32) -> Self {
        const BELOW: f32 = 7000.0;
        const LEN: f32 = BELOW + 200.0;
        let mut hits = Vec::new();
        world.raycast_all_surface(point - Vec3::Z * BELOW, Vec3::Z, LEN, &mut hits);
        // One a patch (`world_query_pick`, no cache).
        world.one_hit_a_patch(&mut hits);
        let off = |h: &Hit| (h.t / LEN - 0.979_166_7).abs();
        // At equal distance an instance's hit beats the terrain's.
        let hit = hits.iter().min_by(|a, b| off(a).total_cmp(&off(b)).then_with(|| world.source(b.tri).is_some().cmp(&world.source(a.tri).is_some())));
        let flat = Vec3::new(dir.x, dir.y, 0.0).normalize_or(Vec3::X);
        let mut b = Board::fresh(point, flat);
        let n = hit.map_or(Vec3::Z, |h| h.outward);
        if let Some(hit) = hit {
            (b.pos, b.normal, b.grounded) = (hit.point, hit.outward, true);
        }
        // The frame in the game's arithmetic (`0x11D6E4`–`0x11D9F0`): the
        // yaw θ = atan2(dir.y, dir.x) (inline about `math_atan`), the root
        // (0, 0, sin, cos)((θ − π/2) / 2) (`math_sincos`); then, past
        // 0.001, turned before by the shortest rotation from Z onto the
        // normal: its axis Z × n over its length (`vsqrt`, `vdiv`), its
        // angle `math_asin` of the length held to 1; `rider_sync_frame`.
        {
            use crate::fpu::{asin, atan2, cross3, dot3, fsub, mul, quat_mul, scale3, sincos, sqrt, vrecip};
            let theta = atan2(dir.y, dir.x);
            let (s, c) = sincos(mul(fsub(theta, 1.570_796_4), 0.5));
            let mut q = Vec4::new(mul(s, 0.0), mul(s, 0.0), mul(s, 1.0), c);
            let a = cross3(Vec3::Z, n);
            let len = sqrt(dot3(a, a));
            if 0.001 < len {
                let a = scale3(a, vrecip(len));
                let (s, c) = sincos(mul(asin(len.min(1.0)), 0.5));
                q = quat_mul(Vec4::new(mul(s, a.x), mul(s, a.y), mul(s, a.z), c), q);
            }
            b.sync_frame(Quat::from_vec4(q));
        }
        b.set_ground_side();
        if height > 0.0 {
            // `vmulx` of Z by the height, `vadd`.
            b.pos = crate::fpu::add3(b.pos, crate::fpu::scale3(Vec3::Z, height));
            b.grounded = false;
        }
        b.ground_point = b.pos;
        b.bounds = crate::collide::rider_bounds(b.pos, b.heading.cross(b.normal), b.heading, b.normal);
        b.gather_near(world);
        b
    }

    /// A board at `pos`, at rest in the air, nose along `heading`.
    pub fn fresh(pos: Vec3, heading: Vec3) -> Self {
        Board {
            pos,
            no_knockdowns: false,
            recover_difficulty: 1,
            ground_side: Vec3::Z.cross(heading).normalize_or(Vec3::Y),
            ground_fwd: heading.normalize_or(Vec3::X),
            vel: Vec3::ZERO,
            heading: heading.normalize_or(Vec3::X),
            normal: Vec3::Z,
            up: Vec3::Z,
            rot: None,
            grounded: false,
            air_time: 0.0,
            ground_time: 0.0,
            charge: 0.0,
            lean: Lean::default(),
            crouch: Smoothed::default(),
            brake: Smoothed::default(),
            cap: surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed()),
            skate: None,
            flourish: None,
            boost: 0.0,
            speed_boost: 0.0,
            trick_boost: 0.0,
            trick_level: 0,
            lets_go: true,
            boost_cap: 4000.0,
            heading_pull: 0.18,
            boost_pull: 0.015,
            code: crate::button_code::ButtonCode::default(),
            held_on: false,
            surface: 0,
            location: 0,
            section: ssx3_formats::world::sections::DEBUG_TRACK,
            ground_flags: 0,
            ground_patch: None,
            ground_point: pos,
            ground_vel: Vec3::ZERO,
            rail: None,
            goofy: false,
            switch: false,
            character: 0,
            stats: Stats::default(),
            ground_spin: 0.0,
            kick: 0.0,
            launch: Vec3::X,
            reset: None,
            reset_input_entry: false,
            near_path: false,
            finished: false,
            finish: None,
            landing_clip: None,
            landing_id: None,
            landing_anim: None,
            landing: None,
            drop: 0.0,
            body: None,
            hips: None,
            tree: None,
            tree_at: Vec3::ZERO,
            hips_at: None,
            child_at: None,
            human: false,
            index: 0,
            bounds: crate::collide::rider_bounds(pos, Vec3::Z.cross(heading).normalize_or(Vec3::Y), heading.normalize_or(Vec3::X), Vec3::Z),
            near: crate::collide::NearSet::default(),
            segment_cache: crate::collide::PatchCache::default(),
            body_cache: crate::collide::PatchCache::default(),
            outfit_size: None,
            last_wall: Vec3::ZERO,
            wall_count: 0.0,
            checked_airborne: false,
            object_count: 0.0,
            ticks: 0,
            // `ground_new`: `+0x14` 0.
            left_ground: 0,
            touched: 0,
            prev_normal: Vec3::Z,
            probe_lateral: 0.0,
            crash: None,
            balance: Smoothed::default(),
            grind_lean: Smoothed::default(),
            pitch: Smoothed::default(),
            align: Smoothed::default(),
            chatter: 0.0,
            raise: 0.0,
            // `rider_place` (`0x11D660`): the reach at 1, held.
            reach: Smoothed { value: 1.0, target: 1.0, rate: 0.0 },
            drawn: [0.0; 2],
            air_posed: false,
            rail_block: false,
            press: 0,
            air_press: 0,
            tumble_stop: false,
            uber_grind: false,
            press_lean: 0.5,
            ollie_out: false,
            press_entered: false,
            rail_spin: false,
            catch_anim: None,
            fight: None,
            ollies: 0,
            crash_move: None,
            crash_root: None,
            last_frame: None,
            attacking: false,
            fall_attacks: false,
            riding_state: false,
            fall_state: false,
            wobble: None,
            hit_by: None,
            time_scale: 1.0,
            spring: [0.425, 2.128_546],
            height: 0.0,
            ground_post: false,
            bone_at: None,
            drawn_share: 0.0,
            exit_share: 0.0,
            hips_pivot: Vec3::ZERO,
            boost_last: 0.0,
            jump_held: false,
            gate: None,
            stall: None,
            falling: false,
            fall_wait: 0,
            crouch_air: false,
            predicted: None,
            before_physics: (Vec3::X, Vec3::Z, Vec3::ZERO, None),
            air_post: false,
            air_exited: false,
            tumble_post: None,
            puffs: Vec::new(),
            lost_board: None,
            pushes: Vec::new(),
            hit_instances: Vec::new(),
            anim_rate: 1.0,
            rail_post: None,
            rail_normal: Vec3::Z,
            caught_now: false,
            caught_from: None,
            rail_stuck: (Vec3::ZERO, 0.0),
            tumble_air: false,
            posed_at: Vec3::ZERO,
            board_rot: None,
            model_rot: None,
            drawn_up: None,
            model_at: None,
            posed_bones: None,
            ik_weight: 1.0,
            predictor: Predictor::default(),
            air_spinning: false,
            from_arc: false,
            rail_off: None,
            grind_kept: 0,
            anim_roots: Vec::new(),
            crouch_entered: false,
            fall_grab: (false, None),
            fall_lead: None,
            turning: None,
            snow_last: false,
            ride_first: false,
            jump_latch: 0,
            rail_crouch: false,
            rail_handing_over: false,
            got_up: false,
            board_normal: Vec3::Z,
            board_normal_set: false,
            grabbing: false,
            line_dir: None,
            line_angle: None,
            bone: None,
        }
    }

    pub fn speed(&self) -> f32 {
        self.vel.length()
    }

    /// `rider_on_ground` (`0x1231A8`): physics mode 0, or tumbling (mode 2)
    /// with the tumble object's "in the air" (`machine+0x30`) clear, in any
    /// phase of the crash. Not on a rail, held, or in a stall's arc.
    pub fn on_ground(&self) -> bool {
        use crate::board::Mode;
        match self.physics_mode() {
            Mode::Ground => true,
            Mode::Tumble => !self.tumble_air,
            _ => false,
        }
    }

    /// The physics mode (`rider_physics_mode`, `0x11FE98`): tumbling in a
    /// crash, every phase (`rider_crash` sets mode 2; trace 7 has it through
    /// phases 0–3), held at the gate or in a reset, a stall's arc, on a
    /// rail, in the air, else on the ground.
    pub fn physics_mode(&self) -> crate::board::Mode {
        use crate::board::Mode;
        if self.crash.is_some() {
            Mode::Tumble
        } else if self.gate.is_some_and(|g| !g.out) || self.reset.is_some() {
            Mode::Frozen
        } else if self.stall.is_some_and(|s| !s.off) {
            Mode::Arc
        } else if self.rail.is_some() {
            Mode::Rail
        } else if !self.grounded {
            Mode::Air
        } else {
            Mode::Ground
        }
    }

    /// The speed cap (`rider_speed_cap`, `0x11B3F8`, at the tick's start,
    /// by the physics mode, crouch, boost and stance the last tick left):
    /// in the air 3,333.3 cm/s; otherwise toward its target by 10% of the
    /// gap a 60 Hz step rising, 3% falling. Riding the target is the
    /// surface's row and the crouch's; in the other modes (a crash, a rail,
    /// the gate or a reset, a stall's arc) the fastest row, crouched. Switch
    /// without boost × 0.98. Past trick level 10 with boost (the button
    /// code's level 11) at least `+0x30C`.
    fn speed_cap_step(&mut self, t: &Tuning) {
        // A rail caught at this state step's start: the tick began in the
        // mode it was caught from.
        let mode = self.caught_from.unwrap_or(self.physics_mode());
        if mode == crate::board::Mode::Air {
            self.cap = t.speed_cap;
        } else {
            self.speed_cap_toward(mode);
        }
        // Past level 10 with a boost (the button code's), at least
        // `+0x30C` (`0x11B628`, the air's too).
        if self.trick_level >= 11 && self.boost_last > 0.0 {
            self.cap = self.boost_cap.max(self.cap);
        }
    }

    /// [`Board::speed_cap_step`] off the air: the cap toward its target.
    fn speed_cap_toward(&mut self, mode: crate::board::Mode) {
        use crate::board::Mode;
        let level = boost_level(self.boost_last);
        let target = if mode == Mode::Ground { surface::cap_target(surface::surface(self.surface), self.crouch.value, level, self.stats.speed()) } else { surface::cap_off_ground(level, self.stats.speed()) };
        let switched = self.switch && self.boost_last <= 0.0;
        let target = if switched { crate::fpu::mul(target, 0.98) } else { target };
        // A tenth of the gap a tick rising, 3% falling, whatever the time
        // scale (`0x11B5FC`–`0x11B624`, in the EE's arithmetic).
        let keep: f32 = if target < self.cap { 0.97 } else { 0.9 };
        self.cap = crate::fpu::fadd(crate::fpu::mul(crate::fpu::fsub(1.0, keep), target), crate::fpu::mul(keep, self.cap));
    }

    /// The landing predictor started from here (`0x1135B8`: at every
    /// takeoff and change of physics mode), nothing searched yet.
    pub fn predict(&mut self) {
        self.predictor = Predictor::start(self.pos, self.vel);
        self.sync_prediction();
    }

    /// As [`Board::predict`] but from 5 cm above the root, then up to
    /// `searches` stretches searched at once (`0x139548`, the drop from a
    /// stall spot: 8).
    pub fn predict_ahead(&mut self, world: &CollisionWorld, t: &Tuning, searches: usize) {
        self.predictor = Predictor::start(self.pos + Vec3::Z * 5.0, self.vel);
        for _ in 0..searches {
            if self.predictor.status != 0 {
                break;
            }
            self.predictor.search(world, t);
        }
        self.sync_prediction();
    }

    /// The landing as found: its air time, normal, direction and surface.
    fn sync_prediction(&mut self) {
        let p = &self.predictor;
        (self.landing, self.predicted) = if p.status == 1 { (Some(p.time), Some((p.normal, p.dir, p.surface))) } else { (None, None) };
    }

    /// Turning toward the landing (`ride_air_step` step 4): with a landing
    /// predicted on a patch whose flags have bit 3, not on surface 0x12 nor
    /// an instance (flags 0xFFFF; the surface record's float 17, a reset
    /// surface, is never set in a race), [`Board::air_orient`] at most
    /// 1.396 rad/s. Only the up turns, unless the landing is steep (its
    /// normal's z under 0.3) or the flight left a stall's arc, and never
    /// while spinning (the adjustment past 5°); then the forward also turns
    /// onto the landing's direction (or its reverse, whichever is nearer).
    fn orient_to_landing(&mut self) {
        let p = &self.predictor;
        if !matches!(p.status, 1 | 3) || p.surface == 0x12 || p.flags == 0xFFFF || p.flags & 8 == 0 {
            return;
        }
        let (n, d) = (p.normal, p.dir);
        // The direction's test (`0x139BE4`) sums the VU0's lanes.
        let dir = if !self.air_spinning && (n.z < 0.3 || self.from_arc) {
            if crate::fpu::dot3(d, self.heading) < 0.0 { crate::fpu::scale3(d, -1.0) } else { d }
        } else {
            Vec3::ZERO
        };
        // `air_orient` turns the root quaternion +0x120, independently
        // of the drawn-up copy that `ride_air_step` left in +0x370, at
        // most 1.3962636 rad/s × the time scale (`gp−0x71C8`).
        self.air_orient_root(n, dir, self.landing_fraction(), crate::fpu::mul(self.time_scale, 1.396_263_6));
    }

    /// The tumble's turn toward the landing (`phys_tumble_air`, `0x137750`):
    /// `air_orient` on the root ([`Board::air_orient_root`]) onto the
    /// predictor's normal and direction (`+0x10`, `+0x20`), at most the
    /// time scale × 6.63 rad/s (`mul.s`), whatever the surface.
    fn tumble_orient(&mut self) {
        let p = &self.predictor;
        if !matches!(p.status, 1 | 3) {
            return;
        }
        let (n, d) = (p.normal, p.dir);
        self.air_orient_root(n, d, self.landing_fraction(), crate::fpu::mul(self.time_scale, 6.632_251_7));
    }

    /// The share of the turn left a second (`ride_air_step`, `0x139B14`):
    /// the time scale over the time to the landing (`div.s`), or the time
    /// scale × 59.999996 (`gp−0x71CC`) once less than 0.016666668 is left
    /// (or it's past).
    fn landing_fraction(&self) -> f32 {
        let left = crate::fpu::fsub(self.predictor.time, self.predictor.now);
        if 0.016_666_668 <= left { crate::fpu::fdiv(self.time_scale, left) } else { crate::fpu::mul(self.time_scale, 59.999_996) }
    }

    /// `rider_wall_turn_check` (`0x114DB8`): with a landing predicted, the
    /// rider would come down facing against it. N and D are the landing's
    /// normal and direction (on surface 0x12 the rider's up and velocity);
    /// with the rider's up on N's side, its forward along the velocity at
    /// most 277.8 cm/s and along N at most 0.9, and the forward in N's plane
    /// not along D's part in it.
    /// `rider_wall_turn` (`0x1065B0`), on the ground against a wall or an
    /// object with normal `n`: with t = up × n (normalised) and w = up × t
    /// (into it), the heading's angle θ from w toward t; it turns about the
    /// up away from the wall, at most 20° a call, until |θ| reaches 110°.
    ///
    /// Op by op (`0x1065CC`–`0x106808`): the up is the frame's (`+0x1C0`),
    /// t by `vopmula`/`vopmsub` and `vrsqrt` (the zero vector staying zero:
    /// the VU0's 1/√0 is its largest float), θ = atan2(forward · t,
    /// forward · w) with the frame's forward (`+0x1B0`); the turn r goes
    /// on the root's rotation on the right, q ⊗ (up × sin(−r/2), cos(−r/2))
    /// (`math_sincos`), and every caller then `rider_sync_frame`s it,
    /// which this does.
    pub fn wall_turn(&mut self, n: Vec3) {
        use crate::fpu::{atan2, cross3, dot3, fsub, mul, quat_mul, scale3, sincos, vrsqrt};
        const TURNED: f32 = 1.919_862_4;
        const STEP: f32 = 0.349_065_9;
        let up = self.up;
        let t = cross3(up, n);
        let tt = dot3(t, t);
        let t = if tt == 0.0 { Vec3::ZERO } else { scale3(t, vrsqrt(tt)) };
        let w = cross3(up, t);
        let theta = atan2(dot3(self.heading, t), dot3(self.heading, w));
        let r = if 0.0 < theta {
            let f = fsub(TURNED, theta);
            if 0.0 <= f { f.min(STEP) } else { 0.0 }
        } else {
            let f = fsub(-TURNED, theta);
            if -STEP <= f { f.min(0.0) } else { -STEP }
        };
        let mut q = Vec4::from(self.frame_quat());
        if r != 0.0 {
            let (s, c) = sincos(mul(-r, 0.5));
            q = quat_mul(q, Vec4::new(mul(s, up.x), mul(s, up.y), mul(s, up.z), c));
        }
        self.sync_frame(Quat::from_vec4(q));
    }

    /// The wall turn on the frame (`rider_wall_turn_check` turning,
    /// `0x114DB8`): the root moves by twice the hips bone's local
    /// translation (× the model's scale, its height dropped) turned by the
    /// root's rotation (`+0x120`: along its side and forward), the stance
    /// switches (`rider_switch_stance`; the root itself doesn't turn, so
    /// with the π the air adds to the drawn spin the drawn rider turns round
    /// to face the landing) and the predictor starts again from there. The
    /// game turns the model round in its root bones (`anim_turn_roots`), so
    /// its hips' translation holds that turn, as the pose's pivot does.
    pub fn wall_turn_round(&mut self) {
        // In the game's arithmetic (`0x115030`–`0x115120`): the hips' local
        // place (the stance's half turn of the roots in it) with its height
        // 0, × 2 (`vmulx`), turned by the root's rotation, added to the
        // place; then `rider_sync_frame` on the rotation as it stands.
        use crate::fpu::{add3, quat_rotate, scale3};
        let h = self.hips_pivot;
        let h = Vec3::new(h.x, h.y, 0.0);
        let q = Vec4::from(self.frame_quat());
        self.pos = add3(self.pos, quat_rotate(q, scale3(h, 2.0)));
        self.sync_frame(Quat::from_vec4(q));
        self.switch_stance();
        self.predict();
    }

    /// `rider_wall_turn_check` (`0x114DB8`): with a landing predicted (N
    /// its normal, D its direction; on surface 0x12 the drawn up and the
    /// velocity), whether the drawn rider (`Rider+0x180` up, `+0x170`
    /// forward: the last pose's, the trick's rotation in it) would come down
    /// facing against the landing (the last pose's matrix, the lean's tilt
    /// in it; without a pose, the frame turned by the drawn rotation): up
    /// on N's side, forward along the
    /// velocity at most 277.8 cm/s and along N at most 0.9, and its part in
    /// N's plane not along D's. The game's air state checks before the
    /// physics, so the frame, velocity and landing are those before this
    /// step's ([`Board::before_physics`]).
    pub fn wall_turn_check(&self) -> bool {
        let (heading, normal, vel, predicted) = self.before_physics;
        let Some((n, d, surface)) = predicted else { return false };
        let drawn = self.model_rot.map_or_else(|| crate::crash::Axes::drawn(heading, normal, self.drawn[0], self.drawn[1], self.drawn_share), crate::crash::Axes::model);
        let up = drawn.up;
        let (n, d) = if surface == 0x12 { (up, vel) } else { (n, d) };
        let fwd = drawn.forward;
        if up.dot(n) < 0.0 || fwd.dot(vel) > 277.777_77 {
            return false;
        }
        let g = fwd.dot(n);
        if g > 0.9 {
            return false;
        }
        // (A direction with no part in the plane would make the game's
        // normalising divide by zero: no turn.)
        let (a, b) = (fwd - n * g, d - n * d.dot(n));
        a.length() > 1e-3 && b.length() > 1e-3 && a.dot(b) <= 0.0
    }

    /// The ground spin's step (`ride_ground_step`, after the turn): the angle
    /// θ from the board's nose to its travel in the ground plane (from its
    /// tail with the stance flag) sets what's left to turn in the spin's
    /// direction to the next line-up, nose or tail (π − θ the spin's way,
    /// else back by θ); while the spin is faster than π rad/s it's half a
    /// turn more, the spin easing off by 8.2 rad/s². Within 15° the spin
    /// stops; otherwise the board turns by what's left × 8.2 / (π/4) rad/s,
    /// at most 8.2, combined with the ordinary `turn`.
    ///
    /// Op by op (`0x13E710`–`0x13EA64`): the velocity's part in the ground
    /// plane (`v − n (v · n)`, the VU0's), θ = atan2 of its dots with the
    /// ground's side and forward as the last probe left them (`+0x3B0`,
    /// `+0x3A0`; both negated with the stance flag); the wrap of π − θ by
    /// (a × 0.15915494 + 0.5) floored (`cvt.w.s`, less 1 when above) ×
    /// 6.2831855; the rate's share × (8.203049 / 0.78539824), held to
    /// ±8.203049, × −dt; all in the EE's `add.s`/`mul.s`/`div.s`.
    fn spin_on(&mut self, turn: f32, v: Vec3, n: Vec3, dt: f32) -> f32 {
        use crate::fpu::{dot3, fadd, fdiv, fsub, mul, scale3, sub3};
        const RATE: f32 = 8.203_049;
        let s = self.ground_spin;
        if s == 0.0 {
            return turn;
        }
        let rel = sub3(v, scale3(n, dot3(v, n)));
        let (x, y) = (dot3(rel, self.ground_fwd), dot3(rel, self.ground_side));
        let (x, y) = if self.stance() { (-x, -y) } else { (x, y) };
        let theta = crate::fpu::atan2(y, x);
        let mut left = if 0.0 < mul(theta, s) {
            let a = fsub(PI, theta);
            let k = fadd(mul(a, 0.159_154_94), 0.5);
            let mut f = k.trunc();
            if k < f {
                f = fsub(f, 1.0);
            }
            fsub(a, mul(f, 6.283_185_5))
        } else {
            -theta
        };
        if PI < s.abs() {
            left = if left < 0.0 { fadd(left, -PI) } else { fadd(left, PI) };
            let step = mul(RATE, dt);
            self.ground_spin = if step < s {
                fsub(s, step)
            } else if s < -step {
                fadd(s, step)
            } else {
                0.0
            };
        }
        if left.abs() < 0.261_799_42 {
            self.ground_spin = 0.0;
            return turn;
        }
        let rate = mul(left, fdiv(RATE, 0.785_398_24));
        let rate = if -RATE <= rate { rate.min(RATE) } else { -RATE };
        let spin = mul(-dt, rate);
        if spin < 0.0 && turn < 0.0 {
            turn.min(spin)
        } else if 0.0 < spin && 0.0 < turn {
            turn.max(spin)
        } else {
            fadd(turn, spin)
        }
    }

    /// The stance flag (`Rider+0x320`): goofy and not switch, or regular and
    /// switch. It mirrors the clips, turns the model round on the board, and
    /// mirrors the side of the spins and leans the anims read.
    pub fn stance(&self) -> bool {
        self.goofy != self.switch
    }

    /// `Rider+0x330`, the board press: the press state's end, or outside it
    /// the one the air state left ([`Board::air_press`]); 0 none, 1 the
    /// nose, 2 the tail.
    pub fn press_side(&self) -> u8 {
        if self.press != 0 { self.press } else { self.air_press }
    }

    /// Turns the stance round (`rider_switch_stance`, `0x115168`): the board's
    /// frame turns 180° about the ground's normal, so its nose leads again,
    /// while the drawn rider stays as it was (the game turns the model's root
    /// round and mirrors its anims); the lean and brake change sides with it.
    /// The ground's frame from the normal and the frame's forward
    /// (`ground_probe`, `rider_place`: `+0x3A0` the forward made square to
    /// the normal, `+0x3B0` the normal × it).
    ///
    /// In VU0's arithmetic (`0x13D688`–`0x13D74C`): the forward less the
    /// normal × their dot product, normalised by `vrsqrt`; the side the
    /// normal × it by `vopmula`/`vopmsub`, not normalised.
    pub fn set_ground_side(&mut self) {
        use crate::fpu::{add, div, mul, sqrt, sub};
        let (f, n) = (self.heading, self.normal);
        let dot = |a: Vec3, b: Vec3| add(add(mul(a.x, b.x), mul(a.y, b.y)), mul(a.z, b.z));
        let d = dot(f, n);
        let g = Vec3::new(sub(f.x, mul(n.x, d)), sub(f.y, mul(n.y, d)), sub(f.z, mul(n.z, d)));
        let len2 = dot(g, g);
        if len2 == 0.0 {
            return;
        }
        let q = div(1.0, sqrt(len2));
        let g = Vec3::new(mul(g.x, q), mul(g.y, q), mul(g.z, q));
        self.ground_fwd = g;
        self.ground_side = Vec3::new(sub(mul(n.y, g.z), mul(g.y, n.z)), sub(mul(n.z, g.x), mul(g.z, n.x)), sub(mul(n.x, g.y), mul(g.x, n.y)));
    }

    /// Riding switch (`rider_switch_if_backwards`, `0x114CC0`): the root
    /// turns 180° about the frame's up ((up, 0) ⊗ q in the VU0's order,
    /// `rider_sync_frame`), then the stance switches.
    pub fn turn_round(&mut self) {
        self.half_turn();
    }

    /// `rider_switch_stance` (`0x115168`): the stance flag toggled (the
    /// model turned round in the frame, its clips mirrored), the ground's
    /// forward and side negated, and the values below. The root stays: the
    /// riding switch turns it first ([`Board::turn_round`]), the air's wall
    /// turn doesn't.
    pub fn switch_stance(&mut self) {
        self.ground_side = -self.ground_side;
        self.ground_fwd = -self.ground_fwd;
        self.switch = !self.switch;
        // `rider_switch_stance` (`0x115168`) negates the values and aims,
        // not the rates, of the lean, the anim lean, the pitch, the brake
        // and the press's pivot (the press's own, [`crate::press`]).
        self.lean.value = -self.lean.value;
        self.lean.target = -self.lean.target;
        self.lean.anim = -self.lean.anim;
        self.lean.anim_target = -self.lean.anim_target;
        self.pitch.value = -self.pitch.value;
        self.pitch.target = -self.pitch.target;
        self.brake.value = -self.brake.value;
        self.brake.target = -self.brake.target;
    }

    /// The rider's box (`rider_bounds`, `0x11E150`) about its root with its
    /// frame's side, forward and up as they stand, as each post-step takes
    /// it ([`Board::air_post_step`], [`Board::ground_post_step`]).
    pub fn mark_bounds(&mut self) {
        let forward = self.frame_forward();
        self.bounds = crate::collide::rider_bounds(self.pos, forward.cross(self.up), forward, self.up);
    }

    /// Gathers the rider's near set in its box (`world_collect_near`,
    /// `0x332880`, on `Rider+0x860` with `+0x400`).
    pub fn gather_near(&mut self, world: &CollisionWorld) {
        world.gather_near(self.bounds.0, self.bounds.1, &mut self.near);
    }

    /// The near set's part of the tick's begin (`rider_tick_begin`,
    /// `0x120F20`): gathered again in the box the last post-step left when
    /// the tick (`game_tick`) and the rider's index agree modulo 3, or when
    /// an object has left the octree since it was gathered. (The game also
    /// gathers it every tick while the mission recorder records or plays,
    /// `playback_is_recording` `0x1448A8`, which never happens in retail.)
    pub fn tick_begin(&mut self, world: &CollisionWorld, tick: i64) {
        if tick.rem_euclid(3) == i64::from(self.index % 3) || self.near.gathered_at != world.removals() {
            self.gather_near(world);
        }
    }

    /// The end of the ground's post-step (`ground_post_step`, `0x13F178`),
    /// after the step and the contacts with objects and riders: the speed
    /// held to the cap again (the step's own hold comes before its forces).
    pub fn post_step(&mut self) {
        self.tumble_stop();
        if self.rail_post.is_some() {
            // The rail's post-step ends (`0x13BFA8`): off the rail, and
            // still in mode 4 (no crash in its contacts), mode 1, whose
            // entry starts the landing's search (`air_enter`); then the
            // speed held to the cap, on the rail or off it.
            if self.rail.is_none() && self.crash.is_none() {
                self.predict();
            }
            self.hold_to_cap();
            return;
        }
        // The ground's post-step ends with the speed held to the cap, in
        // the game's arithmetic (`0x13F358`–`0x13F3A8`): the VU0's length,
        // the EE's quotient, `vmulx`.
        if self.ground_post {
            use crate::fpu::{fdiv, scale3, vlen};
            let speed = vlen(self.vel);
            if self.cap < speed {
                self.vel = scale3(self.vel, fdiv(self.cap, speed));
            }
        }
    }

    /// The tumble on the ground stops below 50 cm/s once its contacts are
    /// done (`tumble_ground_post`, `0x138640`).
    fn tumble_stop(&mut self) {
        if std::mem::take(&mut self.tumble_stop) && self.vel.length() < 50.0 {
            self.vel = Vec3::ZERO;
        }
    }

    /// Coming on to the ground (physics mode 0, `ground_enter`, `0x13C7A8`)
    /// on step `tick`: the spring's lengths set to the surface's (× the
    /// model's scale), and the speed lost by the steps since leaving it
    /// ([`Board::step_physics`]).
    fn ground_enter(&mut self, tick: i32) {
        (self.touched, self.chatter) = (tick, 0.0);
        let su = surface::surface(self.surface);
        let size = self.size();
        // `mul.s`, and the velocity × the factor by `vmulx`.
        self.spring = [crate::fpu::mul(size, su.spring[0]), crate::fpu::mul(size, su.spring[1])];
        self.vel = crate::fpu::scale3(self.vel, ground_return_factor(tick - self.left_ground));
    }

    /// A clean touchdown on the ground (`air_touchdown` setting physics
    /// mode 0, after it has taken the speed into the ground): mode 0's
    /// entry ([`Board::ground_enter`]) on the step just taken, in its
    /// post-step (the step count has moved on). Called by whoever decides
    /// the touchdown is no crash ([`crate::trick::Tricks`], `ride-sim`);
    /// once a step.
    pub fn touchdown_enter(&mut self) {
        let tick = self.ticks - 1;
        if self.grounded && self.rail.is_none() && self.crash.is_none() && self.touched != tick {
            self.ground_enter(tick);
        }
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
        self.reset_input_entry = false;
        self.leave_rail();
        (self.rail_off, self.grind_kept) = (None, 0);
        (self.crash, self.stall, self.gate, self.fight, self.wobble, self.finish) = (None, None, None, None, None, None);
        (self.boost, self.charge, self.falling, self.crouch_air, self.fall_wait) = (0.0, 0.0, false, false, 0);
        (self.speed_boost, self.trick_boost) = (0.0, 0.0);
        self.reset = Some(Reset { kind, progress: 0.0 });
    }

    /// Out of a crash or a reset at once (resyncing to a game that rides
    /// on, `ssx3_race::replay`): their objects gone, nothing else stepped.
    pub fn clear_down(&mut self) {
        (self.crash, self.reset, self.crash_move, self.tumble_post) = (None, None, None, None);
        self.reset_input_entry = false;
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
        self.reset_input_entry = true;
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
            self.left_ground = if self.left_ground == -1 { now - 500 } else { now };
        }
        self.touched = now;
        self.vel = crate::fpu::scale3(self.vel, ground_return_factor(now - self.left_ground));
        let speed = self.speed();
        let mut b = Board::placed(world, point, dir, 0.0);
        (b.goofy, b.character, b.time_scale, b.kick, b.launch, b.reset, b.human, b.tumble_air, b.index) = (self.goofy, self.character, self.time_scale, self.kick, self.launch, self.reset, self.human, self.tumble_air, self.index);
        // What isn't the rider's riding state goes on too: its stats (the
        // profile's, which the getters read each time), its outfit's size,
        // the rules' and cheats' (No Knockdowns, the recover difficulty
        // `+0xB20`) and the course's section.
        (b.stats, b.outfit_size, b.no_knockdowns, b.recover_difficulty, b.section) = (self.stats, self.outfit_size, self.no_knockdowns, self.recover_difficulty, self.section);
        // The step count and the ground object's leave and touch ticks
        // (`+0x14`, `+0x10`) go on: `rider_place` and the machine's reset
        // (`0x111890`) leave them.
        (b.ticks, b.left_ground, b.touched) = (self.ticks, self.left_ground, self.touched);
        // The button code and `+0x308` (`rider_place` leaves them).
        (b.code, b.lets_go) = (self.code, self.lets_go);
        // `rider_place` clears `+0x2DC`, `+0x2E0` and the boost `+0x2FC` but
        // leaves the speed cap (`+0x2E4`) and the boost pads' times
        // (`+0x2E8`, `+0x2EC`).
        (b.cap, b.speed_boost, b.trick_boost) = (self.cap, self.speed_boost, self.trick_boost);
        b.vel = b.heading * speed;
        *self = b;
    }

    /// Half way through the reset (`0x12F398` → `rider_place` with 200 cm,
    /// then `0x11DF18`): 2 m over the ground at `point` ([`Board::placed`]),
    /// facing `dir` along the slope, moving forward at 833.3 cm/s level;
    /// everything else as new.
    pub fn place_on_path(&mut self, world: &CollisionWorld, point: Vec3, dir: Vec3) {
        let mut b = Board::placed(world, point, dir, 200.0);
        (b.goofy, b.character, b.time_scale, b.kick, b.launch, b.reset, b.human, b.tumble_air, b.index) = (self.goofy, self.character, self.time_scale, self.kick, self.launch, self.reset, self.human, self.tumble_air, self.index);
        // What isn't the rider's riding state goes on too: its stats (the
        // profile's, which the getters read each time), its outfit's size,
        // the rules' and cheats' (No Knockdowns, the recover difficulty
        // `+0xB20`) and the course's section.
        (b.stats, b.outfit_size, b.no_knockdowns, b.recover_difficulty, b.section) = (self.stats, self.outfit_size, self.no_knockdowns, self.recover_difficulty, self.section);
        // The step count and the ground object's leave and touch ticks
        // (`+0x14`, `+0x10`) go on: `rider_place` and the machine's reset
        // (`0x111890`) leave them.
        (b.ticks, b.left_ground, b.touched) = (self.ticks, self.left_ground, self.touched);
        // The button code and `+0x308` (`rider_place` leaves them).
        (b.code, b.lets_go) = (self.code, self.lets_go);
        // The speed cap (`+0x2E4`) goes on too (`rider_place` leaves it; the
        // reset's entry cleared the boost pads' times).
        (b.cap, b.speed_boost, b.trick_boost) = (self.cap, self.speed_boost, self.trick_boost);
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
    fn finish_controls(&mut self, dt: f32) -> Input {
        let Some(mut f) = self.finish else { return Input::default() };
        (self.lean.anim_target, self.lean.anim_rate) = (self.lean.value, 1.0 / 30.0);
        match f.phase {
            0 => {
                let backwards = self.ground_spin == 0.0 && self.grounded && self.rail.is_none() && self.brake.value == 0.0 && self.vel.dot(self.heading) <= -111.111115;
                if f.turning.is_some() || backwards {
                    if f.turning.is_none() {
                        self.turn_round();
                    }
                    let t = crate::fpu::add(f.turning.unwrap_or(0.0), crate::fpu::mul(self.anim_rate, dt));
                    f.turning = (t < FINISH_TURN_TIME).then_some(t);
                    f.braking = false;
                    self.aim_crouch(0.0, 0.0, false);
                } else if self.grounded && self.rail.is_none() {
                    f.braking = true;
                    self.lean.aim(if self.lean.value > 0.0 { 0.1 } else { -0.1 }, self.surface);
                    (self.boost, self.ground_spin) = (0.0, 0.0);
                    if self.normal.z >= 0.8 {
                        self.vel *= 0.97;
                        if self.brake.value.abs() != 1.0 && self.vel.length() >= 277.777_77 {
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
                self.lean.release(self.surface);
                self.vel *= 0.93;
                if self.brake.value.abs() < 0.2 && self.lean.value == 0.0 {
                    // Anim 4 starts at the controller's rate.
                    (f.phase, f.rate) = (2, self.anim_rate);
                }
            }
            // 2: still, the reaction playing (phase 3 once layer 1's id is
            // gone, `Race`); 3: still. In phase 2 the reaction starts at the
            // controller's rate 0.75, which is put back to 1 after
            // (`state_finish`).
            _ => {
                if f.phase == 2 {
                    self.anim_rate = 1.0;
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
        self.anim_rate = 1.0;
    }

    /// Advances `dt` seconds.
    /// Crashes with the game's anim `anim` (`0x10EB30`): off any rail, the
    /// lean, crouch, brake, boost and ground spin let go.
    /// `rider_crash`'s move of the rider's frame (`0x10EB30`): with the
    /// hips as the last pose had them (H, without the absorption's lift)
    /// and the crash anim's first frame's (S, in the model), the rider's
    /// frame becomes H ∘ S⁻¹, so the crash anim starts with its hips where
    /// they were; the lean is in it (`rider_lean` on the root first), the
    /// drawn turns none. The transform that keeps what plays where it was
    /// (`anim_transform_roots`), in the model's units.
    pub fn move_for_crash(&mut self, s: (Vec3, Quat)) -> Option<crate::anim::Root> {
        let root = self.crash_root.take();
        self.move_for_crash_root(s, root)
    }

    /// [`Board::move_for_crash`] off a rail, op by op in the VU0's
    /// arithmetic (`0x10EDD4`–`0x10F168`): S's inverse (q̄_S, −(q̄_S · t_S));
    /// q_D = q_H ⊗ q̄_S and t_D = q_H · S⁻¹.t + t_H, with H the hips' local
    /// transform (its place × the model's scale lanes; turned round by the
    /// stance flag's half turn of the roots, x and y negated and
    /// (0, 0, 1, 0) ⊗ q); the root (`root`, as `rider_crash` left it after
    /// `rider_lean`, else the frame as it stands) becomes (root.p + q · t_D,
    /// q ⊗ q_D), then `rider_sync_frame`; what plays takes
    /// (−(q̄_D · t_D), q̄_D) (`anim_transform_roots`).
    fn move_for_crash_root(&mut self, s: (Vec3, Quat), root: Option<(Vec3, Vec4)>) -> Option<crate::anim::Root> {
        use crate::fpu::{add3, quat_mul, quat_rotate, scale3};
        let f = self.last_frame?;
        let (p0, q0) = root.unwrap_or((self.pos, Vec4::from(self.frame_quat())));
        let conj = |q: Vec4| Vec4::new(-q.x, -q.y, -q.z, q.w);
        let s_inv = conj(Vec4::from(s.1));
        let s_inv_t = scale3(quat_rotate(s_inv, s.0), -1.0);
        // H as the blender left it (the stance flag's half turn of the
        // roots in it), its place × the scale's lanes.
        let (ht, hq) = (f.hips.0, Vec4::from(f.hips.1));
        let (q_d, t_d) = (quat_mul(hq, s_inv), add3(quat_rotate(hq, s_inv_t), Vec3::new(crate::fpu::mul(ht.x, f.scale), crate::fpu::mul(ht.y, f.scale), crate::fpu::mul(ht.z, f.scale))));
        let rot = quat_mul(q0, q_d);
        let pos = add3(quat_rotate(q0, t_d), p0);
        // What plays takes D⁻¹ (`anim_transform_roots`).
        let d_inv = conj(q_d);
        let keep = crate::anim::Root { offset: scale3(quat_rotate(d_inv, t_d), -1.0), rot: Quat::from_vec4(d_inv) };
        self.posed_at += pos - self.pos;
        // `rider_crash` sets the root (`+0x110`) itself, not by
        // `rider_move`: the sphere tree stays where the pose put it.
        if let Some(tree) = self.tree_now() {
            self.tree = Some(tree);
        }
        self.pos = pos;
        self.tree_at = pos;
        // H and S both hold the stance flag's half turn of the roots
        // (`anim_pose_once` plays the crash anim as the controller has it),
        // so D turns the frame round with the flag as the port's heading
        // is.
        self.sync_frame(Quat::from_vec4(rot));
        if !self.grounded {
            self.normal = self.up;
            self.predict();
        }
        (self.drawn, self.drawn_share) = ([0.0; 2], 0.0);
        Some(keep)
    }

    /// `rider_hit_wall` (`0x105D98`), in tumble mode: retain the rider's
    /// velocity after collision response for the crash state's next step.
    /// Object contact handles the airborne predictor restart separately.
    pub(crate) fn record_tumble_hit(&mut self) {
        if self.reset.is_none() && let Some(c) = &mut self.crash {
            c.record_hit(self.vel);
        }
    }

    pub fn start_crash(&mut self, anim: u16) {
        // `rider_crash` clears `Rider+0x330` (`0x10EDAC`).
        self.air_press = 0;
        // The crash state's entry (`state_crash_enter`, `0x12CA30`): a
        // category 0x16 crash (0x169) sends the board off at once with the
        // rider's velocity and no spin, from its bone as the last pose had
        // it (the leg IK's weight 0).
        if crate::crash::clip(anim).is_some_and(|c| c.category == 0x16)
            && let Some(at) = self.board_world()
        {
            self.launch_board(self.vel, Vec3::ZERO, at);
            self.ik_weight = 0.0;
        }
        // `rider_crash` first leaves the state (`0x11FEC8(rider, 0xD)`):
        // from the air's, its rotation into the frame (`state_air_exit`).
        // (Not again after the touchdown's own exit: state 0xD has none.)
        if self.physics_mode() == crate::board::Mode::Air && !self.falling && !self.crouch_air && !self.air_exited {
            self.air_exit();
        }
        // Across a rail (grind stance 3, 4) the root turns back a quarter
        // about the frame's up, what plays with it, and the controller's
        // root is none again (`0x10EBE8`–`0x10ED54`, as `rail_off_stance`
        // on the snow); the stance is 0.
        let stance = self.grind_stance();
        let stance = if matches!(stance, 3 | 4) {
            self.rail_off_roots(stance, true);
            0
        } else {
            stance
        };
        // Then `rider_lean` on the root itself, about the board root bone's
        // local place × the scale as the last blend left it (turned round
        // with the stance flag, as the roots are), and `rider_sync_frame`,
        // before the lean and the rest are cleared.
        let pivot = self.bone;
        let (p, q) = self.lean_root(self.pos, Vec4::from(self.frame_quat()), pivot);
        self.crash_root = Some((p, Vec4::from(sync_frame_of(Quat::from_vec4(q)).0)));
        // `tumble_enter` (`0x136C40`) by the mode the crash came from.
        let from_ground = self.physics_mode() == crate::board::Mode::Ground;
        self.crash_move = Some(stance);
        self.leave_rail();
        (self.rail_off, self.grind_kept) = (None, 0);
        (self.fight, self.wobble) = (None, None);
        self.crash = Some(Crash::at_rate(anim, self.anim_rate));
        self.lean = Lean::default();
        self.crouch = Smoothed::default();
        self.brake = Smoothed::default();
        self.pitch = Smoothed::default();
        (self.boost, self.charge, self.ground_spin, self.skate) = (0.0, 0.0, 0.0, None);
        (self.landing_clip, self.crouch_air, self.falling, self.fall_wait) = (None, false, false, 0);
        // `state_crash_enter`: the boost timers (`+0x2E8`, `+0x2EC`) cleared.
        (self.speed_boost, self.trick_boost) = (0.0, 0.0);
        // From the ground's mode on the ground, the velocity's part along
        // the normal taken away; from any other in the air, the flight
        // predicted (again from where the crash's move puts the rider).
        if from_ground {
            // By the VU0 (`0x136CF8`–`0x136D3C`).
            use crate::fpu::{dot3, scale3, sub3};
            self.vel = sub3(self.vel, scale3(self.normal, dot3(self.vel, self.normal)));
        } else {
            self.grounded = false;
            self.normal = self.up;
            self.predict();
        }
    }

    /// A whole step for callers that pose nothing between (the tests,
    /// the tools): the physics, then at once the air's post-step, which the
    /// race runs after the tick's pose ([`Board::step_physics`],
    /// [`Board::air_post_step`]).
    pub fn step(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        self.puffs.clear();
        self.tick_begin(world, i64::from(self.ticks));
        let caught = self.state_catch(world, input);
        let mut ev = self.step_physics(input, world, t, dt);
        ev.take_catch(&caught);
        self.air_post_step(world, t, dt, &mut ev);
        self.ground_post_step(world, t, &mut ev);
        // The rail's post-step's body and its end (no instances here).
        if self.rail_post.is_some() {
            if let Some(hit) = self.rail_body_collide(world) {
                ev.keep_wall(&hit);
            }
            self.post_step();
        }
        self.tumble_stop();
        ev
    }

    /// The pose moved with the rider by what the post-step moved it (the
    /// touchdown's lift, the walls', objects' and riders' pushes): the
    /// anim override, which `rider_move` gathers and `0x121750` applies to
    /// the model (`model_translate`). The body's spheres, offsets from the
    /// board, follow on their own; the board root's place is the world's.
    pub fn follow_pose(&mut self) {
        let d = self.pos - self.posed_at;
        if let Some((at, _)) = &mut self.bone_at {
            *at += d;
        }
        if let Some((at, _)) = &mut self.hips_at {
            *at += d;
        }
        if let Some((at, _)) = &mut self.child_at {
            *at += d;
        }
        self.posed_at = self.pos;
    }

    /// The ground's post-step (`ground_post_step`, which `phys_post_step`
    /// runs after the tick's pose), its body part: the walls through the
    /// sphere tree as this tick posed it (`ground_body_collide`, with the
    /// ground's normal, also on the step that leaves the ground, before the
    /// air's mode), skipped for an AI rider near its path.
    pub fn ground_post_step(&mut self, world: &CollisionWorld, t: &Tuning, ev: &mut Events) {
        // `rider_bounds` before the body's collision.
        if self.ground_post {
            self.mark_bounds();
        }
        if self.ground_post && !self.near_path {
            self.walls(world, t, false, ev);
        }
        if self.ground_post {
            // normalize(`+0x390` + 0.5 × the normal) in the VU0's arithmetic
            // (`0x13F2E4`–`0x13F354`: `vmulx`, `vadd`, `vrsqrt`, `vmulq`).
            use crate::fpu::{add3, dot3, scale3};
            let sum = add3(self.board_normal, scale3(self.normal, 0.5));
            self.board_normal = scale3(sum, crate::fpu::vrsqrt(dot3(sum, sum)));
        }
    }

    /// The air's post-step (`air_touchdown`, which `phys_post_step` runs at
    /// `0x121750`, after the tick's pose): the touchdown through the board
    /// root as this tick posed it (`air_contact`), then the body's walls
    /// (`air_body_collide`, the air's response even when just down). A rail
    /// in reach is caught in the next state step ([`Board::state_catch`]).
    pub fn air_post_step(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32, ev: &mut Events) {
        if self.air_touchdown(world, t, ev) {
            self.air_post_walls(world, t, dt, ev);
        }
    }

    /// The air's post-step up to the touchdown ([`Board::air_post_step`]):
    /// the tumble's or the rail's post-step, or the touchdown; whether the
    /// air's post-step goes on to the body's walls
    /// ([`Board::air_post_walls`]). The touchdown's tricks (its crash
    /// checks, `rider_crash` among them) come between, as `air_touchdown`
    /// runs them before `rider_bounds` and `air_body_collide`
    /// (`0x13A530`, `0x13A724`, `0x13A744`).
    pub fn air_touchdown(&mut self, world: &CollisionWorld, t: &Tuning, ev: &mut Events) -> bool {
        self.air_exited = false;
        if let Some(dt) = self.tumble_post.take() {
            self.tumble_post_step(world, t, dt);
            // `tumble_ground_post`, `tumble_air_post`: `rider_bounds` after
            // the body's push.
            self.mark_bounds();
        } else if self.rail_post.is_some() || self.physics_mode() == crate::board::Mode::Arc {
            // `rail_post_step` begins with `rider_bounds`; the arc's
            // post-step (`0x139528`) is nothing else.
            self.mark_bounds();
        }
        if !std::mem::take(&mut self.air_post) {
            return false;
        }
        self.land(world, ev);
        !ev.reset_touchdown
    }

    /// The air's post-step after the touchdown and its tricks
    /// ([`Board::air_touchdown`]): `rider_bounds`, the body's walls, and a
    /// board down as the step's end leaves it.
    pub fn air_post_walls(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32, ev: &mut Events) {
        // `air_touchdown`: `rider_bounds` after the touchdown, before the
        // body's collision.
        self.mark_bounds();
        self.walls(world, t, true, ev);
        // (A rail is caught in the next state step: [`Board::state_catch`].)
        if self.grounded {
            // Down: as the step's end leaves a board on the ground.
            self.air_time = 0.0;
            self.ground_time = crate::fpu::add(self.ground_time, dt);
            self.landing = None;
            // The crouch state (2) stays on the snow (the touchdown changes
            // the physics mode, not the state): its next step is the
            // crouch's, not the riding state's first, so the landing anim
            // the touchdown started plays on (`state_crouch_input` leaves a
            // category-10 anim alone). That step's end clears the flag.
            (self.falling, self.fall_wait) = (false, 0);
        }
    }

    /// The rail catch (`rider_catch_rail`, which `state_air_input`,
    /// `state_ride_input`, `state_crouch_input`, `state_press` and the
    /// wobble's state step call first, after the finish and the reset;
    /// only state steps call it): at the start of the state step, before
    /// the attack, reaction and glances and the tricks' part of it, from the
    /// pose and the board the last tick left. Caught, the state step goes
    /// no further ([`Board::caught_now`]) and the step's physics is the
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
        (self.caught_now, self.caught_from) = (false, None);
        let mode = self.physics_mode();
        let air = mode == Mode::Air && !self.falling && self.stall.is_none() && self.finish.is_none();
        let riding = self.press == 0 && !self.jump_held && self.wobble.is_none();
        let ground = mode == Mode::Ground && self.gate.is_none() && self.stall.is_none() && self.finish.is_none() && !self.finish_pending() && !(riding && input.plant);
        if air || ground {
            self.catch_rail(world, &mut ev);
            self.caught_now = self.rail.is_some();
            self.caught_from = self.caught_now.then_some(mode);
            // Off the snow on to the rail (`rider_set_physics_mode`): the
            // ground's leave (`ground_leave`) notes the step and aims the
            // alignment at 0 at 0.05 a tick, which this tick's smoothing
            // steps; the pitch it aims is zeroed by the rail's entry after.
            if self.caught_now && mode == Mode::Ground {
                self.left_ground = if self.left_ground == -1 { self.ticks - 500 } else { self.ticks };
                self.align.aim(0.0, 0.050_000_004);
            }
        }
        ev
    }

    /// The step's state and physics, up to the physics mode's post-step
    /// ([`Board::air_post_step`]): while crashed, the crash state and the
    /// tumble; otherwise riding. `WipeoutRecover` ([`Input::recover`]) is
    /// the recover button while down.
    pub fn step_physics(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        self.before_physics = (self.heading, self.normal, self.vel, self.predicted);
        self.rail_post = None;
        // A flight off a stall's arc ends with the air (a touchdown, a
        // rail, a crash, a reset).
        if self.grounded || self.rail.is_some() || self.crash.is_some() || self.reset.is_some() {
            self.from_arc = false;
        }
        // The checks before the physics (`rider_tick_checks`, `0x1210B0`):
        // the last wall's normal, the wall count and the object count fade;
        // past 4.5 walls, back to the path (kind 2, as a crash lying still).
        // In the air (or tumbling in it), so too past 5 objects, or with a
        // landing found (or given up on) more than 45 s off.
        self.last_wall *= 0.98;
        self.wall_count *= 0.956;
        self.object_count *= 0.978_333_35;
        // The game's stuck reset follows the state step, each state's path
        // checking before its physics ([`Board::reset_if_stuck`]).
        let before = self.physics_mode();
        self.checked_airborne = !self.grounded;
        self.speed_cap_step(t);
        let ev = self.step_states(input, world, t, dt);
        (self.caught_now, self.caught_from) = (false, None);
        (self.ollie_out, self.press_entered) = (false, false);
        // Leaving physics mode 0 notes the step (`ground_leave`); coming
        // back to it (a landing, a grind's or a tumble's end) costs speed
        // (`ground_enter`, `0x13C7A8`): the velocity × min(1, f), f = 0.7
        // when away 40 steps or less, else 0.7 + 0.01 a step past 40
        // (nothing lost from 70). A fall rather than a jump (off a lip, a
        // rail's end, a reset's end: `rider_ollie(−1)`) marks the step −1,
        // which `ground_leave` turns into 500 steps ago: only a jump's
        // landing loses speed (a fall off a rail, which isn't mode 0, leaves
        // the −1 for the landing to count from). The steps count the step
        // being taken as `game_tick` does, the riders' tick advancing after.
        let after = self.physics_mode();
        if ev.launched && !ev.jumped {
            self.left_ground = -1;
        }
        // The ground step ran to its end (step 12 ends it as the board
        // leaves; the gate's push-off and a get-up enter mode 0 before
        // their step's physics).
        if after == crate::board::Mode::Ground && !ev.jumped {
            // Ground steps 14 and 15: on powder (surfaces 2 and 3, not in a
            // press) the pitch aims at the powder curve by the speed in km/h
            // at 3 × the gap a second and the board isn't aligned; otherwise
            // the pitch aims at 0 and the alignment at 1, but at 0 while a
            // landing, a flourish, the skate or the gate's push off plays,
            // both at 3/s.
            // In the EE's arithmetic (`0x13EF28`–`0x13F118`): the rates
            // dt × 3 (× the gap on powder), the speed by `vsqrt`.
            use crate::fpu::{fadd, fsub, mul, vlen};
            let powder = matches!(self.surface, 2 | 3) && self.press == 0;
            let rate = mul(dt, 3.0);
            if powder {
                let target = crate::fpu::curve(&surface::PITCH_POWDER.0, mul(vlen(self.vel), 0.036));
                self.pitch.aim(target, mul(fsub(self.pitch.value, target).abs(), rate));
            } else {
                self.pitch.aim(0.0, rate);
            }
            let pushing = self.gate.is_some_and(|g| g.respawn.is_some_and(|r| r.is_some()));
            let aligned = !powder && !self.landing_plays() && self.flourish.is_none() && self.skate.is_none() && !pushing;
            self.align.aim(if aligned { 1.0 } else { 0.0 }, rate);
            // Step 16, the chatter: w = min(speed × 0.00036, 1) × ((|lean| +
            // |brake|) + 0.1); the phase on by w × 2.65, less 6.283186
            // (`gp−0x6FB0`) once at or past it; the raise w × (`math_cos`
            // of the phase × 7.5).
            let w = mul(mul(vlen(self.vel), 0.000_36).min(1.0), fadd(fadd(self.lean.value.abs(), self.brake.value.abs()), 0.1));
            self.chatter = fadd(self.chatter, mul(w, 2.65));
            if 6.283_186 <= self.chatter {
                self.chatter = fsub(self.chatter, 6.283_186);
            }
            self.raise = mul(w, mul(crate::fpu::cos(self.chatter), 7.5));
        }
        if before == crate::board::Mode::Ground && after != crate::board::Mode::Ground {
            self.left_ground = if self.left_ground == -1 { self.ticks - 500 } else { self.ticks };
            // `ground_leave` (`0x13F410`): both at 0.050000004 a tick
            // (gp−0x6FA8).
            self.pitch.aim(0.0, 0.050_000_004);
            self.align.aim(0.0, 0.050_000_004);
        }
        // The push off the gate enters mode 0 in the state step, before
        // the step's ground physics, and pays there.
        let pushed = before == crate::board::Mode::Frozen && self.gate.is_some();
        if before != crate::board::Mode::Ground && after == crate::board::Mode::Ground && !pushed && ev.got_up.is_none() {
            self.ground_enter(self.ticks);
        }
        self.ticks += 1;
        self.boost_last = self.boost;
        // The anims' time (after the physics), summed as the EE sums it: the
        // skate and the flourish end on the step their time reaches their
        // clip's length (`anim_track_advance`, kind 0: the skate's 71st, 70
        // steps falling just short), and go with the riding state.
        let riding = self.grounded && self.rail.is_none() && self.gate.is_none() && self.crash.is_none() && self.stall.is_none() && self.reset.is_none();
        // Their anims go at the controller's rate they started at, which
        // nothing changes on the snow (only the air state, a stall's start,
        // the finish's reaction and the gate set it).
        let step = crate::fpu::mul(self.anim_rate, dt);
        self.skate = self.skate.map(|s| crate::fpu::add(s, step)).filter(|&s| riding && s < SKATE_TIME);
        self.flourish = self.flourish.map(|(id, s)| (id, crate::fpu::add(s, step))).filter(|&(_, s)| riding && s < FLOURISH_TIME);
        // On rails, stalled and waiting at the gate the frame's
        // up is the normal; tumbling in the air the air's normal is the
        // frame, on the ground the frame turns toward the ground's
        // (`phys_tumble_ground`). Pushed off the gate, the ground step's
        // frame (`ride_ground_step`'s turn and alignment).
        if self.rail.is_some() || self.gate.is_some_and(|g| !g.out) || self.crash.is_some() && !self.grounded || self.stall.is_some() {
            self.up = self.normal;
        }
        ev
    }

    /// Step 13 of `ride_ground_step`: in contact (the probe's hit within 5
    /// cm of the probe point across the new normal, `Board::probe_lateral`), the
    /// board's up turns toward the normal tipped up by half its Z, about
    /// their cross product, by asin(|axis|) × P[14] / 60 a step (a third of
    /// the way on snow), unless they're within 0.001.
    fn align_up(&mut self, rate: f32) {
        // In the game's arithmetic (`0x13ED80`–`0x13EE98`): the normal
        // tipped up by half its Z (`vadd`), normalised (`vrsqrt`), × the
        // up (`vopmula`/`vopmsub`); past 0.001 long, normalised (`vdiv`)
        // and turned about by −asin(min(its length, 1)) × 1/60 × P[14].
        use crate::fpu::{add3, cross3, dot3, mul, scale3, vlen, vrecip, vrsqrt};
        let n = self.normal;
        let tipped = add3(n, Vec3::new(0.0, 0.0, mul(n.z, 0.5)));
        let target = scale3(tipped, vrsqrt(dot3(tipped, tipped)));
        let axis = cross3(target, self.up);
        let s = vlen(axis);
        if 0.001 < s {
            let axis = scale3(axis, vrecip(s));
            let angle = mul(mul(-crate::fpu::asin(s.min(1.0)), 0.016_666_668), rate);
            self.rider_rotate(angle, axis);
        }
    }

    /// The ground step's turn (steps 9 and 10, `rider_rotate`, `0x11DFE0`,
    /// at `0x13EB8C`): the whole frame turns about the ground's normal, so
    /// the board's up (`+0x1C0`), which trails the normal, turns with the
    /// heading; leaning into a carve that moved it a few thousandths of a
    /// radian a step from the port's, which turned the heading alone.
    fn turn_frame(&mut self, n: Vec3, turn: f32) {
        // `0x13EB78`: none when the turn is 0.
        if turn != 0.0 {
            self.rider_rotate(turn, n);
        }
    }

    /// The root's rotation (`+0x120`): the game's as its last
    /// `rider_sync_frame` left it, while the frame is still the one that
    /// gave; else made from the frame (side = forward × up, forward, up).
    pub fn frame_quat(&self) -> Quat {
        match self.rot {
            Some((q, h, u)) if h == self.heading && u == self.up => q,
            _ => Quat::from_mat3(&glam::Mat3::from_cols(self.heading.cross(self.up), self.heading, self.up)).normalize(),
        }
    }

    /// `rider_rotate` (`0x11DFE0`): the root turned by `angle` about
    /// `axis`, r = (axis × sin(angle/2), cos(angle/2)) (`math_sincos`)
    /// applied before it, r ⊗ q in the VU0's order: xyz = (r q.w + q r.w) +
    /// r × q (`vmulaw`, `vmaddaw`, then `vmaddw` of the `vopmula`/`vopmsub`
    /// cross), w = ((r.w q.w − r.x q.x) − r.y q.y) − r.z q.z; then
    /// `rider_sync_frame`.
    pub fn rider_rotate(&mut self, angle: f32, axis: Vec3) {
        use crate::fpu::mul;
        let (s, c) = crate::fpu::sincos(mul(angle, 0.5));
        let r = Vec4::new(mul(s, axis.x), mul(s, axis.y), mul(s, axis.z), c);
        let q = crate::fpu::quat_mul(r, Vec4::from(self.frame_quat()));
        self.sync_frame(Quat::from_vec4(q));
    }

    /// The drawn rider's up (`+0x180`) as `rider_pose` (`0x11EB98`) makes
    /// it, op by op: the root's rotation (`+0x120`); in the air state
    /// `air_apply_rotation` (`0x134DD0`) turning it on the right by
    /// −(spin + its adjustment) about Z, then by the flip about
    /// (−(1 − share), share, 0) made unit (`vrsqrt`); `rider_lean`
    /// (`0x11FA10`) by the pitch (`+0x208`) × 0.52359885 about X and the
    /// lean (`+0x1F0`) × 0.78539824 about Y, each less twice the brake
    /// (`+0x214`) down to 0 (none when both are 0), then the stall's tilt
    /// (`+0x250`) × 0.78539824 about X; the matrix's third row from that
    /// rotation as the VU0 sums it (`0x11F328`: (2zx + 2yw, 2yz − 2xw,
    /// (1 − 2x²) − 2y²), not normalised).
    pub fn pose_up(&self) -> Vec3 {
        use crate::fpu::{add, mul, sub};
        let q = self.pose_root(None).1;
        let (x2, y2, z2) = (add(q.x, q.x), add(q.y, q.y), add(q.z, q.z));
        Vec3::new(add(add(0.0, mul(z2, q.x)), mul(y2, q.w)), sub(add(0.0, mul(y2, q.z)), mul(x2, q.w)), sub(sub(1.0, mul(x2, q.x)), mul(y2, q.y)))
    }

    /// The model's root as `rider_pose` makes it, op by op (the place
    /// `+0x110` and rotation `+0x120`): `air_apply_rotation` in the air
    /// state, about the hips' place (`hips`, the bone's local place × the
    /// scale; the root moves by q·h before the turns and by q′·(−h) after),
    /// then `rider_lean` about `pivot` (`board_rootg`'s local place × the
    /// scale) the same way, then the stall's tilt, then the lean's shift
    /// along the ground's side (`+0x3B0` × (the size × (the lean × 45))).
    /// Without a pivot (or hips) the place's moves are left out.
    /// `rider_pose`'s root (`0x11EB98` (1)) in the game's arithmetic: the
    /// root (`+0x110`, `+0x120`), turned by the drawn rotation about the
    /// hips (`air_apply_rotation`) and leaned about the board root
    /// (`rider_lean`): `board` and `hips` the two bones' local places ×
    /// the model's scale lanes, as the blender left them.
    pub fn posed_root(&self, board: Vec3, hips: Vec3) -> (Vec3, Vec4) {
        self.pose_root(Some((board, hips)))
    }

    fn pose_root(&self, pivot: Option<(Vec3, Vec3)>) -> (Vec3, Vec4) {
        let q = Vec4::from(self.frame_quat());
        let p = self.pos;
        let (p, q) = if self.drawn != [0.0; 2] || self.air_posed { air_apply_rotation(p, q, pivot.map(|(_, h)| h), self.drawn, self.drawn_share) } else { (p, q) };
        self.lean_root(p, q, pivot.map(|(b, _)| b))
    }

    /// `rider_lean` (`0x11FA10`) on a root's place and rotation, op by op:
    /// the pitch and lean (each less twice the brake, down to 0) about the
    /// board root's local place × the scale (`pivot`; the root moves by
    /// q·b before the turns and by q′·(−b) after; none when both are 0),
    /// then the stall's tilt, then the lean's shift along the ground's side
    /// (`+0x3B0` × (the size × (the lean × 45))).
    fn lean_root(&self, p: Vec3, q: Vec4, pivot: Option<Vec3>) -> (Vec3, Vec4) {
        self.lean_root_tilt(p, q, pivot, self.stall.map_or(0.0, |s| s.tilt))
    }

    /// [`Board::lean_root`] with the stall's tilt given.
    fn lean_root_tilt(&self, mut p: Vec3, mut q: Vec4, pivot: Option<Vec3>, tilt: f32) -> (Vec3, Vec4) {
        use crate::fpu::{add3, fadd, fsub, mul, quat_mul, quat_rotate, scale3, sincos};
        let turn = |q: Vec4, axis: Vec3, half: f32| {
            let (s, c) = sincos(half);
            quat_mul(q, Vec4::new(mul(s, axis.x), mul(s, axis.y), mul(s, axis.z), c))
        };
        let less = |v: f32| {
            let b = self.brake.value.abs();
            let d = fsub(v.abs(), fadd(b, b));
            if d < 0.0 {
                0.0
            } else if v < 0.0 {
                -d
            } else {
                d
            }
        };
        let (pitch, lean) = (less(self.pitch.value), less(self.lean.value));
        if lean != 0.0 || pitch != 0.0 {
            if let Some(b) = pivot {
                p = add3(p, quat_rotate(q, b));
            }
            q = turn(q, Vec3::X, mul(mul(pitch, 0.523_598_85), 0.5));
            q = turn(q, Vec3::Y, mul(mul(lean, 0.785_398_24), 0.5));
            if let Some(b) = pivot {
                p = add3(p, quat_rotate(q, scale3(b, -1.0)));
            }
        }
        if tilt != 0.0 {
            q = turn(q, Vec3::X, mul(mul(tilt, 0.785_398_24), 0.5));
        }
        p = add3(p, scale3(self.ground_side, mul(self.size(), mul(self.lean.value, 45.0))));
        (p, q)
    }

    /// `air_orient` (`0x121AA0`) on the root's rotation (`+0x120`), op by
    /// op: the up taken from the rotation as the EE sums it (2(zx + wy),
    /// 2(zy − wx), 1 − 2(x² + y²)), the target the rotation turned by
    /// `quat_rotate_between` from that up onto `n`; given a direction (not
    /// the zero vector), the target turned about `n` by −atan2 of the
    /// direction in its frame (x over y), so its forward points along it.
    /// The turn left is target ⊗ q̄: its angle 2(π/2 − asin |w|) (w held
    /// within ±1), its axis the vector over sin(angle/2), flipped for a
    /// negative w; under 0.00001 rad the X axis. The root turns by
    /// min(`cap`, angle × `f`) × 0.016666668 about it (r ⊗ q), and
    /// `rider_sync_frame`.
    fn air_orient_root(&mut self, n: Vec3, dir: Vec3, f: f32, cap: f32) {
        use crate::fpu::{asin, atan2, fadd, fsub, mul, quat_mul, quat_rotate_between, quat_unrotate, scale3, sin, sincos, vrecip};
        use std::f32::consts::FRAC_PI_2;
        let q = Vec4::from(self.frame_quat());
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let sq = fadd(mul(x, x), mul(y, y));
        let a = fsub(mul(z, y), mul(w, x));
        let b = fadd(mul(z, x), mul(w, y));
        let up = Vec3::new(fadd(b, b), fadd(a, a), fsub(1.0, fadd(sq, sq)));
        let mut target = quat_rotate_between(q, up, n);
        if dir != Vec3::ZERO {
            let l = quat_unrotate(target, dir);
            let (s, c) = sincos(mul(-atan2(l.x, l.y), 0.5));
            target = quat_mul(Vec4::new(mul(s, n.x), mul(s, n.y), mul(s, n.z), c), target);
        }
        let d = quat_mul(target, Vec4::new(-x, -y, -z, w));
        let (angle, half) = if 0.0 < d.w {
            let t = fsub(FRAC_PI_2, asin(d.w.min(1.0)));
            (fadd(t, t), 0.5)
        } else {
            let t = fsub(FRAC_PI_2, asin(-d.w.max(-1.0)));
            (fadd(t, t), -0.5)
        };
        let axis = if 0.000_01 <= angle { scale3(d.truncate(), vrecip(sin(mul(angle, half)))) } else { Vec3::X };
        let step = mul(cap.min(mul(angle, f)), 0.016_666_668);
        let (s, c) = sincos(mul(step, 0.5));
        let r = quat_mul(Vec4::new(mul(s, axis.x), mul(s, axis.y), mul(s, axis.z), c), q);
        self.sync_frame(Quat::from_vec4(r));
    }

    /// `rider_sync_frame` (`0x11E098`): the rotation normalised (a
    /// four-lane dot, `vrsqrt`, `vmulq`), then the frame from it, as the
    /// VU0 sums each entry: side (1 − 2y² − 2z², 2xy + 2zw, 2zx − 2yw),
    /// forward (2xy − 2zw, 1 − 2z² − 2x², 2yz + 2xw), up (2zx + 2yw,
    /// 2yz − 2xw, 1 − 2x² − 2y²), each product of 2q's lanes.
    pub fn sync_frame(&mut self, q: Quat) {
        let (q, heading, up) = sync_frame_of(q);
        (self.heading, self.up) = (heading, up);
        self.rot = Some((q, heading, up));
    }

    /// The root's rotation a frame was made from: of the rotations within
    /// `ulps` floats a lane of the one the axes make, the nearest (fewest
    /// floats in all) that `rider_sync_frame` turns into exactly that
    /// forward and up, as it leaves it (normalised). For a replay that has the frame but not the
    /// rotation (`replay`'s other riders): the step then turns the root the
    /// game turned, where the axes' own rotation sits a float off.
    pub fn root_of_frame(fwd: Vec3, up: Vec3, ulps: i32) -> Option<Quat> {
        let q0 = Vec4::from(Quat::from_mat3(&glam::Mat3::from_cols(fwd.cross(up), fwd, up)).normalize());
        let nudge = |v: f32, n: i32| f32::from_bits((v.to_bits() as i32).wrapping_add(if v < 0.0 { -n } else { n }) as u32);
        let r = -ulps..=ulps;
        let mut best: Option<(i32, Quat)> = None;
        for a in r.clone() {
            for b in r.clone() {
                for c in r.clone() {
                    for d in r.clone() {
                        let far = a.abs() + b.abs() + c.abs() + d.abs();
                        if best.is_some_and(|(f, _)| f <= far) {
                            continue;
                        }
                        let q = Quat::from_xyzw(nudge(q0.x, a), nudge(q0.y, b), nudge(q0.z, c), nudge(q0.w, d));
                        let (q, h, u) = sync_frame_of(q);
                        if h.to_array().map(f32::to_bits) == fwd.to_array().map(f32::to_bits) && u.to_array().map(f32::to_bits) == up.to_array().map(f32::to_bits) {
                            best = Some((far, q));
                        }
                    }
                }
            }
        }
        best.map(|(_, q)| q)
    }

    /// The game's board normal (`+0x390`) at a resync; on the snow the
    /// next ground step eases it on rather than starting it again.
    pub fn take_board_normal(&mut self, n: Vec3) {
        self.board_normal = n;
        self.board_normal_set = self.grounded && self.rail.is_none() && self.crash.is_none();
    }

    fn step_states(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        self.ride_first = !std::mem::take(&mut self.snow_last);
        if !self.grounded || self.rail.is_some() || self.crash.is_some() {
            self.board_normal_set = false;
        }
        self.drop = 0.0;
        self.ground_post = false;
        // The boost pads' timers (`rider_meter_tick`, `0x1200D0`), down by a
        // step as the EE subtracts (to 0 within a step); the trick boost
        // only above a tick or out of physics mode 1, so a jump holds it
        // just under a tick (and the rotation doubled) until it ends.
        let down = |t: f32| if dt < t { crate::fpu::add(t, -dt) } else { 0.0 };
        self.speed_boost = down(self.speed_boost);
        if self.trick_boost > 1.0 / 60.0 || self.physics_mode() != crate::board::Mode::Air {
            self.trick_boost = down(self.trick_boost);
        }
        // The reset (state 9, `0x12F398`): its progress goes to 1 by 0.025 a
        // tick (× the time scale), summed as the EE sums (toward zero, so
        // 0.49999973 at the 20th): past 0.5 (the 21st tick, as trace 7's
        // reset) the rider is placed on its path; at 1 it falls (state 4,
        // physics mode 1).
        if let Some(mut r) = self.reset {
            if std::mem::take(&mut self.reset_input_entry) {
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
                self.lean.coast();
                self.pitch.step();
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
            && self.wobble.is_none()
            // The crouch state has no Handplant bit (the riding state's
            // plant comes before its jump, so a fresh jump doesn't stop it).
            && !(self.crouch_air || self.grounded && self.jump_held)
            && self.finish.is_none()
            && !self.finish_pending()
            && self.gate.is_none()
            && self.reset.is_none();
        // Each call reports first to the button code
        // (`fx_cheat_report_action(2)`), found or not.
        if plants {
            self.code.report(crate::button_code::JUMP_TO_TARGET);
        }
        if plants && let Some(target) = crate::stall::find(world, self, self.grabbing) {
            let mut stall = crate::stall::Stall::start(self, target, self.vel.length());
            // `state_stall_enter` (0x1328B0), gp-0x756C:
            // 0x3D4CCCCE, one ulp above the usual 0.05 literal.
            (self.lean.target, self.lean.rate) = (0.0, 0.050000004);
            (self.lean.anim_target, self.lean.anim_rate) = (0.0, 0.050000004);
            self.lean.coast();
            self.pitch.step();
            // `state_stall_enter` (`0x1328B0`) plays its anim at a rate of
            // its own, then puts the controller's back to 1.
            self.anim_rate = 1.0;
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
            self.jump_held = input.jump;
            let mut vel = self.vel;
            let root = self.hips_at.map(|h| h.0).zip(self.posed_bones.map(|b| b.bones[0].1));
            let board = self.board_world();
            let under = Under { airborne: !self.grounded, speed: self.vel.length(), normal: self.normal, surface: self.surface, finished: self.finished, root, board, anim_rate: self.anim_rate };
            crash.difficulty = self.recover_difficulty;
            let out = crash.step(press, &under, &mut vel, dt);
            self.vel = vel;
            if let Some((vel, spin, at)) = crash.board_launch.take() {
                self.launch_board(vel, spin, at);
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
                    self.got_up = out == Outcome::Ride;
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
            self.finish = Some(Finish { phase: if settled { 1 } else { 0 }, braking: false, turning: if settled { None } else { self.turning }, standing: 0.0, rate: 1.0 });
            // The press state's leave clears the pressed end (`0x12FE98`),
            // after the finish check and before this tick's physics.
            self.press = 0;
            // State 10 replaces riding/crouch while its physics stays air.
            (self.falling, self.crouch_air, self.fall_wait) = (false, false, 0);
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

    /// The tumble (physics mode 2, `0x136E98`). On the ground
    /// (`0x137D18`): gravity of 1,800 cm/s² and a drag on the speed along
    /// the ground of (3 × the surface's friction at that speed + 1.5) × the
    /// ground's flatness (n.z + 0.3 within 0–1) per second, at most all of it
    /// in a step; a sliding tumble below 1,111 cm/s drags toward 40/s as it
    /// slows ((1 − 0.0009 × speed)⁴ of the way). The position takes the old
    /// velocity; the speed is held to 3,333 cm/s; the body turns toward its
    /// travel. Then the ground probe ([`Board::tumble_probe`], onto the
    /// curved patch) and the height above it (`+0x454`): below the ground
    /// by more than the
    /// surface's spring length (× 0.85) the board is put back to it, the speed
    /// into the ground taken away; less, a spring of 2,700 cm/s² at that depth
    /// pushes it out; more than 10 cm above, it's in the air. In the air
    /// (`0x137750`) it flies as a jump does, and its body's turn slows by 1.5/s.
    fn tumble(&mut self, crash: &mut Crash, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        let mut ev = Events::default();
        // First the lost board's flight (`phys_lost_board_fly`).
        if let Some(b) = &mut self.lost_board {
            b.fly(crate::fpu::mul(self.time_scale, 0.016_666_668));
        }
        if self.grounded {
            // Op by op in the game's arithmetic (`0x137D18`–`0x1381CC`).
            use crate::fpu::{add3, curve, dot3, fadd, fdiv, fsub, mul, scale3, sub3, vlen, vrsqrt};
            let n = self.normal;
            let su = surface::surface(self.surface);
            let v = self.vel;
            let s = crash.spin;
            if 0.001 < s {
                crash.spin = fadd(s, mul(mul(fsub(mul(vlen(v), 0.0125), s), 5.0), dt));
            }
            // The friction takes the velocity relative to the ground's
            // (`+0x3D0`) in the ground plane.
            let rel = sub3(v, self.ground_vel);
            let planar = sub3(rel, scale3(n, dot3(rel, n)));
            let sp = vlen(planar);
            let mut k = fadd(mul(curve(&su.friction.0, mul(sp, 0.036)), 3.0), 1.5);
            // Without the board (`+0x150`) or in a sliding tumble.
            if sp < 1111.1111 && (crash.brakes() || self.lost_board.is_some()) {
                let a = fsub(1.0, mul(sp, 0.000_900_000_04));
                let a = mul(a, a);
                let a = mul(a, a);
                k = fadd(mul(a, 40.0), mul(fsub(1.0, a), k));
            }
            let flat = fadd(n.z, 0.3);
            let flat = if 0.0 <= flat { flat.min(1.0) } else { 0.0 };
            let most = fdiv(1.0, dt);
            let k = mul(k, flat);
            let k = if most < k { most } else { k };
            // (0, 0, 1) × −1,800 + the planar velocity × −k.
            let acc = add3(Vec3::new(-0.0, -0.0, -1800.0), scale3(planar, -k));
            self.pos = add3(self.pos, scale3(v, dt));
            self.vel = add3(v, scale3(acc, dt));
            let speed = vlen(self.vel);
            if 3333.3335 < speed {
                self.vel = scale3(self.vel, fdiv(3333.3335, speed));
            }
            // `air_orient` of the rider's frame (its own up, not the
            // ground's) onto the ground's normal and toward the travel (the
            // forward + 0.0036 × the velocity, `vrsqrt`), at min(2 × the
            // angle, 6.63) rad/s × the time scale.
            let aim = add3(self.heading, scale3(self.vel, 0.003_600_000_2));
            let aim = scale3(aim, vrsqrt(dot3(aim, aim)));
            self.air_orient_root(n, aim, fadd(self.time_scale, self.time_scale), mul(self.time_scale, 6.632_251_7));
            let target = self.pos;
            // The probe (`tumble_probe`) along the ground's normal as it was.
            match self.tumble_probe(world, n) {
                None => self.grounded = false,
                Some(hit) => {
                    let m = hit.outward;
                    // The surface's second spring length × the model's
                    // scale (record float 6 × `+0x140`).
                    let depth = mul(self.size(), su.spring[1]);
                    let d = dot3(sub3(target, hit.point), m);
                    // The height (`+0x454`), before the depth's correction:
                    // what the ground step's spring reads when the get-up
                    // hands over to riding.
                    self.height = d;
                    self.normal = m;
                    self.surface = world.tris[hit.tri as usize].surface;
                    self.ground_point = hit.point;
                    // The ground's velocity, the hit's object's motion
                    // (`tumble_probe` asks its `+0x154`).
                    let ground = world.motion(hit.tri, hit.copy, hit.point);
                    self.ground_vel = ground;
                    self.location = world.tris[hit.tri as usize].location;
                    let flags = world.patch_flags(hit.tri);
                    if flags != 0xFFFF {
                        self.ground_flags = flags;
                    }
                    ev.reset_ground = self.ground_flags & 2 != 0;
                    // Under the ground the tumble asks a puff at the hit
                    // (`0x138454`): put back to it, of the ground's own
                    // speed (the hit's `+0x20`); within the spring, of the
                    // rider's speed.
                    if d < -depth {
                        let strength = vlen(ground);
                        let vn = dot3(self.vel, m);
                        if vn < 0.0 {
                            self.vel = sub3(self.vel, scale3(m, vn));
                        }
                        self.pos = sub3(self.pos, scale3(m, fadd(d, depth)));
                        self.puffs.push(PuffAsk { strength, place: hit.point, normal: m });
                    } else if d < 0.0 {
                        self.puffs.push(PuffAsk { strength: vlen(self.vel), place: hit.point, normal: m });
                        let push = mul(dt, fsub(fdiv(mul(d, -2700.0), depth), dot3(self.vel, m)));
                        self.vel = add3(self.vel, scale3(m, push));
                    } else if d > 10.0 {
                        let vn = dot3(self.vel, m);
                        if vn < 0.0 {
                            self.vel = sub3(self.vel, scale3(m, vn));
                        }
                        self.grounded = false;
                    }
                }
            }
            // Off the ground, the flight predicted.
            if !self.grounded {
                self.predict();
            }
            // The step ends with `rider_sync_frame` (`0x138610`).
            self.sync_frame(self.frame_quat());
        } else {
            // The flight (`phys_tumble_air`): the landing searched on and
            // turned toward, as a jump's; the body's turn slows by 1.5/s.
            // The port's air normal is the rider's frame (the game's
            // `+0x370` keeps the touchdown's; nothing compared reads it).
            self.normal = self.up;
            // The place and velocity the predictor's flight's
            // (`air_predictor_step`).
            let (start, moved) = (self.pos, self.vel);
            let (place, vel) = self.predictor.step(dt, world, t, start, moved);
            self.vel = vel;
            self.sync_prediction();
            self.pos = place;
            self.tumble_orient();
            // The spin × (1 − dt × 1.5) (`mul.s`, `sub.s`), then
            // `rider_sync_frame`.
            crash.spin = crate::fpu::mul(crash.spin, crate::fpu::fsub(1.0, crate::fpu::mul(dt, 1.5)));
            self.sync_frame(self.frame_quat());
            self.normal = self.up;
        }
        // The body against the world comes in the post-step, after the
        // tick's pose (`tumble_post`).
        self.tumble_post = Some(dt);
        self.tumble_air = !self.grounded;
        ev
    }

    /// The board's bone the crash reads (`board_childg`, `Rider+0x8A4`:
    /// `state_crash_enter` and `crash_phase_anim`), its place and rotation
    /// in the world as the last pose had them.
    fn board_world(&self) -> Option<(Vec3, Quat)> {
        self.child_at
    }

    /// `lost_board_launch` (`0x136D40`): the board off on its own at its
    /// bone's transform, with a velocity and spin; the velocity's part
    /// along the ground normal taken away when the tumble object was on the
    /// ground.
    fn launch_board(&mut self, vel: Vec3, spin: Vec3, at: (Vec3, Quat)) {
        use crate::fpu::{dot3, scale3, sub3};
        let vel = if self.tumble_air { vel } else { sub3(vel, scale3(self.normal, dot3(self.normal, vel))) };
        self.lost_board = Some(LostBoard { pos: at.0, rot: at.1, vel, spin });
    }

    /// `lost_board_collide` (`0x137138`, first in the tumble's post-step):
    /// the board's four spheres (`lost_board_spheres`, `0x137550`: along
    /// its X at ±70 and ±30 cm × the model's size, 20 cm each, bound 90 ×
    /// the size) against the world (`world_query_pick`, no near set: its
    /// query's human flag is clear whoever rides, `li a2, 1` at
    /// `0x137180`, so the patches' coarse grid and the shallowest hit,
    /// [`CollisionWorld::world_body_contact`]). On a hit it moves out by 1.1 × the
    /// depth; coming in faster than 555.6 cm/s or on a face steeper than
    /// n.z 0.8 it bounces (v gains n × (the speed in + max(half of it,
    /// 27.8))), its spin × 0.85, and below 4π rad/s kicked at random (an
    /// elevation in ±π/2, a heading in ±π and 45–180°/s, three draws);
    /// otherwise it stops dead.
    pub fn lost_board_collide(&mut self, world: &CollisionWorld, rand: &mut crate::rand::Rand) {
        let Some(mut b) = self.lost_board else { return };
        let size = self.size();
        let spheres = b.spheres(size);
        let Some(c) = world.world_body_contact(&spheres, (b.pos, 90.0 * size), Vec3::ZERO, false) else { return };
        let n = c.normal;
        b.pos += n * (c.depth * 1.1);
        let into = -n.dot(b.vel);
        // The hit's object is told (its `+0x15C`): the bounce's change of
        // velocity × the tick rate × −0.05, or the velocity it stops dead
        // from × the tick rate × 0.05.
        let mut tell = |force: Vec3| {
            if let Some(source) = world.source(c.tri) {
                self.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Part(source), point: c.point, force });
            }
        };
        if into >= 555.55554 || n.z < 0.8 {
            let dv = n * (into + (into * 0.5).max(27.777779));
            b.vel += dv;
            tell(dv * (60.0 * -0.05));
            b.spin *= 0.85;
            if b.spin.length() < 12.566372 {
                let up = rand.range(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
                let round = rand.range(-PI, PI);
                let rate = rand.range(45.0, 180.0) * 0.017453294;
                b.spin += Vec3::new(up.cos() * round.sin(), up.cos() * round.cos(), up.sin()) * rate;
            }
        } else {
            tell(b.vel * (60.0 * 0.05));
            (b.vel, b.spin) = (Vec3::ZERO, Vec3::ZERO);
        }
        self.lost_board = Some(b);
    }

    /// `tumble_post` (`0x136EE0`), after the tick's pose: the body against
    /// the world on the ground (`tumble_ground_post`) or in the air
    /// (`tumble_air_post`, an impact for the crash state when it lands).
    fn tumble_post_step(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32) {
        if self.grounded {
            self.tumble_ground_post(world, t);
        } else {
            let before = self.vel;
            if self.tumble_air_post(world, t)
                && let Some(c) = &mut self.crash
            {
                c.impact = Some(before);
            }
        }
        if self.grounded {
            self.air_time = 0.0;
            self.ground_time = crate::fpu::add(self.ground_time, dt);
        } else {
            self.air_time = crate::fpu::add(self.air_time, dt);
            self.ground_time = 0.0;
        }
    }

    pub(crate) fn ride_step(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        self.ride_step_input(input, world, t, dt, false)
    }

    /// Represented `rider_smooth_values` records (`0x1211F8`), in their
    /// source order. Rates are per tick already, with no time-scale factor.
    fn smooth_reset_values(&mut self) {
        self.lean.coast();
        self.pitch.step();
        self.brake.step();
        self.crouch.step();
        self.balance.step();
        self.grind_lean.step();
        self.reach.step();
        self.align.step();
    }

    /// `rider_tick_checks` (`0x1210B0`), using the mode the state step left.
    fn restart_reset_for_walls(&mut self) -> bool {
        self.checked_airborne = !self.grounded;
        if self.wall_count > 4.5 {
            self.reset_to_path(2);
            self.ground_post = false;
            true
        } else {
            false
        }
    }

    /// Ordinary riding also checks the air-only object/predictor thresholds.
    /// In the air: physics mode 1, or tumbling in the air (the tumble's
    /// own flag, the machine's `+0x30`, whatever the crash state's phase).
    fn stuck_for_checks(&self) -> bool {
        self.stuck_in(self.physics_mode() == crate::board::Mode::Air || self.crash.is_some() && !self.grounded)
    }

    fn stuck_in(&self, airborne: bool) -> bool {
        let far = matches!(self.predictor.status, 1 | 3) && self.predictor.time_left() > 45.0;
        (self.wall_count > 4.5 || airborne && (self.object_count > 5.0 || far)) && self.reset.is_none()
    }

    fn reset_if_stuck(&mut self) -> bool {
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
    fn checked(&mut self, mut ev: Events) -> Events {
        ev.respawn |= self.reset_if_stuck();
        ev
    }

    fn reset_when(&mut self, stuck: bool) -> bool {
        self.checked_airborne = !self.grounded;
        if !stuck {
            return false;
        }
        self.reset_to_path(2);
        // The tick's physics and contacts are now frozen, not ground's.
        self.ground_post = false;
        true
    }

    fn ride_step_input(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32, returned: bool) -> Events {
        // The wobble (state 3) ends at the state step after its anim reaches
        // its end in the anim update ([`Board::wobble_advance`]): its aims
        // that step, then `anim_layer_at_end` and riding again
        // (`state_wobble`).
        let over = self.wobble.is_some_and(|(anim, t)| t >= f32::from(crate::rivals::wobble_clip(anim).1 - 1) / 30.0);
        let ev = self.ride_step_aims(input, world, t, dt, returned);
        if over {
            self.wobble = None;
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
        (self.falling, self.fall_wait, self.fall_attacks) = (true, 1, true);
        let (x, y) = (self.lean.value, self.crouch.value);
        self.fall_lead = Some((fall_angle(x, y), x.abs().max(y)));
    }

    pub fn wobble_advance(&mut self, dt: f32) {
        if let Some((_, t)) = &mut self.wobble {
            *t = crate::fpu::add(*t, crate::fpu::mul(self.anim_rate, dt));
        }
    }

    /// The catch anim's step in the anim update (update kind 0: its time at
    /// its rate, summed as the EE sums it): gone on the step it reaches its
    /// length, off the rail, or with layer 2 `taken` by another anim since
    /// (a rail spin, a press, an Uber grind, the crouch: their anims fade it
    /// out, and what follows them is the grind anim).
    pub fn catch_advance(&mut self, dt: f32, taken: bool) {
        let on = self.rail.is_some() && !taken;
        self.catch_anim = self.catch_anim.filter(|_| on).map(|(t, rate)| (crate::fpu::add(t, crate::fpu::mul(rate, dt)), rate)).filter(|&(t, _)| t < CATCH_TIME);
    }

    fn ride_step_aims(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32, returned: bool) -> Events {
        let mut ev = Events::default();
        // A get-up or the finish handover ended the state input step:
        // common smoothing and physics still run, without new aims.
        let up = std::mem::take(&mut self.got_up) || returned;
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
        if self.rail.is_some() && self.finish.is_none() && !self.caught_now {
            let crouching = std::mem::take(&mut self.rail_crouch);
            self.rail_handing_over = input.jump && !crouching;
            if self.press != 0 {
                let reach = if std::mem::take(&mut self.press_entered) { 1.0 } else { 0.5 };
                self.aim_balance(input.stick().clamp(-reach, reach));
            } else if crouching {
                if input.jump && self.turning.is_none() {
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
            if self.press != 0 || input.jump {
                self.grind_lean.aim(0.0, 1.0 / 15.0);
            } else if !self.rail_spin {
                let share = self.rail.map_or(0.0, |g| g.share);
                let aim = if self.catch_anim.is_some() { 0.0 } else { crate::fpu::mul(share, 1.2).clamp(-1.0, 1.0) };
                self.grind_lean.aim(aim, 1.0 / 15.0);
            }
            self.rail_crouch = input.jump;
        } else {
            (self.rail_crouch, self.rail_handing_over) = (false, false);
        }
        self.balance.step();
        self.grind_lean.step();
        self.reach.step();
        // The pitch and the board's alignment step after the ollie below
        // (`rider_smooth_values` follows the whole state step); on a rail,
        // here.
        let stepped = self.rail.is_some();
        if stepped {
            self.pitch.step();
            self.align.step();
        }
        // The fall state (`state_fall`) catches a rail in its own step,
        // after `rider_attack` (a punch or block playing ends the step
        // first) and the handplant (before this, in [`Board::step`]); caught,
        // the step's physics is the rail's.
        if self.falling && self.fall_wait < 2 && !self.grounded && !self.attacking && self.rail.is_none() {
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
        if stepped && !self.caught_now && self.finish.is_none() && (!input.jump && self.jump_held || std::mem::take(&mut self.ollie_out)) {
            let crouch = if self.press != 0 { 1.0 } else { self.crouch.value };
            self.rider_ollie(crouch);
            self.leave_rail();
            if self.press == 0 {
                self.lean.release(self.surface);
                self.aim_crouch(0.0, 0.0, false);
            }
            self.predict();
            ev.jumped = true;
        }
        if let Some(g) = self.rail {
            if !stepped {
                self.pitch.step();
                self.align.step();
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
            self.jump_held = input.jump;
            return ev;
        }
        // Letting the jump go after crouching (or `OllieHeld` out of a
        // press): the ollie, in the state step, so this step's physics is
        // the air's.
        if self.grounded && !up && self.finish.is_none() && (!input.jump && self.jump_held || std::mem::take(&mut self.ollie_out)) && self.wobble.is_none() {
            self.ollie();
            ev.jumped = true;
        }
        if !stepped {
            self.pitch.step();
            self.align.step();
        }
        if self.grounded {
            self.ground_post = true;
            let n = self.normal;
            let su = surface::surface(self.surface);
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
            let first = self.ride_first && !self.crouch_air;
            let handing_over = input.jump && (!self.jump_held || first);
            let switched = !up && self.press == 0 && self.skate.is_none() && self.wobble.is_none() && self.turning.is_none() && !(input.jump && self.landing_plays()) && !handing_over && self.ground_spin == 0.0 && self.brake.value == 0.0 && self.vel.dot(fwd) <= -111.111115;
            if switched {
                self.turn_round();
                fwd = -fwd;
                self.turning = Some(0.0);
            }
            ev.crouch_switched = switched && input.jump;
            // During a press the lean is held in and there's no crouch or
            // brake (`state_press`); wobbling (state 3) neither, and the lean
            // follows the stick the way the board travels.
            let pressing = self.press != 0;
            let entered = std::mem::take(&mut self.press_entered);
            let wobbling = self.wobble.is_some();
            let steer = if pressing {
                steer.clamp(-self.press_lean, self.press_lean)
            } else if wobbling && self.vel.dot(fwd) < 0.0 {
                -steer
            } else if self.attacking {
                // Punching or blocking, the riding state holds the stick
                // within ±0.5 (`state_ride_input` after `rider_attack`).
                steer.clamp(-0.5, 0.5)
            } else {
                steer
            };
            // The jump pressed while riding: the riding state hands over to
            // the crouch (state 2, `rider_rail_jump`) before its aims, so
            // this step the values move on toward the last ones.
            let crouching = handing_over && !pressing && !wobbling && !up;            self.snow_last = !pressing && !wobbling && !up;
            // Crouching for an ollie (state 2) the lean follows its own
            // field, and the state reads no brake.
            let charging = input.jump && !pressing && !wobbling;
            let steer = if charging { input.stick().clamp(-1.0, 1.0) } else { steer };
            // `rider_aim_crouch` reads the lean (`+0x1F0`) as the last
            // tick's smoothing left it: the aims all come before this tick's.
            let lean_before = self.lean.value;
            if entered || up {
                // The press's start, get-up's end or finish handover:
                // the riding state's aims skipped.
                if !returned {
                    self.skate = None;
                }
                self.lean.coast();
                self.crouch.step();
                self.brake.step();
            } else if crouching {
                self.crouch_entered = true;
                // The crouch's entry (`0x12E980`) aims the anim lean at 0
                // and plays its prewind anim (`rider_anim_by_prewind`) over
                // a landing still playing, so the landing's category ends
                // before this step's physics.
                self.skate = None;
                self.landing_clip = None;
                // The prewind takes layer 2 from a turn round (0x15) still
                // playing too: the states' holds go by the anim current.
                self.turning = None;
                self.lean.rest_anim();
                self.lean.coast();
                self.crouch.step();
                self.brake.step();
            } else if ev.crouch_switched {
                // The state's early return keeps the aims (negated by
                // the stance switch); common smoothing still runs.
                self.lean.coast();
            } else {
                // `state_ride_input`'s anim part aims the anim lean at the
                // lean, or at 0 while skating (anim 0x16), braking (`+0x214`)
                // or landing (category 10); crouching it stays at the
                // entry's 0; wobbling (`state_wobble`) it aims at 0 at 1/30.
                let anim = if charging || wobbling || self.skate.is_some() || self.brake.value != 0.0 || self.landing_plays() {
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
                self.lean.ride_aims(steer, crate::fpu::vlen(self.vel), charging, anim, self.surface);
                // While the turn round plays: riding, the anim lean and the
                // brake aim at 0 at 1/30 a step (after the state's aims);
                // crouching, the lean aims at 0. Then the values move.
                if self.turning.is_some() && !self.landing_plays() {
                    if charging {
                        self.lean.release(self.surface);
                    } else {
                        (self.lean.anim_target, self.lean.anim_rate) = (0.0, 1.0 / 30.0);
                    }
                }
                self.lean.coast();
            }
            if crouching || entered || up {
            } else if pressing || wobbling {
                // The press's and the wobble's anims take the skate's place.
                self.skate = None;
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
                let braking = self.brake.value != 0.0;
                let brake = if charging { 0.0 } else { input.brake.clamp(0.0, 1.0) };
                if switched {
                    // `rider_aim_crouch` (`0x113F88`) also comes before the
                    // switch: backwards then, the lean unswitched, its brake
                    // target negated by the switch after.
                    self.aim_crouch_at(crouch, brake, true, -lean_before);
                    self.brake.target = -self.brake.target;
                } else {
                    self.aim_crouch_at(crouch, brake, self.vel.dot(fwd) < 0.0, lean_before);
                }
                if self.turning.is_some() && !charging {
                    self.brake.aim(0.0, 1.0 / 30.0);
                }
                if self.skate.is_some() {
                    self.crouch.aim(0.0, 1.0 / 30.0);
                    self.brake.aim(0.0, 1.0 / 30.0);
                } else if self.flourish.is_some() {
                    self.brake.aim(0.0, 1.0 / 30.0);
                } else if self.gate.is_none() && !charging && !braking && !switched && self.turning.is_none() && !self.landing_plays() && self.vel.length() < 833.3334 && (crouch > 0.0 || steer.abs() > 0.2) {
                    self.skate = Some(0.0);
                }
                self.crouch.step();
                self.brake.step();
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
            let switched = self.switch && self.boost == 0.0;
            let speed = vlen(self.vel);
            if self.cap < speed {
                self.vel = scale3(self.vel, fdiv(self.cap, speed));
            }
            // The spring's lengths toward the surface's × the model's scale,
            // at most 100 × dt a step (`0x13D8F8`).
            let size = self.size();
            let step = mul(dt, 100.0);
            for (k, &len) in su.spring.iter().enumerate() {
                let (value, target) = (self.spring[k], mul(size, len));
                self.spring[k] = if fadd(target, step) < value {
                    fsub(value, step)
                } else if value < fsub(target, step) {
                    fadd(value, step)
                } else {
                    target
                };
            }
            let (l1, l2) = (self.spring[0], self.spring[1]);
            // The velocity relative to the ground's (`+0x1E0` − `+0x3D0`),
            // split along the normal and the ground's forward and side as
            // the last probe left them (`+0x3A0`, `+0x3B0`).
            let g = self.ground_vel;
            let v0 = sub3(self.vel, g);
            let (ground_fwd, side) = (self.ground_fwd, self.ground_side);
            let vn = dot3(v0, n);
            let vf = dot3(v0, ground_fwd);
            let vs = dot3(v0, side);
            let l = -self.lean.value;
            let h = self.height;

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
            let w = self.brake.value.abs();
            let section_scale = if self.section > 16 { 0.499_995_1 } else { 1.0 };
            let push = if self.brake.value != 0.0 || self.finished {
                0.0
            } else {
                let along = if self.ground_flags & 0x10 != 0 {
                    1.0
                } else if let Some(line) = self.line_angle {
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
                let gain = if along <= 0.0 && self.section > 16 { 0.0 } else { 1.0 };
                // The boost's thrust, only while riding nearly straight (a
                // speed boost pushes at least 5.5 × the heading factor),
                // more up a slope (the ground's forward's Z, `+0x3A8`).
                let mut drive = mul(self.boost, 0.169_971_3);
                if 0.0 < self.speed_boost {
                    drive = mul(along, 5.5).max(drive);
                }
                let mut sum = 0.0;
                if 0.0 < drive {
                    let straight = fsub(0.079_999_98, self.lean.value.abs());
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
                    let skating = if self.skate.is_some() { 0.2 } else { 0.0 };
                    if (11..=13).contains(&self.section) {
                        gap = mul(gap, n.z.abs());
                    }
                    sum = fadd(sum, mul(along.max(mul(skating, 1.000_445_1)), gap));
                }
                mul(gain, fadd(mul(mul(su.push_gain, sum), section_scale), mul(self.crouch.value, 56.41298)))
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
                let depth = if surface::is_powder(self.surface) { fsub(0.5, fdiv(h, l2)) } else { 1.0 };
                let rising = fsub(self.vel.z, g.z);
                let up = if 0.0 < rising { 0.599_958_3 } else { 1.0 };
                let stance = if switched { 1.114_728_9 } else { 1.0 };
                let uphill = if 0.0 < vf && 0.0 < rising && self.surface == 13 { 34.841_446 } else { 1.0 };
                mul(fsub(mul(mul(mul(mul(-vf, depth), fadd(c, brake)), up), stance), stop), uphill)
            };

            // The side grip (`ground_side_grip`, `0x13D028`): against the
            // side slip when the lean opposes it, less while boosting.
            let grip = if (vs < 0.0 && 0.0 < l) || (0.0 < vs && l < 0.0) {
                let g = mul(vs, if 0.0 < l { l } else { -l });
                let g = mul(mul(g, curve(&SIDE_GRIP.0, mul(vf.abs(), 0.036))), -su.side_grip);
                if 0.0 < self.boost { mul(g, fdiv(1.0, fadd(mul(self.boost, 4.008_637_4), 1.0))) } else { g }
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
            if !self.lets_go {
                acc = add3(acc, scale3(n, -1000.0));
            }

            // More than the second length into the ground (`0x13DE08`): the
            // board pushed out along the normal (at most 10 cm), the
            // velocity and acceleration losing what goes into it.
            let mut v = v0;
            let sunk = fadd(l2, h).max(-10.000_001);
            if sunk < 0.0 {
                self.pos = sub3(self.pos, scale3(n, sunk));
                self.height = fsub(self.height, sunk);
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
            if !self.lets_go && self.height >= 0.0 {
                self.pos = sub3(self.pos, scale3(n, self.height));
                self.height = 0.0;
            }
            // Braking to a stop on gentle ground (`0x13DFE0`).
            let slow = dot3(v, v);
            // The drop's first height, before the move (`0x13DFBC`).
            if !std::mem::take(&mut self.board_normal_set) {
                self.board_normal = n;
            }
            self.board_normal_set = true;
            let before = dot3(self.pos, self.board_normal);
            if 0.5 < w && slow < 250_026.64 && 0.8661 < n.z {
                v = scale3(v, if slow < 2.0 { 0.0 } else { 0.9 });
                self.vel = add3(g, v);
                acc = Vec3::ZERO;
            }
            let moved = self.vel;
            // The integration (`0x13E0AC`–`0x13E120`): the place by the
            // velocity, then the velocity by the acceleration.
            let after = add3(self.pos, scale3(moved, dt));
            self.drop = fsub(before, dot3(after, self.board_normal));
            let whole = add3(moved, scale3(acc, dt));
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
                let crouched = fadd(mul(self.crouch.value, 0.995_568_1), 1.0);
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
                let q = mul(mul(fdiv(speed, 555.555_54).min(1.0), fsub(0.5, lined)), fadd(su.grip[0], su.grip[0])).max(0.0);
                let q = fadd(su.grip[1], q).min(1.0);
                let side = if yaw <= 0.0 { -l } else { l };
                let grip = if q <= mul(side, 0.9) { mul(mul(rate, 0.9), side) } else { mul(rate, q) };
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
            let target = crate::fpu::add3(self.pos, crate::fpu::scale3(moved, dt));
            if self.grounded {
                if !self.probe(world, target, v) {
                    self.grounded = false;
                    // The ground post-step off the ground: `rider_ollie(−1)`.
                    self.rider_ollie(-1.0);
                    if input.jump && self.press == 0 {
                        // Crouching, the crouch state goes on in the air.
                        self.crouch_air = true;
                        ev.crouching = true;
                    } else if wobbling {
                        // Wobbling, the wobble goes on in the air
                        // (`state_wobble` in physics mode 1) until its anim
                        // ends, then the fall.
                        ev.launched = true;
                    } else {
                        // Off the snow mid-press, the air state
                        // (`press_air`), not the fall.
                        self.falling = self.press == 0;
                        self.fall_wait = 2;
                        ev.launched = true;
                    }
                } else if !std::mem::take(&mut self.held_on) {
                    ev.surface_crash = self.surface == 0x12;
                    ev.reset_ground = self.ground_flags & 2 != 0;
                    // Step 13, in contact: the hit within 5 cm of the probe
                    // point across the new normal.
                    if self.probe_lateral < 5.0 {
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
            if self.finish.is_some() {
                self.lean.coast();
                self.crouch.step();
                self.brake.step();
            } else if self.falling && self.fall_wait == 2 {
                // The riding state's hand-over to the fall: no aims, the
                // smoothed values on toward their last ones. The fall's
                // entry (`0x12F620`) takes (lean, crouch)'s direction and
                // size for its lead.
                ev.falling = true;
                self.fall_wait = 1;
                let (x, y) = (self.lean.value, self.crouch.value);
                self.fall_lead = Some((fall_angle(x, y), x.abs().max(y)));
                self.lean.coast();
                self.crouch.step();
                self.brake.step();
            } else if self.falling && self.attacking {
                // A punch or block playing, the fall state does nothing
                // more (`rider_attack` returned 1): no aims, no end; the
                // smoothed values on toward their last ones.
                ev.falling = true;
                self.fall_wait = 0;
                self.lean.coast();
                self.crouch.step();
                self.brake.step();
            } else if self.falling {
                // The fall state (`state_fall`): the lean, its anim blend,
                // the crouch and the brake ease to 0 at 0.05 a tick (the
                // stick's direction from the start holds them only with a
                // grab combination held, not ported); then, the grab
                // capture over, the air state with its idle.
                ev.falling = true;
                self.fall_wait = 0;
                // Its end is checked before `rider_smooth_values` steps the
                // values after the state: on the last step's values.
                let eased = self.lean.value == 0.0 && self.crouch.value == 0.0 && self.brake.value == 0.0 && !self.fall_grab.0;
                // The stick leads the lean (`CruiseTurn`) and the crouch
                // (`CruiseCrouch`, 1 with `Handplant` held) while it keeps
                // within 90° of the entry's direction and past its size less
                // 0.5, and a grab taken at the first step stays held (none
                // taken, −1, is the capture's "not yet" too, and never ends
                // the lead); otherwise, and from then on, both aim at 0.
                if !self.fall_grab.0 && self.fall_grab.1.is_some_and(|g| g >= 0) {
                    self.fall_lead = None;
                }
                let (x, y) = (input.steer, if input.plant { 1.0 } else { input.tuck });
                let turn = |d: f32| d - (d * 0.159_154_94 + 0.5).floor() * std::f32::consts::TAU;
                let led = self.fall_lead.is_some_and(|(d, size)| (size - 0.5).max(0.0) < x.abs().max(y) && turn(fall_angle(x, y) - d).abs() <= 1.570_796_5);
                let (x, y) = if led { (x, y) } else { (0.0, 0.0) };
                if !led {
                    self.fall_lead = None;
                }
                // 0.05 a step, the aim's rate kept (the air state after it
                // coasts on toward the aim at it); the anim lean follows the
                // lean as it was.
                let step = 3.0 * dt;
                let was = self.lean.value;
                (self.lean.target, self.lean.rate) = (x, step);
                self.lean.value = crate::lean::approach(self.lean.value, x, step);
                (self.lean.anim_target, self.lean.anim_rate) = (was, step);
                self.lean.anim = crate::lean::approach(self.lean.anim, was, step);
                self.crouch.aim(y, step);
                self.brake.aim(0.0, step);
                self.crouch.step();
                self.brake.step();
                if eased {
                    self.falling = false;
                    ev.fall_ended = true;
                }
            } else if self.crouch_air {
                // The crouch state in the air (`state_crouch_input`): held,
                // the crouch aimed at 1 with no brake and the lean at its own
                // field within ±0.5; let go, the takeoff into the air state
                // with the prewind, the lean and crouch aimed at 0, no kick.
                ev.crouching = true;
                if input.jump {
                    let turn = input.stick().clamp(-1.0, 1.0);
                    self.lean.ride(turn, crate::fpu::vlen(self.vel), true, crate::lean::AnimAim::Rest, self.surface);
                    self.aim_crouch(1.0, 0.0, false);
                } else {
                    self.crouch_air = false;
                    ev.crouching = false;
                    ev.jumped = true;
                    self.lean.release(self.surface);
                    self.aim_crouch(0.0, 0.0, false);
                    self.lean.coast();
                }
                self.crouch.step();
                self.brake.step();
            } else if self.wobble.is_some() {
                // Wobbling in the air (`state_wobble`, physics mode 1): the
                // lean and the crouch aimed at 0 (`rider_aim_lean(0)`,
                // `rider_aim_crouch(0, 0)`), the anim lean at 0 at
                // 0.033333335; then the values move.
                self.lean.release(self.surface);
                self.aim_crouch(0.0, 0.0, false);
                (self.lean.anim_target, self.lean.anim_rate) = (0.0, 0.033_333_335);
                self.lean.coast();
                self.crouch.step();
                self.brake.step();
            } else {
                // The air state aims nothing: the lean, crouch and brake
                // move on toward their last aims (a jump's: 0).
                self.lean.coast();
                self.crouch.step();
                self.brake.step();
            }
            self.skate = None;
            if self.reset_if_stuck() {
                self.air_time = old_air_time;
                ev.respawn = true;
                return ev;
            }
            self.air_physics(world, t, dt);
        }
        // The turn round plays on, once, on the snow (riding or crouching),
        // at the controller's rate it started at.
        if let Some(t) = self.turning {
            let t = crate::fpu::add(t, crate::fpu::mul(self.anim_rate, dt));
            self.turning = (self.grounded && self.rail.is_none() && self.crash.is_none() && self.press == 0 && t < FINISH_TURN_TIME).then_some(t);
        }
        if self.grounded {
            self.air_time = 0.0;
            self.ground_time = crate::fpu::add(self.ground_time, dt);
            self.landing = None;
            (self.falling, self.crouch_air, self.fall_wait) = (false, false, 0);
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
        self.jump_held = input.jump;
        ev
    }

    /// Air physics after the state and checks (`ride_air_step`, `0x139A70`).
    /// Callers advance time and smooth aims; this does not run state input.
    fn air_physics(&mut self, world: &CollisionWorld, t: &Tuning, dt: f32) {
        // Copy the previous pose's drawn up +0x180 into normal +0x370;
        // keep the physics frame separate and clear ground velocity.
        self.normal = self.drawn_up.or(self.model_rot.map(|q| q * Vec3::Z)).unwrap_or(self.up);
        self.ground_vel = Vec3::ZERO;
        // `air_substep`: position uses the old velocity; weaker gravity
        // rising, horizontal drag, then predictor search and orientation.
        // The place and velocity the predictor's own flight's
        // (`air_predictor_step`): from where the search last started, so a
        // change since that didn't start it again (the ground post-step's
        // cap) goes.
        let (start, moved) = (self.pos, self.vel);
        let (place, vel) = self.predictor.step(dt, world, t, start, moved);
        self.vel = vel;
        self.sync_prediction();
        self.orient_to_landing();
        // `rider_sync_frame` again at the step's end (`0x139C64`).
        self.sync_frame(self.frame_quat());
        self.pos = place;
        // Touchdown and body walls run after this tick's pose.
        self.air_post = true;
    }

    /// The ollie (`state_crouch_input` letting the jump go, or a press's
    /// ollie out, `press_ollie`), in the state step before the physics:
    /// `rider_ollie` with the crouch as it stands (a full one out of a
    /// press): the kick along the normal tipped forward, the speed held to
    /// the cap, the penalty for jumping soon after touching down; then, from
    /// the crouch, the lean and the crouch aimed at 0 once (the air leaves
    /// those aims be); the air's physics mode, the landing predicted.
    fn ollie(&mut self) {
        let crouch = if self.press != 0 { 1.0 } else { self.crouch.value };
        self.rider_ollie(crouch);
        if self.press == 0 {
            self.lean.release(self.surface);
            self.aim_crouch(0.0, 0.0, false);
        }
        (self.charge, self.grounded) = (0.0, false);
        // The air's mode, set in the state step: `ground_leave` aims the
        // pitch and the board's alignment at 0, at 0.050000004 a tick
        // (gp−0x6FA8), before this tick's smoothing.
        self.pitch.aim(0.0, 0.050_000_004);
        self.align.aim(0.0, 0.050_000_004);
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
    fn rider_ollie(&mut self, crouch: f32) {
        // In the game's arithmetic, op by op (`0x114298`–`0x114C88`): the
        // EE's `mul.s`/`add.s`/`div.s` ([`crate::fpu::fadd`] …), the VU0's
        // vectors ([`crate::fpu::add3`] …, `vrsqrt` normalising).
        use crate::fpu::{add3, cos, cross3, dot3, fadd, fdiv, fsub, mul, scale3, sin, sub3, vlen, vrecip, vrsqrt};
        let unit = |v: Vec3| scale3(v, vrsqrt(dot3(v, v)));
        self.ollies = self.ollies.saturating_add(1);
        let n = self.normal;
        let v0 = self.vel;
        let speed = vlen(v0);
        let kick = if crouch < 0.0 {
            self.left_ground = -1;
            0.163_398_34
        } else {
            self.ollie_kick_at(crouch, speed)
        };
        let (cos_50, cos_70) = (cos(0.872_664_7), cos(1.221_730_6));
        if self.rail.is_some() {
            self.vel = add3(self.vel, scale3(self.up, kick));
        } else {
            let gfwd = self.ground_fwd;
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
                let (lo, hi) = (mul(self.cap, 0.5), mul(self.cap, 0.7));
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
        let old = self.prev_normal;
        let level = Vec3::new(old.x, old.y, 0.0);
        self.launch = if 0.0 < level.x.abs() || 0.0 < level.y.abs() { scale3(level, vrecip(vlen(level))) } else { Vec3::X };
        if old.z < 0.05 && -0.05 < old.z {
            let l = self.launch;
            self.vel = sub3(self.vel, scale3(l, fdiv(dot3(self.vel, l), dot3(l, l))));
            self.pos = add3(self.pos, scale3(l, 4.0));
            if self.ground_flags & 0x20 == 0 {
                self.vel = scale3(self.vel, 0.799_975_6);
            }
        }
        let s = vlen(self.vel);
        if self.cap < s {
            self.vel = scale3(self.vel, fdiv(self.cap, s));
        }
        if 0.0 <= crouch && !(11..=13).contains(&self.section) {
            self.vel = scale3(self.vel, ollie_keep(mul((self.ticks - self.touched) as f32, 0.016_666_668)));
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
    fn ollie_kick_at(&self, c: f32, speed: f32) -> f32 {
        use crate::fpu::{fadd, mul};
        let factor = if speed < 972.180_85 { fadd(mul(speed, 0.357_146_68), 361.203_13) } else { 708.414_25 };
        let k = mul(mul(c, c), factor);
        if 361.203_13 <= k { k.min(708.414_25) } else { 361.203_13 }
    }

    /// [`Board::aim_crouch`], then both values step (`rider_smooth_values`).
    fn aim_crouch_and_brake(&mut self, crouch: f32, brake: f32, backward: bool) {
        self.aim_crouch(crouch, brake, backward);
        self.crouch.step();
        self.brake.step();
    }

    /// `rider_aim_crouch` (`0x113F88`): aims the crouch at `crouch` and the
    /// brake at `brake`, each cancelling the other. No brake while crouching
    /// or riding backwards.
    fn aim_crouch(&mut self, crouch: f32, brake: f32, backward: bool) {
        self.aim_crouch_at(crouch, brake, backward, self.lean.value);
    }

    /// [`Board::aim_crouch`] with the lean it reads (`+0x1F0`).
    fn aim_crouch_at(&mut self, crouch: f32, brake: f32, backward: bool, lean: f32) {
        if crouch > 0.0 && self.brake.value != 0.0 {
            self.brake.aim(0.0, 0.041662414);
        } else if brake > 0.0 && self.crouch.value != 0.0 {
            self.crouch.aim(0.0, 0.10000183);
        } else {
            // In the EE's arithmetic (`0x11400C`–`0x11412C`).
            use crate::fpu::{fsub, mul};
            let gap = fsub(crouch, self.crouch.value).abs();
            self.crouch.aim(crouch, if 0.1 <= gap { mul(gap, 0.10000183) } else { 0.010000183 });
            let brake = if self.crouch.value > 0.0 || backward { 0.0 } else { brake };
            // Negative when braking starts while leaning left, and stays so.
            let w = self.brake.value;
            let positive = (w.abs() > 0.1 || lean >= 0.0) && (w >= -0.1 || lean >= 0.1);
            let brake = if positive { brake } else { -brake };
            let gap = fsub(brake, w).abs();
            self.brake.aim(brake, mul(if 0.1 <= gap { gap.min(1.0) } else { 0.1 }, 0.041662414));
        }
    }

    /// The ground probe (`ground_probe`, step 11) and leaving the ground
    /// (step 12): from the board at `target` moved sideways by the lean
    /// (45 × the scale × the lean, as `rider_lean` moves the root), down the
    /// old normal; the height above what it finds; off the ground with no
    /// contact or higher than P[4]. The probe sets the ground's fields
    /// before that test, so the board leaves with them: the hit's, or with
    /// none the normal +Z and surface 0. Then, before the test (`0x13EBF4`),
    /// off powder (and surface 13) by the new surface the velocity loses
    /// 40% of its part along the new normal (the change at most 40 cm/s
    /// down) and keeps its speed, whether the board stays or leaves. P[4]
    /// is from the surface record the step started with (`+0x438` as it
    /// was, `0x13D8F4`), not the probe's: riding from powder (30 cm) on to
    /// snow (2.7 cm), the board stays on for that step.
    fn probe(&mut self, world: &CollisionWorld, target: Vec3, rel: Vec3) -> bool {
        self.prev_normal = self.normal;
        let leave = surface::surface(self.surface).leave_height;
        let n = self.normal;
        // In VU0's arithmetic (`0x13D220`–`0x13D2D4`): the scale × (the lean
        // × 45) along the side, the segment's ends from there.
        use crate::fpu::{add3, mul, scale3};
        let at = add3(target, scale3(self.ground_side, mul(self.size(), mul(self.lean.value, 45.0))));
        let from = add3(at, scale3(n, -100.0));
        let to = add3(at, scale3(n, 200.0));
        // The query's segment (`0x32DBC8`'s `vsub`), which the refine
        // solves along.
        let seg = Vec3::new(crate::fpu::sub(to.x, from.x), crate::fpu::sub(to.y, from.y), crate::fpu::sub(to.z, from.z));
        self.pos = target;
        // From 100 below to 200 above, against the rider's near set
        // (`world_segment_hits` with the segments' cache): those within 73°
        // of the old normal first, then the one nearest 50 above, then an
        // instance's over a patch's and the lower id.
        let mut hits = Vec::new();
        world.near_segment_hits_along(&self.near, &mut self.segment_cache, from, n, 300.0, seg, &mut hits);
        let Some(hit) = hits.into_iter().min_by(|a, b| {
            let key = |h: &crate::collide::Hit| (h.outward.dot(n) < 0.3, (h.t - 150.0).abs(), world.pick_rank(h.tri));
            let (ka, kb) = (key(a), key(b));
            ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1)).then(ka.2.cmp(&kb.2))
        }) else {
            (self.normal, self.surface, self.ground_patch, self.ground_vel) = (Vec3::Z, 0, None, Vec3::ZERO);
            self.set_ground_side();
            self.ground_bounce(rel);
            return false;
        };
        self.ground_patch = world.patch_hit(&hit, from, seg).map(|(id, u, v, _)| (id, u, v));
        // The ground's velocity: its object's motion at the hit (`+0x154`).
        self.ground_vel = world.motion(hit.tri, hit.copy, hit.point);
        // The height and the lateral distance in VU0's arithmetic
        // (`0x13D750`–`0x13D7EC`): the probe point less the hit, along the
        // hit's normal.
        let off = crate::fpu::sub3(at, hit.point);
        let h = crate::fpu::dot3(off, hit.outward);
        let surface = world.tris[hit.tri as usize].surface;
        self.height = h;
        let across = crate::fpu::sub3(off, scale3(hit.outward, h));
        self.probe_lateral = crate::fpu::sqrt(crate::fpu::dot3(across, across));
        self.normal = hit.outward;
        self.ground_point = hit.point;
        self.set_ground_side();
        self.surface = surface;
        self.location = world.tris[hit.tri as usize].location;
        let flags = world.patch_flags(hit.tri);
        if flags != 0xFFFF {
            self.ground_flags = flags;
        }
        self.ground_bounce(rel);
        // Higher than P[4] with `+0x308` 0 (the button code's), the
        // board stays on and the step ends there (`0x13ED4C`: only no
        // contact leaves then).
        if h > leave && !self.lets_go {
            self.held_on = true;
            return true;
        }
        h <= leave
    }

    /// After the probe (`0x13EBF4`), on the ground's new surface unless
    /// powder or 13: the velocity relative to the old ground (`rel`, the
    /// step's after its integration) loses 40% of its part along the new
    /// normal (the change's Z at least −40 cm/s) and is put back to its
    /// speed; the velocity is that on the new ground's (`+0x3D0`, as the
    /// probe left it).
    fn ground_bounce(&mut self, rel: Vec3) {
        if surface::is_powder(self.surface) || self.surface == 13 {
            return;
        }
        // In the game's arithmetic (`0x13EC18`–`0x13ED24`).
        use crate::fpu::{add3, dot3, fdiv, mul, scale3, vlen};
        let n = self.normal;
        let into = dot3(rel, n);
        let speed = vlen(rel);
        let mut lost = scale3(n, mul(into, -0.4));
        if lost.z < -40.0 {
            lost.z = -40.0;
        }
        let mut rel = add3(rel, lost);
        let len = vlen(rel);
        if len != 0.0 {
            rel = scale3(rel, fdiv(speed, len));
        }
        self.vel = add3(self.ground_vel, rel);
    }

    /// The touchdown (`air_touchdown`, `0x139C88`, after each air step).
    /// The contact (`air_contact`, `0x13A7B0`) is the hit nearest 30 cm
    /// above the posed `board_rootg` on a segment along the drawn up
    /// (`Rider+0x180`), 200 cm below the bone to 200 cm above it
    /// ([`Board::bone`], the last pose's; the pick value 0.575); at or above
    /// the bone, with the board moving into the
    /// surface's outward side (the normal as the game's query reports it,
    /// so an overhang's underside met from below isn't landed on), it lands. A board the air anims hold up (the fall clips: 16–26
    /// cm over the root) lands with the root that far under the snow; the
    /// game leaves the root where it is unless deeper than the surface's long
    /// spring length (record float 6, unscaled), lifting it by the rest. The
    /// surface takes away its share of the speed into the ground and caps
    /// what's left (powder); none is given back along the slope. No slope is
    /// too steep. Without the anims the root stands in for the bone and is
    /// put on the surface. On a patch with flag bit 1 it's a reset instead
    /// (the surfaces' own reset float 17 is never set in a race).
    fn land(&mut self, world: &CollisionWorld, ev: &mut Events) {
        use crate::fpu::{add3, dot3, fsub, scale3, sub3, vlen};
        // Along the rider's up now, through the board root as the last
        // pose left it.
        let (up, at) = match self.bone_at {
            Some((at, up)) => (up, at),
            None => (self.normal, self.pos),
        };
        // `air_contact`'s pick (`world_segment_pick`, `0x333D98`, on the
        // rider's near set with the segments' cache): of the
        // segment's hits, the one whose fraction from the bottom is nearest
        // 0.575 (30 cm above the bone); on a tie an object's over the
        // terrain's, then the lower id. Below the bone (a fraction under
        // 0.5), no landing. On a patch the fraction is the flat triangle's,
        // which the refine onto the curved patch leaves as it was
        // ([`CollisionWorld::on_surface`]): the board lands where the grid
        // reaches it, up to a few cm before the curved snow does.
        // The segment (`0x13A7F8`–`0x13A870`): the bone ∓ the up × 200,
        // its own end − start the refine solves along.
        let reach = scale3(up, 200.0);
        let (from, to) = (sub3(at, reach), add3(at, reach));
        let seg = sub3(to, from);
        let mut hits = Vec::new();
        world.near_segment_hits_along(&self.near, &mut self.segment_cache, from, up, 400.0, seg, &mut hits);
        let Some(hit) = hits.into_iter().min_by(|a, b| {
            let key = |h: &crate::collide::Hit| ((h.t - 230.0).abs(), world.pick_rank(h.tri));
            let (ka, kb) = (key(a), key(b));
            ka.0.total_cmp(&kb.0).then(ka.1.cmp(&kb.1))
        }) else {
            return;
        };
        if hit.t < 200.0 {
            return;
        }
        // The surface's own outward normal, as the game's query reports it
        // (terrain: up on the snow); moving out of it (an overhang's
        // underside, met from below), no landing. Into it as it moves: its
        // object's motion at the hit (`air_contact` asks its `+0x154`).
        let n = hit.outward;
        let ground = world.motion(hit.tri, hit.copy, hit.point);
        let into = dot3(sub3(self.vel, ground), n);
        if into >= 0.0 {
            return;
        }
        // The speed at the touchdown (`0x139D54`), a clean landing's puff.
        let speed = vlen(self.vel);
        // Out of the air state (`state_air_exit`, from `air_touchdown` in
        // state 5): the drawn rotation into the frame, before the lift.
        // (Not the wobble's, state 3, nor the fall's or the crouch's.)
        if !self.falling && !self.crouch_air && self.wobble.is_none() {
            self.air_exit();
            self.air_exited = true;
        }
        // On a patch whose flags have bit 1 it's no landing but a fall back
        // to the path (`rider_reset_to_path(…, 1)`).
        let flags = world.patch_flags(hit.tri);
        // `air_touchdown` resets there (`0x139DD8`) and leaves, before
        // `rider_bounds` and the body's walls (`0x13A790`).
        if flags != 0xFFFF && flags & 2 != 0 {
            self.ground_flags = flags;
            ev.reset_ground = true;
            ev.reset_touchdown = true;
            self.reset_to_path(1);
            return;
        }
        self.surface = world.tris[hit.tri as usize].surface;
        self.ground_point = hit.point;
        self.ground_vel = ground;
        self.location = world.tris[hit.tri as usize].location;
        // The ground instance the effects sample: the patch landed on and
        // the (s, t) there, or none on anything else (`0x139E98`–`0x139ED8`:
        // `Rider+0x430` the patch's id or −1, `+0xAAC`, `+0xAB0`).
        self.ground_patch = world.patch_hit(&hit, from, seg).map(|(id, u, v, _)| (id, u, v));
        let s = surface::surface(self.surface);
        // In the game's arithmetic (`0x139DE8`–`0x139F9C`, `0x13A0C0`–
        // `0x13A148`): the lift out by the depth past the spring's long
        // length, the velocity into the ground × the surface's share taken
        // away (n × −into, then × the share), what's left into it held to
        // the surface's most, the normal (and the last one, `+0x380`, with
        // it), the ground's forward and side, the height.
        let height = match self.bone {
            Some(_) => {
                let depth = fsub(dot3(sub3(hit.point, self.pos), n), s.spring[1]);
                if 0.0 < depth {
                    self.rider_move(scale3(n, depth));
                }
                dot3(sub3(self.pos, hit.point), n)
            }
            None => {
                self.pos = hit.point;
                0.0
            }
        };
        self.vel = add3(self.vel, scale3(scale3(n, -into), s.land[0]));
        let left = -dot3(self.vel, n);
        if s.land[1] < left {
            self.vel = add3(self.vel, scale3(n, fsub(left, s.land[1])));
        }
        self.normal = n;
        self.prev_normal = n;
        // The ground's forward and side (`+0x3A0`, `+0x3B0`) from the frame
        // as the air's exit left it and the hit's normal, which the first
        // ground step's probe moves sideways along by the lean.
        self.set_ground_side();
        self.grounded = true;
        self.height = height;
        // State 10's clean touchdown enters riding (`air_touchdown`), and
        // so does the wobble's (state 3 in the air): every state but the
        // Uber grind (0xC), the crouch (2) and an air press goes to riding
        // (`0x13A5D0`), whatever its anim (Intimidator's rider 2 at 479,
        // 30 ticks into the 47 of stumble 0x3A).
        self.finish = None;
        self.wobble = None;
        ev.landed = Some(-into);
        ev.landing_puff = Some(PuffAsk { strength: speed, place: hit.point, normal: n });
    }

    /// `state_air_exit`'s `air_apply_rotation` on the root (`0x134DD0`,
    /// then `rider_sync_frame`): the frame takes the drawn spin and flip for
    /// good, turned about the hips as the pose turns the model, so the
    /// root moves by the pivot's change; what the last pose placed stays
    /// where it is in the world (the model isn't moved: no `rider_move`).
    pub fn air_exit(&mut self) {
        // In the game's arithmetic (`air_apply_rotation` on `+0x110`,
        // `+0x120`, then `rider_sync_frame`), the hips' local place turned
        // with the stance's half turn of the roots, as the pose's; the
        // share eased once more (`exit_share`).
        let h = self.hips_pivot;
        let (p, q) = air_apply_rotation(self.pos, Vec4::from(self.frame_quat()), Some(h), self.drawn, self.exit_share);
        let d = crate::fpu::sub3(p, self.pos);
        self.pos = p;
        self.sync_frame(Quat::from_vec4(q));
        self.posed_at += d;
        if let Some(body) = &mut self.body {
            body.iter_mut().for_each(|s| *s -= d);
        }
        if let Some((hips, _)) = &mut self.hips {
            *hips -= d;
        }
        if let Some(f) = &mut self.last_frame {
            f.at -= d;
        }
        // The normal (`+0x370`) stays the drawn up the air step left in it.
        (self.drawn, self.drawn_share) = ([0.0; 2], 0.0);
    }

    /// The heading made square to the ground, as the port rides it, after
    /// a clean landing (the game's frame is left as the air's exit made it
    /// and eases on the ground).
    pub fn flatten_heading(&mut self) {
        if let Some(h) = flatten(self.heading, self.normal) {
            self.heading = h;
        }
    }

    /// The model's size (`+0x140`, `rider_size` `0x14EFA8`): an outfit's,
    /// else its character's ([`SIZES`] × 0.01 in the EE's arithmetic).
    pub fn size(&self) -> f32 {
        self.outfit_size.unwrap_or_else(|| crate::fpu::mul(f32::from(SIZES.get(self.character).copied().unwrap_or(85)), 0.01))
    }

    /// Whether a landing's anim plays (category 10, on the ground: clip 151
    /// for 25 frames, the others 30), which keeps the skate and the
    /// flourish from starting and the anim lean at 0.
    pub fn landing_plays(&self) -> bool {
        self.landing_clip.is_some_and(|clip| {
            let length = crate::anim::landing_length(clip);
            self.grounded && self.landing_anim.map_or(self.ground_time < length, |t| t.is_some_and(|t| t < length))
        })
    }

    /// Where the last pose put the board root in the world, if posed.
    pub fn posed_board_root(&self) -> Option<Vec3> {
        self.bone_at.map(|(at, _)| at)
    }

    /// Where the board is drawn: the posed board root, or the lost board
    /// while it flies on its own (`Rider+0x150`), as the traces' `board`
    /// shows it (trace 13's crash at 7473: the column moves with the lost
    /// board's flight, at its velocity and through its bounces, apart from
    /// the rider).
    pub fn drawn_board_place(&self) -> Option<Vec3> {
        match self.lost_board {
            Some(l) => Some(l.pos),
            None => self.posed_board_root(),
        }
    }

    /// Whether this step's state boosts (`rider_boost` given the button):
    /// riding, pressing, crouching for a jump (off the ground too) and
    /// grinding, and wobbling; the air, the fall, a crash, the gate, a
    /// reset, a stall and the finish call it with nothing held.
    pub fn boosting(&self) -> bool {
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        free && !self.falling && (self.grounded || self.crouch_air || self.rail.is_some() || self.press != 0)
    }

    /// This step's state is the riding state's hand-over to the fall
    /// (`0x131CC0`, early in `state_ride_input`, which then returns before
    /// `rider_boost`): the boost is left as it stands, no meter taken.
    pub fn handing_to_fall(&self) -> bool {
        self.falling && self.fall_wait == 2 && !self.grounded && self.finish.is_none()
    }

    /// The riding/crouch states' first check (`rider_check_finished`, 0x116378),
    /// before attacks, reactions, jumps and new aims. A punch does not
    /// postpone the handover. State 7 (ordinary grinding) has no finish check.
    pub fn finish_pending(&self) -> bool {
        self.finished && self.finish.is_none()
            && (if self.rail.is_some() { self.press != 0 || self.jump_held }
                else { self.grounded || self.press != 0 || self.crouch_air || self.falling && self.fall_wait == 2 })
            && self.crash.is_none() && self.gate.is_none() && self.reset.is_none()
            && self.stall.is_none() && self.wobble.is_none() && !self.got_up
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
        let grinding = (self.rail.is_some() || self.grind_waiting()) && !input.jump && !self.rail_crouch && self.wobble.is_none();
        free && (grinding || (self.rail.is_none() && self.grounded && self.press != 0)) || self.riding(input)
    }

    /// Let go by the rail with the grind state still waiting on a rail
    /// spin's marker 0 (`0x132770` returns 0): this step the grind state
    /// goes on past its leave to its jump, Uber check, boost, balance,
    /// reaction and glances (`state_grind`), as on the rail.
    pub fn grind_waiting(&self) -> bool {
        self.rail.is_none() && !self.grounded && !self.crouch_air && !self.falling
            && self.rail_off.is_some_and(|(_, spin)| spin.is_some_and(|(anim, t)| t < f32::from(crate::trick::RAIL_SPIN_FRAMES[usize::from(anim - 0x31)].1) / 30.0))
    }

    /// Whether the rider is in the riding state now, as a step's parts
    /// change it: leaving it for any but the fall (`state_ride_leave`,
    /// `0x131C30`), or the fall for any but riding (`0x12FB68`), lets a held
    /// punch or block go (its hold stopped over 0.1 s, it at rate 1 again).
    pub fn leave_riding(&mut self, riding: bool) {
        if (self.riding_state || self.fall_state) && !riding && !self.falling
            && let Some(f) = self.fight.as_mut().filter(|f| f.on_layer())
        {
            f.let_go();
        }
        (self.riding_state, self.fall_state) = (riding, self.falling);
    }

    /// Whether this step is the riding state's (state 0): on the ground,
    /// not pressing, wobbling, on a rail, nor letting the jump go into a
    /// crouch or crouching for one.
    /// The jump of the riding, press and grind states (`rider_rail_jump`,
    /// `0x1162C8`, states 0, 1 and 7) for a pad with `JumpPressed`: it
    /// hands over to the crouch (state 2) on the press, or on `JumpHeld`
    /// only while `Rider+0x360` is 0 (each of the three states' entry
    /// clears it; the call sets it to 1 on every step it doesn't hand
    /// over). A jump held on without either crouches nothing: the state
    /// goes on, and its let-go jumps nothing; so it is taken off. The
    /// Uber grind (`uber`, state 12) doesn't call it.
    pub fn rider_rail_jump(&mut self, input: Input, uber: bool) -> Input {
        let Some(pressed) = input.jump_pressed else { return input };
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none() && self.wobble.is_none() && !uber;
        // The state stepping: the press (on the snow or a rail) or the
        // grind, neither crouching already (the jump held into it).
        let state = if !free || self.jump_held || self.crouch_air || !self.grounded && self.rail.is_none() {
            0
        } else if self.press != 0 {
            1
        } else if self.rail.is_some() {
            7
        } else {
            0
        };
        if state != 0 {
            let first = self.jump_latch != state;
            let hands_over = input.jump && (pressed || first);
            self.jump_latch = if hands_over { 0 } else { state };
            return if input.jump && !hands_over { Input { jump: false, ..input } } else { input };
        }
        self.jump_latch = 0;
        let first = !self.snow_last && !self.crouch_air;
        let riding = self.riding(&Input { jump: false, ..input }) && !self.crouch_air;
        if riding && input.jump && !pressed && !first { Input { jump: false, ..input } } else { input }
    }

    pub fn riding(&self, input: &Input) -> bool {
        let free = self.crash.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        free && self.rail.is_none() && self.grounded && self.press == 0 && self.wobble.is_none() && !input.jump && !self.jump_held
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
        let riding = self.grounded && self.rail.is_none() && self.crash.is_none() && self.press == 0 && self.wobble.is_none() && self.gate.is_none() && self.reset.is_none() && self.stall.is_none() && self.finish.is_none();
        if !riding || input.jump || self.jump_held || self.skate.is_some() || self.landing_plays() || self.flourish.is_some() || self.turning.is_some() || self.brake.value != 0.0 {
            return false;
        }
        let n = self.normal;
        let fwd = flatten(self.heading, n).or_else(|| flatten(self.vel, n)).unwrap_or(self.heading);
        if self.ground_spin == 0.0 && self.vel.dot(fwd) <= -111.111115 {
            return false;
        }
        let speed = self.vel.length();
        let steer = if self.attacking { input.steer.clamp(-0.5, 0.5) } else { input.steer };
        if speed < 833.3334 && (input.tuck > 0.0 || steer.abs() > 0.2) {
            return false;
        }
        self.surface != 4 && self.lean.anim.abs() > 0.6 && n.cross(fwd).normalize_or_zero().z.abs() > 0.7
    }

    /// The flourish started by the coin (anim 0x11 for an anim lean to the
    /// right, the stance flag turning it round, else 0x10).
    pub fn flourish_by(&mut self) {
        let lean = if self.stance() { -self.lean.anim } else { self.lean.anim };
        self.flourish = Some((if lean < 0.0 { 0x10 } else { 0x11 }, 0.0));
    }

    /// The frame `rider_pose` (`0x11EB98`) turns the model's root in, in
    /// the port's terms ([`crate::pose::RootFrame`]): the root's rotation
    /// (`+0x120`: the board's up, `+0x1C0`, with the heading square to it),
    /// turned round with the stance flag and across a rail, before and
    /// after the drawn spin and flip; `rider_lean`'s turns (`0x11FA10`: the
    /// lean and the pitch as the pose is made, `+0x1F0` and `+0x208`, each
    /// less twice the brake down to 0, and the handplant's tilt), taken from
    /// the game's root into that turned frame; and the lean's shift along
    /// the board's side in the ground's plane (`+0x3B0`, × 45 × the model's
    /// size × the lean).
    pub fn pose_frame(&self) -> crate::pose::RootFrame {
        self.pose_frame_with_tilt(self.stall.map_or(0.0, |s| s.tilt))
    }

    fn pose_frame_with_tilt(&self, tilt: f32) -> crate::pose::RootFrame {
        let heading = self.rail_model_heading();
        let drawn = crate::crash::Axes::drawn(heading, self.up, self.drawn[0], self.drawn[1], self.drawn_share);
        let rest = crate::crash::Axes::drawn(heading, self.up, 0.0, 0.0, 0.0);
        let turn = if self.stance() { -1.0 } else { 1.0 };
        let cols = |a: &crate::crash::Axes| Mat3::from_cols(a.side * turn, a.forward * turn, a.up);
        // The turn the game makes in the model's root bones instead: about
        // the up, from the board's frame to the turned one.
        let plain = crate::crash::Axes::drawn(self.heading, self.up, 0.0, 0.0, 0.0).forward;
        let turned = rest.forward * turn;
        let root_turn = plain.cross(turned).dot(rest.up).atan2(plain.dot(turned));
        let less = |v: f32| v.signum() * (v.abs() - 2.0 * self.brake.value.abs()).max(0.0);
        let (lean, stand) = crate::pose::tilts(less(self.lean.value), less(self.pitch.value), tilt);
        let z = Quat::from_rotation_z(root_turn);
        crate::pose::RootFrame {
            rest: cols(&rest),
            drawn: cols(&drawn),
            lean: (z.inverse() * lean * z).normalize(),
            stand: (z.inverse() * stand * z).normalize(),
            shift: self.ground_side * (crate::pose::LEAN_SHIFT * self.size() * self.lean.value),
            root_turn,
        }
    }

    /// `rider_lean` (`0x11FA10`) on the rider's root itself, then
    /// `rider_sync_frame`, as the rail's entry calls them (`0x13AD20`): the
    /// place takes the lean's shift and its turn about the board root (as
    /// the last pose left it), the frame the turn, the frame's up becoming
    /// the up the rail step turns from.
    /// In the game's arithmetic: `rider_lean` on the root (place `+0x110`,
    /// rotation `+0x120`, [`Board::lean_root`]) and `rider_sync_frame`.
    fn fold_lean(&mut self) {
        let (p, q) = self.lean_root(self.pos, Vec4::from(self.frame_quat()), self.bone);
        self.pos = p;
        self.sync_frame(Quat::from_vec4(q));
        self.normal = self.up;
    }

    fn fold_lean_with_tilt(&mut self, tilt: f32) {
        let f = self.pose_frame_with_tilt(tilt);
        let p = self.bone.unwrap_or(Vec3::ZERO);
        let (at, _) = crate::pose::leaned_root(f.rest, f.rest, f.lean, f.stand, p, Vec3::ZERO);
        self.pos += f.shift + at;
        let turn = Quat::from_mat3(&(f.rest * Mat3::from_quat(f.lean * f.stand) * f.rest.transpose())).normalize();
        self.heading = (turn * self.heading).normalize();
        self.up = (turn * self.up).normalize();
        self.normal = self.up;
    }

    /// `state_stall_input` (0x132A30): fold the current pose before
    /// clearing lean, pitch and plant tilt. The animation lean is kept.
    pub(crate) fn release_stall_lean(&mut self, tilt: f32) {
        self.fold_lean_with_tilt(tilt);
        (self.lean.value, self.lean.target, self.lean.rate) = (0.0, 0.0, 0.0);
        self.pitch = Smoothed::default();
    }

    /// The pose's board root (`crate::anim`, after each step): its place in
    /// the model (× the model's scale: X side, Y forward, Z up, before the
    /// stance's turn), and where `rider_pose` puts it in the world: a root
    /// bone, it takes the model's root ([`crate::pose::leaned_root`]), which
    /// the drawn rotation turned about the hips, then `rider_lean` about the
    /// board root itself, and shifted; then the chatter's raise along
    /// the ground's normal. With it, the drawn rider's up (`+0x180`). The
    /// game's model holds the bones the last pose left (`rider_pose`, after
    /// the physics), so the air's touchdown, the post-step's, meets the
    /// ground through that point and along that up (`air_contact`,
    /// `0x13A7B0`).
    pub fn pose_bone(&mut self, bone: Option<Vec3>) {
        self.bone = bone;
        self.posed_at = self.pos;
        // In the game's arithmetic but across a rail's grind stance (3, 4:
        // the model's roots turned a quarter, `anim_turn_roots`), `model_fk`
        // (`0x30FF28`) placing the root bone: the leaned root's place + its
        // rotation applied to the bone's local place. The stance flag's
        // half turn of the roots (`anim_turn_roots` with (0, 0, ±1, 0))
        // takes the locals' x and y negated, exactly.
        // `bone` and the hips' pivot are as the blender left them, the
        // stance flag's half turn of the roots in them.
        if let Some(b) = bone.filter(|_| !matches!(self.grind_stance(), 3 | 4)) {
            use crate::fpu::{add3, quat_rotate, scale3};
            let (p, q) = self.pose_root(Some((b, self.hips_pivot)));
            let raise = if self.align.value != 0.0 && 0.0 < self.raise { scale3(scale3(self.normal, self.raise), self.align.value) } else { Vec3::ZERO };
            self.bone_at = Some((add3(add3(quat_rotate(q, b), p), raise), self.pose_up()));
            return;
        }
        let turned = |v: Vec3| if self.stance() { Vec3::new(-v.x, -v.y, v.z) } else { v };
        self.bone_at = bone.map(|b| {
            let f = self.pose_frame();
            let b = turned(b);
            let (root, rot) = crate::pose::leaned_root(f.rest, f.drawn, f.lean, f.stand, b, turned(self.hips_pivot));
            // The chatter's raise along the ground normal (`rider_pose`).
            let raise = self.normal * (self.raise.max(0.0) * self.align.value);
            (self.pos + f.shift + root + rot * b + raise, rot.z_axis)
        });
    }

    /// The sphere tree's centres now: as posed and moved with the rider
    /// (`rider_move`), or, with the root set from elsewhere since (a
    /// replay's resync), carried by the root's move.
    pub fn tree_now(&self) -> Option<[Vec3; 10]> {
        let tree = self.tree?;
        Some(if self.tree_at == self.pos { tree } else { tree.map(|c| c + (self.pos - self.tree_at)) })
    }

    /// The pose as the game made it ([`crate::anim::Library::pose_exact`]):
    /// the sphere tree's centres (the bones of `spheres`), the hips, the
    /// board root (its local place × the scale and its place in the world),
    /// the drawn matrix (the leaned root), the model's frame and bones.
    pub fn take_pose(&mut self, e: &crate::anim::Exact, spheres: &[usize; 10], absorb: f32) {
        use crate::model::{BOARD_CHILD, BOARD_ROOT, BONES};
        let at = |i: usize| e.world[i].0.truncate();
        let rot = |i: usize| Quat::from_vec4(e.world[i].1);
        let tree = spheres.map(at);
        self.tree = Some(tree);
        self.tree_at = self.pos;
        self.body = Some(tree.map(|c| c - self.pos));
        let hips_y = rot(0) * Vec3::Y;
        self.hips_at = Some((at(0), hips_y));
        self.child_at = Some((at(BOARD_CHILD), rot(BOARD_CHILD)));
        self.hips = Some((at(0) - self.pos, hips_y));
        self.board_rot = Some(rot(BOARD_ROOT));
        let (p, q) = e.root;
        (self.model_rot, self.model_at) = (Some(Quat::from_vec4(q)), Some(p));
        self.drawn_up = Some(self.pose_up());
        let lift = crate::fpu::quat_rotate(q, Vec3::new(0.0, 0.0, absorb));
        let axes = Quat::from_mat3(&self.pose_frame().drawn).normalize();
        let hips = (e.locals.t[0].truncate(), Quat::from_vec4(e.locals.r[0]));
        self.last_frame = Some(crate::pose::Frame { at: p - self.pos, rot: Quat::from_vec4(q), lift, scale: self.size(), hips, axes });
        let mut bones = crate::pose::Bones { bones: [(Vec3::ZERO, Quat::IDENTITY); crate::pose::BONES], board_child: (at(BOARD_CHILD) - self.pos, rot(BOARD_CHILD)) };
        for (i, slot) in bones.bones.iter_mut().enumerate().take(BONES.min(crate::pose::BONES)) {
            *slot = (at(i) - self.pos, rot(i));
        }
        self.posed_bones = Some(bones);
        self.hips_pivot = e.hips_local;
        self.bone = Some(e.board_local);
        self.posed_at = self.pos;
        self.bone_at = Some((at(BOARD_ROOT), self.pose_up()));
    }

    /// The tumble's body on the ground (`tumble_ground_post`, `0x138640`):
    /// the sphere tree against the world, floors within 0.8 of the ground's
    /// normal left out, the deepest hit; a hit pointing into the ground is
    /// taken square to it (straight down, nothing); out by 1.1 × the depth,
    /// and coming in (or still) the velocity gains n × (the speed in +
    /// clamp(half of it, 27.8, 555.6)). Below 50 cm/s the velocity stops,
    /// after the contacts that follow (`rider_bounds`,
    /// `rider_instance_contact`, `rider_contact`: [`Board::post_step`]).
    fn tumble_ground_post(&mut self, world: &CollisionWorld, t: &Tuning) {
        let (spheres, bound) = crate::object::spheres(self, t);
        if let Some(c) = world.near_body_contact(&self.near, &mut self.body_cache, &spheres, bound, self.normal, true) {
            let g = self.normal;
            let along = c.normal.dot(g);
            if along > -0.9999 {
                let n = if along < 0.0 { (c.normal - g * along).normalize_or(c.normal) } else { c.normal };
                self.rider_move(n * (c.depth * 1.1));
                // Into it as it moves (its `+0x154` asked).
                let into = -n.dot(self.vel - world.motion(c.tri, c.copy, c.point));
                if into >= 0.0 {
                    self.vel += n * (into + (into * 0.5).clamp(27.777_78, 555.555_54));
                }
            }
        }
        self.tumble_stop = true;
    }

    /// `tumble_probe` (`0x138960`), the tumble's ground probe on the ground
    /// (along the ground's normal) and at a hit in the air (along the hit's):
    /// a segment from 200 cm behind the root to 200 cm before it along
    /// `dir`, type 2, onto the curved patch, its hit by `world_segment_pick`
    /// (the fraction nearest 0.575, the flat triangle's, then an instance's
    /// over a patch's and the lower id). A hit's patch, or none, becomes
    /// the ground the effects sample (`+0x430`, `+0xAAC`, `+0xAB0`:
    /// [`Board::ground_patch`]); with no hit it stays.
    fn tumble_probe(&mut self, world: &CollisionWorld, dir: Vec3) -> Option<crate::collide::Hit> {
        // The ends in VU0's arithmetic (`0x1389A0`–`0x1389FC`): the root ∓
        // dir × 200; the query's segment their difference (`0x32DBC8`).
        use crate::fpu::{add3, scale3, sub3};
        let mut hits = Vec::new();
        let from = sub3(self.pos, scale3(dir, 200.0));
        let to = add3(self.pos, scale3(dir, 200.0));
        let seg = sub3(to, from);
        world.near_segment_hits_along(&self.near, &mut self.segment_cache, from, dir, 400.0, seg, &mut hits);
        let hit = hits.into_iter().min_by(|a, b| (a.t / 400.0 - 0.575).abs().total_cmp(&(b.t / 400.0 - 0.575).abs()).then(world.pick_rank(a.tri).cmp(&world.pick_rank(b.tri))))?;
        self.ground_patch = world.patch_hit(&hit, from, seg).map(|(id, u, v, _)| (id, u, v));
        Some(hit)
    }

    /// The tumble's body in the air (`tumble_air_post`, `0x137860`): the
    /// sphere tree against the world (the human player's deepest hit, an AI
    /// rider's shallowest); on a hit, the probe (`tumble_probe`,
    /// `0x138960`: a segment from 200 cm behind the root to 200 cm before
    /// it along the hit's normal, onto the curved patch, the hit nearest
    /// 0.575 of the way) finding ground at 0.4 of the way or more, the
    /// rider moving into it with its root within 10 cm of it: the
    /// touchdown, the speed into the ground taken away and the root lifted
    /// on to it (true). Otherwise out by 1.1 × the depth, and with no
    /// ground found or ground steep to the hit (the two normals' dot under
    /// 0.9) the speed into the hit goes; the flight is predicted again.
    fn tumble_air_post(&mut self, world: &CollisionWorld, t: &Tuning) -> bool {
        let (spheres, bound) = crate::object::spheres(self, t);
        let Some(c) = world.near_body_contact(&self.near, &mut self.body_cache, &spheres, bound, Vec3::ZERO, self.human) else { return false };
        let nh = c.normal;
        let ground = self.tumble_probe(world, nh);
        if let Some(g) = ground {
            let flags = world.patch_flags(g.tri);
            if flags != 0xFFFF {
                self.ground_flags = flags;
            }
            // In the VU0's arithmetic (`0x137918`–`0x137B98`): the speed
            // into the ground and the height by `vmul` dots; the velocity
            // + n × −into (`vmulx`, `vadd`); under the snow, lifted by
            // n × −h (`rider_move`). The frame stays as it was.
            use crate::fpu::{add3, dot3, scale3, sub3};
            let n = g.outward;
            let into = dot3(self.vel, n);
            let h = dot3(sub3(self.pos, g.point), n);
            if g.t >= 160.0 && into <= 0.0 && h <= 10.0 {
                self.predictor = Predictor::start(self.pos, self.vel);
                self.sync_prediction();
                // A puff of the speed into the ground at the hit (`0x1379D4`).
                self.puffs.push(PuffAsk { strength: into.abs(), place: g.point, normal: n });
                (self.normal, self.surface, self.height, self.ground_point) = (n, world.tris[g.tri as usize].surface, h, g.point);
                self.ground_vel = world.motion(g.tri, g.copy, g.point);
                self.vel = add3(self.vel, scale3(n, -into));
                if h < 0.0 {
                    self.rider_move(scale3(n, -h));
                }
                self.grounded = true;
                return true;
            }
        }
        // Pushed out by (nh × 1.1) × the depth (`0x137BA8`–`0x137BE8`); the
        // speed into it taken off (`vmulx`, `vsub`).
        use crate::fpu::{dot3, scale3, sub3};
        self.rider_move(scale3(scale3(nh, 1.1), c.depth));
        if ground.is_none_or(|g| dot3(g.outward, nh) < 0.9) {
            let into = dot3(nh, self.vel);
            if into < 0.0 {
                self.vel = sub3(self.vel, scale3(nh, into));
            }
        }
        self.predict();
        false
    }

    /// The board bone's axes (`docs/code/rails.md`): X along the board, its
    /// nose (the frame's forward, the other way with the stance flag, and on
    /// a rail turned by the grind stance's root: +90° in 3, −90° in 4), Y its
    /// up, Z = X × Y across it. In the air the frame is turned by the drawn
    /// spin and flip.
    fn board_axes(&self) -> (Vec3, Vec3, Vec3) {
        // The posed board bone's axes, as `rail_find` and the catch read
        // them (`Rider+0x8A0`); without a pose, the board's frame.
        if let Some(q) = self.board_rot.filter(|_| self.bone_at.is_some()) {
            return (q * Vec3::X, q * Vec3::Y, q * Vec3::Z);
        }
        let (spin, flip, share) = if self.grounded { (0.0, 0.0, 0.0) } else { (self.drawn[0], self.drawn[1], self.drawn_share) };
        let axes = crate::crash::Axes::drawn(self.heading, self.normal, spin, flip, share);
        let mut x = if self.stance() { -axes.forward } else { axes.forward };
        match self.rail.map(|g| g.stance) {
            Some(3) => x = Quat::from_axis_angle(axes.up, FRAC_PI_2) * x,
            Some(4) => x = Quat::from_axis_angle(axes.up, -FRAC_PI_2) * x,
            _ => {}
        }
        (x, axes.up, x.cross(axes.up))
    }

    /// Whether the board reaches the rail point `hit` (`rail_in_reach`,
    /// `0x1086B8`): a capsule along the board, radius r = 50c + 30(1 − c),
    /// out to ±(L − r) with L = 170c + 100(1 − c), c the reach `+0x25C`; or,
    /// failing the point, where the rail's line passes closest to the board.
    /// In the game's arithmetic: r and L by `mul.s`/`add.s`, the board's X
    /// axis from the bone's rotation ([`Board::board_axes_ee`]), the dots,
    /// moves and lengths by the VU0 (`vsqrt`, the line's 1 / sin² by `vdiv`).
    fn in_reach(&self, world: &CollisionWorld, hit: &RailHit, tan: Vec3) -> bool {
        use crate::fpu::{add3, dot3, fadd, fsub, mul, scale3, sub3, vlen, vrecip};
        let c = self.reach.value;
        let c1 = fsub(1.0, c);
        let r = fadd(mul(c, 50.0), mul(c1, 30.0));
        let l = fadd(mul(c, 170.0), mul(c1, if self.press_side() != 0 { 50.0 } else { 100.0 }));
        let (lo, hi) = (fsub(r, l), fsub(l, r));
        let clamp = |v: f32| if lo <= v { if v < hi { v } else { hi } } else { lo };
        let x = self.board_axes_ee().map_or_else(|| self.board_axes().0, |(x, _, _)| x);
        let p = self.board_place();
        let along = clamp(dot3(x, sub3(hit.point, p)));
        if vlen(sub3(add3(p, scale3(x, along)), hit.point)) <= r {
            return true;
        }
        let t = dot3(tan, x);
        let sin2 = fsub(1.0, mul(t, t));
        if sin2 < 0.001 {
            return false;
        }
        let k = clamp(dot3(scale3(sub3(p, hit.point), vrecip(sin2)), sub3(scale3(tan, t), x)));
        let q = add3(p, scale3(x, k));
        world.rails.nearest(q, 300.0, Some(&self.near)).is_some_and(|h| vlen(sub3(q, h.point)) <= r)
    }

    /// The posed board bone's axes as `rail_find`, `rail_in_reach` and the
    /// catch make them from its rotation (x, y, z, w), by `mul.s`/`add.s`:
    /// X (1 − 2(y² + z²), 2(xy + wz), 2(xz − wy)), Y's z 2(yz + wx), Z
    /// (2(zx + wy), 2(zy − wx), 1 − 2(x² + y²)). None without a pose.
    fn board_axes_ee(&self) -> Option<(Vec3, f32, Vec3)> {
        use crate::fpu::{fadd, fsub, mul};
        let q = self.board_rot.filter(|_| self.bone_at.is_some())?;
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let s = fadd(mul(y, y), mul(z, z));
        let a = fsub(mul(x, z), mul(w, y));
        let b = fadd(mul(x, y), mul(w, z));
        let xa = Vec3::new(fsub(1.0, fadd(s, s)), fadd(b, b), fadd(a, a));
        let c = fadd(mul(y, z), mul(w, x));
        let s = fadd(mul(x, x), mul(y, y));
        let e = fsub(mul(z, y), mul(w, x));
        let f = fadd(mul(z, x), mul(w, y));
        Some((xa, fadd(c, c), Vec3::new(fadd(f, f), fadd(e, e), fsub(1.0, fadd(s, s)))))
    }

    /// The frame's side and forward (`+0x1A0`, `+0x1B0`) as the last
    /// `rider_sync_frame` left them, while the frame is still the one that
    /// gave; else the forward as [`Board::frame_forward`] makes it and the
    /// side from it.
    pub fn frame_axes(&self) -> (Vec3, Vec3) {
        match self.rot {
            Some((_, h, u)) if h == self.heading && u == self.up => (self.frame_side(), h),
            _ => {
                let f = self.frame_forward();
                (f.cross(self.up), f)
            }
        }
    }

    /// The frame's side (`+0x1A0`) as `rider_sync_frame` (`0x11E098`) makes
    /// it from the root's rotation: (1 − 2y² − 2z², 2xy + 2zw, 2zx − 2yw),
    /// each product of 2q's lanes, summed by the VU0.
    pub fn frame_side(&self) -> Vec3 {
        use crate::fpu::{add, mul, sub};
        let v = Vec4::from(self.frame_quat());
        let (x, y, z, w) = (v.x, v.y, v.z, v.w);
        let (x2, y2, z2) = (add(x, x), add(y, y), add(z, z));
        Vec3::new(sub(sub(1.0, mul(y2, y)), mul(z2, z)), add(mul(x, y2), mul(z2, w)), sub(mul(z, x2), mul(y2, w)))
    }

    /// The root turned half round about the frame's up (`rail_face`): the
    /// rotation (up, 0) ⊗ q in the VU0's order, `rider_sync_frame`, then
    /// `rider_switch_stance`.
    fn half_turn(&mut self) {
        let up = self.up;
        let q = crate::fpu::quat_mul(Vec4::new(up.x, up.y, up.z, 0.0), Vec4::from(self.frame_quat()));
        self.sync_frame(Quat::from_vec4(q));
        self.switch_stance();
    }

    /// `rail_face` (`0x115358`): facing along the rail in grind stance
    /// `stance`. Stance 2 with the stance flag clear, 1 with it set, 3 and
    /// 4 with it set turn half round ([`Board::half_turn`]); then across
    /// the rail the root turns a quarter about the frame's up
    /// (`rider_rotate`: π/2 in 4, −π/2 in 3; the model's roots turned back,
    /// [`Board::rail_model_heading`]).
    fn rail_face(&mut self, stance: u8) {
        let flag = self.stance();
        if (stance == 2 && !flag) || (stance != 2 && flag) {
            self.half_turn();
        }
        let a = match stance {
            4 => FRAC_PI_2,
            3 => -FRAC_PI_2,
            _ => return,
        };
        self.rider_rotate(a, self.up);
        // The roots turned back by the same (`anim_turn_roots`) and the
        // controller's root that quarter (`math_sincos(−a / 2)` about Z).
        let quarter = crate::anim::Root::turn(a);
        self.anim_roots.push(crate::anim::RootOp { flag: self.stance(), turn: Some(a), controller: quarter, turned: None });
    }

    /// The controller's root back to none across a rail (`rail_off_stance`
    /// in the air, the rail ollie: `math_sincos(−0)` about Z), what plays
    /// keeping its turn; on the snow (`rail_off_stance` in physics mode 0)
    /// the root turned back a quarter about the frame's up (`rider_rotate`:
    /// π/2 from stance 3, −π/2 from 4) and what plays with it.
    pub(crate) fn rail_off_roots(&mut self, stance: u8, on_snow: bool) {
        let a = match stance {
            3 => FRAC_PI_2,
            4 => -FRAC_PI_2,
            _ => return,
        };
        let turn = on_snow.then(|| {
            self.rider_rotate(a, self.up);
            a
        });
        self.anim_roots.push(crate::anim::RootOp { flag: self.stance(), turn, controller: crate::anim::Root::turn(0.0), turned: None });
    }

    /// The rail to catch, if one (`rail_find`, `0x108A48`): the nearest
    /// within 300 cm, not behind the board by more than 0.2 s of its travel,
    /// not mid-grab ([`Board::rail_block`]), and in reach; and its tangent.
    fn rail_to_catch(&self, world: &CollisionWorld) -> Option<(crate::rail::RailHit, Vec3)> {
        if self.rail_block || self.crash.is_some() {
            return None;
        }
        use crate::fpu::{dot3, mul, sub3, vlen};
        let at = self.board_place();
        let hit = world.rails.nearest(at, 300.0, Some(&self.near))?;
        let speed = vlen(self.vel);
        if 0.001 < speed && dot3(sub3(hit.point, at), self.vel) < mul(speed, -0.2) {
            return None;
        }
        let tan = hit.tangent;
        self.in_reach(world, &hit, tan).then_some((hit, tan))
    }

    /// The heading the model faces by: on a rail across it (grind stances
    /// 3 and 4) the frame faces along the rail and the model's root is
    /// turned back a quarter, +90° or −90° about the up (`rail_face`), so
    /// the board stays across; otherwise the board's.
    /// A hit's height (`rider_hit_wall`): along the drawn model's up above
    /// its place (`+0x180`, `+0x190`, the last pose's); without a pose,
    /// along the board's up above `from`.
    pub fn hit_height(&self, point: Vec3, from: Vec3) -> f32 {
        match (self.model_at, self.model_rot) {
            (Some(at), Some(q)) => (point - at).dot(q * Vec3::Z),
            _ => (point - from).dot(self.up),
        }
    }

    /// The grind stance (`Rider+0x328`): the rail's, else as kept off it.
    pub fn grind_stance(&self) -> u8 {
        self.rail.map_or(self.grind_kept, |g| g.stance)
    }

    /// The heading the model faces before its drawn turns: across the rail
    /// in grind stances 3 and 4, on the rail or off it while the stance is
    /// kept (the anims' root turn lasts until `rail_off_stance` or the
    /// crash turns it back: an Uber grind in the air keeps it).
    pub fn rail_model_heading(&self) -> Vec3 {
        self.model_heading_in(self.grind_stance())
    }

    /// The heading turned across a rail as grind stance `stance` turns the
    /// model (3 a quarter turn left, 4 right, others none).
    fn model_heading_in(&self, stance: u8) -> Vec3 {
        let turn = match stance {
            3 => FRAC_PI_2,
            4 => -FRAC_PI_2,
            _ => return self.heading,
        };
        Quat::from_axis_angle(self.up, turn) * self.heading
    }

    /// The model's forward in the world before its drawn turns: the rail's
    /// model heading square to the frame's up, turned round with the stance
    /// flag (across the rail in grind stances 3 and 4).
    pub fn model_forward(&self) -> Vec3 {
        let h = self.rail_model_heading();
        let f = (h - self.up * h.dot(self.up)).normalize_or(h);
        if self.stance() { -f } else { f }
    }

    /// The frame's forward (`Rider+0x1B0`): the heading square to the
    /// frame's up. On the ground the port keeps the heading in the ground's
    /// plane, the frame's forward laid flat on it (the ground step's
    /// `flatten`, the replay's seat), while the game's frame pitches with
    /// its up: the forward is the heading moved along the ground's normal
    /// until square to the up, the flattening undone (moved along the up
    /// instead it turned up to a degree off the game's on a side slope,
    /// trace 13's rider 3 at 1915). Elsewhere the heading moved along the
    /// up. On a rail it lies along the rail
    /// in every grind stance (`rail_face` turns the frame a quarter from a
    /// board across it, the model's root turned back). What the glances,
    /// the AI's rows and `rider_bounds`' box take it from (the bearing as
    /// atan2 of its y and x).
    pub fn frame_forward(&self) -> Vec3 {
        let h = self.heading;
        let along_n = self.normal.dot(self.up);
        if self.grounded && self.rail.is_none() && along_n > 0.01 {
            return (h - self.normal * (h.dot(self.up) / along_n)).normalize_or(h);
        }
        (h - self.up * h.dot(self.up)).normalize_or(h)
    }

    /// The posed board bone's place (`Rider+0x8A0`, which `rail_find`
    /// searches from), the board's position without a pose.
    fn board_place(&self) -> Vec3 {
        self.bone_at.map_or(self.pos, |(at, _)| at)
    }

    /// A rail it can't catch is a post (`rider_rail_obstacle`, `0x106F78`;
    /// first in the instance contact, not on a rail): the nearest rail
    /// within 300 cm of the hips, not behind them by more than 0.2 s of
    /// travel; the hips moved along their own Y axis toward it, by at most
    /// 50 cm; within 50 cm of it, and with no catch to be had (`rail_find`,
    /// only riding or in the air), the rider moves out to 50 cm square to
    /// the rail (and to the ground's normal on the ground), the velocity
    /// gains that way the closing speed plus 55.6 cm/s, on the ground it
    /// turns off (`rider_wall_turn`), and it's a wall hit (`rider_hit_wall`)
    /// at the speed along the rail. Without a pose (no hips), nothing.
    pub fn rail_obstacle(&mut self, world: &CollisionWorld, ev: &mut Events, rand: &mut crate::rand::Rand) -> bool {
        use crate::board::Mode;
        // Not in physics mode 4, which the rail's post-step keeps until
        // after the contact, the tick the rider leaves it too.
        if self.rail.is_some() || self.rail_post.is_some() {
            return false;
        }
        // In the game's arithmetic throughout (`0x106FA8`–`0x1074A4`): the
        // hips' Y axis from their rotation (2(xy − wz), 1 − 2(z² + x²),
        // 2(yz + wx)) by `mul.s`/`add.s`; the distances and dots by the
        // VU0.
        use crate::fpu::{add3, dot3, fadd, fsub, mul, scale3, sub3, vlen, vrecip};
        let Some((hips, _)) = self.hips_at else { return false };
        let Some(q) = self.posed_bones.map(|b| b.bones[0].1) else { return false };
        let (x, yq, z, w) = (q.x, q.y, q.z, q.w);
        let sq = fadd(mul(z, z), mul(x, x));
        let yz = fadd(mul(yq, z), mul(w, x));
        let xy = fsub(mul(yq, x), mul(w, z));
        let y = Vec3::new(fadd(xy, xy), fsub(1.0, fadd(sq, sq)), fadd(yz, yz));
        let Some(hit) = world.rails.nearest(hips, 300.0, Some(&self.near)) else { return false };
        let speed = vlen(self.vel);
        if 0.001 < speed && dot3(sub3(hit.point, hips), self.vel) < mul(speed, -0.2) {
            return false;
        }
        let c = dot3(y, sub3(hit.point, hips));
        let c = if -50.0 <= c { c.min(50.0) } else { -50.0 };
        let d = sub3(add3(hips, scale3(y, c)), hit.point);
        if 50.0 < vlen(d) || (matches!(self.physics_mode(), Mode::Ground | Mode::Air) && self.rail_to_catch(world).is_some()) {
            return false;
        }
        let mut t = hit.tangent;
        let mut along = dot3(self.vel, t);
        if along < 0.0 {
            along = -along;
            t = scale3(t, -1.0);
        }
        let a = sub3(hips, hit.point);
        let mut p = sub3(a, scale3(t, dot3(a, t)));
        if self.on_ground() {
            p = sub3(p, scale3(self.normal, dot3(p, self.normal)));
        }
        let l = vlen(p);
        let p = if l < 0.001 { t } else { scale3(p, vrecip(l)) };
        let dist = dot3(d, p);
        if dist < 50.0 {
            self.rider_move(scale3(p, fsub(50.0, dist)));
        }
        // The rail's object's motion at the hit (its `+0x154`).
        let moving = world.rail_motion(hit.rail, hit.point);
        let before = self.vel;
        self.vel = add3(self.vel, scale3(p, fadd(dot3(p, sub3(moving, self.vel)).max(0.0), 55.555_557)));
        // Its object is told of the push, the change of velocity turned
        // round × the tick rate (its `+0x15C`).
        if world.rails.owner(hit.rail).is_some() {
            self.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Rail(hit.rail), point: hit.point, force: (before - self.vel) * 60.0 });
        }
        if self.physics_mode() == Mode::Ground {
            self.wall_turn(p);
        }
        // `rider_hit_wall`: the wall count, then a crash by the speed along
        // the rail (`Events::wall`), or the bump.
        self.wall_count += 1.0 - p.dot(self.last_wall).max(0.0);
        self.last_wall = p;
        // In the air (physics mode 1), and in the tumble's air, the landing's
        // search starts again (`rider_hit_wall`, `predictor_start`).
        if self.post_mode() == Mode::Air || self.crash.is_some() && !self.grounded {
            self.predict();
        }
        if along <= 0.0 {
            crate::rivals::bump(self, p, 0.0, rand);
        } else {
            let height = self.hit_height(hit.point, self.pos);
            ev.wall_hits[0] = Some(WallHit { into: along, normal: p, point: hit.point, height });
            if along >= ev.wall.unwrap_or(0.0) {
                (ev.wall, ev.wall_normal, ev.wall_point, ev.wall_height, ev.wall_landable) = (Some(along), p, hit.point, height, false);
            }
        }
        true
    }

    /// Catches a rail (`rider_catch_rail`, `0x106848`): the nearest within
    /// 300 cm, not behind the board by more than 0.2 s of its travel, not
    /// mid-grab, and in reach. The speed along it, at least 555.6 cm/s but
    /// no more than the speed, goes along it, the vertical part × 0.1. The
    /// grind stance by the board's angle to it; from the air the jump lands
    /// (`ev.landed`).
    pub(crate) fn catch_rail(&mut self, world: &CollisionWorld, ev: &mut Events) {
        use crate::fpu::{dot3, mul, scale3, sub3, vlen};
        let Some((hit, tan)) = self.rail_to_catch(world) else { return };
        // In the game's arithmetic (`0x106848`–`0x106A34`): the speed along
        // the rail (the VU0's dot, its tangent turned by `vmulx` −1 when the
        // travel runs against it), at least 555.55554, no more than the
        // speed (`vsqrt`); the velocity the tangent × it, z × 0.1 by `mul.s`.
        let mut d = tan;
        let mut along = dot3(self.vel, tan);
        if along < 0.0 {
            along = -along;
            d = scale3(tan, -1.0);
        }
        let keep = if 555.555_54 < along { along } else { 555.555_54 };
        let speed = vlen(self.vel);
        let keep = if keep < speed { keep } else { speed };
        let before = self.vel;
        self.vel = scale3(d, keep);
        self.vel.z = mul(self.vel.z, 0.1);
        // A rail a script's object holds is told of the catch: the change
        // of velocity, turned round (its `+0x15C`).
        if world.rails.owner(hit.rail).is_some() {
            self.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Rail(hit.rail), point: hit.point, force: scale3(sub3(self.vel, before), -1.0) });
        }
        // The grind stance: 1 nose first, 2 tail first, 3 and 4 across. In
        // the press state by the stance flag; with a press otherwise (the
        // air state's, `+0x330`), nose first within 1.5707965; in an Uber
        // grind across (`0x106B6C`). The board bone's axes from its rotation
        // and θ = atan2(Z · d, X · d) as the routine writes it.
        let (x, yz, z) = self.board_axes_ee().unwrap_or_else(|| {
            let (x, y, z) = self.board_axes();
            (x, y.z, z)
        });
        let (dz, dx) = (dot3(z, d), dot3(x, d));
        let theta = crate::fpu::atan2(dz, dx);
        let stance = if self.press != 0 {
            if self.stance() { 2 } else { 1 }
        } else if self.air_press != 0 {
            if theta.abs() <= 1.570_796_5 { 1 } else { 2 }
        } else if self.uber_grind {
            3
        } else if yz < 0.0 {
            if dz < 0.0 { 4 } else { 3 }
        } else if 2.617_994 < theta.abs() {
            2
        } else if theta.abs() < 0.523_598_85 {
            1
        } else if theta < -0.523_598_85 {
            4
        } else {
            3
        };
        // Physics mode 4's entry (`rail_mode_enter`, `0x13AD20`), before the
        // rider faces along the rail: `rider_lean` on the root itself and
        // `rider_sync_frame` (the lean's shift and turn folded into the place
        // and the frame, whose up the rail step turns from), then the lean,
        // the pitch and the handplant's tilt (values, rates, targets) and the
        // spin carried onto the ground zeroed, the reach aimed at 0. The
        // crouch, the brake and the riding anim's lean go on.
        if self.rail.is_none() {
            // The ground normal (`+0x370`) stays the one before, which the
            // fold leaves, until a rail step in reach sets the rail's.
            self.rail_normal = self.normal;
            self.fold_lean();
            // The root kept for the body's stuck timer, which starts at 0
            // (the step's `+0x30`, `+0x40`).
            self.rail_stuck = (self.pos, 0.0);
            (self.lean.value, self.lean.rate, self.lean.target) = (0.0, 0.0, 0.0);
            self.pitch = Smoothed::default();
            if let Some(s) = &mut self.stall {
                s.tilt = 0.0;
            }
            self.ground_spin = 0.0;
            self.reach.aim(0.0, 0.050_000_004);
        }
        // The grind state's entry (`0x131D08`; a press caught on to the rail
        // goes to the press state instead): the riding anim's lean aimed at
        // 0 at 1/15 a tick (`+0x204`, `+0x200`).
        if self.press == 0 && self.air_press == 0 && !self.uber_grind {
            (self.lean.anim_target, self.lean.anim_rate) = (0.0, 1.0 / 15.0);
        }
        // Facing along the rail (`rail_face`, from states 0, 4, 5 and 0xB:
        // not in an Uber grind, which keeps its facing).
        if !self.uber_grind {
            self.rail_face(stance);
            self.normal = self.up;
        }
        // The rail step's yaw (`rail_step_enter`, `0x13ADC0`): the frame's
        // forward against the rail, atan2(f · (r × d), f · d) (r the rail's
        // up with no tilt yet), within ±0.78539824.
        let r = rail_up(d, self.up, 0.0);
        let e = crate::fpu::cross3(r, d);
        let yaw = crate::fpu::atan2(dot3(self.heading, e), dot3(self.heading, d));
        let yaw = if -0.785_398_24 <= yaw { if yaw < 0.785_398_24 { yaw } else { 0.785_398_24 } } else { -0.785_398_24 };
        let caught_in_air = !self.grounded;
        // From the air its catch anim, at the controller's rate (the grind
        // state's entry: an Uber grind plays its own, `crate::trick`).
        self.catch_anim = (caught_in_air && !self.uber_grind).then_some((0.0, self.anim_rate));
        self.rail = Some(Grind { rail: hit.rail, s: hit.s, dir: d, time: 0.0, tilt: 0.0, share: 0.0, yaw, stance, from_air: caught_in_air });
        // The hit's surface to the sound object, as physics mode 4 is set.
        ev.rail_caught = Some(world.rails.rails[hit.rail].surface);
        self.grounded = true;
        // The state is the grind's now (state 7): a fall caught is over.
        (self.falling, self.fall_wait) = (false, 0);
        if caught_in_air {
            ev.landed = Some((before - self.vel).length());
            // `rider_land_tricks`'s puff: the speed kept along the rail, at
            // the rail point, along the rail.
            ev.landing_puff = Some(PuffAsk { strength: keep, place: hit.point, normal: d });
        }
    }

    /// A step on a rail (`rail_step`, `0x13AF28`; `docs/code/rails.md`): the
    /// velocity turned on to the rail at 30/s, gravity's pull along it and
    /// boost; the rider drawn up to it; the drift across it, which the
    /// balance holds; the tilt. Out of reach, a pop away from it and into
    /// the air. Jump to crouch, let go to ollie off along the rider's up.
    fn grind(&mut self, mut g: Grind, input: &Input, world: &CollisionWorld, dt: f32) -> Events {
        let mut ev = Events::default();
        // The riding anim's lean goes on toward its aim (`rider_smooth_values`).
        if self.finish.is_some() {
            self.lean.coast();
            self.crouch.step();
            self.brake.step();
        } else {
            self.lean.anim = crate::lean::approach(self.lean.anim, self.lean.anim_target, self.lean.anim_rate);
        }
        // In the game's arithmetic throughout (`0x13AF28`–`0x13BD50`): the
        // VU0's dots, moves and lengths, the EE's `mul.s`/`add.s`/`div.s`,
        // dt the time scale × 0.016666668.
        use crate::fpu::{add3, cross3, dot3, fadd, fdiv, fsub, mul, scale3, sincos, sub3, vlen, vrecip, vrsqrt};
        let _ = dt;
        let dt = mul(self.time_scale, 0.016_666_668);
        if self.uber_grind {
            g.yaw = 0.0;
        }
        let speed = vlen(self.vel);
        if self.cap < speed {
            self.vel = scale3(self.vel, fdiv(self.cap, speed));
        }
        let mut on = false;
        // The nearest rail point within 300 cm of the board bone.
        if let Some(hit) = world.rails.nearest(self.board_place(), 300.0, Some(&self.near)) {
            // The surface is the rail's (`Rider+0x438`), in reach or not.
            self.surface = world.rails.rails[hit.rail].surface;
            self.ground_point = hit.point;
            // The rail's velocity, its object's motion at the hit (`+0x154`,
            // into `Rider+0x3D0`).
            self.ground_vel = world.rail_motion(hit.rail, hit.point);
            let speed = vlen(self.vel);
            let q = if 555.555_54 <= speed { mul(speed, 0.000_900_000_04) } else { 0.5 };
            if g.time < 0.6 {
                self.reach.value = 2.0;
            }
            let tan = hit.tangent;
            if self.in_reach(world, &hit, tan) {
                on = true;
                g.rail = hit.rail;
                g.s = hit.s;
                g.time = fadd(g.time, dt);
                // A moving rail (a script's) carries the rider: the rules
                // below take the velocity relative to its point's, its
                // object's motion at the hit (`+0x154`), which is added back
                // after (`rail_step`, `Rider+0x3D0`).
                let carry = self.ground_vel;
                let v = sub3(self.vel, carry);
                let mut along = dot3(v, tan);
                let mut d = tan;
                if along < 0.0 {
                    along = -along;
                    d = scale3(tan, -1.0);
                }
                g.dir = d;
                // The frame's side and up (`+0x1A0`, `+0x1C0`).
                let (side, up) = (self.frame_side(), self.up);
                // The offsets from the posed board bone, as the search's.
                let off = sub3(hit.point, self.board_place());
                let lim = mul(dt, 1000.0);
                let o = dot3(side, off);
                let u = dot3(off, up);
                // Drawn up to the rail along the rider's up, at most 1,000 cm/s.
                let u = if -lim <= u { if u < lim { u } else { lim } } else { -lim };
                self.pos = add3(self.pos, scale3(up, u));
                // The velocity turns on to the rail at 30/s, keeping its speed.
                let a = scale3(d, along);
                let speed = vlen(v);
                let t30 = mul(dt, 30.0);
                let mut w = add3(scale3(a, t30), scale3(v, fsub(1.0, t30)));
                let l = vlen(w);
                if 0.001 < l {
                    w = scale3(w, fdiv(speed, l));
                }
                self.vel = add3(w, carry);
                // Gravity along the rail ((0, 0, −980) · d along d, less a × 0),
                // and boost.
                let mut acc = sub3(scale3(d, dot3(Vec3::new(0.0, 0.0, -980.0), d)), scale3(a, 0.0));
                if 0.0 < self.boost {
                    acc = add3(acc, scale3(d, mul(self.boost, if along <= 0.0 { -2450.0 } else { 2450.0 })));
                }
                // The rail's object bears the rider's weight, (0, 0, −980)
                // at the hit (its `+0x15C`).
                if world.rails.owner(hit.rail).is_some() {
                    self.pushes.push(crate::object::ObjectPush { on: crate::object::Pushed::Rail(hit.rail), point: hit.point, force: Vec3::new(0.0, 0.0, -980.0) });
                }
                self.vel = add3(self.vel, scale3(acc, dt));
                self.pos = add3(self.pos, scale3(self.vel, dt));
                // The drift: drawn in within 2.5 cm, pushed out beyond, unless
                // the balance holds it.
                let p = if 0.5 <= q { if q < 2.0 { q } else { 2.0 } } else { 0.5 };
                let b = if up.z < 0.0 { -self.balance.value } else { self.balance.value };
                let push = mul(mul(b, p), 180.0);
                let sideways = matches!(g.stance, 3 | 4);
                let k = if g.time < 0.6 || 0.92 < d.z.abs() {
                    -5.0
                } else {
                    let k: f32 = if sideways { 1.8 } else { 0.3 };
                    let k = if world.rails.rails[hit.rail].flags & crate::rail::PUSHED != 0 {
                        fadd(k, k)
                    } else if o.abs() < 2.5 {
                        if k < -1.0 { k } else { -1.0 }
                    } else {
                        k
                    };
                    mul(k, fdiv(1.0, fadd(mul(self.stats.stability(), 1.650_076_2), 1.0)))
                };
                let o2 = if 0.0 <= k { if -20.0 <= o { if o < 20.0 { o } else { 20.0 } } else { -20.0 } } else { o };
                let m = fdiv(1.0, mul(q, q));
                let m = if 1.0 <= m { if m < 4.0 { m } else { 4.0 } } else { 1.0 };
                let mut drift = fsub(push, mul(mul(o2, k), m));
                if up.z < 0.0 && o.abs() < 20.0 {
                    drift = if 0.0 < o { if drift < -360.0 { drift } else { -360.0 } } else if 360.0 < drift { drift } else { 360.0 };
                }
                self.pos = add3(self.pos, scale3(side, mul(drift, dt)));
                // The tilt by the offset, and the rider faced along the rail.
                let (scale, tilt, yaw) = if sideways { (0.014_285_714, 0.523_598_85, 0.698_131_8) } else { (0.033_333_335, 0.349_065_9, 0.349_065_9) };
                let s = mul(o, scale);
                g.share = if -1.0 <= s { if s < 1.0 { s } else { 1.0 } } else { -1.0 };
                let aim = mul(g.share, tilt);
                let yaw = if -yaw <= g.yaw { if g.yaw < yaw { g.yaw } else { yaw } } else { -yaw };
                let aim = if up.z < 0.0 { -aim } else { aim };
                let r = mul(dt, 300.0);
                g.tilt = if fadd(aim, r) < g.tilt {
                    fsub(g.tilt, r)
                } else if g.tilt < fsub(aim, r) {
                    fadd(g.tilt, r)
                } else {
                    aim
                };
                let (st, ct) = sincos(g.tilt);
                let rail = rail_up(d, up, g.tilt);
                // The ground normal (`+0x370`) is the rail's up.
                self.rail_normal = rail;
                let e = cross3(rail, d);
                let tilted = add3(scale3(rail, ct), scale3(e, st));
                let (sy, cy) = sincos(yaw);
                let f = sub3(scale3(e, cy), scale3(d, sy));
                let aim = cross3(f, tilted);
                let aim = scale3(aim, vrsqrt(dot3(aim, aim)));
                // `air_orient` at 15/s when facing the aim, down to 1/s facing away.
                let w = fadd(mul(dot3(aim, self.heading), 0.5), 0.5);
                self.air_orient_root(tilted, aim, mul(fadd(mul(w, 15.0), fsub(1.0, w)), self.time_scale), 1e10);
            } else {
                // Out of reach: a pop of 277.8 cm/s away from the rail (the
                // board bone less the rail point; along the rail's tangent
                // there, when that lies mostly along it).
                let off = sub3(self.board_place(), hit.point);
                let l = vlen(off);
                let mut n = tan;
                if 0.001 <= l {
                    let u = scale3(off, vrecip(l));
                    if dot3(u, tan).abs() <= 0.5 {
                        n = u;
                    }
                }
                let into = dot3(self.vel, n);
                if into < 0.0 {
                    let s = vlen(self.vel);
                    n = if s < 0.001 {
                        tan
                    } else {
                        let w = sub3(n, scale3(self.vel, fdiv(into, s)));
                        let l = vlen(w);
                        if 0.001 < l { scale3(w, vrecip(l)) } else { scale3(self.vel, vrecip(s)) }
                    };
                }
                self.vel = add3(self.vel, scale3(n, 277.777_77));
            }
        }
        // `rider_sync_frame` at the step's end, whatever it did.
        self.sync_frame(self.frame_quat());
        self.normal = self.up;
        // The post-step is the rail's (`rail_post_step`), whether or not the
        // rider stays on.
        self.rail_post = Some(g.dir);
        if !on {
            // The post-step (`0x13BFA8`): the balance let go, `rider_ollie(−1)`
            // (0.163 cm/s along the up), and into the air. Its contacts
            // come first, in mode 4: mode 1's entry, which starts the
            // landing's search (`air_enter`), and the cap come after them
            // ([`Board::post_step`]).
            self.balance.aim(0.0, 1.0 / 30.0);
            self.rider_ollie(-1.0);
            self.leave_rail();
            if self.finish.is_some() {
                // Mode 4's post-step enters air physics without changing
                // state 10 (`0x13BFA8`). No rail-off input transition.
            } else if input.jump {
                // Crouching on it (state 2), the crouch goes on in the air.
                self.crouch_air = true;
                ev.crouching = true;
            } else {
                // The grind state's next step takes the rider off the rail
                // (`Tricks::state_input`).
                self.rail_off = Some((g.stance, None));
                ev.launched = true;
            }
            return ev;
        }
        if self.finish.is_some() {
            self.rail = Some(g);
            return ev;
        }
        self.rail = Some(g);
        if self.caught_now || std::mem::take(&mut self.rail_handing_over) {
            self.crouch.step();
            self.brake.step();
            if !self.caught_now && input.jump {
                self.charge += dt;
                // The grind state's jump (`rider_rail_jump`) enters the
                // crouch state in this tick's state step, its anim with it.
                self.crouch_entered = true;
            }
        } else {
            self.aim_crouch_and_brake(if input.jump { 1.0 } else { 0.0 }, 0.0, false);
            if input.jump {
                self.charge += dt;
            }
        }
        // The ollie off it comes in the state step, before this
        // ([`Board::ride_step_aims`]). The rail's post-step (`0x13BFA8`)
        // holds the speed to the cap, after its contacts
        // ([`Board::post_step`]).
        ev
    }

    /// The speed held to the cap (`+0x2E4`).
    fn hold_to_cap(&mut self) {
        let speed = self.vel.length();
        if speed > self.cap {
            self.vel *= self.cap / speed;
        }
    }

    /// The balance (`0x113F38`): `+0x22C` aims at the stick at
    /// clamp(7 × the gap, 0.1, 8) per second.
    /// In the EE's arithmetic: |stick − balance| × 7 by `sub.s`/`mul.s`,
    /// held within 0.1–8, × 0.016666668.
    fn aim_balance(&mut self, stick: f32) {
        use crate::fpu::{fsub, mul};
        let r = mul(fsub(stick, self.balance.value).abs(), 7.0);
        let r = if 0.1 <= r { if r < 8.0 { r } else { 8.0 } } else { 0.1 };
        self.balance.aim(stick, mul(r, 0.016_666_668));
    }

    /// The AI's balance on a rail (`ai_grind`, `0x10AED8`): twice the
    /// rider's side axis's z, within ±1, pressed beyond 0.1.
    pub fn ai_balance(&self) -> f32 {
        let side = self.heading.cross(self.normal);
        let b = (2.0 * side.z).clamp(-1.0, 1.0);
        if b.abs() > 0.1 { b } else { 0.0 }
    }

    /// Drops off the rail being ground, into the air.
    pub fn leave_rail(&mut self) {
        if let Some(g) = self.rail.take() {
            self.grind_kept = g.stance;
            self.grounded = false;
            self.charge = 0.0;
            // Mode 4's leave (`rail_leave`, `0x13C5A0`): the reach starts
            // small and grows over 0.6 s; a landing leaves it alone.
            self.reach = Smoothed { value: -0.25, target: 1.0, rate: 1.0 / 30.0 };
        }
    }

    /// Pushes the body out of walls (contacts that don't face the way the
    /// ground does; `rider_move`, so the near set's box goes too) and takes
    /// the into-wall speed away.
    fn walls(&mut self, world: &CollisionWorld, t: &Tuning, air: bool, ev: &mut Events) {
        if let Some(body) = self.tree_now() {
            // The body's sphere tree (`air_body_collide`, `0x13AA48`;
            // `ground_body_collide`, `0x13F488`): its one contact a step
            // ([`CollisionWorld::near_body_contact`]), floors near the board's
            // up (in the air) or the ground's normal (riding) left out.
            // In the air the drawn rider's up (`Rider+0x180`, the trick's
            // spin and flip in it: upside down the snow isn't a floor to
            // the body), riding the ground's normal.
            // (The drawn up as the last pose made it, `+0x180`; without a
            // pose, the frame turned by the drawn rotation.)
            let reference = if air { self.drawn_up.unwrap_or_else(|| crate::crash::Axes::drawn(self.heading, self.up, self.drawn[0], self.drawn[1], self.drawn_share).up) } else { self.normal };
            let spheres: [(Vec3, f32); crate::pose::COLLIDING] = std::array::from_fn(|k| (body[k], crate::pose::SPHERES[k].1));
            let bound = (spheres[0].0, crate::fpu::mul(crate::pose::BOUND, self.size()));
            if let Some(c) = world.near_body_contact(&self.near, &mut self.body_cache, &spheres, bound, reference, self.human) {
                // Riding, a wall leaning over is taken square to the ground;
                // pushed out by 1.1 × the depth, the speed into it replaced
                // by a bounce of max(5% of it, 27.8 cm/s).
                // In the game's arithmetic (`0x13F5C8`–`0x13F7D0` on the
                // ground, `0x13AB04`–`0x13AC38` in the air): the lean g · n
                // (none at −0.9999 or less: no push), n made square by
                // `vrsqrt`; the move (n × 1.1) × the depth; the speed into
                // it i = (−n) · v (relative to its object's on the ground),
                // from i ≥ 0 v += n × (i + max(i × 0.05, 27.777779)); then
                // `rider_sync_frame`.
                use crate::fpu::{add3, dot3, fadd, mul, scale3, sub3, vrsqrt};
                let mut n = c.normal;
                let lean = dot3(self.normal, n);
                if !air && lean < -0.9999 {
                    return;
                }
                if !air && lean < 0.0 {
                    let flat = sub3(n, scale3(self.normal, lean));
                    n = scale3(flat, vrsqrt(dot3(flat, flat)));
                }
                self.rider_move(scale3(scale3(n, 1.1), c.depth));
                // Riding, into it as it moves (`ground_body_collide` asks
                // its `+0x154`; `air_body_collide` doesn't).
                let moving = if air { Vec3::ZERO } else { world.motion(c.tri, c.copy, c.point) };
                let away = dot3(scale3(n, -1.0), sub3(self.vel, moving));
                if 0.0 <= away {
                    let into = -away;
                    let bounce = mul(away, 0.05);
                    let bounce = if bounce < 27.777_779 { 27.777_779 } else { bounce };
                    self.vel = add3(self.vel, scale3(n, fadd(away, bounce)));
                    // On the ground the rider turns off it (`rider_wall_turn`).
                    if !air {
                        self.wall_turn(n);
                    } else {
                        self.sync_frame(self.frame_quat());
                    }
                    // `rider_hit_wall`'s wall count; in the air the hit
                    // starts the landing's search again (`predictor_start`).
                    // Tumbling (a crash the touchdown just began) it only
                    // marks the hit for the crash state.
                    if self.crash.is_some() {
                        self.record_tumble_hit();
                    } else {
                        self.wall_count += 1.0 - n.dot(self.last_wall).max(0.0);
                        self.last_wall = n;
                    }
                    if air && !self.grounded {
                        self.predictor = Predictor::start(self.pos, self.vel);
                        self.sync_prediction();
                    }
                    if -into > ev.wall.unwrap_or(0.0) {
                        ev.wall = Some(-into);
                        ev.wall_normal = n;
                        // The contact's height along the up above the feet.
                        ev.wall_point = c.point;
                        ev.wall_height = self.hit_height(c.point, self.pos);
                        ev.wall_landable = c.normal.z >= t.land_min_nz;
                    }
                }
            }
            return;
        }
        let up = if self.grounded { self.normal } else { Vec3::Z };
        let mut contacts: Vec<Contact> = Vec::new();
        for _ in 0..3 {
            world.overlap_sphere(self.pos + up * t.body_height, t.body_radius, &mut contacts);
            // In the air the floor too once the root has gone under it: the
            // game's body spheres (`air_body_collide`, the deepest contact)
            // keep a touchdown that misses from falling through; the port's
            // one big sphere, taking every floor, would wedge in a narrow
            // gully.
            let Some(c) = contacts.iter().find(|c| c.normal.dot(up) < 0.5 || (!self.grounded && (self.pos - c.point).dot(c.normal) < 0.0)) else { break };
            // The game's body collision (`0x13F488` on the ground, `0x13AA48`
            // in the air): on the ground a wall leaning over is taken square
            // to the ground; pushed out by 1.1 × the depth, the speed into it
            // replaced by a bounce of max(5% of it, 27.8 cm/s).
            let mut n = c.normal;
            let lean = n.dot(self.normal);
            if self.grounded && (-0.9999..0.0).contains(&lean) {
                n = (n - self.normal * lean).normalize_or(n);
            }
            self.rider_move(n * (c.depth * 1.1));
            let into = self.vel.dot(n);
            if into < 0.0 {
                self.vel += n * (-into + (-into * 0.05).max(27.777_779));
                if self.grounded {
                    self.wall_turn(n);
                }
                if -into > ev.wall.unwrap_or(0.0) {
                    ev.wall = Some(-into);
                    ev.wall_normal = n;
                    ev.wall_point = c.point;
                    ev.wall_height = t.body_height - t.body_radius * c.normal.dot(up);
                    ev.wall_landable = c.normal.z >= t.land_min_nz;
                }
            }
        }
    }

    /// `rider_move` (`0x106538`): the root moved by `d`, and with it the
    /// sphere tree (the port's spheres are offsets from it) and the box the
    /// near set is next gathered in (`+0x400`, `+0x410`, [`Board::bounds`]).
    /// Every push of the post-step moves the rider by it: the touchdown,
    /// the air's, the ground's, the rail's and the tumble's body, the
    /// instance push, the rail post and the riders' contact.
    pub(crate) fn rider_move(&mut self, d: Vec3) {
        self.pos = crate::fpu::add3(self.pos, d);
        if let Some(tree) = &mut self.tree {
            tree.iter_mut().for_each(|c| *c = crate::fpu::add3(*c, d));
            self.tree_at = crate::fpu::add3(self.tree_at, d);
        }
        self.bounds = (self.bounds.0 + d, self.bounds.1 + d);
    }

    /// The physics mode the post-step's contacts see: the rail's post-step
    /// (`0x13BFA8`) keeps mode 4 until its end, the tick the rider leaves
    /// the rail too, whose mode 1 (the port's [`Board::physics_mode`]
    /// already) comes after them.
    pub fn post_mode(&self) -> crate::board::Mode {
        use crate::board::Mode;
        match self.physics_mode() {
            Mode::Air if self.rail_post.is_some() => Mode::Rail,
            m => m,
        }
    }

    /// The rail's body collision (`rail_body_collide`, `0x13C140`), in the
    /// rail's post-step after the instance contact, on the rail or leaving
    /// it, not resetting (state 9). The body's sphere tree with the mask 3
    /// (the lower spine and the head) against the near set with the body's
    /// cache (`ridertree_query_new` with the human flag, `world_segment_pick`:
    /// the human player's deepest hit, an AI rider's shallowest), no floor
    /// left out (the query's `+0x08` clear). A hit whose normal n meets the
    /// ground normal g (the rail's up, [`Board::rail_normal`]) at −0.9999 or
    /// more, taken square to g when it points into it (n · g < 0), pushes
    /// the rider out by n × 1.1 × the depth (`rider_move`, then synced; no
    /// object asked its motion). The stuck timer (the step's `+0x30`,
    /// `+0x40`): moved more than 2 cm since the last hit's root, it
    /// restarts, else it gains 1/60, and past 0.5 s the velocity becomes the
    /// rider's forward (`+0x1B0`) at 1,111.1 cm/s, along the wall unless it
    /// points into it (forward · n < −0.999); the root is kept. Then with
    /// the speed into the wall v_in = −n · v at 0 or more, the velocity
    /// gains n × (v_in + b), b = max(v_in / 2, 27.8), and the hit goes to
    /// `rider_hit_wall` with b as its speed (the record's `+0x30`, which the
    /// crash's rules read: returned as [`Events`]' wall), after the wall
    /// count (`+0x3F0`, `+0x3E0`) it keeps here. Without a pose (the
    /// tools), nothing: the port's one sphere would meet the snow under a
    /// low rail, floors not being left out.
    pub fn rail_body_collide(&mut self, world: &CollisionWorld) -> Option<Events> {
        let body = self.tree_now()?;
        if self.reset.is_some() {
            return None;
        }
        let spheres: [(Vec3, f32); crate::pose::COLLIDING] = std::array::from_fn(|k| (body[k], crate::pose::SPHERES[k].1));
        let bound = (spheres[0].0, crate::fpu::mul(crate::pose::BOUND, self.size()));
        let c = world.near_body_contact(&self.near, &mut self.body_cache, &spheres, bound, Vec3::ZERO, self.human)?;
        let g = self.rail_normal;
        let along = g.dot(c.normal);
        if along < -0.9999 {
            return None;
        }
        let n = if along < 0.0 { (c.normal - g * along).normalize_or(c.normal) } else { c.normal };
        self.rider_move(n * 1.1 * c.depth);
        let (kept, time) = self.rail_stuck;
        let time = if kept.distance(self.pos) > 2.0 { 0.0 } else { time + 0.016_666_668 };
        self.rail_stuck = (self.pos, time);
        if time > 0.5 {
            // The frame's forward: on a rail, along it in every grind
            // stance (`rail_face` turns the frame a quarter from a board
            // across it).
            let forward = self.heading;
            let f = forward.dot(n);
            let along_wall = if f < -0.999 { forward } else { (forward - n * f).normalize_or(forward) };
            self.vel = along_wall * 1_111.111_1;
        }
        let into = -n.dot(self.vel);
        if into < 0.0 {
            return None;
        }
        let b = (into * 0.5).max(27.777_779);
        self.vel += n * (into + b);
        self.wall_count += 1.0 - n.dot(self.last_wall).max(0.0);
        self.last_wall = n;
        Some(Events { wall: Some(b), wall_normal: n, wall_point: c.point, wall_height: self.hit_height(c.point, self.pos), ..Events::default() })
    }
}

/// The rail's up (`rail_up`, `0x13BD80`), in the VU0's arithmetic: with
/// |d.z| up to 0.92, the world up made square to the rail direction `d`
/// (Z − d × d.z, × `vrsqrt` of its length²), turned (`vmulx` −1) to the
/// side of the frame's up `up`; on a steeper rail a = up × d made unit, b =
/// d × a, and b cos(tilt) − a sin(tilt) (`math_sincos` of the step's tilt).
fn rail_up(d: Vec3, up: Vec3, tilt: f32) -> Vec3 {
    use crate::fpu::{cross3, dot3, scale3, sincos, sub3, vrsqrt};
    let (s, c) = sincos(tilt);
    if d.z.abs() <= 0.92 {
        let u = sub3(Vec3::Z, scale3(d, d.z));
        let u = scale3(u, vrsqrt(dot3(u, u)));
        if dot3(u, up) < 0.0 { scale3(u, -1.0) } else { u }
    } else {
        let a = cross3(up, d);
        let a = scale3(a, vrsqrt(dot3(a, a)));
        sub3(scale3(cross3(d, a), c), scale3(a, s))
    }
}

/// The boost's strength when the button goes down (`rider_boost`,
/// `0x114130`), by the meter (0–1): 1 above 2/3, 0.625 above 1/3, else 0.25.
pub fn boost_strength(meter: f32) -> f32 {
    if meter > 0.666667 {
        1.0
    } else if meter > 0.333333 {
        0.625
    } else {
        0.25
    }
}

/// The speed cap's boost level for a boost strength (`rider_speed_cap`).
fn boost_level(boost: f32) -> usize {
    match boost {
        b if b < 0.1 => 0,
        b if b < 0.4 => 1,
        b if b < 0.8 => 2,
        _ => 3,
    }
}

/// The share of its velocity an ollie keeps, by the seconds since the board
/// touched down: 0.694 within 0.539 s, rising to all of it by 1.35 s (`rider_ollie`).
fn ollie_keep(ground_time: f32) -> f32 {
    // In the EE's arithmetic (`0x114B24`–`0x114B60`).
    use crate::fpu::{fadd, fsub, mul};
    if ground_time <= 0.538_887_26 {
        0.693_988_26
    } else {
        let x = mul(fsub(ground_time, 0.538_887_26), 1.232_672_6).min(1.0);
        fadd(x, mul(fsub(1.0, x), 0.693_988_26))
    }
}

/// `rider_sync_frame` ([`Board::sync_frame`]): the rotation as it stores
/// it (normalised), and the forward and up it makes.
fn sync_frame_of(q: Quat) -> (Quat, Vec3, Vec3) {
    use crate::fpu::{add, mul, sub};
    let v = Vec4::from(q);
    let d = add(add(add(mul(v.x, v.x), mul(v.y, v.y)), mul(v.z, v.z)), mul(v.w, v.w));
    let k = crate::fpu::vrsqrt(d);
    let (x, y, z, w) = (mul(v.x, k), mul(v.y, k), mul(v.z, k), mul(v.w, k));
    let (x2, y2, z2) = (add(x, x), add(y, y), add(z, z));
    let (xx, yy, zz) = (mul(x2, x), mul(y2, y), mul(z2, z));
    let (xw, yw, zw) = (mul(x2, w), mul(y2, w), mul(z2, w));
    let (yz, zx, xy) = (mul(y, z2), mul(z, x2), mul(x, y2));
    let heading = Vec3::new(sub(xy, zw), sub(sub(1.0, zz), xx), add(yz, xw));
    let up = Vec3::new(add(zx, yw), sub(yz, xw), sub(sub(1.0, xx), yy));
    (Quat::from_xyzw(x, y, z, w), heading, up)
}

/// `air_apply_rotation` (`0x134DD0`) on a place and rotation, op by op:
/// with the hips' place `h` (the bone's local place × the scale) the place
/// += q·h; q ⊗= (0, 0, sin, cos)(−spin / 2) (the spin and its adjustment
/// summed, `add.s`); q ⊗= (axis sin, cos)(flip / 2) about (−(1 − share),
/// share, 0) made unit (`vrsqrt`); the place += q′·(−h).
fn air_apply_rotation(mut p: Vec3, mut q: Vec4, h: Option<Vec3>, drawn: [f32; 2], share: f32) -> (Vec3, Vec4) {
    use crate::fpu::{add3, dot3, fsub, mul, quat_mul, quat_rotate, scale3, sincos, sub, vrsqrt};
    let turn = |q: Vec4, axis: Vec3, half: f32| {
        let (s, c) = sincos(half);
        quat_mul(q, Vec4::new(mul(s, axis.x), mul(s, axis.y), mul(s, axis.z), c))
    };
    if let Some(h) = h {
        p = add3(p, quat_rotate(q, h));
    }
    q = turn(q, Vec3::Z, mul(-drawn[0], 0.5));
    let axis = Vec3::new(sub(0.0, fsub(1.0, share)), sub(share, 0.0), 0.0);
    q = turn(q, scale3(axis, vrsqrt(dot3(axis, axis))), mul(drawn[1], 0.5));
    if let Some(h) = h {
        p = add3(p, quat_rotate(q, scale3(h, -1.0)));
    }
    (p, q)
}

pub fn flatten(v: Vec3, n: Vec3) -> Option<Vec3> {
    let f = v - n * v.dot(n);
    (f.length_squared() > 1e-8).then(|| f.normalize())
}

/// Whether a character rides goofy, by its files' name (`moby`, `arielle`,
/// …): the flag in its profile record (0x88 bytes each, the flag at
/// `0x5303B4` + character × 0x88), which setup copies to `Rider+0x324`
/// (`0x11D390` → `0x14EF70`). Moby, Allegra (Arielle), Elise and Psymon
/// ride goofy; Kaori, Mac, Zoe, Griff, Nate and Viggo regular.
pub fn goofy(character: &str) -> bool {
    matches!(character.to_ascii_lowercase().as_str(), "moby" | "arielle" | "allegra" | "elise" | "psymon")
}

/// A character's number by its files' name, as the game's tables order
/// them (the profile records, the Uber choices): 0 Moby, 1 Kaori, 2
/// Allegra (Arielle), 3 Mac, 4 Zoe, 5 Griff (`grommet`), 6 Elise, 7 Nate
/// (`rocco`), 8 Psymon, 9 Viggo (`deiter`).
pub fn character(name: &str) -> Option<usize> {
    let n = name.to_ascii_lowercase();
    ["moby", "kaori", "arielle", "mac", "zoe", "grommet", "elise", "rocco", "psymon", "deiter"].iter().position(|&c| c == n).or(match n.as_str() {
        "allegra" => Some(2),
        "griff" => Some(5),
        "nate" => Some(7),
        "viggo" => Some(9),
        _ => None,
    })
}

/// What coming back to the ground keeps of the velocity after `away` steps
/// off it (`ground_enter`, `0x13C7A8`; constants `0x49B97C`–`0x49B984`):
/// 0.7 up to 40 steps, then 0.01 more a step, all of it from 70.
pub fn ground_return_factor(away: i32) -> f32 {
    // In the EE's arithmetic (`cvt.s.w`, × 0.010000001, + 0.7, `min.s`).
    if away <= 40 { 0.7 } else { crate::fpu::fadd(crate::fpu::mul((away - 40) as f32, 0.010_000_001), 0.7).min(1.0) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn coming_back_to_the_ground_costs_speed() {
        assert_eq!(super::ground_return_factor(1), 0.7);
        assert_eq!(super::ground_return_factor(40), 0.7);
        assert!((super::ground_return_factor(55) - 0.85).abs() < 1e-6);
        assert_eq!(super::ground_return_factor(70), 1.0);
        assert_eq!(super::ground_return_factor(500), 1.0);
        // A leave step ahead of the count (the game's restart): just now.
        assert_eq!(super::ground_return_factor(-8000), 0.7);
    }

    use super::*;
    use crate::collide::Builder;
    use crate::surface::KMH;

    const DT: f32 = 1.0 / 60.0;

    /// `rider_rail_jump` (`0x1162C8`): riding, the jump held hands over
    /// to the crouch only on its press or the state's first step; the
    /// crouch goes on holding it; without `JumpPressed` (the AI) the
    /// jump's own rise stands in.
    #[test]
    fn the_riding_state_crouches_on_the_press_or_its_first_step() {
        let mut b = Board::fresh(Vec3::ZERO, Vec3::X);
        (b.grounded, b.snow_last) = (true, true);
        let held = Input { jump: true, jump_pressed: Some(false), ..Input::default() };
        assert!(!b.rider_rail_jump(held, false).jump);
        assert!(b.rider_rail_jump(Input { jump_pressed: Some(true), ..held }, false).jump);
        assert!(b.rider_rail_jump(Input { jump_pressed: None, ..held }, false).jump);
        b.snow_last = false;
        assert!(b.rider_rail_jump(held, false).jump);
        (b.snow_last, b.jump_held) = (true, true);
        assert!(b.rider_rail_jump(held, false).jump);
    }

    /// The press and grind states call `rider_rail_jump` too: the jump
    /// held hands over on their first step (their entry clears
    /// `Rider+0x360`), later only on a press.
    #[test]
    fn the_press_and_grind_crouch_on_the_press_or_their_first_step() {
        let mut b = Board::fresh(Vec3::ZERO, Vec3::X);
        b.grounded = true;
        b.press = 1;
        let held = Input { jump: true, jump_pressed: Some(false), ..Input::default() };
        let free = Input { jump: false, jump_pressed: Some(false), ..Input::default() };
        assert!(b.rider_rail_jump(held, false).jump);
        assert!(!b.rider_rail_jump(free, false).jump);
        assert!(!b.rider_rail_jump(held, false).jump);
        assert!(b.rider_rail_jump(Input { jump_pressed: Some(true), ..held }, false).jump);
        // The press ends into the riding state, then the rider presses
        // again: a new entry.
        b.press = 0;
        b.snow_last = true;
        let _ = b.rider_rail_jump(free, false);
        b.press = 2;
        assert!(b.rider_rail_jump(held, false).jump);
        // The Uber grind doesn't call it.
        b.press = 0;
        b.rail = Some(Grind { rail: 0, s: 0.0, dir: Vec3::X, time: 0.0, tilt: 0.0, share: 0.0, yaw: 0.0, stance: 1, from_air: false });
        let _ = b.rider_rail_jump(free, true);
        assert!(b.rider_rail_jump(held, false).jump);
        let _ = b.rider_rail_jump(free, false);
        assert!(!b.rider_rail_jump(held, false).jump);
    }

    #[test]
    fn the_kept_grind_stance_turns_the_model_off_the_rail() {
        let world = Builder::default().build(2000.0);
        let mut board = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        let plain = board.rail_model_heading();
        board.grind_kept = 3;
        assert!(board.rail_model_heading().dot(plain).abs() < 1e-5);
        assert!(board.rail_model_heading().cross(plain).dot(board.up) < 0.0);
        board.grind_kept = 0;
        assert_eq!(board.rail_model_heading(), plain);
    }

    /// A plane through the origin sloping down along +X by `degrees`, 4 km square.
    fn slope(degrees: f32) -> CollisionWorld {
        let (s, c) = degrees.to_radians().sin_cos();
        let h = 200_000.0;
        let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
        let mut b = Builder::default();
        b.add_mesh(&[p(-h, -h), p(h, -h), p(h, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(2000.0)
    }

    #[test]
    fn placing_takes_the_ground_nearest_half_a_metre_up() {
        // On a slope: the ground under the point, 2 m over it, the nose
        // turned down the slope with the frame.
        let w = slope(20.0);
        let b = Board::placed(&w, Vec3::new(0.0, 0.0, 100.0), Vec3::new(3.0, 0.0, 1.0), 200.0);
        assert!((b.pos - Vec3::new(0.0, 0.0, 200.0)).length() < 0.5, "{:?}", b.pos);
        assert!((b.heading - Vec3::new(20f32.to_radians().cos(), 0.0, -20f32.to_radians().sin())).length() < 1e-3, "{:?}", b.heading);
        assert!(!b.grounded);
        // A ledge 80 cm above the point beats the floor 1 m below it; with
        // nothing in reach the point itself.
        let mut bl = Builder::default();
        let sq = |z: f32, h: f32| [Vec3::new(-h, -h, z), Vec3::new(h, -h, z), Vec3::new(h, h, z), Vec3::new(-h, h, z)];
        bl.add_mesh(&sq(0.0, 5000.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        bl.add_mesh(&sq(180.0, 100.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = bl.build(1000.0);
        let b = Board::placed(&w, Vec3::new(0.0, 0.0, 100.0), Vec3::X, 0.0);
        assert!((b.pos.z - 180.0).abs() < 0.5 && b.grounded, "{:?}", b.pos);
        let b = Board::placed(&w, Vec3::new(0.0, 0.0, -300.0), Vec3::X, 0.0);
        assert!((b.pos.z + 300.0).abs() < 0.5 && !b.grounded, "{:?}", b.pos);
    }

    /// Snow's forward deceleration at speed `v` (cm/s) along the board, no lean,
    /// no brake (`ground_friction`).
    fn snow_friction(v: f32) -> f32 {
        let m = (v / 1666.6667).min(1.0);
        let soft = 1.0 / (1.0 + 0.31941402 * Stats::default().acceleration());
        v * surface::surface(0).friction.at(v * KMH) * (soft * (1.0 - m) + m)
    }

    #[test]
    fn crouch_switch_keeps_the_old_lean_aim_until_the_next_tick() {
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::NEG_X * 1500.0;
        b.jump_held = true;
        b.snow_last = true;
        (b.lean.value, b.lean.target, b.lean.rate) = (0.5, 1.0, 0.1);
        let input = Input { jump: true, charge_turn: Some(1.0), ..Input::default() };
        let ev = b.step(&input, &w, &Tuning::default(), DT);
        assert!(ev.crouch_switched && b.turning.is_some());
        assert_eq!(b.lean.target, -1.0);
        assert_eq!(b.lean.rate, 0.1);
        assert!(b.lean.value < -0.5);
        let mut expected = b.lean;
        expected.release(b.surface);
        let ev = b.step(&input, &w, &Tuning::default(), DT);
        assert!(!ev.crouch_switched);
        assert_eq!(b.lean.target, expected.target);
        assert_eq!(b.lean.rate, expected.rate);
    }

    #[test]
    fn crouching_backwards_waits_for_the_landing_clip_before_switching() {
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::NEG_X * 1500.0;
        b.jump_held = true;
        b.snow_last = true;
        b.landing_clip = Some(151);
        let ev = b.step(&Input { jump: true, ..Input::default() }, &w, &Tuning::default(), DT);
        assert!(!ev.crouch_switched && b.turning.is_none() && !b.switch);
    }

    #[test]
    fn later_sections_suppress_crouch_push_away_from_the_line() {
        // Same snow, same crouch, opposite push heading: section 17
        // disables the entire push, including crouch (0x13CB10).
        let run = |section, tuck| {
            let w = slope(0.0);
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            b.section = section;
            b.vel = Vec3::X * 1500.0;
            b.line_dir = Some(Vec3::NEG_X);
            b.line_angle = Some(std::f32::consts::PI);
            b.crouch.value = tuck;
            b.crouch.target = tuck;
            b.step(&Input { tuck, ..Input::default() }, &w, &Tuning::default(), DT);
            b.vel.x
        };
        assert!(run(16, 1.0) > run(16, 0.0));
        assert_eq!(run(17, 1.0), run(17, 0.0));
    }

    #[test]
    fn air_normal_takes_the_last_pose_without_turning_the_physics_frame() {
        let w = slope(0.0);
        let mut b = Board::fresh(Vec3::Z * 2000.0, Vec3::X);
        let drawn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        b.model_rot = Some(drawn);
        b.vel = Vec3::X * 1500.0;
        b.step(&Input::default(), &w, &Tuning::default(), DT);
        assert!(!b.grounded);
        assert_eq!(b.normal, drawn * Vec3::Z);
        // The frame only renormalised (`rider_sync_frame`), not turned.
        assert!(b.up.abs_diff_eq(Vec3::Z, 1e-6), "{}", b.up);
        assert!(b.heading.abs_diff_eq(Vec3::X, 1e-6), "{}", b.heading);
    }

    /// A speed boost (a pad's, `Rider+0x2E8`) pushes on flat snow with no
    /// button held, heading along the push direction, and runs out.
    #[test]
    fn a_speed_boost_pushes_until_it_runs_out() {
        let (w, t) = (slope(0.0), Tuning::default());
        let run = |boost: f32| {
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            b.vel = Vec3::X * 1500.0;
            b.line_dir = Some(Vec3::X);
            b.line_angle = Some(0.0);
            b.speed_boost = boost;
            for _ in 0..60 {
                b.step(&Input::default(), &w, &t, DT);
            }
            (b.vel.length(), b.speed_boost)
        };
        let ((plain, _), (boosted, left)) = (run(0.0), run(5.0));
        assert!(boosted > plain + 100.0, "{plain} → {boosted}");
        assert!((left - 4.0).abs() < 0.02, "{left}");
    }

    #[test]
    fn frozen_reset_smooths_old_aims_once_on_each_handover_and_restart() {
        let (w, t) = (slope(0.0), Tuning::default());
        // Normal progress, input entry, wall re-entry and blocked completion.
        for case in 0..4 {
            let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
            if case == 1 {
                b.reset_from_input();
            } else {
                b.reset_to_path(0);
                b.reset.as_mut().unwrap().progress = if case == 3 { 1.0 } else { 0.25 };
            }
            b.wall_count = if case == 2 { 5.0 } else { 0.0 };
            b.object_count = if case == 3 { 6.0 } else { 0.0 };
            b.time_scale = 0.5;
            b.lean.value = 0.5;
            b.lean.target = 1.0;
            b.lean.rate = 0.025;
            b.lean.anim = 0.5;
            b.lean.anim_target = 1.0;
            b.lean.anim_rate = 0.025;
            let aim = Smoothed { value: 0.5, target: 1.0, rate: 0.025 };
            b.pitch = aim;
            b.brake = aim;
            b.crouch = aim;
            b.balance = aim;
            b.grind_lean = aim;
            b.reach = aim;
            b.align = aim;
            let (at, vel, air_time) = (b.pos, b.vel, b.air_time);
            let ev = b.step_physics(&Input { steer: -1.0, jump: true, boost: true, ..Input::default() }, &w, &t, DT * 0.5);
            assert!(b.reset.is_some() && !ev.placing);
            assert_eq!(ev.respawn, case >= 2);
            assert_eq!((b.pos, b.vel, b.air_time), (at, vel, air_time));
            assert!(!b.air_post && !b.ground_post);
            let expected = crate::lean::approach(0.5, 1.0, 0.025);
            assert_eq!((b.lean.value, b.lean.anim), (expected, expected));
            assert_eq!((b.lean.target, b.lean.anim_target), (1.0, 1.0));
            for field in [b.pitch, b.brake, b.crouch, b.balance, b.grind_lean, b.reach, b.align] {
                assert_eq!(field.value, expected);
                assert_eq!((field.target, field.rate), (1.0, 0.025));
            }
        }
    }

    #[test]
    fn reset_midpoint_smooths_the_placed_records_instead_of_the_old_aims() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
        b.reset_to_path(0);
        b.reset.as_mut().unwrap().progress = 0.5;
        b.lean.value = 0.5;
        b.lean.target = 1.0;
        b.lean.rate = 0.025;
        b.crouch = Smoothed { value: 0.5, target: 1.0, rate: 0.025 };
        let old = (b.lean, b.crouch);
        let ev = b.step_physics(&Input::default(), &w, &t, DT);
        assert!(ev.placing);
        assert_eq!((b.lean, b.crouch), old);
        b.place_on_path(&w, Vec3::ZERO, Vec3::X);
        assert_eq!(b.lean, Lean::default());
        for field in [b.pitch, b.brake, b.crouch, b.balance, b.grind_lean, b.align] {
            assert_eq!(field, Smoothed::default());
        }
        assert_eq!(b.reach, Smoothed { value: 1.0, target: 1.0, rate: 0.0 });
        assert!(!b.step_physics(&Input::default(), &w, &t, DT).placing);
        assert_eq!(b.lean, Lean::default());
        assert_eq!(b.reach.value, 1.0);
    }

    #[test]
    fn walls_restart_an_active_reset_until_the_count_decays() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.reset_to_path(0);
        b.reset.as_mut().unwrap().progress = 0.25;
        b.wall_count = 5.0;
        let at = b.pos;
        for _ in 0..2 {
            let ev = b.step(&Input::default(), &w, &t, DT);
            assert!(ev.respawn && !ev.placing);
            assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
            assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
            assert_eq!(b.pos, at);
        }
        assert!(!b.step(&Input::default(), &w, &t, DT).respawn);
        assert_eq!(b.reset.unwrap().progress, 0.025);
    }

    #[test]
    fn walls_restart_the_input_reset_handover() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.wall_count = 5.0;
        b.reset_from_input();
        assert!(b.step(&Input::default(), &w, &t, DT).respawn);
        assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
        b.wall_count = 4.5;
        assert!(!b.step(&Input::default(), &w, &t, DT).respawn);
        assert_eq!(b.reset.unwrap().progress, 0.025);
    }

    #[test]
    fn walls_restart_a_reset_that_has_just_finished() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.reset_to_path(0);
        b.reset.as_mut().unwrap().progress = 1.0 - 0.025;
        b.wall_count = 5.0;
        let (at, vel) = (b.pos, b.vel);
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.reset_over && ev.launched && ev.respawn);
        assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
        assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
        assert_eq!((b.pos, b.vel), (at, vel));
    }

    #[test]
    fn object_stuck_check_uses_the_mode_after_reset_completion() {
        let (w, t) = (slope(0.0), Tuning::default());
        for (progress, count, restarted) in [(0.25, 6.0, false), (1.0 - 0.025, 6.0, true), (1.0 - 0.025, 5.0, false)] {
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            b.reset_to_path(0);
            b.reset.as_mut().unwrap().progress = progress;
            b.object_count = count;
            let (at, vel, air_time) = (b.pos, b.vel, b.air_time);
            let ev = b.step_physics(&Input::default(), &w, &t, DT);
            assert_eq!(ev.respawn, restarted);
            assert_eq!(ev.reset_over, progress > 0.5);
            if restarted {
                assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
                assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
                assert_eq!((b.pos, b.vel, b.air_time), (at, vel, air_time));
                assert!(!b.ground_post && ev.wall.is_none() && ev.landed.is_none());
            } else if ev.reset_over {
                assert!(b.reset.is_none());
                assert_eq!(b.physics_mode(), crate::board::Mode::Air);
            } else {
                assert!(b.reset.is_some_and(|r| r.kind == 0 && r.progress > progress));
            }
        }
    }

    #[test]
    fn reset_completion_clears_the_old_prediction_before_stuck_checks() {
        let (w, t) = (slope(0.0), Tuning::default());
        for status in [1, 3] {
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            b.reset_to_path(0);
            b.reset.as_mut().unwrap().progress = 1.0 - 0.025;
            b.predictor.status = status;
            b.predictor.time = 60.0;
            let ev = b.step(&Input::default(), &w, &t, DT);
            assert!(ev.reset_over && ev.launched && !ev.respawn);
            assert!(b.reset.is_none());
            assert_eq!(b.predictor.now, DT);
            assert!(b.predictor.time_left() < 45.0);
        }
    }

    #[test]
    fn reset_completion_runs_air_physics_and_old_aims_once_without_state_input() {
        let (w, t) = (slope(0.0), Tuning::default());
        let dt = DT * 0.5;
        let run = |input: Input| {
            let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
            b.reset_to_path(0);
            b.reset.as_mut().unwrap().progress = 1.0;
            b.time_scale = 0.5;
            b.vel = Vec3::X * 1500.0;
            b.lean.value = 0.5;
            b.lean.target = 1.0;
            b.lean.rate = 0.025;
            b.crouch = Smoothed { value: 0.5, target: 1.0, rate: 0.025 };
            b.brake = b.crouch;
            b.balance = b.crouch;
            let (at, vel) = (b.pos, b.vel);
            let ev = b.step_physics(&input, &w, &t, dt);
            assert!(ev.reset_over && ev.launched && !ev.respawn);
            assert!(!ev.falling && !ev.fall_ended && !ev.jumped && !ev.crouching);
            assert!(b.reset.is_none() && b.falling && b.air_post);
            // Half a step left of the flight's, under 0.01 s: the flight
            // as it started (`air_predictor_step`).
            assert_eq!((b.pos, b.vel), (at, vel));
            assert_eq!(b.air_time, dt);
            assert_eq!(b.predictor.now, dt);
            assert!(b.predictor.time > 0.0);
            assert_eq!(b.lean.value, crate::lean::approach(0.5, 1.0, 0.025));
            assert_eq!(b.crouch.value, b.lean.value);
            assert_eq!(b.brake.value, b.lean.value);
            assert_eq!(b.balance.value, b.lean.value);
            assert_eq!((b.lean.target, b.crouch.target, b.brake.target), (1.0, 1.0, 1.0));
            assert_eq!(b.fall_lead.unwrap().1, 0.5);
            assert_eq!(b.boost, 0.0);
            assert_eq!(b.ground_time, 0.0);
            (b.pos, b.vel, b.heading, b.up, b.normal, b.predictor, b.lean.value, b.crouch.value, b.brake.value)
        };
        assert_eq!(run(Input::default()), run(Input { steer: 1.0, tuck: 1.0, jump: true, boost: true, plant: true, ..Input::default() }));
    }

    #[test]
    fn reset_completion_can_touch_down_in_the_same_ticks_post_step() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.reset_to_path(0);
        b.reset.as_mut().unwrap().progress = 1.0;
        let mut ev = b.step_physics(&Input::default(), &w, &t, DT);
        assert!(ev.reset_over && b.air_post && !b.grounded);
        b.air_post_step(&w, &t, DT, &mut ev);
        assert!(b.grounded && !b.air_post && ev.landed.is_some());
        assert_eq!(b.air_time, 0.0);
    }

    #[test]
    fn stuck_riding_freezes_before_movement_and_contacts() {
        let (w, t) = (slope(0.0), Tuning::default());
        for grounded in [true, false] {
            let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
            b.grounded = grounded;
            b.vel = Vec3::X * 1500.0;
            b.wall_count = 5.0;
            let (at, vel, air_time) = (b.pos, b.vel, b.air_time);
            let ev = b.step(&Input::default(), &w, &t, DT);
            assert!(ev.respawn && b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
            assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
            assert_eq!((b.pos, b.vel, b.air_time), (at, vel, air_time));
            assert!(!b.ground_post && ev.wall.is_none() && ev.landed.is_none());
            b.wall_count = 0.0;
            b.step(&Input::default(), &w, &t, DT);
            assert_eq!(b.reset.unwrap().progress, 0.025);
        }
    }

    #[test]
    fn stuck_checks_can_replace_the_finish_state() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.finish = Some(Finish { phase: 0, braking: false, turning: None, standing: 0.0, rate: 1.0 });
        b.wall_count = 5.0;
        b.step(&Input::default(), &w, &t, DT);
        assert!(b.reset.is_some() && b.finish.is_none());
        assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
    }

    #[test]
    fn stuck_check_reads_air_mode_after_the_ollie_state_step() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.object_count = 6.0;
        b.jump_held = true;
        b.charge = 0.5;
        let at = b.pos;
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.jumped && b.reset.is_some());
        assert_eq!(b.pos, at);
        assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
    }

    #[test]
    fn ground_stuck_check_ignores_the_air_object_threshold() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.object_count = 6.0;
        let at = b.pos;
        b.step(&Input::default(), &w, &t, DT);
        assert!(b.reset.is_none() && b.pos.x > at.x);
    }

    #[test]
    fn finish_check_precedes_an_input_reset() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.finished = true;
        b.reset_from_input();
        assert!(b.reset.is_none());
        assert!(b.step(&Input::default(), &w, &t, DT).finishing);
        b.reset_from_input();
        assert!(b.reset.is_none() && b.finish.is_some());
    }

    #[test]
    fn input_reset_enters_frozen_without_advancing_the_new_state() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.reset_from_input();
        assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
        let at = b.pos;
        let ev = b.step(&Input { jump: true, ..Input::default() }, &w, &t, DT);
        assert!(!ev.placing && !ev.reset_over && !ev.jumped);
        assert_eq!(b.reset.unwrap().progress, 0.0);
        assert_eq!(b.pos, at);
        for tick in 1..=41 {
            let ev = b.step(&Input::default(), &w, &t, DT);
            assert_eq!(ev.placing, tick == 21, "{tick}");
            assert_eq!(ev.reset_over, tick == 41, "{tick}");
            if ev.placing {
                b.place_on_path(&w, Vec3::new(5000.0, 0.0, 0.0), Vec3::X);
            }
        }
    }

    /// State 9 places on progress step 21 and falls from step 41. The
    /// game's f32 sums toward zero: 20 × 0.025 is just under 0.5.
    #[test]
    fn a_reset_places_half_way_and_falls_at_the_end() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.reset_to_path(2);
        let start = b.pos;
        for tick in 1..=41 {
            let ev = b.step(&Input::default(), &w, &t, DT);
            // Summed toward zero, the progress passes 0.5 on the 21st tick
            // (trace 7's reset: 0.49999973, then 0.5249997).
            assert_eq!(ev.placing, tick == 21, "{tick}");
            assert_eq!(ev.reset_over, tick == 41, "{tick}");
            if tick < 41 {
                assert!(b.reset.is_some());
            }
            if tick < 21 {
                assert_eq!(b.pos, start);
            }
            if ev.placing {
                b.place_on_path(&w, Vec3::new(5000.0, 0.0, 0.0), Vec3::Y);
                assert!((b.pos - Vec3::new(5000.0, 0.0, 200.0)).length() < 1.0, "{:?}", b.pos);
                assert!((b.vel - Vec3::Y * 833.3334).length() < 0.1);
                assert_eq!(b.reset.map(|r| r.kind), Some(2));
            }
        }
        // Falling, the first flight step and search already ran on the
        // completion tick; the landing is found within a few ticks.
        assert!(b.reset.is_none() && b.falling && !b.grounded);
        assert_eq!(b.predictor.now, DT);
        let mut found = b.landing.map(|at| (0, at));
        for tick in 1..=15 {
            if found.is_some() {
                break;
            }
            b.step(&Input::default(), &w, &t, DT);
            if let Some(at) = b.landing {
                found = Some((tick, at));
                break;
            }
        }
        let (tick, at) = found.expect("a landing predicted");
        assert!(tick < 15, "{tick}");
        assert!((at - (400.0 / t.gravity_fall).sqrt()).abs() < 0.05, "{at}");
    }

    /// State 10 can take over before the riding state enters the fall,
    /// or while the crouch is already in physics mode 1.
    #[test]
    fn airborne_riding_and_crouch_enter_finish_without_changing_physics() {
        let (w, t) = (slope(0.0), Tuning::default());
        for crouching in [false, true] {
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            b.pos = Vec3::Z * 1000.0;
            b.grounded = false;
            b.vel = Vec3::X * 1500.0;
            b.crouch_air = crouching;
            b.falling = !crouching;
            b.fall_wait = if crouching { 0 } else { 2 };
            b.finished = true;
            (b.lean.target, b.lean.rate) = (0.5, 0.1);
            b.crouch.aim(1.0, 0.1);
            let ev = b.step(&Input { jump: true, ..Input::default() }, &w, &t, DT);
            assert!(ev.finishing && !ev.jumped && !ev.falling && !ev.crouching);
            assert_eq!(b.physics_mode(), crate::board::Mode::Air);
            assert!(!b.falling && !b.crouch_air);
            assert_eq!((b.lean.target, b.lean.rate), (0.5, 0.1));
            assert_eq!(b.crouch.target, 1.0);
            // Phase 0 in mode 1 sets only the animation lean aim.
            let previous = b.lean.value;
            b.step(&Input::default(), &w, &t, DT);
            assert_eq!(b.lean.target, 0.5);
            assert_eq!(b.crouch.target, 1.0);
            assert_eq!(b.lean.anim_target, previous);
            let mut landed = false;
            for _ in 0..120 {
                let ev = b.step(&Input::default(), &w, &t, DT);
                if ev.landed.is_some() {
                    assert!(b.grounded && b.finish.is_none());
                    landed = true;
                    break;
                }
            }
            assert!(landed);
            assert!(b.step(&Input::default(), &w, &t, DT).finishing);
        }
    }

    #[test]
    fn airborne_finish_settling_aims_before_one_smoothing_step() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.pos = Vec3::Z * 1000.0;
        b.grounded = false;
        b.finish = Some(Finish { phase: 1, braking: false, turning: None, standing: 0.0, rate: 1.0 });
        b.lean.value = 0.5;
        b.lean.anim = 0.0;
        b.crouch.value = 1.0;
        let mut expected = b.lean;
        expected.release(b.surface);
        (expected.anim_target, expected.anim_rate) = (0.5, 1.0 / 30.0);
        expected.coast();
        b.step(&Input::default(), &w, &t, DT);
        assert_eq!(b.lean, expected);
        assert_eq!(b.crouch.target, 0.0);
    }

    #[test]
    fn finish_keeps_an_already_playing_turn_round_before_braking() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.turning = Some(0.1);
        b.finished = true;
        assert!(b.step(&Input::default(), &w, &t, DT).finishing);
        assert!(b.finish.is_some_and(|f| f.turning == Some(0.1) && !f.braking));
        b.step(&Input::default(), &w, &t, DT);
        assert!(b.finish.is_some_and(|f| f.turning.is_some() && !f.braking));
    }

    #[test]
    fn finish_entry_keeps_the_old_aims_and_does_not_ollie() {
        let (w, t) = (slope(0.0), Tuning::default());
        for held in [false, true] {
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            b.vel = Vec3::X * 1500.0;
            b.finished = true;
            b.jump_held = held;
            b.charge = 0.5;
            b.lean.target = 0.5;
            b.lean.rate = 0.1;
            b.crouch.aim(1.0, 0.1);
            b.brake.aim(0.0, 0.1);
            let ev = b.step(&Input { jump: true, steer: -1.0, ..Input::default() }, &w, &t, DT);
            assert!(ev.finishing && !ev.jumped && b.grounded);
            assert_eq!((b.lean.target, b.lean.rate), (0.5, 0.1));
            assert_eq!(b.crouch.target, 1.0);
            assert_eq!(b.brake.target, 0.0);
            assert_eq!(b.charge, 0.5);
            assert_eq!(b.lean.value, 0.1);
            let ev = b.step(&Input::default(), &w, &t, DT);
            assert!(!ev.finishing && !ev.jumped && b.grounded);
            assert_eq!(b.crouch.target, 0.0);
            assert_eq!(b.lean.target, 0.1);
        }
    }

    /// Past the finish on flat snow at 15 m/s: the finish state brakes to
    /// a stop within a few seconds and stands still.
    #[test]
    fn past_the_finish_the_rider_brakes_to_a_stop() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.finished = true;
        let ev = b.step(&Input { tuck: 1.0, ..Input::default() }, &w, &t, DT);
        assert!(ev.finishing && b.finish.is_some_and(|f| f.phase == 0));
        let mut stopped = None;
        for tick in 0..600 {
            b.step(&Input { tuck: 1.0, ..Input::default() }, &w, &t, DT);
            // Phase 2, stopped (phase 3 follows the reaction, `Race`).
            if b.finish.is_some_and(|f| f.phase >= 2) {
                stopped = Some(tick);
                break;
            }
        }
        assert!(stopped.is_some_and(|t| t < 300), "{stopped:?} {:?} {}", b.finish, b.speed());
        // Standing, once the brake has let go (what is left of it pushes
        // back, `ground_friction`'s 1000 × the brake): within a second.
        for _ in 0..60 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert!(b.brake.value == 0.0 && b.speed() < 1.0, "{} {}", b.brake.value, b.speed());
    }

    #[test]
    fn a_ground_spin_turns_the_board_on_to_its_travel() {
        let (w, t) = (slope(0.0), Tuning::default());
        // Moving along +X, the nose 60° to the left, spinning clockwise.
        let mut b = Board::spawn(&w, Vec3::ZERO, Quat::from_rotation_z(std::f32::consts::FRAC_PI_3) * Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.ground_spin = std::f32::consts::FRAC_PI_2;
        for _ in 0..60 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert_eq!(b.ground_spin, 0.0);
        let off = b.vel.truncate().angle_to(b.heading.truncate()).abs();
        assert!(off < 0.3, "{off}");
    }

    #[test]
    fn goofy_riders_have_the_stance_flag_until_they_ride_switch() {
        assert!(goofy("moby") && goofy("Psymon") && !goofy("zoe") && !goofy("mac"));
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.goofy = true;
        assert!(b.stance());
        b.switch_stance();
        assert!(b.switch && !b.stance());
    }

    #[test]
    fn slides_down_a_slope_under_gravity_and_friction() {
        let (w, t) = (slope(20.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        assert!(b.grounded);
        let pull = surface::surface(0).gravity * 20f32.to_radians().sin();
        // The spring settles first (from rest, the speed into the ground it
        // takes away turns along the slope).
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
        }
        let mut expected = b.speed();
        for _ in 0..120 {
            b.step(&Input::default(), &w, &t, DT);
            expected += (pull - snow_friction(expected)) * DT;
        }
        assert!(b.grounded, "left the plane");
        assert!((b.speed() - expected).abs() < expected * 0.01, "speed {} vs {expected}", b.speed());
        let off = (b.pos.z + b.pos.x * 20f32.to_radians().tan()).abs();
        assert!(off < 0.5, "{off} cm off the plane");
    }

    #[test]
    fn up_a_quarter_pipe_the_rider_turns_to_come_down_facing_it() {
        let (w, t) = (slope(70.0), Tuning::default());
        let (s, c) = 70f32.to_radians().sin_cos();
        let up_slope = Vec3::new(-c, 0.0, s);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let n = Vec3::new(s, 0.0, c);
        (b.pos, b.heading, b.normal, b.vel, b.grounded) = (n * 20.0, up_slope, n, up_slope * 900.0 + n * 450.0, false);
        b.predict();
        let (mut found_at, mut turned_at) = (None, None);
        for i in 0..120 {
            // What `Board::step` keeps before the physics, which the check reads.
            b.before_physics = (b.heading, b.normal, b.vel, b.predicted);
            b.ride_step(&Input::default(), &w, &t, DT);
            if b.grounded {
                break;
            }
            if b.predicted.is_some() && found_at.is_none() {
                found_at = Some(i);
            }
            if b.wall_turn_check() {
                turned_at = Some(i);
                break;
            }
        }
        // The landing back on the wall is found as the search gets there,
        // and the turn comes once the rider falls back.
        assert!(found_at.is_some_and(|f| turned_at.is_some_and(|t| f <= t)), "{found_at:?} {turned_at:?}");
    }

    #[test]
    fn the_gate_pushes_off_at_555_once_the_rock_passes_0_62() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        for _ in 0..180 {
            b.gate_wait(0.0, DT);
        }
        assert!((b.gate.unwrap().rock - 0.31).abs() < 1e-4);
        b.start();
        // At rest the rock needs (0.62 − 0.31) / 0.9 s to reach 0.62.
        let mut ticks = 0;
        while b.vel.length() == 0.0 {
            b.step(&Input::default(), &w, &t, DT);
            ticks += 1;
        }
        assert_eq!(ticks, 21);
        assert!((b.speed() - 555.6).abs() < 30.0, "{}", b.speed());
        while b.gate.is_some() {
            b.step(&Input::default(), &w, &t, DT);
            ticks += 1;
        }
        assert!((45..=50).contains(&ticks), "{ticks}");
    }

    #[test]
    fn after_a_reset_the_rider_waits_for_the_stick() {
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.respawn();
        for _ in 0..60 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert_eq!(b.vel, Vec3::ZERO);
        let go = Input { tuck: 1.0, ..Input::default() };
        let mut ticks = 0;
        while b.vel.length() == 0.0 {
            b.step(&go, &w, &t, DT);
            ticks += 1;
        }
        assert!((52..=54).contains(&ticks), "{ticks}");
        while b.gate.is_some() {
            b.step(&go, &w, &t, DT);
        }
    }

    #[test]
    fn below_the_push_speed_the_board_skates_toward_it_along_the_line() {
        let (w, t) = (slope(0.0), Tuning::default());
        // In a course's section (a fresh board has the constructor's 49,
        // past 16, until phase 9 sets it).
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.section = 0;
        b.vel = Vec3::X * 500.0;
        b.line_dir = Some(Vec3::X);
        b.line_angle = Some(0.0);
        b.step(&Input::default(), &w, &t, DT);
        let gain = (b.speed() - 500.0) / DT;
        let push = surface::surface(0).push_gain * (surface::surface(0).push_speed / KMH - 500.0);
        assert!(gain > 0.8 * push && gain < 1.1 * push, "{gain} vs {push}");
        // Heading 90° off the line: no push, only friction.
        let mut c = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        c.section = 0;
        c.vel = Vec3::X * 500.0;
        c.line_dir = Some(Vec3::Y);
        c.line_angle = Some(std::f32::consts::FRAC_PI_2);
        c.step(&Input::default(), &w, &t, DT);
        assert!((c.speed() - 500.0) / DT < 0.05 * push, "{}", c.speed());
    }

    #[test]
    fn friction_gives_a_terminal_speed_below_the_cap() {
        let w = slope(8.0);
        let t = Tuning::default();
        let x = -150_000.0;
        let mut b = Board::spawn(&w, Vec3::new(x, 0.0, -x * 8f32.to_radians().tan()), Vec3::X);
        assert!(b.grounded);
        let mut last = 0.0;
        for i in 0..60 * 40 {
            b.step(&Input::default(), &w, &t, DT);
            if i == 60 * 30 {
                last = b.speed();
            }
        }
        // Where the friction balances the pull.
        let pull = surface::surface(0).gravity * 8f32.to_radians().sin();
        let (mut lo, mut hi) = (0.0, 3000.0);
        for _ in 0..50 {
            let mid = (lo + hi) / 2.0;
            if snow_friction(mid) < pull { lo = mid } else { hi = mid }
        }
        assert!(lo < surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed()));
        assert!((b.speed() - lo).abs() < lo * 0.02, "{} vs {lo}", b.speed());
        assert!((b.speed() - last).abs() < lo * 0.01, "still accelerating");
    }

    #[test]
    fn the_ground_caps_speed_and_bleeds_off_the_excess() {
        let t = Tuning::default();
        let cap = surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed());
        // Steep enough to pass the cap without one.
        let w = slope(30.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        for _ in 0..60 * 10 {
            b.step(&Input::default(), &w, &t, DT);
        }
        // Held to the cap at the start of each step, as in the game; the step's
        // acceleration comes after.
        assert!((0.0..10.0).contains(&(b.speed() - cap)), "{} vs {cap}", b.speed());
        // Landing fast (the cap is the air's), the cap falls 3% of the gap a step.
        // Along the slope: the frame's forward trails the ground with its up.
        b.vel = flatten(b.heading, b.normal).unwrap() * 3000.0;
        b.cap = t.speed_cap;
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
        }
        let expected = cap + (t.speed_cap - cap) * 0.97f32.powi(30);
        assert!((b.speed() - expected).abs() < 15.0, "{} vs {expected}", b.speed());
    }

    #[test]
    fn the_landing_search_finds_the_first_surface_the_flight_meets() {
        // Straight down past a ledge 10 m above the ground: one stretch
        // crosses both, and the flight meets the ledge first.
        let sq = |z: f32, h: f32| [Vec3::new(-h, -h, z), Vec3::new(h, -h, z), Vec3::new(h, h, z), Vec3::new(-h, h, z)];
        let mut bl = Builder::default();
        bl.add_mesh(&sq(-1000.0, 5000.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        bl.add_mesh(&sq(0.0, 300.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = bl.build(1000.0);
        let mut p = Predictor::start(Vec3::new(0.0, 0.0, 500.0), Vec3::new(0.0, 0.0, -3000.0));
        p.step(DT, &w, &Tuning::default(), Vec3::new(0.0, 0.0, 500.0), Vec3::new(0.0, 0.0, -3000.0));
        assert_eq!(p.status, 1);
        assert!(p.point.z.abs() < 1.0, "{:?}", p.point);
    }

    #[test]
    fn a_teleport_from_the_ground_enters_it_again_and_pays() {
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        b.ticks = 100;
        b.teleport(&w, Vec3::new(500.0, 0.0, 0.0), Vec3::X);
        // Left and entered on the same step: 0.7 of the speed kept.
        assert!((b.speed() - 700.0).abs() < 0.1, "{}", b.speed());
        assert_eq!((b.left_ground, b.touched, b.ticks), (100, 100, 100));
    }

    #[test]
    fn a_clean_touchdown_enters_the_ground_and_pays_for_the_time_away() {
        let w = slope(0.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let (press, release) = (Input { jump: true, ..Input::default() }, Input::default());
        for _ in 0..30 {
            b.step(&press, &w, &t, DT);
        }
        // The first jump of the run pays too (`ground_new` leaves `+0x14` 0).
        assert!(b.step(&release, &w, &t, DT).jumped);
        let left = b.left_ground;
        assert_eq!(left, b.ticks - 1);
        let mut ev = Events::default();
        while ev.landed.is_none() {
            ev = b.step(&release, &w, &t, DT);
            assert!(b.ticks - left < 120, "never landed");
        }
        // 55 steps away: 0.85 of it kept.
        let (speed, away) = (b.speed(), b.ticks - 1 - left);
        assert_eq!(away, 55);
        b.touchdown_enter();
        let kept = speed * ground_return_factor(away);
        assert!((b.speed() - kept).abs() < 1e-3 && kept < speed * 0.86, "{} from {speed}", b.speed());
        assert_eq!(b.touched, b.ticks - 1);
        // Once a step.
        b.touchdown_enter();
        assert!((b.speed() - kept).abs() < 1e-3);
    }

    #[test]
    fn ollie_height_and_air_time_follow_the_kick() {
        let w = slope(0.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let (press, release) = (Input { jump: true, ..Input::default() }, Input::default());
        // A full crouch (its push moves the board on), held long enough to
        // escape the penalty for jumping just after touching down.
        for _ in 0..120 {
            b.step(&press, &w, &t, DT);
        }
        let speed = b.speed();
        let ev = b.step(&release, &w, &t, DT);
        assert!(ev.jumped && !b.grounded);
        // The kick from the crouch as it stood, at that speed.
        // The camera's kick (`+0x5A4`): the velocity along the normal, the
        // kick along normalize(n + 0.2 × forward), plus what the spring
        // had along the normal (a few tenths of a cm/s).
        assert!((b.kick - (361.20312 + 0.35714668 * speed) / 1.04f32.sqrt()).abs() < 0.3, "{} at {speed}", b.kick);
        let (mut top, mut air) = (0f32, DT);
        while !b.grounded {
            top = top.max(b.pos.z);
            b.step(&release, &w, &t, DT);
            air += DT;
            assert!(air < 5.0);
        }
        // Along the normal tipped forward by 0.2: the vertical part.
        let v = b.kick / 1.04f32.sqrt();
        // Stepped as the game steps (the position takes the old velocity), the
        // apex is half a step's rise above the continuous one.
        let h = v * v / (2.0 * t.gravity_rise) + v * DT / 2.0;
        let flight = v / t.gravity_rise + (2.0 * h / t.gravity_fall).sqrt();
        assert!((top - h).abs() < h * 0.04, "apex {top} vs {h}");
        assert!((air - flight).abs() < 3.0 * DT, "air time {air} vs {flight}");
    }

    #[test]
    fn a_full_charge_at_speed_kicks_harder_and_an_early_ollie_loses_speed() {
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.ground_time = 5.0;
        b.vel = b.heading * 1500.0;
        b.crouch.value = 1.0;
        assert!((b.ollie_kick_at(1.0, 1500.0) - 708.41425).abs() < 0.01);
        assert!((b.ollie_kick_at(1.0, 500.0) - (500.0 * 0.35714668 + 361.20312)).abs() < 0.01);
        assert_eq!(ollie_keep(0.3), 0.69398826);
        assert_eq!(ollie_keep(2.0), 1.0);
    }

    #[test]
    fn flies_off_a_kicker_and_lands_below() {
        // A 30° ramp up to a lip 2 m high, then a drop to flat ground.
        let mut b = Builder::default();
        let ramp_len = 200.0 / 30f32.to_radians().tan();
        let p = [
            Vec3::new(-5000.0, -2000.0, 0.0),
            Vec3::new(0.0, -2000.0, 0.0),
            Vec3::new(0.0, 2000.0, 0.0),
            Vec3::new(-5000.0, 2000.0, 0.0),
            Vec3::new(ramp_len, -2000.0, 200.0),
            Vec3::new(ramp_len, 2000.0, 200.0),
        ];
        b.add_mesh(&p, None, [[0, 1, 2], [0, 2, 3], [1, 4, 5], [1, 5, 2]], 0, 0, 0);
        let floor = [Vec3::new(ramp_len, -2000.0, -300.0), Vec3::new(20_000.0, -2000.0, -300.0), Vec3::new(20_000.0, 2000.0, -300.0), Vec3::new(ramp_len, 2000.0, -300.0)];
        b.add_mesh(&floor, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(1000.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::new(-3000.0, 0.0, 0.0), Vec3::X);
        b.vel = Vec3::X * 1500.0;
        let (mut launched_at, mut landed, mut fall_ticks, mut fall_ended) = (None, false, 0, false);
        b.crouch.value = 0.6;
        for _ in 0..600 {
            // Crouched up the ramp, the stick let go at the lip (held, it
            // would lead the crouch through the fall, `state_fall`).
            let tuck = if launched_at.is_some() { 0.0 } else { 0.6 };
            let ev = b.step(&Input { tuck, ..Input::default() }, &w, &t, DT);
            if ev.launched {
                launched_at = Some(b.pos);
            }
            // Off the lip without a jump: the fall state while the crouch
            // eases off at 3/s, then the air state.
            fall_ticks += usize::from(ev.falling);
            fall_ended |= ev.fall_ended;
            if ev.landed.is_some() {
                landed = true;
                break;
            }
        }
        assert!(fall_ended && (10..=40).contains(&fall_ticks), "{fall_ticks} ticks falling");
        let at = launched_at.expect("never left the ramp");
        assert!((at.x - ramp_len).abs() < 30.0, "launched at x = {}", at.x);
        assert!(landed && (b.pos.z + 300.0).abs() < 1.0, "landed at {:?}", b.pos);
        assert!(b.pos.x > ramp_len + 300.0, "the jump carried {} cm", b.pos.x - ramp_len);
    }

    #[test]
    fn off_a_ledge_mid_press_is_the_air_not_the_fall() {
        let mut b = Builder::default();
        let top = [Vec3::new(-5000.0, -2000.0, 0.0), Vec3::new(1000.0, -2000.0, 0.0), Vec3::new(1000.0, 2000.0, 0.0), Vec3::new(-5000.0, 2000.0, 0.0)];
        b.add_mesh(&top, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let floor = [Vec3::new(1000.0, -2000.0, -500.0), Vec3::new(20_000.0, -2000.0, -500.0), Vec3::new(20_000.0, 2000.0, -500.0), Vec3::new(1000.0, 2000.0, -500.0)];
        b.add_mesh(&floor, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(1000.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        (b.vel, b.press) = (Vec3::X * 1000.0, 1);
        let launched = (0..120).find(|_| b.step(&Input::default(), &w, &t, DT).launched);
        assert!(launched.is_some() && !b.grounded && !b.falling, "{launched:?}");
    }

    #[test]
    fn a_wall_stops_the_rider() {
        let mut b = Builder::default();
        let ground = [Vec3::new(-5000.0, -5000.0, 0.0), Vec3::new(5000.0, -5000.0, 0.0), Vec3::new(5000.0, 5000.0, 0.0), Vec3::new(-5000.0, 5000.0, 0.0)];
        b.add_mesh(&ground, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let wall = [Vec3::new(1000.0, -5000.0, -100.0), Vec3::new(1000.0, 5000.0, -100.0), Vec3::new(1000.0, 5000.0, 1000.0), Vec3::new(1000.0, -5000.0, 1000.0)];
        b.add_mesh(&wall, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(1000.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut hit = false;
        for _ in 0..180 {
            hit |= b.step(&Input::default(), &w, &t, DT).wall.is_some();
        }
        assert!(hit, "no wall event");
        assert!(b.pos.x <= 1000.0 - t.body_radius + 1.0, "went through: x = {}", b.pos.x);
        assert!(b.vel.x <= 1.0, "still pushing into the wall: {}", b.vel.x);
    }

    #[test]
    fn boost_lifts_the_ground_cap() {
        // Measured: boosting, the speed rose to 2,763–2,768 cm/s and held.
        let t = Tuning::default();
        let w = slope(30.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.boost = boost_strength(1.0);
        let boost = Input { boost: true, ..Input::default() };
        for _ in 0..60 * 10 {
            b.step(&boost, &w, &t, DT);
        }
        let lifted = surface::cap_target(surface::surface(0), 0.0, 3, Stats::default().speed());
        assert!((lifted - 2763.0).abs() < 1.0, "{lifted}");
        assert!((0.0..10.0).contains(&(b.speed() - lifted)), "boosting: {}", b.speed());
        b.boost = 0.0;
        for _ in 0..60 * 3 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert!(b.speed() < surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed()) + 20.0, "after letting go: {}", b.speed());
    }

    #[test]
    fn carving_turns_the_velocity_with_the_board() {
        let w = slope(10.0);
        let t = Tuning::default();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = b.heading * 1500.0;
        let right = Input { steer: 1.0, ..Input::default() };
        for _ in 0..30 {
            b.step(&right, &w, &t, DT);
        }
        // Turning right on a slope facing +X swings the nose towards −Y.
        assert!(b.heading.y < -0.2, "heading {:?}", b.heading);
        let lag = b.vel.normalize().angle_between(b.heading);
        assert!(lag < 0.35, "velocity trails the board by {lag} rad");
        assert!(b.speed() > 1150.0, "carving lost too much: {}", b.speed());
    }

    #[test]
    fn a_full_lock_carve_matches_the_measured_turn() {
        // Measured: ~2.1 rad/s at 20–22 m/s, the board ~11° inside the travel.
        let (w, t) = (slope(0.0), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = b.heading * 2100.0;
        let right = Input { steer: 1.0, ..Input::default() };
        for _ in 0..30 {
            b.step(&right, &w, &t, DT);
        }
        let (before, speed) = (b.vel.normalize(), b.speed());
        for _ in 0..30 {
            b.step(&right, &w, &t, DT);
        }
        let rate = before.angle_between(b.vel.normalize()) / 0.5;
        assert!(b.vel.cross(before).z > 0.0, "turned left");
        assert!((1.6..2.6).contains(&rate), "{rate} rad/s at {speed} cm/s");
        let inside = b.vel.normalize().angle_between(b.heading).to_degrees();
        assert!((6.0..16.0).contains(&inside), "board {inside}° inside the travel");
    }

    /// Flat ground with a 20 m rail along +X, 50 cm up, dropping `drop` cm
    /// over its length.
    fn railed(drop: f32) -> CollisionWorld {
        use crate::rail::{Rail, Rails};
        let mut w = slope(0.0);
        w.rails = Rails::new(vec![Rail::new("rail".into(), 0, vec![Vec3::new(0.0, 0.0, 50.0), Vec3::new(2000.0, 0.0, 50.0 - drop)])]);
        w
    }

    /// A board falling on to the rail's start from 1 m up at `vel`.
    fn drop_on(w: &CollisionWorld, vel: Vec3) -> (Board, Events) {
        drop_facing(w, vel, Vec3::X)
    }

    fn drop_facing(w: &CollisionWorld, vel: Vec3, heading: Vec3) -> (Board, Events) {
        let mut b = Board::spawn(w, Vec3::new(-50.0, 0.0, 150.0), heading);
        b.grounded = false;
        b.pos = Vec3::new(100.0, 0.0, 150.0) - vel * 0.25;
        b.vel = vel;
        let t = Tuning::default();
        let mut caught = Events::default();
        for _ in 0..60 {
            let ev = b.step(&Input::default(), w, &t, DT);
            if b.rail.is_some() {
                caught = ev;
                break;
            }
        }
        (b, caught)
    }

    #[test]
    fn finish_replaces_an_airborne_press_before_air_controls() {
        let w = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
        b.grounded = false;
        b.press = 1;
        b.finished = true;
        b.vel = Vec3::X * 1000.0;
        let ev = b.step(&Input { jump: true, steer: 1.0, ..Input::default() }, &w, &Tuning::default(), DT);
        assert!(ev.finishing && !ev.jumped && !ev.launched);
        assert!(b.finish.is_some() && !b.grounded && !b.falling && !b.crouch_air);
        assert_eq!(b.press, 0);
    }

    #[test]
    fn rail_finish_keeps_physics_and_aims_without_an_ollie() {
        let (w, t) = (railed(400.0), Tuning::default());
        for press in [0, 1] {
            let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
            b.vel = b.rail.unwrap().dir * 1000.0;
            b.press = press;
            b.jump_held = press == 0;
            b.finished = true;
            b.balance.aim(0.5, 0.1);
            b.crouch.aim(1.0, 0.1);
            b.grind_lean.aim(0.5, 0.1);
            let ev = b.step(&Input::default(), &w, &t, DT);
            assert!(ev.finishing && !ev.jumped && b.rail.is_some());
            assert_eq!((b.balance.target, b.crouch.target, b.grind_lean.target), (0.5, 1.0, 0.5));
            let mut tricks = crate::trick::Tricks::default();
            tricks.rail = Some(crate::trick::RailPiece::default());
            tricks.finish();
            tricks.step(&mut b, &ev, &crate::trick::TrickInput::default(), DT, &mut crate::rand::Rand::default());
            assert!(tricks.rail.is_none());
            assert_eq!(tricks.score, 0);
            let ev = b.step(&Input { jump: true, steer: -1.0, ..Input::default() }, &w, &t, DT);
            assert!(!ev.jumped && b.rail.is_some());
            assert_eq!((b.balance.target, b.crouch.target, b.grind_lean.target), (0.5, 1.0, 0.5));
            assert!(b.finish.is_some_and(|f| f.phase == 0 && !f.braking));
            b.pos.x = 3000.0;
            b.step(&Input::default(), &w, &t, DT);
            assert!(b.rail.is_none() && b.finish.is_some() && !b.grounded);
            assert!(b.rail_off.is_none() && !b.crouch_air && !b.falling);
            b.step(&Input::default(), &w, &t, DT);
            assert!(b.finish.is_some() && !b.crouch_air && !b.falling);
        }
    }

    #[test]
    fn ordinary_grinding_does_not_check_the_finish() {
        let (w, t) = (railed(400.0), Tuning::default());
        let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        b.finished = true;
        assert!(!b.step(&Input::default(), &w, &t, DT).finishing);
        assert!(b.finish.is_none() && b.rail.is_some());
    }

    #[test]
    fn grinds_a_rail_and_leaves_at_its_end() {
        let (w, t) = (railed(400.0), Tuning::default());
        let (mut b, ev) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        assert!(b.rail.is_some() && b.grounded && ev.landed.is_some(), "not caught: {b:?}");
        let speed = b.speed();
        let mut left = None;
        for k in 0..600 {
            let ev = b.step(&Input::default(), &w, &t, DT);
            if b.rail.is_none() {
                left = Some((k, ev));
                break;
            }
            assert!(b.pos.y.abs() < 2.5, "off the rail: {:?}", b.pos);
        }
        let (_, ev) = left.expect("never left the rail");
        assert!(ev.launched && !b.grounded && b.pos.x > 2000.0, "{ev:?} {:?}", b.pos);
        // Downhill at 11.5°, the slope pull outweighs the friction.
        assert!(b.speed() > speed, "{} -> {}", speed, b.speed());
    }

    #[test]
    fn ollies_off_a_rail() {
        let (w, t) = (railed(0.0), Tuning::default());
        let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        assert!(b.rail.is_some());
        // Last on the snow long before (a rail's catch isn't a touchdown,
        // so the ollie's keep counts from the snow).
        b.touched = b.ticks - 100;
        b.step(&Input { jump: true, ..Input::default() }, &w, &t, DT);
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.jumped && b.rail.is_none() && b.vel.z > 300.0, "{ev:?} {:?}", b.vel);
        // It doesn't catch the same rail again on the way down.
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
            assert!(b.rail.is_none());
        }
    }

    #[test]
    fn the_board_across_a_rail_slides_it() {
        let w = railed(0.0);
        let (b, _) = drop_facing(&w, Vec3::new(1000.0, 0.0, -200.0), Vec3::Y);
        let g = b.rail.expect("not caught");
        assert!(g.stance >= 3, "{g:?}");
        // The frame faces along the rail, the model across it.
        assert!(b.frame_forward().dot(g.dir).abs() > 0.99, "{:?} {:?}", b.frame_forward(), g.dir);
        assert!(b.model_forward().dot(g.dir).abs() < 0.1, "{:?} {:?}", b.model_forward(), g.dir);
        // Along it: nose first.
        let (b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        assert_eq!(b.rail.map(|g| g.stance), Some(1));
        // Crossing it, the speed along it is the least the game allows.
        let (b, _) = drop_on(&w, Vec3::new(0.0, 1000.0, -200.0));
        assert!(b.rail.is_some() && (b.speed() - 555.55554).abs() < 60.0, "{b:?}");
    }

    #[test]
    fn the_catch_anim_plays_at_the_rate_it_started_at() {
        assert_eq!(crate::fpu::mul(25.0, crate::anim::FRAME_TIME), CATCH_TIME);
        let w = railed(0.0);
        let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        assert!(b.rail.is_some() && b.catch_anim == Some((0.0, 1.0)), "{:?}", b.catch_anim);
        // At 1, summed as the EE sums 1/60: it plays out on its 51st step.
        let mut steps = 0;
        while b.catch_anim.is_some() {
            b.catch_advance(DT, false);
            steps += 1;
        }
        assert_eq!(steps, 51);
        // Started at a spin's rate, it plays faster; a spin taking layer 2
        // ends it at once.
        b.catch_anim = Some((0.0, 1.5));
        for _ in 0..34 {
            b.catch_advance(DT, false);
        }
        assert!(b.catch_anim.is_none());
        b.catch_anim = Some((0.0, 1.0));
        b.catch_advance(DT, true);
        assert!(b.catch_anim.is_none());
    }

    #[test]
    fn the_balance_holds_the_board_on_and_the_stick_pushes_it_off() {
        let (w, t) = (railed(0.0), Tuning::default());
        let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        b.vel = Vec3::X * 300.0;
        for _ in 0..240 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert!(b.rail.is_some(), "fell off untouched: {b:?}");
        let mut off = None;
        for k in 0..240 {
            b.step(&Input { steer: 1.0, ..Input::default() }, &w, &t, DT);
            if b.rail.is_none() {
                off = Some(k);
                break;
            }
        }
        assert!(off.is_some(), "held on: {b:?}");
    }

    #[test]
    fn rides_on_to_a_rail_rising_out_of_the_snow() {
        use crate::rail::{Rail, Rails};
        let t = Tuning::default();
        let mut w = slope(0.0);
        // Flush with the snow at x = 500, 2 m up 10 m further on.
        w.rails = Rails::new(vec![Rail::new("rail".into(), 0, vec![Vec3::new(500.0, 0.0, -5.0), Vec3::new(1500.0, 0.0, 200.0)])]);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
        }
        assert!(b.rail.is_some(), "rode past it: {b:?}");
        // Beside it, the board rides by.
        let mut b = Board::spawn(&w, Vec3::new(0.0, 150.0, 0.0), Vec3::X);
        b.vel = Vec3::X * 1500.0;
        for _ in 0..30 {
            b.step(&Input::default(), &w, &t, DT);
            assert!(b.rail.is_none());
        }
    }

    /// The lost board bouncing off an instance's part tells its object
    /// (`lost_board_collide`'s `+0x15C`): the bounce's change of velocity
    /// × 60 × −0.05; stopping dead, its velocity × 60 × 0.05.
    #[test]
    fn the_lost_board_tells_what_it_hits() {
        use crate::collide::{HULL, Source};
        use crate::object::{ObjectPush, Pushed};
        let deck = (8, 40);
        let source = Source { instance: deck, part: 1, block: None };
        let mut b = Builder::default();
        b.source(source, glam::Mat4::IDENTITY);
        let h = 1000.0;
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, HULL);
        let w = b.build(500.0);
        let mut board = Board::spawn(&w, Vec3::new(0.0, 0.0, 300.0), Vec3::X);
        let mut rand = crate::rand::Rand::default();
        board.lost_board = Some(LostBoard { pos: Vec3::new(0.0, 0.0, 10.0), rot: Quat::IDENTITY, vel: Vec3::new(0.0, 0.0, -600.0), spin: Vec3::ZERO });
        board.lost_board_collide(&w, &mut rand);
        let push = board.pushes.last().copied();
        assert!(matches!(push, Some(ObjectPush { on: Pushed::Part(s), .. }) if s == source), "{push:?}");
        let force = push.unwrap().force;
        assert!((force - Vec3::new(0.0, 0.0, -2700.0)).length() < 0.1, "{force}");
        board.pushes.clear();
        board.lost_board = Some(LostBoard { pos: Vec3::new(0.0, 0.0, 10.0), rot: Quat::IDENTITY, vel: Vec3::new(100.0, 0.0, -100.0), spin: Vec3::ZERO });
        board.lost_board_collide(&w, &mut rand);
        assert_eq!(board.pushes.len(), 1);
        assert!((board.pushes[0].force - Vec3::new(300.0, 0.0, -300.0)).length() < 0.1, "{:?}", board.pushes[0]);
        assert_eq!(board.lost_board.map(|l| l.vel), Some(Vec3::ZERO));
    }

    /// A wall at x = 20 facing −x, and a rider on a rail at the origin
    /// whose sphere tree (in the world: the root at the origin) has its lower spine (25 cm) 70 cm up at x = 0, 5 cm into it;
    /// its head (20 cm) 110 cm up, 10 cm back; its left bicep (15 cm)
    /// `bicep` from the root.
    fn rail_wall(bicep: Vec3) -> (CollisionWorld, Board) {
        let mut b = Builder::default();
        b.add_mesh(&[Vec3::new(20.0, -500.0, -500.0), Vec3::new(20.0, 500.0, -500.0), Vec3::new(20.0, 0.0, 1000.0)], None, [[0, 2, 1]], 0, 0, 0);
        let w = b.build(500.0);
        let mut board = Board::fresh(Vec3::ZERO, Vec3::Y);
        let mut body = [Vec3::new(-30.0, 0.0, 60.0); 10];
        (body[0], body[1], body[2]) = (Vec3::new(0.0, 0.0, 70.0), Vec3::new(-10.0, 0.0, 110.0), bicep);
        board.tree = Some(body);
        (board.human, board.rail_normal, board.rail_post) = (true, Vec3::Z, Some(Vec3::Y));
        board.rail_stuck = (Vec3::new(0.0, 500.0, 0.0), 0.0);
        (w, board)
    }

    /// `rail_body_collide` (`0x13C140`): the lower spine 5 cm into a wall
    /// moves the rider out 5.5 cm; at 300 cm/s into it the velocity gains
    /// −x × (300 + 150) and the hit's speed for the crash rules is the
    /// bounce's 150; the wall counted. Leaving it, the push alone.
    #[test]
    fn the_rail_body_pushes_out_and_bounces_off_walls() {
        let (w, mut board) = rail_wall(Vec3::new(-30.0, 0.0, 90.0));
        board.vel = Vec3::new(300.0, 50.0, 0.0);
        let hit = board.rail_body_collide(&w).expect("a hit");
        assert!((board.pos - Vec3::new(-5.5, 0.0, 0.0)).length() < 1e-3, "{}", board.pos);
        assert!((board.vel - Vec3::new(-150.0, 50.0, 0.0)).length() < 1e-2, "{}", board.vel);
        assert!((hit.wall.unwrap() - 150.0).abs() < 1e-3 && hit.wall_normal == Vec3::NEG_X, "{hit:?}");
        assert!((hit.wall_point.x - 20.0).abs() < 1e-3);
        assert_eq!((board.wall_count, board.last_wall), (1.0, Vec3::NEG_X));
        // The box the near set is gathered in moves with the root.
        let (w, mut board) = rail_wall(Vec3::new(-30.0, 0.0, 90.0));
        board.mark_bounds();
        let lo = board.bounds.0;
        board.vel = Vec3::new(-300.0, 0.0, 0.0);
        assert!(board.rail_body_collide(&w).is_none());
        assert!((board.pos.x + 5.5).abs() < 1e-3 && board.vel == Vec3::new(-300.0, 0.0, 0.0));
        assert!((board.bounds.0 - (lo + Vec3::new(-5.5, 0.0, 0.0))).length() < 1e-3);
        // Barely moving, the bounce's least, 27.8 cm/s.
        let (w, mut board) = rail_wall(Vec3::new(-30.0, 0.0, 90.0));
        board.vel = Vec3::new(10.0, 0.0, 0.0);
        let hit = board.rail_body_collide(&w).unwrap();
        assert!((hit.wall.unwrap() - 27.777_779).abs() < 1e-4 && (board.vel.x + 27.777_779).abs() < 1e-3, "{hit:?} {}", board.vel);
    }

    /// Only the lower spine and the head meet the world (mask 3): a bicep
    /// in the wall with both clear is nothing; nor is a wall leaning right
    /// over the ground's normal (a ceiling, · it < −0.9999), nor anything
    /// in a reset, or without a pose. A wall leaning over is taken square
    /// to the ground's normal.
    #[test]
    fn the_rail_body_meets_walls_with_its_spine_and_head() {
        let (w, mut board) = rail_wall(Vec3::new(10.0, 0.0, 90.0));
        board.tree.as_mut().unwrap()[0].x = -10.0;
        board.vel = Vec3::X * 300.0;
        assert!(board.rail_body_collide(&w).is_none());
        assert_eq!((board.pos, board.vel), (Vec3::ZERO, Vec3::X * 300.0));
        let (w, mut board) = rail_wall(Vec3::ZERO);
        board.rail_normal = Vec3::X;
        assert!(board.rail_body_collide(&w).is_none());
        assert_eq!(board.pos, Vec3::ZERO);
        let (w, mut board) = rail_wall(Vec3::ZERO);
        board.reset = Some(Reset { kind: 2, progress: 0.0 });
        assert!(board.rail_body_collide(&w).is_none());
        let (w, mut board) = rail_wall(Vec3::ZERO);
        board.tree = None;
        assert!(board.rail_body_collide(&w).is_none());
        // The ground's normal leaning toward +x: the wall's −x normal is
        // flattened against it.
        let (w, mut board) = rail_wall(Vec3::ZERO);
        let g = Vec3::new(0.5, 0.0, 1.0).normalize();
        board.rail_normal = g;
        board.vel = Vec3::X * 300.0;
        let hit = board.rail_body_collide(&w).unwrap();
        let n = (Vec3::NEG_X - g * g.dot(Vec3::NEG_X)).normalize();
        assert!((hit.wall_normal - n).length() < 1e-5 && hit.wall_normal.dot(g).abs() < 1e-5, "{hit:?}");
        assert!((board.pos - n * 5.5).length() < 1e-3, "{}", board.pos);
    }

    /// Held within 2 cm of the last hit's root, the rail body's stuck time
    /// grows by 1/60 a hit; past 0.5 s the velocity becomes the forward at
    /// 1,111.1 cm/s, along the wall (and off it by the bounce's least), or
    /// straight on when the forward points into the wall.
    #[test]
    fn a_rider_stuck_on_a_rail_wall_is_sent_along_it() {
        let run = |heading: Vec3, hits: usize| {
            let (w, mut board) = rail_wall(Vec3::ZERO);
            board.heading = heading;
            for _ in 0..hits {
                (board.pos, board.vel) = (Vec3::ZERO, Vec3::new(30.0, 0.0, 0.0));
                board.rail_body_collide(&w);
            }
            (board.vel, board.rail_stuck)
        };
        // The first hit, far from the kept root, starts the time at 0.
        let (vel, stuck) = run(Vec3::Y, 1);
        assert_eq!(stuck, (Vec3::new(-5.5, 0.0, 0.0), 0.0));
        assert!((vel.x + 27.777_779).abs() < 1e-3, "{vel}");
        let (vel, stuck) = run(Vec3::Y, 30);
        assert!((stuck.1 - 29.0 / 60.0).abs() < 1e-5 && vel.y == 0.0, "{stuck:?} {vel}");
        let (vel, stuck) = run(Vec3::new(1.0, 1.0, 0.0).normalize(), 32);
        assert!(stuck.1 > 0.5);
        assert!((vel - Vec3::new(-27.777_779, 1_111.111_1, 0.0)).length() < 1e-2, "{vel}");
        // Facing into the wall: on into it, and thrown back by half again.
        let (vel, _) = run(Vec3::new(1.0, 0.01, 0.0).normalize(), 32);
        assert!((vel.x + 555.555_54).abs() < 1.0, "{vel}");
    }

    /// Leaving a rail, mode 1's entry comes at the post-step's end, after
    /// its contacts and before the cap: the landing's search starts from
    /// the speed the cap then takes away.
    #[test]
    fn leaving_a_rail_starts_the_search_before_the_cap() {
        let mut board = Board::fresh(Vec3::ZERO, Vec3::X);
        (board.rail_post, board.cap, board.vel) = (Some(Vec3::X), 1000.0, Vec3::new(1200.0, 0.0, 0.0));
        board.post_step();
        assert_eq!(board.predictor.vel, Vec3::new(1200.0, 0.0, 0.0));
        assert_eq!(board.vel, Vec3::new(1000.0, 0.0, 0.0));
        assert_eq!(board.post_mode(), crate::board::Mode::Rail);
    }
}
