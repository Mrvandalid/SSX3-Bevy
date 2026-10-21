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
//!
//! Here: [`Board`] (its fields grouped in `fields.rs` by the game's layout),
//! its controls and events, the tick (`step`, `step_physics`, the walls).
//! Beside it, `impl Board` by part: `states.rs` the state step and the gate,
//! reset and finish objects; `ground.rs` mode 0; `flight.rs` mode 1 and the
//! landing predictor; `tumble.rs` a crash, mode 2 and the lost board;
//! `grind.rs` mode 4 and the rails; `frame.rs` the frame, the root and the
//! pose's hand-back; `tests.rs`.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{Mat3, Quat, Vec3, Vec4};

use crate::collide::{CollisionWorld, Contact, Hit};
use crate::crash::{Crash, Outcome, Under};
use crate::lean::{Lean, Smoothed};
use crate::rail::RailHit;
use crate::stats::Stats;
use crate::surface::{self, EDGE_HIGH, EDGE_LOW, SIDE_GRIP, TURN_DEGREES, TURN_GAIN};

mod fields;
mod flight;
mod frame;
mod grind;
mod ground;
mod magnet;
pub use magnet::RailMagnet;
mod coyote;
pub use coyote::{CoyoteLeave, CoyoteState, CoyoteTime};
mod states;
pub use states::turn_grip;
mod tumble;
pub use fields::*;
pub use flight::Predictor;
pub use grind::{CATCH_TIME, Grind};
pub use states::{FINISH_TURN_TIME, FLOURISH_TIME, Finish, Gate, RESPAWN_PUSH_TIME, Reset, SKATE_TIME};
pub use tumble::LostBoard;

/// The step the game crate uses too.
pub const DT: f32 = 1.0 / 60.0;

/// How the rider moves (its physics mode, `rider_physics_mode`), as the
/// camera reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Ground,
    Air,
    Tumble,
    Frozen,
    Rail,
    Arc,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tuning {
    /// Gravity in the air while rising and while falling (cm/s²): the game's
    /// 850 and 1,900 are [`FlightStep::GAME`]'s; another (a mod's) scales the
    /// flight's step by its share of the game's ([`Tuning::flight_step`]).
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
    /// The riding state's turn grip (`0x13E2B4`): its floor in place of the
    /// surface's (`Surface::grip[1]`); `None`, the game's, keeps the surface's.
    pub turn_grip_floor: Option<f32>,
    /// The same-way lean's grip, × the lean (the game's 0.9). Above 0.9 (a
    /// mod's) it is held to 1, as the grip is.
    pub turn_lean_bite: f32,
    /// The rate the motion is sampled at, steps a second (the game's 60, a
    /// tick's step): above 60 (the `logic-rate` mod's), the flight and its
    /// landing search in steps of 1/rate and the riding state's move and
    /// ground probe split within the tick ([`Tuning::flight_step`],
    /// [`Tuning::ground_substeps`]); the rest of the tick stays at 60.
    pub logic_rate: u32,
    /// The `rail-magnet` mod's catch for the race's riders (the players',
    /// and the AI's with its `ai`); `None`, the game's.
    pub rail_magnet: Option<RailMagnet>,
    /// The `coyote-time` mod's late and early jumps for the race's riders
    /// (the players', and the AI's with its `ai`); `None`, the game's.
    pub coyote: Option<CoyoteTime>,
}

/// A step of the flight (`air_substep`) at [`Tuning::logic_rate`]: the
/// game's constants at 60, each per-step factor rescaled to the step
/// otherwise (a factor k a 60th → k^(60/rate), an amount a 60th × 60/rate).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FlightStep {
    /// Its length (s) and steps a second (its reciprocal as the EE has it).
    pub step: f32,
    pub per_second: f32,
    /// The horizontal velocity's share added a step (the drag, negative).
    pub drag: f32,
    /// Gravity a step, rising and falling (cm/s).
    pub rise: f32,
    pub fall: f32,
    /// The least time left (s) the flight steps aside for (the game's 0.01:
    /// 0.6 of a step).
    pub aside: f32,
    /// The search's stretch: its steps × this (the game's 1).
    pub stretch: f32,
}

