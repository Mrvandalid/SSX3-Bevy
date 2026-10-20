//! The riders' lighting (`docs/code/render.md`, *Light sets*;
//! [`ssx3_fx::light`]): each tick every racer's effects record eases its
//! light set toward the WorldPainter Lighting setting's at the rider
//! (`fx_view_step` `0x2ED1B8`) and, one tick in three, picks the eight
//! lights of the octree's near set in its box reaching the hips most
//! strongly (`world_collect_near` `0x332880`, `rider_pick_lights`
//! `0x122088`);
//! each frame the rider's set is built from it (`rider_lighting`
//! `0x1220D8`: the rim seen from the camera, the picked lights, the board's)
//! and handed to the rider's and the board's materials.

use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_formats::irradiance::{Irradiance, LightSet};
use ssx3_formats::world::light::Light;
use ssx3_fx::light::{self, ViewLighting};

use crate::render::gs::RiderMaterial;
use crate::rider::{Rider, RiderMaterials};

pub struct RiderLightPlugin;

impl Plugin for RiderLightPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<Views>()
            .add_systems(FixedPostUpdate, (place_lights, step_views.after(crate::fx::trail::step_trails).run_if(crate::ride::riders_tick)).chain())
            .add_systems(PostUpdate, light_riders.after(bevy::transform::TransformSystems::Propagate).in_set(crate::mode::RaceSystems));
    }
}

/// The board of racer `k`, lit with its rider.
#[derive(Component)]
pub struct BoardOf(pub usize);

/// A model that isn't a racer's lit as racer `k`'s view lights it, at its
/// own place (a rider's hips, else the entity's): the `online` mod's
/// ghosts (`crate::mods::online`) and their boards. None with the mod off.
#[derive(Component)]
pub struct LitAs(pub usize);

/// What the riders are lit by, handed over at load: the light sets of
/// `IRR.DAT`, the default set (`0x22E170`, by the event raced) and the
/// world's lights as placed in the octree.
#[derive(Resource)]
pub struct Lighting {
    pub irr: Irradiance,
    pub default: usize,
    /// Every location's lights, at fixed indices; only the loaded
    /// locations' in the octree ([`place_lights`]).
    pub lights: light::WorldLights,
    /// Each light's location.
    pub locations: Vec<u8>,
    /// The locations with lights, ascending.
    lit: Vec<u8>,
    /// The world's one octree's roots.
    pub roots: ssx3_fx::octree::Roots,
    /// The locations whose lights are placed, in the order they loaded.
    placed: Vec<u8>,
    /// The octree's removal count (`+0xA0`) as far as it shows: a step for
    /// each check that found a location gone (its lights, patches,
    /// instances and triggers leave the octree as it unloads,
    /// `chunkresolve_block_unloaded` `0x3AAFE8` and
    /// `worldcache_location_close`; nothing else removes one in a race).
    pub removals: u64,
    /// The locations loaded at the last check.
    loaded: Vec<u8>,
    /// Whether the octree has been filled once.
    filled: bool,
}

impl Lighting {
    /// The world's `lights` (with their locations), none placed yet.
    pub fn new(irr: Irradiance, default: usize, roots: ssx3_fx::octree::Roots, lights: Vec<(u8, ssx3_formats::world::light::Light)>) -> Self {
        let locations: Vec<u8> = lights.iter().map(|(l, _)| *l).collect();
        let mut lit = locations.clone();
        lit.sort_unstable();
        lit.dedup();
        let mut lights = light::WorldLights::new(lights.into_iter().map(|(_, l)| l));
        lights.place(&roots, std::iter::empty());
        Lighting { irr, default, lights, locations, lit, roots, placed: Vec::new(), removals: 0, loaded: Vec::new(), filled: false }
    }
}

