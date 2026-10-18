//! The game's modes in one app (`docs/code/main.md`, *The modes*): the
//! front end (the FEModule, `crate::ui::frontend`) and the race (the
//! GameModule: the mountain, the riders, the camera, the HUD, the sounds,
//! the scripts…), as a Bevy state.
//!
//! The race is built when [`AppState::Race`] is entered, from the
//! [`RaceSetup`] (`--ride` makes one from the command line; the front
//! end's Continue from what it filled in), and taken down when it is left
//! (`race_leave`, `0x230478`: the GameModule's destroy, then PreFELoad and
//! the FEModule again). The GameModule's load builds the World
//! (`world_new`, `0x3A61D8`, `docs/code/loading.md`) and its destroy frees
//! it, so each race loads the mountain again.
//!
//! Taking the race down needs nothing of each plugin beyond four habits:
//! - its loads run `OnEnter(AppState::Race)`, its frame systems in
//!   [`RaceSystems`] (the fixed loop runs only while racing);
//! - the resources it keeps from race to race are made with
//!   [`RaceApp::init_race_resource`], which puts them back as new on leaving;
//! - a resource it inserts while racing goes in with
//!   [`RaceCommands::insert_race_resource`];
//! - a system's `Local` that holds race state is a [`Fresh`], new each race.
//!
//! What a race spawns is found by difference: every entity that wasn't there
//! when the race was entered (bar the windows, pads, observers and
//! resources) goes when it is left, and every resource it inserted that
//! wasn't there before.

use bevy::app::RunFixedMainLoopSystems;
use bevy::ecs::component::ComponentId;
use bevy::ecs::resource::IsResource;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy::state::state::StateTransitionSystems;
use std::collections::HashSet;

/// The mode the game is in.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    /// Before the first frame: everything Bevy sets up at start-up is in
    /// place before a mode is entered.
    #[default]
    Boot,
    /// The FEModule (`crate::ui::frontend`).
    FrontEnd,
    /// The GameModule: the race, the viewer of the mountain and the
    /// animation viewer.
    Race,
    /// The loading modes between them (`crate::ui::loadscreen`: PreGameLoad and
    /// cGameLoadScreen, PreFELoad and FELoad).
    Loading,
    /// The port's first-run screen (`crate::setup`), before any of the
    /// game's data is there: the game's first mode once it's done.
    Setup,
}

/// The next mode entered (loaded) while the loading screen before it is
/// still the current mode (`main_loop`'s phase 2, till its may-leave says
/// yes): the next mode's systems wait, the loading screen ticks and draws.
#[derive(Resource)]
pub struct ModeHeld;

/// The next mode's load running over frames while the loading screen
/// before it ticks and draws (`main_loop`'s phase 1; inserted with
/// [`ModeHeld`]; the race's load is `crate::world`'s, the front end's
/// `crate::ui::frontend`'s): the calls
/// its stages make on the progress (the game manager's `+0x38`), which the
/// loading screen applies, and whether it is done (the platform's `+0x54`).
#[derive(Resource, Default)]
pub struct ModeLoad {
    pub calls: Vec<ssx3_hud::loading::Ease>,
    pub done: bool,
    /// The load's stage (the front end's, `crate::ui::frontend`).
    pub stage: u8,
}

/// The race left (`race_leave`, `0x230478`: PreFELoad or PreGameLoad the
/// next mode) while it is still the current mode: `main_loop`'s switch
/// loads the next (a pass), sees it done (a pass), then asks the
/// GameModule's may-leave each pass (`gamemodule_may_leave`, `0x230E88`:
/// the mode base's fade back at 0.2, twelve ticks;
/// [`crate::audio::AudioFrame::may_leave`]) before the swap. The race ticks
/// and draws meanwhile, under its fade ([`ModeFade`]).
#[derive(Resource)]
pub struct RaceLeave {
    /// The loading modes to enter (`crate::ui::loadscreen`).
    next: fn() -> crate::ui::loadscreen::Loading,
    passes: u32,
}

