//! [`Board`]'s fields grouped as the game lays them out: by the `Rider`
//! object's offsets (`docs/code/rider.md`) and by the state machine's mode
//! and state objects (`docs/code/physics.md`, `ai.md`, `crash.md`).

use super::*;

/// The smoothed values the port keeps (`Rider+0x1F0`…`+0x2D3`: 19 of them,
/// 12 bytes each, the value, its rate and its target, which
/// `rider_smooth_values` moves the value toward by at most the rate each
/// step; `docs/code/rider.md`): the lean `+0x1F0` (with the animation lean
/// `+0x1FC`), the pitch `+0x208`, the brake `+0x214`, the crouch `+0x220`,
/// the rail balance `+0x22C`, the grind blend `+0x238`, the rail reach
/// `+0x25C` and the ground alignment `+0x2BC`; the stall's balance `+0x244`
/// and tilt `+0x250`, the press's depth `+0x268`, hold `+0x274` and pivot
/// `+0x280`. (The bump absorption, `+0x2C8`, is the anims':
/// [`crate::anim::Anim::body`].)
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Smoothing {
    /// The rider's lean (`crate::lean`): the edge, the side grip and the turn follow it.
    pub lean: Lean,
    /// The crouch (`Rider+0x220`, 0–1): up while an ollie charges.
    pub crouch: Smoothed,
    /// The brake (`Rider+0x214`, −1 to 1): the stick pulled back, signed by
    /// the lean's side as it starts.
    pub brake: Smoothed,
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
    /// The rail reach (`Rider+0x25C`): how far the board reaches for a rail
    /// ([`Board::in_reach`]).
    pub reach: Smoothed,
    /// The handplant's balance (`Rider+0x244`, −1 to 1: the stick, at 5/s;
    /// it poses the held anim) and its tilt toward falling (`+0x250`, down
    /// at ±1) ([`crate::stall`]). The rider's, not the stall's: a stall
    /// starts from what the last one left, its leave (`0x132F98`) aiming
    /// the balance at 0 at 0.05 a tick.
    pub stall_balance: Smoothed,
    pub stall_tilt: Smoothed,
    /// The press's depth (`Rider+0x268`, 0–1; the in and out anims scrub
    /// by it), hold (`+0x274`, 0–1; the hold anims blend by it) and pivot
    /// (`+0x280`, −1 to 1, in half turns about the pressed end)
    /// ([`crate::press`]). The rider's too: a press starts from what the
    /// last one left, its leave (`state_press_leave`, `0x12FE98`) aiming
    /// the hold at 0 at 1/60 a tick and the depth at 0 at 1/30.
    pub press_depth: Smoothed,
    pub press_hold: Smoothed,
    pub press_pivot: Smoothed,
    /// Whether the last of these steps found a stall and a press state
    /// under way (for their leaves' aims, [`Board::smooth_press_stall`]),
    /// and whether the press state is the rider's now (the tricks keep it,
    /// `crate::trick::Tricks::press`: the race sets this before the step).
    pub stalling: bool,
    pub pressing: bool,
    pub in_press: bool,
}

/// The speed block (`Rider+0x2E4`–`+0x314`): the ground speed cap
/// `+0x2E4`, the boost pads' times `+0x2E8`, `+0x2EC`, the trick level
/// `+0x2F4`, the boost `+0x2FC`, and the button code's words `+0x308`–
/// `+0x314` with its object (`machine+0xD20`, [`crate::button_code`]).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Boosts {
    /// The ground speed cap (`Rider+0x2E4`, cm/s), moving toward its target.
    pub cap: f32,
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
    /// The boost as the last step left it (`Rider+0x2FC` at the tick's
    /// start, which the speed cap reads).
    pub(super) last: f32,
}

