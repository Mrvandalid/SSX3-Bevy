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
//! the right half of the display (`crate::render::screen`); the HUD's camera still covers the whole
//! display, as the game's HUD is drawn over the whole frame.

use bevy::asset::RenderAssetUsages;
use bevy::camera::Viewport;
use bevy::camera::RenderTarget;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::camera::visibility::RenderLayers;
use bevy::render::storage::ShaderBuffer;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::sync_component::SyncComponent;
use ssx3_race::ai::Brain;
use ssx3_race::camera;
use ssx3_rider::rand::Rand;

/// Player 2's rider when `--rider2` names none (a tool's default: the
/// front end's character select chooses in the game).
pub(crate) const RIDER2: &str = "mac";

/// Player 2's view's picture, drawn by the HUD's camera.
#[derive(Component)]
pub struct SecondViewPicture;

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
/// (`ssx3_race::multiplayer::seat`).
pub(crate) fn mp_riders(you: &str, rider2: &str, mut rng: Rand) -> Vec<String> {
    let id = |n: &str| crate::ui::frontend::RIDERS.iter().position(|r| *r == n).map_or(-1, |k| k as i32);
    let slots = ssx3_race::multiplayer::seat([id(you), id(rider2)], &mut rng);
    let ai = slots[ssx3_race::multiplayer::PLAYERS..ssx3_race::multiplayer::RIDERS].iter().map(|&c| crate::ui::frontend::RIDERS[c.clamp(0, 9) as usize].to_string());
    [you.to_string(), rider2.to_string()].into_iter().chain(ai).collect()
}

/// The human players a race from `setup` has: two in Multiplayer's race
/// (handler 8) and trick events (handler 9) (a trace's replay is one
/// player's), else one.
pub(crate) fn players(args: &crate::Args, setup: &crate::mode::RaceSetup) -> usize {
    let race = setup.event().is_none_or(|e| e.1 == ssx3_race::event::kind::RACE || crate::ride::runs_as_trick(e.1));
    if setup.players() == 2 && args.trace.is_none() && race { 2 } else { 1 }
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
    /// Player 2's camera (`ssx3_race::camera`), its view and look-at one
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
    /// View 1's screen transition (the GameModule's second, `0x22F2B8`):
    /// player 2's reset's fade (`crate::ride::TRANSITION`), its clock; and
    /// whether player 2's rider was resetting last tick.
    pub(crate) transition: Option<f32>,
    pub(crate) was_resetting: bool,
}

