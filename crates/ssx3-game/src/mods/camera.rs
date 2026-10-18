//! The camera pack's mods (`docs/mods.md`, *camera*; the options are
//! `ssx3_mods::camera`'s): other ways of looking at the game's state, never
//! changing it.
//!
//! - `field-of-view`: the gameplay cameras drawn at a wider (or narrower)
//!   angle ([`drawn_fov`], read by `crate::ride::chase_camera` and
//!   `crate::views`). The game's camera keeps its own angle, and so does
//!   what the ticks read of it: which riders `rider_draw` reaches and at
//!   what level (`crate::render::in_view`, from the game's view).
//! - `photo-mode`: \` (Backquote) or Select + R3 freezes the game as G does
//!   (`crate::ui::inspect`: no tick runs, the sounds held) and flies a free
//!   camera ([`PhotoCam`]) with the HUD put out, the game seeing no input
//!   (the overlay's gate, `crate::ui::overlay`); depth of field (Bevy's,
//!   [`give_dof`]), a field of view and a roll; Enter or Cross saves the
//!   window's picture to `screenshots/`.
//! - `replay-camera`: in the game's replays (the results' loop and the
//!   Replay choice's player, `crate::game_replay`), 0 or Select switches
//!   between the game's replay cameras, an orbit about a rider (the
//!   inspection camera's, `crate::ui::inspect`) and a free camera
//!   ([`ReplayFree`]); the replay's own buttons (play, pause, a frame on or
//!   back, slow) work under any of them.
//!
//! Controls are in `docs/mods.md`. `SSX3_CAMERA_KEYS=frame:action,…` plays
//! them for a tool (frames counted from the start): `photo`, `shot`,
//! `dof`, `hide`, `focus-rider`, `fov=<deg>`, `roll=<deg>`,
//! `focus=<m>`, `aperture=<f>`, `move=<right>/<up>/<forward>` (m),
//! `turn=<yaw>/<pitch>` (deg); `replay=game|orbit|free`, `rider=<n>`,
//! `orbit=<yaw>/<pitch>/<dist>` (deg, deg, m).

use std::path::PathBuf;

use bevy::camera::visibility::VisibilitySystems;
use bevy::input::InputSystems;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode, DepthOfFieldUniform};
use bevy::prelude::*;
use bevy::render::sync_component::SyncComponent;
use bevy::render::sync_world::RenderEntity;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use ssx3_mods::camera as cm;

use crate::Args;
use crate::mods::Mod;
use crate::ride::{ChaseCam, Ride};
use crate::ui::flycam::FlyCam;
use crate::ui::inspect::{Inspect, InspectCam};

pub struct CameraModsPlugin;

impl Plugin for CameraModsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Photo>()
            .init_resource::<ReplayCam>()
            .insert_resource(Script::from_env())
            .add_systems(OnEnter(crate::mode::AppState::Race), spawn_status)
            .add_systems(OnExit(crate::mode::AppState::Race), leave)
            // From the true input, before the overlay's gate hides it.
            .add_systems(PreUpdate, photo.after(InputSystems).before(crate::ui::overlay::InputGate))
            // Before the inspection camera's own, which the orbit drives.
            .add_systems(Update, replay_camera.after(crate::ride::RideFrame).before(crate::ui::inspect::InspectCamSet).in_set(crate::mode::RaceSystems))
            .add_systems(PostUpdate, (show, dof_source).before(VisibilitySystems::VisibilityPropagate));
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(ExtractSchedule, give_dof);
        }
    }
}

/// Whether `field-of-view` is on.
pub fn fov_on(args: &Args) -> bool {
    crate::mods::on(args, Mod::FieldOfView)
}

/// The `field-of-view` mod's seam: a gameplay camera's angle as drawn (the
/// game's horizontal half-angle on a 4:3 picture, `fov`, as it is without
/// the mod); `scripted`, a cinematic's script camera.
pub fn drawn_fov(args: &Args, fov: f32, scripted: bool) -> f32 {
    if !fov_on(args) {
        return fov;
    }
    cm::FieldOfView::of(&args.mod_options).apply(fov, scripted)
}

/// The tool's presses (`SSX3_CAMERA_KEYS`), and this frame's.
#[derive(Resource, Default)]
struct Script {
    list: Vec<(u32, String)>,
    frame: u32,
    now: Vec<String>,
}

impl Script {
    fn from_env() -> Script {
        let list = std::env::var("SSX3_CAMERA_KEYS")
            .unwrap_or_default()
            .split(',')
            .filter_map(|s| s.split_once(':'))
            .filter_map(|(f, a)| Some((f.trim().parse().ok()?, a.trim().to_ascii_lowercase())))
            .collect();
        Script { list, ..default() }
    }

