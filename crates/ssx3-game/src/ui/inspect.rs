//! A debug freeze and an inspection camera, for looking at the game's effects
//! (the spray, trails, sparks, glows) at leisure. They are the viewer's
//! tools, not the game's: freezing and stepping leave every tick as it would
//! have been.
//!
//! Keys (free in every mode, so they work while riding):
//! - G freezes the game and, unless the fly camera is on (C), turns the
//!   inspection camera on; G again lets it go on, the camera still following.
//! - N, while frozen, steps one tick, the race's input held as the freeze
//!   found it (the controls don't reach the rider while frozen).
//! - U cycles the game's speed: 1, ½, ¼, ⅛.
//! - Y turns the inspection camera on or off (off: back to the camera
//!   before it, a fly camera where it was).
//! - With the inspection camera: hold the right mouse button and move to
//!   orbit, the wheel zooms, hold the middle button to move the point looked
//!   at; Numpad 4/6/8/2 orbit, Numpad 9/3 zoom; X and Z the next and the
//!   previous rider; Numpad 5 or Insert orbits about the world instead of
//!   the rider's heading (and back); End or Numpad 0 back behind the rider.
//!
//! The freeze pauses Bevy's virtual time, so `FixedUpdate` (the race, the
//! effects, the scripts, the sounds' logic) stops and `Update` sees no time
//! pass. A step gives virtual time one timestep, so the tick runs and the
//! frame's own easing (the drawn up, the cloth) moves by that much too.
//! Freezing lands the drawn frame on the tick last run ([`land_on_tick`]:
//! the riders and their clips where the effects were stepped); going on puts
//! the clock's phase back as it was. The cameras move by real time.
//!
//! The sounds play on the audio thread, which the freeze doesn't reach: they
//! are held while frozen, a step letting them play one tick's time (whole
//! frames of it, the time owed carried from step to step). Slow
//! motion doesn't slow them (a playing sink keeps its rate, the custom
//! sources giving no span to change it at), so in slow motion the sounds'
//! own logic sees voices end sooner, in ticks, than at full speed; the race
//! and the effects don't read it. Slow motion also reads the pad once a
//! tick, so a tap between two ticks can be missed.
//!
//! The inspection camera drives the one `Camera3d` (the sky, the terrain's
//! LOD and many effects take the first): what is drawn is the inspection
//! view's, while which riders the game counts as drawn (their level of
//! detail, which the spray reads) stays the race camera's (`crate::render::in_view`).
//! The world streams about the race camera, so a rider far from it may ride
//! over ground not loaded. In a trace view (`--trace`) a step is a tick of
//! the replay: its speed's rows, and a seek made while frozen.

use std::time::Duration;

use bevy::app::RunFixedMainLoopSystems;
use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackSettings, SpatialAudioSink};
use bevy::input::InputSystems;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::time::TimeSystems;

use crate::ui::flycam::FlyCam;
use crate::ride::{ChaseCam, Ride};

pub struct InspectPlugin;

impl Plugin for InspectPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Inspect { audible: true, ..default() })
            .add_systems(OnEnter(crate::mode::AppState::Race), spawn_status)
            // Each race starts unfrozen, at full speed, with the race's
            // camera (`crate::mode` lets the time run again).
            .add_systems(OnExit(crate::mode::AppState::Race), |mut commands: Commands| commands.insert_resource(Inspect { audible: true, ..default() }))
            // The keys as soon as they are read, before the fixed loop and
            // every system that reads the freeze.
            .add_systems(PreUpdate, keys.after(InputSystems).after(crate::ui::overlay::InputGate).in_set(crate::mode::RaceSystems))
            // A step: one timestep of virtual time, before the fixed loop
            // takes this frame's delta.
            .add_systems(First, step.after(TimeSystems).in_set(crate::mode::RaceSystems))
            // The landing, after the fixed loop's ticks and before `Update`
            // draws between them.
            .add_systems(RunFixedMainLoop, land.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop).in_set(crate::mode::RaceSystems))
            // After the chase camera's write, before the sky and the
            // effects read the camera in `PostUpdate`.
            .add_systems(Update, (switch_camera, orbit, status).chain().in_set(InspectCamSet).after(crate::ride::RideFrame).in_set(crate::mode::RaceSystems))
            // The sinks the frame's sounds are about to get (`bevy_audio`
            // makes them after the transforms' propagation), made held when
            // they shouldn't sound; then every sink held or let go.
            .add_systems(PostUpdate, hold_new_sounds.before(TransformSystems::Propagate).in_set(crate::mode::RaceSystems))
            .add_systems(Last, hold_sounds.in_set(crate::mode::RaceSystems));
    }
}

