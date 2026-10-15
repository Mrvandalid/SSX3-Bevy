//! The chase camera's projection: the game's planes (`ssx3_ride::camera`,
//! `Camera::near`, `far`), with nothing drawn past the far plane. Bevy's
//! own perspective has no far plane in its matrix (it only culls whole
//! meshes beyond it, and the terrain is a few meshes over the whole
//! mountain), so this one keeps Bevy's reversed depth but finite: depth 1
//! at the near plane, 0 at the far, and the GPU clips beyond. The shaders
//! then draw at the planes what the VU1 programs' clip test leaves
//! (docs/code/render.md, *The clip test*): no triangle with a vertex past
//! the far plane (a vertex's depth below 0), nor for a rider one with a
//! vertex nearer than the near plane.

use bevy::camera::{CameraProjection, PerspectiveProjection, Projection, SubCameraView};
use bevy::math::{Mat4, Vec3A};

/// A perspective with both planes (metres; the field of view vertical),
/// its x and y scaled by the renderer's screen window (`scale`: 1 and 1
/// in its mode 0; the letterbox's, `ssx3_ride::nis::Letterbox::scales`).
#[derive(Debug, Clone)]
pub struct Clipped {
    pub fov: f32,
    pub aspect_ratio: f32,
    pub near: f32,
    pub far: f32,
    pub scale: [f32; 2],
    /// The shape of the target's pixels as shown (width over height): 1
    /// drawn straight into the window, else the render scale's picture
    /// stretched onto the display (`crate::render::present`: the authentic 512 ×
    /// 512 frame on a 4:3 or 16:9 display). The aspect ratio is the
    /// viewport's as shown, its pixels' shape times their count.
    pub pixel_aspect: f32,
}

impl Clipped {
    fn perspective(&self) -> PerspectiveProjection {
        PerspectiveProjection { fov: self.fov, aspect_ratio: self.aspect_ratio, near: self.near, far: self.far, ..Default::default() }
    }
}

impl CameraProjection for Clipped {
    fn get_clip_from_view(&self) -> Mat4 {
        // The planes swapped: reversed depth. `render_set_projection`
        // (`0x376798`) multiplies its x and y scales by the window's last
        // two values (`gfx+0x6BA0`, `+0x6BA4`) while its mode is 0–2.
        let mut m = Mat4::perspective_rh(self.fov, self.aspect_ratio, self.far, self.near);
        m.x_axis *= self.scale[0];
        m.y_axis *= self.scale[1];
        m
    }

    fn get_clip_from_view_for_sub(&self, _sub_view: &SubCameraView) -> Mat4 {
        self.get_clip_from_view()
    }

    fn update(&mut self, width: f32, height: f32) {
        if width > 0.0 && height > 0.0 {
            self.aspect_ratio = width / height * self.pixel_aspect;
        }
    }

    fn far(&self) -> f32 {
        self.far
    }

    fn get_frustum_corners(&self, z_near: f32, z_far: f32) -> [Vec3A; 8] {
        let [sx, sy] = self.scale;
        self.perspective().get_frustum_corners(z_near, z_far).map(|c| Vec3A::new(c.x / sx, c.y / sy, c.z))
    }
}

/// The viewer's own projection, for the free camera: near 20 cm, far at
/// `far` metres ([`crate::ui::flycam::ViewerFar`]), clipped there and the meshes
/// wholly beyond it culled.
pub fn viewer(far: f32) -> Projection {
    Projection::custom(Clipped { fov: std::f32::consts::FRAC_PI_4, aspect_ratio: 1.0, near: 0.2, far, scale: [1.0; 2], pixel_aspect: 1.0 })
}

/// The window's scales on `projection` (1 and 1 for any but [`Clipped`]).
pub fn scale(projection: &Projection) -> [f32; 2] {
    match projection {
        Projection::Custom(c) => c.get::<Clipped>().map_or([1.0; 2], |p| p.scale),
        _ => [1.0; 2],
    }
}

/// Puts the screen window's scales on `projection` (a [`Clipped`] one).
pub fn set_scale(projection: &mut Projection, scale: [f32; 2]) {
    if let Projection::Custom(c) = projection
        && let Some(p) = c.get_mut::<Clipped>()
    {
        p.scale = scale;
    }
}

/// The far plane the viewer starts with: `--far`, else the game's (300 m,
/// `ssx3_ride::camera::ONE_PLAYER`) for a view of a course (`--follow`,
/// `--at`, or one `riding`), else the whole mountain.
pub fn viewer_far(args: &crate::Args, riding: bool) -> f32 {
    args.far.unwrap_or(if args.follow.is_some() || args.at.is_some() || riding { ssx3_ride::camera::ONE_PLAYER.far / 100.0 } else { 40_000.0 })
}

/// Puts the target's pixel shape on `projection` (a [`Clipped`] one,
/// [`Clipped::pixel_aspect`]), marking it changed (so Bevy takes the aspect
/// again) only when it changes.
pub fn set_pixel_aspect(projection: &mut bevy::prelude::Mut<Projection>, pixel_aspect: f32) {
    let now = match &**projection {
        Projection::Custom(c) => c.get::<Clipped>().map(|p| p.pixel_aspect),
        _ => None,
    };
    if now.is_some_and(|p| p != pixel_aspect)
        && let Projection::Custom(c) = &mut **projection
        && let Some(p) = c.get_mut::<Clipped>()
    {
        p.pixel_aspect = pixel_aspect;
    }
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
    *projection = Projection::custom(Clipped { fov, aspect_ratio, near, far, scale: [1.0; 2], pixel_aspect: 1.0 });
}

