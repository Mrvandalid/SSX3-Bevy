//! `--ride <location>`: a board on that location's race line, stepped by
//! `ssx3-ride` at 60 Hz, with a chase camera and a speed readout.
//!
//! Keys: A/D or Left/Right steer (spin in the air), W/Up tuck, S/Down brake,
//! Space crouch and jump, R back to the line, T autopilot on/off, C chase/fly
//! camera. A gamepad's left stick steers, tucks and brakes; South jumps.
//!
//! The rider plays [`RIDING_CLIP`] unless `--clip` names another.

use std::io::Write;

use bevy::prelude::*;
use ssx3_formats::world::{World, names::Names};
use ssx3_ride::board::{Board, Input, Tuning};
use ssx3_ride::collide::{self, CollisionWorld};
use ssx3_ride::line::{Autopilot, Course};
use ssx3_ride::sim::{self, Sample};

use crate::Args;
use crate::flycam::FlyCam;
use crate::rider::Rider;

pub struct RidePlugin;

/// A calm clip with both feet on the board (`ssx3-extract rider-stances`):
/// the stand-in riding pose until clip names are known.
pub const RIDING_CLIP: usize = 149;

impl Plugin for RidePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz((1.0 / f64::from(sim::DT)).round()))
            .init_resource::<PadInput>()
            .add_systems(Update, (read_input, toggles, place_visuals, chase_camera, hud).chain().after(crate::rider::animate))
            .add_systems(FixedUpdate, step);
    }
}

#[derive(Resource)]
pub struct Ride {
    world: CollisionWorld,
    course: Course,
    tuning: Tuning,
    board: Board,
    /// The board one step ago, for drawing between steps.
    prev: Board,
    pilot: Option<Autopilot>,
    /// Progress along the line (cm) and the race clock (s, stopped at the finish).
    progress: f32,
    clock: f32,
    finished: bool,
    log: Option<std::io::BufWriter<std::fs::File>>,
    /// The drawn up vector (Bevy space), eased so triangle edges don't jitter the rider.
    up: Vec3,
}

/// The latest player input, read every frame and used by every step.
#[derive(Resource, Default)]
struct PadInput(Input);

#[derive(Component)]
pub struct ChaseCam {
    /// Eased travel direction (Bevy space, horizontal).
    dir: Vec3,
}

#[derive(Component)]
struct BoardVisual;

#[derive(Component)]
struct Hud;

/// Game direction to Bevy direction: `(x, y, z)` to `(x, z, -y)`.
fn dir_to_bevy(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}

/// Builds the collision world and the course, puts the board at the start and
/// returns where the rider stands and faces (Bevy space), or why it can't.
pub fn setup(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    w: &World,
    args: &Args,
    location: u8,
) -> Result<(Vec3, Vec3), String> {
    let ssb = std::path::Path::new(&args.world);
    let read = |ext: &str| std::fs::read(ssb.with_extension(ext)).map_err(|e| format!("bam.{ext}: {e}"));
    let names = Names::parse(&read("psm")?, &read("phm")?).map_err(|e| e.to_string())?;
    let started = std::time::Instant::now();
    let world = collide::from_world(w, &names, args.subdiv);
    let course = ssx3_ride::line::course(w, location).ok_or(format!("location {location} has no race line"))?;
    info!("collision: {} triangles in {:.1?}; race line {:.0} m to the finish", world.tris.len(), started.elapsed(), course.finish / 100.0);
    let tuning = Tuning::default();
    let mut board = sim::place(&world, &course.line, 0.0, 0.0);
    board.start(&tuning);
    let log = match &args.ride_log {
        Some(p) => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| format!("{p}: {e}"))?);
            writeln!(f, "{}", Sample::CSV_HEADER).map_err(|e| e.to_string())?;
            Some(f)
        }
        None => None,
    };
    let feet = crate::world::to_bevy(board.pos.to_array());
    let facing = dir_to_bevy(board.heading);
    let pilot = args.auto.then(|| Autopilot::new(course.line.clone()));
    commands.insert_resource(Ride {
        world,
        course,
        tuning,
        prev: board.clone(),
        up: dir_to_bevy(board.normal),
        board,
        pilot,
        progress: 0.0,
        clock: 0.0,
        finished: false,
        log,
    });
    // A stand-in board until the board models are decoded: 155 × 28 cm.
    let deck = materials.add(StandardMaterial { base_color: Color::srgb(0.85, 0.25, 0.1), unlit: true, ..default() });
    commands.spawn((Transform::default(), Visibility::default(), BoardVisual)).with_children(|c| {
        c.spawn((Mesh3d(meshes.add(Cuboid::new(1.55, 0.03, 0.28))), MeshMaterial3d(deck), Transform::from_xyz(0.0, 0.015, 0.0)));
    });
    commands.spawn((
        Node { position_type: PositionType::Absolute, top: px(10.0), left: px(12.0), ..default() },
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(20.0), ..default() },
        TextColor(Color::WHITE),
        Hud,
    ));
    Ok((feet, facing))
}