/// The lights of the loaded locations only, as the loader places them
/// (`chunkresolve_block_loaded`: each kind-6 block of a location's base page
/// as it comes in, from state 2 to 5) and takes them out
/// (`worldcache_location_close`, state 4 to 0, with `rtl_boxes_clear` and
/// every rider's lights picked again: `world_location_unloaded_refresh`,
/// the octree's removal count). A location's lights count from its loading
/// to its closing (states 5, 6, 3, 4). Without the streaming (looking round
/// the mountain) every location is loaded.
fn place_lights(lighting: Option<ResMut<Lighting>>, stream: Option<Res<crate::world::stream::WorldStream>>) {
    use ssx3_fx::stream::Zone;
    let Some(mut lighting) = lighting else { return };
    let loaded = |l: u8| match &stream {
        Some(s) => matches!(s.streaming.cache.zone(usize::from(l)), Some(Zone::Loaded | Zone::Active | Zone::Leave | Zone::Leaving)),
        None => true,
    };
    // Any location gone, lit or not, counts.
    let now: Vec<u8> = match &stream {
        Some(s) => (0..=u8::MAX).take_while(|&l| s.streaming.cache.zone(usize::from(l)).is_some()).filter(|&l| loaded(l)).collect(),
        None => Vec::new(),
    };
    if lighting.loaded.iter().any(|l| !now.contains(l)) {
        lighting.removals += 1;
    }
    if lighting.loaded != now {
        lighting.loaded = now;
    }
    if lighting.filled && lighting.placed.iter().all(|&l| loaded(l)) && lighting.lit.iter().all(|l| !loaded(*l) || lighting.placed.contains(l)) {
        return;
    }
    let kept: Vec<u8> = lighting.placed.iter().copied().filter(|&l| loaded(l)).collect();
    let mut came: Vec<u8> = lighting.lit.iter().copied().filter(|&l| loaded(l) && !kept.contains(&l)).collect();
    // Locations in by the same check go in as their base pages' blocks
    // resolved (`chunkresolve_block_loaded`: the pages in the order read).
    if let Some(s) = &stream {
        let cache = &s.streaming.cache;
        came.sort_by_key(|&l| cache.index().locations.get(usize::from(l)).map_or(0, |loc| cache.arrived(i16::try_from(loc.base_page).unwrap_or(-1))));
    }
    let Lighting { lights, locations, roots, placed, filled, .. } = &mut *lighting;
    *placed = kept.into_iter().chain(came).collect();
    let order: Vec<usize> = placed.iter().flat_map(|&p| locations.iter().enumerate().filter(move |&(_, &l)| l == p).map(|(i, _)| i)).collect();
    lights.place(roots, order);
    *filled = true;
}

/// How many lights a rider takes (`rider_pick_lights`'s 8, into
/// `Rider+0x794`).
const PICKED: usize = 8;

/// Each racer's effects record's lighting and its picked lights (indices
/// into [`Lighting::lights`]).
#[derive(Resource, Default)]
pub(crate) struct Views {
    views: Vec<ViewLighting>,
    picked: Vec<Vec<usize>>,
    /// The lights' removal count each rider's lights were picked at.
    gathered: Vec<u64>,
}

impl Views {
    /// Racer `k`'s light set from the course's Lighting setting at it (the
    /// effects record's, before the rim and the picked lights): for the
    /// mods' drawings (`crate::mods::snow_spray`).
    pub(crate) fn course_set(&self, k: usize) -> Option<&LightSet> {
        self.views.get(k).map(|v| &v.set)
    }
}

/// The set a rider is drawn with before any is built, and in the tools:
/// 0x80 every channel, the texture as it is.
pub fn neutral() -> LightSet {
    let mut s = light::clear();
    s.0[0] = [128.5 / 255.0; 4];
    s
}

fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// The riders' tick phase 9 for the lighting (`fx_view_step` after the
/// ground colour, `crate::fx::trail`) and phase 1's light picking
/// (`rider_tick_begin` `0x120F20`: when the tick and the rider's index agree
/// modulo 3).
fn step_views(mut seen: Local<u32>, ride: Option<Res<crate::ride::Ride>>, lighting: Option<Res<Lighting>>, trails: Res<crate::fx::trail::Trails>, before: Res<crate::render::fog::PainterBefore>, mut views: ResMut<Views>) {
    let (Some(ride), Some(lighting)) = (ride, lighting) else { return };
    let racers = &ride.race.racers;
    if views.views.len() != racers.len() {
        views.views = vec![ViewLighting::default(); racers.len()];
        views.picked = vec![Vec::new(); racers.len()];
        views.gathered = vec![lighting.removals; racers.len()];
    }
    // Every view asks the WorldPainter of gp+0x788: the player's location
    // (your rider's query before its own write, `crate::render::fog::PainterBefore`).
    let Views { views, picked, gathered } = &mut *views;
    if crate::render::fog::queries_restarted(Some(&ride), &mut seen) {
        views.iter_mut().for_each(|v| v.query.restart());
    }
    for (k, (view, racer)) in views.iter_mut().zip(racers).enumerate() {
        let b = &racer.board;
        // At the ground point (`Rider+0x460`), which stays at the takeoff
        // through a jump.
        let painter = ride.painters.get(&before.for_racer(&ride, k));
        // A rider a cinematic drives: the ground point its interface's
        // probe left (`rider_interface_probe`), its box the actor step's
        // (`+0x400`) and its hips as that step posed them.
        let driven = crate::nis::driven(&ride, k);
        let acted = ride.cine.acting.get(k).and_then(Option::as_ref);
        let point = driven.map_or(b.ground.point, |i| i.point);
        view.query(painter, point.x, point.y, racer.shade);
        let second = trails.colours.get(k).map_or(ssx3_fx::ground::WHITE, |c| c.1);
        view.step_set(second, &lighting.irr, lighting.default);
        // On the other ticks the game refreshes too when the octree has lost
        // an object since the near set was gathered (its count `+0xA0`, by a
        // location's unloading, [`place_lights`], or a trigger's removal),
        // or while the mission recorder records or plays (`0x1448A8`; never
        // in retail).
        if ride.race.tick.rem_euclid(3) == (k as i64) % 3 || gathered[k] != lighting.removals {
            gathered[k] = lighting.removals;
            let hips = acted.and_then(|a| a.hips).unwrap_or_else(|| b.posed.hips.map_or(b.pos + b.normal * 90.0, |(h, _)| b.pos + h));
            // The near set (`world_collect_near` `0x332880`) in the rider's
            // box from its last post-step (`rider_bounds`), an actor's
            // from its step.
            let forward = b.frame_forward();
            let (lo, hi) = if acted.is_some() { b.contacts.bounds } else { light::rider_box(b.pos, forward.cross(b.up), forward, b.up) };
            let near = lighting.lights.near(lo, hi);
            picked[k] = lighting.lights.pick(&near, hips, PICKED);
        }
    }
}

