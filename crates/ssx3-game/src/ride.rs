//! `--ride <location>`: a race on that location's course. You and five AI
//! riders start from the grid after a countdown; `ssx3-ride` steps everyone at
//! 60 Hz, with a chase camera and your place, time and speed on screen.
//!
//! Keys: WASD are the left stick (A/D steer, W tucks, S brakes), the arrow keys the
//! D-pad, Space crouches and jumps, Shift boosts (it takes adrenaline, which
//! tricks give), F (Circle: East, A on a Pro Controller) held near a stall
//! spot ahead plants a handplant on it (`ssx3_ride::stall`), R back to the
//! line, T autopilot on/off, C chase/fly camera, V the game's Mid, Far or
//! Near chase camera (`ssx3_ride::camera`).
//! Tricks as in the original (`ssx3_ride::trick`): hold a D-pad direction while
//! crouching to prepare a spin (left/right) or a flip (up front, down back) and
//! keep it held in the air to turn on, or press one in the air; WASD (the
//! stick) adjusts the rotation; Q/1/E/3 are L1/L2/R1/R2 and grab (let go
//! before landing), and Shift in the air tweaks (an Uber with a full meter). On a gamepad the left stick steers
//! (forward tucks, back brakes), the D-pad does the same while cruising and
//! does tricks while crouching and in the air (the game's control map), South jumps, West
//! boosts and tweaks (Cross and Square on a PS2 pad, as the game's control map
//! `DATA/CONFIG/INPUT.MAP` has them), and the shoulder buttons grab. A Switch Pro
//! Controller on USB is read directly (`crate::procon`): B jumps, Y boosts. A gamepad
//! counts once it has been at rest (nothing held, stick centred) for half a
//! second, so a device sending garbage (one reported as a Switch Pro Controller
//! here held random buttons half the time) is ignored; `--no-pad` ignores them all.
//!
//! The riders play the game's own riding clips ([`clips`]), picked from the
//! board's state and crossfaded as the game does, and each grab's own anims
//! in the air, unless `--clip` names one.

use std::io::Write;

use bevy::prelude::*;
use ssx3_formats::world::{World, names::Names};
use ssx3_ride::camera;
use ssx3_ride::board::{Board, Input, Tuning};
use ssx3_ride::collide::{self, CollisionWorld};
use ssx3_ride::ai::Brain;
use ssx3_ride::air;
use ssx3_ride::race::Race;
use ssx3_ride::sim::{self, Sample};
use ssx3_ride::trick::{L1, L2, Landing, R1, R2, TrickInput, Tricks};
use ssx3_ride::reaction;

use crate::Args;
use crate::flycam::FlyCam;
use crate::rider::{BoardPose, Clips, Lean, Motion, Playing, Rider};

pub struct RidePlugin;

/// The game's riding animations: `(clip in basic.afl, blend time into it in s,
/// loops)`. Read from the game (`docs/formats/rider.md` §9): the anim id a
/// rider state plays was read from the animation controller in RAM snapshots
/// of each state, and resolved to a clip through the game's tables (anim id →
/// variant records at `0x449560` → clip key table at `[gp+0xDA4] + 0x1030`);
/// blend times from the anim records at `0x446590` (+0x10). Whether a clip
/// loops isn't decoded: riding and carving loop, the crouch and the air hold.
pub mod clips {
    use crate::rider::Motion;

    /// Anim 5, riding, with its default crossfade (s). It is the game's update
    /// kind 4, a lean blend of five clips (`docs/code/anim.md`): 35 straight,
    /// 36 and 37 leaning left (back on the heel edge in a regular stance), 38
    /// and 39 leaning right (over the toes). The five are the anim's indices
    /// 9, 8, 5, 6, 7 through the game's index → clip table in memory.
    pub const RIDE: (Motion, f32) = (Motion::Lean([37, 36, 35, 38, 39]), 0.23);
    /// Anim 245: crouching, charging an ollie (41 frames, update kind 2: looping).
    pub const CROUCH: (Motion, f32) = (Motion::Clip { clip: 73, looping: true }, 0.23);
    /// The tuck (`state_ride_input`, when the crouch passes (1 − |lean|)/2):
    /// anim 8 while boosting, anim 6 from 60 km/h off powder, else anim 7.
    pub const TUCK_BOOST: (Motion, f32) = (Motion::Lean([50, 49, 48, 51, 52]), 0.23);
    pub const TUCK_FAST: (Motion, f32) = (Motion::Lean([42, 41, 40, 43, 44]), 0.23);
    pub const TUCK: (Motion, f32) = (Motion::Lean3([46, 45, 47]), 0.23);
    /// Anim 0x16: skating, riding slowly and steering hard.
    pub const SKATE: (Motion, f32) = (Motion::Clip { clip: 64, looping: true }, 0.23);
    /// Anim 0xB: braking, update kind 6 (clips 66, 65, 68 by the brake).
    pub const BRAKE: (Motion, f32) = (Motion::Brake([66, 65, 68]), 0.23);
    /// Anims 0xD and 0xC: stopping hard, by the brake's side (positive, negative).
    pub const STOP: [(Motion, f32); 2] = [(Motion::Clip { clip: 67, looping: false }, 0.4), (Motion::Clip { clip: 69, looping: false }, 0.4)];
    /// Anim 268: in the air (19 frames).
    pub const AIR: (Motion, f32) = (Motion::Clip { clip: 96, looping: false }, 0.1);
    /// Anims 0x10 and 0x11: the flourish while carving hard across a steep
    /// slope, by the lean's side (21 frames, played out, then riding: their
    /// end behaviour 4).
    pub const FLOURISH: [(Motion, f32); 2] = [(Motion::Clip { clip: 70, looping: false }, 0.1), (Motion::Clip { clip: 71, looping: false }, 0.1)];
}

/// Air shorter than this (s) keeps the ground clip: small bumps don't jump.
const AIR_CLIP_AFTER: f32 = 0.15;

