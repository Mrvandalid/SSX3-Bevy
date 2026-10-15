//! `--anim <rider>`: an animation viewer. One rider on a board on a snow
//! plane, without loading the mountain, so it starts in a moment; `--clip N`
//! picks the first clip.
//!
//! Two modes (Tab switches):
//! - **Clip**: browse `basic.afl`. Left/Right step a clip, Up/Down ten, Space
//!   pauses, `,`/`.` step a frame while paused, `[`/`]` halve or double the
//!   speed, Home restarts the clip.
//! - **State**: the riding states drive the animation as in a race
//!   ([`crate::ride::pick_motion`]): hold A/D to steer left/right (the lean
//!   follows as the game's does, at riding speed), Space to crouch, toggle J
//!   for the air. Clips crossfade as they do riding.
//!
//! I toggles the leg IK that holds the feet on the board, M plays the clips
//! mirrored (as a goofy rider, or riding switch, does; goofy riders start
//! so, `--mirror` the other way). The camera orbits
//! with the right mouse button and zooms with the wheel; 1–4 look from the
//! front (toe side), the nose, the back (heel side) and the tail.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use crate::mode::RaceCommands;

use crate::Args;
use crate::rider::{Animation, BoardPose, Clips, Lean, Playing, Rider};
use ssx3_rider::anim::Inputs;

pub struct AnimViewerPlugin;

impl Plugin for AnimViewerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (viewer_input.before(crate::rider::animate), (plant, orbit, hud).after(crate::rider::animate)).in_set(crate::mode::RaceSystems));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Clip,
    State,
}

/// The viewer's state; its presence also tells [`crate::rider::animate`] to
/// leave the arrow keys alone and play at [`Viewer::speed`].
#[derive(Resource)]
pub struct Viewer {
    pub mode: Mode,
    pub speed: f32,
    pub ik: bool,
    /// Clips play mirrored.
    pub mirror: bool,
    /// State mode: the stick (−1 left to 1 right), the lean following it,
    /// seconds not yet stepped (it steps at 60 Hz), crouch and air.
    pub stick: f32,
    pub lean: ssx3_rider::lean::Lean,
    pub unstepped: f32,
    pub crouch: bool,
    pub air: bool,
}

/// The speed the viewer's lean assumes (cm/s): riding, above the speed that
/// shrinks the lean.
const VIEWER_SPEED: f32 = 2000.0;

#[derive(Component)]
struct ViewerRider;

#[derive(Component)]
struct ViewerHud;

#[derive(Component)]
struct ViewerBoard;

#[derive(Component)]
struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

/// Spawns the plane, the rider on a board, the camera, the HUD.
#[allow(clippy::too_many_arguments)]
pub fn setup(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    rider_materials: &mut Assets<crate::render::gs::RiderMaterial>,
    images: &mut Assets<Image>,
    bindposes: &mut Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>,
    args: &Args,
    rider: &str,
) {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(40.0, 40.0))),
        // Linear numbers, as the frame keeps the values it's given
        // (`gs::gs_compositing`): shown as these 8-bit values.
        MeshMaterial3d(materials.add(StandardMaterial { base_color: Color::linear_rgb(0.92, 0.94, 0.98), unlit: true, ..default() })),
    ));
    // A line along the board's length, to judge leans against.
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(6.0, 0.002, 0.02))),
        MeshMaterial3d(materials.add(StandardMaterial { base_color: Color::linear_rgb(0.9, 0.3, 0.2), unlit: true, ..default() })),
        Transform::from_xyz(0.0, 0.001, 0.0),
    ));
    match crate::rider::spawn(commands, meshes, rider_materials, images, bindposes, extracted, rider, Vec3::ZERO, Vec3::Z) {
        Ok((root, _)) => {
            let start = Playing { clip: args.clip.unwrap_or(0), looping: true, ..Playing::default() };
            let mut anim = ssx3_rider::anim::Clips::default();
            anim.current = start;
            commands.entity(root).insert((ViewerRider, Clips { anim, external: false }, Lean::default()));
        }
        Err(e) => error!("rider {rider}: {e}"),
    }
    if let Ok(pieces) = crate::rider::board(meshes, rider_materials, images, extracted, rider, None) {
        // Placed with the rider in `plant`.
        commands.spawn((Transform::default(), Visibility::default(), ViewerBoard)).with_children(|c| {
            for (mesh, material) in pieces {
                c.spawn((Mesh3d(mesh), MeshMaterial3d(material)));
            }
        });
    }
    let orbit = Orbit { yaw: 0.0, pitch: 0.25, distance: 3.2 };
    commands.spawn((Camera3d::default(), crate::render::gs::gs_compositing(), orbit_transform(&orbit), orbit, bevy::core_pipeline::tonemapping::Tonemapping::None));
    commands.spawn((
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(16.0), ..default() },
        TextColor(Color::srgb(0.1, 0.1, 0.15)),
        Node { position_type: PositionType::Absolute, top: Val::Px(8.0), left: Val::Px(10.0), ..default() },
        ViewerHud,
    ));
    commands.insert_race_resource(Viewer { mode: Mode::Clip, speed: 1.0, ik: true, mirror: args.mirror != ssx3_rider::board::goofy(crate::rider::base_of(rider)), stick: 0.0, lean: default(), unstepped: 0.0, crouch: false, air: false });
}