impl Second {
    /// As `cam_list_players_new` leaves the list with two players: one
    /// view, both far planes at 200 m.
    pub(crate) fn new(triggers: Option<camera::Triggers>) -> Second {
        Second { views: 1, state: None, far: [camera::TWO_PLAYERS.far; 2], camera: None, cam_prev: (Vec3::ZERO, Vec3::ZERO), triggers, shakes: Vec::new(), pilot: None, pilot_rand: Rand::default(), boost_was: false, transition: None, was_resetting: false }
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

/// A camera's view on its target for the full-screen passes (the fog, the
/// glow, the tint, the lightning's flash): its viewport's corners in pixels
/// (x0, y0, x1, y1), or everything without one. With two views each pass
/// is its view's alone, as the game runs them per view.
pub fn view_rect(camera: Option<&Camera>) -> Vec4 {
    match camera.and_then(|c| c.viewport.as_ref()) {
        Some(v) => {
            let (p, s) = (v.physical_position.as_vec2(), v.physical_size.as_vec2());
            Vec4::new(p.x, p.y, p.x + s.x, p.y + s.y)
        }
        None => Vec4::new(0.0, 0.0, f32::MAX, f32::MAX),
    }
}

/// A geometry pass drawn into a view's part of the target: its viewport
/// (none with one view), as Bevy's own passes set it.
pub fn set_viewport(pass: &mut bevy::render::render_phase::TrackedRenderPass, camera: Option<&bevy::render::camera::ExtractedCamera>) {
    if let Some(v) = camera.and_then(|c| c.viewport.as_ref()) {
        pass.set_camera_viewport(v);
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
        app.add_plugins(ExtractComponentPlugin::<SecondView>::default()).add_systems(Update, (place_views, split_terrain).chain().in_set(crate::ride::RideFrame).after(crate::ride::chase_camera).in_set(crate::mode::RaceSystems))
            .add_systems(PostUpdate, split_sky.before(bevy::transform::TransformSystems::Propagate).in_set(crate::mode::RaceSystems));
    }
}

/// The views on screen: player 1's camera on the left half and player 2's
/// on the right while the split screen is on, else player 1's on the whole
/// window; player 2's camera made with the race and placed between its
/// last two steps as the chase camera is.
///
/// Player 2's camera draws into an image of its own, which the HUD's camera
/// puts on the right half under the HUD ([`SecondViewPicture`]): two
/// cameras on one window share Bevy's frame textures, whose full-screen
/// passes and multisample resolves cover the whole frame, where each of the
/// game's views draws into its own part of it alone.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn place_views(
    mut commands: Commands,
    blend: crate::display::Blend,
    ride: Option<Res<crate::ride::Ride>>,
    frame: Res<crate::render::present::Frame>,
    mut images: ResMut<Assets<Image>>,
    mut main: Query<&mut Camera, (MainView, Without<crate::ui::inspect::InspectCam>)>,
    mut second: Query<(Entity, &mut Camera, &mut Transform, &mut Projection, &RenderTarget), (With<SecondView>, Without<crate::ui::inspect::InspectCam>)>,
    mut pictures: Query<(Entity, &mut Visibility, &mut Sprite, &mut Transform), (With<SecondViewPicture>, Without<SecondView>)>,
    screen: Res<crate::render::screen::Screen>,
    args: Res<crate::Args>,
) {
    let two = ride.as_ref().and_then(|r| r.second.as_ref()).is_some_and(|s| s.views == 2);
    // The display the screen mode is for, fitted in the window
    // (`crate::render::screen`), or the render scale's picture of it
    // (`crate::render::present`): the views share it.
    let display = screen.display;
    let (at, whole) = (frame.at, frame.rect);
    let half = UVec2::new((whole.x / 2).max(1), whole.y.max(1));
    if ride.is_some() {
        for mut c in &mut main {
            crate::render::screen::set_viewport(&mut c, Some(Viewport { physical_position: at, physical_size: if two { half } else { whole }, ..default() }));
        }
    }
    let Some(s) = ride.as_ref().and_then(|r| r.second.as_deref()) else {
        // No second player: no second view.
        for (e, ..) in &second {
            commands.entity(e).despawn();
        }
        for (e, ..) in &pictures {
            commands.entity(e).despawn();
        }
        return;
    };
    let Ok((_, mut cam, mut t, mut projection, target)) = second.single_mut() else {
        let image = images.add(Image::new_target_texture(half.x, half.y, TextureFormat::Rgba8UnormSrgb, None));
        commands.spawn((
            Camera3d::default(),
            crate::render::gs::gs_compositing(),
            Camera { is_active: false, order: -1, ..default() },
            RenderTarget::from(image.clone()),
            crate::render::projection::viewer(300.0),
            Tonemapping::None,
            Transform::default(),
            SecondView,
            RenderLayers::from_layers(&[0, TERRAIN_LAYERS[1]]),
        ));
        // The picture on the right half of the HUD's 640 × 480 space, under
        // everything the HUD draws.
        commands.spawn((Sprite { image, custom_size: Some(Vec2::new(320.0, 480.0)), ..default() }, Transform::from_xyz(160.0, 0.0, -100.0), Visibility::Hidden, SecondViewPicture));
        return;
    };
    // The image at the half window's size.
    if let RenderTarget::Image(t) = target
        && let Some(image) = images.get(&t.handle)
        && (image.width(), image.height()) != (half.x, half.y)
        && let Some(mut image) = images.get_mut(&t.handle)
    {
        image.resize(Extent3d { width: half.x, height: half.y, depth_or_array_layers: 1 });
    }
    if cam.is_active != two {
        cam.is_active = two;
    }
    // The right half of the frame's part the display shows, in the HUD's
    // space (the frame's 640 × 480, `crate::render::screen::fit_frame`; wider on
    // the `fill-window` mod's display).
    let space = display.space();
    let size = Vec2::new(space.x * 0.5, space.y);
    let at = Vec3::new(space.x * 0.25, 0.0, -100.0);
    for (_, mut v, mut sprite, mut place) in &mut pictures {
        v.set_if_neq(if two { Visibility::Inherited } else { Visibility::Hidden });
        if sprite.custom_size != Some(size) {
            sprite.custom_size = Some(size);
        }
        if place.translation != at {
            place.translation = at;
        }
    }
    let Some(c) = &s.camera else { return };
    let a = crate::smooth::camera_alpha(blend.alpha(), s.cam_prev, c.view, c.look);
    let (eye, look) = (s.cam_prev.0.lerp(c.view, a), s.cam_prev.1.lerp(c.look, a));
    let (eye, look) = (crate::world::to_bevy(eye.to_array()), crate::world::to_bevy(look.to_array()));
    *t = Transform::from_translation(eye).looking_at(look, Vec3::Y);
    // The `field-of-view` mod's seam: the angle drawn (the game's without it).
    let fov = crate::mods::camera::drawn_fov(&args, c.fov, c.scripted());
    crate::render::projection::set(&mut projection, vertical_fov(fov, s.views), c.near / 100.0, c.far / 100.0);
    // The renderer's one window scales both views (`render_set_projection`).
    crate::render::projection::set_scale(&mut projection, screen.scales());
}

/// The render layers of the terrain and the sky each view draws: player
/// 1's camera the terrain's cells and the sky, player 2's their copies.
const TERRAIN_LAYERS: [usize; 2] = [21, 22];

/// The render layer only view `v`'s camera sees in split screen (its
/// terrain's: the first view's cells, the second's copies).
pub(crate) fn view_layer(v: usize) -> RenderLayers {
    RenderLayers::layer(TERRAIN_LAYERS[v.min(1)])
}

/// A terrain cell's copy for the second view.
#[derive(Component)]
struct TerrainCopy;

/// The terrain for each view: the game files each view's patches by its own
/// cull and draws them through its own lists (`world_draw_view_cull`,
/// `0x22ADC8`, per view in the GameModule's draw), so a patch past a list's
/// limit or behind an occluder in one view may be drawn in the other. The
/// patches left out are a bit each in a `hidden` buffer the terrain's
/// materials read (`crate::render::tess`); with two views each cell gets a copy
/// whose material reads the second view's buffer and whose mesh is
/// tessellated by the second view's eye (`patch_lod_begin` in each view's
/// draw), the cells drawn by player 1's camera alone and the copies by
/// player 2's.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn split_terrain(
    mut commands: Commands,
    ride: Option<Res<crate::ride::Ride>>,
    tess: Option<ResMut<crate::render::tess::TerrainTess>>,
    terrain: Option<Res<crate::fx::trail::Terrain>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<crate::render::gs::TerrainMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    cells: Query<(Entity, &Mesh3d, &MeshMaterial3d<crate::render::gs::TerrainMaterial>, &crate::world::stream::Streamed, &Visibility), (Without<TerrainCopy>, Without<RenderLayers>)>,
    main: Query<Entity, (MainView, Without<RenderLayers>)>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut made: Local<crate::mode::Fresh<std::collections::HashMap<AssetId<crate::render::gs::TerrainMaterial>, Handle<crate::render::gs::TerrainMaterial>>>>,
) {
    let made = made.get(&race_epoch);
    if ride.is_none_or(|r| r.second.is_none()) {
        return;
    }
    let (Some(mut tess), Some(terrain)) = (tess, terrain) else { return };
    if tess.second.is_none() {
        let words = crate::render::tess::hidden_words(&tess);
        let hidden = buffers.add(ShaderBuffer::new(&vec![0_u8; words * 4], RenderAssetUsages::default()));
        tess.second = Some(crate::render::tess::ViewLists::new(hidden));
    }
    let Some(hidden) = tess.second.as_ref().map(|s| s.hidden.clone()) else { return };
    for e in &main {
        commands.entity(e).insert(RenderLayers::from_layers(&[0, TERRAIN_LAYERS[0]]));
    }
    let mut made_now = 0;
    for (e, mesh, material, streamed, visibility) in &cells {
        let copy = match made.get(&material.0.id()) {
            Some(h) => h.clone(),
            None => {
                let Some(m) = materials.get(&material.0).cloned() else { continue };
                let h = materials.add(crate::render::gs::TerrainMaterial { hidden: hidden.clone(), ..m });
                made.insert(material.0.id(), h.clone());
                h
            }
        };
        // Its own mesh, tessellated by the second view's eye (`crate::render::tess`).
        let Some(copy_mesh) = tess.make_copy(mesh.0.id(), &terrain, &mut meshes) else { continue };
        commands.entity(e).insert(RenderLayers::layer(TERRAIN_LAYERS[0]));
        commands.spawn((Mesh3d(copy_mesh), MeshMaterial3d(copy), *visibility, *streamed, RenderLayers::layer(TERRAIN_LAYERS[1]), TerrainCopy, crate::render::mesh_changes::DynamicMesh));
        made_now += 1;
    }
    if made_now > 0 {
        info!("split screen: {made_now} terrain cells copied for the second view");
    }
}