impl RaceLeave {
    /// `race_leave`'s next mode asked for; a second ask while one is
    /// pending changes only the mode (`game_set_next_mode` stores it, the
    /// switch's phase going on).
    pub fn ask(commands: &mut Commands, next: fn() -> crate::ui::loadscreen::Loading) {
        commands.queue(move |world: &mut World| match world.get_resource_mut::<RaceLeave>() {
            Some(mut l) => l.next = next,
            None => world.insert_resource(RaceLeave { next, passes: 0 }),
        });
    }
}

/// A pass of `main_loop`'s switch while the race is left (after the
/// frame's ticks, so before the next pass's).
fn race_leave_pass(mut commands: Commands, leave: Option<ResMut<RaceLeave>>, frame: Option<ResMut<crate::audio::AudioFrame>>, mut next: ResMut<NextState<AppState>>) {
    let (Some(mut leave), Some(mut frame)) = (leave, frame) else { return };
    leave.passes += 1;
    if leave.passes > 2 && frame.may_leave() {
        debug!("the race may leave: {} passes", leave.passes);
        commands.insert_resource((leave.next)());
        commands.remove_resource::<RaceLeave>();
        next.set(AppState::Loading);
    }
}

/// The mode base's fade as the current mode draws it (`mode_fade_draw`,
/// `0x231D50`: a black quad over the screen at alpha min(timer × 5, 1), on
/// layer 31, the last drawn; the race's draw, the FEModule's,
/// cGameLoadScreen's, FELoad's and StartScreen's): written by the mode
/// each frame it draws, 0 by the plain modes.
#[derive(Resource, Default)]
pub struct ModeFade(pub f32);

/// The fade's quad: the UI's node over every camera.
#[derive(Component)]
struct ModeFadeQuad;

fn spawn_mode_fade(mut commands: Commands) {
    commands.spawn((
        ModeFadeQuad,
        Node { width: Val::Percent(100.0), height: Val::Percent(100.0), position_type: PositionType::Absolute, ..default() },
        BackgroundColor(Color::NONE),
        GlobalZIndex(i32::MAX),
    ));
}

fn draw_mode_fade(fade: Res<ModeFade>, mut quads: Query<&mut BackgroundColor, With<ModeFadeQuad>>) {
    let colour = Color::srgba(0.0, 0.0, 0.0, fade.0);
    for mut c in &mut quads {
        if c.0 != colour {
            c.0 = colour;
        }
    }
}

/// The race's draw (`0x22AFF8`) under its mode base's fade.
fn race_fade(frame: Option<Res<crate::audio::AudioFrame>>, mut fade: ResMut<ModeFade>) {
    fade.0 = frame.map_or(0.0, |f| f.fade());
}

/// The race's frame systems, which run only in [`AppState::Race`].
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RaceSystems;


/// What a race is built from: the course, the player's character and the
/// race setup it reads (NewRace and NewPlayer's live copies, `0x52FFB0` and
/// `0x535520`, with the rules at `0x5302B8`: `ssx3_hud::frontend::Setup`).
/// The front end commits its setup before the race is entered; a race
/// started from the command line is given one as the front end would
/// commit it (`--event`, `--event-type`, `--circuit`, `--players`,
/// `--rider`, `--rider2`, `--rules`), so the race reads the same setup
/// either way and nothing of the command line past it.
#[derive(Resource, Clone, Debug, Default)]
pub struct RaceSetup {
    /// The location raced (`--ride`); none for the viewer of the mountain.
    pub location: Option<u8>,
    /// The player's rider, or the viewer's (a file-name prefix: `--rider`).
    pub rider: Option<String>,
    /// The race setup (always one: a command line's when the race isn't
    /// the front end's).
    pub frontend: Option<ssx3_hud::frontend::Setup>,
    /// A bare `--ride` (no `--event`): the viewer's race, which runs no
    /// event (the fixed five seated) whatever the setup's event says.
    pub viewer: bool,
    /// Player 2's rider when the command line names one outside the ten
    /// (`--rider2`).
    pub rider2: Option<String>,
    /// Arrived by World Circuit's transport (the port's stand-in for the
    /// streamed event: `ssx3_hud::flow::Flow::arrive`), placed as state 15
    /// places the player.
    pub arrive: bool,
    /// The game's `rand` as the front end left it (none: the boot state).
    pub rand: Option<ssx3_rider::rand::Rand>,
}