/// The camera at `o`, looking at the rider's waist. Yaw 0 looks at the toe side.
fn orbit_transform(o: &Orbit) -> Transform {
    let target = Vec3::Y * 0.8;
    let dir = Vec3::new(o.yaw.sin() * o.pitch.cos(), o.pitch.sin(), o.yaw.cos() * o.pitch.cos());
    Transform::from_translation(target + dir * o.distance).looking_at(target, Vec3::Y)
}

fn viewer_input(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    viewer: Option<ResMut<Viewer>>,
    anim: Option<ResMut<Animation>>,
    mut riders: Query<(&mut Clips, &mut Lean), With<ViewerRider>>,
) {
    let (Some(mut v), Some(mut anim)) = (viewer, anim) else { return };
    if v.mode == Mode::Clip && keys.just_pressed(KeyCode::Space) {
        anim.paused = !anim.paused;
    }
    let Ok(bank) = ssx3_formats::rider::afl::parse(&anim.data) else { return };
    let count = bank.clips.len() as isize;
    if keys.just_pressed(KeyCode::Tab) {
        v.mode = if v.mode == Mode::Clip { Mode::State } else { Mode::Clip };
    }
    if keys.just_pressed(KeyCode::KeyI) {
        v.ik = !v.ik;
    }
    if keys.just_pressed(KeyCode::KeyM) {
        v.mirror = !v.mirror;
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        v.speed = (v.speed * 0.5).max(1.0 / 16.0);
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        v.speed = (v.speed * 2.0).min(4.0);
    }
    for (mut c, mut lean) in &mut riders {
        // The viewer's mirror takes what plays at once (a viewer's aid: in
        // the game a motion keeps the flag it started with).
        c.mirror = v.mirror;
        c.current.mirror = v.mirror;
        for f in &mut c.fading {
            f.playing.mirror = v.mirror;
        }
        match v.mode {
            Mode::Clip => {
                let step = [(KeyCode::ArrowRight, 1), (KeyCode::ArrowLeft, -1), (KeyCode::ArrowUp, 10), (KeyCode::ArrowDown, -10)]
                    .iter()
                    .filter(|(k, _)| keys.just_pressed(*k))
                    .map(|(_, d)| *d)
                    .sum::<isize>();
                if step != 0 || keys.just_pressed(KeyCode::Home) {
                    let clip = (c.current.clip as isize + step).rem_euclid(count) as usize;
                    let mut anim = ssx3_rider::anim::Clips::default();
                    anim.current = Playing { clip, looping: true, mirror: v.mirror, ..Playing::default() };
                    anim.mirror = v.mirror;
                    *c = Clips { anim, external: false };
                }
                // Frame steps while paused (Space pauses: `speed` 0 keeps the time).
                let frame = 1.0 / ssx3_formats::rider::afl::FPS;
                if keys.just_pressed(KeyCode::Period) {
                    c.current.time += frame;
                }
                if keys.just_pressed(KeyCode::Comma) {
                    c.current.time = (c.current.time - frame).max(0.0);
                }
                *lean = Lean(Inputs { mirror: v.mirror, ..Inputs::default() });
            }
            Mode::State => {
                v.stick = f32::from(u8::from(keys.pressed(KeyCode::KeyD))) - f32::from(u8::from(keys.pressed(KeyCode::KeyA)));
                v.crouch = keys.pressed(KeyCode::Space);
                if keys.just_pressed(KeyCode::KeyJ) {
                    v.air = !v.air;
                }
                v.unstepped += time.delta_secs() * v.speed;
                while v.unstepped >= ssx3_race::sim::DT {
                    v.unstepped -= ssx3_race::sim::DT;
                    let (stick, crouch, air) = (v.stick, v.crouch, v.air);
                    if air {
                        v.lean.release(0);
                        v.lean.coast();
                    } else {
                        v.lean.ride(stick, VIEWER_SPEED, crouch, if crouch { ssx3_rider::lean::AnimAim::Rest } else { ssx3_rider::lean::AnimAim::Lean }, 0);
                    }
                }
                let state = crate::ride::RideState { air: v.air, charging: v.crouch && !v.air, speed: VIEWER_SPEED, anim_lean: v.lean.anim, ..default() };
                let (motion, fade) = crate::ride::pick_motion(state, &c.current);
                c.start(motion, fade);
                *lean = Lean(Inputs { tilt: v.lean.value, anim: v.lean.anim, mirror: v.mirror, ..Inputs::default() });
            }
        }
    }
}