/// A sky's copy for the second view, by the sky it copies; and the mark of
/// a sky copied.
#[derive(Component)]
struct SkyCopy(Entity);
#[derive(Component)]
struct SkyCopied;

/// The sky for each view: the `SkyBox` draws its dome at the camera of the
/// view being drawn (`skybox_draw`, `0x3535D8`, per view in the GameModule's
/// draw; `crate::render::sky`), so with two views each sky gets a copy at player
/// 2's camera, the sky drawn by player 1's camera alone and the copy by
/// player 2's, shown as the sky is.
#[allow(clippy::type_complexity)]
fn split_sky(
    mut commands: Commands,
    ride: Option<Res<crate::ride::Ride>>,
    skies: Query<(Entity, &crate::render::sky::Sky, &Transform, &Visibility, &Children), Without<SkyCopied>>,
    shown: Query<&Visibility, (With<crate::render::sky::Sky>, Without<SkyCopy>)>,
    parts: Query<(&Mesh3d, &MeshMaterial3d<crate::render::gs::SkyMaterial>)>,
    second: Query<&Transform, (With<SecondView>, Without<SkyCopy>)>,
    mut copies: Query<(&SkyCopy, &mut Transform, &mut Visibility), (Without<crate::render::sky::Sky>, Without<SecondView>)>,
) {
    if ride.is_none_or(|r| r.second.is_none()) {
        return;
    }
    for (e, sky, t, v, children) in &skies {
        let root = commands.spawn((*t, *v, SkyCopy(e))).id();
        for &child in children {
            let Ok((mesh, material)) = parts.get(child) else { continue };
            commands.entity(child).insert(RenderLayers::layer(TERRAIN_LAYERS[0]));
            let copy = commands.spawn((mesh.clone(), material.clone(), bevy::camera::visibility::NoFrustumCulling, RenderLayers::layer(TERRAIN_LAYERS[1]))).id();
            commands.entity(root).add_child(copy);
        }
        commands.entity(e).insert(SkyCopied);
        info!("sky: location {}'s copy for the second view", sky.0);
    }
    let eye = second.iter().next().map(|t| t.translation);
    for (c, mut t, mut v) in &mut copies {
        if let Some(eye) = eye {
            t.translation = eye;
        }
        if let Ok(want) = shown.get(c.0)
            && *v != *want
        {
            *v = *want;
        }
    }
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
