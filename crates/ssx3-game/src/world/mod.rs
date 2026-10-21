//! Loads `bam.ssb` and spawns the terrain (one mesh per texture and lightmap,
//! drawn with the GS's two passes, `gs.rs`), the models (shown by their draw
//! flags; the world scripts move some, `ssx3_script`, and the cable cars'
//! cables, [`draw_cables`]) and the port's debug lines (drawn as gizmos
//! every frame while their `[debug]` switches are on, `crate::ui::debug`): race
//! lines thick, AI lines and other splines thin.

pub mod instance_light;
pub mod stream;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::gizmos::config::{DefaultGizmoConfigGroup, GizmoConfigGroup, GizmoConfigStore};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use ssx3_formats::world::{self, mesh, names::Names, texture};
use ssx3_hud::loading::{self, Ease};

use crate::Args;
use crate::mode::RaceApp;
use crate::ui::flycam::FlyCam;

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<GridBits>()
            .init_gizmo_group::<RaceGizmos>()
            .init_gizmo_group::<crate::rider::SkeletonGizmos>()
            .add_systems(OnEnter(crate::mode::AppState::Race), (load, configure_gizmos))
            .add_systems(FixedUpdate, step_scripts)
            // The race's load as it runs over frames behind its loading screen.
            .add_systems(Update, step_load.run_if(resource_exists::<WorldLoad>))
            .add_systems(PostUpdate, crate::world::instance_light::light_instances.after(bevy::camera::visibility::VisibilitySystems::CheckVisibility).in_set(crate::mode::RaceSystems))
            .add_systems(Update, (draw_lines, apply_scripts, sway_plants.after(apply_scripts), hide_scripted, shatter, fade_pieces.after(shatter), wave_flags, late_models.after(wave_flags).after(fade_pieces), draw_particles, draw_halos, animate_crowds, draw_crowd_flashes, draw_cables, scroll_textures, crate::rider::show_skeleton, crate::rider::draw_skeleton, crate::rider::animate, crate::rider::morph_parts.after(crate::rider::animate)).in_set(crate::mode::RaceSystems))
            // Counts every frame, the front end's too.
            .add_systems(Update, screenshot);
    }
}

/// Game space is centimetres with Z up; Bevy is metres with Y up.
pub fn to_bevy(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[2], -p[1]) / 100.0
}

/// Gizmo group for race lines, drawn wider than the default group.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct RaceGizmos;

/// Polylines in Bevy space, by layer, each with a colour: the port's
/// debug drawings, each shown by its switch in the settings' `[debug]`
/// (`crate::ui::debug`; off unless asked).
#[derive(Resource, Default)]
struct Lines {
    race: Vec<(Color, Vec<Vec3>)>,
    ai: Vec<(Color, Vec<Vec3>)>,
    splines: Vec<(Color, Vec<Vec3>)>,
}

/// What the race's load spawns with: the assets, the setup, and the next
/// mode's load when a loading screen is up ([`crate::mode::ModeLoad`]).
#[derive(bevy::ecs::system::SystemParam)]
struct Loader<'w, 's> {
    commands: Commands<'w, 's>,
    args: Res<'w, Args>,
    setup: Res<'w, crate::mode::RaceSetup>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    terrain_materials: ResMut<'w, Assets<crate::render::gs::TerrainMaterial>>,
    model_materials: ResMut<'w, Assets<crate::render::gs::ModelMaterial>>,
    sky_materials: ResMut<'w, Assets<crate::render::gs::SkyMaterial>>,
    rider_materials: ResMut<'w, Assets<crate::render::gs::RiderMaterial>>,
    images: ResMut<'w, Assets<Image>>,
    bindposes: ResMut<'w, Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    career: Res<'w, crate::save::Career>,
    buffers: ResMut<'w, Assets<bevy::render::storage::ShaderBuffer>>,
    mode_load: Option<ResMut<'w, crate::mode::ModeLoad>>,
    clock: ResMut<'w, crate::rand_clock::RandClock>,
    /// A race of the `online` mod's seats (`crate::mods::online_race`);
    /// absent with the mod off.
    online: Option<Res<'w, crate::mods::online_race::Seats>>,
}

/// The world as read off the disc: the part of the load that touches no
/// asset, so it can run away from the frame.
struct Parsed {
    w: world::World,
    stream: Option<crate::world::stream::WorldStream>,
    /// A race's collision (`collide::from_world`), built on the parse's
    /// thread rather than in the ride's stage.
    collision: Option<ssx3_rider::collide::CollisionWorld>,
}

/// Reads and parses the world (`bam.ssb`) and its stream index.
fn parse(world_path: String, tracks: Option<Vec<u8>>, location: Option<u8>, players: usize, collide: bool) -> Result<Parsed, String> {
    let bytes = ssx3_formats::data::read(&world_path).map_err(|e| format!("{world_path}: {e} (run ssx3-extract first, or pass --world)"))?;
    let w = world::World::load(&bytes, |t| tracks.as_ref().is_none_or(|ts| ts.contains(&t))).map_err(|e| format!("bam.ssb parses: {e:?}"))?;
    info!("{} patches, {} splines, {} textures", w.patches.len(), w.splines.len(), w.textures.len());
    // What the draw test streams by (`crate::world::stream`): a race's event's
    // locations, looking round every location.
    let mut stream = crate::world::stream::load(std::path::Path::new(&world_path), &bytes, location, players);
    if let Some(s) = stream.as_mut() {
        s.set_world(&w);
    }
    let collision = location.filter(|_| collide).and_then(|_| {
        let ssb = std::path::Path::new(&world_path);
        let read = |ext: &str| ssx3_formats::data::read(ssb.with_extension(ext)).ok();
        let names = ssx3_formats::world::names::Names::parse(&read("psm")?, &read("phm")?).ok()?;
        // Only the locations the race's load left loaded are in memory: the
        // event's (`section_load_event`); those the stream brings in or lets
        // go later (World Circuit's event changes, native 68) come and go
        // from it as their blocks do (`crate::world::stream`'s tick).
        Some(match stream.as_ref() {
            Some(s) => {
                let (loaded, active) = s.locations();
                let started = std::time::Instant::now();
                let world = ssx3_rider::collide::from_world_streamed(&w, &names, &loaded, &active);
                info!("collision: every location's built in {:.0} ms", started.elapsed().as_secs_f64() * 1e3);
                world
            }
            None => ssx3_rider::collide::from_world(&w, &names),
        })
    });
    Ok(Parsed { w, stream, collision })
}

/// The race's load running over frames while its loading screen is up
/// (`gamemodule_load` runs while cGameLoadScreen ticks and draws, `main_loop`'s
/// switch waiting for it): the world parsed on a thread of its own, then one
/// stage a frame ([`Stage`]), each setting the load's progress as the game's
/// does at its points.
#[derive(Resource)]
struct WorldLoad {
    parse: Option<bevy::tasks::Task<Result<Parsed, String>>>,
    staged: Option<Box<Staged>>,
    started: std::time::Instant,
}

/// What the stages hand on.
struct Staged {
    w: world::World,
    /// The roots of the world's one octree ([`ssx3_fx::octree::world_roots`]).
    roots: ssx3_fx::octree::Roots,
    stage: Stage,
    textures: TextureCache,
    lo: Vec3,
    hi: Vec3,
    default_set: usize,
    vertices: usize,
    racers: Vec<String>,
    collision: Option<ssx3_rider::collide::CollisionWorld>,
    riding: Option<Vec<(Vec3, Vec3)>>,
    trace: bool,
    from: Vec3,
    to: Vec3,
    /// The models' spawn under way ([`ModelSpawn`]), with the skies to
    /// spawn after it and the one shown.
    models: Option<(Box<ModelSpawn>, Vec<u8>, Option<u8>)>,
    /// Which locations the load left loaded (`zones_location_is_loaded`),
    /// by location; none without the stream index.
    loaded: Option<Vec<bool>>,
    /// How long a frame's stage may take, with a loading screen up (none:
    /// the whole stage at once).
    budget: Option<std::time::Duration>,
}

/// The load's stages, a frame each while the loading screen is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    /// The world's resources and the terrain.
    Terrain,
    /// The models and the skies, over as many frames as their spawn takes.
    Models,
    /// The riders' manager (`AI`, after which the game's load sets 55 %):
    /// the lines, the event's riders, the ride and the riders' models.
    Ride,
    /// The view and the ground (the game's 93 % follows the views and the
    /// menu font).
    Riders,
    /// A frame for the render world to take in what was spawned (the
    /// game's 99 % before the UI).
    Upload,
    /// Done: the load at 100 % (the platform's `+0x54`).
    Done,
}

/// The race's load (`OnEnter(AppState::Race)`): with a loading screen up
/// ([`crate::mode::ModeLoad`]), the world's parse started on a thread and
/// the stages left to [`step_load`]; else (`--ride`, the viewer) all of it
/// at once.
fn load(mut l: Loader) {
    if let Some(rider) = &l.args.anim {
        crate::ui::anim_viewer::setup(&mut l.commands, &mut l.meshes, &mut l.materials, &mut l.rider_materials, &mut l.images, &mut l.bindposes, &l.args, rider);
        run_loads(&mut l.commands, RaceLoadEffects);
        run_loads(&mut l.commands, RaceLoadAudio);
        return;
    }
    let started = std::time::Instant::now();
    if let Some(fe) = &l.setup.frontend {
        info!("the race set up by the front end: {fe:?}");
    }
    let (world_path, tracks, location, players) = (l.args.world.clone(), l.args.tracks.clone(), l.setup.location, crate::views::players(&l.args, &l.setup));
    // A trace's replay builds its own collision (`crate::trace_view`).
    let collide = l.args.trace.is_none();
    if let Some(mode_load) = l.mode_load.as_mut() {
        // `gamemodule_load`: the progress's rate, then its first target.
        mode_load.calls.push(Ease::Init(loading::GAME_RATE));
        mode_load.calls.push(Ease::Target(loading::GAME_TARGETS[0]));
        let task = bevy::tasks::AsyncComputeTaskPool::get().spawn(async move { parse(world_path, tracks, location, players, collide) });
        l.commands.insert_race_resource(WorldLoad { parse: Some(task), staged: None, started });
        return;
    }
    let parsed = parse(world_path, tracks, location, players, collide).unwrap_or_else(|e| panic!("{e}"));
    let mut staged = begin(&mut l, parsed, None);
    while staged.stage != Stage::Done {
        stage(&mut l, &mut staged);
    }
    info!("loaded in {:.1?}", started.elapsed());
}

/// A frame of the race's load while its loading screen is up: the parse
/// waited for, then a stage.
fn step_load(mut l: Loader, load: Option<ResMut<WorldLoad>>) {
    let Some(mut load) = load else { return };
    if let Some(task) = load.parse.as_mut() {
        let Some(parsed) = bevy::tasks::block_on(bevy::tasks::poll_once(task)) else { return };
        load.parse = None;
        info!("the world parsed in {:.1?}", load.started.elapsed());
        load.staged = Some(Box::new(begin(&mut l, parsed.unwrap_or_else(|e| panic!("{e}")), Some(MODEL_BUDGET))));
        return;
    }
    let Some(staged) = load.staged.as_mut() else { return };
    let done = stage(&mut l, staged);
    if let Some(mode_load) = l.mode_load.as_mut() {
        match done {
            Stage::Ride => mode_load.calls.push(Ease::Target(loading::GAME_TARGETS[1])),
            Stage::Riders => mode_load.calls.push(Ease::Target(loading::GAME_TARGETS[2])),
            Stage::Upload => mode_load.calls.push(Ease::Target(loading::GAME_TARGETS[3])),
            _ => {}
        }
    }
    if staged.stage == Stage::Done {
        info!("loaded in {:.1?}", load.started.elapsed());
        if let Some(mode_load) = l.mode_load.as_mut() {
            mode_load.done = true;
        }
        l.commands.remove_resource::<WorldLoad>();
    }
}

/// How long a frame of the race's load may spend spawning models with the
/// loading screen up: the screen's frame not stalled (the game's load runs
/// beside its ticks and draws, `main_loop`'s switch).
const MODEL_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);

/// What the stages start from.
fn begin(l: &mut Loader, parsed: Parsed, budget: Option<std::time::Duration>) -> Staged {
    let Parsed { w, stream, collision } = parsed;
    let loaded: Option<Vec<bool>> = stream.as_ref().map(|s| s.locations().0);
    // The world's one octree: every object's tree is filed under the roots
    // everything the loader files has grown: the locations the load left
    // loaded (a race's event's, `section_load_event`: only their blocks are
    // in memory; looking round, every one), grown by those streamed in
    // later (`crate::world::stream`'s tick).
    let roots = stream.as_ref().map_or_else(|| ssx3_fx::octree::world_roots(&w), |s| s.roots);
    if let Some(stream) = stream {
        l.commands.insert_race_resource(stream);
    }
    l.commands.insert_race_resource(WorldRoots(roots));
    Staged { w, roots, stage: Stage::Terrain, textures: TextureCache::default(), lo: Vec3::splat(f32::MAX), hi: Vec3::splat(f32::MIN), default_set: 0, vertices: 0, racers: Vec::new(), collision, riding: None, trace: false, from: Vec3::ZERO, to: Vec3::ZERO, models: None, loaded, budget }
}

/// The effects' art (`gamemodule_load`'s step 3, `FXLoader`, before the
/// riders' manager): run by the load as its stage [`Stage::Ride`] begins.
#[derive(bevy::ecs::schedule::ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RaceLoadEffects;

/// The audio's load (`gamemodule_load`'s step 6, `0x285FD0`: the sounds,
/// the music, the speech, after the 93 % and before the 99 %): run by the
/// load as its stage [`Stage::Upload`] begins.
#[derive(bevy::ecs::schedule::ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RaceLoadAudio;

/// `label`'s loads run once the commands queued so far are in.
fn run_loads(commands: &mut Commands, label: impl bevy::ecs::schedule::ScheduleLabel + Clone) {
    commands.queue(move |world: &mut World| {
        let _ = world.try_run_schedule(label);
    });
}

/// Runs the next stage; returns the stage run.
fn stage(l: &mut Loader, s: &mut Staged) -> Stage {
    let run = s.stage;
    let t = std::time::Instant::now();
    match run {
        Stage::Ride => run_loads(&mut l.commands, RaceLoadEffects),
        Stage::Upload => run_loads(&mut l.commands, RaceLoadAudio),
        _ => {}
    }
    match run {
        Stage::Terrain => stage_terrain(l, s),
        Stage::Models => {
            if !stage_models(l, s) {
                debug!("load stage {run:?} (part): {:.1?}", t.elapsed());
                return run;
            }
        }
        Stage::Ride => stage_ride(l, s),
        Stage::Riders => stage_riders(l, s),
        Stage::Upload | Stage::Done => {}
    }
    s.stage = match run {
        Stage::Terrain => Stage::Models,
        Stage::Models => Stage::Ride,
        Stage::Ride => Stage::Riders,
        Stage::Riders => Stage::Upload,
        Stage::Upload | Stage::Done => Stage::Done,
    };
    debug!("load stage {run:?}: {:.1?}", t.elapsed());
    run
}

/// The world's resources and the terrain.
fn stage_terrain(l: &mut Loader, s: &mut Staged) {
    let (args, setup, w) = (&*l.args, &*l.setup, &s.w);
    for (_, p) in &w.patches {
        for c in [p.bounds_min, p.bounds_max] {
            s.lo = s.lo.min(to_bevy(c));
            s.hi = s.hi.max(to_bevy(c));
        }
    }

    // The sound triggers' entries and infos (`crate::audio::world_sound`).
    l.commands.insert_race_resource(crate::audio::world_sound::WorldTriggers::new(w, args));
    // The depth fog asks the WorldPainter each tick (`crate::render::fog`).
    l.commands.insert_race_resource(crate::render::fog::Painters(w.painters.iter().cloned().collect()));
    // The light glows sit on the halos (`crate::render::lens`).
    l.commands.insert_race_resource(crate::render::lens::Halos(w.halos.iter().map(|(_, h)| *h).collect()));
    // The light points (`crate::fx::points`): the particle instances.
    l.commands.insert_race_resource(crate::fx::points::PointObjects::new(w, &s.roots));
    l.commands.insert_race_resource(crate::render::in_view::Curtains(w.vis_curtains.iter().map(|(l, c)| (*l, c.into())).collect()));
    // The riders' lighting (`crate::render::rider_light`): the light sets, the
    // default set of the event raced (`0x22E170`; Snow Jam's when none) and
    // the world's lights.
    {
        let ssb = std::path::Path::new(&args.world);
        let irr = ssb.ancestors().nth(4).and_then(|worlds| ssx3_formats::data::read(worlds.join("IRR.DAT")).ok()).and_then(|d| ssx3_formats::irradiance::Irradiance::parse(&d).ok());
        let locations = ssx3_formats::data::read(ssb.with_extension("sdb")).ok().and_then(|d| world::sdb::location_names(&d).ok()).unwrap_or_default();
        let at = usize::from(setup.location.or(args.follow).unwrap_or(8));
        let event = locations.get(at).and_then(|n| ssx3_fx::sky::section(n)).and_then(ssx3_fx::sky::event_of).unwrap_or(0);
        if let Some(irr) = irr {
            let default = irr.find(ssx3_fx::light::default_set_name(event));
            s.default_set = default;
            l.commands.insert_race_resource(crate::render::rider_light::Lighting::new(irr, default, s.roots, w.lights.clone()));
        }
    }
    if args.plain {
        // Plain: untextured, under Bevy's lights, every patch as the far
        // terrain is drawn (4 × 4; a viewing aid, not the game's look).
        let m = mesh::tessellate(w.patches.iter().map(|(_, p)| (p, mesh::Lod::COARSEST)), true);
        s.vertices += m.positions.len();
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.iter().map(|&p| to_bevy(p).to_array()).collect::<Vec<_>>());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.iter().map(|&n| (to_bevy(n) * 100.0).to_array()).collect::<Vec<_>>());
        mesh.insert_indices(Indices::U32(m.indices));
        let material = l.materials.add(StandardMaterial { perceptual_roughness: 0.95, cull_mode: None, double_sided: true, ..default() });
        l.commands.spawn((Mesh3d(l.meshes.add(mesh)), MeshMaterial3d(material)));
    } else {
        s.vertices = spawn_terrain(w, &s.roots, &mut l.commands, &mut l.meshes, &mut l.terrain_materials, &mut l.images, &mut s.textures, &mut l.buffers);
    }
}

