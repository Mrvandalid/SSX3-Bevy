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

/// The vertical field of view, aspect ratio and planes (metres) of either.
pub fn planes(projection: &Projection) -> Option<(f32, f32, f32, f32)> {
    match projection {
        Projection::Perspective(p) => Some((p.fov, p.aspect_ratio, p.near, p.far)),
        Projection::Custom(c) => c.get::<Clipped>().map(|p| (p.fov, p.aspect_ratio, p.near, p.far)),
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

/// Culls the world's models and terrain past the camera's far plane.
pub struct FarCullPlugin;

impl bevy::app::Plugin for FarCullPlugin {
    fn build(&self, app: &mut bevy::app::App) {
        app.add_systems(bevy::app::Update, cull_past_far);
    }
}

/// How far a mesh of `radius` (metres) stays drawn with the far plane at
/// `far`: a tenth past the plane, plus the radius rounded up to a power of
/// two (so that few ranges are distinct: Bevy keeps one per distinct range).
fn reach(far: f32, radius: f32) -> f32 {
    far * 1.1 + radius.max(1.0).log2().ceil().exp2()
}

type WorldMesh = bevy::prelude::Or<(bevy::prelude::With<bevy::prelude::MeshMaterial3d<crate::gs::ModelMaterial>>, bevy::prelude::With<bevy::prelude::MeshMaterial3d<crate::gs::TerrainMaterial>>)>;

/// Bevy's culling tests a mesh against the frustum without its far plane
/// (`check_visibility_cpu_culling`), so a mesh wholly past it was still
/// drawn, only clipped pixel by pixel. The world's models and terrain take
/// a visibility range ending at the far plane (`reach`), measured from
/// their boxes' centres, updated when the plane moves past it or well
/// short of it.
fn cull_past_far(
    mut commands: bevy::prelude::Commands,
    mut end: bevy::prelude::Local<Option<f32>>,
    cameras: bevy::prelude::Query<&Projection, bevy::prelude::With<bevy::prelude::Camera3d>>,
    new: bevy::prelude::Query<(bevy::prelude::Entity, &bevy::camera::primitives::Aabb, &bevy::prelude::GlobalTransform), (WorldMesh, bevy::prelude::Without<bevy::camera::visibility::VisibilityRange>)>,
    mut ranged: bevy::prelude::Query<(&mut bevy::camera::visibility::VisibilityRange, &bevy::camera::primitives::Aabb, &bevy::prelude::GlobalTransform), WorldMesh>,
) {
    use bevy::camera::visibility::VisibilityRange;
    let Some(far) = cameras.iter().find_map(|p| match p {
        Projection::Custom(c) => c.get::<Clipped>().map(|c| c.far),
        Projection::Perspective(p) => Some(p.far),
        _ => None,
    }) else {
        return;
    };
    let range = |aabb: &bevy::camera::primitives::Aabb, t: &bevy::prelude::GlobalTransform| {
        let r = reach(far, t.radius_vec3a(aabb.half_extents));
        VisibilityRange { start_margin: 0.0..0.0, end_margin: r..r, use_aabb: true }
    };
    if end.is_none_or(|e| far * 1.1 > e || far * 1.3 < e) {
        *end = Some(far * 1.1);
        for (mut v, aabb, t) in &mut ranged {
            *v = range(aabb, t);
        }
    }
    for (e, aabb, t) in &new {
        commands.entity(e).insert(range(aabb, t));
    }
}
