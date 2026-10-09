//! A debug freeze and an inspection camera, for looking at the game's effects
//! (the spray, trails, sparks, glows) at leisure. They are the viewer's
//! tools, not the game's: nothing here changes what a tick does.
//!
//! Keys (free in every mode, so they work while riding):
//! - G freezes the game and turns the inspection camera on; G again lets it
//!   go on, the camera still following.
//! - N, while frozen, steps one tick (the race's input held as it was when
//!   the freeze began).
//! - U cycles the game's speed: 1, ½, ¼, ⅛.
//! - Y turns the inspection camera on or off (off: back to the camera
//!   before it).
//! - With the inspection camera: hold the right mouse button and move to
//!   orbit, the wheel zooms, hold the middle button to move the point looked
//!   at; Numpad 4/6/8/2 orbit, Numpad 9/3 zoom; X and Z the next and the
//!   previous rider; Numpad 5 or Insert orbits about the world instead of
//!   the rider's heading (and back); End or Numpad 0 back behind the rider.
//!
//! The freeze pauses Bevy's virtual time, so `FixedUpdate` (the race, the
//! effects, the scripts, the sounds' logic) stops and `Update` sees no time
//! pass; a step gives the fixed clock one timestep. Freezing lands the
//! drawn frame on the tick last run (the riders drawn where the effects
//! were stepped, [`land_on_tick`]). Every sound is held while frozen and
//! slowed with the game, since its voices play on the audio thread. The
//! cameras move by real time.

use std::time::Duration;

use bevy::audio::{AudioSink, AudioSinkPlayback, SpatialAudioSink};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

use crate::flycam::FlyCam;
use crate::ride::{ChaseCam, Ride};

pub struct InspectPlugin;

impl Plugin for InspectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Inspect>()
            .add_systems(Startup, spawn_status)
            // Before the ride's input and toggles, which read the freeze.
            .add_systems(Update, keys.before(crate::ride::RideFrame))
            // After the chase camera's write, before the sky and the
            // effects read the camera in `PostUpdate`.
            .add_systems(Update, (switch_camera, orbit, status).chain().after(crate::ride::RideFrame))
            // The sinks the frame's sounds made (`bevy_audio`'s, in
            // `PostUpdate`), held or slowed at once.
            .add_systems(Last, hold_sounds);
    }
}

/// The game's speeds U cycles through.
pub const SPEEDS: [f32; 4] = [1.0, 0.5, 0.25, 0.125];

/// The freeze, the speed and the inspection camera's state.
#[derive(Resource, Debug, Default)]
pub struct Inspect {
    /// The game held still (virtual time paused).
    pub frozen: bool,
    /// Ticks stepped since the freeze began.
    pub steps: u32,
    /// Index into [`SPEEDS`].
    pub speed: usize,
    /// The inspection camera is wanted; [`switch_camera`] puts it on the
    /// camera or takes it off.
    pub camera: bool,
    /// The camera was flying (`FlyCam`) before the inspection camera, not
    /// chasing.
    flying: bool,
}

impl Inspect {
    /// The game's speed (1 at normal speed, 0 frozen).
    pub fn speed(&self) -> f32 {
        if self.frozen { 0.0 } else { SPEEDS[self.speed] }
    }
}

/// The inspection camera: it looks at a rider's hips, `dist` m away, at
/// `yaw` about the vertical from behind the rider (or from the world's −Z
/// with `world`) and `pitch` above the horizontal, with the point looked at
/// moved by `pan` (m, in the world's axes).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct InspectCam {
    pub target: usize,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub pan: Vec3,
    pub world: bool,
}

/// How near and far the camera may come (m), and how high and low it may
/// look (radians).
const DIST: (f32, f32) = (0.5, 80.0);
const PITCH: f32 = 1.5;

/// The default view: 4 m behind the rider, a little above.
const BEHIND: (f32, f32, f32) = (0.0, 0.25, 4.0);

/// How far above the feet the camera looks (m): about the hips.
const HIPS: f32 = 0.9;

