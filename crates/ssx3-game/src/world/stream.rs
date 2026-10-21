//! The world's streaming (`ssx3_fx::stream`, `docs/code/loading.md`) and
//! the draw test's half that hangs on it (`0x229FB8`, `0x22A118`): an
//! instance or a patch is drawn only while its location is active and its
//! leaf page loaded.
//!
//! A race loads its event's sections as the game's load does
//! (`section_load_event`, every one activated) and streams the leaf pages by
//! the race camera's eye each tick; while the camera's view isn't streamed
//! in, the race is held (the GameModule's wait). Looking round the mountain
//! without a race, every location is active and every page in.

use bevy::prelude::*;
use ssx3_formats::world::{sdb, ssb};
use ssx3_fx::stream::{Cache, Eye, Streaming};

pub struct StreamPlugin;

impl Plugin for StreamPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, (tick.before(crate::ride::RaceTick), prefetch.after(crate::ride::RaceTick)))
            .add_systems(PostUpdate, (show_terrain, show_copies).before(bevy::camera::visibility::VisibilitySystems::CheckVisibility).in_set(crate::mode::RaceSystems));
    }
}

/// The streaming, and whether the race is held this tick.
#[derive(Resource)]
pub struct WorldStream {
    pub streaming: Streaming,
    pub held: bool,
    /// A blocking load held it (the sections' `+0x1D0` clear as the tick
    /// began): the state step runs alone (`state_steps`).
    pub blocking: bool,
    /// The draw's pause (`GenericStreamPause`, `0x22AFF8`): a view isn't
    /// streamed in as the draw's prefetch left them, so the GameModule's
    /// draw returns before anything, `gfx_end_frame` too, and the screen
    /// keeps the last frame (`crate::render::present`).
    pub undrawn: bool,
    /// The cache's changes when the terrain's and copies' visibility was
    /// last set.
    shown: Option<u64>,
    /// Which locations were loaded (`zones_location_is_loaded`) and which
    /// active as the scripts and the collision last heard
    /// ([`location_scripts`]).
    loaded: Vec<bool>,
    active: Vec<bool>,
    /// Per location, the boxes its blocks file in the world's one octree
    /// (`ssx3_fx::octree::world_boxes_by_location`; [`WorldStream::set_world`]),
    /// and the roots the locations loaded so far have grown.
    boxes: std::sync::Arc<Vec<Vec<(Vec3, Vec3)>>>,
    pub roots: ssx3_fx::octree::Roots,
}

impl WorldStream {
    /// The world's boxes by location, and the roots the load's locations
    /// grow (`octree_insert` as each block arrives).
    pub fn set_world(&mut self, w: &ssx3_formats::world::World) {
        let mut boxes = vec![Vec::new(); self.loaded.len()];
        for (l, b) in ssx3_fx::octree::world_boxes_by_location(w) {
            if let Some(v) = boxes.get_mut(usize::from(l)) {
                v.push(b);
            }
        }
        self.roots = ssx3_fx::octree::Roots::default().grown(boxes.iter().zip(&self.loaded).filter(|(_, on)| **on).flat_map(|(b, _)| b.iter().copied()));
        self.boxes = std::sync::Arc::new(boxes);
    }

    /// Which locations are loaded (`zones_location_is_loaded`) and which
    /// active (zone 6).
    pub fn locations(&self) -> (Vec<bool>, Vec<bool>) {
        (self.loaded.clone(), self.active.clone())
    }

    /// The draw test's streaming half for an instance (`+0x7D`, `+0x7E`).
    pub fn instance_drawn(&self, (location, page): (u8, i16)) -> bool {
        self.streaming.cache.instance_drawn(location, page)
    }
}

