//! Split screen: Multiplayer's two players on one screen
//! (`docs/code/multiplayer.md`).
//!
//! The GameModule's view list (`GameViewMan`, GameModule `+0x84`,
//! `cam_list_players_new` `0x22E3A8`) holds a camera object per player,
//! each with its own controllers, triggers and shake, set up with π/4,
//! 30 cm and a far plane of 200 m with two players (300 m with one), and
//! one view, the whole screen, to start. Each tick, after the state step,
//! `gameviews_split_update` (`0x22E540`) looks at the race's state: when it
//! has changed (and no replay plays back), with more than one player, the
//! countdown, the race and the finish (states 3–5) get two views side by
//! side, each half the screen's width and its whole height, player 1 on the
//! left, and both cameras' far planes at 200 m; any other state (the set-up,
//! the screen before the race, the intro, the results) one view, player
//! 1's camera on the whole screen with its far plane back at 300 m.
//!
//! The renderer's projection keeps the horizontal field of view across a
//! view's width (`render_set_projection`, `0x376798`: x scaled by half the
//! viewport's width over tan(fov), y by 4/3 of that), so a half-width view
//! shows the same angle across and twice the tangent upward:
//! [`vertical_fov`].
//!
//! Here the second view is a second 3D camera (`SecondView`) drawing into
//! the right half of the window; the HUD's camera still covers the whole
//! window, as the game's HUD is drawn over the whole frame.

use bevy::camera::Viewport;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::sync_component::SyncComponent;
use ssx3_ride::ai::Brain;
use ssx3_ride::camera;
use ssx3_ride::rand::Rand;

/// Player 2's rider when `--rider2` names none (a tool's default: the
/// front end's character select chooses in the game).
pub(crate) const RIDER2: &str = "mac";

/// The second camera, player 2's view. Extracted, so the passes laid out
/// for the first view's camera alone (the lens flare, the snowfall, the
/// sparkles, the lens splashes) leave the second view out.
#[derive(Component, Clone, Copy)]
pub struct SecondView;

impl SyncComponent for SecondView {
    type Target = SecondView;
}

impl ExtractComponent for SecondView {
    type QueryData = ();
    type QueryFilter = With<SecondView>;
    type Out = SecondView;

    fn extract_component(_: QueryItem<'_, '_, Self::QueryData>) -> Option<SecondView> {
        Some(SecondView)
    }
}

/// The cameras of the first view only: every 3D camera but player 2's.
pub type MainView = (With<Camera3d>, Without<SecondView>);

/// Multiplayer's riders (handler 8, `gmhandler_mp_setup` `0x23AB60`, four
/// AI riders besides the players): the two players' riders, then the four AI
/// riders `gmhandler_mp_seat` (`0x23AF80`) seats from the race's generator
/// (`ssx3_ride::multiplayer::seat`).
pub(crate) fn mp_riders(you: &str, rider2: &str, mut rng: Rand) -> Vec<String> {
    let id = |n: &str| crate::frontend::RIDERS.iter().position(|r| *r == n).map_or(-1, |k| k as i32);
    let slots = ssx3_ride::multiplayer::seat([id(you), id(rider2)], &mut rng);
    let ai = slots[ssx3_ride::multiplayer::PLAYERS..ssx3_ride::multiplayer::RIDERS].iter().map(|&c| crate::frontend::RIDERS[c.clamp(0, 9) as usize].to_string());
    [you.to_string(), rider2.to_string()].into_iter().chain(ai).collect()
}

/// Player 2's side of the race (`crate::ride::Ride::second`): its camera
/// object, as player 1's are kept in the ride, the views, and its autopilot.
pub(crate) struct Second {
    /// The view list: the views drawn (`+0x10`, 1 or 2) and the state they
    /// were last set for (`+0x0C`).
    pub(crate) views: usize,
    state: Option<u8>,
    /// Each camera object's far plane as set up (camera `+0x14`).
    pub(crate) far: [f32; 2],
    /// Player 2's camera (`ssx3_ride::camera`), its view and look-at one
    /// step ago, the course's camera triggers live for it, and the scripts'
    /// shakes for it this tick.
    pub(crate) camera: Option<camera::Camera>,
    pub(crate) cam_prev: (Vec3, Vec3),
    pub(crate) triggers: Option<camera::Triggers>,
    pub(crate) shakes: Vec<f32>,
    /// The autopilot (`--auto`) and its own random numbers; the boost
    /// button last tick (the recover's edge).
    pub(crate) pilot: Option<Brain>,
    pub(crate) pilot_rand: Rand,
    pub(crate) boost_was: bool,
}

impl Second {
    /// As `cam_list_players_new` leaves the list with two players: one
    /// view, both far planes at 200 m.
    pub(crate) fn new(triggers: Option<camera::Triggers>) -> Second {
        Second { views: 1, state: None, far: [camera::TWO_PLAYERS.far; 2], camera: None, cam_prev: (Vec3::ZERO, Vec3::ZERO), triggers, shakes: Vec::new(), pilot: None, pilot_rand: Rand::default(), boost_was: false }
    }

