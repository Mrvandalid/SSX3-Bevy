//! Which racers are in view this frame (`Rider+0xB18`; [`ssx3_fx::view`]):
//! `rider_visible` (`0x122278`) for each rider, as `riders_draw`
//! (`0x1291E0`) asks it before it draws. The draw takes the answer for the
//! rider's model and board (`rider_draw`: hidden here when out of view),
//! its shadow (`crate::render::shadow`, `rider_shadow_if_visible`) and four of its
//! effects' draws: the sparks (`crate::fx::sparks`), the anger mark
//! (`crate::fx::anger`), the spray (`crate::fx::spray`) and the fist's glow
//! (`crate::fx::punch`). The effects' steps run for every racer.
//!
//! Drawing a rider in view, `rider_draw` (`0x122448`) also leaves its level
//! of detail (`+0x898`), which the spray's step reads, and at the farthest
//! level `+0xB1C`, which keeps the next anim blend to the body's and the
//! board's bones (`crate::rider::animate`: the accessories at rest); a
//! rider out of view keeps both as they were (`ssx3_fx::view::Drawn`).
//!
//! The view is the one the frame is drawn with: the 3D camera's place and
//! axes, its projection's field of view and aspect ratio (the window's,
//! where the game's picture is 4:3), the letterbox's scales and height
//! (`ssx3_race::nis::Letterbox`) and its planes. Each racer's box is
//! `rider_bounds`'s about its root as drawn (between its last two steps)
//! in its frame's axes of the step, and a lost board's the box of the
//! board's four spheres; a cinematic's actor's the box `rider_actor_step`
//! leaves about its hips (`crate::nis::Acting`). Every racer counts as set up, shown and not
//! hidden.
//!
//! The occluders ([`ssx3_fx::occluder`]) are picked here for the view the
//! frame is drawn with, from the vis curtains of the loaded locations
//! ([`Curtains`]): a rider in view without a lost board is out of view when
//! its sphere (its root as drawn, 250 cm) lies inside one, and the world's
//! instances are dropped by them ([`occlude_instances`]).

use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_fx::occluder::{Curtain, Occluders};
use ssx3_fx::view::{self, View};

use crate::ride::RacerIndex;
use crate::render::rider_light::BoardOf;

pub struct InViewPlugin;

impl Plugin for InViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<InView>()
            .init_race_resource::<ViewOccluders>()
            .init_race_resource::<SplitDraw>()
            .add_systems(
                PostUpdate,
                (decide.in_set(InViewSet), occlude_instances.after(InViewSet))
                    .after(bevy::transform::TransformSystems::Propagate)
                    .before(VisibilitySystems::VisibilityPropagate)
                    .in_set(crate::mode::RaceSystems),
            )
            .add_systems(PostUpdate, each_view.after(VisibilitySystems::CheckVisibility).in_set(crate::mode::RaceSystems));
    }
}

/// Deciding this frame's [`InView`]: the effects' draws come after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InViewSet;

/// Each racer's `Rider+0xB18` this frame, and what `rider_draw` left on
/// it when last drawn in view (`ssx3_fx::view::Drawn`: its level of
/// detail, `+0x898`, and `+0xB1C`), which the next steps read; and the
/// level whose meshes it is shown with: `+0x898`, or with the `far-detail`
/// mod its level at the mod's distances (the ticks still read the game's).
#[derive(Resource, Default)]
pub struct InView(Vec<bool>, Vec<view::Drawn>, Vec<u8>);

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

/// What each of two views draws (split screen; `on` while there are two):
/// the game culls and draws each view with its own lists, occluders and
/// riders (`riders_draw` per view, each rider at the level of detail
/// `rider_draw` gives it there). Both views' cameras share the entities,
/// shown when either view draws them; [`each_view`] then leaves out of each
/// camera's visible meshes what its view doesn't draw.
#[derive(Resource, Default)]
pub struct SplitDraw {
    pub on: bool,
    /// The instance roots each view's lists or occluders leave out
    /// (`crate::render::cull`, [`occlude_instances`]).
    pub roots: [Vec<Entity>; 2],
    /// Each racer in each view, and the level it is drawn at there.
    riders: [Vec<bool>; 2],
    lods: [Vec<u8>; 2],
    /// The entities each view's camera leaves out ([`each_view`]): the
    /// instances' meshes its lists and occluders drop, which the passes
    /// drawing world models of their own (`crate::render::gs_layer7`) leave out too.
    pub dropped: [bevy::platform::collections::HashSet<Entity>; 2],
}