/// What the riding state's choice of anim reads (`state_ride_input`).
#[derive(Clone, Copy, Default)]
pub struct RideState {
    pub air: bool,
    /// Charging an ollie.
    pub charging: bool,
    pub skating: bool,
    /// The brake, signed by the lean's side.
    pub brake: f32,
    /// The crouch (`Rider+0x220`), the lean, boosting, on powder.
    pub crouch: f32,
    pub lean: f32,
    pub boosting: bool,
    pub powder: bool,
    /// cm/s.
    pub speed: f32,
    /// The animation's lean (`Rider+0x1FC`, negated with the stance flag),
    /// how steep the board's side lies (|z| of `+0x3B0`), and a coin toss
    /// for the flourish.
    pub anim_lean: f32,
    pub cross_slope: f32,
    pub coin: bool,
    /// The landing's clip and the seconds since the touchdown.
    pub landing: Option<(usize, f32)>,
}

/// The motion for a rider's state: the air, the crouch while charging an
/// ollie, braking (a hard stop when slow, with some hysteresis while
/// stopping), skating, otherwise riding (whose lean blend carves). As the
/// riding state chooses (`state_ride_input`); riding and the animation viewer
/// both use it. `current` is what plays now.
pub fn pick_motion(s: RideState, current: &Playing) -> (Motion, f32) {
    if s.air {
        clips::AIR
    } else if let Some((clip, _)) = s.landing.filter(|&(c, t)| t < f32::from(if c == 151 { 25u8 } else { 30 }) / 30.0) {
        // The landing anim plays out (category 10, then riding: end 4).
        (Motion::Clip { clip, looping: false }, 0.1)
    } else if s.charging {
        clips::CROUCH
    } else if s.brake != 0.0 {
        let stopping = current.blend.is_none() && clips::STOP.iter().any(|(m, _)| m.pair(&Lean::default()).0 == current.clip);
        let slow = if stopping { 972.222 } else { 694.444 };
        if s.speed <= slow && s.brake.abs() >= 0.8 {
            clips::STOP[usize::from(s.brake < 0.0)]
        } else {
            clips::BRAKE
        }
    } else if s.skating {
        clips::SKATE
    } else if current.blend.is_none() && current.driven.is_none() && matches!(current.clip, 70 | 71) && current.time < 20.0 / 30.0 {
        // A flourish plays out (the riding state leaves category 5 alone).
        (Motion::Clip { clip: current.clip, looping: false }, 0.1)
    } else if s.anim_lean.abs() > 0.6 && s.cross_slope > 0.7 && s.coin {
        clips::FLOURISH[usize::from(s.anim_lean < 0.0)]
    } else if (1.0 - s.lean.abs()) * 0.5 < s.crouch {
        if s.boosting {
            clips::TUCK_BOOST
        } else if s.speed >= 1666.67 && !s.powder {
            clips::TUCK_FAST
        } else {
            clips::TUCK
        }
    } else {
        clips::RIDE
    }
}

/// A name for the clips riding uses, for the viewer.
pub fn clip_name(clip: usize) -> Option<&'static str> {
    [
        (35, "riding"),
        (36, "leaning left"),
        (37, "leaning hard left"),
        (38, "leaning right"),
        (39, "leaning hard right"),
        (64, "skating"),
        (65, "braking"),
        (66, "braking, heel"),
        (67, "stopping"),
        (68, "braking, toe"),
        (69, "stopping"),
        (73, "crouch"),
        (96, "air"),
        (151, "landing"),
    ]
        .iter()
        .find(|(c, _)| *c == clip)
        .map(|(_, n)| *n)
}