    /// `gameviews_split_update` (`0x22E540`) on the race's state `state`
    /// (GameModule `+0x214`).
    pub(crate) fn split_update(&mut self, state: u8) {
        if self.state == Some(state) {
            return;
        }
        self.state = Some(state);
        if (3..=5).contains(&state) {
            self.views = 2;
            self.far = [camera::TWO_PLAYERS.far; 2];
        } else {
            self.views = 1;
            self.far[0] = camera::ONE_PLAYER.far;
        }
    }
}

/// The views drawn: 2 while the split screen is on.
pub(crate) fn count(ride: &crate::ride::Ride) -> usize {
    ride.second.as_ref().map_or(1, |s| s.views)
}

/// The vertical field of view (the projection's, as Bevy takes it) for the
/// game's horizontal half-angle `fov` on a view a `1 / views` share of the
/// 4:3 screen's width and all of its height.
pub(crate) fn vertical_fov(fov: f32, views: usize) -> f32 {
    if views <= 1 {
        camera::vertical_fov(fov)
    } else {
        2.0 * (0.75 * views as f32 * fov.tan()).atan()
    }
}

pub struct ViewsPlugin;

impl Plugin for ViewsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractComponentPlugin::<SecondView>::default()).add_systems(Update, place_views.in_set(crate::ride::RideFrame).after(crate::ride::chase_camera).in_set(crate::mode::RaceSystems));
    }
}

/// The views on screen: player 1's camera on the left half and player 2's
/// on the right while the split screen is on, else player 1's on the whole
/// window; player 2's camera made with the race and placed between its
/// last two steps as the chase camera is.
#[allow(clippy::type_complexity)]
fn place_views(
    mut commands: Commands,
    fixed: Res<Time<Fixed>>,
    ride: Option<Res<crate::ride::Ride>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut main: Query<&mut Camera, (MainView, Without<crate::inspect::InspectCam>)>,
    mut second: Query<(Entity, &mut Camera, &mut Transform, &mut Projection), (With<SecondView>, Without<crate::inspect::InspectCam>)>,
) {
    let two = ride.as_ref().and_then(|r| r.second.as_ref()).is_some_and(|s| s.views == 2);
    let size = windows.single().map(|w| w.physical_size()).unwrap_or(UVec2::new(1600, 900));
    let half = UVec2::new(size.x / 2, size.y);
    // A viewport's place and size, to set it only when it changes.
    let rect = |v: Option<&Viewport>| v.map(|v| (v.physical_position, v.physical_size));
    for mut c in &mut main {
        let want = two.then(|| Viewport { physical_position: UVec2::ZERO, physical_size: half, ..default() });
        if rect(c.viewport.as_ref()) != rect(want.as_ref()) {
            c.viewport = want;
        }
    }
    let Some(s) = ride.as_ref().and_then(|r| r.second.as_deref()) else {
        // No second player: no second view.
        for (e, ..) in &second {
            commands.entity(e).despawn();
        }
        return;
    };
    let Ok((_, mut cam, mut t, mut projection)) = second.single_mut() else {
        commands.spawn((
            Camera3d::default(),
            crate::gs::gs_compositing(),
            Camera { is_active: false, ..default() },
            crate::projection::viewer(300.0),
            Tonemapping::None,
            Transform::default(),
            SecondView,
        ));
        return;
    };
    let want = Viewport { physical_position: UVec2::new(size.x - half.x, 0), physical_size: UVec2::new(half.x, size.y), ..default() };
    if cam.is_active != two {
        cam.is_active = two;
    }
    if rect(cam.viewport.as_ref()) != rect(Some(&want)) {
        cam.viewport = Some(want);
    }
    let Some(c) = &s.camera else { return };
    let a = fixed.overstep_fraction();
    let (eye, look) = (s.cam_prev.0.lerp(c.view, a), s.cam_prev.1.lerp(c.look, a));
    let (eye, look) = (crate::world::to_bevy(eye.to_array()), crate::world::to_bevy(look.to_array()));
    *t = Transform::from_translation(eye).looking_at(look, Vec3::Y);
    crate::projection::set(&mut projection, vertical_fov(c.fov, s.views), c.near / 100.0, c.far / 100.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_view_keeps_the_angle_across() {
        let fov = std::f32::consts::FRAC_PI_4;
        assert_eq!(vertical_fov(fov, 1), camera::vertical_fov(fov));
        // Half the width at the same angle across: twice the tangent up.
        let up = (vertical_fov(fov, 2) / 2.0).tan();
        assert!((up - 1.5 * fov.tan()).abs() < 1e-6);
    }

    #[test]
    fn the_split_follows_the_state() {
        let mut s = Second::new(None);
        assert_eq!((s.views, s.far), (1, [20_000.0; 2]));
        s.split_update(2);
        assert_eq!((s.views, s.far), (1, [30_000.0, 20_000.0]));
        for state in 3..=5 {
            s.split_update(state);
            assert_eq!((s.views, s.far), (2, [20_000.0; 2]));
        }
        s.split_update(7);
        assert_eq!((s.views, s.far), (1, [30_000.0, 20_000.0]));
    }
}