/// Every view: the mask of [`SplitDraw::views_of`] outside split screen.
pub const ALL_VIEWS: u8 = 0b11;

impl SplitDraw {
    /// The views racer `k` is drawn in (bit 0 the first, bit 1 the second):
    /// `riders_draw` runs for each view and draws only the riders in it,
    /// with their shadows and effects (`rider_shadow_if_visible`,
    /// `fx_sparks_draw`, `fx_spray_draw`, `fx_punch_glow_draw`, the anger);
    /// [`ALL_VIEWS`] with one view (where [`InView::of`] decides).
    pub fn views_of(&self, k: usize) -> u8 {
        if !self.on {
            return ALL_VIEWS;
        }
        (0..2).filter(|&v| self.riders[v].get(k).copied().unwrap_or(false)).fold(0, |m, v| m | 1 << v)
    }

    /// Whether view `v` draws racer `k`.
    pub fn shows(&self, v: usize, k: usize) -> bool {
        self.views_of(k) & 1 << v != 0
    }
}

/// Each of two views' cameras keeps only the meshes its view draws
/// ([`SplitDraw`]): the instances its lists and occluders keep, the riders
/// in its view at its level of detail (their boards with them).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn each_view(
    split: ResMut<SplitDraw>,
    mut main: Query<(&Camera, &mut bevy::camera::visibility::VisibleEntities), (crate::views::MainView, Without<crate::ui::inspect::InspectCam>)>,
    mut second: Query<(&Camera, &mut bevy::camera::visibility::VisibleEntities), With<crate::views::SecondView>>,
    children: Query<&Children>,
    parts: Query<(Entity, &crate::rider::RiderLevel)>,
    racers: Query<&RacerIndex>,
    boards: Query<(&BoardOf, &Children)>,
    board_levels: Query<&crate::rider::BoardLevel>,
) {
    if !split.on {
        return;
    }
    let mesh = std::any::TypeId::of::<Mesh3d>();
    let split = split.into_inner();
    for v in 0..2 {
        let drop = &mut split.dropped[v];
        for &root in &split.roots[v] {
            drop.extend(children.iter_descendants(root));
        }
        let shown = |k: usize| split.riders[v].get(k).copied().unwrap_or(false);
        for (e, part) in &parts {
            let Ok(index) = racers.get(part.root) else { continue };
            if !shown(index.0) || split.lods[v].get(index.0).is_some_and(|&lod| lod != part.level) {
                drop.insert(e);
            }
        }
        for (of, cs) in &boards {
            let lod = split.lods[v].get(of.0).copied();
            drop.extend(cs.iter().filter(|&c| !shown(of.0) || board_levels.get(c).is_ok_and(|l| Some(l.0) != lod)));
        }
        if drop.is_empty() {
            continue;
        }
        let drop = &*drop;
        let visible = if v == 0 { main.iter_mut().find(|(c, _)| c.is_active).map(|(_, e)| e) } else { second.iter_mut().find(|(c, _)| c.is_active).map(|(_, e)| e) };
        if let Some(mut visible) = visible {
            visible.get_mut(mesh).retain(|e| !drop.contains(e));
        }
    }
}

/// The world's vis curtains by location (kind 11), which the occluder
/// manager holds while their location is loaded (`0x242418`, from
/// `chunkresolve_block_loaded`).
#[derive(Resource, Default)]
pub struct Curtains(pub Vec<(u8, Curtain)>);