/// The models and the skies: whether they are all spawned.
fn stage_models(l: &mut Loader, s: &mut Staged) -> bool {
    let (args, setup, w) = (&*l.args, &*l.setup, &s.w);
    if args.no_models {
        return true;
    }
    if let Some((spawn, _, _)) = s.models.as_mut() {
        if !spawn.step(w, &mut l.commands, &mut l.meshes, &mut l.model_materials, &mut l.images, &mut s.textures, s.budget) {
            return false;
        }
        let Some((spawn, skies, shown)) = s.models.take() else { return true };
        let (scripts, cull) = spawn.finish(w);
        l.commands.insert_race_resource(scripts);
        l.commands.insert_race_resource(cull);
        for &sky in &skies {
            crate::render::sky::spawn(&mut l.commands, &mut l.meshes, &mut l.sky_materials, &mut l.images, &mut s.textures, w, (sky, Some(sky) == shown));
        }
        return true;
    }
    let ssb = std::path::Path::new(&args.world);
    let read = |ext: &str| ssx3_formats::data::read(ssb.with_extension(ext)).ok();
    let _names = read("psm").zip(read("phm")).and_then(|(psm, phm)| Names::parse(&psm, &phm).ok());
    let irr = ssb.ancestors().nth(4).and_then(|worlds| ssx3_formats::data::read(worlds.join("IRR.DAT")).ok()).and_then(|d| ssx3_formats::irradiance::Irradiance::parse(&d).ok());
    // The skies' instances are drawn only as the sky (`crate::render::sky`).
    let locations = read("sdb").and_then(|d| world::sdb::location_names(&d).ok()).unwrap_or_default();
    let skies = ssx3_fx::sky::sky_locations(&locations);
    // The mode bytes the scripts read (`0x535610`–`0x535612`): looking round
    // the mountain 0, 0, 0; a race 0, 1, 0 (Quick Play's, as the race
    // snapshots have them); World Circuit its kind, 0 and its type, where
    // the challenge group keeps its collectables but those the saved game
    // has found (native 38).
    let event = setup.event();
    let (modes, collected) = match event {
        Some((event, kind, ty)) if setup.location.is_some() && setup.mode() == 0 => {
            let you = setup.rider.as_deref().map(crate::rider::base_of).and_then(ssx3_rider::board::character).unwrap_or(4);
            // (A race of the `online` mod's: a new career's, the same on
            // every machine.)
            let collected = if l.online.is_some() { Default::default() } else { l.career.collected(you, i32::from(event)) };
            ([i32::from(kind), 0, i32::from(ty)], collected)

        }
        _ if setup.location.is_some() => ([0, 1, 0], Default::default()),
        _ => ([0, 0, 0], Default::default()),
    };
    // The scripts' show draws on its own generator seeded from a draw of
    // `rand_clock`: as unrepeatable as the game's one stream.
    let show = ssx3_script::rand::Rand::seeded(l.clock.draw());
    let mut spawn = ModelSpawn::new(w, &s.roots, irr, s.default_set, (modes, show), &collected, setup.rules().race, &skies);
    // Only the loaded locations' scripts (`wscript_tables_make` `0x3087C8`:
    // a table for each location in state 2 or more with its scripts): a
    // race's event's sections. Those streamed in later get theirs as their
    // blocks arrive and lose them as they go (`crate::world::stream`'s
    // `location_scripts`: `race_location_loaded` `0x230420`,
    // `race_location_unloaded` `0x230350`).
    if setup.location.is_some() {
        spawn.scripted = s.loaded.clone();
    }
    // The sky of the event riding the location (Snow Jam's when the
    // viewer is given none).
    let at = setup.location.or(args.follow).unwrap_or(8);
    let shown = ssx3_fx::sky::sky_location(&locations, at);
    s.models = Some((Box::new(spawn), skies, shown));
    stage_models(l, s)
}

/// The lines, the event's riders, the ride and the riders' models.
fn stage_ride(l: &mut Loader, s: &mut Staged) {
    let (args, setup, career, w) = (&*l.args, &*l.setup, &*l.career, &s.w);
    let mut lines = Lines::default();
    for (track, _, sp) in &w.splines {
        let colour = Color::hsl((f32::from(*track) * 47.0) % 360.0, 0.6, 0.45);
        let points = sp.segments.iter().flat_map(|seg| (0..8).map(move |k| to_bevy(seg.eval(k as f32 / 8.0)))).chain(
            sp.segments.last().map(|seg| to_bevy(seg.eval(1.0))),
        );
        lines.splines.push((colour, points.collect()));
    }
    // Race lines from block id 0 only; ids 1 and 2 are the longer peak runs.
    for (_, _, paths) in w.paths.iter().filter(|(_, rid, _)| *rid == 0) {
        for p in &paths.track {
            lines.race.push((Color::srgb(1.0, 0.15, 0.1), p.points.iter().map(|&q| to_bevy(q)).collect()));
        }
        for p in &paths.ai {
            lines.ai.push((Color::srgba(1.0, 0.85, 0.2, 0.6), p.points.iter().map(|&q| to_bevy(q)).collect()));
        }
    }
    info!("{} race-line pieces, {} AI lines, {} splines", lines.race.len(), lines.ai.len(), lines.splines.len());
    l.commands.insert_race_resource(lines);

    let centre = (s.lo + s.hi) / 2.0;
    let overview = (centre + Vec3::new(0.0, (s.hi.y - s.lo.y) * 0.6 + 200.0, (s.hi.z - s.lo.z) * 0.6 + 200.0), centre);
    (s.from, s.to) = args.follow.and_then(|t| follow_view(w, t)).unwrap_or(overview);
    let you = setup.rider.clone().unwrap_or_else(|| "zoe".into());
    // A trace's riders are the game's (`crate::trace_view`).
    let trace = setup.location.and(args.trace.as_ref()).and_then(|p| crate::trace_view::load(p).map_err(|e| error!("trace {p}: {e}")).ok());
    // The load's draw of the game's `rand` seeds the race's generator
    // (`gamemodule_load`'s `race_rng_seed`), which a trick event's set-up
    // draws on (`crate::ride::trick_event`).
    let mut game_rand = setup.rand.unwrap_or_default();
    let mut race_rng = ssx3_rider::rand::Rand::seeded(game_rand.draw());
    let trick = setup.location.filter(|_| trace.is_none()).and_then(|_| crate::ride::trick_event(args, setup, &you, race_rng, career));
    // World Circuit's race: handler 1, its riders seated from the race's
    // generator (`crate::ride::race_event`).
    let mut heats = setup.location.filter(|_| trace.is_none()).and_then(|_| crate::ride::race_event(setup, &you, race_rng));
    // A World Circuit heat of the `online` mod: the handler at its heat.
    if let (Some(h), Some(heat)) = (&mut heats, l.online.as_deref().and_then(|s| s.circuit.as_ref()).map(|c| c.heat)) {
        h.at_heat(i32::from(heat));
    }

    // A challenge's handler (`crate::challenge`): the peak challenges, the
    // player alone; the rival points challenge, the rival beside.
    let challenge = setup.location.filter(|_| trace.is_none()).and_then(|_| crate::challenge::challenge_event(args, setup, &you, career));
    // Free ride (handler 2, `0x23B048`): the player alone (`+0x10` 0).
    let free_ride = setup.event().is_some_and(|e| e.1 == ssx3_race::event::kind::FREE_RIDE);
    // Quick Play's race: handler 1's seats (`crate::ride::quick_play_riders`).
    let quick = setup.location.filter(|_| trace.is_none()).and_then(|_| crate::ride::quick_play_riders(setup, &you, &mut race_rng));
    let names: Vec<String> = match &trace {
        Some(t) => crate::trace_view::racer_names(&t.rows, &you),
        // Multiplayer's race (handler 8): the two players, then the four AI
        // riders `gmhandler_mp_seat` seats (`crate::views::mp_riders`).
        None if trick.is_none() && heats.is_none() && !free_ride && crate::views::players(args, setup) == 2 => crate::views::mp_riders(&you, &setup.rider2(), race_rng),
        // Multiplayer's trick event (handler 9): the two players alone.
        None if trick.as_ref().is_some_and(|t| t.event.multiplayer.is_some()) => vec![you.clone(), setup.rider2()],
        None if challenge.is_some() => challenge.as_ref().map(|c| c.riders(&you)).unwrap_or_default(),
        None if quick.is_some() => quick.unwrap_or_default(),
        None => crate::ride::event_riders(&you, trick.as_ref(), heats.as_ref(), free_ride),
    };
    // A race of the `online` mod: its players in the first slots, in the
    // host's order on every machine, the AI riders after them.
    let names = match l.online.as_deref() {
        Some(seats) => seats.seat(names),
        None => names,
    };
    let players = l.online.as_deref().map_or_else(|| crate::views::players(args, setup), |seats| seats.riders.len());
    let racers: Vec<&str> = names.iter().map(String::as_str).collect();
    s.trace = trace.is_some();
    s.riding = setup.location.and_then(|location| match crate::ride::setup(&mut l.commands, &mut l.meshes, &mut l.rider_materials, &mut l.images, w, args, location, &racers, trace.clone(), setup.rules(), trick, heats, challenge, game_rand, career, free_ride, players, l.online.is_some(), race_rng, s.collision.take(), crate::ride::start_mode(setup), s.roots) {
        Ok(start) => Some(start),
        Err(e) => {
            error!("ride: {e}");
            None
        }
    });
    s.racers = names;
    // NewRace's bytes as the sound reads them (`Ride::audio_setup`).
    let newrace = crate::ride::newrace_of(setup);
    l.commands.queue(move |world: &mut World| {
        if let Some(mut r) = world.get_resource_mut::<crate::ride::Ride>() {
            r.newrace = newrace;
        }
    });
    // In a race of the `online` mod this machine's player is its seat's
    // racer, alone on the screen (the second player's view is another
    // machine's).
    if let Some(me) = l.online.as_deref().map(|seats| seats.me) {
        l.commands.queue(move |world: &mut World| {
            if let Some(mut r) = world.get_resource_mut::<crate::ride::Ride>() {
                r.second = None;
                r.you = me;
                r.online = true;
            }
        });
    }
    spawn_riders(l, s);
}

/// The riders' models: in the game the riders' manager (`AI`) builds them
/// before the load's 55 % (`gamemodule_load`'s step 4).
fn spawn_riders(l: &mut Loader, s: &mut Staged) {
    let (args, setup, career) = (&*l.args, &*l.setup, &*l.career);
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let (mut from, mut to) = (s.from, s.to);
    let clip = args.clip.unwrap_or(0);
    let set_clip = move |world: &mut World| {
        if let Some(mut anim) = world.get_resource_mut::<crate::rider::Animation>() {
            anim.clip = clip;
        }
    };
    if let Some(starts) = &s.riding {
        // The ride systems pose the riders every frame. You ride `--rider` (Zoe
        // by default, as in the race measured in PCSX2), then the AI riders.
        for (k, (name, &(feet, facing))) in s.racers.iter().map(String::as_str).zip(starts).enumerate() {
            // You in your profile's outfit; the AI in a new career's (in a
            // race of the `online` mod each player in its own).
            let worn = match l.online.as_deref() {
                Some(seats) => seats.riders.get(k).and_then(|r| r.worn.clone()),
                None if k == 0 => career.worn(name),
                None => None,
            };
            info!("racer {k}: {name}");
            match crate::rider::spawn_worn(&mut l.commands, &mut l.meshes, &mut l.rider_materials, &mut l.images, &mut l.bindposes, extracted, name, worn.as_deref(), feet, facing) {
                Ok((root, _)) => {
                    l.commands.entity(root).insert(crate::ride::RacerIndex(k));
                    // Each rider plays the game's riding clips, unless `--clip` asks for one.
                    if args.clip.is_none() {
                        l.commands.entity(root).insert((crate::rider::Clips::default(), crate::rider::Lean::default()));
                    }
                }
                Err(e) => error!("rider {name}: {e}"),
            }
        }
        l.commands.queue(set_clip);
    } else if let Some(rider) = &setup.rider {
        // Stand the rider where the follow view looks, and frame them up close.
        let dir = (to - from).with_y(0.0).normalize_or(Vec3::NEG_Z);
        let feet = from + dir * 25.0 - Vec3::Y * 12.0;
        match crate::rider::spawn(&mut l.commands, &mut l.meshes, &mut l.rider_materials, &mut l.images, &mut l.bindposes, extracted, rider, feet, -dir) {
            Ok((_, height)) => {
                info!("{rider}: {height:.2} m tall");
                l.commands.queue(set_clip);
                to = feet + Vec3::Y * height * 0.55;
                from = to + (-dir * 2.6 + Vec3::Y * 0.4).normalize() * height * 1.8;
                if args.bones {
                    // A front view for checking poses: the rider faces -dir.
                    from = to + (-dir * 2.0 + dir.cross(Vec3::Y) * 1.2 + Vec3::Y * 0.3).normalize() * height * 1.7;
                }
            }
            Err(e) => error!("rider: {e}"),
        }
    }
    (s.from, s.to) = (from, to);
}

/// The view and the ground (`gamemodule_load`'s `GameViewMan` and what
/// follows it, before its 93 %).
fn stage_riders(l: &mut Loader, s: &mut Staged) {
    let (args, setup) = (&*l.args, &*l.setup);
    let (from, to) = (s.from, s.to);
    let lit = args.plain;
    // The free camera's far plane, as `--far` or the view asks.
    let far = crate::render::projection::viewer_far(args, setup.location.is_some());
    l.commands.insert_resource(crate::ui::flycam::ViewerFar(far));
    let camera = (
        Camera3d::default(),
        crate::render::gs::gs_compositing(),
        crate::render::projection::viewer(far),
        // Unlit colours are final; tonemapping would shift them.
        if lit { Tonemapping::default() } else { Tonemapping::None },
    );
    match s.riding.as_ref().and_then(|r| r.first()) {
        Some(&(feet, facing)) => {
            let (chase, transform) = crate::ride::chase_cam(feet, facing);
            l.commands.spawn((camera, transform, chase));
        }
        None => {
            let (cam, transform) = FlyCam::looking_at(args.at.unwrap_or(from), args.look.unwrap_or(to));
            l.commands.spawn((camera, transform, cam));
        }
    }
    if lit {
        l.commands.spawn((
            DirectionalLight { illuminance: 8_000.0, ..default() },
            Transform::default().looking_to(Vec3::new(-0.4, -1.0, -0.3), Vec3::Y),
        ));
        l.commands.insert_resource(GlobalAmbientLight { brightness: 1_500.0, ..default() });
    }
    // The terrain and its texture blocks, for the riders' ground colours
    // (`crate::fx::trail`); the GPU's copies are made.
    let w = &mut s.w;
    let blocks = (std::mem::take(&mut w.textures), std::mem::take(&mut w.lightmaps));
    l.commands.insert_race_resource(crate::fx::trail::Terrain(ssx3_fx::ground::Ground::new(w.patches.iter().map(|(_, p)| p), blocks.0, blocks.1)));
    info!("bounds {} .. {}; {} terrain vertices", s.lo, s.hi, s.vertices);
    // A trace view restarts its replay from the world.
    if s.trace && s.riding.is_some() {
        l.commands.insert_race_resource(crate::trace_view::KeptWorld(std::mem::take(w)));
    }
}

/// A texture made, its mipmap K (sixteenths) and its greatest alpha.
type CachedImage = (Handle<Image>, i32, u8);

/// World textures and lightmaps as Bevy images with the GS's raw values
/// ([`crate::render::gs::raw_image`]), each made once, with its mipmap K.
#[derive(Default)]
pub(crate) struct TextureCache {
    images: std::collections::HashMap<(bool, i16), Option<CachedImage>>,
}