/// The inspection camera's systems in `Update` (the `replay-camera` mod's
/// orbit runs before them, `crate::mods::camera`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InspectCamSet;

/// The game's speeds U cycles through.
pub const SPEEDS: [f32; 4] = [1.0, 0.5, 0.25, 0.125];

/// What the clock's overstep is to become after this frame's ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Land {
    /// Just short of a timestep ([`land_on_tick`]), the overstep kept.
    Freeze,
    /// Back to the overstep the freeze kept.
    Resume,
}

/// The freeze, the speed and the inspection camera's state.
#[derive(Resource, Debug, Default)]
pub struct Inspect {
    /// The game held still (virtual time paused).
    pub frozen: bool,
    /// Ticks stepped since the freeze began.
    pub steps: u32,
    /// Steps asked for and not yet taken (one a frame).
    pending: u32,
    /// Index into [`SPEEDS`].
    pub speed: usize,
    /// The inspection camera is wanted; [`switch_camera`] puts it on the
    /// camera or takes it off.
    pub camera: bool,
    /// The fly camera the inspection camera took the place of, to put back:
    /// its transform, yaw, pitch and speed.
    fly: Option<(Transform, f32, f32, f32)>,
    land: Option<Land>,
    /// The fixed clock's overstep as the freeze found it.
    kept: Duration,
    /// The sounds may play this frame: not frozen, or a step's time owed.
    audible: bool,
    /// The sound time the steps owe (s): a tick each, less each frame
    /// played while frozen; it may go below 0, a frame having played more.
    owed: f32,
    /// The `photo-mode` mod has the game frozen (`crate::mods::camera`):
    /// the status line stays empty, the picture clean.
    pub photo: bool,
}

impl Inspect {
    /// Freezes the game or lets it go on, as G does (the sounds held, the
    /// drawn frame landed on the tick last run, the clock's phase put back).
    pub fn set_frozen(&mut self, virt: &mut Time<Virtual>, frozen: bool) {
        if self.frozen == frozen {
            return;
        }
        self.frozen = frozen;
        if frozen {
            virt.pause();
            self.land = Some(Land::Freeze);
            (self.steps, self.pending, self.owed, self.audible) = (0, 0, 0.0, false);
            info!("frozen");
        } else {
            virt.unpause();
            self.land = Some(Land::Resume);
            (self.pending, self.owed, self.audible) = (0, 0.0, true);
            info!("going on at ×{}", SPEEDS[self.speed]);
        }
    }
}

/// The inspection camera: it looks at a rider's hips, `dist` m away, at
/// `yaw` about the vertical from behind the rider (or from the world's +Z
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

/// How far above the feet the camera looks without a posed hips (m).
const HIPS: f32 = 0.9;

/// The rate the keyboard orbits (radians a second) and zooms (a factor a
/// second).
const KEY_ORBIT: f32 = 1.5;
const KEY_ZOOM: f32 = 3.0;

/// The most real time a frame moves the cameras by (s), as virtual time's
/// own limit: a stall doesn't fling them.
pub const MAX_DT: f32 = 0.25;

/// The status line's marker.
#[derive(Component)]
struct InspectText;

/// The yaw (radians about Bevy's +Y, 0 looking down −Z) of a horizontal
/// direction.
fn yaw_of(d: Vec3) -> f32 {
    (-d.x).atan2(-d.z)
}