    /// This frame's actions named `name` (`name` or `name=value`): their values.
    fn take<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.now.iter().filter_map(move |a| match a.split_once('=') {
            Some((n, v)) if n == name => Some(v),
            None if a == name => Some(""),
            _ => None,
        })
    }

    fn has(&self, name: &str) -> bool {
        self.take(name).next().is_some()
    }

    /// `a/b/c` as numbers.
    fn numbers(v: &str) -> Vec<f32> {
        v.split('/').filter_map(|x| x.trim().parse().ok()).collect()
    }
}

/// The camera the photo flies: its yaw, pitch and roll (radians).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct PhotoCam {
    yaw: f32,
    pitch: f32,
}

/// The main camera's drawing with photo mode's depth of field
/// ([`give_dof`]).
#[derive(Component)]
struct PhotoDof;

/// The entity whose `DepthOfField` and perspective Bevy turns into the
/// uniform [`give_dof`] puts on the camera: the camera's own projection is
/// the port's (`crate::render::projection::Clipped`), which Bevy's depth
/// of field passes over.
#[derive(Component)]
struct DofSource;

/// What photo mode took from the camera, to put back.
struct Kept {
    transform: Transform,
    projection: Projection,
    chase: bool,
    fly: Option<(f32, f32, f32)>,
    inspect: Option<InspectCam>,
    inspect_on: bool,
    /// Photo mode froze the game (it wasn't frozen already).
    froze: bool,
}

/// Photo mode's state.
#[derive(Resource, Default)]
pub struct Photo {
    /// The photo camera flies: the game frozen, its input hidden.
    pub on: bool,
    kept: Option<Kept>,
    roll: f32,
    /// The vertical angle (radians), and the camera's as photo mode opened.
    fov: f32,
    opened_fov: f32,
    dof: bool,
    bokeh: bool,
    /// Metres.
    focus: f32,
    aperture: f32,
    /// Index into [`SPEEDS`].
    speed: usize,
    shots: u32,
    /// Frames the status line stays off (a picture being taken).
    hide_frames: u8,
    /// The status line off by the player (H).
    quiet: bool,
    /// The HUD's camera is put out ([`show`]).
    hud_out: bool,
    last: String,
}

/// The fly speed's toggle: × these.
const SPEEDS: [f32; 3] = [1.0, 4.0, 0.25];

/// The narrowest and widest vertical angle photo mode draws (radians).
const PHOTO_FOV: (f32, f32) = (0.087, 2.6);

/// The status line.
#[derive(Component)]
struct CameraText;

fn spawn_status(mut commands: Commands, args: Res<Args>) {
    if !crate::mods::on(&args, Mod::PhotoMode) && !crate::mods::on(&args, Mod::ReplayCamera) {
        return;
    }
    commands.spawn((
        Node { position_type: PositionType::Absolute, top: px(32.0), left: px(12.0), ..default() },
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(16.0), ..default() },
        TextColor(Color::srgb(0.6, 0.9, 1.0)),
        Visibility::Hidden,
        CameraText,
    ));
}

/// Leaving the race: every camera mod off (the cameras go with the race).
fn leave(mut photo: ResMut<Photo>, mut replay: ResMut<ReplayCam>, mut commands: Commands, sources: Query<Entity, With<DofSource>>) {
    *photo = Photo::default();
    *replay = ReplayCam::default();
    for e in &sources {
        commands.entity(e).despawn();
    }
}

/// The main camera's parts photo mode reads and changes.
type MainCam<'w, 's> = Query<'w, 's, (Entity, &'static mut Transform, &'static mut Projection, Option<&'static FlyCam>, Option<&'static InspectCam>, Has<ChaseCam>, Option<&'static mut PhotoCam>), crate::views::MainView>;

/// The race, its replay, the overlay and the mode, as photo mode asks them.
type Around<'w> = (Option<Res<'w, Ride>>, Option<Res<'w, crate::game_replay::GameReplay>>, Option<Res<'w, crate::ui::overlay::Overlay>>, Option<Res<'w, State<crate::mode::AppState>>>);

/// The main camera's render entity and whether it wants the depth of field.
type DofCams<'w, 's> = Extract<'w, 's, Query<'static, 'static, (RenderEntity, Has<PhotoDof>), With<Camera3d>>>;

/// The main camera as the replay camera drives it.
type ReplayCams<'w, 's> = Query<'w, 's, (Entity, &'static mut Transform, Has<ChaseCam>, Has<InspectCam>, Option<&'static mut ReplayFree>), crate::views::MainView>;

/// The input photo mode reads, the true state's.
#[derive(bevy::ecs::system::SystemParam)]
struct Input<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    motion: Res<'w, AccumulatedMouseMotion>,
    scroll: Res<'w, AccumulatedMouseScroll>,
    pads: Query<'w, 's, &'static Gamepad>,
    real: Res<'w, Time<Real>>,
}