impl TextureCache {
    pub(crate) fn image(&mut self, id: i16, w: &world::World, images: &mut Assets<Image>) -> Option<Handle<Image>> {
        self.get(false, id, w, images)
    }

    /// The texture's mipmap K / 16 (`tex_register_shape` `0x37C400`,
    /// [`crate::render::gs::mip_k`]), `tex_register`'s where it has none.
    pub(crate) fn lod(&mut self, id: i16, w: &world::World, images: &mut Assets<Image>) -> f32 {
        self.get(false, id, w, images);
        crate::render::gs::mip_k(self.images.get(&(false, id)).cloned().flatten().map_or(texture::DEFAULT_MIP_K, |(_, k, _)| k))
    }

    /// Whether the texture's alpha anywhere passes 0x80 (1.0), where a blend
    /// carries past the source ([`crate::render::gs::ModelMaterial::carry`]).
    pub(crate) fn alpha_past_one(&mut self, id: i16, w: &world::World, images: &mut Assets<Image>) -> bool {
        self.get(false, id, w, images);
        self.images.get(&(false, id)).cloned().flatten().is_some_and(|(_, _, a)| a > 0x80)
    }

    fn lightmap(&mut self, id: i16, w: &world::World, images: &mut Assets<Image>) -> Option<Handle<Image>> {
        self.get(true, id, w, images)
    }

    fn get(&mut self, lightmap: bool, id: i16, w: &world::World, images: &mut Assets<Image>) -> Option<Handle<Image>> {
        self.images
            .entry((lightmap, id))
            .or_insert_with(|| {
                let blocks = if lightmap { &w.lightmaps } else { &w.textures };
                let t = texture::decode_raw(blocks.get(&u32::try_from(id).ok()?)?).ok()?;
                let k = t.mip_k;
                let a = t.rgba.chunks_exact(4).chain(t.mips.iter().flat_map(|m| m.chunks_exact(4))).map(|p| p[3]).max().unwrap_or(0);
                // The hd-textures mod's seam (`crate::mods::hd`).
                let image = crate::mods::hd::add(images, crate::render::gs::raw_image(t), || crate::mods::hd::world_key(lightmap, id), crate::mods::hd::Use::Raw { gs_lod: !lightmap });
                Some((image, k, a))
            })
            .clone()
            .map(|(h, _, _)| h)
    }
}

/// Spawns the terrain as the game draws it: one mesh per texture, lightmap
/// and clamp, the way the Bézier manager's flush groups its queued patches
/// by texture pair (`bezier_man_flush` `0x38AEC0`), each drawn with both
/// passes ([`crate::render::gs::TerrainMaterial`]). Every patch starts with 4
/// vertices along each edge, the far terrain's; `crate::render::tess` tessellates
/// the cells near the camera again each frame. Returns the vertex count.
#[allow(clippy::too_many_arguments)]
fn spawn_terrain(
    w: &world::World,
    roots: &ssx3_fx::octree::Roots,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<crate::render::gs::TerrainMaterial>,
    images: &mut Assets<Image>,
    textures: &mut TextureCache,
    buffers: &mut Assets<bevy::render::storage::ShaderBuffer>,
) -> usize {
    use crate::render::gs::{TerrainMaterial, TerrainParams};
    // The patches the frame's lists leave out (`crate::render::tess`), shared by
    // every group's material.
    let hidden = buffers.add(crate::render::tess::hidden_buffer(w.patches.len()));
    // The `soft-seams` mod's table, empty until the mod is on
    // (`crate::mods::soft_seams`), shared by every group's material.
    let seams = crate::mods::soft_seams::Seams::new(buffers);
    // Grouped by texture, lightmap, the clamp and environment flags and the
    // environment pass's texture (the patch's `+0x1A4`; -1 without the pass).
    let mut groups: std::collections::BTreeMap<TerrainKey, Vec<Numbered>> = Default::default();
    for (k, (_, p)) in w.patches.iter().enumerate() {
        groups.entry(TerrainLooks::key(p)).or_default().push((k, p));
    }
    let mut vertices = 0;
    let mut looks = TerrainLooks { groups: Default::default() };
    let mut cells_built = Vec::new();
    for ((texture_id, lightmap_id, flags, env_id), patches) in groups {
        let (Some(texture), Some(lightmap)) = (textures.image(texture_id, w, images), textures.lightmap(lightmap_id, w, images)) else { continue };
        let mut params = TerrainParams::from_header(patches[0].1.header[3]);
        // A negative `+0x1A4` takes the renderer's default, `gfx+0x10A8`:
        // effect texture 46 (`spec`, set by `vfx_man_base_init`); no patch on
        // the disc asks for it, so it isn't loaded here.
        let env = if params.env.x != 0 { textures.image(env_id, w, images) } else { None };
        if env.is_none() {
            params.env = UVec4::ZERO;
        }
        params.lod.x = textures.lod(texture_id, w, images);
        if env.is_some() {
            params.lod.y = textures.lod(env_id, w, images);
        }
        let with_normals = env.is_some();
        looks.groups.insert((texture_id, lightmap_id, flags, env_id), (texture.clone(), lightmap.clone(), params, env.clone()));
        let material = materials.add(TerrainMaterial { params, texture, lightmap, env, hidden: hidden.clone(), seams: seams.buffer.clone(), seam_0: None, seam_1: None, seam_2: None, seam_3: None, sharp: crate::mods::looks::SHARP_SAMPLER, looks: crate::mods::looks::LOOKS, lightmap_rects: crate::mods::looks::LIGHTMAP_RECTS, reflect_scene: crate::mods::reflections::SCENE, reflect: crate::mods::reflections::PARAMS });
        // One mesh per cell of the group's patches, so that those past the
        // far plane or out of view are culled whole (the game culls each
        // patch against the frustum), and per location and leaf page, which
        // the draw test streams them by (`crate::world::stream`).
        let mut cells: std::collections::BTreeMap<(i32, i32, u8, i16), Vec<Numbered>> = Default::default();
        for (k, p) in patches {
            let centre = |a: usize| (p.bounds_min[a] + p.bounds_max[a]) * 0.5;
            cells.entry(((centre(0) / TERRAIN_CELL).floor() as i32, (centre(1) / TERRAIN_CELL).floor() as i32, p.stream.0, p.stream.1)).or_default().push((k, p));
        }
        for ((_, _, location, page), c) in cells {
            let (m, n) = crate::render::tess::cell_mesh(c.iter().map(|&(k, p)| (k, p, mesh::Lod::COARSEST)), with_normals, &Default::default());
            vertices += n;
            let handle = meshes.add(m);
            commands.spawn((Mesh3d(handle.clone()), MeshMaterial3d(material.clone()), Visibility::default(), crate::world::stream::Streamed { location, page }, crate::render::mesh_changes::DynamicMesh));
            cells_built.push(crate::render::tess::Cell::new(handle, c.iter().map(|&(k, _)| k).collect(), with_normals));
        }
    }
    commands.insert_race_resource(looks);
    commands.insert_race_resource(seams);
    info!("terrain: {} meshes", cells_built.len());
    commands.insert_race_resource(crate::render::tess::TerrainTess::new(roots, cells_built, w.patches.iter().map(|(_, p)| p), hidden));
    vertices
}

/// A patch and its place among the world's patches.
type Numbered<'a> = (usize, &'a world::patch::Patch);

/// The side of the terrain's mesh cells (cm, game x and y): 200 m.
const TERRAIN_CELL: f32 = 20_000.0;

/// A terrain draw group's texture, lightmap, parameters and environment
/// pass texture.
pub(crate) type TerrainGroup = (Handle<Image>, Handle<Image>, crate::render::gs::TerrainParams, Option<Handle<Image>>);

/// A terrain draw group's key: texture, lightmap, the clamp and environment
/// flags, and the environment pass's texture (-1 without the pass).
pub(crate) type TerrainKey = (i16, i16, u32, i16);

/// The terrain's draw groups with their images, for drawing patches again
/// (`crate::render::shadow`).
#[derive(Resource)]
pub(crate) struct TerrainLooks {
    pub groups: std::collections::HashMap<TerrainKey, TerrainGroup>,
}

impl TerrainLooks {
    /// A patch's group key, as [`spawn_terrain`] groups them.
    pub fn key(p: &world::patch::Patch) -> TerrainKey {
        let env = if crate::render::gs::TerrainParams::has_env(p.header[3]) { p.tail[0] } else { -1 };
        (p.texture, p.lightmap, p.header[3] >> 16 & 0x78, env)
    }
}

/// Game axes and units to Bevy's, as a matrix: `(x, y, z)` cm to `(x, z, -y)` m.
pub(crate) fn axes() -> Mat4 {
    Mat4::from_cols(Vec4::new(0.01, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, -0.01, 0.0), Vec4::new(0.0, 0.01, 0.0, 0.0), Vec4::W)
}

/// A game matrix (row-major, translation in the last row, `p' = p * M`) as a
/// column-major `Mat4` acting on column vectors.
fn game_matrix(m: &[[f32; 4]; 4]) -> Mat4 {
    Mat4::from_cols(Vec4::from_array(m[0]), Vec4::from_array(m[1]), Vec4::from_array(m[2]), Vec4::from_array(m[3]))
}

/// A mesh of a model, ready to spawn, and its material.
type ModelPiece = (Handle<Mesh>, Handle<crate::render::gs::ModelMaterial>);

/// A model's meshes, ready to spawn: one entry per mesh.
type ModelPieces = Vec<ModelPiece>;

/// An instance's meshes as a MultiSplineModifier's copies draw them, each
/// blended one's place in the draw records' order: the copy is drawn
/// through the instance (`multispline_draw_copies` `0x35AEE0`,
/// `gfx_draw_model` with the copy's rest matrices), so its meshes key by
/// their objects' origins where the copy puts them.
type CopyPieces = Vec<(Handle<Mesh>, Handle<crate::render::gs::ModelMaterial>, Option<crate::render::gs_sort::SortPoint>)>;

/// How an instance's meshes are coloured (`gfx_draw_model`).
#[derive(Clone, PartialEq, Eq, Hash)]
enum Shade {
    /// Its own vertex colours, one list per mesh of its model.
    Colours(Vec<Vec<u16>>),
    /// Lit (flag 0x4000): the model's own data, lit by this light set of
    /// `IRR.DAT` ([`lit_set`]).
    Lit(usize),
}

/// The roots of the world's one octree (`ssx3_fx::octree::world_roots`),
/// under which each kind of object's tree is filed.
#[derive(Resource, Clone, Copy)]
pub(crate) struct WorldRoots(pub ssx3_fx::octree::Roots);

/// Which meshes a model's pieces are built for: the model and the shade.
type PiecesKey = (world::model::ObjectId, Shade);

/// A lit instance's base light set (`rtl_instance_lights` `0x2F5128`): the
/// WorldPainter Lighting record at its (x, y), its fourth name (the
/// objects' set, `xOBR1` on the disc) or else its first, looked up by name
/// (`irradiance_find`, 0 when missing); with neither, the default set
/// (gp+0x12EC, the event's, `0x22E170`). The game reads the player's
/// location's WorldPainter (gp+0x788), which `crate::world::instance_light` passes
/// as it draws the instance, adding the lights near it; the meshes are
/// built with the instance's own location's, shown until it is first drawn.
pub(crate) fn lit_set(painter: Option<&world::painter::Painter>, irr: &ssx3_formats::irradiance::Irradiance, x: f32, y: f32, default: usize) -> usize {
    let record = painter.and_then(|p| p.lighting_at(x, y));
    let name = record.as_ref().and_then(|l| [&l.names[3], &l.names[0]].into_iter().find(|n| !n.is_empty()));
    name.map_or(default, |n| irr.find(n))
}

/// `material` itself, or with `own` a copy of it. One whose environment map
/// faces the camera ([`crate::render::gs::ModelMaterial::env_facing`]) gets a copy
/// centred on `centre`, the instance's box's centre in the world
/// (`gfx_draw_model` reads `+0x60`–`+0x74`, which only the load writes for
/// an instance: it stays where the disc put it as the instance moves).
fn own_material(materials: &mut Assets<crate::render::gs::ModelMaterial>, material: &Handle<crate::render::gs::ModelMaterial>, own: bool, centre: Vec3) -> Handle<crate::render::gs::ModelMaterial> {
    match materials.get(material) {
        Some(m) if m.env_facing() => {
            let mut copy = m.clone();
            copy.set_env_centre(centre);
            materials.add(copy)
        }
        Some(m) if own => {
            let copy = m.clone();
            materials.add(copy)
        }
        _ => material.clone(),
    }
}

/// Whether a model's mesh is drawn in the sorted bucket (blended), by its
/// object's depth key (`crate::render::gs_sort`); the alpha-tested bucket's are
/// blended too but drawn before it, unsorted ([`crate::render::gs::ModelState::tested`]).
fn sorted(materials: &Assets<crate::render::gs::ModelMaterial>, material: &Handle<crate::render::gs::ModelMaterial>) -> bool {
    materials.get(material).is_some_and(|m| m.blend && !m.layer7)
}

/// A mesh's two textures by its model's material slot (−1 none): the
/// material's texture and its second (`+0x02`), which `gfx_draw_model` sets
/// on every mesh's state (`docs/code/render.md`, *Models*).
fn slot_textures(w: &world::World, model: &world::model::Model, slot: usize) -> (i16, i16) {
    let id = model.materials.get(slot);
    (id.and_then(|id| w.materials.get(id)).copied().unwrap_or(-1), id.and_then(|id| w.material_env.get(id)).copied().unwrap_or(-1))
}

/// A world model's piece's place in the draw records' order
/// (`crate::render::gs_sort`): its object's origin `at`, its textures, and the
/// instance's place in the world's list with the piece's in its model.
fn sort_point(at: Vec3, textures: (i16, i16), instance: usize, piece: usize) -> crate::render::gs_sort::SortPoint {
    crate::render::gs_sort::SortPoint::model(crate::render::gs_sort::SortAt::Object(at), crate::render::gs_sort::texture_bits(textures.0, textures.1), piece_order(instance, piece))
}

/// A piece's place among the records of one state and texture.
fn piece_order(instance: usize, piece: usize) -> u32 {
    crate::render::gs_sort::model_order(instance, piece)
}

/// A world model's piece's instance, textures and place in its model, the
/// order its records are made in (`crate::render::gs_sort`).
fn of_instance(instance: usize, textures: (i16, i16), piece: usize) -> crate::render::gs_sort::OfInstance {
    crate::render::gs_sort::OfInstance { instance: instance as u32, texture: crate::render::gs_sort::texture_bits(textures.0, textures.1), piece: piece.min(0xFFFF) as u16 }
}

/// A mesh's material, alpha-tested its failing pixels'
/// ([`crate::render::gs::ModelMaterial::failing`]), and blended with a texture whose
/// alpha passes 0x80, the blend's part past the source
/// ([`crate::render::gs::ModelMaterial::carry`]).
type PieceMaterials = (
    Handle<crate::render::gs::ModelMaterial>,
    Option<Handle<crate::render::gs::ModelMaterial>>,
    Option<Handle<crate::render::gs::ModelMaterial>>,
    Option<Handle<crate::render::gs::ModelMaterial>>,
    Option<Handle<crate::render::gs::ModelMaterial>>,
);

/// What a mesh's materials are shared by: texture, material flags, mesh
/// flags, light set, the environment map with whether it faces the
/// camera, the model's flag 8 (layer 7), and the material's second texture
/// (in the draw records' key whether drawn or not: [`late_models`]).
type PieceMaterialKey = (i16, u16, u16, Option<usize>, Option<(i16, bool)>, bool, i16);

/// What building a model's pieces needs, shared across instances.
struct PieceBuilder<'a> {
    w: &'a world::World,
    meshes: &'a mut Assets<Mesh>,
    materials: &'a mut Assets<crate::render::gs::ModelMaterial>,
    images: &'a mut Assets<Image>,
    textures: &'a mut TextureCache,
    /// The light sets lit instances use.
    irr: Option<&'a ssx3_formats::irradiance::Irradiance>,
    cache: std::collections::HashMap<PieceMaterialKey, PieceMaterials>,
}