/// The ground under the board as the ground probe (`ground_probe`), the
/// touchdown (`air_touchdown`) and the tumble's probe last found it: the
/// patch flags `Rider+0x2D4`, the old ground normal `+0x380`, the normal the
/// board aligns to `+0x390`, the ground's forward and side `+0x3A0`,
/// `+0x3B0`, its velocity `+0x3D0`, its object and section `+0x430`,
/// `+0x434`, the surface `+0x438`, the point `+0x460`, the patch's (s, t)
/// `+0xAAC`. The ground normal itself (`+0x370`) is [`Board::normal`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Ground {
    /// The board's side in the ground's plane (`Rider+0x3B0`): the ground
    /// normal × the frame's forward made square to it, set by each ground
    /// probe once it has the normal, at a placement, and negated by a
    /// stance switch; held in the air. The lean moves the root along it
    /// (`rider_lean`: 45 × the scale × the lean), and the probe's point.
    pub side: Vec3,
    /// The board's forward in the ground's plane (`Rider+0x3A0`), set and
    /// negated with [`Ground::side`]. The ground step splits the
    /// velocity along these two and pushes along them (steps 3 and 4), not
    /// along the frame as it stands at the step's start (the up's turn,
    /// step 13, comes after the probe that set them).
    pub fwd: Vec3,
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
    pub flags: u16,
    /// The ground under the board when it is a terrain patch, as the ground
    /// probe, the touchdown (`air_touchdown`) or the tumble's
    /// (`Board::tumble_probe`) last found it: the
    /// patch's id and the hit's (u, v) on it (the
    /// game's ground instance `Rider+0x430` and (s, t) `+0xAAC`, `+0xAB0`,
    /// where the effects sample the ground colour); `None` on anything else
    /// or no ground.
    pub patch: Option<(u32, f32, f32)>,
    /// The ground point (`Rider+0x460`): the point of the hit the ground
    /// was last taken from, with its normal and surface (the probe's,
    /// `ground_probe`; the touchdown's, `air_touchdown`; the tumble's,
    /// `tumble_air_post` and `phys_tumble_ground`; the rail point,
    /// `rail_step`), or the rider's place (`rider_place`); it stays through
    /// the air. (`0x1242B0`, not read, sets it with the normal and surface
    /// too.) The effects ask the WorldPainter at its (x, y)
    /// (`rider_tick_effects` `0x1218D0`), and the trail lays its marks on
    /// the plane through it.
    pub point: Vec3,
    /// The ground's velocity (`Rider+0x3D0`): the hit's object's motion
    /// (its `+0x154`, [`CollisionWorld::motion`]) where the ground was
    /// taken from (the probe, the touchdown, the tumble's probe; the rail
    /// step's rail), zero off any object, in the air (`ride_air_step`) and
    /// at a placing (`rider_place`). The ground step and the tumble's work
    /// in the velocity relative to it.
    pub vel: Vec3,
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
    /// The normal the board aligns to (`Rider+0x390`): the ground's as the
    /// board comes on to the snow (`ground_enter`), then eased toward it
    /// each ground post-step (half the ground normal added, normalised);
    /// the bump absorption's drop and the pose's board alignment read it.
    pub board_normal: Vec3,
    pub(super) board_normal_set: bool,
}

/// Physics mode 0, the ground's: its object's own words (`ground_new`,
/// `0x13C650`: `+0x00` the chatter's phase, `+0x04`/`+0x08` the spring's
/// lengths, `+0x10` the step it came on to the ground, `+0x14` the step it
/// left), the rider's words its steps own (the raise `Rider+0x31C`, the
/// height `+0x454`), and the port's hand-overs between the ground step and
/// its post-step.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GroundMode {
    /// The probe found the ground higher than P[4] with `+0x308` 0: the
    /// ground step ends there, on the ground.
    pub(super) held_on: bool,
    /// The board's chatter (ground step 16): its phase (the ground object's
    /// `+0x00`, cleared by `ground_enter`) and the raise it gives
    /// (`Rider+0x31C`, cm), which the pose moves the board root by along
    /// the ground normal, times the alignment weight, while it's positive.
    pub chatter: f32,
    pub raise: f32,
    /// The spring's two lengths (`machine+0x04`, `+0x08`) and the board's
    /// height above the ground (`Rider+0x454`; negative pressed in).
    pub spring: [f32; 2],
    pub height: f32,
    /// The step's physics ran on the ground (mode 0), so its post-step
    /// collides the body ([`Board::ground_post_step`]) and holds the speed
    /// to the cap ([`Board::post_step`]).
    pub(super) post: bool,
    /// How far the root moved against the board's normal in this step's
    /// integration on the ground (cm; `ride_ground_step` step 8, which the
    /// body's bump absorption reads, [`crate::anim::Anim::body`]); 0 off it.
    pub drop: f32,
    /// The step ([`Board::ticks`]) the board last left the ground (physics
    /// mode 0; `ground_leave`, `0x13F410`, the object's `+0x14`; −1 after a
    /// fall, `rider_ollie(−1)`). Coming back to the ground costs speed by
    /// how long it was away ([`Board::step`]); a leave step ahead of the
    /// count, as the game's restart leaves it, counts as just now.
    pub left_ground: i32,
    /// The step the board last came on to the ground (physics mode 0,
    /// `ground_enter`, the machine's `+0x10`; a rail's catch doesn't
    /// count): the ollie keeps less of its speed within 0.81 s of it.
    pub touched: i32,
}