impl Input<'_, '_> {
    fn pads(&self, no_pad: bool) -> impl Iterator<Item = &Gamepad> {
        self.pads.iter().filter(move |_| !no_pad)
    }

    fn key(&self, k: KeyCode) -> f32 {
        f32::from(u8::from(self.keys.pressed(k)))
    }

    fn pad_held(&self, no_pad: bool, b: GamepadButton) -> f32 {
        f32::from(u8::from(self.pads(no_pad).any(|p| p.pressed(b))))
    }

    fn pad_pressed(&self, no_pad: bool, b: GamepadButton) -> bool {
        self.pads(no_pad).any(|p| p.just_pressed(b))
    }

    /// A stick with a dead zone (each pad's summed).
    fn stick(&self, no_pad: bool, right: bool) -> Vec2 {
        self.pads(no_pad)
            .map(|p| if right { p.right_stick() } else { p.left_stick() })
            .map(|s| if s.length() < 0.2 { Vec2::ZERO } else { s * ((s.length() - 0.2) / 0.8 / s.length()) })
            .sum()
    }

    /// The wheel's lines.
    fn wheel(&self) -> f32 {
        match self.scroll.unit {
            MouseScrollUnit::Line => self.scroll.delta.y,
            MouseScrollUnit::Pixel => self.scroll.delta.y / 40.0,
        }
    }

    /// The frame's real time (s), held as the inspection camera's.
    fn dt(&self) -> f32 {
        self.real.delta_secs().min(crate::ui::inspect::MAX_DT)
    }
}

/// Moves a free camera: `mv` (right, up, forward; up along the world's),
/// `look` (yaw, pitch, radians), at `speed` m/s over `dt`.
#[allow(clippy::too_many_arguments)]
fn fly(t: &mut Transform, yaw: &mut f32, pitch: &mut f32, roll: f32, mv: Vec3, look: Vec2, speed: f32, dt: f32) {
    *yaw += look.x;
    *pitch = (*pitch + look.y).clamp(-1.54, 1.54);
    let flat = Quat::from_euler(EulerRot::YXZ, *yaw, *pitch, 0.0);
    let (forward, right) = (flat * Vec3::NEG_Z, flat * Vec3::X);
    let dir = right * mv.x + Vec3::Y * mv.y + forward * mv.z;
    t.translation += dir.clamp_length_max(1.0) * speed * dt;
    t.rotation = Quat::from_euler(EulerRot::YXZ, *yaw, *pitch, roll);
}

/// The yaw and pitch of a camera's forward ([`fly`]'s).
fn yaw_pitch(t: &Transform) -> (f32, f32) {
    let d = t.forward().as_vec3();
    ((-d.x).atan2(-d.z), d.y.clamp(-1.0, 1.0).asin())
}

/// Racer `k`'s hips, about (Bevy metres): its root and 0.9 m up.
fn hips(ride: &Ride, k: usize) -> Option<Vec3> {
    ride.race.racers.get(k).map(|r| crate::world::to_bevy(r.board.pos.to_array()) + Vec3::Y * 0.9)
}