impl PieceBuilder<'_> {
    /// One object's meshes in the space `to_model` maps it into (then Bevy
    /// axes), whatever their textures (the draw test, `0x229FB8`, looks at
    /// none); `shade` covers the whole model,
    /// `first` is this object's first mesh in it. Each entry also gives its
    /// mesh's material slot.
    fn object(&mut self, model: &world::model::Model, obj: &world::model::Object, to_model: Mat4, shade: &Shade, first: usize) -> Vec<(ModelPiece, usize)> {
        let to_bevy_space = axes() * to_model;
        // A lit mesh's normals as the light routine takes them: turned by the
        // object's matrix (here into Bevy axes too), not renormalised; the
        // shader turns them by the instance's rotation.
        let turn = Mat3::from_mat4(to_bevy_space) * 100.0;
        let set = match shade {
            Shade::Lit(k) => self.irr.and_then(|irr| irr.get(*k)).map(|s| (*k, *s)),
            Shade::Colours(_) => None,
        };
        let facing = model.flags & world::model::model_flag::ENV_FACING != 0;
        // Flag 8: drawn on layer 7 by `crate::render::gs_layer7`, which reads the
        // mesh's data each frame, so that stays in the main world too.
        let layer7 = model.flags & world::model::model_flag::NO_Z_WRITE != 0;
        let usage = if layer7 { RenderAssetUsages::all() } else { RenderAssetUsages::RENDER_WORLD };
        let mut out = Vec::new();
        for (j, m) in obj.meshes.iter().enumerate().filter(|(_, m)| !m.indices.is_empty()) {
            let material_id = model.materials.get(m.material);
            let tex_id = material_id.and_then(|id| self.w.materials.get(id)).copied().unwrap_or(-1);
            let flags = material_id.and_then(|id| self.w.material_flags.get(id)).copied().unwrap_or(1);
            // The environment map: the material's second texture, drawn by
            // the second pass where the material's flags blend it.
            let env_id = material_id.and_then(|id| self.w.material_env.get(id)).copied().filter(|&e| e >= 0 && m.second_pass && crate::render::gs::ModelState::of(flags, m.flags).env != crate::render::gs::EnvBlend::None);
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usage);
            let pos: Vec<[f32; 3]> = m.positions.iter().map(|&p| to_bevy_space.transform_point3(Vec3::from(p)).to_array()).collect();
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            let colours = match shade {
                Shade::Colours(c) => c.get(first + j).filter(|c| c.len() == m.positions.len()),
                Shade::Lit(_) => None,
            };
            if let Some(c) = colours {
                let rgba: Vec<[f32; 4]> = c.iter().map(|&v| world::model::unpack_rgba5551(v).map(|x| f32::from(x) / 255.0)).collect();
                mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, rgba);
            }
            // The normals for the light routine, and for the second pass's
            // coordinates (routine 413), which the instances' tails also
            // send: their model packet unpacks the model's normals over the
            // colours before the second MSCAL.
            if (colours.is_none() && set.is_some()) || (env_id.is_some() && facing) {
                let nrm: Vec<[f32; 3]> = m.normals.iter().map(|&n| (turn * Vec3::from(n)).to_array()).collect();
                mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
            }
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs.clone());
            mesh.insert_indices(Indices::U32(m.indices.clone()));
            let env_id = env_id.filter(|_| !layer7);
            let second = material_id.and_then(|id| self.w.material_env.get(id)).copied().unwrap_or(-1);
            let key = (tex_id, flags, m.flags & 8, set.map(|(k, _)| k), env_id.map(|e| (e, facing)), layer7, second);
            let (material, failing, carry, env, env_depth) = match self.cache.get(&key) {
                Some(h) => h.clone(),
                None => {
                    let texture = self.textures.image(tex_id, self.w, self.images);
                    let mut material = crate::render::gs::ModelMaterial::new(texture, flags, m.flags);
                    material.params.lod.x = self.textures.lod(tex_id, self.w, self.images);
                    if let Some(e) = env_id {
                        let env = self.textures.image(e, self.w, self.images);
                        material = material.with_env(env, flags, m.flags, facing);
                        material.params.lod.y = self.textures.lod(e, self.w, self.images);
                    }
                    if let Some((_, s)) = &set {
                        material = material.lit(s);
                    }
                    if layer7 {
                        material = material.on_layer7();
                    }
                    // A blended mesh's map, a draw of its own after it (and
                    // its carry).
                    let env = material.env_pass().map(|e| self.materials.add(e));
                    // Its depth where the map passes the alpha test.
                    let env_depth = material.env_depth().map(|e| self.materials.add(e));
                    let failing = material.failing().map(|f| self.materials.add(f));
                    // The vertex colours' alpha is at most 0x80 (RGBA 5551,
                    // or the light routine's 128), so only the texture's
                    // takes the blend past the source.
                    let carry = material.carry().filter(|_| self.textures.alpha_past_one(tex_id, self.w, self.images)).map(|c| self.materials.add(c));
                    let h = (self.materials.add(material), failing, carry, env, env_depth);
                    self.cache.insert(key, h.clone());
                    h
                }
            };
            let mesh = self.meshes.add(mesh);
            // An alpha-tested mesh twice: its failing pixels drawn after it;
            // then the blend's part past the source.
            out.push(((mesh.clone(), material), m.material));
            if let Some(failing) = failing {
                out.push(((mesh.clone(), failing), m.material));
            }
            if let Some(carry) = carry {
                out.push(((mesh.clone(), carry), m.material));
            }
            if let Some(env) = env {
                out.push(((mesh.clone(), env), m.material));
            }
            if let Some(depth) = env_depth {
                out.push(((mesh, depth), m.material));
            }
        }
        out
    }

    /// The whole model with its object hierarchy baked in, in model space;
    /// each piece with its object and material slot.
    fn baked(&mut self, model: &world::model::Model, shade: &Shade) -> (ModelPieces, Vec<usize>, Vec<usize>) {
        let (mut pieces, mut objects, mut slots) = (Vec::new(), Vec::new(), Vec::new());
        let mut first = 0;
        for (k, obj) in model.objects.iter().enumerate() {
            for (piece, slot) in self.object(model, obj, object_to_model(model, k), shade, first) {
                pieces.push(piece);
                objects.push(k);
                slots.push(slot);
            }
            first += obj.meshes.len();
        }
        (pieces, objects, slots)
    }
}

/// Spawns every instance of the loaded locations; which are drawn is their
/// draw flags' business (`hide_scripted`: the triggers, volumes and markers
/// whose entry hasn't flag 1 never are). An instance is an entity whose
/// transform is the game matrix moved into Bevy axes. Its meshes carry its
/// own vertex colours ([`world::model::Instance::colours`]), except a lit
/// instance's (flag 0x4000 from its scripts entry, `gfx_draw_model`), which
/// is drawn from the model's own data and lit by its light set
/// ([`lit_set`]); meshes are built once per model and shade. Models whose objects animate are spawned as a tree of
/// object entities (meshes in their object's space) so their tracks can
/// move them; the rest have the hierarchy baked in. The instances of the
/// `skies` locations are left to the sky (`crate::render::sky`). The instances are
/// spawned in the order the world lists them, as many a call as a time
/// budget lets ([`Self::step`]: the load's frames don't stall), the
/// builder's caches kept between calls; then the world scripts, one runtime
/// per loaded location that has them, and the draw's lists
/// ([`Self::finish`]).
pub(crate) struct ModelSpawn {
    /// The next instance to spawn.
    next: usize,
    cache: std::collections::HashMap<PieceMaterialKey, PieceMaterials>,
    /// Static models' pieces baked, with each piece's object and slot.
    baked: std::collections::HashMap<PiecesKey, (ModelPieces, Vec<usize>, Vec<usize>)>,
    /// Animated models' pieces per object, in the object's own space.
    by_object: std::collections::HashMap<PiecesKey, Vec<(ModelPieces, Vec<usize>)>>,
    /// Each instance's rest pose, for its copies.
    built: std::collections::HashMap<(u8, u32), CopyPieces>,
    tree: ssx3_fx::octree::Octree<u32>,
    cull: crate::render::cull::Builder,
    spawned: usize,
    parts: usize,
    irr: Option<ssx3_formats::irradiance::Irradiance>,
    default_set: usize,
    modes: [i32; 3],
    show: ssx3_script::rand::Rand,
    collected: ssx3_script::world::Collected,
    options: u32,
    skies: Vec<u8>,
    /// The locations whose scripts run, by location (none: every one).
    scripted: Option<Vec<bool>>,
}

impl ModelSpawn {
    #[allow(clippy::too_many_arguments)]
    fn new(w: &world::World, roots: &ssx3_fx::octree::Roots, irr: Option<ssx3_formats::irradiance::Irradiance>, default_set: usize, (modes, show): ([i32; 3], ssx3_script::rand::Rand), collected: &ssx3_script::world::Collected, options: u32, skies: &[u8]) -> ModelSpawn {
        // The world's octree as the draw walks it, for the occluders: its
        // instances' lists (each instance by its place in the world's list,
        // for the draw's walk, `crate::render::cull`) under the one octree's roots.
        let mut tree = ssx3_fx::octree::Octree::<u32>::with_roots(roots);
        let boxed = |lo: [f32; 3], hi: [f32; 3]| (Vec3::from(lo), Vec3::from(hi));
        for (k, (_, i)) in w.instances.iter().enumerate() {
            let (lo, hi) = boxed(i.bounds.0, i.bounds.1);
            tree.insert(lo, hi, k as u32);
        }
        ModelSpawn {
            next: 0,
            cache: Default::default(),
            baked: Default::default(),
            by_object: Default::default(),
            built: Default::default(),
            tree,
            cull: crate::render::cull::Builder::new(w.instances.len()),
            spawned: 0,
            parts: 0,
            irr,
            default_set,
            modes,
            show,
            collected: collected.clone(),
            options,
            skies: skies.to_vec(),
            scripted: None,
        }
    }

    /// Spawns instances until `budget` has gone (none: all of them);
    /// whether every one is spawned.
    #[allow(clippy::too_many_arguments)]
    fn step(&mut self, w: &world::World, commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<crate::render::gs::ModelMaterial>, images: &mut Assets<Image>, textures: &mut TextureCache, budget: Option<std::time::Duration>) -> bool {
        use std::collections::HashMap;
        let t = std::time::Instant::now();
        let (axes, axes_inv) = (axes(), axes().inverse());
        let ModelSpawn { next, cache, baked, by_object, built, tree, cull, spawned, parts, irr, default_set, skies, .. } = self;
        let (irr, default_set, skies) = (irr.as_ref(), *default_set, skies.as_slice());
        let mut builder = PieceBuilder { w, meshes, materials, images, textures, irr, cache: std::mem::take(cache) };
        let entry_flags: HashMap<u8, &[u16]> = w.scripts.iter().map(|(l, s)| (*l, s.instance_flags.as_slice())).collect();
        let boxed = |lo: [f32; 3], hi: [f32; 3]| (Vec3::from(lo), Vec3::from(hi));
        let occludable = |inst: &world::model::Instance| {
            let (lo, hi) = boxed(inst.bounds.0, inst.bounds.1);
            let cell = ssx3_fx::octree::key(lo, hi);
            crate::render::in_view::Occludable { root: tree.root_of(cell).unwrap_or(cell), cell, sphere: Vec4::from_array(inst.sphere) }
        };
        for (order, (location, inst)) in w.instances.iter().enumerate().skip(*next) {
            if budget.is_some_and(|b| t.elapsed() >= b) {
                *next = order;
                *cache = builder.cache;
                return false;
            }
            if skies.contains(location) {
                continue;
            }
            let Some(model) = w.models.get(&inst.model) else { continue };
            let entry_flag = entry_flags.get(&inst.id.0).and_then(|f| f.get(inst.id.1 as usize)).copied().unwrap_or(0);
            let lit = entry_flag & 0x4000 != 0;
            // A lit instance's place in the octree's lists (load order) and its
            // box and sphere from the disc, for the order it asks for its set.
            let listed = || crate::world::instance_light::Listed {
                order: order as u32,
                page: inst.stream.1,
                bounds: ssx3_fx::patch_lists::Bounds {
                    lo: Vec3::from(inst.bounds.0),
                    hi: Vec3::from(inst.bounds.1),
                    centre: Vec3::new(inst.sphere[0], inst.sphere[1], inst.sphere[2]),
                    radius: inst.sphere[3],
                },
            };
            let shade = match irr {
                Some(irr) if lit => Shade::Lit(lit_set(w.painter(inst.id.0), irr, inst.matrix[3][0], inst.matrix[3][1], default_set)),
                _ if lit => Shade::Lit(usize::MAX),
                _ => Shade::Colours(inst.colours.clone()),
            };
            let key: PiecesKey = (inst.model, shade.clone());
            let rest = baked.entry(key.clone()).or_insert_with(|| builder.baked(model, &shade));
            {
                let (pieces, objects_of, slots_of) = &*rest;
                let copy: CopyPieces = pieces
                    .iter()
                    .enumerate()
                    .map(|(n, (mesh, material))| {
                        let textures = slots_of.get(n).map_or((-1, -1), |&slot| slot_textures(w, model, slot));
                        let at = objects_of.get(n).map_or(Vec3::ZERO, |&object| (axes * object_to_model(model, object)).w_axis.truncate());
                        (mesh.clone(), material.clone(), sorted(builder.materials, material).then(|| sort_point(at, textures, order, n)))
                    })
                    .collect();
                built.insert(inst.id, copy);
            }
            let animated = model.objects.iter().any(|o| o.track.is_some());
            // A lit instance's set is its own (`crate::world::instance_light`), so are
            // its materials.
            let own_set = matches!(shade, Shade::Lit(k) if k != usize::MAX);
            let follows = entry_flag & 0x1000 != 0;
            let script_instance = ScriptInstance { location: inst.id.0, id: inst.id.1, scale: inst.scale, rest: game_matrix(&inst.matrix), stream: inst.stream };
            let transform = Transform::from_matrix(axes * game_matrix(&inst.matrix) * axes_inv);
            // The centre of the instance's box, where its environment maps face
            // the camera from, in the world (Bevy axes): the disc's box, which
            // nothing moves.
            let (lo, hi) = inst.bounds;
            let centre = axes.transform_point3((Vec3::from(lo) + Vec3::from(hi)) * 0.5);
            if animated {
                let objects = by_object.entry(key).or_insert_with(|| {
                    let mut first = 0;
                    model
                        .objects
                        .iter()
                        .map(|obj| {
                            let pieces: (ModelPieces, Vec<usize>) = builder.object(model, obj, Mat4::IDENTITY, &shade, first).into_iter().unzip();
                            first += obj.meshes.len();
                            pieces
                        })
                        .collect()
                });
                let slots: Vec<Vec<usize>> = objects.iter().map(|(_, s)| s.clone()).collect();
                let objects: Vec<ModelPieces> = objects
                    .iter()
                    .map(|(ps, _)| ps.iter().map(|(m, mat)| (m.clone(), own_material(builder.materials, mat, own_set, centre))).collect())
                    .collect();
                let root = commands.spawn((transform, Visibility::default(), script_instance, occludable(inst))).id();
                if let Some(s) = Sways::of(inst) {
                    commands.entity(root).insert(s);
                }
                let mut entities = Vec::with_capacity(model.objects.len());
                let mut n = 0;
                for (k, obj) in model.objects.iter().enumerate() {
                    let local = obj.matrix.as_ref().map_or(Mat4::IDENTITY, game_matrix);
                    let mut e = commands.spawn((Transform::from_matrix(axes * local * axes_inv), Visibility::default()));
                    if obj.track.is_some() {
                        e.insert(ScriptObject { location: inst.id.0, id: inst.id.1, model: inst.model, object: k });
                    }
                    e.with_children(|c| {
                        for (j, (mesh, material)) in objects[k].iter().enumerate() {
                            let textures = slots[k].get(j).map_or((-1, -1), |&s| slot_textures(w, model, s));
                            let mut piece = c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), of_instance(order, textures, n)));
                            if sorted(builder.materials, material) {
                                piece.insert(sort_point(Vec3::ZERO, textures, order, n));
                            }
                            n += 1;
                        }
                    });
                    entities.push(e.id());
                }
                for (k, obj) in model.objects.iter().enumerate() {
                    let parent = obj.parent.and_then(|p| entities.get(p).copied()).unwrap_or(root);
                    commands.entity(parent).add_child(entities[k]);
                }
                if own_set {
                    let object0 = entities.first().map_or(crate::world::instance_light::Object0::Placed(Vec3::ZERO), |&e| crate::world::instance_light::Object0::Entity(e));
                    commands.entity(root).insert(crate::world::instance_light::LitInstance::new(inst.id, follows, object0, listed()));
                }
                *spawned += 1;
                *parts += objects.iter().map(Vec::len).sum::<usize>();
                continue;
            }
            let (pieces, objects_of, slots_of) = &*rest;
            if pieces.is_empty() {
                continue;
            }
            let mut root = commands.spawn((transform, Visibility::default(), script_instance, occludable(inst)));
            if let Some(s) = Sways::of(inst) {
                root.insert(s);
            }
            // Drawn by the draw's lists (`crate::render::cull`), its pieces too.
            cull.add(&mut root, order, inst);
            let culled = cull.piece();
            root.with_children(|c| {
                for (n, (mesh, material)) in pieces.iter().enumerate() {
                    let object = objects_of[n];
                    let from_model = ssx3_script::world::object_to_model(model, object).inverse();
                    let textures = slot_textures(w, model, slots_of[n]);
                    let mut piece = c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(own_material(builder.materials, material, own_set, centre)), Piece { object, slot: slots_of[n], from_model, textures, order: piece_order(order, n) }, of_instance(order, textures, n)));
                    culled(&mut piece);
                    if sorted(builder.materials, material) {
                        // The object's origin in the instance's space (Bevy axes).
                        piece.insert(sort_point((axes * object_to_model(model, object)).w_axis.truncate(), textures, order, n));
                    }
                }
            });
            if own_set {
                // Object 0's origin in the instance's space (Bevy axes).
                let object0 = (axes * object_to_model(model, 0)).w_axis.truncate();
                root.insert(crate::world::instance_light::LitInstance::new(inst.id, follows, crate::world::instance_light::Object0::Placed(object0), listed()));
            }
            *spawned += 1;
            *parts += pieces.len();
        }
        *next = w.instances.len();
        *cache = builder.cache;
        true
    }

    /// The scripts and the draw's lists, once every instance is spawned.
    fn finish(self, w: &world::World) -> (WorldScripts, crate::render::cull::InstanceCull) {
        let ModelSpawn { baked, built, tree, cull, spawned, parts, modes, show, collected, options, scripted, .. } = self;
        let collected = &collected;
        info!("{spawned} instances, {} sets of pieces, {parts} mesh entities", baked.len());
        // The world scripts of each loaded location (`docs/code/scripts.md`),
        // under the mode bytes (outside World Circuit the challenge group, the
        // collectables, goes) and the saved game's collectables.
        // Native 99 tests the race's rules (`options`, `0x5302D0`).
        let keep = |l: u8| scripted.as_ref().is_none_or(|k| k.get(usize::from(l)).copied().unwrap_or(false));
        let scripts = ssx3_race::scripted::Scripts::new_with_show(w, keep, modes, options, collected, show);
        // The quads a flag can wave (one object, one mesh of four corners), in
        // model space, with their UVs.
        let quads: std::collections::HashMap<world::model::ObjectId, ([Vec3; 4], [Vec2; 4])> = w
            .models
            .iter()
            .filter_map(|(id, m)| {
                let [obj] = m.objects.as_slice() else { return None };
                let [mesh] = obj.meshes.as_slice() else { return None };
                if mesh.positions.len() != 4 || mesh.uvs.len() != 4 {
                    return None;
                }
                let to_model = object_to_model(m, 0);
                let q: [Vec3; 4] = std::array::from_fn(|k| to_model.transform_point3(Vec3::from(mesh.positions[k])));
                let uv: [Vec2; 4] = std::array::from_fn(|k| Vec2::from(mesh.uvs[k]));
                Some((*id, (q, uv)))
            })
            .collect();
        let mesh_slots = w.models.iter().map(|(id, m)| (*id, m.objects.iter().map(|o| o.meshes.iter().map(|m| m.material).collect()).collect())).collect();
        let first_quads = w
            .models
            .iter()
            .filter_map(|(id, m)| {
                let p = &m.objects.first()?.meshes.first()?.positions;
                (p.len() >= 4).then(|| (*id, std::array::from_fn(|k| Vec3::from(p[k]))))
            })
            .collect();
        // Each four-cornered instance's corner colours (its tail's, RGBA 5551),
        // which a flag group's grid takes from its first flag.
        let quad_colours = w
            .instances
            .iter()
            .filter(|(_, i)| quads.contains_key(&i.model))
            .filter_map(|(_, i)| {
                let c = i.colours.first().filter(|c| c.len() >= 4)?;
                Some(((i.id.0, i.id.1), [c[0], c[1], c[2], c[3]]))
            })
            .collect();
        let scripts = WorldScripts { scripts, built, quads, quad_colours, mesh_slots, first_quads, models: w.models.iter().filter(|(_, m)| m.objects.iter().any(|o| o.track.is_some())).map(|(id, m)| (*id, m.clone())).collect() };
        (scripts, cull.finish(tree))
    }
}