impl RaceSetup {
    /// The setup of the command line (`--ride`, `--rider`; `--event`'s
    /// course when `--ride` names none), with its NewRace committed as
    /// the front end's would be ([`RaceSetup::command_line`]).
    pub fn from_args(args: &crate::Args) -> RaceSetup {
        let location = args.ride.or_else(|| {
            let code = ssx3_hud::eventselect::EVENTS.get(usize::from(args.event?))?.1;
            let sdb = std::path::Path::new(&args.world).with_extension("sdb");
            let names = ssx3_formats::data::read(&sdb).ok().and_then(|d| ssx3_formats::world::sdb::location_names(&d).ok())?;
            names.iter().position(|n| n.eq_ignore_ascii_case(code)).map(|k| k as u8)
        });
        let character = |r: Option<&str>| r.and_then(|r| crate::ui::frontend::RIDERS.iter().position(|&x| x == r)).map(|k| k as u8);
        let rider2 = args.rider2.clone().filter(|r| character(Some(r)).is_none());
        RaceSetup {
            location,
            rider: args.rider.clone(),
            frontend: Some(RaceSetup::command_line(args, character(args.rider.as_deref()).unwrap_or(4), character(Some(args.rider2.as_deref().unwrap_or(crate::views::RIDER2))).unwrap_or(3))),
            viewer: args.event.is_none(),
            rider2,
            arrive: false,
            rand: None,
        }
    }

    /// NewRace and NewPlayer as the command line sets them: the mode
    /// (Multiplayer with `--players 2`, World Circuit with `--circuit`, else
    /// Quick Play), the event, its type (`--event-type`, else
    /// `newrace_type_of_event`) and kind (the transport map's entry for the
    /// event and type, which gives the peak challenges' 5 and 6 that
    /// `0x1458C8` leaves 0; else `0x1458C8`'s), the two players'
    /// characters and the rules.
    fn command_line(args: &crate::Args, you: u8, second: u8) -> ssx3_hud::frontend::Setup {
        let mode = if args.players == 2 { 2 } else { u8::from(!args.circuit) };
        let (event, kind, event_type) = match args.event {
            Some(event) => {
                let ty = args.event_type.unwrap_or_else(|| ssx3_hud::overlay::event_type_of_event(u32::from(event)));
                let entry = ssx3_hud::eventselect::RACE.iter().flatten().chain(ssx3_hud::eventselect::FREESTYLE.iter().flatten()).find(|e| e.event == event && e.event_type == ty);
                let kind = entry.map_or_else(|| ssx3_hud::overlay::kind_of_event_type(u32::from(ty)), |e| e.kind);
                (event, kind, ty)
            }
            None => (0, 0, 0),
        };
        let r = args.rules;
        let rules = ssx3_hud::frontend::Rules { flags: r.flags, race: r.race, head_start: r.head_start, second: r.second, hole: r.hole, ahead: r.ahead };
        ssx3_hud::frontend::Setup { mode, characters: [you, second], event, kind, event_type, rules, ..Default::default() }
    }

