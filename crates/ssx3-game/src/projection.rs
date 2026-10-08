//! The chase camera's projection: the game's planes (`ssx3_ride::camera`,
//! `Camera::near`, `far`), with nothing drawn past the far plane. Bevy's
//! own perspective has no far plane in its matrix (it only culls whole
//! meshes beyond it, and the terrain is a few meshes over the whole
//! mountain), so this one keeps Bevy's reversed depth but finite: depth 1
//! at the near plane, 0 at the far, and the GPU clips beyond.

use bevy::camera::{CameraProjection, PerspectiveProjection, Projection, SubCameraView};
use bevy::math::{Mat4, Vec3A};

/// A perspective with both planes (metres; the field of view vertical).
#[derive(Debug, Clone)]
pub struct Clipped {
    pub fov: f32,
    pub aspect_ratio: f32,
    pub near: f32,
    pub far: f32,
}

impl Clipped {
    fn perspective(&self) -> PerspectiveProjection {
        PerspectiveProjection { fov: self.fov, aspect_ratio: self.aspect_ratio, near: self.near, far: self.far, ..Default::default() }
    }
}

impl CameraProjection for Clipped {
    fn get_clip_from_view(&self) -> Mat4 {
        // The planes swapped: reversed depth.
        Mat4::perspective_rh(self.fov, self.aspect_ratio, self.far, self.near)
    }

    fn get_clip_from_view_for_sub(&self, _sub_view: &SubCameraView) -> Mat4 {
        self.get_clip_from_view()
    }

    fn update(&mut self, width: f32, height: f32) {
        if width > 0.0 && height > 0.0 {
            self.aspect_ratio = width / height;
        }
    }

    fn far(&self) -> f32 {
        self.far
    }

    fn get_frustum_corners(&self, z_near: f32, z_far: f32) -> [Vec3A; 8] {
        self.perspective().get_frustum_corners(z_near, z_far)
    }
}

/// The viewer's own projection, for the free camera: near 20 cm, far at
/// `far` metres ([`crate::flycam::ViewerFar`]), clipped there and the meshes
/// wholly beyond it culled.
pub fn viewer(far: f32) -> Projection {
    Projection::custom(Clipped { fov: std::f32::consts::FRAC_PI_4, aspect_ratio: 1.0, near: 0.2, far })
}

/// The far plane the viewer starts with: `--far`, else the game's (300 m,
/// `ssx3_ride::camera::ONE_PLAYER`) for a view of a course (`--follow`,
/// `--at`, `--ride`), else the whole mountain.
pub fn viewer_far(args: &crate::Args) -> f32 {
    args.far.unwrap_or(if args.follow.is_some() || args.at.is_some() || args.ride.is_some() { ssx3_ride::camera::ONE_PLAYER.far / 100.0 } else { 40_000.0 })
}

/// The vertical field of view and aspect ratio of either.
pub fn fov_aspect(projection: &Projection) -> Option<(f32, f32)> {
    match projection {
        Projection::Perspective(p) => Some((p.fov, p.aspect_ratio)),
        Projection::Custom(c) => c.get::<Clipped>().map(|p| (p.fov, p.aspect_ratio)),
        _ => None,
    }
}

/// Puts the chase camera's view on `projection`: the vertical field of view
/// and the planes (metres), keeping its aspect ratio.
pub fn set(projection: &mut Projection, fov: f32, near: f32, far: f32) {
    if let Projection::Custom(c) = projection
        && let Some(p) = c.get_mut::<Clipped>()
    {
        (p.fov, p.near, p.far) = (fov, near, far);
        return;
    }
    let aspect_ratio = fov_aspect(projection).map_or(1.0, |(_, a)| a);
    *projection = Projection::custom(Clipped { fov, aspect_ratio, near, far });
}