/// Picks every rider's motion from its board ([`pick_motion`]) and hands it
/// the lean the race keeps (`ssx3_ride::lean`), the AI's as well as yours.
fn choose_clips(ride: Option<ResMut<Ride>>, mut riders: Query<(&RacerIndex, &mut Clips, Option<&mut Lean>)>, mut coin: Local<u64>) {
    let Some(mut ride) = ride else { return };
    for (index, mut c, lean) in &mut riders {
        let r = &ride.race.racers[index.0];
        let b = &r.board;
        let state = RideState {
            air: !b.grounded && b.air_time > AIR_CLIP_AFTER,
            charging: b.grounded && b.charge > 0.0,
            skating: b.skating,
            brake: b.brake.value,
            speed: b.speed(),
            crouch: b.crouch.value,
            lean: b.lean.value,
            boosting: b.boost > 0.0,
            powder: matches!(b.surface, 2 | 3),
            anim_lean: if b.stance() { -b.lean.anim } else { b.lean.anim },
            landing: b.landing_clip.filter(|_| b.grounded).map(|c| (c, b.ground_time)),
            cross_slope: b.normal.cross(b.heading).normalize_or_zero().z.abs(),
            coin: {
                *coin = coin.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                *coin >> 63 == 0
            },
        };
        // In the air the trick keeps the top layer's anim: a grab's
        // (`grab_state`), else the air state's (`state_air_input`). Crouching
        // with a prewind, the crouch's clip leans its way (`0x12EE30`).
        let crouch = air::crouch_clip(r.tricks.prewind.0, b.stance());
        // A board press (`ssx3_ride::press`): its anim on the top layer.
        let press = r.tricks.press.map(|p| p.clip());
        // At the gate (state 6): anim 0 (clip 32, 35 frames) posed at the
        // rock; after a reset anim 1 (clip 33, looping) until the stick goes
        // forward, then anim 2 (clip 34), the push off.
        if let Some(g) = b.gate {
            match g.respawn {
                Some(Some(t)) => c.drive(0x9_0022, 34, t, None, 0.23),
                Some(None) => c.drive(0x9_0021, 33, ride.race.clock.max(0.0) % (70.0 / 30.0), None, 0.23),
                None => c.drive(0x9_0020, 32, g.rock * 34.0 / 30.0, None, 0.23),
            }
        } else if let Some(s) = b.stall {
            // A stall (state 0xB): its anim by phase, the held one posed by
            // the balance (`ssx3_ride::stall`).
            let (id, clip, t) = s.anim();
            c.drive(0xA_0000 | (u32::from(id) << 9) | clip as u32, clip, t, None, 0.23);
        } else {
            match (r.tricks.anim, r.tricks.air_anim, b.crash, b.rail, press, r.tricks.uber_grind) {
                // Down: the crash state's anim (`ssx3_ride::crash`).
                (_, _, Some(cr), _, _, _) => c.drive(0x3_0000 | u32::from(cr.anim), cr.clip().clip, cr.time, None, cr.fade),
                (_, _, None, _, Some(ssx3_ride::press::PressClip::At(clip, t)), _) => c.drive(0x6_0000 | clip as u32, clip, t, None, 0.23),
                (_, _, None, _, Some(ssx3_ride::press::PressClip::Blend(clips, _)), _) => c.start(Motion::Hold(clips), 0.23),
                // On a rail (`state_grind`): from the air the catch anim (0x44,
                // 0x46, 0x45 by stance 1/2, 3, 4), then the grind anim's three
                // clips by its blend (0x12, 0x13, 0x14; update kind 5).
                // An Uber grind (state 0xC): its start, hold, held pose (by the
                // grind blend's sign, scrubbed by its size) and end.
                (_, _, None, Some(_), None, Some(u)) => {
                    let ssx3_ride::trick::UberGrindClips { start, hold, pose, end } = ssx3_ride::trick::UBER_GRINDS[u.which];
                    let k = usize::from(u.anim - (0xD5 + 8 * u.which as u16));
                    let (clip, t) = match k {
                        0..=3 => (start[k].0, u.anim_time),
                        4 => (hold.0, u.anim_time % (f32::from(hold.1 - 1) / 30.0)),
                        5 => {
                            let p = b.grind_lean.value;
                            let (clip, frames) = pose[usize::from(p < 0.0)];
                            (clip, p.abs().min(1.0) * f32::from(frames - 1) / 30.0)
                        }
                        _ => (end.0, u.anim_time),
                    };
                    c.drive(0x7_0000 | clip as u32, clip, t, None, 0.23);
                }
                (_, _, None, Some(g), None, None) => {
                    let (catch, grind) = match g.stance {
                        3 => (159, [215, 213, 214]),
                        4 => (158, [218, 216, 217]),
                        _ => (157, [212, 210, 211]),
                    };
                    if let Some((anim, t)) = r.tricks.rail.and_then(|p| p.anim) {
                        // A rail spin's anim (0x31–0x36, played out).
                        let clip = ssx3_ride::trick::rail_spin_clip(anim);
                        c.drive(0x5_0000 | clip as u32, clip, t, None, 0.23);
                    } else if g.from_air && g.time < ssx3_ride::board::CATCH_TIME {
                        c.drive(0x4_0000 | catch as u32, catch, g.time, None, 0.1);
                    } else {
                        c.start(Motion::Grind(grind), 0.23);
                    }
                }
                // A wobble after a knock (state 3; `rivals::wobble_clip`).
                _ if b.wobble.is_some() && b.crash.is_none() => {
                    let (anim, t) = b.wobble.unwrap_or_default();
                    let clip = ssx3_ride::rivals::wobble_clip(anim).0;
                    c.drive(0x8_0000 | clip as u32, clip, t, None, 0.1);
                }
                // Past the finish (state 10): turning round (anim 0x15, clip
                // 63), then standing (anim 4, clip 31) once stopped.
                _ if b.finish.is_some_and(|f| f.turning.is_some()) => {
                    let t = b.finish.and_then(|f| f.turning).unwrap_or(0.0);
                    c.drive(0xB_0015, 63, t, None, 0.23);
                }
                _ if b.finish.is_some_and(|f| f.phase >= 2) => {
                    let t = b.finish.map_or(0.0, |f| f.standing).min(14.0 / 30.0);
                    c.drive(0xB_0004, 31, t, None, 0.23);
                }
                // Falling off a lip (state 4, `state_fall`): anim 9, or 10
                // crouched past (1 − |lean|) / 2, the three-clip lean blends.
                _ if b.falling && !b.grounded => {
                    let clips = if b.crouch.value <= (1.0 - b.lean.value.abs()) * 0.5 { [55, 54, 56] } else { [55, 53, 56] };
                    c.start(Motion::Lean3(clips), 0.23);
                }
                (Some(grab), _, _, _, _, _) if !b.grounded => c.drive(0x1_0000 | grab.clip.clip as u32, grab.clip.clip, grab.time, None, 0.23),
                (None, Some(play), _, _, _, _) if state.air => {
                    let (clip, time, second) = play.clips(r.tricks.rotation.tilt());
                    c.drive(u32::from(play.id), clip, time, second, play.blend());
                }
                _ if state.charging && crouch.1.is_some() => c.drive(0x2_0000 | crouch.0 as u32, crouch.0, crouch.1.unwrap_or(0.0), None, 0.23),
                _ => {
                    let (motion, fade) = pick_motion(state, &c.current);
                    c.start(motion, fade);
                }
            }
        }
        // A reaction (`rider_reaction`), from the riding, press, grind and
        // finish (phase 2) states: unless layer 2 plays a flourish (category
        // 5) or a landing (10), or layer 1 is busy (a grab's overlay, a
        // punch, a reaction), one asked for within 179 ticks starts, and
        // either way it's done with. Kinds 5 and 6 only while riding with the
        // anim lean under 0.75.
        let riding = b.grounded && b.rail.is_none() && b.crash.is_none() && b.gate.is_none() && b.reset.is_none() && b.stall.is_none() && b.wobble.is_none() && !state.charging;
        let calling = (riding || b.rail.is_some() && r.tricks.uber_grind.is_none()) && b.finish.is_none_or(|f| f.phase >= 2 && f.turning.is_none());
        let flourish = c.current.blend.is_none() && c.current.driven.is_none() && matches!(c.current.clip, 70 | 71);
        let landing = state.landing.is_some_and(|(clip, t)| c.current.clip == clip && t < f32::from(if clip == 151 { 25u8 } else { 30 }) / 30.0);
        let busy = r.tricks.overlay.is_some() || b.fight.is_some() || c.reaction.is_some();
        let plain = riding && b.press == 0 && b.finish.is_none() && b.lean.anim.abs() < 0.75;
        let (character, finishing) = (b.character, b.finish.is_some());
        if let Some(mut l) = lean {
            *l = Lean {
                tilt: b.lean.value,
                anim: b.lean.anim,
                brake: b.brake.value,
                mirror: b.stance(),
                // A grab's layer-1 overlay; on the snow a punch or block
                // (`rider_attack`), its hold on layer 0 over it.
                overlay: r.tricks.overlay.map(|o| (o.clip, o.time, o.weight)).or(b.fight.map(|f| {
                    let clip = |anim: u16| [0, 4, 2, 1, 5, 3][usize::from(anim.clamp(0x142, 0x147) - 0x142)];
                    match f.hold {
                        Some((anim, t)) => (clip(anim), t, 1.0),
                        None => (clip(f.anim), f.time, 1.0),
                    }
                })),
                grind: b.grind_lean.value,
                press: match r.tricks.press.map(|p| p.clip()) {
                    Some(ssx3_ride::press::PressClip::Blend(_, v)) => v,
                    _ => 0.0,
                },
            };
        }
        if calling && !flourish && !landing && !busy
            && let Some(p) = ride.race.racers[index.0].tricks.reaction.take()
            && p.age <= reaction::WINDOW
            && (p.kind < reaction::METER || plain)
        {
            let (clips, upper) = reaction::clips(p.kind, character);
            *coin = coin.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            if let Some(&clip) = clips.get((*coin >> 33) as usize % clips.len().max(1)) {
                let rate = if finishing { reaction::FINISH_RATE } else { 1.0 };
                c.reaction = Some(crate::rider::Reaction::new(clip, rate, upper));
            }
        }
    }
}