    /// The setup read (NewRace's live copy); a fresh one's for a setup
    /// made without (none in the port's ways in).
    fn newrace(&self) -> std::borrow::Cow<'_, ssx3_hud::frontend::Setup> {
        match &self.frontend {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(ssx3_hud::frontend::Setup { mode: 1, ..Default::default() }),
        }
    }

    /// The event raced: its index in the events table, its kind and its
    /// type (NewRace's `+0x40`, `+0x48`, `+0x4A`); none for the viewer's
    /// race.
    pub fn event(&self) -> Option<(u8, u8, u8)> {
        let s = self.newrace();
        (!self.viewer).then_some((s.event, s.kind, s.event_type))
    }

    /// The set-up's mode (`0x535611`).
    pub fn mode(&self) -> u8 {
        self.newrace().mode
    }

    /// The human players: two in Multiplayer (mode 2, `crate::views`).
    pub fn players(&self) -> usize {
        if self.mode() == 2 { 2 } else { 1 }
    }

    /// Player 2's rider: the setup's second character (or `--rider2`'s
    /// rider outside the ten).
    pub fn rider2(&self) -> String {
        self.rider2.clone().unwrap_or_else(|| crate::ui::frontend::RIDERS[usize::from(self.newrace().characters[1]).min(9)].to_string())
    }

    /// The race's rules (`0x5302B8`–`0x5302D4`).
    pub fn rules(&self) -> ssx3_rider::rules::Rules {
        let r = self.newrace().rules;
        ssx3_rider::rules::Rules { flags: r.flags, race: r.race, head_start: r.head_start, second: r.second, hole: r.hole, ahead: r.ahead }
    }
}


/// Counts the races entered (the first is 1).
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaceEpoch(pub u32);

/// A system's `Local` that a race starts afresh: `get` gives the value,
/// made new (`T::default()`) the first time in each race.
#[derive(Default)]
pub struct Fresh<T> {
    epoch: u32,
    value: T,
}

impl<T: Default> Fresh<T> {
    pub fn get(&mut self, epoch: &RaceEpoch) -> &mut T {
        if self.epoch != epoch.0 {
            self.epoch = epoch.0;
            self.value = T::default();
        }
        &mut self.value
    }
}

/// The resources a race inserts (RaceCommands::insert_race_resource),
/// which its leave removes. Bevy makes resources of its own as it runs
/// (AssetChanges), so only these are taken down.
#[derive(Resource, Default)]
struct Owned(HashSet<ComponentId>);

pub trait RaceCommands {
    /// insert_resource for a resource the race owns: removed when the
    /// race is left.
    fn insert_race_resource<R: Resource>(&mut self, resource: R);
}

impl RaceCommands for Commands<'_, '_> {
    fn insert_race_resource<R: Resource>(&mut self, resource: R) {
        self.queue(move |world: &mut World| {
            world.insert_resource(resource);
            if let Some(id) = world.component_id::<R>() {
                world.get_resource_or_init::<Owned>().0.insert(id);
            }
        });
    }
}

pub trait RaceApp {
    /// A resource made at build and kept from race to race, made new as
    /// each race is left.
    fn init_race_resource<R: Resource + FromWorld>(&mut self) -> &mut Self;
}

impl RaceApp for App {
    fn init_race_resource<R: Resource + FromWorld>(&mut self) -> &mut Self {
        self.init_resource::<R>().add_systems(OnExit(AppState::Race), |world: &mut World| {
            world.remove_resource::<R>();
            world.init_resource::<R>();
        })
    }
}

/// What there was as the race was entered.
#[derive(Resource, Default)]
struct Entered {
    entities: Option<HashSet<Entity>>,
    resources: HashSet<ComponentId>,
}

pub struct ModePlugin;

impl Plugin for ModePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>().init_resource::<RaceEpoch>().init_resource::<Entered>();
        for schedule in [First.intern(), PreUpdate.intern(), Update.intern(), PostUpdate.intern(), Last.intern(), RunFixedMainLoop.intern()] {
            app.configure_sets(schedule, RaceSystems.run_if(in_state(AppState::Race)).run_if(not(resource_exists::<ModeHeld>)));
        }
        // The fixed loop is the race's tick: nothing ticks, and no time
        // gathers for it, outside a race (or while its load screen is still
        // up).
        app.configure_sets(RunFixedMainLoop, RunFixedMainLoopSystems::FixedMainLoop.run_if(in_state(AppState::Race)).run_if(not(resource_exists::<ModeHeld>)))
            .add_systems(Startup, first_mode)
            .add_systems(StateTransition, enter_race.after(StateTransitionSystems::ExitSchedules).before(StateTransitionSystems::EnterSchedules))
            .add_systems(OnExit(AppState::Race), leave_race)
            .init_resource::<ModeFade>()
            .add_systems(Startup, spawn_mode_fade)
            .add_systems(Update, (race_leave_pass, race_fade).in_set(RaceSystems))
            .add_systems(PostUpdate, draw_mode_fade);
    }
}