/// The air state (5, its object at `machine+0x230`) and the air physics
/// (mode 1, `air_enter`'s `+0x00`): the rotation the tricks draw and its
/// share, the spin adjustment past 5° (`machine+0x258`), `Rider+0x330` as
/// the air state sets it, and the port's hand-overs to the air's post-step.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AirState {
    /// The rotation the tricks draw (spin, flip; set by `Tricks` each step):
    /// the board's axes in the air.
    pub drawn: [f32; 2],
    /// In the air state (5) at the pose: `rider_pose` turns the root by
    /// the drawn rotation (`air_apply_rotation`) even when it is none.
    pub posed: bool,
    /// `Rider+0x330` outside the press state: the air state sets it each
    /// tick from `BoardPress` ([`crate::air::press_side`]); it stays through
    /// the states that don't touch it (the fall, a stall) until a press
    /// state's start takes it over, a crash or `rider_place` clears it. A
    /// touchdown or a rail caught with it lands into the press.
    pub press: u8,
    /// The air's post-step is due ([`Board::air_post_step`]).
    pub post: bool,
    /// The touchdown left the air state this post-step (`air_touchdown`
    /// moves state 5 on to 0xD, `0x139D70`), so a crash it begins leaves
    /// 0xD, which has no exit, not the air's again.
    pub exited: bool,
    /// The air state's spin adjustment is past 5° (`machine+0x258`; set by
    /// `Tricks`): the turn toward the landing leaves the forward alone.
    pub spinning: bool,
    /// The flight left a stall's arc (`air_enter`'s `+0x00`, the old mode 5):
    /// the turn toward the landing turns the forward too.
    pub from_arc: bool,
    /// The drawn flip's axis's share of the forward ([`crate::air::Rotation::share`]).
    pub drawn_share: f32,
    /// The share as the air state's exit applies the rotation, eased once
    /// more (`air_apply_rotation` eases it each call).
    pub exit_share: f32,
}

/// The landing predictor (the AirPredictor at `Rider+0x788`) and the
/// landing it found, as the states and the air step read it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Landing {
    /// In the air, the air time at which the flight predicted at the takeoff
    /// comes down ([`Board::predict_landing`]).
    pub at: Option<f32>,
    /// The predicted landing's normal, direction and surface
    /// ([`Board::predict`]).
    pub predicted: Option<(Vec3, Vec3, u16)>,
    /// The landing predictor ([`Predictor`]).
    pub predictor: Predictor,
}