/// Object to model space: the object's matrix, then each parent's.
pub(crate) fn object_to_model(model: &world::model::Model, k: usize) -> Mat4 {
    let mut to_model = Mat4::IDENTITY;
    let mut at = Some(k);
    for _ in 0..model.objects.len() {
        let Some(i) = at else { break };
        if let Some(m) = &model.objects[i].matrix {
            to_model = game_matrix(m) * to_model;
        }
        at = model.objects[i].parent;
    }
    to_model
}

/// An instance the world scripts may move: its location and instance id.
#[derive(Component)]
pub struct ScriptInstance {
    pub location: u8,
    pub id: u32,
    /// Its scale (`+0x84`), kept when a modifier sets its matrix.
    pub scale: f32,
    /// Where it was placed (game space): it goes back there when its object
    /// is destroyed (`object_base_destroy`).
    pub rest: Mat4,
    /// Its location byte and leaf page (`+0x7D`, `+0x7E`), what the draw
    /// test streams it by (`crate::world::stream`).
    pub stream: (u8, i16),
}

/// A mesh of a static instance (in model space) and the model object it
/// belongs to, with that object's matrix out of model space: placed on its
/// own while the instance's MeshAnim runs.
#[derive(Component)]
pub(crate) struct Piece {
    object: usize,
    /// The model material slot its mesh uses (`usize::MAX`: unknown).
    slot: usize,
    from_model: Mat4,
    /// Its material's two textures ([`slot_textures`]).
    textures: (i16, i16),
    /// Its place in the draw records' order (`crate::render::gs_sort::SortPoint`).
    order: u32,
}

/// A piece showing the crowds' flipbook: its own material, kept.
#[derive(Component)]
struct CrowdPiece(Handle<crate::render::gs::ModelMaterial>);

/// An object of an animated model's instance, moved by its track.
#[derive(Component)]
pub struct ScriptObject {
    pub location: u8,
    pub id: u32,
    pub model: world::model::ObjectId,
    pub object: usize,
}

/// An instance whose textures scroll: its own copies of its materials.
#[derive(Component)]
struct Scrolled(Vec<Handle<crate::render::gs::ModelMaterial>>);

/// UVScrollModifiers drawn: a scrolling instance's materials are copied for
/// it once, then their texture offset follows the script's.
fn scroll_textures(
    mut commands: Commands,
    scripts: Option<Res<WorldScripts>>,
    instances: Query<(Entity, &ScriptInstance, Option<&Scrolled>)>,
    children: Query<&Children>,
    mut mesh_materials: Query<&mut MeshMaterial3d<crate::render::gs::ModelMaterial>>,
    mut materials: ResMut<Assets<crate::render::gs::ModelMaterial>>,
    mut dynamic: ResMut<crate::render::dynamic::Dynamic<crate::render::gs::ModelMaterial>>,
) {
    let Some(scripts) = scripts else { return };
    for (e, inst, scrolled) in &instances {
        let Some([u, v]) = scripts.scripts.runtimes.get(&inst.location).and_then(|rt| rt.uv_offset(inst.id)) else { continue };
        let handles = match scrolled {
            Some(s) => s.0.clone(),
            None => {
                let mut own = Vec::new();
                for d in children.iter_descendants(e) {
                    if let Ok(mut m) = mesh_materials.get_mut(d)
                        && let Some(copy) = materials.get(&m.0).cloned()
                    {
                        m.0 = materials.add(copy);
                        own.push(m.0.clone());
                    }
                }
                commands.entity(e).insert(Scrolled(own.clone()));
                own
            }
        };
        // In the materials' slots (`crate::render::dynamic`): changed every frame.
        for h in &handles {
            dynamic.edit(&mut materials, h, |m| m.params.uv_offset = Vec2::new(u, v));
        }
    }
}

/// A copy a MultiSplineModifier added (`0x35A0C0`): the instance it copies and which.
#[derive(Component)]
pub(crate) struct ScriptCopy {
    pub(crate) location: u8,
    pub(crate) id: u32,
    index: usize,
    scale: f32,
    /// The instance's stream bytes, which its copies are taken to share.
    pub(crate) stream: (u8, i16),
}

/// The world scripts, with what drawing the copies needs.
#[derive(Resource)]
pub struct WorldScripts {
    /// Kept in step with the race's collision while riding (`crate::ride`).
    pub scripts: ssx3_race::scripted::Scripts,
    /// Each instance's rest pose, by (location, id), for its copies.
    built: std::collections::HashMap<(u8, u32), CopyPieces>,
    models: std::collections::HashMap<world::model::ObjectId, world::model::Model>,
    /// The four-cornered models (a flag's quad): corners in model space, UVs.
    quads: std::collections::HashMap<world::model::ObjectId, ([Vec3; 4], [Vec2; 4])>,
    /// The four-cornered instances' corner colours (RGBA 5551), by
    /// (location, id).
    quad_colours: std::collections::HashMap<(u8, u32), [u16; 4]>,
    /// Each model's material slot by object and mesh (native 88's meshes).
    mesh_slots: std::collections::HashMap<world::model::ObjectId, Vec<Vec<usize>>>,
    /// Each model's object 0, mesh 0, first four vertices (a crowd's flash
    /// region), as stored.
    first_quads: std::collections::HashMap<world::model::ObjectId, [Vec3; 4]>,
}

impl WorldScripts {
    /// The draw test's flags (`0x229FB8`): an instance the scripts hid
    /// (its flag 2 cleared) isn't drawn, but a MeshAnim's is while its
    /// pieces fly.
    pub(crate) fn drawn(&self, location: u8, id: u32) -> bool {
        self.scripts.runtimes.get(&location).is_none_or(|rt| rt.drawn(id) || rt.mesh_anims.get(&id).is_some_and(|m| m.flying()))
    }
}

/// The world scripts' tick (60 a second) with no race: activation around
/// the camera. While racing, the race's step runs them (`crate::ride`).
fn step_scripts(scripts: Option<ResMut<WorldScripts>>, ride: Option<Res<crate::ride::Ride>>, cameras: Query<&GlobalTransform, crate::views::MainView>, race_epoch: Res<crate::mode::RaceEpoch>, mut ticks: Local<crate::mode::Fresh<u32>>) {
    let ticks = ticks.get(&race_epoch);
    let Some(mut scripts) = scripts else { return };
    if ride.is_none() {
        let players: Vec<Vec3> = cameras
            .iter()
            .map(|t| {
                let p = t.translation() * 100.0;
                Vec3::new(p.x, -p.z, p.y)
            })
            .collect();
        scripts.scripts.step(&players, None);
    }
    // Once a few seconds in, what the scripts have set going.
    *ticks += 1;
    if *ticks == 120 {
        for (loc, rt) in scripts.scripts.runtimes.iter().filter(|(_, rt)| !rt.anims.is_empty() || !rt.splines_moving.is_empty() || !rt.uv_scrolls.is_empty()) {
            let mut unported: Vec<_> = rt.unported.iter().map(|(k, n)| (*k, *n)).collect();
            unported.sort();
            info!(
                "location {loc} scripts: {} objects, {} animating, {} on splines ({} copied), {} scrolling, {} flag groups ({} fixed blend), {} emitters ({} particles); natives not ported (index, calls): {unported:?}",
                rt.objects.len(),
                rt.anims.len(),
                rt.spline_movers.len(),
                rt.splines_moving.len(),
                rt.uv_scrolls.len(),
                rt.flags.len(),
                rt.flags.iter().filter(|g| g.flag.params.fixed_blend).count(),
                rt.emitters.len(),
                rt.emitters.iter().map(|(_, e)| e.particles().len()).sum::<usize>()
            );
        }
    }
}