impl FlightStep {
    /// The game's (`air_substep`, `0x1139A0`; `0x113804`–`0x1138FC`).
    pub const GAME: FlightStep = FlightStep { step: 0.016_666_668, per_second: 59.999_996, drag: -0.003_333_333_6, rise: -14.166_667, fall: -31.666_668, aside: 0.01, stretch: 1.0 };
}

impl Tuning {
    /// The game's gravity rising and falling (cm/s²), [`FlightStep::GAME`]'s
    /// −14.166667 and −31.666668 a 60th.
    pub const GAME_GRAVITY: [f32; 2] = [850.0, 1900.0];

    /// The flight's step at [`Tuning::logic_rate`], its gravity scaled by
    /// [`Tuning::gravity_rise`] and [`Tuning::gravity_fall`] against the
    /// game's (the `low-gravity` mod's half): [`FlightStep::GAME`] at 60 with
    /// the game's gravity. The flight and its landing search both step by
    /// it, so the landing predicted is the one flown.
    pub fn flight_step(&self) -> FlightStep {
        let g = FlightStep::GAME;
        let mut f = if self.logic_rate <= 60 {
            g
        } else {
            let rate = f64::from(self.logic_rate);
            let k = 60.0 / rate;
            FlightStep {
                step: (1.0 / rate) as f32,
                per_second: rate as f32,
                drag: ((1.0 + f64::from(g.drag)).powf(k) - 1.0) as f32,
                rise: (f64::from(g.rise) * k) as f32,
                fall: (f64::from(g.fall) * k) as f32,
                aside: (f64::from(g.aside) * k) as f32,
                stretch: (1.0 / k) as f32,
            }
        };
        let [rise, fall] = Tuning::GAME_GRAVITY;
        if self.gravity_rise != rise {
            f.rise = (f64::from(f.rise) * f64::from(self.gravity_rise) / f64::from(rise)) as f32;
        }
        if self.gravity_fall != fall {
            f.fall = (f64::from(f.fall) * f64::from(self.gravity_fall) / f64::from(fall)) as f32;
        }
        f
    }

    /// How many pieces the riding state's move and ground probe take in the
    /// board's `tick`th step: the steps of [`Tuning::logic_rate`] ending in
    /// it (1 at the game's 60; at 90, 1 and 2 by turns).
    pub fn ground_substeps(&self, tick: i32) -> u32 {
        if self.logic_rate <= 60 {
            return 1;
        }
        let (r, t) = (i64::from(self.logic_rate), i64::from(tick.max(0)));
        ((t + 1) * r / 60 - t * r / 60).max(1) as u32
    }
}