/// The rail physics (mode 4) beyond the grind ([`Board::rail`]): the rail
/// step's direction (`machine+0xB0`) for its post-step, the ground normal on
/// a rail (`Rider+0x370`), the stuck root and its time (the machine's
/// `+0x30`, `+0x40`), the grind state's wait off the rail (`0x132770`) and
/// the grind stance kept off it (`Rider+0x328`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rails {
    /// This tick's physics was the rail step's (mode 4), with the rail
    /// step's direction (`machine+0xB0`): the post-step's instance contact
    /// (`rail_post_step`, `0x13BFA8`) takes its hit's normal along it.
    pub post: Option<Vec3>,
    /// The ground normal on a rail (`Rider+0x370`): the rail's up
    /// (`rail_up`, untilted) as the rail step last set it in reach, from
    /// the board's [`Board::normal`] at the catch; the rail's body collision
    /// takes its walls square to it ([`Board::rail_body_collide`]).
    pub normal: Vec3,
    /// The rail step's root kept at its last body hit and the time it has
    /// stuck there (the machine's `+0x30`, `+0x40`; `rail_mode_enter`
    /// keeps the root and zeroes the time).
    pub stuck: (Vec3, f32),
    /// Let go by the rail step in the air, still in the grind state
    /// (`0x132770`'s wait): the grind stance (`+0x328`), and the rail spin's
    /// anim and time if one plays on (`Tricks` steps it and takes the exit).
    pub off: Option<(u8, Option<(u16, f32)>)>,
    /// The grind stance kept off the rail (`Rider+0x328`), until the
    /// takeoff, the rail's way off or the touchdown clears it: the crouch's
    /// and the takeoff's anims take their column by it ([`Board::grind_stance`]).
    pub grind_kept: u8,
}

/// The fall state (4, `state_fall` `0x12F730`, its object at
/// `machine+0x210`): `+0x00`/`+0x04` the lead, `+0x08` the attack flag,
/// `+0x0C`/`+0x10` the grab capture; with whether the rider is in it and the
/// steps until its own step.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fall {
    /// The fall's attack flag (`state_fall`'s `+0x08`): set on its entry,
    /// kept while either attack button stays held.
    pub attacks: bool,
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
    pub wait: u8,
    /// The fall's grab capture (`state_fall`'s `+0x0C`, `+0x10`): pending,
    /// and the grab combination taken at its first step; while pending the
    /// fall doesn't end (`Tricks::state_input` keeps it).
    pub grab: (bool, Option<i8>),
    /// The fall's lead (`state_fall`'s `+0x00`, `+0x04`): the direction and
    /// size of (lean, crouch) at its entry, which the stick must keep to
    /// lead them; none once it hasn't (`+0x04` −1).
    pub lead: Option<(f32, f32)>,
}

/// The tumble (physics mode 2, its object built by `tumble_new`,
/// `0x136980`): its `+0x00` (in the air), and the port's hand-overs to its
/// post-step.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TumbleMode {
    /// The tumble's ground post-step ran this tick: its stop under 50 cm/s
    /// waits for the contacts ([`Board::post_step`]).
    pub(super) stop: bool,
    /// The tumble object's "in the air" (its `+0x00`), kept between
    /// crashes, which a board's launch reads before the next tumble's
    /// entry sets it.
    pub air: bool,
    /// The tumble's post-step is due, with the step's time
    /// ([`Board::air_post_step`]).
    pub post: Option<f32>,
}

/// A crash's start (`rider_crash`, `0x10EB30`) as the port spreads it over
/// the tick: the frame's move still to come and what it reads. The crash
/// state itself (state 8, its object at `machine+0x2C0`) is
/// [`Board::crash`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CrashStart {
    /// A crash started whose frame move ([`Board::move_for_crash`]) is
    /// still to come, with the grind stance as the crash found it (the
    /// model's turn across a rail, which the last pose had in its roots),
    /// and the model's frame as the last pose had it.
    pub pending: Option<u8>,
    /// The root (`+0x110`, `+0x120`) as `rider_crash` leaves it before the
    /// move: the lean baked in (`rider_lean`) and normalised
    /// (`rider_sync_frame`), taken while the lean still stands.
    pub root: Option<(Vec3, Vec4)>,
    pub last_frame: Option<crate::pose::Frame>,
}