/// Photo mode: opening and closing it, its camera, its depth of field and
/// its pictures, from the true input (before the overlay's gate hides it
/// from the game while the camera flies).
#[allow(clippy::too_many_arguments)]
fn photo(
    mut commands: Commands,
    args: Res<Args>,
    input: Input,
    mut script: ResMut<Script>,
    mut photo: ResMut<Photo>,
    (mut inspect, mut virt): (ResMut<Inspect>, ResMut<Time<Virtual>>),
    (ride, replay, overlay, state): Around,
    mut cams: MainCam,
    mut layer: ResMut<crate::ui::select_layer::SelectLayer>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
) {
    // The `online` mod's free ride together: photo mode doesn't freeze the
    // game, our rider braking meanwhile (`crate::mods::online_pause`).
    let through = hud.is_some_and(|h| h.online_free);
    // The tool's presses for this frame (for `replay-camera` too).
    script.frame += 1;
    let frame = script.frame;
    script.now = script.list.iter().filter(|(f, _)| *f == frame).map(|(_, a)| a.clone()).collect();
    if !crate::mods::on(&args, Mod::PhotoMode) {
        if photo.on {
            close(&mut commands, &mut photo, &mut inspect, &mut virt, &mut cams);
        }
        return;
    }
    let no_pad = args.no_pad;
    let select = input.pad_held(no_pad, GamepadButton::Select) > 0.0;
    let racing = state.is_some_and(|s| *s.get() == crate::mode::AppState::Race) && ride.is_some();
    let replaying = replay.is_some_and(|r| r.replay.playing());
    let overlay_open = overlay.is_some_and(|o| o.open);
    if !photo.on {
        // Opened by the Select layer's R3 (a tap of Select then R3, or
        // Select held with it: the press kept from the ollie), read the
        // frame after the gate ran it.
        layer.offer(crate::ui::select_layer::Action::new("photo-mode", GamepadButton::RightThumb, "Photo mode", racing && !replaying && !overlay_open, 20));
        let toggle = input.keys.just_pressed(KeyCode::Backquote) || layer.take("photo-mode") || script.has("photo");
        if toggle && racing && !replaying && !overlay_open {
            open(&mut commands, &args, &mut photo, &mut inspect, &mut virt, &mut cams, ride.as_deref(), through);
        }
        return;
    }
    // Flying, the gate hides everything from the game (the layer too):
    // Select + R3 leaves, read here.
    let toggle = input.keys.just_pressed(KeyCode::Backquote) || select && input.pad_pressed(no_pad, GamepadButton::RightThumb) || script.has("photo");
    let leave = toggle || input.keys.just_pressed(KeyCode::Escape) || input.pad_pressed(no_pad, GamepadButton::Start) && !select;
    if leave || !racing {
        close(&mut commands, &mut photo, &mut inspect, &mut virt, &mut cams);
        return;
    }
    let Some((e, mut t, mut projection, .., Some(mut cam))) = cams.iter_mut().next() else { return };
    let dt = input.dt();
    let p = &mut *photo;
    // The speed: R3 steps it (not with Select: that's the way out),
    // Shift and Ctrl held.
    if input.pad_pressed(no_pad, GamepadButton::RightThumb) && !select {
        p.speed = (p.speed + 1) % SPEEDS.len();
    }
    let mut speed = cm::Photo::of(&args.mod_options).speed * SPEEDS[p.speed];
    if input.keys.pressed(KeyCode::ShiftLeft) {
        speed *= 4.0;
    }
    if input.keys.pressed(KeyCode::ControlLeft) {
        speed *= 0.25;
    }
    // Moving and looking.
    let k = |c| input.key(c);
    let b = |c| input.pad_held(no_pad, c);
    let left = input.stick(no_pad, false);
    let mut mv = Vec3::new(k(KeyCode::KeyD) - k(KeyCode::KeyA) + left.x, k(KeyCode::KeyE) - k(KeyCode::KeyQ) + b(GamepadButton::RightTrigger) - b(GamepadButton::LeftTrigger), k(KeyCode::KeyW) - k(KeyCode::KeyS) + left.y);
    let mut look = input.stick(no_pad, true) * Vec2::new(-1.0, 1.0) * 1.8 * dt;
    if input.mouse.pressed(MouseButton::Right) {
        look += Vec2::new(-input.motion.delta.x, -input.motion.delta.y) * 0.003;
    }
    for v in script.take("move") {
        let n = Script::numbers(v);
        if let [x, y, z] = n[..] {
            // Metres, as one second at 1 m/s.
            mv = Vec3::new(x, y, z);
            let (mut yaw, mut pitch) = (cam.yaw, cam.pitch);
            let length = mv.length();
            fly(&mut t, &mut yaw, &mut pitch, p.roll, mv / length.max(1e-6), Vec2::ZERO, length, 1.0);
            mv = Vec3::ZERO;
        }
    }
    for v in script.take("turn") {
        if let [y, x] = Script::numbers(v)[..] {
            look += Vec2::new(y.to_radians(), x.to_radians());
        }
    }
    // The roll: Z and C, the D-pad's left and right.
    p.roll += (k(KeyCode::KeyC) - k(KeyCode::KeyZ) + b(GamepadButton::DPadRight) - b(GamepadButton::DPadLeft)) * 0.8 * dt;
    // The field of view: [ and ], the wheel, L2 and R2 (R2 narrower: in).
    let zoom = (k(KeyCode::BracketLeft) - k(KeyCode::BracketRight) + b(GamepadButton::LeftTrigger2) - b(GamepadButton::RightTrigger2)) * 0.5 * dt - input.wheel() * 0.035;
    p.fov = (p.fov + zoom).clamp(PHOTO_FOV.0, PHOTO_FOV.1);
    // The focus: the arrows up and down, the D-pad's.
    p.focus = (p.focus * 1.6_f32.powf((k(KeyCode::ArrowUp) - k(KeyCode::ArrowDown) + b(GamepadButton::DPadUp) - b(GamepadButton::DPadDown)) * dt)).clamp(0.2, 2000.0);
    // The aperture: Page Up and Page Down, Circle the next (wrapping).
    if input.keys.just_pressed(KeyCode::PageUp) {
        p.aperture = cm::aperture_step(p.aperture, 1);
    }
    if input.keys.just_pressed(KeyCode::PageDown) {
        p.aperture = cm::aperture_step(p.aperture, -1);
    }
    if input.pad_pressed(no_pad, GamepadButton::East) {
        p.aperture = if p.aperture >= cm::APERTURES[cm::APERTURES.len() - 1] { cm::APERTURES[0] } else { cm::aperture_step(p.aperture, 1) };
    }
    if input.keys.just_pressed(KeyCode::KeyF) || input.pad_pressed(no_pad, GamepadButton::West) || script.has("dof") {
        p.dof = !p.dof;
    }
    if input.keys.just_pressed(KeyCode::KeyH) || script.has("hide") {
        p.quiet = !p.quiet;
    }
    // Back to level, the angle photo mode opened with, the focus on your rider.
    let reset = input.keys.just_pressed(KeyCode::KeyX) || input.pad_pressed(no_pad, GamepadButton::North);
    if reset {
        p.roll = 0.0;
        p.fov = p.opened_fov;
    }
    for v in script.take("fov") {
        p.fov = v.parse::<f32>().map_or(p.fov, |d| d.to_radians().clamp(PHOTO_FOV.0, PHOTO_FOV.1));
    }
    for v in script.take("roll") {
        p.roll = v.parse::<f32>().map_or(p.roll, f32::to_radians);
    }
    for v in script.take("aperture") {
        p.aperture = v.parse().unwrap_or(p.aperture);
    }
    let (mut yaw, mut pitch) = (cam.yaw, cam.pitch);
    fly(&mut t, &mut yaw, &mut pitch, p.roll, mv, look, speed, dt);
    (cam.yaw, cam.pitch) = (yaw, pitch);
    if (reset || input.keys.just_pressed(KeyCode::KeyT) || script.has("focus-rider"))
        && let Some(h) = ride.as_ref().and_then(|r| hips(r, 0))
    {
        p.focus = (h - t.translation).dot(t.forward().as_vec3()).max(0.2);
    }
    for v in script.take("focus") {
        p.focus = v.parse().unwrap_or(p.focus);
    }
    if let Some((_, _, near, far)) = crate::render::projection::planes(&projection) {
        crate::render::projection::set(&mut projection, p.fov, near, far);
    }
    if p.dof {
        commands.entity(e).insert(PhotoDof);
    } else {
        commands.entity(e).remove::<PhotoDof>();
    }
    // A picture: the window's, the status line off for it.
    if input.keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]) || input.pad_pressed(no_pad, GamepadButton::South) || script.has("shot") {
        let dir = PathBuf::from("screenshots");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            warn!("photo mode: {}: {e}", dir.display());
        }
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        p.shots += 1;
        let path = dir.join(format!("photo-{stamp}-{:02}.png", p.shots));
        info!("photo mode: saving {}", path.display());
        p.last = path.display().to_string();
        p.hide_frames = 3;
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
}

