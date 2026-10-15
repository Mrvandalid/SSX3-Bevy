//! A free-flying camera: hold the right mouse button to look, WASD to move,
//! Q/E down/up, Shift for ×10 speed, Ctrl for ×0.1; `-` and `=` halve and
//! double the far plane ([`ViewerFar`]).

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;

pub struct FlyCamPlugin;

impl Plugin for FlyCamPlugin {
    fn build(&self, app: &mut App) {
        let args = app.world().resource::<crate::Args>();
        let far = crate::render::projection::viewer_far(args, args.ride.is_some());
        app.insert_resource(ViewerFar(far)).add_systems(Update, (fly, adjust_far).in_set(crate::mode::RaceSystems));
    }
}

/// The free camera's far plane (metres): nothing past it is drawn, and the
/// meshes wholly beyond it are culled.
#[derive(Resource)]
pub struct ViewerFar(pub f32);

/// `-` and `=` halve and double the far plane, from 25 m to the whole
/// mountain.
fn adjust_far(keys: Res<ButtonInput<KeyCode>>, mut far: ResMut<ViewerFar>, mut cameras: Query<&mut Projection, With<FlyCam>>) {
    let halve = keys.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]);
    let double = keys.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]);
    if !(halve || double) {
        return;
    }
    far.0 = (if halve { far.0 / 2.0 } else { far.0 * 2.0 }).clamp(25.0, 40_000.0);
    info!("far plane {:.0} m", far.0);
    for mut projection in &mut cameras {
        if let Projection::Custom(c) = &mut *projection
            && let Some(p) = c.get_mut::<crate::render::projection::Clipped>()
        {
            p.far = far.0;
        }
    }
}

/// Marks the camera the controls move. `yaw`/`pitch` in radians.
#[derive(Component)]
pub struct FlyCam {
    pub yaw: f32,
    pub pitch: f32,
    /// Metres per second.
    pub speed: f32,
}

impl FlyCam {
    /// A camera at `from` looking at `to`.
    pub fn looking_at(from: Vec3, to: Vec3) -> (Self, Transform) {
        let d = (to - from).normalize_or(Vec3::NEG_Z);
        let yaw = (-d.x).atan2(-d.z);
        let pitch = d.y.clamp(-1.0, 1.0).asin();
        let cam = FlyCam { yaw, pitch, speed: 60.0 };
        let transform = Transform::from_translation(from).with_rotation(cam.rotation());
        (cam, transform)
    }

    fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }
}

/// By real time: it flies while the game is frozen or slowed
/// (`crate::ui::inspect`).
fn fly(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    mut query: Query<(&mut FlyCam, &mut Transform)>,
) {
    for (mut cam, mut transform) in &mut query {
        if buttons.pressed(MouseButton::Right) {
            cam.yaw -= motion.delta.x * 0.003;
            cam.pitch = (cam.pitch - motion.delta.y * 0.003).clamp(-1.54, 1.54);
            transform.rotation = cam.rotation();
        }
        let mut dir = Vec3::ZERO;
        let (fwd, right) = (transform.forward().as_vec3(), transform.right().as_vec3());
        for (key, v) in [
            (KeyCode::KeyW, fwd),
            (KeyCode::KeyS, -fwd),
            (KeyCode::KeyD, right),
            (KeyCode::KeyA, -right),
            (KeyCode::KeyE, Vec3::Y),
            (KeyCode::KeyQ, -Vec3::Y),
        ] {
            if keys.pressed(key) {
                dir += v;
            }
        }
        let mut speed = cam.speed;
        if keys.pressed(KeyCode::ShiftLeft) {
            speed *= 10.0;
        }
        if keys.pressed(KeyCode::ControlLeft) {
            speed *= 0.1;
        }
        transform.translation += dir.normalize_or_zero() * speed * time.delta_secs().min(crate::ui::inspect::MAX_DT);
    }
}