/// The AI riders, by file-name prefix; you are racer 0.
pub const AI_RIDERS: [&str; 5] = ["mac", "kaori", "moby", "elise", "psymon"];

/// Seconds of countdown before the start.
const COUNTDOWN: f32 = 3.0;

/// The game draws riders and boards at 0.85 of their files' size (measured on
/// its bone palette in RAM, `docs/formats/rider.md` §6).
pub const SCALE: f32 = 0.85;

impl Plugin for RidePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz((1.0 / f64::from(sim::DT)).round()))
            .init_resource::<PadInput>()
            .add_systems(Startup, crate::procon::connect)
            .add_systems(PreUpdate, crate::procon::poll)
            .add_systems(Update, choose_clips.before(crate::rider::animate))
            .add_systems(Update, (read_input, toggles, place_visuals, track_hips, chase_camera, hud, fade).chain().after(crate::rider::animate))
            .add_systems(FixedUpdate, step);
    }
}

#[derive(Resource)]
pub struct Ride {
    world: CollisionWorld,
    pub(crate) race: Race,
    /// The location raced, whose world scripts hear the race's events.
    location: u8,
    /// Every racer's board one step ago, for drawing between steps.
    prev: Vec<Board>,
    /// The drawn up vector per racer (Bevy space), eased so triangle edges don't jitter the riders.
    ups: Vec<Vec3>,
    /// The game's AI drives your rider while on (T, `--auto`).
    auto: bool,
    pilot: Option<Brain>,
    log: Option<std::io::BufWriter<std::fs::File>>,
    /// The game's camera on you (`ssx3_ride::camera`), stepped with the
    /// race: its view and look-at one step ago and now (game space), the
    /// camera chosen (Mid, Far, Near; V, standing in for the pause menu's
    /// option), your rider's hips as last drawn, and the course's camera
    /// triggers live in play.
    camera: Option<camera::Camera>,
    triggers: Option<camera::Triggers>,
    cam_prev: (Vec3, Vec3),
    cam_choice: usize,
    hips: Option<Vec3>,
}

/// The game's three chase cameras, Mid first (its default, id 0x3D).
const CAMERAS: [(&str, camera::Params); 3] = [("Mid", camera::MID), ("Far", camera::FAR), ("Near", camera::NEAR)];

/// What the camera reads of racer `k` (`RiderCameraTarget`): the hips as
/// drawn (or 90 cm over the board), its motion and mode.
fn camera_target(ride: &Ride, k: usize) -> camera::Target {
    let b = &ride.race.racers[k].board;
    let mode = if b.crash.is_some_and(|c| matches!(c.phase, ssx3_ride::crash::Phase::Air | ssx3_ride::crash::Phase::Ground)) {
        camera::Mode::Tumble
    } else if b.gate.is_some_and(|g| !g.out) || b.reset.is_some() {
        camera::Mode::Frozen
    } else if b.stall.is_some_and(|s| !s.off) {
        camera::Mode::Arc
    } else if b.rail.is_some() {
        camera::Mode::Rail
    } else if !b.grounded {
        camera::Mode::Air
    } else {
        camera::Mode::Ground
    };
    camera::Target {
        hips: ride.hips.filter(|_| k == 0).unwrap_or(b.pos + b.normal * 90.0),
        root: b.pos,
        vel: b.vel,
        forward: b.heading,
        prev_normal: b.normal,
        mode,
        boost: b.boost,
        crouch: b.crouch.value,
        surface: b.surface,
        tangent: b.stall.map_or(Vec3::ZERO, |s| s.tangent),
        landing: b.landing,
        flight_time: b.predictor.time,
        landing_angle: b.predicted.map_or(0.0, |(n, v, _)| {
            let m = n.length() * v.length();
            if m < 0.001 { 0.0 } else { (n.dot(-v) / m).clamp(-1.0, 1.0).acos() }
        }),
        kick: b.kick,
        launch: b.launch,
    }
}

/// Your latest input, read every frame and used by every step.
#[derive(Resource, Default)]
struct PadInput(Input, TrickInput);

/// Which racer a rider model belongs to.
#[derive(Component)]
pub struct RacerIndex(pub usize);

/// The camera following you: the game's chase camera (`Ride::camera`).
#[derive(Component)]
pub struct ChaseCam;

#[derive(Component)]
struct BoardVisual(usize);

#[derive(Component)]
struct Hud;

/// The screen's fade while your rider resets (state 9, `0x12F230`: a
/// viewport fade with two full-screen effects in (1, 1, 1), `0x2EB838`).
#[derive(Component)]
struct Fade;

/// Game direction to Bevy direction: `(x, y, z)` to `(x, z, -y)`.
fn dir_to_bevy(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}