/// The rate the keyboard orbits (radians a second) and zooms (a factor a
/// second).
const KEY_ORBIT: f32 = 1.5;
const KEY_ZOOM: f32 = 3.0;

/// The status line's marker.
#[derive(Component)]
struct InspectText;

/// The yaw (radians about Bevy's +Y, 0 looking down −Z) of a horizontal
/// direction.
fn yaw_of(d: Vec3) -> f32 {
    (-d.x).atan2(-d.z)
}

/// Where the camera sits for `cam` looking at `focus` (Bevy metres), the
/// rider heading `heading` (radians, [`yaw_of`]).
pub fn eye(cam: &InspectCam, focus: Vec3, heading: f32) -> Vec3 {
    let yaw = cam.yaw + if cam.world { 0.0 } else { heading };
    // Behind the look direction: back along it and up by the pitch.
    let back = Quat::from_rotation_y(yaw) * Vec3::Z;
    focus + cam.pan + (back * cam.pitch.cos() + Vec3::Y * cam.pitch.sin()) * cam.dist
}

/// The orbit that puts the camera at `eye` looking at `focus` (the inverse
/// of [`eye`] with no pan).
pub fn from_eye(eye: Vec3, focus: Vec3, heading: f32, world: bool, target: usize) -> InspectCam {
    let d = eye - focus;
    let dist = d.length().clamp(DIST.0, DIST.1);
    let pitch = (d.y / d.length().max(1e-3)).clamp(-1.0, 1.0).asin().clamp(-PITCH, PITCH);
    // `back` is +Z turned by the yaw: a camera looking down −Z from +Z.
    let yaw = yaw_of(-d) - if world { 0.0 } else { heading };
    InspectCam { target, yaw, pitch, dist, pan: Vec3::ZERO, world }
}

/// The next speed after `k` (1 → ½ → ¼ → ⅛ → 1).
pub fn next_speed(k: usize) -> usize {
    (k + 1) % SPEEDS.len()
}

/// Puts the fixed clock's overstep just short of a whole timestep, so the
/// frame drawn while frozen shows the tick last run: the riders and the
/// camera, drawn between their last two ticks by the overstep's fraction,
/// at the second, where the effects were stepped.
pub fn land_on_tick(fixed: &mut Time<Fixed>) {
    let over = fixed.overstep();
    fixed.discard_overstep(over);
    fixed.accumulate_overstep(fixed.timestep().saturating_sub(Duration::from_micros(1)));
}

/// Racer `k`'s hips as drawn and its heading (`crate::ride::pose` at the
/// fixed clock's fraction), or `None` without that racer.
fn target(ride: &Ride, k: usize, alpha: f32) -> Option<(Vec3, f32)> {
    let racer = ride.race.racers.get(k)?;
    let (feet, _, up) = crate::ride::pose(ride, k, alpha);
    let heading = crate::ride::dir_to_bevy(racer.board.heading);
    Some((feet + up * HIPS, yaw_of(heading)))
}

/// The racer's name for the status line.
fn name(k: usize) -> &'static str {
    if k == 0 { "you" } else { crate::ride::AI_RIDERS.get(k - 1).copied().unwrap_or("?") }
}

fn spawn_status(mut commands: Commands) {
    commands.spawn((
        Node { position_type: PositionType::Absolute, bottom: px(10.0), left: px(12.0), ..default() },
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(18.0), ..default() },
        TextColor(Color::srgb(1.0, 0.9, 0.3)),
        InspectText,
    ));
}