/// The streaming over the disc's stream index (the `.sdb` beside the
/// `.ssb`) and each page's chunks in `ssb`. For a race on `location`, its
/// event's sections are loaded and activated; else every location and page
/// is in; a view for each of the race's `players` (a camera each,
/// `crate::views`). `None` without the index.
pub fn load(world: &std::path::Path, ssb_bytes: &[u8], race: Option<u8>, players: usize) -> Option<WorldStream> {
    let index = ssx3_formats::data::read(world.with_extension("sdb")).ok().and_then(|d| sdb::parse(&d).map_err(|e| error!("stream index: {e}")).ok())?;
    let chunks = index.pages.iter().map(|p| ssb::group_chunks(ssb_bytes, p.offset as usize).unwrap_or(1)).collect();
    let names: Vec<String> = index.locations.iter().map(|l| l.name.clone()).collect();
    let mut streaming = Streaming::new(Cache::new(index, chunks), players);
    let event = race.and_then(|l| names.get(usize::from(l))).and_then(|n| ssx3_fx::sky::section(n)).and_then(ssx3_fx::sky::event_of);
    match event {
        Some(event) => {
            streaming.load_sections(event);
            let active: Vec<&str> = (0..names.len()).filter(|&l| streaming.cache.zone(l) == Some(ssx3_fx::stream::Zone::Active)).map(|l| names[l].as_str()).collect();
            info!("streaming: event {event}, active {active:?}");
        }
        None => streaming.cache.all_in(),
    }
    let loaded = (0..names.len()).map(|l| streaming.cache.location_is_loaded(l)).collect();
    let active = (0..names.len()).map(|l| streaming.cache.zone(l) == Some(ssx3_fx::stream::Zone::Active)).collect();
    Some(WorldStream { streaming, held: false, blocking: false, undrawn: false, shown: None, loaded, active, boxes: Default::default(), roots: Default::default() })
}

/// The events' orders (the events table's `+0x5C`, `0x43D550` + 100 ×
/// event; read from the executable): 0–4 the races', 6–22 events 5–21's;
/// none 5, the debug track's −1.
const ORDERS: [i32; 22] = [0, 1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22];

/// The event with a given order (`0x144CE0`): 22 (the debug track) when
/// none has it.
pub(crate) fn event_by_order(order: i32) -> usize {
    ORDERS.iter().position(|&o| o == order).unwrap_or(22)
}

/// Native 68's streaming modes (`native_stream_zone`, `0x301F38`): 0 the
/// event `order`'s sections streamed (`section_stream_event`), 2 loaded
/// (`section_load_event`), each with the change's `kind` (0 none), and 5
/// the skies' swap allowed (`+0x1A4`).
pub(crate) fn zone(streaming: &mut Streaming, mode: i32, order: i32, kind: u8) {
    // The debug track (22) has no sections in the port's table.
    let event = event_by_order(order);
    if event >= ssx3_fx::sky::EVENTS.len() {
        return;
    }
    match mode {
        0 => streaming.sections.stream_event(event, i32::from(kind)),
        2 => streaming.sections.load_event(event, i32::from(kind), &mut streaming.cache),
        5 => streaming.sections.sky_start = true,
        _ => {}
    }
}

/// The race camera's eye and far plane (game space, cm), once there is one.
/// In split screen player 2's camera's too.
fn eyes(ride: &crate::ride::Ride) -> Option<Vec<Eye>> {
    let first = ride.camera.as_ref()?;
    let second = ride.second.as_ref().and_then(|s| s.camera.as_ref());
    Some(std::iter::once(first).chain(second).map(|c| Eye { eye: c.view, far: c.far }).collect())
}