/// A Bevy point (metres, Y up) in game space (cm, Z up).
fn to_game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// Builds the collision world, the course and the race, and returns where each
/// racer stands and faces (Bevy space), you first, or why it can't.
#[allow(clippy::too_many_arguments)]
pub fn setup(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    w: &World,
    args: &Args,
    location: u8,
    riders: &[&str],
) -> Result<Vec<(Vec3, Vec3)>, String> {
    let ssb = std::path::Path::new(&args.world);
    let read = |ext: &str| std::fs::read(ssb.with_extension(ext)).map_err(|e| format!("bam.{ext}: {e}"));
    let names = Names::parse(&read("psm")?, &read("phm")?).map_err(|e| e.to_string())?;
    let started = std::time::Instant::now();
    let world = collide::from_world(w, &names);
    let course = ssx3_ride::line::course(w, location).ok_or(format!("location {location} has no race line"))?;
    info!("collision: {} triangles in {:.1?}; race line {:.0} m to the finish", world.tris.len(), started.elapsed(), course.finish / 100.0);
    let pilot = None;
    let mut race = Race::new(&world, course, Tuning::default(), 1 + AI_RIDERS.len(), true, COUNTDOWN);
    // Each rider's own stance, from its character.
    for (r, name) in race.racers.iter_mut().zip(riders) {
        r.board.goofy = ssx3_ride::board::goofy(name);
        r.board.character = ssx3_ride::board::character(name).unwrap_or(0);
    }
    // The event's rival character punches everyone (`rivals::event_rival`).
    let you = race.racers[0].board.character;
    race.rival_character = ssx3_ride::rivals::course_code(&world, location).map(|c| ssx3_ride::rivals::event_rival(&c, you));
    let log = match &args.ride_log {
        Some(p) => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| format!("{p}: {e}"))?);
            writeln!(f, "{}", Sample::CSV_HEADER).map_err(|e| e.to_string())?;
            Some(f)
        }
        None => None,
    };
    let starts = race.racers.iter().map(|r| (crate::world::to_bevy(r.board.pos.to_array()), dir_to_bevy(r.board.heading))).collect();
    // Boards: the board's space (cm, Z up, the deck along X) to the board
    // entity's (metres, Y up, the nose along X).

    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    for (k, rider) in riders.iter().enumerate().take(race.racers.len()) {
        let pieces = crate::rider::board(meshes, materials, images, extracted, rider).unwrap_or_else(|e| {
            warn!("board for {rider}: {e}");
            Vec::new()
        });
        commands.spawn((Transform::default(), Visibility::default(), BoardVisual(k))).with_children(|c| {
            for (mesh, material) in pieces {
                // The meshes are in the board part's model space (cm), skinned by `BoardPose::board_matrix`.
                c.spawn((Mesh3d(mesh), MeshMaterial3d(material)));
            }
        });
    }
    commands.spawn((
        Node { position_type: PositionType::Absolute, top: px(10.0), left: px(12.0), ..default() },
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(20.0), ..default() },
        TextColor(Color::WHITE),
        Hud,
    ));
    commands.spawn((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.0)),
        Fade,
    ));
    commands.insert_resource(Ride {
        prev: race.racers.iter().map(|r| r.board.clone()).collect(),
        ups: race.racers.iter().map(|r| dir_to_bevy(r.board.normal)).collect(),
        world,
        race,
        location,
        auto: args.auto,
        pilot,
        log,
        camera: None,
        triggers: w.camera_triggers.iter().find(|(l, _)| *l == location).map(|(_, t)| camera::Triggers::new(t, 2)).filter(|t| !t.is_empty()),
        cam_prev: (Vec3::ZERO, Vec3::ZERO),
        cam_choice: 0,
        hips: None,
    });
    Ok(starts)
}

pub fn chase_cam(feet: Vec3, facing: Vec3) -> (ChaseCam, Transform) {
    let dir = facing.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let eye = feet - dir * 4.5 + Vec3::Y * 1.8;
    (ChaseCam, Transform::from_translation(eye).looking_at(feet + Vec3::Y, Vec3::Y))
}

/// Stick deadzone (of full deflection), and how long a gamepad must rest
/// before it counts (s).
const STICK_DEADZONE: f32 = 0.2;
const PAD_REST: f32 = 0.5;

/// Per gamepad: seconds at rest so far, whether it counts, and whether it was
/// reported as ignored.
#[derive(Default)]
struct PadTrust(std::collections::HashMap<Entity, (f32, bool, bool)>);

/// The stick with a radial deadzone, rescaled to reach 1 at full deflection.
fn dead_zone(v: Vec2) -> Vec2 {
    let len = v.length();
    if len < STICK_DEADZONE { Vec2::ZERO } else { v / len * ((len - STICK_DEADZONE) / (1.0 - STICK_DEADZONE)).min(1.0) }
}

