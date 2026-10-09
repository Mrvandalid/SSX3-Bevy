//! Which racers are in view this frame (`Rider+0xB18`; [`ssx3_fx::view`]):
//! `rider_visible` (`0x122278`) for each rider, as `riders_draw`
//! (`0x1291E0`) asks it before it draws. The draw takes the answer for the
//! rider's model and board (`rider_draw`: hidden here when out of view),
//! its shadow (`crate::shadow`, `rider_shadow_if_visible`) and four of its
//! effects' draws: the sparks (`crate::sparks`), the anger mark
//! (`crate::anger`), the spray (`crate::spray`) and the fist's glow
//! (`crate::punch`). The effects' steps run for every racer.
//!
//! Drawing a rider in view, `rider_draw` (`0x122448`) also leaves its level
//! of detail (`+0x898`), which the spray's step reads, and at the farthest
//! level `+0xB1C`, which keeps the next anim blend to the body's and the
//! board's bones (`crate::rider::animate`: the accessories at rest); a
//! rider out of view keeps both as they were (`ssx3_fx::view::Drawn`).
//!
//! The view is the one the frame is drawn with: the 3D camera's place and
//! axes, its projection's field of view and aspect ratio (the window's,
//! where the game's picture is 4:3) and its planes. Each racer's box is
//! `rider_bounds`'s about its root as drawn (between its last two steps)
//! in its frame's axes of the step, and a lost board's the box of the
//! board's four spheres. Every racer counts as set up, shown and not
//! hidden; the occluders aren't tested (`docs/deviations.md`).

use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use ssx3_fx::view::{self, View};

use crate::ride::RacerIndex;
use crate::rider_light::BoardOf;

pub struct InViewPlugin;

impl Plugin for InViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InView>()
            .add_systems(PostUpdate, decide.in_set(InViewSet).after(bevy::transform::TransformSystems::Propagate).before(VisibilitySystems::VisibilityPropagate));
    }
}

/// Deciding this frame's [`InView`]: the effects' draws come after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InViewSet;

/// Each racer's `Rider+0xB18` this frame, and what `rider_draw` left on
/// it when last drawn in view (`ssx3_fx::view::Drawn`: its level of
/// detail, `+0x898`, and `+0xB1C`), which the next steps read.
#[derive(Resource, Default)]
pub struct InView(Vec<bool>, Vec<view::Drawn>);

impl InView {
    /// Racer `k` in view (none without a ride or a camera).
    pub fn of(&self, k: usize) -> bool {
        self.0.get(k).copied().unwrap_or(false)
    }

    /// Racer `k` as last drawn (the nearest level and every bone before it
    /// ever is).
    pub fn drawn(&self, k: usize) -> view::Drawn {
        self.1.get(k).copied().unwrap_or_default()
    }
}

/// A Bevy direction in game axes (Z up).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

fn decide(
    ride: Option<Res<crate::ride::Ride>>,
    fixed: Res<Time<Fixed>>,
    cameras: Query<(&Camera, &GlobalTransform, &Projection), With<Camera3d>>,
    mut in_view: ResMut<InView>,
    mut models: Query<(&RacerIndex, &mut Visibility), Without<BoardOf>>,
    mut boards: Query<(&BoardOf, &mut Visibility)>,
) {
    in_view.0.clear();
    let Some(ride) = ride else { return };
    let Some((place, (fov, aspect, near, far))) = cameras.iter().find(|(c, ..)| c.is_active).and_then(|(_, g, p)| Some((g, crate::projection::planes(p)?))) else { return };
    let tan_y = (fov * 0.5).tan();
    let v = View {
        eye: game(place.translation()) * 100.0,
        right: game(place.right().into()),
        up: game(place.up().into()),
        forward: game(place.forward().into()),
        tan_x: tan_y * aspect,
        tan_y,
        near: near * 100.0,
        far: far * 100.0,
    };
    let alpha = fixed.overstep_fraction();
    let visible = |v: &View| -> Vec<bool> {
        ride.race
            .racers
            .iter()
            .enumerate()
            .map(|(k, racer)| {
                // The rider's box (`rider_bounds`) about its root as drawn.
                let b = &racer.board;
                let root = ride.prev.get(k).map_or(b.pos, |p| p.pos.lerp(b.pos, alpha));
                // The frame's side (`+0x1A0`), forward and up.
                let forward = b.frame_forward();
                let rider = view::rider_bounds(root, forward.cross(b.up), forward, b.up);
                let lost = b.lost_board.map(|l| view::spheres_bounds(&l.spheres(b.size())));
                view::rider_visible(v, rider, lost)
            })
            .collect()
    };
    in_view.0 = visible(&v);
    // Which riders the game draws, by the race camera's view as the chase
    // camera places it (`chase_camera`), whatever camera draws here (the
    // fly camera, `crate::inspect`'s): those get `rider_draw`'s level of
    // detail, which the ticks read. Under the chase camera the two views
    // are the same.
    let race = ride.camera.as_ref().map(|c| {
        let (eye, look) = (ride.cam_prev.0.lerp(c.view, alpha), ride.cam_prev.1.lerp(c.look, alpha));
        let t = Transform::from_translation(crate::world::to_bevy(eye.to_array())).looking_at(crate::world::to_bevy(look.to_array()), Vec3::Y);
        let tan_y = (ssx3_ride::camera::vertical_fov(c.fov) * 0.5).tan();
        View { eye, right: game(t.right().into()), up: game(t.up().into()), forward: game(t.forward().into()), tan_x: tan_y * aspect, tan_y, near: c.near, far: c.far }
    });
    let seen = race.map_or_else(|| in_view.0.clone(), |r| visible(&r));
    // `rider_draw` for those in view: the level of detail (`rider_lod`, by
    // the rider's depth before the race camera, as the spray takes it) and
    // `+0xB1C`; the others keep what it last left.
    let InView(now, drawn) = &mut *in_view;
    drawn.resize(now.len(), view::Drawn::default());
    for (k, racer) in ride.race.racers.iter().enumerate().filter(|&(k, _)| seen[k]) {
        let lod = ride.camera.as_ref().map_or(0, |c| view::rider_lod((racer.board.pos - c.view).dot((c.look - c.view).normalize_or_zero()), c.fov.tan()));
        drawn[k].draw(lod);
    }
    let shown = |k: usize| if in_view.of(k) { Visibility::Inherited } else { Visibility::Hidden };
    for (index, mut visibility) in &mut models {
        visibility.set_if_neq(shown(index.0));
    }
    for (of, mut visibility) in &mut boards {
        visibility.set_if_neq(shown(of.0));
    }
}