pub fn chase_cam(feet: Vec3, facing: Vec3) -> (ChaseCam, Transform) {
    let dir = facing.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let eye = feet - dir * 4.5 + Vec3::Y * 1.8;
    (ChaseCam { dir }, Transform::from_translation(eye).looking_at(feet + Vec3::Y, Vec3::Y))
}

fn read_input(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, mut input: ResMut<PadInput>) {
    let key = |a: KeyCode, b: KeyCode| if keys.pressed(a) || keys.pressed(b) { 1.0 } else { 0.0 };
    let mut i = Input {
        steer: key(KeyCode::KeyD, KeyCode::ArrowRight) - key(KeyCode::KeyA, KeyCode::ArrowLeft),
        tuck: key(KeyCode::KeyW, KeyCode::ArrowUp),
        brake: key(KeyCode::KeyS, KeyCode::ArrowDown),
        jump: keys.pressed(KeyCode::Space),
    };
    for pad in &pads {
        let stick = pad.left_stick();
        i.steer = (i.steer + stick.x).clamp(-1.0, 1.0);
        i.tuck = i.tuck.max(stick.y);
        i.brake = i.brake.max(-stick.y);
        i.jump |= pad.pressed(GamepadButton::South);
    }
    input.0 = i;
}

/// Puts the board back on the line where the rider has got to.
fn respawn(ride: &mut Ride) {
    let s = ride.progress;
    ride.board = sim::place(&ride.world, &ride.course.line, s, 1000.0);
    ride.prev = ride.board.clone();
    if let Some(p) = ride.pilot.as_mut() {
        p.s = s;
    }
}