#[allow(clippy::too_many_arguments)]
fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<(Entity, &Gamepad, Option<&Name>)>,
    args: Res<Args>,
    time: Res<Time>,
    procon: Option<Res<crate::procon::ProCon>>,
    mut trust: Local<PadTrust>,
    mut input: ResMut<PadInput>,
) {
    let key = |k: KeyCode| f32::from(u8::from(keys.pressed(k)));
    let mut i = Input {
        steer: key(KeyCode::KeyD) - key(KeyCode::KeyA),
        brake: key(KeyCode::KeyS),
        jump: keys.pressed(KeyCode::Space),
        plant: keys.pressed(KeyCode::KeyF),
        boost: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        // The game's control map (`DATA/CONFIG/INPUT.MAP`): CruiseCrouch is the stick up.
        tuck: key(KeyCode::KeyW),
    };
    // The stick, for the adjustment in the air (`AirAdjRotLR`, `AirAdjRotFB`).
    let mut stick = Vec2::new(key(KeyCode::KeyD) - key(KeyCode::KeyA), key(KeyCode::KeyW) - key(KeyCode::KeyS));
    // The right stick: board presses and pivots (`BoardPress`, `BoardPivot`).
    let mut right = Vec2::new(key(KeyCode::KeyL) - key(KeyCode::KeyJ), key(KeyCode::KeyI) - key(KeyCode::KeyK));
    // The D-pad: tricks, and while cruising also steering (below).
    let mut dpad = Vec2::new(key(KeyCode::ArrowRight) - key(KeyCode::ArrowLeft), key(KeyCode::ArrowUp) - key(KeyCode::ArrowDown));
    let mut grabs = [(KeyCode::KeyQ, L1), (KeyCode::Digit1, L2), (KeyCode::KeyE, R1), (KeyCode::Digit3, R2)]
        .iter()
        .filter(|(k, _)| keys.pressed(*k))
        .fold(0, |m, (_, b)| m | b);
    if let Some(p) = procon.as_deref() {
        use crate::procon::button;
        let held = |b| f32::from(u8::from(p.pressed(b)));
        grabs |= [(button::L, L1), (button::ZL, L2), (button::R, R1), (button::ZR, R2)].iter().filter(|(b, _)| p.pressed(*b)).fold(0, |m, (_, g)| m | g);
        dpad += Vec2::new(held(button::RIGHT) - held(button::LEFT), held(button::UP) - held(button::DOWN));
        let left = dead_zone(p.left);
        stick += left;
        right += dead_zone(p.right);
        i.steer = (i.steer + left.x).clamp(-1.0, 1.0);
        i.brake = i.brake.max(-left.y);
        i.tuck = i.tuck.max(left.y);
        i.jump |= p.pressed(button::SOUTH);
        i.plant |= p.pressed(button::EAST);
        i.boost |= p.pressed(button::WEST);
    }
    for (entity, pad, name) in &pads {
        // The Pro Controller read directly shows up here too, garbled.
        if args.no_pad || procon.is_some() && pad.vendor_id() == Some(crate::procon::VENDOR) && pad.product_id() == Some(crate::procon::PRODUCT) {
            continue;
        }
        let at_rest = pad.get_pressed().next().is_none() && dead_zone(pad.left_stick()) == Vec2::ZERO;
        let (rest, trusted, reported) = trust.0.entry(entity).or_default();
        *rest = if at_rest { *rest + time.delta_secs() } else { 0.0 };
        if !*trusted && *rest >= PAD_REST {
            *trusted = true;
            info!("gamepad {:?} in use", name.map(|n| n.as_str()));
        }
        if !*trusted {
            if time.elapsed_secs() > 5.0 && !*reported {
                *reported = true;
                warn!("ignoring gamepad {:?}: it never comes to rest (buttons held, stick off centre); --no-pad ignores all gamepads", name.map(|n| n.as_str()));
            }
            continue;
        }
        let shoulders = [(GamepadButton::LeftTrigger, L1), (GamepadButton::LeftTrigger2, L2), (GamepadButton::RightTrigger, R1), (GamepadButton::RightTrigger2, R2)];
        grabs |= shoulders.iter().filter(|(b, _)| pad.pressed(*b)).fold(0, |m, (_, b)| m | b);
        let button = |b: GamepadButton| f32::from(u8::from(pad.pressed(b)));
        dpad += Vec2::new(button(GamepadButton::DPadRight) - button(GamepadButton::DPadLeft), button(GamepadButton::DPadUp) - button(GamepadButton::DPadDown));
        let left = dead_zone(pad.left_stick());
        stick += left;
        right += dead_zone(pad.right_stick());
        i.steer = (i.steer + left.x).clamp(-1.0, 1.0);
        i.brake = i.brake.max(-left.y);
        i.tuck = i.tuck.max(left.y);
        i.jump |= pad.pressed(GamepadButton::South);
        i.plant |= pad.pressed(GamepadButton::East);
        i.boost |= pad.pressed(GamepadButton::West);
    }
    // The game's control map (`DATA/CONFIG/INPUT.MAP`): cruising, the D-pad
    // steers, tucks and brakes as the stick does (whichever is pushed further,
    // `CruiseTurn` and the rest); crouching for a jump, only the stick turns
    // (`PrewindTurn`) and the D-pad prepares tricks; in the air it spins and flips.
    let dpad = dpad.clamp(Vec2::splat(-1.0), Vec2::ONE);
    if !i.jump {
        let (right, left) = (i.steer.max(0.0).max(dpad.x.max(0.0)), (-i.steer).max(0.0).max((-dpad.x).max(0.0)));
        i.steer = right - left;
        i.tuck = i.tuck.max(dpad.y.max(0.0));
        i.brake = i.brake.max((-dpad.y).max(0.0));
    }
    input.0 = i;
    let stick = stick.clamp(Vec2::splat(-1.0), Vec2::ONE);
    input.1 = TrickInput { spin: dpad.x, flip: dpad.y, adjust: [stick.x, stick.y], grabs, tweak: i.boost, press: [right.x.clamp(-1.0, 1.0), right.y.clamp(-1.0, 1.0)] };
}

/// Your rider back on the line where you've got to: the reset button
/// (`ResetPath`, state 9: placed half way through, the camera reset then).
fn respawn(ride: &mut Ride) {
    ride.race.reset(0);
}

fn step(ride: Option<ResMut<Ride>>, input: Res<PadInput>, scripts: Option<ResMut<crate::world::WorldScripts>>, mut lights: Local<bool>) {
    let Some(mut ride) = ride else { return };
    let ride = &mut *ride;
    // The race's events to the course's scripts: the start lights as the
    // countdown begins (`0x2349A8`), the gates opening at the go (`0x234B40`).
    let mut scripts = scripts;
    let mut fire = |name: &str| {
        if let Some(rt) = scripts.as_mut().and_then(|s| s.scripts.runtimes.get_mut(&ride.location)) {
            rt.fire(name);
        }
    };
    if !*lights {
        *lights = true;
        fire("StartlightBegin");
    }
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    if ride.auto && ride.pilot.is_none() && ride.race.clock >= 0.0 {
        ride.pilot = Some(Brain::new(&ride.race.course.ai, &ride.race.racers[0].board, 0));
    }
    let (input, tricks) = match ride.pilot.as_mut() {
        Some(p) => {
            let you = &ride.race.racers[0];
            let (mut input, tricks) = p.input(&ride.race.course.ai, &you.board);
            // Like the AI, the autopilot doesn't tap the recover button, and
            // balances on a rail by its tilt.
            input.jump &= you.board.crash.is_none();
            if you.board.rail.is_some() {
                input.steer = you.board.ai_balance();
            }
            if you.board.gate.is_some() {
                input.tuck = 1.0;
            }
            (input, if you.board.grounded { tricks } else { ssx3_ride::race::ai_air(p, &you.board, &you.tricks) })
        }
        None => (input.0, input.1),
    };
    let ev = ride.race.step(&ride.world, &input, &tricks);
    if ev.started {
        fire("StartgateOpen");
    }
    // What the riders touched raises its event 2; then the scripts' tick,
    // activation around your rider, with what they hide taken out of the
    // collision (`docs/code/scripts.md`, *Contact*).
    if let Some(s) = scripts.as_mut() {
        for (k, src, touch) in &ev.touches {
            let player = matches!(ride.race.racers[*k].control, ssx3_ride::race::Control::Player) || (*k == 0 && ride.auto);
            s.scripts.touch_with(*src, *k, player, *touch);
        }
        s.scripts.apply_effects(&mut ride.race);
        s.scripts.apply_boosts(&ride.world, ride.race.racers.iter_mut().map(|r| &mut r.board));
        s.scripts.rail_weights(&ride.world, ride.race.racers.iter().filter_map(|r| r.board.rail.map(|g| (g.rail, g.s))));
        let riders: Vec<_> = ride.race.racers.iter().map(|r| r.board.pos).collect();
        s.scripts.step_riders(&[ride.race.racers[0].board.pos], &riders, Some(&mut ride.world));
    }
    let placed = ev.reset.contains(&0) || ev.placed.contains(&0);
    if placed
        && let Some(p) = ride.pilot.as_mut()
    {
        *p = Brain::new(&ride.race.course.ai, &ride.race.racers[0].board, 0);
    }
    // The camera, a tick with the race (its algorithms reset when your
    // rider is placed anew, `rider_place`): the course's triggers at your
    // rider's position first (`0x16D390`, from the rider's post-step), then
    // the controller.
    let target = camera_target(ride, 0);
    let params = CAMERAS[ride.cam_choice].1;
    let r = &mut *ride;
    match r.camera.as_mut() {
        Some(c) => {
            if placed {
                c.reset(&target);
            }
            if c.chosen != params {
                c.choose(params, &target);
            }
            for (id, rate) in r.triggers.as_mut().map(|t| t.step(target.root)).unwrap_or_default() {
                c.request(id, rate, &target);
            }
            r.cam_prev = (c.view, c.look);
            c.step(&target, &r.world);
        }
        None => {
            let c = camera::Camera::new(params, &target);
            r.cam_prev = (c.view, c.look);
            r.camera = Some(c);
        }
    }
    if ride.race.clock >= 0.0
        && let Some(f) = ride.log.as_mut()
    {
        let r = &ride.race.racers[0];
        let sample = Sample { time: ride.race.clock, s: r.progress, board: &r.board, input, events: Default::default(), world: &ride.world };
        let _ = writeln!(f, "{}", sample.csv());
    }
}