/// The GameModule's tick, its streaming (`gamemodule_tick` `0x2306A8`):
/// the world's tick, the sections', and whether the race ticks. The
/// cameras are there from the race's load, not yet streamed in, so its
/// first tick is held ([`crate::ride::make_cameras`]).
pub(crate) fn tick(stream: Option<ResMut<WorldStream>>, ride: Option<ResMut<crate::ride::Ride>>, choices: Option<Res<crate::ride::CameraChoices>>, scripts: Option<ResMut<crate::world::WorldScripts>>, roots: Option<ResMut<crate::world::WorldRoots>>, net: Option<Res<crate::mods::online_race::NetGate>>) {
    let (Some(mut stream), Some(mut ride)) = (stream, ride) else { return };
    if let Some(c) = choices {
        crate::ride::make_cameras(&mut ride, &c);
    }
    let Some(eyes) = eyes(&ride) else { return };
    stream.blocking = stream.streaming.blocking();
    let ticks = stream.streaming.tick(&eyes);
    if stream.held == ticks {
        info!("streaming: the race {}", if ticks { "goes on" } else if stream.blocking { "is held: a blocking load" } else { "is held: a view isn't streamed in" });
    }
    stream.held = !ticks;
    // In a race of the `online` mod the locations the race knows are those
    // loaded as it started, on every machine alike: the streaming that
    // each machine's own view drives from then on (its pages, read in
    // turn with the sections) changes only what is drawn
    // (`crate::mods::online_race`; never with the mod off).
    if net.is_some_and(|g| g.frozen) {
        return;
    }
    let mut scripts = scripts;
    let before = stream.roots;
    location_scripts(&mut stream, scripts.as_mut().map(|s| &mut s.scripts), &mut ride.world);
    // What the scripts file at run time grows the roots too (`octree_move`
    // files by `octree_insert`): the RailModifiers' entries
    // (`railmod_update` `0x35BFA8`), the moved instances' by their
    // objects' moving bounds (`wrapper_moving_bounds` `0x356378`) and a
    // MultiSplineModifier's copies' (`multispline_copies_bounds`
    // `0x35A3E0`), made and moved in the last tick's group 1 (its second
    // pass), before this tick's activation walks the roots.
    let world = &ride.world;
    let objects: Vec<(Vec3, Vec3)> = scripts.as_ref().map(|s| s.scripts.runtimes.values().flat_map(|rt| rt.moving().filter_map(|id| rt.moving_bounds(id)).flatten()).collect()).unwrap_or_default();
    let any = !objects.is_empty() || world.rails.railmod_items().next().is_some() || world.stalls.railmod_items().next().is_some();
    let moved = if any { stream.roots.grown(world.rails.railmod_items().chain(world.stalls.railmod_items()).chain(objects)) } else { stream.roots };
    if moved != stream.roots {
        stream.roots = moved;
        if let Some(s) = scripts.as_mut() {
            s.scripts.set_roots(moved);
        }
        info!("streaming: the scripts' rails grew the octree's roots");
    }
    if stream.roots != before {
        crate::ride::set_roots(&mut ride, stream.roots);
    }
    if let Some(mut roots) = roots
        && roots.0 != stream.roots
    {
        roots.0 = stream.roots;
    }
}

/// The locations that came and went in the world's tick, and those
/// activated. A location loaded has its blocks filed: the collision's
/// (`chunkresolve_block_loaded` `0x3AA9B8`: the patches, instances and
/// spline segments into the octree, growing its roots, which the scripts'
/// reach walks from) and its scripts' table (`race_location_loaded`
/// `0x230420`, as its scripts' block arrives); one let go has them leave
/// (`chunkresolve_block_unloaded` `0x3AAFE8`, the roots kept) and loses its
/// scripts, objects and missions (`race_location_unloaded` `0x230350`, from
/// `section_tick`), the collision brought in line; one activated has its
/// patches marked (`zones_location_activate`).
fn location_scripts(stream: &mut WorldStream, mut scripts: Option<&mut ssx3_race::scripted::Scripts>, world: &mut ssx3_rider::collide::CollisionWorld) {
    for l in 0..stream.loaded.len() {
        let cache = &stream.streaming.cache;
        let (now, active) = (cache.location_is_loaded(l), cache.zone(l) == Some(ssx3_fx::stream::Zone::Active));
        // When its base page (which holds its blocks) came in: the order
        // its patches and instances are filed in the octree's lists.
        let arrived = cache.index().locations.get(l).map_or(0, |loc| cache.arrived(i16::try_from(loc.base_page).unwrap_or(-1)));
        if (now, active) == (stream.loaded[l], stream.active[l]) {
            continue;
        }
        let was = stream.loaded[l];
        (stream.loaded[l], stream.active[l]) = (now, active);
        let Ok(location) = u8::try_from(l) else { continue };
        let started = std::time::Instant::now();
        world.set_location(location, now, active);
        if now && !was {
            world.set_arrival(location, arrived);
        }
        if now && !was {
            let roots = stream.roots.grown(stream.boxes.get(l).into_iter().flatten().copied());
            if roots != stream.roots {
                stream.roots = roots;
                if let Some(s) = scripts.as_deref_mut() {
                    s.set_roots(roots);
                }
                info!("streaming: location {l}'s blocks grew the octree's roots");
            }
        }
        if let Some(s) = scripts.as_deref_mut() {
            if now && !was {
                s.location_loaded(location);
            } else if was && !now {
                s.location_unloaded(location, Some(world));
            }
        }
        info!(
            "streaming: location {l} {} ({:.2} ms)",
            match (was, now, active) {
                (false, true, _) => "loaded: its blocks filed, its scripts' table made",
                (true, false, _) => "let go: its blocks and scripts dropped",
                (_, _, true) => "activated",
                _ => "deactivated",
            },
            started.elapsed().as_secs_f64() * 1e3
        );
    }
}