/// Leaves out the world's models and terrain wholly past the camera's far
/// plane, which would draw nothing: what is drawn at the plane is decided
/// per triangle by the shaders (`gs_terrain_vertex.wgsl`, `gs_model.wgsl`:
/// the VU1 programs' clip test, docs/code/render.md, *The clip test*), so
/// this only spares the GPU.
pub struct FarCullPlugin;

impl bevy::app::Plugin for FarCullPlugin {
    fn build(&self, app: &mut bevy::app::App) {
        use bevy::prelude::IntoScheduleConfigs;
        app.add_systems(bevy::app::Update, cull_past_far.in_set(crate::mode::RaceSystems));
    }
}

/// How far from the eye (metres) the far plane reaches inside the view: at
/// the frustum's corners, `far` over the cosine of their angle off the axis
/// (`fov` the vertical field of view).
fn far_corner(far: f32, fov: f32, aspect_ratio: f32) -> f32 {
    let t = (fov * 0.5).tan();
    far * (1.0 + t * t * (1.0 + aspect_ratio * aspect_ratio)).sqrt()
}

/// How far from the eye a mesh of `radius` (metres) stays drawn with the
/// far plane reaching `corner` ([`far_corner`]): a tenth past that, plus the
/// radius rounded up to a power of two (so that few ranges are distinct:
/// Bevy keeps one per distinct range). A mesh with any point before the
/// plane inside the view has its box's centre nearer than this.
fn reach(corner: f32, radius: f32) -> f32 {
    corner * 1.1 + radius.max(1.0).log2().ceil().exp2()
}

/// The world's meshes Bevy culls (not those the draw's lists draw,
/// `crate::render::cull`, whose lists hold the far plane's test).
type WorldMesh = (
    bevy::prelude::Or<(bevy::prelude::With<bevy::prelude::MeshMaterial3d<crate::render::gs::ModelMaterial>>, bevy::prelude::With<bevy::prelude::MeshMaterial3d<crate::render::gs::TerrainMaterial>>)>,
    bevy::prelude::Without<bevy::camera::visibility::NoCpuCulling>,
);

/// Bevy's culling tests a mesh against the frustum without its far plane
/// (`check_visibility_cpu_culling`), so a mesh wholly past it would still
/// be sent. The world's models and terrain take a visibility range
/// (`reach`), measured from their boxes' centres (a distance from the eye,
/// so as far as the plane reaches in the view's corners), updated when the
/// plane moves past it or well short of it.
fn cull_past_far(
    mut commands: bevy::prelude::Commands,
    race_epoch: bevy::prelude::Res<crate::mode::RaceEpoch>,
    mut end: bevy::prelude::Local<crate::mode::Fresh<Option<f32>>>,
    cameras: bevy::prelude::Query<&Projection, crate::views::MainView>,
    new: bevy::prelude::Query<(bevy::prelude::Entity, &bevy::camera::primitives::Aabb, &bevy::prelude::GlobalTransform), (WorldMesh, bevy::prelude::Without<bevy::camera::visibility::VisibilityRange>)>,
    mut ranged: bevy::prelude::Query<(&mut bevy::camera::visibility::VisibilityRange, &bevy::camera::primitives::Aabb, &bevy::prelude::GlobalTransform), WorldMesh>,
) {
    let end = end.get(&race_epoch);
    use bevy::camera::visibility::VisibilityRange;
    let Some(corner) = cameras.iter().find_map(|p| planes(p).map(|(fov, aspect_ratio, _, far)| far_corner(far, fov, aspect_ratio))) else {
        return;
    };
    let range = |aabb: &bevy::camera::primitives::Aabb, t: &bevy::prelude::GlobalTransform| {
        let r = reach(corner, t.radius_vec3a(aabb.half_extents));
        VisibilityRange { start_margin: 0.0..0.0, end_margin: r..r, use_aabb: true }
    };
    if end.is_none_or(|e| corner * 1.1 > e || corner * 1.3 < e) {
        *end = Some(corner * 1.1);
        for (mut v, aabb, t) in &mut ranged {
            *v = range(aabb, t);
        }
    }
    for (e, aabb, t) in &new {
        commands.entity(e).insert(range(aabb, t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::{Vec3, Vec4};

    /// The shaders' clip test reads the clip position: past the far plane
    /// its depth is below 0, nearer than the near plane (or behind the eye)
    /// above w.
    #[test]
    fn clip_depth_at_the_planes() {
        let p = Clipped { fov: 1.0, aspect_ratio: 4.0 / 3.0, near: 0.3, far: 300.0, scale: [1.0; 2], pixel_aspect: 1.0 };
        let m = p.get_clip_from_view();
        let at = |d: f32| m * Vec4::new(0.0, 0.0, -d, 1.0);
        assert!(at(299.0).z > 0.0 && at(301.0).z < 0.0);
        assert!(at(0.31).z < at(0.31).w && at(0.29).z > at(0.29).w);
        assert!(at(-1.0).z > at(-1.0).w);
    }

    /// The far plane reaches furthest from the eye in the view's corners,
    /// and a mesh there stays within its range.
    #[test]
    fn the_far_plane_reaches_furthest_in_the_corners() {
        let (far, fov, aspect) = (300.0_f32, 1.2_f32, 16.0 / 9.0);
        let t = (fov * 0.5).tan();
        let corner = Vec3::new(far * t * aspect, far * t, -far);
        assert!((corner.length() - far_corner(far, fov, aspect)).abs() < 1e-2);
        assert!(reach(far_corner(far, fov, aspect), 0.5) > corner.length());
    }
}