/// The anim controller's values the states read and set (`RiderAnim`,
/// `Rider+0x784`): its rate (`+0x1C`), the changes to its roots, the anims
/// the board times itself (the skate, the flourish, the turn round, the
/// wobble, the catch, the landing) and the flags the tricks set on what
/// plays.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Anims {
    /// Mode 0 left in this tick's state step (an ollie, a rail caught from
    /// the ground): `ground_leave` (`0x13F410`) aims the bump absorption at
    /// 0 before the tick's smoothing, so the pose reads it moved that way
    /// ([`crate::anim::Anim::absorb_left`]). Taken by the race before the
    /// pose.
    pub left_in_state: bool,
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
    /// A grab's anim forbids catching a rail (set by `Tricks`).
    pub rail_block: bool,
    /// The push off from the gate ended this tick (`gate_push_off`,
    /// `0x12C408`: the rock at 1): it starts anim 6 (the fast tuck's lean
    /// blend) in its state step; the riding state picks from the next.
    pub gate_out: bool,
    /// The gate's rock as its state last left it (the state's `+0x10`,
    /// `machine+0x2A0`): anim 0 fading out after the gate is still posed at
    /// it (update kind 8, `anim_kind_gate_rock`, `0x1045D8`).
    pub gate_rock: f32,
    /// In an Uber grind (state 0xC, `crate::trick`): a rail caught takes
    /// grind stance 3 and the rider keeps facing as it did
    /// (`rider_catch_rail` faces the rider only from states 0, 4, 5, 0xB).
    pub uber_grind: bool,
    /// A rail spin's anim plays (category 14, set by `Tricks`): the grind
    /// state leaves the grind blend's aim be.
    pub rail_spin: bool,
    /// The catch anim (0x44–0x46) a rail caught from the air started
    /// (`rider_catch_rail`, `anim_start_clip`): its time, at the anim
    /// controller's rate when it started ([`Anims::rate`]); gone once
    /// it plays out (end behaviour 6: the grind anim), or once another anim
    /// takes layer 2 ([`Board::catch_advance`]).
    pub catch_anim: Option<(f32, f32)>,
    /// A wobble after a knock (state 3): its anim and seconds into it.
    pub wobble: Option<(u16, f32)>,
    /// The wobble's anim at its end (the instance's `+0xC0`, which the anim
    /// update sets as an advance reaches the clip's length,
    /// `anim_track_at_end`; a new instance starts without it, even one
    /// revived at its end): what `state_wobble` reads (`anim_layer_at_end`).
    pub wobble_end: bool,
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
    /// Turning round after riding switch (anim 0x15, clip 63, played once
    /// from the switch: `state_ride_input`, `state_crouch_input`): its time.
    pub turning: Option<f32>,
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
    pub rate: f32,
    /// The changes the state steps made to the anim controller's roots
    /// this tick, for the pose to take in order (`rail_face`'s quarter, the
    /// way back off the rail: [`crate::anim::RootOp`]).
    pub roots: Vec<crate::anim::RootOp>,
    /// The turns the roots hold as the tick's pose left them
    /// ([`crate::anim::Clips::held`]), for the drawing between ticks.
    #[serde(default)]
    pub held: glam::Quat,
    /// A grab's anim plays (categories 0x12–0x14; set by `Tricks`): no
    /// stall from the air.
    pub grabbing: bool,
}

/// What the last pose left (`rider_pose`, [`crate::pose`]) for the next
/// tick's physics: the body's sphere tree (`RiderSphereTree`,
/// `Rider+0xAA0`), the hips (`+0x89C`) and the board's bones
/// (`+0x8A0`, `+0x8A4`), the drawn rider's matrix and place (`+0x160`–
/// `+0x190`), the leg IK's weight (`+0x318`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Posed {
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
    /// Where the board was as the pose was made ([`Board::follow_pose`]).
    pub at: Vec3,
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
    pub bones: Option<crate::pose::Bones>,
    /// The leg IK's weight (`Rider+0x318`, `rider_ik_weight`, in the tick's
    /// checks): to 0 at 0.05 a tick while layer 2 plays a category
    /// 0x14–0x1A anim (the Ubers, the Uber grind, the crashes without the
    /// board), else to 1; at 0 the pose holds no foot to the board.
    pub ik_weight: f32,
    /// `board_rootg` in the rider's model frame (cm, × the model's scale:
    /// X side, Y forward, Z up) as the last pose put it (`crate::anim`; set
    /// by the race after each step), which the air touchdown tests; none
    /// without the anims, when the root stands in for it.
    pub bone: Option<Vec3>,
    /// Where the last pose put the board root in the world, and the drawn
    /// rider's up then (`Rider+0x180`), which the air's touchdown meets the
    /// ground with ([`Board::pose_bone`]).
    pub(super) bone_at: Option<(Vec3, Vec3)>,
    /// The hips' place in the model (× its scale), from the last pose: the
    /// point the air's drawn rotation turns the frame about.
    pub hips_pivot: Vec3,
}