/// G, N, U and Y: the freeze, a step, the speed and the camera.
fn keys(keys: Res<ButtonInput<KeyCode>>, mut inspect: ResMut<Inspect>, mut virt: ResMut<Time<Virtual>>, mut fixed: ResMut<Time<Fixed>>) {
    if keys.just_pressed(KeyCode::KeyG) {
        inspect.frozen = !inspect.frozen;
        if inspect.frozen {
            virt.pause();
            land_on_tick(&mut fixed);
            inspect.steps = 0;
            inspect.camera = true;
            info!("frozen");
        } else {
            virt.unpause();
            info!("going on at ×{}", SPEEDS[inspect.speed]);
        }
    }
    // One timestep more for the fixed clock: `run_fixed_main_schedule`,
    // next frame, runs `FixedMain` once on it (virtual time adds nothing
    // while paused), and leaves the overstep as it was.
    if inspect.frozen && keys.just_pressed(KeyCode::KeyN) {
        let step = fixed.timestep();
        fixed.accumulate_overstep(step);
        inspect.steps += 1;
    }
    if keys.just_pressed(KeyCode::KeyU) {
        inspect.speed = next_speed(inspect.speed);
        virt.set_relative_speed(SPEEDS[inspect.speed]);
        info!("speed ×{}", SPEEDS[inspect.speed]);
    }
    if keys.just_pressed(KeyCode::KeyY) {
        inspect.camera = !inspect.camera;
    }
}