/// A part's light set (in its slot, `crate::render::dynamic`) and whether it's
/// added (its pipeline: the material prepared again when that changes).
fn set_material(dynamic: &mut crate::render::dynamic::Dynamic<RiderMaterial>, materials: &mut Assets<RiderMaterial>, h: &Handle<RiderMaterial>, set: &LightSet, additive: bool) {
    dynamic.edit(materials, h, |m| m.set_light(set));
    if materials.get(h).is_some_and(|m| m.additive != additive)
        && let Some(mut m) = materials.get_mut(h)
    {
        m.set_additive(additive);
    }
}

/// `rider_lighting` (`0x1220D8`) each frame for each racer, at the hips as
/// drawn, seen from the camera; the set to the racer's materials.
#[allow(clippy::too_many_arguments)]
fn light_riders(
    ride: Option<Res<crate::ride::Ride>>,
    lighting: Option<Res<Lighting>>,
    views: Res<Views>,
    cameras: Query<&GlobalTransform, crate::views::MainView>,
    riders: Query<(&Rider, &crate::ride::RacerIndex, &RiderMaterials)>,
    boards: Query<(&BoardOf, &RiderMaterials)>,
    lit_as: Query<(Entity, Option<&Rider>, &LitAs, &RiderMaterials)>,
    globals: Query<&GlobalTransform>,
    mut materials: ResMut<Assets<RiderMaterial>>,
    mut dynamic: ResMut<crate::render::dynamic::Dynamic<RiderMaterial>>,
) {
    let (Some(ride), Some(lighting)) = (ride, lighting) else { return };
    let Some(eye) = cameras.iter().next().map(|c| game(c.translation())) else { return };
    let mut sets: Vec<Option<(LightSet, bool)>> = vec![None; views.views.len()];
    for (rider, index, mats) in &riders {
        let (Some(view), Some(racer)) = (views.views.get(index.0), ride.race.racers.get(index.0)) else { continue };
        let Some(hips) = rider.flap_bones[2].and_then(|j| rider.joints.get(j)).and_then(|&e| globals.get(e).ok()).map(|g| game(g.translation())) else { continue };
        let lights: Vec<&Light> = views.picked[index.0].iter().filter_map(|&i| lighting.lights.lights.get(i)).collect();
        let set = light::rider_set(view, eye, hips, &lights, racer.board.boosts.trick_boost > 0.0);
        // `rider_draw`'s arguments to `model_draw`: the fourth (machine
        // `+0xA0`, set by nothing in a race, or the trick level over 10) for
        // every part but the board's flex.
        let level_up = racer.tricks.level > 10;
        for h in &mats.0 {
            set_material(&mut dynamic, &mut materials, h, &set, level_up);
        }
        sets[index.0] = Some((set, racer.board.boosts.trick_boost > 0.0 || level_up));
    }
    // The `online` mod's ghosts: racer `k`'s view and lights, at the
    // ghost's hips (its board's place); no trick glow.
    for (e, rider, of, mats) in &lit_as {
        let (Some(view), Some(picked)) = (views.views.get(of.0), views.picked.get(of.0)) else { continue };
        let at = rider.and_then(|r| r.flap_bones[2].and_then(|j| r.joints.get(j).copied())).unwrap_or(e);
        let Ok(at) = globals.get(at).map(|g| game(g.translation())) else { continue };
        let lights: Vec<&Light> = picked.iter().filter_map(|&i| lighting.lights.lights.get(i)).collect();
        let set = light::rider_set(view, eye, at, &lights, false);
        for h in &mats.0 {
            set_material(&mut dynamic, &mut materials, h, &set, false);
        }
    }
    for (board, mats) in &boards {
        let Some(Some((set, added))) = sets.get(board.0) else { continue };
        for h in &mats.0 {
            // The third (the trick boost's `+0xA4`, `fx_trick_glow_step`
            // `0x2EAAF8`, or the level over 10) for the board's flex (part
            // id 2).
            set_material(&mut dynamic, &mut materials, h, set, *added);
        }
    }
}