fn toggles(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>, ride: Option<ResMut<Ride>>, cams: Query<(Entity, &Transform, Has<ChaseCam>), With<Camera3d>>) {
    let Some(mut ride) = ride else { return };
    if keys.just_pressed(KeyCode::KeyR) {
        respawn(&mut ride);
    }
    if keys.just_pressed(KeyCode::KeyT) {
        ride.auto = !ride.auto;
        ride.pilot = None;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        ride.cam_choice = (ride.cam_choice + 1) % CAMERAS.len();
        info!("{} camera", CAMERAS[ride.cam_choice].0);
    }
    if keys.just_pressed(KeyCode::KeyC) {
        for (e, t, chasing) in &cams {
            if chasing {
                let (cam, _) = FlyCam::looking_at(t.translation, t.translation + t.forward().as_vec3());
                commands.entity(e).remove::<ChaseCam>().insert(cam);
            } else {
                commands.entity(e).remove::<FlyCam>().insert(ChaseCam);
            }
        }
    }
}

/// Racer `k`'s pose between the last two steps, in Bevy space: feet, nose
/// direction and up.
fn pose(ride: &Ride, k: usize, alpha: f32) -> (Vec3, Vec3, Vec3) {
    let (a, b) = (&ride.prev[k], &ride.race.racers[k].board);
    let feet = crate::world::to_bevy(a.pos.lerp(b.pos, alpha).to_array());
    let nose = dir_to_bevy(a.heading.lerp(b.heading, alpha)).normalize_or(Vec3::NEG_Z);
    (feet, nose, ride.ups[k])
}



fn place_visuals(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    ride: Option<ResMut<Ride>>,
    mut riders: Query<(Entity, &Rider, &RacerIndex, &mut BoardPose, Option<&Lean>)>,
    mut transforms: Query<&mut Transform>,
    boards: Query<(Entity, &BoardVisual)>,
) {
    let Some(mut ride) = ride else { return };
    // Ease the drawn up vectors towards the ground normals (world up in the air).
    let k = 1.0 - (-time.delta_secs() * 12.0).exp();
    for i in 0..ride.ups.len() {
        let b = &ride.race.racers[i].board;
        let target = if b.grounded { dir_to_bevy(b.normal) } else { Vec3::Y };
        ride.ups[i] = ride.ups[i].lerp(target, k).normalize_or(Vec3::Y);
    }
    let alpha = fixed.overstep_fraction();
    let mut board_at = vec![None; ride.race.racers.len()];
    for (root, rider, index, mut board, lean) in &mut riders {
        let (feet, nose, up) = pose(&ride, index.0, alpha);
        let nose = (nose - up * nose.dot(up)).normalize_or(nose);
        let racer = &ride.race.racers[index.0];
        // Across a rail the model faces the board's nose, a quarter from the
        // frame (`rail_face`: +90° in grind stance 3, −90° in 4).
        let turn = match racer.board.rail.map(|g| g.stance) {
            Some(3) => std::f32::consts::FRAC_PI_2,
            Some(4) => -std::f32::consts::FRAC_PI_2,
            _ => 0.0,
        };
        let (feet, nose, up) = trick_frame(feet, nose, up, &racer.tricks, racer.board.stance(), turn);
        // Model space is cm with Z up. In the riding clips the left foot leads
        // along +Y (`ssx3-extract rider-stances`), so +Y is the nose and the
        // rider faces +X, the toe side of a regular stance.
        let side = nose.cross(up);
        let axes = Mat3::from_cols(side, nose, up) * (0.01 * SCALE);
        // As the game poses a rider (`docs/code/rider.md`, `rider_pose`): the
        // root is the board's frame at the physics position; the lean tilts the
        // rider about the board's root bone and shifts it sideways; the board
        // bones come from the clip, aligned to the ground (weight 1 on the
        // ground, 0.7 in the air as in the RAM snapshots); the legs reach the board by IK.
        // The lean tilts in the board's own frame; with the stance flag the
        // model is turned round inside it, so in the model's frame the lean
        // is the other way.
        let lean = lean.map_or(0.0, |l| if l.mirror { -l.tilt } else { l.tilt });
        let align = if ride.race.racers[index.0].board.grounded { 1.0 } else { 0.7 };
        let tilt = rider.pose_on_board(&mut board, lean, align, true, &mut transforms);
        let shift = -side * (0.01 * SCALE * crate::rider::LEAN_SHIFT * lean);
        let base = Mat4::from_cols(axes.x_axis.extend(0.0), axes.y_axis.extend(0.0), axes.z_axis.extend(0.0), (feet + shift).extend(1.0)) * tilt;
        if let Ok(mut t) = transforms.get_mut(root) {
            *t = Transform::from_matrix(base);
        }
        board_at[index.0] = Some(base * board.board_matrix(&rider.board_bind));
    }
    for (board, index) in &boards {
        if let (Some(Some(m)), Ok(mut t)) = (board_at.get(index.0), transforms.get_mut(board)) {
            *t = Transform::from_matrix(*m);
        }
    }
}