/// The occluders `occluder_select` picked this frame for the view drawn,
/// and that view (none without an active camera): the terrain's lists
/// (`crate::render::tess`) are filed for it. In split screen the second view's
/// too (`crate::views`): the game culls and draws each view with its own.
#[derive(Resource, Default)]
pub struct ViewOccluders(pub Occluders, pub Option<View>, pub Option<(Occluders, View)>);

/// Where an instance sits in the world's octree for the occluders' walk:
/// its root's cell and its own (`octree_key` of its box), and its sphere
/// (`+0x50`), all as on the disc.
#[derive(Component, Clone, Copy)]
pub struct Occludable {
    pub root: ssx3_fx::octree::Key,
    pub cell: ssx3_fx::octree::Key,
    pub sphere: Vec4,
}

/// The occluders' part of the draw for an instance off the draw's lists
/// (`crate::render::cull`: one its scripts move): an instance the draw test would take
/// (shown by `crate::world`'s `hide_scripted` this frame) is dropped when
/// its cell's walk or its own sphere puts it inside an occluder
/// (`world_octree_cull` `0x22A820`, VU0 routines 297 and 387).
/// In split screen an instance is shared by both views' cameras: it is
/// dropped only when each view's occluders drop it (what one view's
/// curtains hide lies behind the ground in that view).
///
/// An instance whose drawing is its object's (`Runtime::drawn_by_object`)
/// is drawn by `wrapper_draw_instance` (`0x355D60`): moved (a motion
/// modifier: on a spline, a magnet, a roller), its moving bounds go through
/// the view's box test and no occluder; still, its sphere alone through the
/// occluders (`occluders_hide_sphere` `0x2D1D80`), with no walk of its
/// cell. A MeshAnim's pieces are drawn with no test at all
/// (`meshanim_draw` `0x3522D8`, flags 0x420: clipped).
fn occlude_instances(
    occluders: Res<ViewOccluders>,
    scripts: Option<Res<crate::world::WorldScripts>>,
    mut split: ResMut<SplitDraw>,
    mut instances: Query<(Entity, &Occludable, &mut Visibility, Option<&crate::world::ScriptInstance>), Without<crate::render::cull::Listed>>,
) {
    let second = occluders.2.as_ref().map(|(o, _)| o);
    if occluders.0.is_empty() && second.is_none_or(Occluders::is_empty) {
        return;
    }
    // 0 the draw's lists' test, 1 its object's (a still one), 2 none.
    let test = |s: Option<&crate::world::ScriptInstance>| match s.and_then(|s| scripts.as_ref().and_then(|w| w.scripts.runtimes.get(&s.location)).map(|rt| (rt, s.id))) {
        Some((rt, id)) if rt.has_motion_modifier(id) || rt.mesh_anims.contains_key(&id) => 2,
        Some((rt, id)) if rt.drawn_by_object(id) => 1,
        _ => 0,
    };
    for (e, o, mut v, script) in &mut instances {
        let test = test(script);
        if *v == Visibility::Hidden || test == 2 {
            continue;
        }
        let hides = |occ: &Occluders| !occ.is_empty() && if test == 1 { occ.hides_sphere(o.sphere.truncate(), o.sphere.w) } else { occ.hides_object(o.root, o.cell, o.sphere.truncate(), o.sphere.w) };
        match second {
            None => {
                if hides(&occluders.0) {
                    *v = Visibility::Hidden;
                }
            }
            // Two views: hidden when both drop it, else left out of the
            // view that does ([`each_view`]).
            Some(s) => match (hides(&occluders.0), hides(s)) {
                (true, true) => *v = Visibility::Hidden,
                (true, false) => split.roots[0].push(e),
                (false, true) => split.roots[1].push(e),
                (false, false) => {}
            },
        }
    }
}

/// The occluders for view `v`: the curtains of the loaded locations (all
/// without the streaming).
fn pick(v: &View, curtains: &Curtains, stream: Option<&crate::world::stream::WorldStream>) -> Occluders {
    let loaded = |l: u8| stream.is_none_or(|s| s.streaming.cache.location_is_loaded(usize::from(l)));
    let (lo, hi) = ssx3_fx::occluder::view_box(v);
    Occluders::select(curtains.0.iter().filter(|(l, _)| loaded(*l)).map(|(_, c)| c), v, lo, hi)
}