/// Photo mode opens: the game frozen (not in the `online` mod's free ride
/// together, `through`: the riders ride on, ours braking), the camera
/// taken from whatever drove it (kept to put back), its angle and the
/// focus on your rider.
#[allow(clippy::too_many_arguments)]
fn open(commands: &mut Commands, args: &Args, photo: &mut Photo, inspect: &mut Inspect, virt: &mut Time<Virtual>, cams: &mut MainCam, ride: Option<&Ride>, through: bool) {
    let Some((e, t, projection, fly, inspecting, chase, _)) = cams.iter_mut().next() else { return };
    let o = cm::Photo::of(&args.mod_options);
    let fov = crate::render::projection::planes(&projection).map_or(std::f32::consts::FRAC_PI_4, |p| p.0);
    let froze = !inspect.frozen && !through;
    let kept = Kept { transform: *t, projection: projection.clone(), chase, fly: fly.map(|f| (f.yaw, f.pitch, f.speed)), inspect: inspecting.copied(), inspect_on: inspect.camera, froze };
    if !through {
        inspect.set_frozen(virt, true);
    }
    inspect.photo = true;
    inspect.camera = false;
    let (yaw, pitch) = yaw_pitch(&t);
    let focus = ride.and_then(|r| hips(r, 0)).map_or(10.0, |h| (h - t.translation).dot(t.forward().as_vec3()).max(0.2));
    commands.entity(e).remove::<(ChaseCam, FlyCam, InspectCam)>().insert(PhotoCam { yaw, pitch });
    *photo = Photo { on: true, kept: Some(kept), roll: 0.0, fov, opened_fov: fov, dof: o.dof, bokeh: o.bokeh, focus, aperture: o.aperture, speed: 0, shots: photo.shots, hide_frames: 0, quiet: false, hud_out: photo.hud_out, last: String::new() };
    info!("photo mode on");
}