/// The rider's contacts with the world: the last wall's normal and the wall
/// and object counts (`Rider+0x3E0`, `+0x3F0`, `+0x3F4`), its box
/// (`+0x400`, `+0x410`), the instances its last instance contact hit
/// (`+0x5B8`), its near set (`+0x860`) and patch caches (`+0x864`,
/// `+0x868`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Contacts {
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
    /// The last wall's normal (`Rider+0x3E0`, fading by 0.98 a tick) and
    /// the wall count (`+0x3F0`, by 0.956): each wall hit adds
    /// 1 − max(0, n · the last normal), and past 4.5 the rider goes back to
    /// its path, the player too (`rider_tick_checks`, `docs/code/main.md`;
    /// `rider_hit_wall`, `docs/code/crash.md`).
    pub last_wall: Vec3,
    pub wall_count: f32,
    /// The object count (`Rider+0x3F4`, fading by 0.97833 a tick): pushed
    /// out of an object in the air below 833.3 cm/s adds (2.5 − up · n) ×
    /// max(n.z, 0.2) (`rider_instance_push`, [`crate::object`]); past 5 in
    /// the air the rider goes back to its path.
    pub object_count: f32,
    /// The instances the last instance contact's query hit (`Rider+0x5B8`,
    /// written by `rider_instance_contact` `0x105398`): what the rider's
    /// interface `+0x1C` answers "touching" for (a Boost's riders, native
    /// 65).
    pub hit_instances: Vec<ssx3_formats::world::model::ObjectId>,
}

/// What the AI and the race line hand the rider, and the AI reads of it:
/// the rider who last hit it (`Rider+0xF8`), near its path (`+0x4C8`,
/// `+0x498`), the race line's direction (`+0x4CC`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AiFacing {
    /// The rider who last hit this one (`Rider+0xF8`).
    pub hit_by: Option<usize>,
    /// An AI rider within 50 cm of its path and of its height (`Rider+0x4C8`,
    /// `+0x498`): the ground step's body collision passes it by
    /// (`ground_body_collide`).
    pub near_path: bool,
    /// The race line's direction here (`Rider+0x4CC`, an angle in the game),
    /// which the skating push needs; set by the race each step.
    pub line_dir: Option<Vec3>,
    /// The same as the game holds it (`+0x4CC`): the angle of the step from
    /// the nearest point on the path to the target, as
    /// `rider_ai_path_update` takes it (`0x11273C`); the push reads it.
    pub line_angle: Option<f32>,
}