impl Default for Tuning {
    /// The game's where its code gives them (`docs/code/physics.md`), measured
    /// in PCSX2 where `docs/tuning/board.md` says so, guesses elsewhere.
    fn default() -> Self {
        Tuning {
            // `air_substep`: 14.1667 and 31.6667 cm/s per 60 Hz step (measured 852 and 1,902),
            // and 1/300 of the horizontal velocity per step.
            gravity_rise: Tuning::GAME_GRAVITY[0],
            gravity_fall: Tuning::GAME_GRAVITY[1],
            air_drag: 0.2,
            speed_cap: 3333.3335,
            // The stick alone doesn't spin the board in the air; spins come with tricks.
            stick: 3.0,
            land_min_nz: 0.35,
            body_radius: 35.0,
            body_height: 90.0,
            // The turn's grip as the code has it.
            turn_grip_floor: None,
            turn_lean_bite: 0.9,
            logic_rate: 60,
            rail_magnet: None,
            coyote: None,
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
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PuffAsk {
    pub strength: f32,
    pub place: Vec3,
    pub normal: Vec3,
}

/// A hit `rider_hit_wall` judges: the speed into it, its normal, its point
/// and its height on the rider ([`Events::wall`] and the rest).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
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
    /// the wall count passed 4.5 ([`Contacts::wall_count`]): back to the course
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

/// One rider's board and body as the riding code keeps them: the game's
/// `Rider` object (`docs/code/rider.md`, offsets from its start) and the
/// parts of its state machine (`machine+…`) the riding reads. The physics
/// record, the rider's identity and the state objects stand here; the rest
/// is grouped as the game lays it out (`board/fields.rs`): the smoothed values, the
/// speed block, the ground, each physics mode's and state's own object, what
/// the pose left, the contacts, what the AI hands over, the state machine's
/// hand-overs and what a tick asks of the world.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Board {
    /// The point under the board's centre, on the ground while grounded
    /// (`Rider+0x1D0`, the root `+0x110`).
    pub pos: Vec3,
    /// `Rider+0x1E0`.
    pub vel: Vec3,
    /// Unit vector along the board, nose first; in the ground plane while
    /// grounded (the frame's forward, `Rider+0x1B0`).
    pub heading: Vec3,
    /// The ground normal while grounded; in riding air physics, the
    /// previous pose's drawn up (`Rider+0x180` copied to `+0x370`).
    pub normal: Vec3,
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
    /// The rider's time scale (`Rider+0x300`: its steps run dt × it), which
    /// the AI's rubber band moves (`ai::time_scale`) by at most 0.05/s.
    pub time_scale: f32,
    /// The step count (`game_tick`, `0x1298C8`: the riders' manager's
    /// `+0x08`, counting from the countdown's start, which the steps at the
    /// gate count too). Coming back to the ground costs speed by how long it
    /// was away ([`GroundMode::left_ground`], [`Board::step`]).
    pub ticks: i32,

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
    /// The human player's: its body takes the deepest contact, an AI's the
    /// shallowest (`0x32F388`), of the fine grid's triangles where an AI
    /// rider's meets the coarse grid's (`ridertree_query_new`, `0x32F118`).
    pub human: bool,
    /// The `rail-magnet` mod's catch, set by the race each tick from
    /// [`Tuning::rail_magnet`] (`docs/mods.md`); `None`, the game's.
    pub magnet: Option<RailMagnet>,
    /// The `coyote-time` mod, set by the race each tick from
    /// [`Tuning::coyote`] (`docs/mods.md`); `None`, the game's.
    pub coyote: Option<CoyoteTime>,
    /// What the `coyote-time` mod has noted (nothing without it).
    pub coyote_state: CoyoteState,
    /// The rider's index in the race's list (`Rider+0x86C`: the players
    /// first, then the AI riders): its near set is gathered when the tick
    /// and it agree modulo 3 ([`Board::tick_begin`]).
    pub index: u32,
    /// The size an outfit gives the rider (`rider_size` by the slot's
    /// outfit kind: 1.0 for kind 13, …), for a rider not in its own.
    pub outfit_size: Option<f32>,
    /// The rules' No Knockdowns (`0x5302D0` bit 5, which `rider_knock`
    /// reads; a copy of the race's global here, [`crate::rules`]).
    pub no_knockdowns: bool,
    /// The recover difficulty (`Rider+0xB20`: 1 as built, 2 with the
    /// bragging rights' fast recovery, `rider_apply_cheats`), which the
    /// crash's recover button reads.
    pub recover_difficulty: u8,

    /// The rail being ground, if any; the board counts as grounded on it.
    pub rail: Option<Grind>,
    /// A board press (`Rider+0x330`): 0 none, 1 the nose, 2 the tail
    /// ([`crate::press`]); and how far the lean (on a rail the balance) may
    /// go meanwhile.
    pub press: u8,
    pub press_lean: f32,
    /// A punch or block (`crate::rivals`).
    pub fight: Option<crate::rivals::Fight>,
    /// A reset to the path under way (state 9, [`Board::reset_to_path`]).
    pub reset: Option<Reset>,
    /// Past the finish (`Rider+0x470` set by the race), and the finish
    /// state (10) once a riding state has given way to it.
    pub finished: bool,
    pub finish: Option<Finish>,
    /// A crash under way (state 8, its object at `machine+0x2C0`): the board
    /// tumbles until the rider is up.
    pub crash: Option<Crash>,
    /// At the start gate (state 6), until the rider rides off.
    pub gate: Option<Gate>,
    /// The board flying off on its own, from an Uber crash or crash 0x168
    /// until the rider is placed again ([`LostBoard`]).
    pub lost_board: Option<LostBoard>,
    /// A stall on a spot (state 0xB, [`crate::stall`]).
    pub stall: Option<crate::stall::Stall>,

    /// The smoothed values (`Rider+0x1F0`…`+0x2D3`).
    pub smooth: Smoothing,
    /// The speed cap and the boosts (`Rider+0x2E4`–`+0x314`), the button code.
    pub boosts: Boosts,
    /// The ground as the probes last found it (`Rider+0x380`–`+0x3D0`,
    /// `+0x430`–`+0x460`).
    pub ground: Ground,
    /// Physics mode 0's object and the words its steps own.
    pub ground_mode: GroundMode,
    /// The air state (5) and air physics (mode 1).
    pub air: AirState,
    /// The landing predictor (`Rider+0x788`) and what it found.
    pub landing: Landing,
    /// The rail physics (mode 4) beyond [`Board::rail`].
    pub rails: Rails,
    /// The fall state (4, `machine+0x210`).
    pub fall: Fall,
    /// The tumble (physics mode 2).
    pub tumble_mode: TumbleMode,
    /// A crash's start (`rider_crash`) spread over the tick.
    pub crash_start: CrashStart,
    /// The anim controller's values the states read and set.
    pub anim: Anims,
    /// What the last pose left.
    pub posed: Posed,
    /// The box, the near set, the caches, the walls' and objects' counts.
    pub contacts: Contacts,
    /// What the AI and the race line hand over.
    pub ai: AiFacing,
    /// The state machine's hand-overs between its steps and the physics.
    pub states: StateFlags,
    /// What a tick asks of the world.
    pub outbox: Outbox,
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
            b.ground.surface = world.tris[hit.tri as usize].surface;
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
        world.one_hit_a_patch(&mut hits, point - Vec3::Z * BELOW, point + Vec3::Z * 200.0);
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
        b.ground.point = b.pos;
        b.contacts.bounds = crate::collide::rider_bounds(b.pos, b.heading.cross(b.normal), b.heading, b.normal);
        b.gather_near(world);
        b
    }

    /// A board at `pos`, at rest in the air, nose along `heading`.
    pub fn fresh(pos: Vec3, heading: Vec3) -> Self {
        Board {
            pos,
            no_knockdowns: false,
            recover_difficulty: 1,
            vel: Vec3::ZERO,
            heading: heading.normalize_or(Vec3::X),
            normal: Vec3::Z,
            up: Vec3::Z,
            rot: None,
            grounded: false,
            air_time: 0.0,
            ground_time: 0.0,
            charge: 0.0,
            rail: None,
            goofy: false,
            switch: false,
            character: 0,
            stats: Stats::default(),
            ground_spin: 0.0,
            kick: 0.0,
            launch: Vec3::X,
            reset: None,
            finished: false,
            finish: None,
            human: false,
            magnet: None,
            coyote: None,
            coyote_state: CoyoteState::default(),
            index: 0,
            outfit_size: None,
            ticks: 0,
            crash: None,
            press: 0,
            press_lean: 0.5,
            fight: None,
            time_scale: 1.0,
            gate: None,
            stall: None,
            lost_board: None,
            smooth: Smoothing {
                lean: Lean::default(),
                crouch: Smoothed::default(),
                brake: Smoothed::default(),
                balance: Smoothed::default(),
                grind_lean: Smoothed::default(),
                pitch: Smoothed::default(),
                align: Smoothed::default(),
                // `rider_place` (`0x11D660`): the reach at 1, held.
                reach: Smoothed { value: 1.0, target: 1.0, rate: 0.0 },
                stall_balance: Smoothed::default(),
                stall_tilt: Smoothed::default(),
                press_depth: Smoothed::default(),
                press_hold: Smoothed::default(),
                press_pivot: Smoothed::default(),
                stalling: false,
                pressing: false,
                in_press: false,
            },
            boosts: Boosts {
                cap: surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed()),
                boost: 0.0,
                speed_boost: 0.0,
                trick_boost: 0.0,
                trick_level: 0,
                lets_go: true,
                boost_cap: 4000.0,
                heading_pull: 0.18,
                boost_pull: 0.015,
                code: crate::button_code::ButtonCode::default(),
                last: 0.0,
            },
            ground: Ground {
                side: Vec3::Z.cross(heading).normalize_or(Vec3::Y),
                fwd: heading.normalize_or(Vec3::X),
                surface: 0,
                location: 0,
                section: ssx3_formats::world::sections::DEBUG_TRACK,
                flags: 0,
                patch: None,
                point: pos,
                vel: Vec3::ZERO,
                prev_normal: Vec3::Z,
                probe_lateral: 0.0,
                board_normal: Vec3::Z,
                board_normal_set: false,
            },
            ground_mode: GroundMode {
                held_on: false,
                drop: 0.0,
                // `ground_new`: `+0x14` 0.
                left_ground: 0,
                touched: 0,
                chatter: 0.0,
                raise: 0.0,
                spring: [0.425, 2.128_546],
                height: 0.0,
                post: false,
            },
            air: AirState {
                drawn: [0.0; 2],
                posed: false,
                press: 0,
                drawn_share: 0.0,
                exit_share: 0.0,
                post: false,
                exited: false,
                spinning: false,
                from_arc: false,
            },
            landing: Landing {
                at: None,
                predicted: None,
                predictor: Predictor::default(),
            },
            rails: Rails {
                post: None,
                normal: Vec3::Z,
                stuck: (Vec3::ZERO, 0.0),
                off: None,
                grind_kept: 0,
            },
            fall: Fall {
                attacks: false,
                falling: false,
                wait: 0,
                grab: (false, None),
                lead: None,
            },
            tumble_mode: TumbleMode {
                stop: false,
                post: None,
                air: false,
            },
            crash_start: CrashStart {
                pending: None,
                root: None,
                last_frame: None,
            },
            anim: Anims {
                left_in_state: false,
                skate: None,
                flourish: None,
                landing_clip: None,
                landing_id: None,
                landing_anim: None,
                rail_block: false,
                gate_out: false,
                gate_rock: 0.0,
                uber_grind: false,
                rail_spin: false,
                catch_anim: None,
                wobble: None,
                wobble_end: false,
                rate: 1.0,
                roots: Vec::new(),
                held: glam::Quat::IDENTITY,
                turning: None,
                grabbing: false,
            },
            posed: Posed {
                body: None,
                hips: None,
                tree: None,
                tree_at: Vec3::ZERO,
                hips_at: None,
                child_at: None,
                bone_at: None,
                hips_pivot: Vec3::ZERO,
                at: Vec3::ZERO,
                board_rot: None,
                model_rot: None,
                drawn_up: None,
                model_at: None,
                bones: None,
                ik_weight: 1.0,
                bone: None,
            },
            contacts: Contacts {
                bounds: crate::collide::rider_bounds(pos, Vec3::Z.cross(heading).normalize_or(Vec3::Y), heading.normalize_or(Vec3::X), Vec3::Z),
                near: crate::collide::NearSet::default(),
                segment_cache: crate::collide::PatchCache::default(),
                body_cache: crate::collide::PatchCache::default(),
                last_wall: Vec3::ZERO,
                wall_count: 0.0,
                object_count: 0.0,
                hit_instances: Vec::new(),
            },
            ai: AiFacing {
                near_path: false,
                hit_by: None,
                line_dir: None,
                line_angle: None,
            },
            states: StateFlags {
                reset_input_entry: false,
                checked_airborne: false,
                ollie_out: false,
                press_entered: false,
                attacking: false,
                riding_state: false,
                fall_state: false,
                jump_held: false,
                crouch_air: false,
                before_physics: (Vec3::X, Vec3::Z, Vec3::ZERO, None),
                caught_now: false,
                caught_from: None,
                crouch_entered: false,
                snow_last: false,
                ride_first: false,
                jump_latch: 0,
                rail_crouch: false,
                rail_handing_over: false,
                jump_handed: false,
                got_up: false,
            },
            outbox: Outbox {
                ollies: 0,
                puffs: Vec::new(),
                pushes: Vec::new(),
            },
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
            Mode::Tumble => !self.tumble_mode.air,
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

    /// The stance flag (`Rider+0x320`): goofy and not switch, or regular and
    /// switch. It mirrors the clips, turns the model round on the board, and
    /// mirrors the side of the spins and leans the anims read.
    pub fn stance(&self) -> bool {
        self.goofy != self.switch
    }

    /// `Rider+0x330`, the board press: the press state's end, or outside it
    /// the one the air state left ([`AirState::press`]); 0 none, 1 the
    /// nose, 2 the tail.
    pub fn press_side(&self) -> u8 {
        if self.press != 0 { self.press } else { self.air.press }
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
        self.ground.fwd = g;
        self.ground.side = Vec3::new(sub(mul(n.y, g.z), mul(g.y, n.z)), sub(mul(n.z, g.x), mul(g.z, n.x)), sub(mul(n.x, g.y), mul(g.x, n.y)));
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
        self.ground.side = -self.ground.side;
        self.ground.fwd = -self.ground.fwd;
        self.switch = !self.switch;
        // `rider_switch_stance` (`0x115168`) negates the values and aims,
        // not the rates, of the lean, the anim lean, the pitch, the brake
        // and the press's pivot (the press's own, [`crate::press`]).
        self.smooth.lean.value = -self.smooth.lean.value;
        self.smooth.lean.target = -self.smooth.lean.target;
        self.smooth.lean.anim = -self.smooth.lean.anim;
        self.smooth.lean.anim_target = -self.smooth.lean.anim_target;
        self.smooth.pitch.value = -self.smooth.pitch.value;
        self.smooth.pitch.target = -self.smooth.pitch.target;
        self.smooth.brake.value = -self.smooth.brake.value;
        self.smooth.brake.target = -self.smooth.brake.target;
    }

    /// The rider's box (`rider_bounds`, `0x11E150`) about its root with its
    /// frame's side, forward and up as they stand, as each post-step takes
    /// it ([`Board::air_post_step`], [`Board::ground_post_step`]).
    pub fn mark_bounds(&mut self) {
        let forward = self.frame_forward();
        self.contacts.bounds = crate::collide::rider_bounds(self.pos, forward.cross(self.up), forward, self.up);
    }

    /// Gathers the rider's near set in its box (`world_collect_near`,
    /// `0x332880`, on `Rider+0x860` with `+0x400`).
    pub fn gather_near(&mut self, world: &CollisionWorld) {
        world.gather_near(self.contacts.bounds.0, self.contacts.bounds.1, &mut self.contacts.near);
    }

    /// The near set's part of the tick's begin (`rider_tick_begin`,
    /// `0x120F20`): gathered again in the box the last post-step left when
    /// the tick (`game_tick`) and the rider's index agree modulo 3, or when
    /// an object has left the octree since it was gathered. (The game also
    /// gathers it every tick while the mission recorder records or plays,
    /// `playback_is_recording` `0x1448A8`, which never happens in retail.)
    pub fn tick_begin(&mut self, world: &CollisionWorld, tick: i64) {
        if tick.rem_euclid(3) == i64::from(self.index % 3) || self.contacts.near.gathered_at != world.removals() {
            self.gather_near(world);
        }
    }

    /// The end of the ground's post-step (`ground_post_step`, `0x13F178`),
    /// after the step and the contacts with objects and riders: the speed
    /// held to the cap again (the step's own hold comes before its forces).
    pub fn post_step(&mut self) {
        self.tumble_stop();
        if self.rails.post.is_some() {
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
        if self.ground_mode.post {
            use crate::fpu::{fdiv, scale3, vlen};
            let speed = vlen(self.vel);
            if self.boosts.cap < speed {
                self.vel = scale3(self.vel, fdiv(self.boosts.cap, speed));
            }
        }
    }

    /// A whole step for callers that pose nothing between (the tests,
    /// the tools): the physics, then at once the air's post-step, which the
    /// race runs after the tick's pose ([`Board::step_physics`],
    /// [`Board::air_post_step`]).
    pub fn step(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        self.outbox.puffs.clear();
        self.tick_begin(world, i64::from(self.ticks));
        let caught = self.state_catch(world, input);
        let mut ev = self.step_physics(input, world, t, dt);
        ev.take_catch(&caught);
        self.air_post_step(world, t, dt, &mut ev);
        self.ground_post_step(world, t, &mut ev);
        // The rail's post-step's body and its end (no instances here).
        if self.rails.post.is_some() {
            if let Some(hit) = self.rail_body_collide(world) {
                ev.keep_wall(&hit);
            }
            self.post_step();
        }
        self.tumble_stop();
        ev
    }

    /// The step's state and physics, up to the physics mode's post-step
    /// ([`Board::air_post_step`]): while crashed, the crash state and the
    /// tumble; otherwise riding. `WipeoutRecover` ([`Input::recover`]) is
    /// the recover button while down.
    pub fn step_physics(&mut self, input: &Input, world: &CollisionWorld, t: &Tuning, dt: f32) -> Events {
        // The `coyote-time` mod's bookkeeping (nothing without it).
        self.coyote_tidy();
        self.states.before_physics = (self.heading, self.normal, self.vel, self.landing.predicted);
        self.rails.post = None;
        // A flight off a stall's arc ends with the air (a touchdown, a
        // rail, a crash, a reset).
        if self.grounded || self.rail.is_some() || self.crash.is_some() || self.reset.is_some() {
            self.air.from_arc = false;
        }
        // The checks before the physics (`rider_tick_checks`, `0x1210B0`):
        // the last wall's normal, the wall count and the object count fade;
        // past 4.5 walls, back to the path (kind 2, as a crash lying still).
        // In the air (or tumbling in it), so too past 5 objects, or with a
        // landing found (or given up on) more than 45 s off.
        self.contacts.last_wall *= 0.98;
        self.contacts.wall_count *= 0.956;
        self.contacts.object_count *= 0.978_333_35;
        // The game's stuck reset follows the state step, each state's path
        // checking before its physics ([`Board::reset_if_stuck`]).
        let before = self.physics_mode();
        self.states.checked_airborne = !self.grounded;
        self.speed_cap_step(t);
        let ev = self.step_states(input, world, t, dt);
        self.smooth_press_stall();
        (self.states.caught_now, self.states.caught_from) = (false, None);
        (self.states.ollie_out, self.states.press_entered) = (false, false);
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
            self.ground_mode.left_ground = -1;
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
            let powder = matches!(self.ground.surface, 2 | 3) && self.press == 0;
            let rate = mul(dt, 3.0);
            if powder {
                let target = crate::fpu::curve(&surface::PITCH_POWDER.0, mul(vlen(self.vel), 0.036));
                self.smooth.pitch.aim(target, mul(fsub(self.smooth.pitch.value, target).abs(), rate));
            } else {
                self.smooth.pitch.aim(0.0, rate);
            }
            let pushing = self.gate.is_some_and(|g| g.respawn.is_some_and(|r| r.is_some()));
            let aligned = !powder && !self.landing_plays() && self.anim.flourish.is_none() && self.anim.skate.is_none() && !pushing;
            self.smooth.align.aim(if aligned { 1.0 } else { 0.0 }, rate);
            // Step 16, the chatter: w = min(speed × 0.00036, 1) × ((|lean| +
            // |brake|) + 0.1); the phase on by w × 2.65, less 6.283186
            // (`gp−0x6FB0`) once at or past it; the raise w × (`math_cos`
            // of the phase × 7.5).
            let w = mul(mul(vlen(self.vel), 0.000_36).min(1.0), fadd(fadd(self.smooth.lean.value.abs(), self.smooth.brake.value.abs()), 0.1));
            self.ground_mode.chatter = fadd(self.ground_mode.chatter, mul(w, 2.65));
            if 6.283_186 <= self.ground_mode.chatter {
                self.ground_mode.chatter = fsub(self.ground_mode.chatter, 6.283_186);
            }
            self.ground_mode.raise = mul(w, mul(crate::fpu::cos(self.ground_mode.chatter), 7.5));
        }
        if before == crate::board::Mode::Ground && after != crate::board::Mode::Ground {
            self.ground_mode.left_ground = if self.ground_mode.left_ground == -1 { self.ticks - 500 } else { self.ticks };
            // `ground_leave` (`0x13F410`): both at 0.050000004 a tick
            // (gp−0x6FA8).
            self.smooth.pitch.aim(0.0, 0.050_000_004);
            self.smooth.align.aim(0.0, 0.050_000_004);
        }
        // The push off the gate enters mode 0 in the state step, before
        // the step's ground physics, and pays there.
        let pushed = before == crate::board::Mode::Frozen && self.gate.is_some();
        if before != crate::board::Mode::Ground && after == crate::board::Mode::Ground && !pushed && ev.got_up.is_none() {
            self.ground_enter(self.ticks);
        }
        self.ticks += 1;
        self.boosts.last = self.boosts.boost;
        // The anims' time (after the physics), summed as the EE sums it: the
        // skate and the flourish end on the step their time reaches their
        // clip's length (`anim_track_advance`, kind 0: the skate's 71st, 70
        // steps falling just short), and go with the riding state.
        let riding = self.grounded && self.rail.is_none() && self.gate.is_none() && self.crash.is_none() && self.stall.is_none() && self.reset.is_none();
        // Their anims go at the controller's rate they started at, which
        // nothing changes on the snow (only the air state, a stall's start,
        // the finish's reaction and the gate set it).
        let step = crate::fpu::mul(self.anim.rate, dt);
        self.anim.skate = self.anim.skate.map(|s| crate::fpu::add(s, step)).filter(|&s| riding && s < SKATE_TIME);
        self.anim.flourish = self.anim.flourish.map(|(id, s)| (id, crate::fpu::add(s, step))).filter(|&(_, s)| riding && s < FLOURISH_TIME);
        // On rails, stalled and waiting at the gate the frame's
        // up is the normal; tumbling in the air the air's normal is the
        // frame (the root, which nothing but `air_orient` turns: the step
        // that leaves the ground keeps its frame, where the port had set
        // its up to the ground's normal, det-h's rider 1 at 6089), on the
        // ground the frame turns toward the ground's (`phys_tumble_ground`).
        // Pushed off the gate, the ground step's frame (`ride_ground_step`'s
        // turn and alignment).
        if self.crash.is_some() && !self.grounded {
            self.normal = self.up;
        } else if self.rail.is_some() || self.gate.is_some_and(|g| !g.out) || self.stall.is_some() {
            self.up = self.normal;
        }
        ev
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
            let reference = if air { self.posed.drawn_up.unwrap_or_else(|| crate::crash::Axes::drawn(self.heading, self.up, self.air.drawn[0], self.air.drawn[1], self.air.drawn_share).up) } else { self.normal };
            let spheres: [(Vec3, f32); crate::pose::COLLIDING] = std::array::from_fn(|k| (body[k], crate::pose::SPHERES[k].1));
            let bound = (spheres[0].0, crate::fpu::mul(crate::pose::BOUND, self.size()));
            if let Some(c) = world.near_body_contact(&self.contacts.near, &mut self.contacts.body_cache, &spheres, bound, reference, self.human) {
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
                        self.contacts.wall_count += 1.0 - n.dot(self.contacts.last_wall).max(0.0);
                        self.contacts.last_wall = n;
                    }
                    if air && !self.grounded {
                        self.landing.predictor = Predictor::start(self.pos, self.vel);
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

    /// The physics mode the post-step's contacts see: the rail's post-step
    /// (`0x13BFA8`) keeps mode 4 until its end, the tick the rider leaves
    /// the rail too, whose mode 1 (the port's [`Board::physics_mode`]
    /// already) comes after them.
    pub fn post_mode(&self) -> crate::board::Mode {
        use crate::board::Mode;
        match self.physics_mode() {
            Mode::Air if self.rails.post.is_some() => Mode::Rail,
            m => m,
        }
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
mod tests;
