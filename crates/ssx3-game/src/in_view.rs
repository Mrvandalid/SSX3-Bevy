//! Which racers are in view this frame (`Rider+0xB18`; [`ssx3_fx::view`]):
//! `rider_visible` (`0x122278`) for each rider, as `riders_draw`
//! (`0x1291E0`) asks it before it draws. The draw takes the answer for the
//! rider's model and board (`rider_draw`: hidden here when out of view),
//! its shadow (`crate::shadow`, `rider_shadow_if_visible`) and four of its
//! effects' draws: the sparks (`crate::sparks`), the anger mark
//! (`crate::anger`), the spray (`crate::spray`) and the fist's glow
//! (`crate::punch`). The effects' steps run for every racer.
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

/// Each racer's `Rider+0xB18` this frame.
#[derive(Resource, Default)]
pub struct InView(Vec<bool>);

impl InView {
    /// Racer `k` in view (none without a ride or a camera).
    pub fn of(&self, k: usize) -> bool {
        self.0.get(k).copied().unwrap_or(false)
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
    in_view.0 = ride
        .race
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
            view::rider_visible(&v, rider, lost)
        })
        .collect();
    let shown = |k: usize| if in_view.of(k) { Visibility::Inherited } else { Visibility::Hidden };
    for (index, mut visibility) in &mut models {
        visibility.set_if_neq(shown(index.0));
    }
    for (of, mut visibility) in &mut boards {
        visibility.set_if_neq(shown(of.0));
    }
}