/// The drawn camera, whether it inspects and whether it flies.
type Cameras<'w, 's> = Query<'w, 's, (Entity, &'static Transform, Has<InspectCam>, Has<FlyCam>), With<Camera3d>>;

/// Puts the inspection camera on the drawn camera, in place of the chase or
/// fly camera, keeping the view as it was; or takes it off, back to the
/// camera before. The one camera is driven, not a second spawned: the sky,
/// the terrain's LOD and many effects take the first `Camera3d`.
fn switch_camera(
    mut commands: Commands,
    mut inspect: ResMut<Inspect>,
    ride: Option<Res<Ride>>,
    fixed: Res<Time<Fixed>>,
    far: Res<crate::flycam::ViewerFar>,
    cams: Cameras,
) {
    let Some(ride) = ride else {
        inspect.camera = false;
        return;
    };
    for (e, t, inspecting, flying) in &cams {
        if inspect.camera && !inspecting {
            let Some((focus, heading)) = target(&ride, 0, fixed.overstep_fraction()) else { continue };
            inspect.flying = flying;
            commands.entity(e).remove::<(ChaseCam, FlyCam)>().insert(from_eye(t.translation, focus, heading, false, 0));
        } else if !inspect.camera && inspecting {
            let mut entity = commands.entity(e);
            entity.remove::<InspectCam>();
            if inspect.flying {
                let (cam, _) = FlyCam::looking_at(t.translation, t.translation + t.forward().as_vec3());
                entity.insert((cam, crate::projection::viewer(far.0)));
            } else {
                entity.insert(ChaseCam);
            }
        }
    }
}

/// The inspection camera's controls and its place: at its orbit about the
/// target's hips as drawn this frame, so it follows a rider in motion.
#[allow(clippy::too_many_arguments)]
fn orbit(
    real: Res<Time<Real>>,
    fixed: Res<Time<Fixed>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    ride: Option<Res<Ride>>,
    mut cams: Query<(&mut InspectCam, &mut Transform)>,
) {
    let Some(ride) = ride else { return };
    let n = ride.race.racers.len();
    let dt = real.delta_secs();
    let key = |k: KeyCode| if keys.pressed(k) { 1.0 } else { 0.0 };
    for (mut cam, mut t) in &mut cams {
        let alpha = fixed.overstep_fraction();
        // The next or previous rider, the view kept about the new one.
        if n > 0 && keys.any_just_pressed([KeyCode::KeyX, KeyCode::KeyZ]) {
            cam.target = if keys.just_pressed(KeyCode::KeyX) { (cam.target + 1) % n } else { (cam.target + n - 1) % n };
            cam.pan = Vec3::ZERO;
            info!("inspecting rider {} ({})", cam.target, name(cam.target));
        }
        let Some((focus, heading)) = target(&ride, cam.target, alpha) else { continue };
        if keys.any_just_pressed([KeyCode::Numpad5, KeyCode::Insert]) {
            // The same view, its yaw now about the other frame.
            cam.world = !cam.world;
            cam.yaw += if cam.world { heading } else { -heading };
        }
        if keys.any_just_pressed([KeyCode::End, KeyCode::Numpad0]) {
            (cam.yaw, cam.pitch, cam.dist) = BEHIND;
            if cam.world {
                cam.yaw += heading;
            }
            cam.pan = Vec3::ZERO;
        }
        if buttons.pressed(MouseButton::Right) {
            cam.yaw -= motion.delta.x * 0.005;
            cam.pitch += motion.delta.y * 0.005;
        }
        cam.yaw += (key(KeyCode::Numpad4) - key(KeyCode::Numpad6)) * KEY_ORBIT * dt;
        cam.pitch += (key(KeyCode::Numpad8) - key(KeyCode::Numpad2)) * KEY_ORBIT * dt;
        cam.pitch = cam.pitch.clamp(-PITCH, PITCH);
        let wheel = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        let zoom = 0.85_f32.powf(wheel) * KEY_ZOOM.powf((key(KeyCode::Numpad3) - key(KeyCode::Numpad9)) * dt);
        cam.dist = (cam.dist * zoom).clamp(DIST.0, DIST.1);
        // The middle button moves the point looked at across the view, by
        // the distance (a pixel's worth at that range, about).
        if buttons.pressed(MouseButton::Middle) {
            let per_pixel = cam.dist * 0.0015;
            cam.pan += (-t.right().as_vec3() * motion.delta.x + t.up().as_vec3() * motion.delta.y) * per_pixel;
        }
        let at = focus + cam.pan;
        *t = Transform::from_translation(eye(&cam, focus, heading)).looking_at(at, Vec3::Y);
    }
}

/// What's frozen, the speed and the camera's rider, while any is on.
fn status(inspect: Res<Inspect>, ride: Option<Res<Ride>>, cams: Query<&InspectCam>, mut text: Query<&mut Text, With<InspectText>>) {
    let mut parts = Vec::new();
    if inspect.frozen {
        let tick = ride.as_ref().map_or(String::new(), |r| format!(" at tick {}", r.race.tick));
        parts.push(format!("FROZEN{tick} (+{} stepped) · G go on · N step", inspect.steps));
    } else if inspect.speed != 0 {
        parts.push(format!("speed ×{} · U faster", SPEEDS[inspect.speed]));
    }
    if let Some(c) = cams.iter().next() {
        parts.push(format!("inspecting {} ({}) · X/Z rider · right drag orbit · wheel zoom · middle drag pan · End behind{} · Y off", c.target, name(c.target), if c.world { " · world" } else { "" }));
    }
    let line = parts.join("   ");
    for mut t in &mut text {
        if t.0 != line {
            t.0.clone_from(&line);
        }
    }
}

/// Holds every sound while frozen and plays it at the game's speed
/// otherwise: the voices, the music and the speech run on the audio thread,
/// which the freeze doesn't reach. A sink made while frozen (a step's
/// sound) is held as it appears.
fn hold_sounds(inspect: Res<Inspect>, mut last: Local<Option<f32>>, sinks: Query<Ref<AudioSink>>, spatial: Query<Ref<SpatialAudioSink>>) {
    let speed = inspect.speed();
    let changed = *last != Some(speed);
    *last = Some(speed);
    // Nothing to do for a new sink at normal speed: it plays as made.
    let fresh = speed != 1.0;
    for s in &sinks {
        if changed || (fresh && s.is_added()) {
            play_at(&*s, speed);
        }
    }
    for s in &spatial {
        if changed || (fresh && s.is_added()) {
            play_at(&*s, speed);
        }
    }
}

/// A sink held (speed 0) or played at `speed`.
fn play_at<S: AudioSinkPlayback>(s: &S, speed: f32) {
    if speed == 0.0 {
        s.pause();
    } else {
        s.set_speed(speed);
        s.play();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orbit_puts_the_camera_back_where_it_was() {
        let focus = Vec3::new(10.0, 2.0, -5.0);
        for (eye_at, heading, world) in [(Vec3::new(10.0, 4.0, 1.0), 0.0, false), (Vec3::new(13.0, 1.0, -9.0), 0.7, false), (Vec3::new(4.0, 6.0, -5.5), -2.0, true)] {
            let cam = from_eye(eye_at, focus, heading, world, 0);
            assert!((eye(&cam, focus, heading) - eye_at).length() < 1e-4, "{eye_at} {cam:?}");
        }
    }

    #[test]
    fn behind_is_behind_the_heading() {
        let (yaw, pitch, dist) = BEHIND;
        let cam = InspectCam { target: 0, yaw, pitch, dist, pan: Vec3::ZERO, world: false };
        // Heading along −Z (yaw 0): behind is +Z; along +X: behind is −X.
        assert!(eye(&cam, Vec3::ZERO, yaw_of(Vec3::NEG_Z)).z > 3.0);
        assert!(eye(&cam, Vec3::ZERO, yaw_of(Vec3::X)).x < -3.0);
    }

    #[test]
    fn the_speeds_cycle() {
        assert_eq!((0..5).scan(0, |k, _| { *k = next_speed(*k); Some(SPEEDS[*k]) }).collect::<Vec<_>>(), [0.5, 0.25, 0.125, 1.0, 0.5]);
        assert_eq!(Inspect { frozen: true, speed: 2, ..default() }.speed(), 0.0);
        assert_eq!(Inspect { speed: 2, ..default() }.speed(), 0.25);
    }

    /// A count of `FixedUpdate`'s runs.
    #[derive(Resource, Default)]
    struct Ticks(u32);

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .insert_resource(crate::flycam::ViewerFar(300.0))
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
            .init_resource::<Ticks>()
            .add_plugins(InspectPlugin)
            .add_systems(FixedUpdate, |mut t: ResMut<Ticks>| t.0 += 1);
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    fn ticks(app: &App) -> u32 {
        app.world().resource::<Ticks>().0
    }

    #[test]
    fn a_freeze_stops_the_ticks_and_a_step_runs_one() {
        let mut app = app();
        for _ in 0..30 {
            app.update();
        }
        assert!(ticks(&app) > 20);
        press(&mut app, KeyCode::KeyG);
        assert!(app.world().resource::<Inspect>().frozen);
        // The frame after the press may still run the tick it had banked.
        app.update();
        let held = ticks(&app);
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(ticks(&app), held);
        // Each step one tick, on the next frame.
        press(&mut app, KeyCode::KeyN);
        app.update();
        assert_eq!(ticks(&app), held + 1);
        press(&mut app, KeyCode::KeyN);
        press(&mut app, KeyCode::KeyN);
        app.update();
        assert_eq!(ticks(&app), held + 3);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(ticks(&app), held + 3);
        // Going on: the ticks again, one a frame.
        press(&mut app, KeyCode::KeyG);
        let before = ticks(&app);
        for _ in 0..30 {
            app.update();
        }
        assert!((29..=31).contains(&(ticks(&app) - before)), "{}", ticks(&app) - before);
    }

    #[test]
    fn slow_motion_ticks_at_a_share_of_the_rate() {
        let mut app = app();
        // ×½.
        press(&mut app, KeyCode::KeyU);
        let before = ticks(&app);
        for _ in 0..60 {
            app.update();
        }
        assert!((29..=31).contains(&(ticks(&app) - before)), "{}", ticks(&app) - before);
        // ×¼, ×⅛, then back to ×1.
        for _ in 0..3 {
            press(&mut app, KeyCode::KeyU);
        }
        assert_eq!(app.world().resource::<Time<Virtual>>().relative_speed(), 1.0);
    }

    #[test]
    fn freezing_lands_on_the_tick() {
        let mut fixed = Time::<Fixed>::from_hz(60.0);
        fixed.accumulate_overstep(Duration::from_millis(5));
        land_on_tick(&mut fixed);
        assert!(fixed.overstep() < fixed.timestep() && fixed.overstep_fraction() > 0.999);
    }
}