/// The state machine's hand-overs (`machine+0xDE4` the state): between its
/// states' steps and the physics, within a tick and from one to the next.
/// Mostly the port's own, where the game's order of calls lets a state
/// return early or hand over; `Rider+0x360` among them.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StateFlags {
    /// The press state's step (run before this one, `Tricks::press_input`)
    /// asks for the ollie out (`press_ollie`: `rider_ollie` with a full
    /// crouch, in the state step), or started a press from the riding state
    /// (`rider_board_press` ends `state_ride_input` before its aims, so the
    /// lean, crouch and brake move on toward their last aims; on a rail the
    /// grind state's balance came first, at its full reach).
    pub ollie_out: bool,
    pub press_entered: bool,
    /// This step's `rider_attack` found a punch or block playing (its
    /// return): the riding state then holds the stick within ±0.5, the
    /// fall does nothing more that step.
    pub attacking: bool,
    /// In the riding state, and in the fall, as of the last check
    /// ([`Board::leave_riding`]).
    pub riding_state: bool,
    pub fall_state: bool,
    /// An input state entered reset this tick and returned before state 9
    /// could run its own progress step.
    pub(super) reset_input_entry: bool,
    /// Off the ground as the tick's checks found the rider (after the
    /// state step, before the physics), for the meter's tick in them
    /// ([`crate::trick::Tricks::meter_tick`]).
    pub checked_airborne: bool,
    /// The jump as the last step held it.
    pub(crate) jump_held: bool,
    /// The last step was the riding or crouching state's on the snow, and
    /// this one is the riding state's first (`Rider+0x360` still 0: a jump
    /// held from before starts the crouch, `rider_rail_jump`).
    pub(super) snow_last: bool,
    pub(super) ride_first: bool,
    /// `Rider+0x360` for the press (1) and grind (7) states: the state
    /// whose step last called `rider_rail_jump` without handing over (it
    /// sets the word to 1), 0 for neither. Each state's entry clears the
    /// word, so a rider seen in another state since has it 0 again.
    pub(super) jump_latch: u8,
    /// The last step on a rail was the crouch's (state 2): the jump held
    /// there, after the step that handed over to it.
    pub(super) rail_crouch: bool,
    /// This step on a rail hands over to the crouch (the grind's or the
    /// press's `rider_rail_jump`, which returns before the state's aims):
    /// the crouch isn't aimed, only moved on toward its last aim.
    pub(super) rail_handing_over: bool,
    /// This step's `rider_rail_jump` (the riding, press or grind state's,
    /// [`Board::rider_rail_jump`]) hands over to the crouch: the state
    /// step returns there, before its reaction and glances.
    pub(crate) jump_handed: bool,
    /// This step the crash state got up on the ground (`crash_phase_get_up`:
    /// state 0 and physics mode 0 set from the crash's own step): the
    /// ground's physics runs, the riding state's step (its aims, the
    /// ollie, the turn round, the skate) only from the next.
    pub(super) got_up: bool,
    /// Off the ground still crouching for a jump (state 2 in physics mode
    /// 1): leaving the ground with the jump held doesn't end the crouch
    /// state, which charges on in the air and, let go, takes off into the
    /// air state with its prewind but no kick (`state_crouch_input` calls
    /// `rider_ollie` only when not already in the air).
    pub crouch_air: bool,
    /// The frame (heading, normal), the velocity and the predicted landing
    /// before this step's physics, which the game's state step reads (it
    /// runs before the physics, the drawn rider being the last pose's),
    /// where the port's tricks step after it: the wall turn's check.
    pub before_physics: (Vec3, Vec3, Vec3, Option<(Vec3, Vec3, u16)>),
    /// A rail caught at this tick's state step's start
    /// ([`Board::state_catch`]): the rest of the state step is skipped (the
    /// tricks' air state, the rail's balance aim), and the speed cap, set
    /// at the tick's start, is the air's. Cleared after the step.
    pub caught_now: bool,
    /// The physics mode a rail caught at this tick's state step's start was
    /// caught from, the one the tick began in (the speed cap's, set by
    /// `rider_tick_begin` before the state step). Cleared after the step.
    pub caught_from: Option<crate::board::Mode>,
    /// The crouch entered this tick (the riding or grind state's jump,
    /// `rider_rail_jump`): its anim starts in the state step.
    pub crouch_entered: bool,
}

/// What a tick asks of the world outside the rider, for the race to take:
/// the world scripts' ollie events, the objects told, the spray's puffs.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Outbox {
    /// `rider_ollie`'s calls not yet taken (each posts the world scripts'
    /// ollie event, `wscript_post_ollie`; the race takes them in the step,
    /// `ssx3_race::race::RaceEvents::scripts`).
    pub ollies: u8,
    /// What this tick told world objects (their vtable's `+0x15C`): the
    /// catch, a rail's weight, a post's and the lost board's hits, for the
    /// scripts to take (`ssx3_race::scripted::Scripts::push_objects`); the
    /// race clears them each tick.
    pub pushes: Vec<crate::object::ObjectPush>,
    /// The snow puffs the rider's code asked of its spray this tick, in
    /// order ([`PuffAsk`]); the race empties them as each tick starts.
    pub puffs: Vec<PuffAsk>,
}