/// The instance draw test (`0x229FB8`): instances the scripts hid (Hide,
/// DeadNode, RestoreNode: their flag 2, the drawing, cleared with their
/// collision; a Debounce that hides) aren't drawn; a MeshAnim's are, as its
/// pieces, while they fly; and none is drawn unless its location is active
/// and its leaf page in (`crate::world::stream`).
fn hide_scripted(scripts: Option<Res<WorldScripts>>, stream: Option<Res<crate::world::stream::WorldStream>>, mut instances: Query<(&ScriptInstance, &mut Visibility), Without<crate::render::cull::Listed>>) {
    let Some(scripts) = scripts else { return };
    for (inst, mut v) in &mut instances {
        let streamed = stream.as_ref().is_none_or(|s| s.instance_drawn(inst.stream));
        let shown = streamed && scripts.drawn(inst.location, inst.id);
        let want = if shown { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
}

/// A MeshAnim's pieces (`ssx3_script::world::MeshAnim`): each mesh of the
/// instance where its object's piece is.
fn shatter(scripts: Option<Res<WorldScripts>>, mut instances: Query<(&ScriptInstance, &mut Transform, &Children), Without<Piece>>, mut pieces: Query<(&Piece, &mut Transform), Without<ScriptInstance>>) {
    let Some(scripts) = scripts else { return };
    if scripts.scripts.runtimes.values().all(|rt| !rt.mesh_anims.values().any(|m| m.flying())) {
        return;
    }
    let (axes, axes_inv) = (axes(), axes().inverse());
    for (inst, mut t, children) in &mut instances {
        let Some(list) = scripts.scripts.runtimes.get(&inst.location).and_then(|rt| rt.pieces(inst.id)) else { continue };
        *t = Transform::IDENTITY;
        for c in children {
            if let Ok((p, mut ct)) = pieces.get_mut(*c)
                && let Some(m) = list.get(p.object)
            {
                *ct = Transform::from_matrix(axes * *m * p.from_model * axes_inv);
            }
        }
    }
}

/// A piece drawn faded while its instance's MeshAnim fades
/// ([`fade_pieces`]): the material it had, and whether it was given its
/// sort point for the fade.
#[derive(Component)]
struct Faded {
    original: Handle<crate::render::gs::ModelMaterial>,
    /// The sort point it had before (none: it had none).
    sort_before: Option<crate::render::gs_sort::SortPoint>,
}

/// A faded piece's depth pre-pass or its blend's part past the source
/// ([`fade_pieces`]), a child of the piece.
#[derive(Component)]
struct FadeHelper;

/// A MeshAnim's fade (`meshanim_draw` `0x3522D8`): while its alpha
/// ([`ssx3_script::world::MeshAnim::alpha`]) isn't 1, `gfx_draw_model`
/// draws each mesh with that fade: a depth pre-pass, then sorted with
/// ALPHA_1 mode 11 at FIX = the fade × 128's low byte
/// ([`crate::render::gs::ModelMaterial::faded`]), past 0x80 with the blend's part
/// past the source added after ([`crate::render::gs::ModelMaterial::carry`], which
/// takes over from a texture's own carry). The pieces take their own
/// materials back when the fade ends.
#[allow(clippy::type_complexity)]
fn fade_pieces(
    mut commands: Commands,
    scripts: Option<Res<WorldScripts>>,
    instances: Query<(&ScriptInstance, &Children)>,
    mut pieces: Query<(Entity, &Piece, &Mesh3d, &mut MeshMaterial3d<crate::render::gs::ModelMaterial>, Option<&Faded>, Option<&Children>, &mut Visibility, Option<&crate::render::gs_sort::SortPoint>), Without<FadeHelper>>,
    helpers: Query<&MeshMaterial3d<crate::render::gs::ModelMaterial>, With<FadeHelper>>,
    mut materials: ResMut<Assets<crate::render::gs::ModelMaterial>>,
    mut fading: Local<bool>,
) {
    let Some(scripts) = scripts else { return };
    let any = scripts.scripts.runtimes.values().any(|rt| rt.mesh_anims.values().any(|m| m.flying() && m.alpha() != 1.0));
    if !any && !*fading {
        return;
    }
    *fading = any;
    let axes = axes();
    for (inst, children) in &instances {
        let alpha = scripts.scripts.runtimes.get(&inst.location).and_then(|rt| rt.mesh_anims.get(&inst.id)).filter(|m| m.flying()).map(|m| m.alpha()).filter(|&a| a != 1.0);
        for c in children {
            let Ok((e, piece, mesh, mut material, faded, helper_children, mut vis, sort_before)) = pieces.get_mut(*c) else { continue };
            let sort_before = sort_before.copied();
            let helper_handles = || helper_children.into_iter().flatten().filter_map(|h| helpers.get(*h).ok().map(|m| m.0.clone()));
            match (alpha, faded) {
                (Some(alpha), Some(_)) => {
                    let fix = crate::render::gs::fix(alpha);
                    for h in std::iter::once(material.0.clone()).chain(helper_handles()) {
                        if materials.get(&h).is_some_and(|m| m.params.fix.x != fix)
                            && let Some(mut m) = materials.get_mut(&h)
                        {
                            m.params.fix.x = fix;
                        }
                    }
                }
                (Some(alpha), None) => {
                    let Some(own) = materials.get(&material.0).cloned() else { continue };
                    if own.layer7 || own.prepass {
                        continue;
                    }
                    let original = material.0.clone();
                    if own.carry {
                        // The texture's own carry gives way to the fade's.
                        *vis = Visibility::Hidden;
                        commands.entity(e).insert(Faded { original, sort_before });
                        continue;
                    }
                    // Blended now: an unblended mesh's map becomes a draw of
                    // its own after it (`ModelMaterial::env_pass`).
                    let env = (!own.env_pass && !own.blend).then(|| own.faded(alpha, false).env_pass()).flatten();
                    material.0 = materials.add(own.faded(alpha, false));
                    // Sorted by its object's origin (mode 11), whatever its bucket was.
                    let at = (axes * piece.from_model.inverse()).w_axis.truncate();
                    let point = crate::render::gs_sort::SortPoint::model(crate::render::gs_sort::SortAt::Object(at), crate::render::gs_sort::texture_bits(piece.textures.0, piece.textures.1), piece.order);
                    commands.entity(e).insert((Faded { original, sort_before }, point));
                    if !own.failing && !own.env_pass && !own.env_depth {
                        let prepass = materials.add(own.faded(alpha, true));
                        let carry = own.faded(alpha, false).carry().map(|m| materials.add(m));
                        let env = env.map(|m| materials.add(m));
                        commands.entity(e).with_children(|c| {
                            c.spawn((mesh.clone(), MeshMaterial3d(prepass), FadeHelper));
                            if let Some(carry) = carry {
                                c.spawn((mesh.clone(), MeshMaterial3d(carry), FadeHelper, point));
                            }
                            if let Some(env) = env {
                                c.spawn((mesh.clone(), MeshMaterial3d(env), FadeHelper, point));
                            }
                        });
                    }
                }
                (None, Some(f)) => {
                    material.0 = f.original.clone();
                    if *vis == Visibility::Hidden {
                        *vis = Visibility::Inherited;
                    }
                    let mut piece = commands.entity(e);
                    piece.remove::<Faded>();
                    match f.sort_before {
                        Some(p) => piece.insert(p),
                        None => piece.remove::<crate::render::gs_sort::SortPoint>(),
                    };
                    for h in helper_children.into_iter().flatten().filter(|h| helpers.contains(**h)) {
                        commands.entity(*h).despawn();
                    }
                }
                (None, None) => {}
            }
        }
    }
}

/// The particle textures (`data/textures/particle.ssh`) by name, and a
/// material per texture and blend.
#[derive(Resource, Default)]
struct ParticleArt {
    textures: std::collections::HashMap<String, Handle<Image>>,
    /// Each texture's highest alpha (0x80 being 1.0).
    alphas: std::collections::HashMap<String, u8>,
    /// Per texture and blend, the material and a mode-5 blend's carry
    /// (`crate::render::gs::UnlitMaterial::carry`).
    materials: std::collections::HashMap<(u32, u8), (SpriteMaterial, Option<SpriteMaterial>)>,
}

type SpriteMaterial = Handle<crate::render::gs::UnlitMaterial>;

/// A cloud's second draw, of its blend's part past the source
/// (`crate::render::gs::UnlitMaterial::carry`): a child sharing its mesh, shown
/// while the cloud's alpha can pass 0x80.
#[derive(Component)]
struct ParticleCarry(Entity);

/// An emitter's particles, drawn as quads facing the camera.
#[derive(Component)]
pub(crate) struct ParticleCloud;

/// Loads `particle.ssh` once, with the GS's values.
fn particle_art(args: &Args, images: &mut Assets<Image>) -> ParticleArt {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let mut art = ParticleArt::default();
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/PARTICLE.SSH")) else { return art };
    for (k, img) in ssx3_formats::ssh::decode_raw(&data).unwrap_or_default().into_iter().enumerate() {
        let image = Image::new(
            Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
            TextureDimension::D2,
            img.rgba.clone(),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        art.alphas.insert(img.short_name.clone(), img.rgba.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0));
        // Drawn by the world's particle clouds' materials (`crate::mods::hd`).
        art.textures.insert(img.short_name.clone(), crate::mods::hd::add(images, image, || crate::mods::hd::texture_key("PARTICLE.SSH", k), crate::mods::hd::Use::Raw { gs_lod: false }));
    }
    art
}

/// The emitters' particles (`ssx3_script::particle`): one mesh per emitter,
/// rebuilt each frame as squares facing the camera (each view's as the
/// frame draws it: the shader turns them, `crate::render::gs::sprite_corner`),
/// coloured per particle. Like the VU1 program's sprites, each reaches
/// `size` from its centre, at most 64 pixels each way of the game's
/// 512 × 512 frame (the video modes, `0x44B040`): an eighth of the
/// screen's width and height, so a capped sprite can stretch. Each takes
/// the emitter's flipbook texture and blend (`crate::render::gs::UnlitMaterial`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_particles(
    mut commands: Commands,
    args: Res<Args>,
    scripts: Option<Res<WorldScripts>>,
    clouds: Query<(Entity, &Mesh3d, &MeshMaterial3d<crate::render::gs::UnlitMaterial>, &ParticleCloudKey, Option<&ParticleCarry>), With<ParticleCloud>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::render::gs::UnlitMaterial>>,
    mut images: ResMut<Assets<Image>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut art: Local<crate::mode::Fresh<Option<ParticleArt>>>,
) {
    let art = art.get(&race_epoch);
    let Some(scripts) = scripts else { return };
    let art = art.get_or_insert_with(|| particle_art(&args, &mut images));
    let axes = axes();
    let mut have: std::collections::HashMap<ParticleCloudKey, (Entity, Handle<Mesh>, SpriteMaterial, Option<Entity>)> =
        clouds.iter().map(|(e, m, mat, k, carry)| (*k, (e, m.0.clone(), mat.0.clone(), carry.map(|c| c.0)))).collect();
    // Each emitter at its own place; a MultiParticle's at each of its
    // instances' places.
    // (a dynamic emitter's particles are already in the world).
    // The last value: the sprite cap, in multiples of 64 pixels.
    let mut emitters: Vec<(ParticleCloudKey, Vec<ssx3_script::particle::Particle>, u32, i32, f32)> = Vec::new();
    for (loc, rt) in &scripts.scripts.runtimes {
        emitters.extend(rt.emitters.iter().map(|(_, e)| (ParticleCloudKey(*loc, e.seed), e.particles(), e.texture(), e.params.blend, 1.0)));
        emitters.extend(rt.dynamic_emitters.iter().map(|(_, e)| (ParticleCloudKey(*loc, e.seed), e.particles(), e.texture(), e.params.blend, e.sprite_cap())));
        // The slide pieces' dust.
        let dust = rt.slides.slots.iter().flat_map(|s| &s.pieces).filter_map(|p| p.dust.as_ref());
        emitters.extend(dust.map(|e| (ParticleCloudKey(*loc, e.seed), e.particles(), e.texture(), e.params.blend, e.sprite_cap())));
        for m in rt.multi.iter().flatten() {
            let ps = m.emitter.particles();
            let at = m.instances.iter().filter_map(|&id| rt.instance_place(id));
            let ps = at.flat_map(|o| ps.iter().map(move |p| ssx3_script::particle::Particle { pos: p.pos + o, ..*p })).collect();
            emitters.push((ParticleCloudKey(*loc, m.emitter.seed), ps, m.emitter.texture(), m.emitter.params.blend, 1.0));
        }
    }
    for (key, ps, texture, blend, cap) in emitters {
        {
            // None to draw: its entity, if any, goes (an empty mesh upsets
            // the render world's allocator).
            if ps.is_empty() {
                continue;
            }
            let mut pos = Vec::with_capacity(ps.len() * 4);
            let mut col = Vec::with_capacity(ps.len() * 4);
            let mut uv = Vec::with_capacity(ps.len() * 4);
            let mut idx = Vec::with_capacity(ps.len() * 6);
            let mut corners = Vec::with_capacity(ps.len() * 4);
            for p in &ps {
                let c = axes.transform_point3(p.pos).to_array();
                let half = p.size * 0.01;
                let base = pos.len() as u32;
                for (dx, dy, u, v) in [(-1.0, -1.0, 0.0, 1.0), (1.0, -1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 0.0), (-1.0, 1.0, 0.0, 0.0)] {
                    pos.push(c);
                    corners.push(crate::render::gs::sprite_corner(dx * half, dy * half, cap));
                    col.push(p.colour.to_array());
                    uv.push([u, v]);
                }
                idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, corners);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
            mesh.insert_indices(Indices::U32(idx));
            let blend = blend.clamp(0, 2) as u8;
            let name = ssx3_script::particle::TEXTURES.get(texture as usize).copied().unwrap_or("part");
            let (material, carry) = art
                .materials
                .entry((texture, blend))
                .or_insert_with(|| {
                    let m = crate::render::gs::UnlitMaterial::new(art.textures.get(name).cloned(), blend);
                    let carry = m.carry().map(|c| materials.add(c));
                    (materials.add(m), carry)
                })
                .clone();
            // T × C >> 7 passes 0x80 only with a texel or a vertex alpha
            // past it (the shader's C: the colour × 128, truncated).
            let carries = carry.is_some() && (art.alphas.get(name).is_some_and(|&a| a > 0x80) || ps.iter().any(|p| (p.colour.w * 128.0).floor() > 128.0));
            let shown = if carries { Visibility::Inherited } else { Visibility::Hidden };
            match have.remove(&key) {
                Some((_, h, old, carry_entity)) if old == material => {
                    if let Some(mut m) = meshes.get_mut(&h) {
                        *m = mesh;
                    }
                    if let Some(c) = carry_entity {
                        commands.entity(c).insert(shown);
                    }
                }
                old => {
                    if let Some((entity, ..)) = old {
                        commands.entity(entity).despawn();
                    }
                    let mesh = meshes.add(mesh);
                    let cloud = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material), Transform::IDENTITY, Visibility::default(), ParticleCloud, key, crate::render::mesh_changes::DynamicMesh, NoFrustumCulling)).id();
                    if let Some(carry) = carry {
                        let child = commands.spawn((Mesh3d(mesh), MeshMaterial3d(carry), Transform::IDENTITY, shown, ChildOf(cloud), crate::render::mesh_changes::DynamicMesh, NoFrustumCulling)).id();
                        commands.entity(cloud).insert(ParticleCarry(child));
                    }
                }
            }
        }
    }
    for (_, (e, ..)) in have {
        commands.entity(e).despawn();
    }
}

/// The halos (`ssx3_script::world::Halo`): one mesh per location and kind,
/// rebuilt each frame as quads facing the camera (each view's as the frame
/// draws it: the shader turns them, `crate::render::gs::sprite_corner`), turned by
/// each halo's angle, additive.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_halos(
    mut commands: Commands,
    args: Res<Args>,
    scripts: Option<Res<WorldScripts>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::render::gs::UnlitMaterial>>,
    mut images: ResMut<Assets<Image>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut art: Local<crate::mode::Fresh<Option<ParticleArt>>>,
    mut grids: Local<crate::mode::Fresh<std::collections::HashMap<(u8, u32), Handle<Mesh>>>>,
) {
    let art = art.get(&race_epoch);
    let grids = grids.get(&race_epoch);
    let Some(scripts) = scripts else { return };
    let art = art.get_or_insert_with(|| particle_art(&args, &mut images));
    let axes = axes();
    type Quads = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 4]>, Vec<[f32; 2]>, Vec<u32>);
    let mut quads: std::collections::HashMap<(u8, u32), Quads> = std::collections::HashMap::new();
    for (loc, rt) in &scripts.scripts.runtimes {
        for (id, h) in &rt.halos {
            let Some(at) = rt.halo_place(*id, h) else { continue };
            let c = axes.transform_point3(at).to_array();
            let q = quads.entry((*loc, h.kind)).or_default();
            let turns: &[f32] = if h.kind == 1 || h.kind == 4 { &[1.0, -1.0] } else { &[1.0] };
            for t in turns {
                // The quad's axes turned in the screen's plane: right
                // (co, s), up (−s, co).
                let (s, co) = (h.angle * t).to_radians().sin_cos();
                let half = h.size * 0.005;
                let base = q.0.len() as u32;
                for (dx, dy, tu, tv) in [(-1.0, -1.0, 0.0, 1.0), (1.0, -1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 0.0), (-1.0, 1.0, 0.0, 0.0)] {
                    let (x, y) = (dx * half, dy * half);
                    q.0.push(c);
                    q.1.push(crate::render::gs::sprite_corner(x * co - y * s, x * s + y * co, -1.0));
                    q.2.push(h.colour.to_array());
                    q.3.push([tu, tv]);
                }
                q.4.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    }
    for (key, (pos, corners, col, uv, idx)) in quads {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, corners);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
        mesh.insert_indices(Indices::U32(idx));
        if let Some(h) = grids.get(&key) {
            if let Some(mut m) = meshes.get_mut(h) {
                *m = mesh;
            }
            continue;
        }
        let texture = 37 + key.1;
        let material = art
            .materials
            .entry((texture, 0))
            .or_insert_with(|| {
                let name = ssx3_script::particle::TEXTURES.get(texture as usize).copied().unwrap_or("halo");
                (materials.add(crate::render::gs::UnlitMaterial::new(art.textures.get(name).cloned(), 0)), None)
            })
            .0
            .clone();
        let h = meshes.add(mesh);
        grids.insert(key, h.clone());
        commands.spawn((Mesh3d(h), MeshMaterial3d(material), Transform::IDENTITY, Visibility::default(), crate::render::mesh_changes::DynamicMesh, NoFrustumCulling));
    }
}

/// The crowds' flipbook (native 88 mode 0, `ssx3_script::crowd`): every
/// piece of an instance whose material slot a script named shows
/// `crwd.ssh`'s frame now, with the piece's own material otherwise.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn animate_crowds(
    mut commands: Commands,
    args: Res<Args>,
    scripts: Option<Res<WorldScripts>>,
    instances: Query<(&ScriptInstance, &Children)>,
    mut pieces: Query<(Entity, &Piece, &mut MeshMaterial3d<crate::render::gs::ModelMaterial>, Option<&CrowdPiece>)>,
    mut materials: ResMut<Assets<crate::render::gs::ModelMaterial>>,
    mut images: ResMut<Assets<Image>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut frames: Local<crate::mode::Fresh<Option<Vec<Option<Handle<Image>>>>>>,
    mut cache: Local<crate::mode::Fresh<std::collections::HashMap<(AssetId<crate::render::gs::ModelMaterial>, usize), Handle<crate::render::gs::ModelMaterial>>>>,
) {
    let frames = frames.get(&race_epoch);
    let cache = cache.get(&race_epoch);
    let Some(scripts) = scripts else { return };
    // Which slots of which instances show it.
    let mut shown: std::collections::HashMap<(u8, u32), Vec<usize>> = std::collections::HashMap::new();
    // One flipbook for every crowd: the race's manager's.
    let frame = scripts.scripts.crowds.frame();
    for rt in scripts.scripts.runtimes.values() {
        for &((loc, id), object, mesh) in &rt.crowd_meshes {
            let Some(model) = scripts.scripts.runtimes.get(&loc).and_then(|r| r.instance_model(id)) else { continue };
            // The game checks both against the model and does nothing past them.
            if let Some(&slot) = scripts.mesh_slots.get(&model).and_then(|o| o.get(object)).and_then(|m| m.get(mesh)) {
                shown.entry((loc, id)).or_default().push(slot);
            }
        }
    }
    if shown.is_empty() {
        return;
    }
    let frames = frames.get_or_insert_with(|| {
        let names = ssh_images(&args, "CRWD.SSH", true, &mut images);
        (0..ssx3_script::crowd::FRAMES).map(|k| names.get(&format!("an{k:02}")).cloned()).collect()
    });
    for (inst, children) in &instances {
        let Some(slots) = shown.get(&(inst.location, inst.id)) else { continue };
        for child in children.iter() {
            let Ok((entity, piece, mut material, kept)) = pieces.get_mut(child) else { continue };
            if !slots.contains(&piece.slot) {
                continue;
            }
            let own = match kept {
                Some(k) => k.0.clone(),
                None => {
                    commands.entity(entity).insert(CrowdPiece(material.0.clone()));
                    material.0.clone()
                }
            };
            let target = cache
                .entry((own.id(), frame))
                .or_insert_with(|| {
                    let mut m = materials.get(&own).cloned().unwrap_or_else(|| crate::render::gs::ModelMaterial::new(None, 1, 0));
                    m.texture = frames.get(frame).cloned().flatten();
                    materials.add(m)
                })
                .clone();
            if material.0 != target {
                material.0 = target;
            }
        }
    }
}