/// The first mode: with `--frontend` the boot's loading modes and card
/// check (`crate::ui::loadscreen`, `Loading::boot`) then the front end (straight
/// to it, the card loaded at once, with `SSX3_MOVIES=0`, a tool's start:
/// `docs/deviations.md`, *Tools only*), else the race.
pub(crate) fn first_mode(args: Res<crate::Args>, mut commands: Commands, mut next: ResMut<NextState<AppState>>, mut career: ResMut<crate::save::Career>) {
    if args.setup.is_some() {
        next.set(AppState::Setup);
        return;
    }
    if args.frontend && std::env::var("SSX3_MOVIES").ok().is_none_or(|v| v != "0") {
        commands.insert_resource(RaceSetup::from_args(&args));
        commands.insert_resource(crate::ui::loadscreen::Loading::boot());
        next.set(AppState::Loading);
        return;
    }
    career.startup_load();
    if crate::game_replay::watch_from_args(&args, &mut commands) {
        next.set(AppState::Race);
        return;
    }
    commands.insert_resource(RaceSetup::from_args(&args));
    next.set(if args.frontend { AppState::FrontEnd } else { AppState::Race });
}

/// Before the race's loads run: what there is now, which the race's leave
/// keeps; the race counted; the 3D view's clear colour.
fn enter_race(world: &mut World) {
    if *world.resource::<State<AppState>>().get() != AppState::Race || world.resource::<Entered>().entities.is_some() {
        return;
    }
    let entities = world.iter_entities().map(|e| e.id()).collect();
    let resources = world.iter_resources().map(|(info, _)| info.id()).collect();
    *world.resource_mut::<Entered>() = Entered { entities: Some(entities), resources };
    world.resource_mut::<RaceEpoch>().0 += 1;
    world.insert_resource(ClearColor(Color::srgb(0.55, 0.7, 0.9)));
}

/// The race taken down: every entity and resource it made, and the time
/// it may have frozen or slowed (`crate::ui::inspect`) running again.
pub(crate) fn leave_race(world: &mut World) {
    let Some(kept) = world.resource_mut::<Entered>().entities.take() else { return };
    let kept_resources = std::mem::take(&mut world.resource_mut::<Entered>().resources);
    let doomed: Vec<Entity> = world
        .iter_entities()
        .filter(|e| {
            !kept.contains(&e.id())
                && !e.contains::<IsResource>()
                && !e.contains::<Window>()
                && !e.contains::<bevy::window::Monitor>()
                && !e.contains::<Gamepad>()
                // A gamepad's entity outlives its connection: the Pro
                // Controller's (`crate::procon`) and gilrs's hidden copy of it.
                && !e.contains::<crate::procon::ProPad>()
                && !e.contains::<crate::procon::HiddenPad>()
                && !e.contains::<bevy::ecs::observer::Observer>()
                && !e.contains::<bevy::ecs::system::SystemIdMarker>()
        })
        .map(|e| e.id())
        .collect();
    let entities = doomed.len();
    for e in doomed {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    let owned = world.get_resource_mut::<Owned>().map(|mut o| std::mem::take(&mut o.0)).unwrap_or_default();
    let resources: Vec<ComponentId> = owned.into_iter().filter(|id| !kept_resources.contains(id)).collect();
    for &id in &resources {
        world.remove_resource_by_id(id);
    }
    let mut time = world.resource_mut::<Time<Virtual>>();
    time.unpause();
    time.set_relative_speed(1.0);
    info!("the race left: {entities} entities, {} resources", resources.len());
}
