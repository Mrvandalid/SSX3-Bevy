//! A free-flying camera: hold the right mouse button to look, WASD to move,
//! Q/E down/up, Shift for ×10 speed, Ctrl for ×0.1.

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;

pub struct FlyCamPlugin;

impl Plugin for FlyCamPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fly);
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

fn fly(
    time: Res<Time>,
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
        transform.translation += dir.normalize_or_zero() * speed * time.delta_secs();
    }
}