/// The view a camera draws with: its place and axes, its planes
/// (`crate::render::projection::planes`: the vertical field of view, the aspect
/// ratio, near and far, metres), the window's scales and the letterbox's
/// crop of the height.
fn view_of(place: &GlobalTransform, (fov, aspect, near, far): (f32, f32, f32, f32), [sx, sy]: [f32; 2], crop: f32) -> View {
    let tan_y = (fov * 0.5).tan();
    View {
        eye: game(place.translation()) * 100.0,
        right: game(place.right().into()),
        up: game(place.up().into()),
        forward: game(place.forward().into()),
        tan_x: tan_y * aspect / sx,
        tan_y: tan_y * crop / sy,
        near: near * 100.0,
        far: far * 100.0,
    }
}

/// A Bevy direction in game axes (Z up).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// Which racers are in view `v`, each by its box as its last tick left it.
fn visible(ride: &crate::ride::Ride, v: &View, occluders: &Occluders, hips: &[Option<Vec3>]) -> Vec<bool> {
    ride.race
        .racers
        .iter()
        .enumerate()
        .map(|(k, racer)| {
            // Not set up yet (`Rider+0x880` short of 7: a computer rider
            // made anew, its set-up stepped a tick at a time).
            if !crate::ride::set_up(ride, k) {
                return false;
            }
            // Hidden for good before its deletion (`Rider+0x884`,
            // `riders_ai_hide`).
            if ride.ai_hidden.is_some() && matches!(racer.control, ssx3_race::race::Control::Ai(_)) {
                return false;
            }
            // Hidden (`Rider+0xAD0`: an actor's byte `+0x04`, set by the
            // cinematic's begin, cleared by `rider_object_restart`).
            if crate::nis::driven(ride, k).is_some_and(|i| i.own) {
                return false;
            }
            // A racer a cinematic drives: the box `rider_actor_step` leaves
            // (`0x124788`: about its hips' x and y and its root's height, in
            // its frame's axes), no lost board.
            if let Some(a) = ride.cine.acting.get(k).and_then(Option::as_ref) {
                let (forward, side, up) = a.axes();
                let at = hips.get(k).copied().flatten().map_or(a.pos, |h| Vec3::new(h.x, h.y, a.pos.z));
                return view::rider_visible(v, view::rider_bounds(at, side, forward, up), None) && !occluders.hides_rider(a.pos);
            }
            // The rider's box (`rider_bounds`, `+0x400`) as its last
            // post-step left it: about its root at the tick.
            let b = &racer.board;
            let root = b.pos;
            // The frame's side (`+0x1A0`), forward and up.
            let forward = b.frame_forward();
            let rider = view::rider_bounds(root, forward.cross(b.up), forward, b.up);
            let lost = b.lost_board.map(|l| view::spheres_bounds(&l.spheres(b.size())));
            // Without a lost board, a rider in view is then tested against
            // the occluders by its sphere (`+0x420`: its root, 250 cm).
            view::rider_visible(v, rider, lost) && (lost.is_some() || !occluders.hides_rider(root))
        })
        .collect()
}

/// A rider's part at a level of detail and its visibility.
type LevelParts = (&'static crate::rider::RiderLevel, &'static mut Visibility);