fn step(ride: Option<ResMut<Ride>>, input: Res<PadInput>) {
    let Some(mut ride) = ride else { return };
    let ride = &mut *ride;
    ride.prev = ride.board.clone();
    let input = match ride.pilot.as_mut() {
        Some(p) => p.input(&ride.board),
        None => input.0,
    };
    let events = ride.board.step(&input, &ride.world, &ride.tuning, sim::DT);
    ride.progress = ride.course.line.project(ride.board.pos, ride.progress, 5000.0);
    if !ride.finished {
        ride.clock += sim::DT;
        ride.finished = ride.progress >= ride.course.finish;
    }
    if let Some(f) = ride.log.as_mut() {
        let sample = Sample { time: ride.clock, s: ride.progress, board: &ride.board, input, events };
        let _ = writeln!(f, "{}", sample.csv());
    }
    let b = &ride.board;
    if b.air_time > 10.0 || ride.world.touches(b.pos + b.normal * 90.0, 50.0, collide::RESET) {
        respawn(ride);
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
                let mut p = Autopilot::new(ride.course.line.clone());
                p.s = ride.progress;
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

/// The board's pose between the last two steps, in Bevy space: feet, nose
/// direction and up.
fn pose(ride: &Ride, alpha: f32) -> (Vec3, Vec3, Vec3) {
    let (a, b) = (&ride.prev, &ride.board);
    let feet = crate::world::to_bevy(a.pos.lerp(b.pos, alpha).to_array());
    let nose = dir_to_bevy(a.heading.lerp(b.heading, alpha)).normalize_or(Vec3::NEG_Z);
    (feet, nose, ride.up)
}

/// How high the ankle joints sit above the board (cm).
const ANKLE: f32 = 9.0;

fn place_visuals(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    ride: Option<ResMut<Ride>>,
    riders: Query<(Entity, &Rider)>,
    mut transforms: Query<&mut Transform>,
    boards: Query<Entity, With<BoardVisual>>,
) {
    let Some(mut ride) = ride else { return };
    // Ease the drawn up vector towards the ground normal (world up in the air).
    let target = if ride.board.grounded { dir_to_bevy(ride.board.normal) } else { Vec3::Y };
    let k = 1.0 - (-time.delta_secs() * 12.0).exp();
    ride.up = ride.up.lerp(target, k).normalize_or(Vec3::Y);
    let (feet, nose, up) = pose(&ride, fixed.overstep_fraction());
    let nose = (nose - up * nose.dot(up)).normalize_or(nose);
    for (root, rider) in &riders {
        // Model space is cm with Z up. In the riding clips the left foot leads
        // along +Y (`ssx3-extract rider-stances`), so +Y is the nose and the
        // rider faces +X, the toe side of a regular stance.
        let axes = Mat3::from_cols(nose.cross(up), nose, up) * 0.01;
        // The clip's hips carry an offset: stand the feet's midpoint on the board.
        let between = rider
            .feet
            .and_then(|(l, r)| Some((rider.model_position(l, &transforms)? + rider.model_position(r, &transforms)?) / 2.0))
            .map_or(Vec3::ZERO, |m| m - Vec3::Z * ANKLE);
        if let Ok(mut t) = transforms.get_mut(root) {
            *t = Transform::from_matrix(Mat4::from_cols(axes.x_axis.extend(0.0), axes.y_axis.extend(0.0), axes.z_axis.extend(0.0), (feet - axes * between).extend(1.0)));
        }
    }
    for board in &boards {
        if let Ok(mut t) = transforms.get_mut(board) {
            *t = Transform::from_translation(feet).with_rotation(Quat::from_mat3(&Mat3::from_cols(nose, up, nose.cross(up))));
        }
    }
}

fn chase_camera(time: Res<Time>, fixed: Res<Time<Fixed>>, ride: Option<Res<Ride>>, mut cams: Query<(&mut ChaseCam, &mut Transform)>) {
    let Some(ride) = ride else { return };
    let (feet, nose, _) = pose(&ride, fixed.overstep_fraction());
    let vel = dir_to_bevy(ride.board.vel).with_y(0.0);
    let want = if vel.length() > 200.0 { vel.normalize() } else { nose.with_y(0.0).normalize_or(Vec3::NEG_Z) };
    for (mut cam, mut t) in &mut cams {
        let k = 1.0 - (-time.delta_secs() * 3.0).exp();
        cam.dir = cam.dir.lerp(want, k).normalize_or(want);
        let eye = feet - cam.dir * 4.5 + Vec3::Y * 1.8;
        *t = Transform::from_translation(eye).looking_at(feet + Vec3::Y + cam.dir * 2.0, Vec3::Y);
    }
}

fn hud(ride: Option<Res<Ride>>, mut text: Query<&mut Text, With<Hud>>) {
    let Some(ride) = ride else { return };
    let b = &ride.board;
    for mut t in &mut text {
        t.0 = format!(
            "{:>3.0} km/h   {:.0} / {:.0} m   {:.1} s{}{}{}",
            b.speed() * 0.036,
            ride.progress.min(ride.course.finish) / 100.0,
            ride.course.finish / 100.0,
            ride.clock,
            if b.grounded { String::new() } else { format!("   air {:.1} s", b.air_time) },
            if ride.finished { "   FINISHED" } else { "" },
            if ride.pilot.is_some() { "   [autopilot]" } else { "" },
        );
    }
}