/// The crowds' camera flashes (native 88 mode 2, `ssx3_script::crowd`):
/// `particle.ssh`'s `flsh` (the renderer's texture 65), white, additive, a
/// square reaching 100 cm from its centre, facing the screen (`0x229B98` →
/// the renderer's `+0x274`, `0x377830`): each view's screen as the frame
/// draws it (the shader turns them, `crate::render::gs::sprite_corner`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_crowd_flashes(
    mut commands: Commands,
    args: Res<Args>,
    scripts: Option<Res<WorldScripts>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::render::gs::UnlitMaterial>>,
    mut images: ResMut<Assets<Image>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut art: Local<crate::mode::Fresh<Option<(Handle<crate::render::gs::UnlitMaterial>, std::collections::HashMap<u8, (Entity, Handle<Mesh>)>)>>>,
) {
    let art = art.get(&race_epoch);
    let Some(scripts) = scripts else { return };
    let (material, clouds) = art.get_or_insert_with(|| {
        let flash = ssh_images(&args, "PARTICLE.SSH", true, &mut images).get("flsh").cloned();
        let m = materials.add(crate::render::gs::UnlitMaterial::new(flash, 0));
        (m, std::collections::HashMap::new())
    });
    let axes = axes();
    for (loc, rt) in &scripts.scripts.runtimes {
        let (mut pos, mut corners, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        // The race's one manager's flashes over this location's crowds.
        for f in scripts.scripts.crowds.flashes.iter().filter(|f| f.left > 0 && f.instance.0 == *loc) {
            let Some(matrix) = rt.instance_matrix(f.instance.1) else { continue };
            let Some(quad) = rt.instance_model(f.instance.1).and_then(|m| scripts.first_quads.get(&m)) else { continue };
            let region = ssx3_script::crowd::region(quad.map(|p| matrix.transform_point3(p)));
            let c = axes.transform_point3(ssx3_script::crowd::place(region, f)).to_array();
            let base = pos.len() as u32;
            for (dx, dy, u, v) in [(-1.0, -1.0, 0.0, 1.0), (1.0, -1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 0.0), (-1.0, 1.0, 0.0, 0.0)] {
                pos.push(c);
                corners.push(crate::render::gs::sprite_corner(dx, dy, -1.0));
                uv.push([u, v]);
            }
            idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        if pos.is_empty() {
            // Nothing alive: its entity goes (no empty meshes for the render world).
            if let Some((e, _)) = clouds.remove(loc) {
                commands.entity(e).despawn();
            }
            continue;
        }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, corners);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.insert_indices(Indices::U32(idx));
        match clouds.get(loc) {
            Some((_, h)) => {
                if let Some(mut m) = meshes.get_mut(h) {
                    *m = mesh;
                }
            }
            None => {
                let h = meshes.add(mesh);
                let e = commands.spawn((Mesh3d(h.clone()), MeshMaterial3d(material.clone()), Transform::IDENTITY, Visibility::default(), crate::render::mesh_changes::DynamicMesh, NoFrustumCulling)).id();
                clouds.insert(*loc, (e, h));
            }
        }
    }
}

/// An `.ssh` file's images from `DATA/TEXTURES`, by short name: `raw` with
/// the GS's values for the GS materials ([`crate::render::gs`]), else for display.
fn ssh_images(args: &Args, file: &str, raw: bool, images: &mut Assets<Image>) -> std::collections::HashMap<String, Handle<Image>> {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let path = extracted.join("DATA/TEXTURES").join(file);
    let Ok(data) = ssx3_formats::data::read(&path) else { return Default::default() };
    let decoded = if raw { ssx3_formats::ssh::decode_raw(&data) } else { ssx3_formats::ssh::decode(&data) };
    decoded
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(k, img)| {
            let format = if raw { TextureFormat::Rgba8Unorm } else { TextureFormat::Rgba8UnormSrgb };
            let image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba, format, RenderAssetUsages::RENDER_WORLD);
            let use_ = if raw { crate::mods::hd::Use::Raw { gs_lod: false } } else { crate::mods::hd::Use::Decoded };
            (img.short_name, crate::mods::hd::add(images, image, || crate::mods::hd::key(&path, k), use_))
        })
        .collect()
}

/// Which emitter a cloud draws: its location and seed.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash)]
struct ParticleCloudKey(u8, u32);

/// A flag group's waving grid, drawn by each of its instances in place of
/// its quad (`ssx3_script::flag`).
#[derive(Component)]
struct FlagGrid;

/// The flags: each group's grid rebuilt every frame from its first flag's
/// quad (the game every other frame, by a parity it keeps), drawn by its
/// instances in place of their own meshes, with their quads' textures
/// under the flags' state ([`crate::render::gs::ModelMaterial::flag_grid`]: mode 5,
/// or with the fixed blend ([`ssx3_script::flag::FlagParams::fixed_blend`])
/// mode 11 at FIX 0xFF, the blend's part past the source added after).
#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn wave_flags(
    mut commands: Commands,
    scripts: Option<Res<WorldScripts>>,
    instances: Query<(Entity, &ScriptInstance, &Children)>,
    mut pieces: Query<(&MeshMaterial3d<crate::render::gs::ModelMaterial>, &mut Visibility, &Piece), Without<FlagGrid>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut model_materials: ResMut<Assets<crate::render::gs::ModelMaterial>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut grids: Local<crate::mode::Fresh<std::collections::HashMap<(u8, usize), Handle<Mesh>>>>,
    mut drawn: Local<crate::mode::Fresh<std::collections::HashSet<(u8, u32)>>>,
    mut grid_bits: ResMut<GridBits>,
) {
    let grids = grids.get(&race_epoch);
    let drawn = drawn.get(&race_epoch);
    use ssx3_script::flag::{COLUMNS, rest_grid};
    let Some(scripts) = scripts else { return };
    let axes = axes();
    let mut wanted: std::collections::HashMap<(u8, u32), (Handle<Mesh>, bool)> = std::collections::HashMap::new();
    for (loc, rt) in &scripts.scripts.runtimes {
        for (g, group) in rt.flags.iter().enumerate() {
            let Some((q, uv)) = scripts.quads.get(&group.model) else { continue };
            let rows = group.flag.params.rows();
            let base = rest_grid(*q, rows, |a, b, t| a.lerp(b, t));
            // The grid mesh's positions: i16 of cm × 1.63835, drawn × 20000 /
            // 32768 (`cPS2GridMesh`, render-2.md, *The grid mesh*).
            let points: Vec<[f32; 3]> = group.flag.grid(rt.wind.now, &base).iter().map(|p| axes.transform_point3(ssx3_script::flag::grid_position(*p)).to_array()).collect();
            let offset = Vec2::from(group.flag.scroll);
            let uvs: Vec<[f32; 2]> = rest_grid(*uv, rows, |a, b, t| a.lerp(b, t)).iter().map(|t| (*t + offset).to_array()).collect();
            let at = |i: usize, j: usize| Vec3::from(points[j.min(rows - 1) * COLUMNS + i.min(COLUMNS - 1)]);
            let normals: Vec<[f32; 3]> = (0..rows)
                .flat_map(|j| (0..COLUMNS).map(move |i| (i, j)))
                .map(|(i, j)| {
                    let du = at(i + 1, j) - at(i.saturating_sub(1), j);
                    let dv = at(i, j + 1) - at(i, j.saturating_sub(1));
                    du.cross(dv).normalize_or(Vec3::Y).to_array()
                })
                .collect();
            let mut indices = Vec::with_capacity((rows - 1) * (COLUMNS - 1) * 6);
            for j in 0..rows - 1 {
                for i in 0..COLUMNS - 1 {
                    let a = (j * COLUMNS + i) as u32;
                    let (b, c, d) = (a + 1, a + COLUMNS as u32, a + COLUMNS as u32 + 1);
                    indices.extend([a, b, c, c, b, d]);
                }
            }
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, points);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
            // The colours, from the first flag's corners (`flag_group_new`
            // `0x34ACF0`), as the grid mesh holds them.
            if let Some(c) = group.instances.first().and_then(|id| scripts.quad_colours.get(&(*loc, *id))) {
                let corners = c.map(|v| world::model::unpack_rgba5551(v).map(|x| f32::from(x >> 3) / 31.0));
                let rgba: Vec<[f32; 4]> = ssx3_script::flag::grid_colours(corners, rows).iter().map(|c| c.map(|x| f32::from(x) / 255.0)).collect();
                mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, rgba);
            }
            mesh.insert_indices(Indices::U32(indices));
            let handle = match grids.get(&(*loc, g)) {
                Some(h) => {
                    if let Some(mut m) = meshes.get_mut(h) {
                        *m = mesh;
                    }
                    h.clone()
                }
                None => {
                    let h = meshes.add(mesh);
                    grids.insert((*loc, g), h.clone());
                    h
                }
            };
            for id in &group.instances {
                wanted.insert((*loc, *id), (handle.clone(), group.flag.params.fixed_blend));
            }
        }
    }
    for (e, inst, children) in &instances {
        let key = (inst.location, inst.id);
        let Some((handle, fixed)) = wanted.get(&key) else { continue };
        if !drawn.insert(key) {
            continue;
        }
        // The quad's material, its failing pixels' when alpha-tested and
        // its blend's part past the source.
        let mut materials: Vec<Handle<crate::render::gs::ModelMaterial>> = Vec::new();
        let mut sort = None;
        for c in children {
            if let Ok((m, mut v, piece)) = pieces.get_mut(*c) {
                // The opaque bucket's (no depth key), kind 3, the quad
                // material's texture alone.
                sort.get_or_insert(crate::render::gs_sort::SortPoint::model(crate::render::gs_sort::SortAt::Unkeyed, crate::render::gs_sort::texture_bits(piece.textures.0, -1), piece.order));
                if !materials.contains(&m.0) {
                    materials.push(m.0.clone());
                }
                *v = Visibility::Hidden;
            }
        }
        // The grid's draw takes only the quad material's texture, under the
        // flags' own state (`ModelMaterial::flag_grid`): its passing pixels,
        // its failing ones (alpha 0: nothing under mode 5) and its blend's
        // part past the source where the texture's alpha passes 0x80 (the
        // quad's own carry says so) or FIX 0xFF carries it.
        let own: Vec<_> = materials.iter().filter_map(|h| model_materials.get(h).cloned()).filter(|m| !m.failing && !m.env_pass && !m.env_depth).collect();
        let past_one = own.iter().any(|m| m.carry);
        materials.clear();
        if let Some(m) = own.iter().find(|m| !m.carry) {
            let grid = m.flag_grid(*fixed);
            if let Some(failing) = grid.failing().filter(|_| *fixed) {
                materials.push(model_materials.add(failing));
            }
            if let Some(carry) = grid.carry().filter(|_| *fixed || past_one) {
                materials.push(model_materials.add(carry));
            }
            materials.push(model_materials.add(grid));
        }
        if let Some(s) = sort.filter(|s| grid_bits.0.is_none_or(|b| s.texture > b)) {
            grid_bits.0 = Some(s.texture);
        }
        commands.entity(e).with_children(|c| {
            for material in materials {
                let mut grid = c.spawn((Mesh3d(handle.clone()), MeshMaterial3d(material), FlagGrid, crate::render::mesh_changes::DynamicMesh));
                if let Some(sort) = sort {
                    grid.insert(sort);
                }
            }
        });
    }
}

/// The highest texture bits of the flags' grids drawn this race
/// ([`wave_flags`]), which [`late_models`] puts the opaque models below.
#[derive(Resource, Default)]
pub struct GridBits(pub Option<u16>);

/// The instance lists' records' place after the flag grids' on a tie
/// ([`late_models`]): made after them in the frame.
const LATE_ORDER: u32 = 1 << 31;

/// The opaque models drawn after a flag's grid. The game sends layer 4's
/// opaque bucket by the kind's rank, then the texture pair's bits
/// descending (`render_sort_key` `0x363D08`), and a flag group's grid is a
/// kind-3 record of that bucket (`flag_group_draw` `0x34B478`: the default
/// state, its quad's texture alone), so an opaque model whose bits are
/// below a grid's goes down after the grid, which blends (mode 5) and
/// writes its depth where its alpha passes GREATER 0: such a model behind
/// the flag fails the depth test there and never shows through it. Those
/// models' materials are drawn in the blended phase's opaque band
/// ([`crate::render::gs::ModelMaterial::late`]), where `crate::render::gs_sort` orders them
/// with the grids by texture, then in the order the records are made (the
/// instances as the lists send them); the rest stay binned, drawn before. A
/// model of
/// the grid's own bits ties with it, and ties go in the order the records
/// were made (the list build `0x3628B0` files them as they were sent, a
/// node per state and texture pair, the radix sort `0x363B18` stable): the
/// GameModule's draw (`0x22AFF8`) sends the object groups
/// (`world_draw_object_groups` `0x230630`, the flag manager's in group 2)
/// before `world_draw_instance_list`, so the grid's record comes first and
/// the model goes down after it, late as well ([`LATE_ORDER`]).
#[allow(clippy::type_complexity)]
fn late_models(
    mut commands: Commands,
    grid: Res<GridBits>,
    mut materials: ResMut<Assets<crate::render::gs::ModelMaterial>>,
    all: Query<(Entity, &Piece, &MeshMaterial3d<crate::render::gs::ModelMaterial>, Has<crate::render::gs_sort::SortPoint>)>,
    new: Query<(), Or<(Added<Piece>, Changed<MeshMaterial3d<crate::render::gs::ModelMaterial>>)>>,
) {
    let Some(g) = grid.0 else { return };
    let every = grid.is_changed();
    for (e, piece, material, has_point) in &all {
        if !every && !new.contains(e) {
            continue;
        }
        let Some(m) = materials.get(&material.0) else { continue };
        if m.blend || m.layer7 || m.prepass {
            continue;
        }
        let bits = crate::render::gs_sort::texture_bits(piece.textures.0, piece.textures.1);
        let late = bits <= g;
        if m.late != late
            && let Some(mut m) = materials.get_mut(&material.0)
        {
            m.late = late;
        }
        if late && !has_point {
            // In the order the records are made (`crate::render::gs_sort`).
            commands.entity(e).insert(crate::render::gs_sort::SortPoint::model(crate::render::gs_sort::SortAt::Unkeyed, bits, LATE_ORDER | piece.order));
        }
    }
}

/// An instance the plants' sway moves (`+0x92` bit 0: bit 16 of the word at
/// 0x90, the trees), its matrix at rest (game space) and the sway matrix it
/// takes (`plants_sway_matrix` `0x38EDF8`: (int)(50 × √(x² + y²)) mod 8 of
/// its place, cm).
#[derive(Component)]
pub(crate) struct Sways {
    rest: Mat4,
    k: usize,
}

impl Sways {
    fn of(inst: &world::model::Instance) -> Option<Sways> {
        if inst.flags & 0x1_0000 == 0 {
            return None;
        }
        let [x, y] = [inst.matrix[3][0], inst.matrix[3][1]];
        let k = ((50.0 * (x * x + y * y).sqrt()) as i32).rem_euclid(8) as usize;
        Some(Sways { rest: game_matrix(&inst.matrix), k })
    }
}

/// `plants_sway_tick` (`0x38E9C8`, the Plants toggle's tick): the eight sway
/// matrices for frame `t` (game rows, `p' = p × M`), with the Plants Menu's
/// values from the executable (gp+0x1370…0x1398): for k, φ = k / 8, the lean
/// s = 0.035 sin(φ + t × 10 / 600), the branch b = 0.1 sin(φ × 5 / 600 +
/// sin(φ + t × 12 / 600)), the turn θ = 0.12 sin(φ + t × 2.8 / 600) about Z
/// (Rodrigues' rows); the turn's X and Y rows take b × (sin e, cos e) in z
/// and the whole is multiplied by the identity with its Z row (s sin d,
/// s cos d, 1), both directions d and e 0°.
pub(crate) fn sway_matrices(t: f32) -> [Mat4; 8] {
    const PER: f32 = 0.001_666_666_7;
    const DEG: f32 = 0.017_453_294;
    let (lean_dir, branch_dir) = (0.0f32 * DEG, 0.0f32 * DEG);
    std::array::from_fn(|k| {
        let phi = k as f32 * 0.125;
        let s = 0.035 * (phi + t * 10.0 * PER).sin() + 0.0;
        let b = 0.1 * (phi * 5.0 * PER + (phi + t * 12.0 * PER).sin()).sin();
        let (sin, cos) = (0.12 * (phi + t * 2.8 * PER).sin()).sin_cos();
        // Rodrigues' rows about (0, 0, 1), the branch in their z.
        let r = Mat4::from_cols(
            Vec4::new(cos, -sin, b * branch_dir.sin(), 0.0),
            Vec4::new(sin, cos, b * branch_dir.cos(), 0.0),
            Vec4::Z,
            Vec4::W,
        );
        let lean = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::new(s * lean_dir.sin(), s * lean_dir.cos(), 1.0, 0.0), Vec4::W);
        // Rows: R × S; as columns (the transposes), Sᵀ Rᵀ.
        lean * r
    })
}

/// `gfx_apply_sway` (`0x369D88`, from `gfx_draw_model`): a swaying instance
/// is drawn through its sway matrix, premultiplied (S × M), only while a
/// cinematic plays (`gfx+0xA4`, the player's view record, set from
/// `fx_set_nis_playing`); in play nothing sways. The frame count is the
/// frames shown (`gfx+0x5A74`, raised by the frame swap `0x382630`): the
/// frames drawn as a console that keeps up draws them, 5 in 6 ticks
/// (`crate::audio::AudioFrame::frames`), counted from the race's making
/// where the game's count from boot (`docs/deviations.md`).
fn sway_plants(ride: Option<Res<crate::ride::Ride>>, frame: Option<Res<crate::audio::AudioFrame>>, mut plants: Query<(&Sways, &mut Transform)>, mut swaying: Local<bool>) {
    let playing = ride.as_ref().is_some_and(|r| r.cine.nis.playing);
    if !playing && !*swaying {
        return;
    }
    *swaying = playing;
    let (axes, axes_inv) = (axes(), axes().inverse());
    let sways = playing.then(|| sway_matrices(frame.as_ref().map_or(0, |f| f.frames()) as f32));
    for (p, mut t) in &mut plants {
        let m = sways.map_or(p.rest, |s| p.rest * s[p.k]);
        *t = Transform::from_matrix(axes * m * axes_inv);
    }
}