/// A board's mesh at a level of detail, its board and its visibility.
type BoardParts = (&'static ChildOf, &'static crate::rider::BoardLevel, &'static mut Visibility);
type BoardPartsOnly = (Without<RacerIndex>, Without<BoardOf>, Without<crate::rider::RiderLevel>);

#[allow(clippy::too_many_arguments)]
fn decide(
    ride: Option<Res<crate::ride::Ride>>,
    blend: crate::display::Blend,
    cameras: Query<(&Camera, &GlobalTransform, &Projection, Has<crate::ride::ChaseCam>), crate::views::MainView>,
    second: Query<(&Camera, &GlobalTransform, &Projection), With<crate::views::SecondView>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut last_race: Local<crate::mode::Fresh<Option<View>>>,
    mut in_view: ResMut<InView>,
    mut models: Query<(&RacerIndex, &mut Visibility), Without<BoardOf>>,
    (mut boards, mut board_levels): (Query<(&BoardOf, &mut Visibility)>, Query<BoardParts, BoardPartsOnly>),
    mut levels: Query<LevelParts, (Without<RacerIndex>, Without<BoardOf>)>,
    riders: Query<(&RacerIndex, &crate::rider::Rider)>,
    globals: Query<&GlobalTransform>,
    curtains: Option<Res<Curtains>>,
    stream: Option<Res<crate::world::stream::WorldStream>>,
    mut occluders: ResMut<ViewOccluders>,
    (screen, mut split, args): (Res<crate::render::screen::Screen>, ResMut<SplitDraw>, Res<crate::Args>),
) {
    let last_race = last_race.get(&race_epoch);
    in_view.0.clear();
    split.on = false;
    split.roots.iter_mut().for_each(Vec::clear);
    split.dropped.iter_mut().for_each(|d| d.clear());
    occluders.0 = Occluders::default();
    occluders.1 = None;
    occluders.2 = None;
    let Some((place, chasing, (fov, aspect, near, far), [sx, sy])) = cameras.iter().find(|(c, ..)| c.is_active).and_then(|(_, g, p, chasing)| Some((g, chasing, crate::render::projection::planes(p)?, crate::render::projection::scale(p)))) else { return };
    // The renderer's screen window (the screen mode's and the letterbox's,
    // `ssx3_race::nis::Letterbox::window`) scales the projection and clips
    // the race camera's picture to its height (`render_set_projection`,
    // `0x3765B0`), as the display shows it (`crate::render::screen`); the view's
    // shape is the display's (a share of it with two views), not the
    // window's pixels.
    let (display, window) = (screen.display, screen.window);
    let (crop, aspect) = match &ride {
        Some(ride) if chasing => (display.window(&window).1, display.aspect / crate::views::count(ride) as f32),
        _ => (1.0, aspect),
    };
    let v = view_of(place, (fov, aspect, near, far), [sx, sy], crop);
    // The `field-of-view` mod's seam: the chase camera draws at the mod's
    // angle (`crate::ride::chase_camera`), so `v` is what is shown; which
    // riders `rider_draw` reaches, which the ticks read, is still from the
    // game's own angle, the view as it would be without the mod.
    let fov_mod = crate::mods::camera::fov_on(&args);
    let game_v = match &ride {
        Some(ride) if chasing && fov_mod => ride.camera.as_ref().map(|c| view_of(place, (crate::views::vertical_fov(c.fov, crate::views::count(ride)), aspect, near, far), [sx, sy], crop)),
        _ => None,
    };
    if let Some(curtains) = &curtains {
        occluders.0 = pick(&v, curtains, stream.as_deref());
    }
    occluders.1 = Some(v);
    // Split screen: the second view, with its own occluders.
    let second_at = second.iter().find(|(c, ..)| c.is_active).and_then(|(_, g, p)| Some((g, crate::render::projection::planes(p)?, crate::render::projection::scale(p))));
    let v2 = second_at.map(|(g, planes, scale)| view_of(g, planes, scale, 1.0));
    // The same for the second view's camera (`crate::views`).
    let game_v2 = match (&ride, second_at) {
        (Some(ride), Some((g, (_, aspect, near, far), scale))) if fov_mod => ride.second.as_ref().and_then(|s| s.camera.as_ref().map(|c| view_of(g, (crate::views::vertical_fov(c.fov, s.views), aspect, near, far), scale, 1.0))),
        _ => None,
    };
    if let Some(v2) = v2 {
        let o = curtains.as_ref().map(|c| pick(&v2, c, stream.as_deref())).unwrap_or_default();
        occluders.2 = Some((o, v2));
    }
    let Some(ride) = ride else { return };
    let alpha = blend.alpha();
    // Each racer's hips bone in the world (game axes, cm).
    let mut hips = vec![None; ride.race.racers.len()];
    for (index, rider) in &riders {
        if let (Some(h), Some(g)) = (hips.get_mut(index.0), rider.joints.first().and_then(|&j| globals.get(j).ok())) {
            *h = Some(game(g.translation()) * 100.0);
        }
    }
    in_view.0 = visible(&ride, &v, &occluders.0, &hips);
    // A rider's model is shared by both views' cameras: shown when it is in
    // either view (`riders_draw` runs for each view), and left out of the
    // camera of a view it isn't in ([`each_view`]).
    let in_second = occluders.2.as_ref().map(|(o, v2)| visible(&ride, v2, o, &hips));
    if let Some(in2) = &in_second {
        split.on = true;
        split.riders = [in_view.0.clone(), in2.clone()];
        for (k, in2) in in2.iter().enumerate() {
            in_view.0[k] |= in2;
        }
    }
    // Which riders the game draws: those in the chase camera's view, which
    // is the race camera's (`chase_camera`). Another camera drawing (the fly
    // camera, `crate::ui::inspect`'s) takes the race camera's view as the chase
    // camera would place it (its last, while there is none: the frame after
    // a restart), so it changes only what is shown, not `rider_draw`'s level
    // of detail, which the ticks read.
    let race_occluders = |r: &View| curtains.as_ref().map(|c| pick(r, c, stream.as_deref())).unwrap_or_default();
    // With `field-of-view`, the riders the game's own second view holds.
    let in2_game = match (&in_second, &game_v2) {
        (Some(_), Some(g)) => Some(visible(&ride, g, &race_occluders(g), &hips)),
        (in2, _) => in2.clone(),
    };
    let seen = if chasing {
        match &game_v {
            Some(g) => {
                let mut seen = visible(&ride, g, &race_occluders(g), &hips);
                for (k, in2) in in2_game.iter().flatten().enumerate() {
                    seen[k] |= in2;
                }
                seen
            }
            None => in_view.0.clone(),
        }
    } else {
        let race = ride.camera.as_ref().map(|c| {
            let (eye, look) = (ride.cam_prev.0.lerp(c.view, alpha), ride.cam_prev.1.lerp(c.look, alpha));
            let t = Transform::from_translation(crate::world::to_bevy(eye.to_array())).looking_at(crate::world::to_bevy(look.to_array()), Vec3::Y);
            let tan_y = (ssx3_race::camera::vertical_fov(c.fov) * 0.5).tan();
            let ([sx, sy], height) = (display.scales(&window), display.window(&window).1);
            View { eye, right: game(t.right().into()), up: game(t.up().into()), forward: game(t.forward().into()), tan_x: tan_y * display.aspect / sx, tan_y: tan_y * height / sy, near: c.near, far: c.far }
        });
        if race.is_some() {
            *last_race = race;
        }
        last_race.as_ref().map_or_else(|| vec![false; in_view.0.len()], |r| visible(&ride, r, &race_occluders(r), &hips))
    };
    if chasing {
        // Kept for a camera taking the chase camera's place.
        *last_race = Some(game_v.unwrap_or(v));
    }
    // `rider_draw` for those in view: the level of detail (`rider_lod`, by
    // the rider's depth before the race camera, as the spray takes it) and
    // `+0xB1C`; the others keep what it last left.
    let InView(now, drawn, meshes) = &mut *in_view;
    drawn.resize(now.len(), view::Drawn::default());
    meshes.resize(now.len(), 0);
    // The rider's place is its root (`+0x110`, the `+0x6C0` vtable's
    // `+0x2C`): a cinematic's actor's where its object put it
    // (`crate::nis::Acting::pos`), not the race's board left behind.
    let root = |racer: &ssx3_race::race::Racer| ride.cine.acting.get(racer.board.index as usize).and_then(Option::as_ref).map_or(racer.board.pos, |a| a.pos);
    let depth = |c: &ssx3_race::camera::Camera, racer: &ssx3_race::race::Racer| (root(racer) - c.view).dot((c.look - c.view).normalize_or_zero());
    let lod_in = |c: &ssx3_race::camera::Camera, racer: &ssx3_race::race::Racer| view::rider_lod(depth(c, racer), c.fov.tan());
    // The `far-detail` mod's seam: the meshes at its distances.
    let far = crate::render::tess::far_detail(&args);
    // The `field-of-view` mod's seam: the meshes shown chosen at the angle
    // drawn (`drawn[k].lod`, which the ticks read, stays at the game's).
    let shown_fov = |c: &ssx3_race::camera::Camera| if chasing { crate::mods::camera::drawn_fov(&args, c.fov, c.scripted()) } else { c.fov };
    let mesh_in = |c: &ssx3_race::camera::Camera, racer: &ssx3_race::race::Racer| match far {
        None if fov_mod => view::rider_lod(depth(c, racer), shown_fov(c).tan()),
        None => lod_in(c, racer),
        Some(f) => view::rider_lod(f.rider_depth(depth(c, racer)), shown_fov(c).tan()),
    };
    for (k, racer) in ride.race.racers.iter().enumerate().filter(|&(k, _)| seen[k]) {
        let lod = ride.camera.as_ref().map_or(0, |c| lod_in(c, racer));
        drawn[k].draw(lod);
        meshes[k] = ride.camera.as_ref().map_or(0, |c| mesh_in(c, racer));
    }
    // Split screen: each view's riders drawn at their level there, the
    // first view's then the second's (`riders_draw` per view; the second
    // view's draw leaves `+0x898` and only ever clears `+0xB1C`).
    if let Some(in2) = &in_second {
        split.lods[0] = meshes.clone();
        let second_camera = ride.second.as_ref().and_then(|s| s.camera.as_ref());
        let in2 = in2_game.as_ref().unwrap_or(in2);
        for (k, racer) in ride.race.racers.iter().enumerate().filter(|&(k, _)| in2[k]) {
            let lod = second_camera.map_or(0, |c| lod_in(c, racer));
            drawn[k].draw_second(lod);
            meshes[k] = second_camera.map_or(0, |c| mesh_in(c, racer));
        }
        split.lods[1] = meshes.clone();
    }
    let shown = |k: usize| if in_view.of(k) { Visibility::Inherited } else { Visibility::Hidden };
    for (index, mut visibility) in &mut models {
        visibility.set_if_neq(shown(index.0));
    }
    for (of, mut visibility) in &mut boards {
        visibility.set_if_neq(shown(of.0));
    }
    // The model at the level `rider_draw` last drew it (either view's in
    // split screen, each camera then keeping its own, [`each_view`]), its
    // slots shown as the cinematic's acting leaves them
    // (`crate::rider::slot_shown`).
    for (part, mut visibility) in &mut levels {
        let Ok((index, rider)) = riders.get(part.root) else { continue };
        let lod = in_view.2.get(index.0).copied().unwrap_or(0);
        let at_level = part.level == lod || (split.on && split.lods.iter().any(|l| l.get(index.0) == Some(&part.level)));
        let acting = ride.cine.acting.get(index.0).and_then(Option::as_ref);
        let hidden = acting.is_some_and(|a| a.flags[2] != 0) && rider.nis_hide.contains(&part.slot);
        visibility.set_if_neq(if at_level && crate::rider::slot_shown(part.slot, acting.is_some(), acting.is_some_and(|a| a.pda), hidden) { Visibility::Inherited } else { Visibility::Hidden });
    }
    // The board, a part of the game's model, at the same level.
    for (parent, level, mut visibility) in &mut board_levels {
        let Ok((of, _)) = boards.get(parent.parent()) else { continue };
        let lod = in_view.2.get(of.0).copied().unwrap_or(0);
        let at_level = level.0 == lod || (split.on && split.lods.iter().any(|l| l.get(of.0) == Some(&level.0)));
        visibility.set_if_neq(if at_level { Visibility::Inherited } else { Visibility::Hidden });
    }
}