/// Poses the rider on the board as riding does (`Rider::pose_on_board`, the
/// nose along Bevy +X): in state mode the lean tilts the rider and the air
/// lowers the board's ground alignment to 0.7; I toggles the leg IK.
fn plant(
    viewer: Option<Res<Viewer>>,
    mut riders: Query<(Entity, &Rider, &mut BoardPose), With<ViewerRider>>,
    boards: Query<Entity, With<ViewerBoard>>,
    mut transforms: Query<&mut Transform>,
) {
    let Some(v) = viewer else { return };
    for (root, rider, mut board) in &mut riders {
        let lean = if v.mode == Mode::State { v.lean.value } else { 0.0 };
        let align = if v.mode == Mode::State && v.air { 0.7 } else { 1.0 };
        let (turn, stand) = ssx3_rider::pose::tilts(lean, 0.0, 0.0);
        let tilt = rider.pose_on_board(&mut board, turn, stand, Vec3::Z, align, Vec3::ZERO, 0.0, if v.ik { 1.0 } else { 0.0 }, &mut transforms);
        let (nose, up) = (Vec3::X, Vec3::Y);
        let side = nose.cross(up);
        let axes = Mat3::from_cols(side, nose, up) * (0.01 * crate::ride::SCALE);
        let shift = -side * (0.01 * crate::ride::SCALE * crate::rider::LEAN_SHIFT * lean);
        let base = Mat4::from_cols(axes.x_axis.extend(0.0), axes.y_axis.extend(0.0), axes.z_axis.extend(0.0), shift.extend(1.0)) * tilt;
        if let Ok(mut t) = transforms.get_mut(root) {
            *t = Transform::from_matrix(base);
        }
        let board_m = base * board.board_matrix(&rider.board_bind);
        for b in &boards {
            if let Ok(mut t) = transforms.get_mut(b) {
                *t = Transform::from_matrix(board_m);
            }
        }
    }
}

fn orbit(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut cams: Query<(&mut Orbit, &mut Transform)>,
) {
    for (mut o, mut t) in &mut cams {
        if buttons.pressed(MouseButton::Right) {
            o.yaw -= motion.delta.x * 0.005;
            o.pitch = (o.pitch + motion.delta.y * 0.005).clamp(-0.2, 1.4);
        }
        o.distance = (o.distance * (1.0 - scroll.delta.y * 0.1)).clamp(0.8, 20.0);
        for (k, yaw) in [(KeyCode::Digit1, 0.0), (KeyCode::Digit2, std::f32::consts::FRAC_PI_2), (KeyCode::Digit3, std::f32::consts::PI), (KeyCode::Digit4, -std::f32::consts::FRAC_PI_2)] {
            if keys.just_pressed(k) {
                o.yaw = yaw;
                o.pitch = 0.15;
            }
        }
        *t = orbit_transform(&o);
    }
}

fn hud(viewer: Option<Res<Viewer>>, anim: Option<Res<Animation>>, riders: Query<&Clips, With<ViewerRider>>, mut text: Query<&mut Text, With<ViewerHud>>) {
    let (Some(v), Some(anim)) = (viewer, anim) else { return };
    let Ok(bank) = ssx3_formats::rider::afl::parse(&anim.data) else { return };
    let Some(c) = riders.iter().next() else { return };
    let clip = &bank.clips[c.current.clip.min(bank.clips.len() - 1)];
    let frames = f32::from(clip.frames.max(1));
    let frame = (c.current.time * ssx3_formats::rider::afl::FPS) % frames;
    let name = crate::ride::clip_name(c.current.clip).map_or(String::new(), |n| format!("  ({n})"));
    let state = match v.mode {
        Mode::Clip => "Left/Right clip, Up/Down +/-10, Space pause, ,/. frame, [/] speed, Home restart".to_string(),
        Mode::State => {
            let blend = c.current.blend.map_or(String::new(), |m| {
                let (a, b, w) = m.pair(&Inputs { tilt: v.lean.value, anim: v.lean.anim, ..Inputs::default() });
                format!("   blend {a} {:.0}% + {b} {:.0}%", 100.0 * w, 100.0 * (1.0 - w))
            });
            format!("lean {:+.2}  animation lean {:+.2}{blend}  crouch {}  air {}   (A/D steer, Space crouch, J air)", v.lean.value, v.lean.anim, v.crouch, v.air)
        }
    };
    let fading = c.fading.first().map_or(String::new(), |f| format!("   fading from {} ({:.0}% in, {} fading)", f.playing.clip, 100.0 * c.weight, c.fading.len()));
    for mut t in &mut text {
        t.0 = format!(
            "{:?} mode (Tab)   clip {} / {}{name}   hash {:#010x}   frame {:>5.1} / {}   speed {}x{}   IK {} (I)\n{state}{fading}\nCamera: right mouse orbit, wheel zoom, 1-4 front/nose/back/tail",
            v.mode,
            c.current.clip,
            bank.clips.len(),
            clip.hash,
            frame,
            clip.frames,
            v.speed,
            if anim.paused { " (paused)" } else { "" },
            if v.ik { "on" } else { "off" },
        );
    }
}
