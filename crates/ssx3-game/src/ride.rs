//! `--ride <location>`: a race on that location's course. You and five AI
//! riders start from the grid after a countdown; `ssx3-ride` steps everyone at
//! 60 Hz, with a chase camera and your place, time and speed on screen.
//!
//! Keys: WASD are the left stick (A/D steer, S brakes), the arrow keys the
//! D-pad, Space crouches and jumps, Shift boosts (it takes adrenaline, which
//! tricks give), R back to the line, T autopilot on/off, C chase/fly camera.
//! Tricks as in the original (`ssx3_ride::trick`): hold a D-pad direction while
//! crouching to prepare a spin (left/right) or a flip (up front, down back) and
//! keep it held in the air; Q/1/E/3 are L1/L2/R1/R2 and grab, and Shift in the
//! air tweaks (an Uber with a full meter). On a gamepad the left stick steers
//! and brakes, the D-pad only does tricks, South jumps, East boosts and tweaks
//! (Cross and Circle on a PS2 pad), and the shoulder buttons grab. A Switch Pro
//! Controller on USB is read directly (`crate::procon`): B jumps, A boosts. A gamepad
//! counts once it has been at rest (nothing held, stick centred) for half a
//! second, so a device sending garbage (one reported as a Switch Pro Controller
//! here held random buttons half the time) is ignored; `--no-pad` ignores them all.
//!
//! The riders play the game's own riding clips ([`clips`]), picked from the
//! board's state and crossfaded as the game does, unless `--clip` names one.

use std::io::Write;

use bevy::prelude::*;
use ssx3_formats::world::{World, names::Names};
use ssx3_ride::board::{Board, Input, Tuning};
use ssx3_ride::collide::{self, CollisionWorld};
use ssx3_ride::line::Autopilot;
use ssx3_ride::race::Race;
use ssx3_ride::sim::{self, Sample};
use ssx3_ride::trick::{L1, L2, Landing, R1, R2, TrickInput, Tricks};

use crate::Args;
use crate::flycam::FlyCam;
use crate::rider::{Clips, Rider};

pub struct RidePlugin;

/// The game's riding animations: `(clip in basic.afl, blend time into it in s,
/// loops)`. Read from the game (`docs/formats/rider.md` §9): the anim id a
/// rider state plays was read from the animation controller in RAM snapshots
/// of each state, and resolved to a clip through the game's tables (anim id →
/// variant records at `0x449560` → clip key table at `[gp+0xDA4] + 0x1030`);
/// blend times from the anim records at `0x446590` (+0x10). Whether a clip
/// loops isn't decoded: riding and carving loop, the crouch and the air hold.
pub mod clips {
    /// Anim 5: riding straight (100 frames).
    pub const RIDE: (usize, f32, bool) = (35, 0.23, true);
    /// Carving: the riding loop's four lean clips (75 frames each, right after
    /// clip 35; anim 5's record counts 4). Seen in the animation viewer: 36
    /// leans back on the heel edge, 37 harder; 38 bends over the toe edge, 39
    /// harder. Their hashes pair up the same way (0x06b8f0f3, 0x06bbf0f3,
    /// 0x06b8fe73, 0x06bbfe73). The game probably blends them by lean; the
    /// port switches by turn rate. Turning left in a regular stance is the heel edge.
    pub const HEEL_CARVE: (usize, f32, bool) = (36, 0.23, true);
    pub const HEEL_CARVE_HARD: (usize, f32, bool) = (37, 0.23, true);
    pub const TOE_CARVE: (usize, f32, bool) = (38, 0.23, true);
    pub const TOE_CARVE_HARD: (usize, f32, bool) = (39, 0.23, true);
    /// Anim 245: crouching, charging an ollie (41 frames).
    pub const CROUCH: (usize, f32, bool) = (73, 0.23, false);
    /// Anim 268: in the air (19 frames).
    pub const AIR: (usize, f32, bool) = (96, 0.1, false);
}