/// The scripted instances' and objects' entities by (location, id), kept
/// up to date as they come and go (streaming, the race's making), so that
/// [`apply_scripts`] visits only those a script places.
#[derive(Default)]
struct ScriptIndex {
    built: bool,
    instances: Keyed,
    objects: Keyed,
}

/// Entities by key, and each entity's key.
#[derive(Default)]
struct Keyed {
    by_key: std::collections::HashMap<(u8, u32), Vec<Entity>>,
    key_of: std::collections::HashMap<Entity, (u8, u32)>,
}

impl Keyed {
    fn insert(&mut self, e: Entity, key: (u8, u32)) {
        if let Some(old) = self.key_of.insert(e, key) {
            self.forget(e, old);
        }
        self.by_key.entry(key).or_default().push(e);
    }

    fn remove(&mut self, e: Entity) {
        if let Some(key) = self.key_of.remove(&e) {
            self.forget(e, key);
        }
    }

    fn forget(&mut self, e: Entity, key: (u8, u32)) {
        if let Some(list) = self.by_key.get_mut(&key) {
            list.retain(|&x| x != e);
            if list.is_empty() {
                self.by_key.remove(&key);
            }
        }
    }

    fn get(&self, key: &(u8, u32)) -> &[Entity] {
        self.by_key.get(key).map_or(&[], Vec::as_slice)
    }
}

/// A transform written only when it differs, so what a script holds still
/// isn't marked changed (and propagated anew) every frame.
fn set_matrix(t: &mut Mut<Transform>, m: Mat4) {
    t.set_if_neq(Transform::from_matrix(m));
}

/// The scripts' effects drawn: animated objects by their tracks, instances
/// on their MultiSplineModifiers with their copies. Only the objects and
/// instances something in the scripts places are visited (every branch
/// below leaves the rest as they stand).
#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn apply_scripts(
    mut commands: Commands,
    scripts: Option<Res<WorldScripts>>,
    mut objects: Query<(&ScriptObject, &mut Transform), (Without<ScriptInstance>, Without<ScriptCopy>)>,
    mut instances: Query<(&ScriptInstance, &mut Transform), (Without<ScriptObject>, Without<ScriptCopy>)>,
    mut copies: Query<(&ScriptCopy, &mut Transform), (Without<ScriptObject>, Without<ScriptInstance>)>,
    keys: (Query<(Entity, Ref<ScriptInstance>)>, Query<(Entity, Ref<ScriptObject>)>),
    (mut gone_instances, mut gone_objects): (RemovedComponents<ScriptInstance>, RemovedComponents<ScriptObject>),
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut index: Local<crate::mode::Fresh<ScriptIndex>>,
    mut spawned: Local<crate::mode::Fresh<std::collections::HashSet<(u8, u32)>>>,
    mut held: Local<crate::mode::Fresh<std::collections::HashSet<(u8, u32)>>>,
    mut posed: Local<crate::mode::Fresh<std::collections::HashSet<(u8, u32)>>>,
    mut visit: Local<Vec<(u8, u32)>>,
) {
    // The index: built whole the first time in a race, then kept by what
    // came and went since.
    let index = index.get(&race_epoch);
    let all = !index.built;
    for e in gone_instances.read() {
        index.instances.remove(e);
    }
    for e in gone_objects.read() {
        index.objects.remove(e);
    }
    for (e, i) in keys.0.iter().filter(|(_, i)| all || i.is_added()) {
        index.instances.insert(e, (i.location, i.id));
    }
    for (e, o) in keys.1.iter().filter(|(_, o)| all || o.is_added()) {
        index.objects.insert(e, (o.location, o.id));
    }
    index.built = true;
    let spawned = spawned.get(&race_epoch);
    let held = held.get(&race_epoch);
    let Some(scripts) = scripts else { return };
    let (axes, axes_inv) = (axes(), axes().inverse());
    let posed = posed.get(&race_epoch);
    // The objects an animation posed last frame whose animation is gone
    // (the race's reset, `race_reset`'s `objects_clear`, destroys every
    // AnimObject): drawn at their model's rest again, as with no object
    // (a start gate opened at the last GO closed for the next heat).
    let mut posed_now = std::collections::HashSet::new();
    for (loc, rt) in &scripts.scripts.runtimes {
        posed_now.extend(rt.anims.keys().chain(rt.teeters.keys()).map(|id| (*loc, *id)));
    }
    for key in posed.iter().filter(|k| !posed_now.contains(*k)) {
        for &e in index.objects.get(key) {
            let Ok((o, mut t)) = objects.get_mut(e) else { continue };
            let Some(ob) = scripts.models.get(&o.model).and_then(|m| m.objects.get(o.object)) else { continue };
            let local = ob.matrix.as_ref().map_or(Mat4::IDENTITY, game_matrix);
            set_matrix(&mut t, axes * local * axes_inv);
        }
    }
    *posed = posed_now;
    // The objects an animation poses.
    for (loc, rt) in &scripts.scripts.runtimes {
        for id in rt.anims.keys().chain(rt.teeters.keys()) {
            for &e in index.objects.get(&(*loc, *id)) {
                let Ok((o, mut t)) = objects.get_mut(e) else { continue };
                let Some(time) = rt.anim_time(o.id) else { continue };
                let Some(track) = scripts.models.get(&o.model).and_then(|m| m.objects.get(o.object)).and_then(|ob| ob.track.as_ref()) else { continue };
                set_matrix(&mut t, axes * ssx3_script::world::object_matrix(track, time) * axes_inv);
            }
        }
    }
    // The instances something places, and those held last frame.
    visit.clear();
    visit.extend(held.iter().copied());
    for (loc, rt) in &scripts.scripts.runtimes {
        let ids = rt.rollers.keys().chain(rt.holds.keys()).chain(rt.slide_followers.keys()).chain(rt.followers.keys()).chain(rt.spline_movers.keys()).chain(rt.magnets.keys()).chain(rt.splines_moving.keys());
        visit.extend(ids.map(|id| (*loc, *id)));
    }
    visit.sort_unstable();
    visit.dedup();
    // Instances a crash bag's body or a slide piece placed last frame: once
    // let go (their object destroyed), they're drawn where they were placed.
    let mut held_now = std::collections::HashSet::new();
    for key in visit.iter() {
        let rt = scripts.scripts.runtimes.get(&key.0);
        for &e in index.instances.get(key) {
            let Ok((inst, mut t)) = instances.get_mut(e) else { continue };
            let scaled = |m: &[[f32; 4]; 4]| game_matrix(m) * Mat4::from_scale(Vec3::splat(inst.scale));
            // Knocked (native 15): where its body is.
            if let Some(r) = rt.and_then(|rt| rt.rollers.get(&inst.id)) {
                set_matrix(&mut t, axes * r.matrix() * Mat4::from_scale(Vec3::splat(inst.scale)) * axes_inv);
                held_now.insert(*key);
                continue;
            }
            // Held by a Debounce where its moved object left it
            // (`debounce_wrap`).
            if let Some(m) = rt.and_then(|rt| rt.holds.get(&inst.id)) {
                set_matrix(&mut t, axes * *m * axes_inv);
                held_now.insert(*key);
                continue;
            }
            // Following its slide piece (native 95): the instance's matrix until
            // the piece moves it, then the piece's.
            if let Some(m) = rt.and_then(|rt| rt.slide_followers.get(&inst.id)) {
                set_matrix(&mut t, axes * *m * axes_inv);
                held_now.insert(*key);
                continue;
            }
            if held.contains(key) {
                set_matrix(&mut t, axes * inst.rest * axes_inv);
            }
            let Some(rt) = rt else { continue };
            // Following a moving instance's object (native 18).
            if let Some(m) = rt.follower_matrix(inst.id) {
                set_matrix(&mut t, axes * m * axes_inv);
                continue;
            }
            if let Some(m) = rt.spline_matrix(inst.id) {
                set_matrix(&mut t, axes * scaled(&m) * axes_inv);
                continue;
            }
            // Pulled by a magnet: where it has got to.
            if let Some(m) = rt.magnets.get(&inst.id) {
                let at = axes.transform_point3(m.pos);
                if t.translation != at {
                    t.translation = at;
                }
                continue;
            }
            let Some(list) = rt.copies(inst.id) else { continue };
            if let Some(first) = list.first() {
                set_matrix(&mut t, axes * scaled(first) * axes_inv);
            }
            // The copies, spawned once, drawn as the model's rest pose.
            if spawned.insert((inst.location, inst.id))
                && let Some(pieces) = scripts.built.get(&(inst.location, inst.id))
            {
                for (index, m) in list.iter().enumerate().skip(1) {
                    commands
                        .spawn((Transform::from_matrix(axes * scaled(m) * axes_inv), Visibility::default(), ScriptCopy { location: inst.location, id: inst.id, index, scale: inst.scale, stream: inst.stream }))
                        .with_children(|c| {
                            for (mesh, material, point) in pieces {
                                let mut piece = c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())));
                                if let Some(point) = point {
                                    piece.insert(*point);
                                }
                            }
                        });
                }
            }
        }
    }
    *held = held_now;
    for (c, mut t) in &mut copies {
        let Some(m) = scripts.scripts.runtimes.get(&c.location).and_then(|rt| rt.copies(c.id)).and_then(|l| l.get(c.index).copied()) else { continue };
        set_matrix(&mut t, axes * game_matrix(&m) * Mat4::from_scale(Vec3::splat(c.scale)) * axes_inv);
    }
}

/// The line a MultiSplineModifier draws along its spline (`spline_draw`
/// `0x344EF8`, from `multispline_draw_copies` `0x35AEE0` while its `+0x1C`
/// is set: parameter 10, 1 unless the script passes 0; [`MultiSpline::line`]):
/// the cable cars' cables. Each segment of the spline is a line strip of
/// ten points, t = 0 … 1 (`gfx_draw_cubic` `0x381A50`: VU1's kind-3
/// program evaluates the cubic, PRIM line strip, no texture, ALPHA mode 1
/// (Cs, opaque), Z tested and written), in the parameters' colour taken as
/// (A, R, G, B) × 128 (opaque black by default). It is drawn while the
/// modifier is, from the instance's draw (`wrapper_draw_instance`
/// `0x355D60`: before its own view test, so whenever the instance streams
/// in), each segment whose box is in view (`splineseg_in_view`; Bevy's
/// culling of the whole line here).
///
/// [`MultiSpline::line`]: ssx3_script::world::MultiSpline::line
#[derive(Component)]
struct ScriptCable {
    location: u8,
    id: u32,
    /// The instance's stream bytes (`+0x7D`, `+0x7E`).
    stream: Option<(u8, i16)>,
}

#[allow(clippy::too_many_arguments)]
fn draw_cables(
    mut commands: Commands,
    scripts: Option<Res<WorldScripts>>,
    stream: Option<Res<crate::world::stream::WorldStream>>,
    instances: Query<&ScriptInstance>,
    mut cables: Query<(Entity, &ScriptCable, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::render::cable::CableMaterial>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut spawned: Local<crate::mode::Fresh<std::collections::HashSet<(u8, u32)>>>,
) {
    let spawned = spawned.get(&race_epoch);
    let Some(scripts) = scripts else { return };
    let runtimes = &scripts.scripts.runtimes;
    let line_of = |loc: u8, id: u32| runtimes.get(&loc).and_then(|rt| rt.splines_moving.get(&id).and_then(|m| Some((m.line?, rt.spline(m.spline)?))));
    // Gone with its modifier.
    for (e, c, mut v) in &mut cables {
        if line_of(c.location, c.id).is_none() {
            commands.entity(e).despawn();
            spawned.remove(&(c.location, c.id));
            continue;
        }
        let shown = stream.as_ref().is_none_or(|s| c.stream.is_none_or(|b| s.instance_drawn(b)));
        let want = if shown { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
    for (loc, rt) in runtimes {
        for id in rt.splines_moving.keys() {
            if spawned.contains(&(*loc, *id)) {
                continue;
            }
            let Some((colour, spline)) = line_of(*loc, *id) else { continue };
            // Each segment a strip of its 10 points (`gfx_draw_cubic`).
            let strips: Vec<Vec<[f32; 3]>> = spline.segments.iter().map(|seg| (0..10).map(|k| to_bevy(seg.eval(k as f32 / 9.0)).to_array()).collect()).collect();
            let Some(mesh) = crate::render::cable::strip_mesh(&strips) else { continue };            spawned.insert((*loc, *id));
            // RGBAQ's R, G, B: the parameters' second to fourth × 128, the
            // GS's 8-bit values (0x80 is not full: the frame holds them as given).
            let byte = |x: f32| ((x * 128.0) as i32).clamp(0, 255) as f32 / 255.0;
            let material = crate::render::cable::CableMaterial { colour: Vec4::new(byte(colour[1]), byte(colour[2]), byte(colour[3]), 1.0) };
            commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(materials.add(material)), Transform::IDENTITY, Visibility::default(), ScriptCable { location: *loc, id: *id, stream: instances.iter().find(|i| i.location == *loc && i.id == *id).map(|i| i.stream) }));
        }
    }
}

/// A view along a location's race line: from above the start of the piece
/// farthest from the finish, looking along it. Falls back to the longest spline.
fn follow_view(w: &world::World, track: u8) -> Option<(Vec3, Vec3)> {
    let race = w
        .paths
        .iter()
        .filter(|(t, rid, _)| *t == track && *rid == 0)
        .flat_map(|(_, _, p)| &p.track)
        .max_by(|a, b| a.to_finish.total_cmp(&b.to_finish))
        .map(|p| p.points.iter().map(|&q| to_bevy(q)).collect::<Vec<_>>());
    let points = race.or_else(|| {
        let (_, _, s) = w.splines.iter().filter(|(t, _, _)| *t == track).max_by_key(|(_, _, s)| s.segments.len())?;
        Some(s.segments.iter().map(|seg| to_bevy(seg.eval(0.0))).collect())
    })?;
    let start = *points.first()?;
    let ahead = points.iter().copied().find(|p| p.distance(start) > 40.0).or(points.last().copied())?;
    let dir = (ahead - start).normalize_or(Vec3::NEG_Z);
    Some((start - dir * 25.0 + Vec3::Y * 12.0, ahead))
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    store.config_mut::<RaceGizmos>().0.line.width = 5.0;
    store.config_mut::<DefaultGizmoConfigGroup>().0.line.width = 1.5;
}

/// The race line, the AI lines and the splines, each while its debug
/// switch is on (the overlay's Debug tab, `[debug]`, `--debug`). They had
/// keys (1, 2, 3), but 1 and 3 are L2's and R2's grabs on the keyboard
/// (`crate::ride`): a grab switched the race line.
fn draw_lines(lines: Option<Res<Lines>>, settings: Res<crate::settings::Settings>, mut gizmos: Gizmos, mut race: Gizmos<RaceGizmos>) {
    let Some(lines) = lines else { return };
    let show = settings.debug_view();
    if show.race_line {
        for (colour, points) in &lines.race {
            race.linestrip(points.iter().copied(), *colour);
        }
    }
    for (layer, show) in [(&lines.ai, show.ai_lines), (&lines.splines, show.splines)] {

        if show {
            for (colour, points) in layer {
                gizmos.linestrip(points.iter().copied(), *colour);
            }
        }
    }
}

/// With `--screenshot`, saves frame `--frames` to the given file and exits.
fn screenshot(mut commands: Commands, args: Res<Args>, windows: Query<&Window, With<bevy::window::PrimaryWindow>>, mut frame: Local<u32>) {
    let Some(path) = &args.screenshot else { return };
    *frame += 1;
    if *frame == args.frames {
        // A minimized window has no surface to speak of: the capture comes
        // out 1×1.
        if let Ok(w) = windows.single()
            && w.physical_width().min(w.physical_height()) <= 1
        {
            warn!("screenshot: the window is {}×{} (minimized?); the image will be too", w.physical_width(), w.physical_height());
        }
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()))
            .observe(|_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plants_lean_along_y_by_their_height() {
        // Frame 0, matrix 0: nothing turned or leaning (φ 0, every sine 0).
        let m = sway_matrices(0.0);
        assert!(m[0].abs_diff_eq(Mat4::IDENTITY, 1e-6));
        // Matrix 2 (φ 1/4): a point 1 m up leans along y by 0.035 sin(1/4);
        // one 1 m along y is lifted by the branch, 0.1 sin(sin(1/4)) (its
        // φ × 5 / 600 is tiny), and turned a little about z.
        let p = m[2].transform_point3(Vec3::new(0.0, 0.0, 100.0));
        assert!((p.y - 100.0 * 0.035 * 0.25f32.sin()).abs() < 1e-3, "{p}");
        let q = m[2].transform_point3(Vec3::new(0.0, 100.0, 0.0));
        let b = 0.1 * (0.25 * 5.0 / 600.0 + 0.25f32.sin()).sin();
        assert!((q.z - 100.0 * b).abs() < 1e-3, "{q}");
    }
}