/// Photo mode closes: the camera as it was, the game going on if photo
/// mode froze it.
fn close(commands: &mut Commands, photo: &mut Photo, inspect: &mut Inspect, virt: &mut Time<Virtual>, cams: &mut MainCam) {
    photo.on = false;
    inspect.photo = false;
    let Some(kept) = photo.kept.take() else { return };
    inspect.camera = kept.inspect_on;
    if kept.froze {
        inspect.set_frozen(virt, false);
    }
    if let Some((e, mut t, mut projection, ..)) = cams.iter_mut().next() {
        *t = kept.transform;
        *projection = kept.projection;
        let mut entity = commands.entity(e);
        entity.remove::<(PhotoCam, PhotoDof)>();
        if kept.chase {
            entity.insert(ChaseCam);
        }
        if let Some((yaw, pitch, speed)) = kept.fly {
            entity.insert(FlyCam { yaw, pitch, speed });
        }
        if let Some(i) = kept.inspect {
            entity.insert(i);
        }
    }
    info!("photo mode off");
}

/// The HUD, the mods' label and the status line as photo mode and the
/// replay camera want them; the depth of field's source.
#[allow(clippy::too_many_arguments)]
fn show(
    args: Res<Args>,
    mut photo: ResMut<Photo>,
    replay: Res<ReplayCam>,
    ride: Option<Res<Ride>>,
    mut hud: Query<&mut Camera, With<crate::ui::hud::HudCamera>>,
    mut labels: Query<&mut Visibility, (With<crate::mods::Label>, Without<CameraText>)>,
    mut text: Query<(&mut Text, &mut Visibility), With<CameraText>>,
) {
    if !crate::mods::on(&args, Mod::PhotoMode) && !crate::mods::on(&args, Mod::ReplayCamera) && !photo.on && !photo.hud_out {
        return;
    }
    let on = photo.on;
    for mut c in &mut hud {
        if c.is_active == on {
            c.is_active = !on;
        }
    }
    photo.hud_out = on;
    for mut v in &mut labels {
        v.set_if_neq(if on { Visibility::Hidden } else { Visibility::Inherited });
    }
    let p = &mut *photo;
    let line = if on {
        let dof = if p.dof { format!("depth of field f/{} at {:.1} m{}", p.aperture, p.focus, if p.bokeh { " (bokeh)" } else { "" }) } else { "depth of field off".into() };
        let saved = if p.last.is_empty() { String::new() } else { format!("
saved {}", p.last) };
        // ASCII only: the UI font has no arrows or dots.
        format!(
            "PHOTO  fov {:.0} deg  roll {:.0} deg  {dof}  speed x{}
WASD, left stick: move | Q/E, L1/R1: down/up | right drag, right stick: look | Z/C, D-pad left/right: roll | [ ], wheel, L2/R2: fov
Up/Down, D-pad up/down: focus | T: focus on rider | PgUp/PgDn, Circle: aperture | F, Square: depth of field | X, Triangle: reset | R3: speed | H: hide
Enter, Cross: save picture | ` Esc, Start, Select+R3: leave{saved}",
            p.fov.to_degrees(),
            p.roll.to_degrees(),
            SPEEDS[p.speed]
        )
    } else if replay.mode != Mode::Game {
        let who = ride.as_ref().and_then(|r| r.names.get(replay.rider)).map_or("?", String::as_str);
        match replay.mode {
            Mode::Orbit => format!("replay camera: orbit, rider {} ({who})
0, Select: next camera | 8/9, D-pad left/right: rider
right drag, right stick: orbit | wheel, left stick: zoom", replay.rider),
            _ => "replay camera: free
0, Select: next camera | WASD, left stick: move
PgUp/PgDn, R2/L2: up/down | right drag, right stick: look".into(),
        }
    } else {
        String::new()
    };
    let shown = !line.is_empty() && p.hide_frames == 0 && !(on && p.quiet);
    p.hide_frames = p.hide_frames.saturating_sub(1);
    for (mut t, mut v) in &mut text {
        if t.0 != line {
            t.0.clone_from(&line);
        }
        v.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// The depth of field's source entity ([`DofSource`]): Bevy's settings and
/// a perspective at the photo camera's angle, which Bevy's extraction
/// makes the uniform of; there while photo mode's depth of field is on.
fn dof_source(mut commands: Commands, photo: Res<Photo>, mut sources: Query<(Entity, &mut DepthOfField, &mut Projection), With<DofSource>>) {
    let want = photo.on && photo.dof;
    if !want {
        for (e, ..) in &sources {
            commands.entity(e).despawn();
        }
        return;
    }
    let dof = DepthOfField {
        mode: if photo.bokeh { DepthOfFieldMode::Bokeh } else { DepthOfFieldMode::Gaussian },
        focal_distance: photo.focus,
        aperture_f_stops: photo.aperture,
        max_depth: 3000.0,
        ..default()
    };
    let projection = Projection::Perspective(PerspectiveProjection { fov: photo.fov, ..default() });
    match sources.iter_mut().next() {
        Some((_, mut d, mut p)) => {
            *d = dof;
            *p = projection;
        }
        None => {
            commands.spawn((DofSource, dof, projection));
        }
    }
}

/// In the render world: the source's depth of field (as Bevy's extraction
/// left it) given to the camera photo mode draws with, and taken back
/// when it no longer is.
fn give_dof(mut commands: Commands, cams: DofCams, sources: Extract<Query<RenderEntity, With<DofSource>>>, dofs: Query<(&DepthOfField, &DepthOfFieldUniform)>, mut given: Local<Vec<Entity>>) {
    let source = sources.iter().next().and_then(|e| dofs.get(e).ok()).map(|(d, u)| (*d, *u));
    let mut now = Vec::new();
    for (e, wants) in &cams {
        if let (true, Some((d, u))) = (wants, source) {
            commands.entity(e).insert((d, u));
            now.push(e);
        }
    }
    for e in given.drain(..).filter(|e| !now.contains(e)) {
        if let Ok(mut entity) = commands.get_entity(e) {
            entity.remove::<<DepthOfField as SyncComponent>::Target>();
        }
    }
    *given = now;
}

/// The replay camera's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    /// The game's replay cameras.
    #[default]
    Game,
    /// The inspection camera's orbit about [`ReplayCam::rider`].
    Orbit,
    /// A free camera ([`ReplayFree`]).
    Free,
}

/// The replay camera's state.
#[derive(Resource, Default)]
pub struct ReplayCam {
    mode: Mode,
    rider: usize,
    /// The inspection camera was put on for the orbit (to put off after).
    orbiting: bool,
    /// The orbit's first frame is still to set its distance.
    fresh: bool,
}

/// The replay's free camera.
#[derive(Component, Debug, Clone, Copy)]
pub struct ReplayFree {
    yaw: f32,
    pitch: f32,
}

/// `replay-camera`: 0 or Select steps the replay's camera (the game's, the
/// orbit, free), only while a replay plays; back to the game's when it
/// stops.
#[allow(clippy::too_many_arguments)]
fn replay_camera(
    mut commands: Commands,
    args: Res<Args>,
    input: Input,
    script: Res<Script>,
    mut state: ResMut<ReplayCam>,
    mut inspect: ResMut<Inspect>,
    (ride, replay): (Option<Res<Ride>>, Option<Res<crate::game_replay::GameReplay>>),
    mut cams: ReplayCams,
    mut orbits: Query<&mut InspectCam>,
) {
    if !crate::mods::on(&args, Mod::ReplayCamera) && state.mode == Mode::Game {
        return;
    }
    let (Some(ride), Some(replay)) = (ride, replay) else { return };
    let no_pad = args.no_pad;
    let playing = replay.replay.playing() && crate::mods::on(&args, Mod::ReplayCamera);
    let lthumb = input.pad_held(no_pad, GamepadButton::LeftThumb) > 0.0;
    let mut mode = state.mode;
    if playing && (input.keys.just_pressed(KeyCode::Digit0) || input.pad_pressed(no_pad, GamepadButton::Select) && !lthumb) {
        mode = match mode {
            Mode::Game => Mode::Orbit,
            Mode::Orbit => Mode::Free,
            Mode::Free => Mode::Game,
        };
    }
    for v in script.take("replay") {
        mode = match v {
            "orbit" => Mode::Orbit,
            "free" => Mode::Free,
            _ => Mode::Game,
        };
    }
    if !playing {
        mode = Mode::Game;
    }
    if mode != state.mode {
        info!("replay camera: {mode:?}");
        state.fresh = mode == Mode::Orbit;
        state.mode = mode;
    }
    let n = ride.race.racers.len().max(1);
    let step = i32::from(input.keys.just_pressed(KeyCode::Digit9) || input.pad_pressed(no_pad, GamepadButton::DPadRight)) - i32::from(input.keys.just_pressed(KeyCode::Digit8) || input.pad_pressed(no_pad, GamepadButton::DPadLeft));
    state.rider = (state.rider as i32 + step).rem_euclid(n as i32) as usize;
    for v in script.take("rider") {
        state.rider = v.parse::<usize>().map_or(state.rider, |r| r % n);
    }
    // The inspection camera on for the orbit, off otherwise (if put on here).
    let orbit = state.mode == Mode::Orbit;
    if orbit && !inspect.camera {
        inspect.camera = true;
        state.orbiting = true;
    } else if !orbit && state.orbiting {
        inspect.camera = false;
        state.orbiting = false;
    }
    let dt = input.dt();
    for (e, mut t, chase, inspecting, free) in &mut cams {
        match (state.mode, free) {
            (Mode::Free, Some(mut f)) => {
                let left = input.stick(no_pad, false);
                let (k, b) = (|c| input.key(c), |c| input.pad_held(no_pad, c));
                let mv = Vec3::new(k(KeyCode::KeyD) - k(KeyCode::KeyA) + left.x, k(KeyCode::PageUp) - k(KeyCode::PageDown) + b(GamepadButton::RightTrigger2) - b(GamepadButton::LeftTrigger2), k(KeyCode::KeyW) - k(KeyCode::KeyS) + left.y);
                let mut look = input.stick(no_pad, true) * Vec2::new(-1.0, 1.0) * 1.8 * dt;
                if input.mouse.pressed(MouseButton::Right) {
                    look += Vec2::new(-input.motion.delta.x, -input.motion.delta.y) * 0.003;
                }
                let speed = 8.0 * if input.keys.pressed(KeyCode::ShiftLeft) { 4.0 } else if input.keys.pressed(KeyCode::ControlLeft) { 0.25 } else { 1.0 };
                let (mut yaw, mut pitch) = (f.yaw, f.pitch);
                fly(&mut t, &mut yaw, &mut pitch, 0.0, mv, look, speed, dt);
                (f.yaw, f.pitch) = (yaw, pitch);
            }
            // Free wanted: from the chase camera once the orbit has let go.
            (Mode::Free, None) if chase && !inspecting => {
                let (yaw, pitch) = yaw_pitch(&t);
                commands.entity(e).remove::<ChaseCam>().insert(ReplayFree { yaw, pitch });
            }
            (Mode::Free, None) => {}
            // Anything else: the free camera given back to the chase.
            (_, Some(_)) => {
                commands.entity(e).remove::<ReplayFree>().insert(ChaseCam);
            }
            (_, None) => {}
        }
    }
    if orbit {
        let o = cm::ReplayCamera::of(&args.mod_options);
        let fresh = std::mem::take(&mut state.fresh);
        let mut seen = false;
        for mut cam in &mut orbits {
            seen = true;
            if fresh {
                cam.dist = o.distance;
                cam.world = !o.heading;
                cam.pan = Vec3::ZERO;
            }
            cam.target = state.rider;
            let right = input.stick(no_pad, true);
            cam.yaw -= right.x * 1.8 * dt;
            cam.pitch = (cam.pitch + right.y * 1.8 * dt).clamp(-1.5, 1.5);
            cam.dist = (cam.dist * 3.0_f32.powf(-input.stick(no_pad, false).y * dt)).clamp(0.5, 80.0);
            for v in script.take("orbit") {
                if let [yaw, pitch, dist] = Script::numbers(v)[..] {
                    (cam.yaw, cam.pitch, cam.dist) = (yaw.to_radians(), pitch.to_radians(), dist);
                }
            }
        }
        // The inspection camera comes on next frame: set it up then.
        state.fresh |= fresh && !seen;
    }
}