/// The board turning faster than this (rad/s) plays a carve, and faster than
/// the second a hard one (full lock turns 2.1–3.1 rad/s).
const CARVE_RATE: f32 = 0.8;
const HARD_CARVE_RATE: f32 = 1.8;
/// Air shorter than this (s) keeps the ground clip: small bumps don't jump.
const AIR_CLIP_AFTER: f32 = 0.15;

/// The clip for a rider's state: the air, the crouch while charging an ollie,
/// a carve while turning faster than [`CARVE_RATE`] (`turn` in rad/s,
/// counter-clockwise positive, a left turn), otherwise riding. Riding and the
/// animation viewer both use it.
pub fn pick_clip(air: bool, crouch: bool, turn: f32, on_rail: bool) -> (usize, f32, bool) {
    if air {
        clips::AIR
    } else if crouch {
        clips::CROUCH
    } else if !on_rail && turn > HARD_CARVE_RATE {
        clips::HEEL_CARVE_HARD
    } else if !on_rail && turn > CARVE_RATE {
        clips::HEEL_CARVE
    } else if !on_rail && turn < -HARD_CARVE_RATE {
        clips::TOE_CARVE_HARD
    } else if !on_rail && turn < -CARVE_RATE {
        clips::TOE_CARVE
    } else {
        clips::RIDE
    }
}

/// A name for the clips riding uses, for the viewer.
pub fn clip_name(clip: usize) -> Option<&'static str> {
    [
        (clips::RIDE.0, "riding"),
        (clips::CROUCH.0, "crouch"),
        (clips::AIR.0, "air"),
        (clips::HEEL_CARVE.0, "heel carve"),
        (clips::HEEL_CARVE_HARD.0, "hard heel carve"),
        (clips::TOE_CARVE.0, "toe carve"),
        (clips::TOE_CARVE_HARD.0, "hard toe carve"),
        (151, "landing"),
    ]
        .iter()
        .find(|(c, _)| *c == clip)
        .map(|(_, n)| *n)
}

/// Picks every rider's clip from its board ([`pick_clip`]): the turn rate comes
/// from the heading, so it works for the AI too.
fn choose_clips(time: Res<Time>, ride: Option<Res<Ride>>, mut riders: Query<(&RacerIndex, &mut Clips)>, mut turn: Local<Vec<f32>>) {
    let Some(ride) = ride else { return };
    turn.resize(ride.race.racers.len(), 0.0);
    let k = 1.0 - (-time.delta_secs() * 8.0).exp();
    for (index, mut c) in &mut riders {
        let (b, prev) = (&ride.race.racers[index.0].board, &ride.prev[index.0]);
        // Turn rate about world up, counter-clockwise positive (a left turn).
        let (a, h) = (prev.heading.truncate(), b.heading.truncate());
        let rate = if a.length_squared() > 1e-6 && h.length_squared() > 1e-6 { a.angle_to(h) / sim::DT } else { 0.0 };
        turn[index.0] += (rate - turn[index.0]) * k;
        let (clip, fade, looping) = pick_clip(!b.grounded && b.air_time > AIR_CLIP_AFTER, b.grounded && b.charge > 0.0, turn[index.0], b.rail.is_some());
        c.play(clip, looping, fade);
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
            .add_systems(Update, (read_input, toggles, place_visuals, chase_camera, hud).chain().after(crate::rider::animate))
            .add_systems(FixedUpdate, step);
    }
}

#[derive(Resource)]
pub struct Ride {
    world: CollisionWorld,
    race: Race,
    /// Every racer's board one step ago, for drawing between steps.
    prev: Vec<Board>,
    /// The drawn up vector per racer (Bevy space), eased so triangle edges don't jitter the riders.
    ups: Vec<Vec3>,
    /// Drives your rider while on (T).
    pilot: Option<Autopilot>,
    log: Option<std::io::BufWriter<std::fs::File>>,
}