/// From yaw `a` toward `b` by `t`, the short way round.
fn lerp_yaw(a: f32, b: f32, t: f32) -> f32 {
    let d = (b - a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    a + d * t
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
/// at the second, where the effects were stepped (and the clips not run on
/// past it, `crate::ride`'s `sync_clips` while frozen).
pub fn land_on_tick(fixed: &mut Time<Fixed>) {
    let over = fixed.overstep();
    fixed.discard_overstep(over);
    fixed.accumulate_overstep(fixed.timestep().saturating_sub(Duration::from_micros(1)));
}

/// Racer `k`'s hips as drawn (the trick turns' pivot, which stays put
/// through a spin or flip) and its heading between its last two ticks
/// (yaw, [`yaw_of`]: the board's heading, not the drawn nose, so a spin
/// doesn't swing the camera), or `None` without that racer.
fn target(ride: &Ride, k: usize, alpha: f32) -> Option<(Vec3, f32)> {
    let racer = ride.race.racers.get(k)?;
    let b = &racer.board;
    let prev = ride.prev.get(k).unwrap_or(b);
    let (root, rot) = crate::ride::pose(ride, k, alpha);
    let h = prev.posed.hips_pivot.lerp(b.posed.hips_pivot, alpha) * 0.01;
    let hips = root + rot * if h == Vec3::ZERO { Vec3::Z * HIPS } else { h };
    let heading = |x: &ssx3_rider::board::Board| yaw_of(crate::ride::dir_to_bevy(x.heading));
    Some((hips, lerp_yaw(heading(prev), heading(b), alpha)))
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
fn keys(keys: Res<ButtonInput<KeyCode>>, mut inspect: ResMut<Inspect>, mut virt: ResMut<Time<Virtual>>, flying: Query<Has<FlyCam>, crate::views::MainView>) {
    if keys.just_pressed(KeyCode::KeyG) {
        let frozen = !inspect.frozen;
        inspect.set_frozen(&mut virt, frozen);
        // The fly camera already flies while frozen.
        if frozen && !flying.iter().any(|f| f) {
            inspect.camera = true;
        }
    }
    if inspect.frozen && keys.just_pressed(KeyCode::KeyN) {
        inspect.pending += 1;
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

/// A step: virtual time, paused, moved on by one timestep, so this frame's
/// fixed loop runs one tick (`run_fixed_main_schedule` takes virtual time's
/// delta) and `Update` sees that tick's time pass; and the sounds owed as
/// long. Whether the sounds play this frame: while frozen, while the time
/// owed, less the last frame's if they played through it, is more than
/// half a frame (the last frame's length), so over many steps they play
/// the steps' ticks of time within half a frame.
fn step(mut inspect: ResMut<Inspect>, mut virt: ResMut<Time<Virtual>>, mut time: ResMut<Time>, fixed: Res<Time<Fixed>>, real: Res<Time<Real>>) {
    if !inspect.frozen {
        inspect.audible = true;
        return;
    }
    let frame = real.delta_secs().min(MAX_DT);
    if inspect.audible {
        inspect.owed -= frame;
    }
    if inspect.pending > 0 {
        inspect.pending -= 1;
        inspect.steps += 1;
        let tick = fixed.timestep();
        virt.advance_by(tick);
        *time = virt.as_generic();
        inspect.owed += tick.as_secs_f32();
    }
    inspect.audible = inspect.owed > frame * 0.5;
}

/// After this frame's ticks: a freeze lands on the tick last run, going on
/// puts the clock's phase back as the freeze found it (the riders drawn
/// back by less than a tick once, rather than every frame running 0 or 2
/// ticks about the boundary).
fn land(mut inspect: ResMut<Inspect>, mut fixed: ResMut<Time<Fixed>>) {
    match inspect.land.take() {
        Some(Land::Freeze) => {
            inspect.kept = fixed.overstep();
            land_on_tick(&mut fixed);
        }
        Some(Land::Resume) => {
            let over = fixed.overstep();
            fixed.discard_overstep(over);
            fixed.accumulate_overstep(inspect.kept);
        }
        None => {}
    }
}

/// The drawn camera, whether it inspects and whether it flies.
type Cameras<'w, 's> = Query<'w, 's, (Entity, &'static Transform, Option<&'static FlyCam>, Has<InspectCam>), crate::views::MainView>;

/// Puts the inspection camera on the drawn camera, in place of the chase or
/// fly camera, keeping the place it looked from; or takes it off, back to
/// the camera before (a fly camera where it was). The one camera is driven,
/// not a second spawned: the sky, the terrain's LOD and many effects take
/// the first `Camera3d`.
fn switch_camera(mut commands: Commands, mut inspect: ResMut<Inspect>, ride: Option<Res<Ride>>, blend: crate::display::Blend, far: Res<crate::ui::flycam::ViewerFar>, cams: Cameras) {
    let Some(ride) = ride else {
        inspect.camera = false;
        return;
    };
    for (e, t, fly, inspecting) in &cams {
        if inspect.camera && !inspecting {
            let Some((focus, heading)) = target(&ride, 0, blend.alpha()) else { continue };
            inspect.fly = fly.map(|f| (*t, f.yaw, f.pitch, f.speed));
            commands.entity(e).remove::<(ChaseCam, FlyCam)>().insert(from_eye(t.translation, focus, heading, false, 0));
        } else if !inspect.camera && inspecting {
            let mut entity = commands.entity(e);
            entity.remove::<InspectCam>();
            match inspect.fly.take() {
                Some((at, yaw, pitch, speed)) => {
                    // Its far plane as `-` and `=` left it meanwhile.
                    entity.insert((FlyCam { yaw, pitch, speed }, at, crate::render::projection::viewer(far.0)));
                }
                None => {
                    entity.insert(ChaseCam);
                }
            }
        }
    }
}

/// The inspection camera's controls and its place: at its orbit about the
/// target's hips as drawn this frame, so it follows a rider in motion.
#[allow(clippy::too_many_arguments)]
fn orbit(
    real: Res<Time<Real>>,
    blend: crate::display::Blend,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    ride: Option<Res<Ride>>,
    mut cams: Query<(&mut InspectCam, &mut Transform)>,
) {
    let Some(ride) = ride else { return };
    let n = ride.race.racers.len();
    let dt = real.delta_secs().min(MAX_DT);
    let key = |k: KeyCode| if keys.pressed(k) { 1.0 } else { 0.0 };
    let alpha = blend.alpha();
    for (mut cam, mut t) in &mut cams {
        // The next or previous rider; a race made again with fewer keeps the
        // index in range.
        if n > 0 && keys.any_just_pressed([KeyCode::KeyX, KeyCode::KeyZ]) {
            cam.target = if keys.just_pressed(KeyCode::KeyX) { (cam.target + 1) % n } else { (cam.target + n - 1) % n };
            cam.pan = Vec3::ZERO;
            info!("inspecting rider {} ({})", cam.target, name(&ride, cam.target));
        }
        if n > 0 && cam.target >= n {
            cam.target = 0;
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
        *t = Transform::from_translation(eye(&cam, focus, heading)).looking_at(focus + cam.pan, Vec3::Y);
    }
}

/// Racer `k`'s name for the status line (the riders as the ride was set up).
fn name(ride: &Ride, k: usize) -> &str {
    ride.names.get(k).map_or("?", String::as_str)
}

/// What's frozen, the speed and the camera's rider, while any is on; above
/// a trace view's timeline when there is one.
fn status(
    inspect: Res<Inspect>,
    ride: Option<Res<Ride>>,
    trace: Option<Res<crate::trace_view::TraceView>>,
    cams: Query<&InspectCam>,
    mut text: Query<(&mut Text, &mut Node), With<InspectText>>,
) {
    let mut parts = Vec::new();
    if inspect.photo {
        // Photo mode's own line says what it needs (`crate::mods::camera`).
    } else if inspect.frozen {
        let tick = ride.as_ref().map_or(String::new(), |r| format!(" at tick {}", r.race.tick));
        parts.push(format!("FROZEN{tick} (+{} stepped) · G go on · N step", inspect.steps));
    } else if inspect.speed != 0 {
        parts.push(format!("speed ×{} · U ×{}", SPEEDS[inspect.speed], SPEEDS[next_speed(inspect.speed)]));
    }
    if let (Some(c), Some(ride)) = (cams.iter().next(), ride.as_ref()) {
        parts.push(format!("inspecting {} ({}) · X/Z rider · right drag orbit · wheel zoom · middle drag pan · End behind{} · Y off", c.target, name(ride, c.target), if c.world { " · world" } else { "" }));
    }
    let line = parts.join("   ");
    let bottom = px(if trace.is_some() { 56.0 } else { 10.0 });
    for (mut t, mut node) in &mut text {
        if t.0 != line {
            t.0.clone_from(&line);
        }
        if node.bottom != bottom {
            node.bottom = bottom;
        }
    }
}

/// A sound about to get its sink while the sounds are held is made held
/// (`bevy_audio` applies the settings as it makes the sink), so it doesn't
/// sound for a moment before [`hold_sounds`] reaches it.
fn hold_new_sounds(inspect: Res<Inspect>, mut new: Query<&mut PlaybackSettings, (Without<AudioSink>, Without<SpatialAudioSink>)>) {
    if inspect.audible {
        return;
    }
    for mut settings in &mut new {
        if !settings.paused {
            settings.paused = true;
        }
    }
}

/// Holds every sound while frozen (outside a step's tick of time) and lets
/// it go on otherwise: the voices, the music and the speech run on the
/// audio thread, which the freeze doesn't reach.
fn hold_sounds(inspect: Res<Inspect>, race_epoch: Res<crate::mode::RaceEpoch>, mut was: Local<crate::mode::Fresh<Option<bool>>>, sinks: Query<Ref<AudioSink>>, spatial: Query<Ref<SpatialAudioSink>>) {
    let was = was.get(&race_epoch);
    let audible = inspect.audible;
    let changed = *was != Some(audible);
    *was = Some(audible);
    for s in &sinks {
        if changed || (!audible && s.is_added()) {
            hold(&*s, !audible);
        }
    }
    for s in &spatial {
        if changed || (!audible && s.is_added()) {
            hold(&*s, !audible);
        }
    }
}

/// A sink held or let play.
fn hold<S: AudioSinkPlayback>(s: &S, held: bool) {
    if held {
        s.pause();
    } else {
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
    fn the_heading_turns_the_short_way() {
        use std::f32::consts::PI;
        assert!((lerp_yaw(0.1, 0.3, 0.5) - 0.2).abs() < 1e-6);
        // Across ±π: from just under π to just over −π is a small turn.
        let mid = lerp_yaw(PI - 0.1, -PI + 0.1, 0.5);
        assert!((mid.rem_euclid(2.0 * PI) - PI).abs() < 1e-5, "{mid}");
    }

    #[test]
    fn the_speeds_cycle() {
        assert_eq!((0..5).scan(0, |k, _| { *k = next_speed(*k); Some(SPEEDS[*k]) }).collect::<Vec<_>>(), [0.5, 0.25, 0.125, 1.0, 0.5]);
    }

    /// A count of `FixedUpdate`'s runs, and the virtual time `Update` saw.
    #[derive(Resource, Default)]
    struct Ticks(u32, Duration);

    fn app() -> App {
        app_at(60.0)
    }

    /// The app with frames of `1/fps` s.
    fn app_at(fps: f64) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .insert_resource(crate::ui::flycam::ViewerFar(300.0))
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / fps)))
            .init_resource::<Ticks>()
            .init_resource::<crate::mode::RaceEpoch>()
            .add_plugins(InspectPlugin)
            .add_systems(FixedUpdate, |mut t: ResMut<Ticks>| t.0 += 1)
            .add_systems(Update, |mut t: ResMut<Ticks>, time: Res<Time>| t.1 += time.delta());
        app
    }

    /// `key` pressed for one frame (the presses read in `PreUpdate`, as
    /// `bevy_input` leaves them).
    fn press(app: &mut App, key: KeyCode) {
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    fn ticks(app: &App) -> (u32, Duration) {
        let t = app.world().resource::<Ticks>();
        (t.0, t.1)
    }

    fn fraction(app: &App) -> f32 {
        app.world().resource::<Time<Fixed>>().overstep_fraction()
    }

    #[test]
    fn a_freeze_stops_the_ticks_and_a_step_runs_one() {
        let mut app = app();
        for _ in 0..30 {
            app.update();
        }
        assert!(ticks(&app).0 > 20);
        press(&mut app, KeyCode::KeyG);
        assert!(app.world().resource::<Inspect>().frozen);
        // Landed on the tick last run.
        assert!(fraction(&app) > 0.999);
        let held = ticks(&app);
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(ticks(&app), held);
        // A step: one tick on the next frame, `Update` seeing its time; the
        // press's own frame drawn as it was.
        press(&mut app, KeyCode::KeyN);
        assert_eq!(ticks(&app), held);
        assert!(fraction(&app) > 0.999 && fraction(&app) < 1.0);
        app.update();
        let tick = Duration::from_secs_f64(1.0 / 60.0);
        assert_eq!(ticks(&app), (held.0 + 1, held.1 + tick));
        assert!(fraction(&app) > 0.999 && fraction(&app) < 1.0);
        press(&mut app, KeyCode::KeyN);
        press(&mut app, KeyCode::KeyN);
        app.update();
        assert_eq!(ticks(&app).0, held.0 + 3);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(ticks(&app).0, held.0 + 3);
        assert_eq!(app.world().resource::<Inspect>().steps, 3);
        // Going on: the ticks again, one a frame.
        press(&mut app, KeyCode::KeyG);
        let before = ticks(&app).0;
        for _ in 0..30 {
            app.update();
        }
        assert!((29..=31).contains(&(ticks(&app).0 - before)), "{}", ticks(&app).0 - before);
    }

    #[test]
    fn going_on_puts_the_phase_back() {
        let mut app = app();
        // Half a timestep's phase.
        app.world_mut().resource_mut::<Time<Fixed>>().accumulate_overstep(Duration::from_secs_f64(0.5 / 60.0));
        app.update();
        let phase = fraction(&app);
        press(&mut app, KeyCode::KeyG);
        press(&mut app, KeyCode::KeyN);
        app.update();
        press(&mut app, KeyCode::KeyG);
        assert!((fraction(&app) - phase).abs() < 1e-3, "{} {phase}", fraction(&app));
    }

    /// The frames the sounds play through over `steps` steps, `gap` frames
    /// apart, frozen at `fps`.
    fn sounding(fps: f64, steps: u32, gap: u32) -> u32 {
        let mut app = app_at(fps);
        for _ in 0..10 {
            app.update();
        }
        press(&mut app, KeyCode::KeyG);
        let mut frames = 0;
        for _ in 0..steps {
            press(&mut app, KeyCode::KeyN);
            frames += u32::from(app.world().resource::<Inspect>().audible);
            for _ in 0..gap {
                app.update();
                frames += u32::from(app.world().resource::<Inspect>().audible);
            }
        }
        frames
    }

    #[test]
    fn a_step_plays_a_tick_of_sound() {
        // Frozen, nothing plays.
        assert_eq!(sounding(60.0, 0, 0), 0);
        // At 60 frames a second, a frame a step; at 144 about 2.4; at 30,
        // one every other step.
        assert_eq!(sounding(60.0, 10, 5), 10);
        let fast = sounding(144.0, 10, 5);
        assert!((23..=25).contains(&fast), "{fast}");
        let slow = sounding(30.0, 10, 5);
        assert!((4..=6).contains(&slow), "{slow}");
    }

    #[test]
    fn slow_motion_ticks_at_a_share_of_the_rate() {
        let mut app = app();
        // ×½.
        press(&mut app, KeyCode::KeyU);
        let before = ticks(&app).0;
        for _ in 0..60 {
            app.update();
        }
        assert!((29..=31).contains(&(ticks(&app).0 - before)), "{}", ticks(&app).0 - before);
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