/// The race held while a view isn't streamed in: a run condition for the
/// race's tick. In a race of the `online` mod its session alone says
/// (`crate::mods::online_race::NetGate`): a tick every machine steps
/// whatever its own view (absent with the mod off).
pub fn race_ticks(stream: Option<Res<WorldStream>>, net: Option<Res<crate::mods::online_race::NetGate>>) -> bool {
    if let Some(g) = net {
        return g.go;
    }
    stream.is_none_or(|s| !s.held)
}

/// A system the port runs every fixed tick (the cinematics' poll of their
/// loads, `crate::nis::load_sound_banks`): in a race of the `online` mod
/// only on a tick the session steps, so its count is the same on every
/// machine and in a tick stepped again (with the mod off, always).
pub fn every_tick(net: Option<Res<crate::mods::online_race::NetGate>>) -> bool {
    net.is_none_or(|g| g.go)
}

/// The GameModule's state step runs: the race ticks, or a blocking load
/// holds it (`0x2306A8`: then the state step alone); in a race of the
/// `online` mod, as its session says.
pub fn state_steps(stream: Option<Res<WorldStream>>, net: Option<Res<crate::mods::online_race::NetGate>>) -> bool {
    if let Some(g) = net {
        return g.go;
    }
    stream.is_none_or(|s| !s.held || s.blocking)
}

/// The draw's prefetch (`0x22AFF8` → `cam_stream_prefetch`), once a tick
/// after the race and its camera have stepped.
fn prefetch(stream: Option<ResMut<WorldStream>>, ride: Option<Res<crate::ride::Ride>>) {
    let (Some(mut stream), Some(ride)) = (stream, ride) else { return };
    let Some(eyes) = eyes(&ride) else { return };
    stream.streaming.draw(&eyes);
    stream.undrawn = !stream.streaming.ready();
}

/// A world mesh streamed by a location's state and a leaf page: a terrain
/// cell's patches (`+0x155`, `+0x156`).
#[derive(Component, Clone, Copy)]
pub struct Streamed {
    pub location: u8,
    pub page: i16,
}

/// The terrain's cells shown by the patch test (`world_patch_cull`), when
/// the streaming has changed.
fn show_terrain(stream: Option<ResMut<WorldStream>>, mut cells: Query<(&Streamed, &mut Visibility)>) {
    let Some(mut stream) = stream else { return };
    let changes = stream.streaming.cache.changes();
    if stream.shown == Some(changes) {
        return;
    }
    stream.shown = Some(changes);
    for (s, mut v) in &mut cells {
        let want = if stream.streaming.cache.patch_drawn(s.location, s.page) { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
}

/// A MultiSplineModifier's copies, by the instance they copy.
fn show_copies(stream: Option<Res<WorldStream>>, mut copies: Query<(&crate::world::ScriptCopy, &mut Visibility)>) {
    let Some(stream) = stream else { return };
    for (c, mut v) in &mut copies {
        let want = if stream.instance_drawn(c.stream) { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
}