/// Your latest input, read every frame and used by every step.
#[derive(Resource, Default)]
struct PadInput(Input, TrickInput);

/// Which racer a rider model belongs to.
#[derive(Component)]
pub struct RacerIndex(pub usize);

#[derive(Component)]
pub struct ChaseCam {
    /// Eased travel direction (Bevy space, horizontal).
    dir: Vec3,
}

#[derive(Component)]
struct BoardVisual(usize);

#[derive(Component)]
struct Hud;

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
    let world = collide::from_world(w, &names, args.subdiv);
    let course = ssx3_ride::line::course(w, location).ok_or(format!("location {location} has no race line"))?;
    info!("collision: {} triangles in {:.1?}; race line {:.0} m to the finish", world.tris.len(), started.elapsed(), course.finish / 100.0);
    let pilot = args.auto.then(|| Autopilot::new(course.line.clone()));
    let race = Race::new(&world, course, Tuning::default(), 1 + AI_RIDERS.len(), true, COUNTDOWN);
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
    let board_space = board_space();
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    for (k, rider) in riders.iter().enumerate().take(race.racers.len()) {
        let pieces = crate::rider::board(meshes, materials, images, extracted, rider).unwrap_or_else(|e| {
            warn!("board for {rider}: {e}");
            Vec::new()
        });
        commands.spawn((Transform::default(), Visibility::default(), BoardVisual(k))).with_children(|c| {
            for (mesh, material) in pieces {
                c.spawn((Mesh3d(mesh), MeshMaterial3d(material), board_space));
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
    commands.insert_resource(Ride {
        prev: race.racers.iter().map(|r| r.board.clone()).collect(),
        ups: race.racers.iter().map(|r| dir_to_bevy(r.board.normal)).collect(),
        world,
        race,
        pilot,
        log,
    });
    Ok(starts)
}

pub fn chase_cam(feet: Vec3, facing: Vec3) -> (ChaseCam, Transform) {
    let dir = facing.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let eye = feet - dir * 4.5 + Vec3::Y * 1.8;
    (ChaseCam { dir }, Transform::from_translation(eye).looking_at(feet + Vec3::Y, Vec3::Y))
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
        tuck: key(KeyCode::KeyW),
        brake: key(KeyCode::KeyS),
        jump: keys.pressed(KeyCode::Space),
        boost: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
    };
    // The D-pad is its own input, for tricks only; the stick steers.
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
        let stick = dead_zone(p.left);
        i.steer = (i.steer + stick.x).clamp(-1.0, 1.0);
        i.tuck = i.tuck.max(stick.y);
        i.brake = i.brake.max(-stick.y);
        i.jump |= p.pressed(button::SOUTH);
        i.boost |= p.pressed(button::EAST);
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
        let stick = dead_zone(pad.left_stick());
        i.steer = (i.steer + stick.x).clamp(-1.0, 1.0);
        i.tuck = i.tuck.max(stick.y);
        i.brake = i.brake.max(-stick.y);
        i.jump |= pad.pressed(GamepadButton::South);
        i.boost |= pad.pressed(GamepadButton::East);
    }
    input.0 = i;
    input.1 = TrickInput { spin: dpad.x, flip: dpad.y, grabs, tweak: i.boost };
}

/// Puts your rider back on the line where you've got to.
fn respawn(ride: &mut Ride) {
    let r = &mut ride.race.racers[0];
    r.board = sim::place(&ride.world, &ride.race.course.line, r.progress, 1000.0);
    ride.prev[0] = r.board.clone();
    if let Some(p) = ride.pilot.as_mut() {
        p.s = r.progress;
    }
}

fn step(ride: Option<ResMut<Ride>>, input: Res<PadInput>) {
    let Some(mut ride) = ride else { return };
    let ride = &mut *ride;
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    let (input, tricks) = match ride.pilot.as_mut() {
        Some(p) => (p.input(&ride.race.racers[0].board), TrickInput::default()),
        None => (input.0, input.1),
    };
    let ev = ride.race.step(&ride.world, &input, &tricks);
    if ev.reset.contains(&0)
        && let Some(p) = ride.pilot.as_mut()
    {
        p.s = ride.race.racers[0].progress;
    }
    if ride.race.clock >= 0.0
        && let Some(f) = ride.log.as_mut()
    {
        let r = &ride.race.racers[0];
        let sample = Sample { time: ride.race.clock, s: r.progress, board: &r.board, input, events: Default::default() };
        let _ = writeln!(f, "{}", sample.csv());
    }
}

fn toggles(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>, ride: Option<ResMut<Ride>>, cams: Query<(Entity, &Transform, Has<ChaseCam>), With<Camera3d>>) {
    let Some(mut ride) = ride else { return };
    if keys.just_pressed(KeyCode::KeyR) {
        respawn(&mut ride);
    }
    if keys.just_pressed(KeyCode::KeyT) {
        ride.pilot = match ride.pilot {
            Some(_) => None,
            None => {
                let mut p = Autopilot::new(ride.race.course.line.clone());
                p.s = ride.race.racers[0].progress;
                Some(p)
            }
        };
    }
    if keys.just_pressed(KeyCode::KeyC) {
        for (e, t, chasing) in &cams {
            if chasing {
                let (cam, _) = FlyCam::looking_at(t.translation, t.translation + t.forward().as_vec3());
                commands.entity(e).remove::<ChaseCam>().insert(cam);
            } else {
                commands.entity(e).remove::<FlyCam>().insert(ChaseCam { dir: t.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z) });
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

/// How high the ankle joints sit above the deck (cm, the rider's own scale).
const ANKLE: f32 = 12.0;
/// Half the stance: the game holds each foot 26 cm from the board's centre
/// (`docs/formats/rider.md` §6), in the rider's own scale.
const HALF_STANCE: f32 = 26.0 / SCALE;

/// Where the legs put the ankles (left, right) in the rider's model space:
/// either side of the board's centre, the left foot leading along +Y.
pub fn feet_targets() -> (Vec3, Vec3) {
    (Vec3::new(0.0, HALF_STANCE, ANKLE), Vec3::new(0.0, -HALF_STANCE, ANKLE))
}

/// The board's model space (cm, Z up, the deck along X) to its entity's
/// (metres, Y up, the nose along X).
pub fn board_space() -> Transform {
    Transform::from_matrix(Mat4::from_cols(Vec4::new(0.01, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, -0.01, 0.0), Vec4::new(0.0, 0.01, 0.0, 0.0), Vec4::W) * Mat4::from_scale(Vec3::splat(SCALE)))
}

fn place_visuals(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    ride: Option<ResMut<Ride>>,
    riders: Query<(Entity, &Rider, &RacerIndex)>,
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
    for (root, rider, index) in &riders {
        let (feet, nose, up) = pose(&ride, index.0, alpha);
        let nose = (nose - up * nose.dot(up)).normalize_or(nose);
        let (feet, nose, up) = trick_frame(feet, nose, up, &ride.race.racers[index.0].tricks);
        // Model space is cm with Z up. In the riding clips the left foot leads
        // along +Y (`ssx3-extract rider-stances`), so +Y is the nose and the
        // rider faces +X, the toe side of a regular stance.
        let axes = Mat3::from_cols(nose.cross(up), nose, up) * (0.01 * SCALE);
        // The model's origin is the board's centre on the deck; the legs reach
        // the feet's places by IK (the left foot leads, along +Y).
        rider.plant_feet(feet_targets(), &mut transforms);
        if let Ok(mut t) = transforms.get_mut(root) {
            *t = Transform::from_matrix(Mat4::from_cols(axes.x_axis.extend(0.0), axes.y_axis.extend(0.0), axes.z_axis.extend(0.0), feet.extend(1.0)));
        }
    }
    for (board, index) in &boards {
        let (feet, nose, up) = pose(&ride, index.0, alpha);
        let nose = (nose - up * nose.dot(up)).normalize_or(nose);
        let (feet, nose, up) = trick_frame(feet, nose, up, &ride.race.racers[index.0].tricks);
        if let Ok(mut t) = transforms.get_mut(board) {
            *t = Transform::from_translation(feet).with_rotation(Quat::from_mat3(&Mat3::from_cols(nose, up, nose.cross(up))));
        }
    }
}

/// Spins and flips turn the drawn rider and board, not the physics
/// (`ssx3_ride::trick`): the spin about the board's up axis, then the flip
/// about the spun side axis (nose down for a front flip) through the rider's
/// middle, so the feet swing round it.
fn trick_frame(feet: Vec3, nose: Vec3, up: Vec3, tricks: &Tricks) -> (Vec3, Vec3, Vec3) {
    const MIDDLE: f32 = 0.8;
    let nose = Quat::from_axis_angle(up, tricks.spin) * nose;
    let flip = Quat::from_axis_angle(nose.cross(up).normalize_or(Vec3::X), -tricks.flip);
    let middle = feet + up * MIDDLE;
    (middle - flip * up * MIDDLE, flip * nose, flip * up)
}

fn chase_camera(time: Res<Time>, fixed: Res<Time<Fixed>>, ride: Option<Res<Ride>>, mut cams: Query<(&mut ChaseCam, &mut Transform)>) {
    let Some(ride) = ride else { return };
    let (feet, nose, _) = pose(&ride, 0, fixed.overstep_fraction());
    let vel = dir_to_bevy(ride.race.racers[0].board.vel).with_y(0.0);
    let want = if vel.length() > 200.0 { vel.normalize() } else { nose.with_y(0.0).normalize_or(Vec3::NEG_Z) };
    for (mut cam, mut t) in &mut cams {
        let k = 1.0 - (-time.delta_secs() * 3.0).exp();
        cam.dir = cam.dir.lerp(want, k).normalize_or(want);
        // Keep the camera out of the hill behind the rider: on steep ground the
        // spot behind and above is inside it, so rise until the rider is in view.
        let head = feet + Vec3::Y * 1.2;
        let blocked = |eye: Vec3| {
            let (a, b) = (to_game(head), to_game(eye));
            let len = a.distance(b);
            ride.world.raycast(a, (b - a) / len, len + 30.0).is_some()
        };
        let eye = [1.8, 3.0, 4.5, 6.5, 9.0]
            .into_iter()
            .map(|h| feet - cam.dir * 4.5 + Vec3::Y * h)
            .find(|&eye| !blocked(eye))
            .unwrap_or(feet - cam.dir * 1.5 + Vec3::Y * 2.5);
        *t = Transform::from_translation(eye).looking_at(feet + Vec3::Y + cam.dir * 2.0, Vec3::Y);
    }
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
                _ => String::new(),
            };
            format!(
                "{} / {}   {}   {:>3.0} km/h   {:.0} / {:.0} m   {} pts   boost {:.0}%{last}{}{}{}",
                ordinal(place),
                race.racers.len(),
                clock(you.finished.unwrap_or(race.clock)),
                you.board.speed() * 0.036,
                you.progress.min(race.course.finish) / 100.0,
                race.course.finish / 100.0,
                you.tricks.score,
                you.tricks.meter * 100.0,
                if you.board.rail.is_some() {
                    format!("   RAIL {:.1} s", you.tricks.rail)
                } else if you.board.grounded {
                    String::new()
                } else {
                    format!("   air {:.1} s", you.board.air_time)
                },
                if you.finished.is_some() { "   FINISHED" } else { "" },
                if ride.pilot.is_some() { "   [autopilot]" } else { "" },
            )
        };
    }
}