/// Spins and flips turn the drawn rider and board, not the physics
/// (`ssx3_ride::trick`): the spin about the board's up axis, then the flip
/// about the spun side axis (nose down for a front flip) through the rider's
/// middle, so the feet swing round it. With the stance flag (goofy, or
/// regular riding switch), the model is drawn turned round on the board, as
/// the game turns its controller's root (`rider_switch_stance`,
/// `rider_place`), with its clips mirrored.
fn trick_frame(feet: Vec3, nose: Vec3, up: Vec3, tricks: &Tricks, stance: bool, turn: f32) -> (Vec3, Vec3, Vec3) {
    const MIDDLE: f32 = 0.8;
    let nose = Quat::from_axis_angle(up, tricks.spin + turn + if stance { std::f32::consts::PI } else { 0.0 }) * nose;
    let flip = Quat::from_axis_angle(nose.cross(up).normalize_or(Vec3::X), -tricks.flip);
    let middle = feet + up * MIDDLE;
    (middle - flip * up * MIDDLE, flip * nose, flip * up)
}

/// Your rider's hips as last drawn (game space), for the chase camera
/// (`RiderCameraTarget` reads the hips bone).
fn track_hips(ride: Option<ResMut<Ride>>, riders: Query<(&RacerIndex, &crate::rider::Rider)>, joints: Query<&GlobalTransform>) {
    let Some(mut ride) = ride else { return };
    ride.hips = riders.iter().find(|(k, _)| k.0 == 0).and_then(|(_, r)| joints.get(*r.joints.first()?).ok()).map(|g| to_game(g.translation()));
}

/// The chase camera between its last two steps: the game's view and
/// look-at, and its field of view (the game's is the horizontal half-angle
/// on a 4:3 picture: `camera::vertical_fov`).
fn chase_camera(fixed: Res<Time<Fixed>>, ride: Option<Res<Ride>>, mut cams: Query<(&mut Transform, &mut Projection), With<ChaseCam>>) {
    let Some(ride) = ride else { return };
    let Some(c) = &ride.camera else { return };
    let a = fixed.overstep_fraction();
    let (eye, look) = (ride.cam_prev.0.lerp(c.view, a), ride.cam_prev.1.lerp(c.look, a));
    let (eye, look) = (crate::world::to_bevy(eye.to_array()), crate::world::to_bevy(look.to_array()));
    for (mut t, mut projection) in &mut cams {
        *t = Transform::from_translation(eye).looking_at(look, Vec3::Y);
        if let Projection::Perspective(p) = projection.as_mut() {
            p.fov = camera::vertical_fov(c.fov);
        }
    }
}

/// The results once the race is over (your finish): each place, with the
/// times the game projects for riders still racing marked.
fn results(race: &ssx3_ride::race::Race) -> String {
    let Some(times) = race.results() else { return String::new() };
    let mut s = String::from("
");
    for (place, (k, t, projected)) in times.iter().enumerate() {
        let name = if *k == 0 { "you" } else { AI_RIDERS.get(k - 1).copied().unwrap_or("?") };
        s += &format!("{} {name} {}{}   ", ordinal(place + 1), clock(*t), if *projected { "*" } else { "" });
    }
    s
}

fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn clock(t: f32) -> String {
    format!("{}:{:05.2}", (t / 60.0) as u32, t % 60.0)
}

/// White over the screen while your rider resets, fullest as it is placed
/// on the path half way through. The game's fade has its own times (0.5 s
/// out, 0.5 s in) and blend, not read; this one follows the reset.
fn fade(ride: Option<Res<Ride>>, mut fades: Query<&mut BackgroundColor, With<Fade>>) {
    let Some(ride) = ride else { return };
    let a = ride.race.racers[0].board.reset.map_or(0.0, |r| 1.0 - (2.0 * r.progress - 1.0).abs());
    for mut c in &mut fades {
        c.0 = Color::srgba(1.0, 1.0, 1.0, a);
    }
}

fn hud(ride: Option<Res<Ride>>, mut text: Query<&mut Text, With<Hud>>) {
    let Some(ride) = ride else { return };
    let race = &ride.race;
    let you = &race.racers[0];
    let place = race.standings().iter().position(|&k| k == 0).unwrap_or(0) + 1;
    for mut t in &mut text {
        t.0 = if race.clock < 0.0 {
            format!("{}", (-race.clock).ceil() as u32)
        } else {
            let last = match &you.tricks.last {
                Some(Landing::Clean(points, name)) if *points > 0 => format!("   {name} +{points}"),
                Some(Landing::Wipeout) => "   WIPEOUT".into(),
                Some(Landing::Combo(points, tricks)) => format!("   {tricks}-trick combo +{points}"),
                _ => String::new(),
            };
            format!(
                "{} / {}   {}   {:>3.0} km/h   {:.0} / {:.0} m   {} pts   boost {:.0}%{}{last}{}{}{}",
                ordinal(place),
                race.racers.len(),
                clock(you.finished.unwrap_or(race.clock)),
                you.board.speed() * 0.036,
                you.progress.min(race.course.finish) / 100.0,
                race.course.finish / 100.0,
                you.tricks.score,
                you.tricks.meter * 100.0,
                match (you.tricks.level, you.tricks.level_timer) {
                    (0, _) => String::new(),
                    (level, t) if t > 0.0 => format!("   level {level} ({t:.0} s)"),
                    (level, _) => format!("   level {level}"),
                },
                if you.board.rail.is_some() {
                    format!("   RAIL {:.1} m", you.tricks.rail.map_or(0.0, |p| p.dist / 100.0))
                } else if you.board.grounded {
                    String::new()
                } else {
                    format!("   air {:.1} s", you.board.air_time)
                },
                if you.finished.is_some() { "   FINISHED" } else { "" },
                if ride.auto { "   [autopilot]" } else { "" },
            ) + &results(race)
        };
    }
}

