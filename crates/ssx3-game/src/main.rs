//! SSX 3 in Bevy (PLAN.md §4): a viewer of the mountain (terrain, models, race
//! lines, riders) and, with `--ride`, a board to ride down a course.
//!
//! ```text
//! ssx3-game [--iso <SSX 3.iso>] [--world <bam.ssb>] [--tracks 6,8]
//!           [--follow <track>] [--at x,y,z] [--look x,y,z] [--screenshot out.png] [--frames 60]
//!           [--plain] [--no-models] [--rider arielle] [--clip 0] [--bones] [--off env,fog] [--far 300]
//!           [--ride <location>] [--event <code>] [--auto] [--ride-log out.csv] [--no-pad] [--background-input] [--background]
//!           [--anim <rider>] [--ride <location> --trace <trace.csv> [--trace-at <tick>] [--trace-free] [--size K=SIZE]]
//!           [--mod <name,…>] [--mod list] [--save <card file> [--watch <replay 0-3>] | --no-save] [--frontend [--ride <location>]]
//!           [--rules super-ai,unlimited-boost,head-start=5,…] [--players 2 [--rider2 mac]]
//!           [--settings <file> | --no-settings] [--window windowed|borderless|fullscreen]
//!           [--window-size 1600x900] [--vsync on|off] [--fps-cap N|none]
//!           [--render-scale 1.0|authentic] [--authentic-rate on|off] [--motion smooth|tick]
//!           [--overlay display|mods|online|game|debug|overlay] [--debug race-line,splines,…|all]
//!           [--data <install folder>] [--data-dir <folder the first-run screen installs in>]
//!           [--update-url <latest.json's url>]
//!           [--online <room> | --online-host <room>] [--online-server ws://…] [--online-name <name>] [--online-id <hex>]
//!           [--online-stun stun:…[,…]|none] [--online-turn turn:…[,…]] [--online-turn-user <user>] [--online-turn-password <pw>]
//!           [--online-serve <port>|<address:port>] [--online-bumping on|off]
//! ```
//! Coordinates for `--at`/`--look` are Bevy metres (Y up). Controls: hold the
//! right mouse button to look, WASD to move, Q/E down/up, Shift ×10, Ctrl ×0.1,
//! `-`/`=` halve and double the far plane (`--far`, metres: by default the
//! game's 300 m for a course's view, the whole mountain for the overview);
//! with a rider, Left/Right step through animation clips (`,`/`.` when riding),
//! Space pauses (P when riding). Riding controls are in `ride.rs`;
//! a race shows the game's HUD (`hud.rs`). The port's debug drawings and
//! readouts (the race line, the AI lines, the splines, the bones, the
//! viewer's readouts, the frame time: `debug.rs`) are off unless the
//! settings overlay's Debug tab, the file's `[debug]` or `--debug` turns
//! them on; B switches the bones and H the readouts (`--bones` is
//! `--debug bones`);
//! F1 (or L3 + Select on a pad) opens the settings overlay (`ui/overlay/`,
//! `docs/settings.md`); Shift+F1 lists the drawing passes, F2–F12 and
//! Shift+F2–F6 switch them off and on, and `--off` starts with those it
//! names off (`passes.rs`);
//! G freezes the game and turns on an inspection camera that orbits and
//! follows a rider (N steps a tick, U slows the game, Y the camera on and
//! off: `inspect.rs`);
//! `--auto` starts with the autopilot on (T switches it off and on, but only
//! with `--auto` or a debug drawing on: never in a plain player's run), `--ride-log` writes one CSV row per step,
//! `--no-pad` ignores gamepads. The keyboard, mouse and pads are ignored
//! while the window isn't focused (two games on one machine each take only
//! their own window's input); `--background-input` reads them anyway.
//! `--background` (or `SSX3_BACKGROUND=1`, and every `--screenshot` run)
//! runs with its window hidden and unfocused (it still renders;
//! `SSX3_SHOW=1` shows it, behind every other window).
//! Scripted inputs (`SSX3_UI_KEYS`, `SSX3_ONLINE_KEYS`, `--auto`) aren't
//! affected. `--anim <rider>` opens the animation viewer
//! (`anim_viewer.rs`) without loading the mountain. `--trace` with `--ride`
//! replays a trace of the game through the port, the game's riders drawn
//! beside the port's, with a timeline of where they part (`trace_view.rs`).
//! `--frontend` starts at the title instead (`frontend.rs`), and its race is
//! entered in the same app; leaving a race goes to the front end (`mode.rs`).
//! `--screenshot` saves frame `--frames` and exits. `--mod` switches on
//! mods, changes that knowingly differ from the game (`docs/mods.md`,
//! `mods.rs`; `--mod list` lists them): none by default, and none that
//! changes what a tick does with `--trace`. The memory card is a file
//! (`save.rs`), always inserted: the player's card in the config folder
//! (`%APPDATA%\ssx3-port\memcard.ssx3card`) unless `--save` names another;
//! `--no-save` runs without one, and so do `--trace`, `--screenshot` and
//! `--frames` runs unless `--save` is given. `--rules` sets the race's rules for
//! `--ride` as the front end's rules screen does (`ssx3_rider::rules`).
//! `--event ABA1` races that event (Quick Play), on its course unless
//! `--ride` names a location: a trick event (slope style `ASS1`, big air
//! `ABA1`, half pipe `BHP1`…; `ssx3_race::event`) with its time limit, its
//! AI's drawn scores, slope style's AI rider and its screens. `--circuit`
//! races it as World Circuit does: a race in three heats (the qualifier,
//! the semi-final and the final, `ssx3_race::event::RaceEvent`), its medal
//! and prize money into the career (`save.rs`); a trick event in World
//! Circuit's heats, its medal and prize too; a free ride event (`--circuit --event ABC1`, Happiness)
//! as World Circuit's free ride, whose pause menu's Transport, start
//! volumes and Go To Map lead into the events and back. `--event-type 4`
//! takes that type for the event (its kind by the type, `0x1458C8`) as the
//! transport map's challenge entries do: `--circuit --event ABC1
//! --event-type 4` is Happiness's rival time challenge against Happiness's
//! rival (`docs/code/challenges.md`). `--players 2` races
//! Multiplayer's race: two players and four AI riders, the screen split down
//! the middle from the countdown to the finish (`views.rs`); player 2 rides
//! `--rider2` on port 1 (a second gamepad, or the only one; the keyboard is
//! port 0's, `ride::device_port`), and `--auto` drives both. `--online <room>` (`--online-host
//! <room>` to host it) switches on the `online` mod and joins a lobby
//! through the signalling server `--online-server` names (by default
//! one on this machine): the others' riders drawn as ghosts, the host's
//! score events started together (`docs/online.md`, `mods/online.rs`).
//!
//! The settings file (`docs/settings.md`, `settings.rs`), in the user's
//! config folder (`%APPDATA%\ssx3-port\settings.toml`) unless `--settings`
//! names another, holds the display settings (`display.rs`) and mods to
//! switch on, which join `--mod`'s. `--no-settings` ignores it, and so do
//! `--trace`, `--screenshot` and `--frames` runs unless `--settings` is
//! given, so what agents render stays reproducible. The display flags
//! (`--window`, `--window-size`, `--vsync`, `--fps-cap`, `--render-scale`,
//! `--authentic-rate`, `--motion smooth|tick`) override the file's for the
//! run; the logic ticks at 60 Hz whatever the cap. A `--trace`,
//! `--screenshot` or `--frames` run draws with `--motion tick` unless
//! `--motion` or `--settings` says otherwise. The settings overlay (F1, or L3 + Select;
//! `ui/overlay/`) edits and saves the file in the game; a `--trace`,
//! `--screenshot` or `--frames` run never opens it unless `--overlay <tab>`
//! (open from the start on that tab) or `SSX3_OVERLAY_KEYS` asks.
//!
//! Updates (`update.rs`, `docs/updates.md`): a run with a settings file,
//! not a reproducible one nor a `--background` one (unless `--update-url`
//! names a feed), asks once whether it may look for a newer version at
//! its start, then does if allowed.

mod audio;
mod challenge;
mod display;
mod editor;
mod fx;
mod game_replay;
mod mode;
mod mods;
mod nis;
mod procon;
mod rand_clock;
mod render;
mod ride;
mod rider;
mod save;
mod settings;
mod setup;
mod smooth;
mod trace_view;
mod ui;
mod update;
mod views;
mod window_icon;
mod world;

use bevy::image::{ImageAddressMode, ImageSamplerDescriptor};
use bevy::prelude::*;

const DEFAULT_WORLD: &str = "extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb";

#[derive(Resource, Clone, Debug)]
pub struct Args {
    pub world: String,
    pub tracks: Option<Vec<u8>>,
    pub at: Option<Vec3>,
    pub look: Option<Vec3>,
    pub screenshot: Option<String>,
    /// Untextured grey terrain, for checking geometry.
    pub plain: bool,
    /// The passes `--off` switches off at the start (`passes.rs`).
    pub off: u32,
    /// The free camera's far plane (metres; `--far`, `flycam.rs`).
    pub far: Option<f32>,
    /// Start the camera on the longest spline of this location.
    pub follow: Option<u8>,
    /// Terrain only: skip models and instances.
    pub no_models: bool,
    /// Place this rider (file-name prefix: arielle, zoe, mac, …) at the follow view.
    pub rider: Option<String>,
    /// The animation clip to start with (default 0, or a riding pose with `--ride`).
    pub clip: Option<usize>,
    /// `--bones`: the bones on (`debug.rs`) and, in the viewer, a front
    /// view of the rider for checking poses.
    pub bones: bool,
    /// The animation viewer starts with the clips mirrored.
    pub mirror: bool,
    /// Ride this location's race line.
    pub ride: Option<u8>,
    /// Start riding with the autopilot on.
    pub auto: bool,
    /// Write the ride to this CSV, one row per step.
    pub ride_log: Option<String>,
    /// Ignore gamepads when riding.
    pub no_pad: bool,
    /// Open the window without taking the focus (`--background`).
    pub background: bool,
    /// Read the keyboard, mouse and pads while the window isn't focused
    /// (otherwise hidden then, `ui::overlay::gate`).
    pub background_input: bool,
    /// Open the animation viewer with this rider instead of the mountain.
    pub anim: Option<String>,
    /// The frame `--screenshot` captures.
    pub frames: u32,
    /// With `--ride`, replay this trace (`ssx3-probe trace`) instead of
    /// racing: the game's riders beside the port's, and a timeline of where
    /// they part (`crate::trace_view`).
    pub trace: Option<String>,
    /// The trace's tick the view starts at.
    pub trace_at: Option<u32>,
    /// The replay doesn't take the game's state where the port parts.
    pub trace_free: bool,
    /// Model sizes a trace doesn't hold (`--size K=SIZE`: racer K in an
    /// outfit), as `ride-trace` takes them.
    pub sizes: Vec<(usize, f32)>,
    /// The mods on (`--mod`): none, the game's behaviour, by default.
    pub mods: mods::ModSet,
    /// The mods' options (`docs/mods.md`, *Options*), the settings file's.
    pub mod_options: ssx3_mods::Options,
    /// `--mod list`: print the mods there are and exit.
    pub list_mods: bool,
    /// The memory card's file (`save.rs`, `card_path`): `--save <file>`,
    /// else the player's card in the config folder; `None` with
    /// `--no-save` and in a reproducible run without `--save`.
    pub save: Option<String>,
    /// `--watch <n>`: watch the card's replay file `n` (0–3), as the
    /// options' load replay does (`game_replay.rs`).
    pub watch: Option<usize>,
    /// `--rules <rule,…>`: the race's rules for `--ride`
    /// (`ssx3_rider::rules::Rules::parse`); the front end's race has its own.
    pub rules: ssx3_rider::rules::Rules,
    /// `--frontend`: the front end from the title (`frontend.rs`); Quick
    /// Play's race goes to the event chosen's course (`--ride`'s, else 8,
    /// when the stream index has none of that name).
    pub frontend: bool,
    /// `--event <code>`: the event raced (its code in the events table,
    /// `ABA1`): its type and kind as the back end gives them
    /// (`newrace_type_of_event`), on its course unless `--ride` names one.
    pub event: Option<u8>,
    /// `--event-type <n>`: the event's type in place of
    /// `newrace_type_of_event`'s (a challenge's: 4 the rival time challenge).
    pub event_type: Option<u8>,
    /// `--circuit`: `--event` raced as World Circuit's (the set-up's mode
    /// 0): a race in its three heats, its medal and prize into the career.
    pub circuit: bool,
    /// `--players 2`: Multiplayer's race, two players on one screen split
    /// down the middle (`views.rs`, `docs/code/multiplayer.md`); player 2
    /// rides `--rider2` (Mac unless given) on the second pad.
    pub players: usize,
    pub rider2: Option<String>,
    /// `--overlay <tab>`: the settings overlay open from the start on that
    /// tab (`overlay.rs`), for pictures of it.
    pub overlay: Option<ui::overlay::Tab>,
    /// Whether F1 and L3 + Select open the overlay: not in a `--trace`,
    /// `--screenshot` or `--frames` run unless `--overlay` or
    /// `SSX3_OVERLAY_KEYS` asks for it.
    pub overlay_keys: bool,
    /// No game data yet: the first-run screen comes first (`setup.rs`).
    pub setup: Option<setup::Setup>,
    /// `--edit <file>`: the map editor (`editor/`) on this file of the
    /// `map-edit` mod's edits, the mod on with it.
    pub edit: Option<String>,
    /// `--update-url`: the feed the updater reads (over the settings').
    pub update_url: Option<String>,
    /// The updater may run (`update.rs`): a player's run, with a settings
    /// file; never a reproducible or a `--background` one (unless
    /// `--update-url` names a feed).
    pub updates: bool,
}

/// A rider named as its file names it: one of the ten characters by its
/// shown name (`allegra`, `griff`, `nate`, `viggo`, any case) as its file
/// prefix (`arielle`, `grommet`, `rocco`, `deiter`); any other name as given.
pub fn rider_file_name(name: &str) -> String {
    match ssx3_rider::board::character(name) {
        Some(c) if !name.contains('@') => ui::frontend::RIDERS[c].to_string(),
        _ => name.to_string(),
    }
}

fn parse_args() -> Result<(Args, settings::Settings), String> {
    let mut args = Args { world: DEFAULT_WORLD.into(), tracks: None, at: None, look: None, screenshot: None, plain: false, off: 0, far: None, follow: None, no_models: false, rider: None, clip: None, bones: false, mirror: false, ride: None, auto: false, ride_log: None, no_pad: false, background_input: false, background: false, anim: None, frames: 60, trace: None, trace_at: None, trace_free: false, sizes: Vec::new(), mods: mods::ModSet::default(), mod_options: ssx3_mods::Options::default(), list_mods: false, save: None, watch: None, rules: ssx3_rider::rules::Rules::default(), frontend: false, event: None, event_type: None, circuit: false, players: 1, rider2: None, overlay: None, overlay_keys: true, setup: None, edit: None, update_url: None, updates: false };
    let vec3 = |s: &str| -> Result<Vec3, String> {
        let v: Vec<f32> = s.split(',').map(|x| x.trim().parse::<f32>()).collect::<Result<_, _>>().map_err(|e| format!("{s}: {e}"))?;
        match v[..] {
            [x, y, z] => Ok(Vec3::new(x, y, z)),
            _ => Err(format!("{s}: expected x,y,z")),
        }
    };
    let (mut named_settings, mut no_settings, mut frames_given) = (None, false, false);
    let (mut iso, mut world_given) = (None, false);
    let (mut data_flag, mut data_dir) = (None, None);
    // `--no-save`: a run without a memory card (`save.rs`, `card_path`).
    let mut no_save = false;
    let mut overrides = display::Overrides::default();
    // `--debug`'s and `--bones`'s drawings, on for the run (`debug.rs`).
    let mut debug_flags = ui::debug::DebugView::default();
    // `--online…`'s options for the `online` mod (which they switch on).
    let mut online: Vec<(&str, String)> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--no-settings" => {
                no_settings = true;
                continue;
            }
            "--no-save" => {
                no_save = true;
                continue;
            }
            "--plain" => {
                args.plain = true;
                continue;
            }
            "--no-models" => {
                args.no_models = true;
                continue;
            }
            "--bones" => {
                (args.bones, debug_flags.bones) = (true, true);
                continue;
            }
            "--mirror" => {
                args.mirror = true;
                continue;
            }
            "--auto" => {
                args.auto = true;
                continue;
            }
            "--no-pad" => {
                args.no_pad = true;
                continue;
            }
            "--background-input" => {
                args.background_input = true;
                continue;
            }
            "--background" => {
                args.background = true;
                continue;
            }
            "--trace-free" => {
                args.trace_free = true;
                continue;
            }
            "--frontend" => {
                args.frontend = true;
                continue;
            }
            "--circuit" => {
                args.circuit = true;
                continue;
            }
            _ => {}
        }
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--world" => {
                args.world = value;
                world_given = true;
            }
            "--iso" => iso = Some(std::path::PathBuf::from(value)),
            "--data" => data_flag = Some(std::path::PathBuf::from(value)),
            "--data-dir" => data_dir = Some(std::path::PathBuf::from(value)),
            "--tracks" => {
                args.tracks = Some(value.split(',').map(|t| t.trim().parse()).collect::<Result<_, _>>().map_err(|e| format!("--tracks: {e}"))?)
            }
            "--at" => args.at = Some(vec3(&value)?),
            "--look" => args.look = Some(vec3(&value)?),
            "--screenshot" => args.screenshot = Some(value),
            "--rider" => args.rider = Some(rider_file_name(&value)),
            "--rider2" => args.rider2 = Some(rider_file_name(&value)),
            "--players" => {
                args.players = value.parse().map_err(|e| format!("--players: {e}"))?;
                if !(1..=2).contains(&args.players) {
                    return Err("--players: 1 or 2".into());
                }
            }
            "--clip" => args.clip = Some(value.parse().map_err(|e| format!("--clip: {e}"))?),
            "--follow" => args.follow = Some(value.parse().map_err(|e| format!("--follow: {e}"))?),
            "--ride" => args.ride = Some(value.parse().map_err(|e| format!("--ride: {e}"))?),
            "--ride-log" => args.ride_log = Some(value),
            "--anim" => args.anim = Some(value),
            "--edit" => args.edit = Some(value),
            "--update-url" => args.update_url = Some(value),
            "--off" => args.off = render::passes::Passes::parse(&value)?,
            "--far" => args.far = Some(value.parse().map_err(|e| format!("--far: {e}"))?),
            "--frames" => {
                args.frames = value.parse().map_err(|e| format!("--frames: {e}"))?;
                frames_given = true;
            }
            "--settings" => named_settings = Some(std::path::PathBuf::from(value)),
            f if display::Overrides::FLAGS.contains(&f) => overrides.flag(f, &value)?,
            "--trace" => args.trace = Some(value),
            "--save" => args.save = Some(value),
            "--watch" => args.watch = Some(value.parse().map_err(|e| format!("--watch: {e}"))?),
            "--event" => {
                let k = ssx3_hud::eventselect::EVENTS.iter().position(|e| e.1.eq_ignore_ascii_case(&value)).ok_or_else(|| format!("--event: no event {value}"))?;
                args.event = Some(k as u8);
            }
            "--event-type" => args.event_type = Some(value.parse().map_err(|e| format!("--event-type: {e}"))?),
            "--rules" => args.rules = ssx3_rider::rules::Rules::parse(&value).map_err(|e| format!("--rules: {e}"))?,
            "--trace-at" => args.trace_at = Some(value.parse().map_err(|e| format!("--trace-at: {e}"))?),
            "--size" => {
                let (k, v) = value.split_once('=').ok_or("--size: expected K=SIZE")?;
                args.sizes.push((k.parse().map_err(|e| format!("--size: {e}"))?, v.parse().map_err(|e| format!("--size: {e}"))?));
            }
            "--overlay" => args.overlay = Some(ui::overlay::Tab::from_name(&value).ok_or_else(|| format!("--overlay: {value:?}: display, mods, debug, overlay or online"))?),
            "--debug" => debug_flags = debug_flags.or(ui::debug::DebugView::parse(&value).map_err(|e| format!("--debug: {e}"))?),
            // The `online` mod (`docs/online.md`): the room joined (or
            // hosted), the signalling server, the player's name.
            "--online" | "--online-host" => {
                online.push(("room", value));
                if flag == "--online-host" {
                    online.push(("host", "1".into()));
                }
            }
            "--online-server" => online.push(("server", value)),
            "--online-name" => online.push(("name", value)),
            "--online-id" => online.push(("id", value)),
            // The STUN and TURN servers (`docs/online.md`, *Playing over
            // the internet*); a password given here is seen by the
            // machine's other processes: the settings file is better.
            "--online-stun" => online.push(("stun", value)),
            "--online-turn" => online.push(("turn", value)),
            "--online-turn-user" => online.push(("turn_user", value)),
            "--online-turn-password" => online.push(("turn_password", value)),
            // Host on this PC: the signalling server in the game, on this
            // port (or address and port).
            "--online-serve" => {
                online.push(("serve", "1".into()));
                online.push(("serve_port", value));
            }
            // Bumping in the free ride (`docs/online.md`, *Bumping*).
            "--online-bumping" => online.push(("bumping", value)),
            "--mod" if value == "list" => args.list_mods = true,
            "--mod" => args.mods.extend(mods::ModSet::parse(&value).map_err(|e| format!("--mod: {e}"))?),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    // The settings file's mods join `--mod`'s; a reproducible run ignores
    // the file unless `--settings` names it (`settings.rs`).
    let reproducible = args.trace.is_some() || args.screenshot.is_some() || frames_given;
    let named = named_settings.is_some();
    let mut settings = settings::Settings::choose(settings::Choice::of(named_settings, no_settings, reproducible, settings::default_path())?);
    // The memory card, always inserted: `--save`'s file, else the player's
    // card in the config folder; none with `--no-save`, and none in a
    // reproducible run unless `--save` names one (`save.rs`).
    args.save = save::card_path(args.save.take().map(std::path::PathBuf::from), no_save, reproducible, save::default_card_path())?.map(|p| p.to_string_lossy().into_owned());
    save::set_run_card(args.save.as_ref().map(std::path::PathBuf::from));
    // The game's data (`setup.rs`): the flags', `SSX3_ISO`, the settings',
    // a dev's dump, or the first-run screen. A player's starts at the
    // front end unless a flag asks for another start.
    let comps: Vec<_> = std::path::Path::new(&args.world).components().collect();
    let at = comps.iter().position(|c| c.as_os_str().eq_ignore_ascii_case("DATA"));
    let dump = (world_given && matches!(at, Some(i) if i > 0)).then(|| comps[..at.unwrap_or(0)].iter().collect());
    let wanted = setup::Wanted { iso, data: data_flag, dump, env_iso: std::env::var_os("SSX3_ISO").map(std::path::PathBuf::from), game: settings.game.clone(), dev: "extracted".into() };
    let (pick, origin) = setup::choose(&wanted);
    args.world = setup::use_data(&pick, &args.world)?;
    let start_flags = args.ride.is_some() || args.follow.is_some() || args.anim.is_some() || args.at.is_some() || args.tracks.is_some() || args.trace.is_some() || args.watch.is_some() || args.event.is_some() || args.circuit || world_given;
    if origin.player() && !start_flags {
        args.frontend = true;
    }
    if let setup::Pick::Screen { error, dir } = pick {
        let dir = dir.or(data_dir).or_else(ssx3_formats::installer::default_dir).unwrap_or_else(|| "ssx3-port-data".into());
        args.setup = Some(setup::Setup { error, dir });
    }
    // A reproducible run draws each tick as it stands unless `--motion` or
    // a named file says otherwise: a blend by the overstep would make its
    // pictures depend on the machine's frame times.
    if reproducible && !named && overrides.motion.is_none() {
        overrides.motion = Some(display::Motion::Tick);
    }
    settings.overrides = overrides;
    settings.flag_mods = args.mods.clone();
    settings.debug_flags = debug_flags;
    args.mods.extend(settings.mod_set());
    args.mod_options = settings.mod_options.clone();
    // The map editor plays its file through the map-edit mod.
    if let Some(file) = &args.edit {
        args.mods.insert(mods::Mod::MapEdit);
        args.mod_options.set_text(mods::Mod::MapEdit, "file", file)?;
    }
    // On for the run as `--mod online` would be, and the options in the
    // settings too, so the overlay's Online tab shows them and a change
    // made there keeps them (a file is written only when a setting changes).
    if !online.is_empty() {
        args.mods.insert(mods::Mod::Online);
        settings.flag_mods.insert(mods::Mod::Online);
        for (key, value) in online {
            for options in [&mut args.mod_options, &mut settings.mod_options] {
                match key {
                    "host" | "serve" => options.set(mods::Mod::Online, key, 1.0)?,
                    "bumping" => options.set(mods::Mod::Online, key, if matches!(value.as_str(), "on" | "1" | "true") { 1.0 } else { 0.0 })?,
                    _ => options.set_text(mods::Mod::Online, key, &value)?,
                }
            }
        }
    }
    // The online mod's player id (`docs/online.md`, *Names*): made once and
    // kept in the settings file, if the run has one (a run without one, as
    // the tools' are, is a new player each time unless `--online-id`).
    if args.mods.on(mods::Mod::Online) && ssx3_mods::online::Config::of(&args.mod_options).id == 0 {
        let entropy = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) ^ u64::from(std::process::id()) << 32;
        let id = ssx3_mods::online::new_player_id(entropy);
        args.mod_options.set_text(mods::Mod::Online, "id", &id)?;
        settings.mod_options.set_text(mods::Mod::Online, "id", &id)?;
        match settings.save() {
            Ok(true) => eprintln!("online: a new player id, kept in the settings file"),
            Ok(false) => {}
            Err(e) => eprintln!("warning: online: the player id couldn't be kept in the settings file: {e}"),
        }
    }
    // The updater: never in a run agents compare, nor without a settings
    // file to keep the player's answer in; a background run only when its
    // feed is named (a rehearsal of an update).
    let background = args.background || std::env::var_os("SSX3_BACKGROUND").is_some_and(|v| v != "0");
    args.updates = !reproducible && settings.path.is_some() && (!background || args.update_url.is_some());
    // The settings overlay stays shut in a reproducible run unless asked.
    args.overlay_keys = !reproducible || args.overlay.is_some() || std::env::var_os("SSX3_OVERLAY_KEYS").is_some();
    // A trace's replay is the game's ride: a mod that changes what a tick
    // does would part it from the trace at once (from `--mod` or the file).
    let gameplay: Vec<String> = args.mods.gameplay().map(|m| m.to_string()).collect();
    if args.trace.is_some() && !gameplay.is_empty() {
        return Err(format!("--trace replays the game's ride; the gameplay mods ({}) would part the port from it", gameplay.join(", ")));
    }
    Ok((args, settings))
}

/// The window's title; a modded run says so in it too.
pub fn title(args: &Args) -> String {
    let name = if args.frontend { "SSX 3" } else { "SSX 3 — mountain viewer" };
    if args.mods.is_faithful() { name.to_string() } else { format!("{name} [mods: {}]", args.mods) }
}

fn repeating_sampler() -> ImageSamplerDescriptor {
    let mut s = ImageSamplerDescriptor::linear();
    s.set_address_mode(ImageAddressMode::Repeat);
    s
}

fn main() -> AppExit {
    let (args, settings) = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return AppExit::from_code(2);
        }
    };
    if args.list_mods {
        print!("The mods (`--mod name,…`; none on by default, docs/mods.md):\n{}", ssx3_mods::catalogue());
        return AppExit::Success;
    }
    let title = title(&args);
    let clock = rand_clock::RandClock::for_run(&args);
    let screenshot = args.screenshot.is_some();
    let background = screenshot || args.background || std::env::var_os("SSX3_BACKGROUND").is_some_and(|v| v != "0");
    let mut app = App::new();
    app
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        // A `--screenshot` run, `--background` or
                        // `SSX3_BACKGROUND=1` opens without taking the
                        // focus (tools' and agents' runs don't steal it);
                        // scripted inputs play unfocused.
                        focused: !background,
                        // Hidden (it still renders and screenshots, byte
                        // for byte the same); `SSX3_SHOW=1` shows it, behind
                        // every other window, never raised.
                        window_level: if background { bevy::window::WindowLevel::AlwaysOnBottom } else { bevy::window::WindowLevel::Normal },
                        visible: !background || std::env::var_os("SSX3_SHOW").is_some_and(|v| v != "0"),
                        ..settings.effective().window(title)
                    }),
                    ..default()
                })
                // Patch UVs run past 0..1: the terrain textures tile.
                .set(ImagePlugin { default_sampler: repeating_sampler() }),
        )
        .insert_resource(ClearColor(Color::srgb(0.55, 0.7, 0.9)))
        // The same frames whether or not the window has the focus: Bevy's
        // default updates an unfocused window at most 60 times a second,
        // which tied a run started in the background (a tool's, a check's)
        // to 16.7 ms frames whatever its vsync and cap.
        .insert_resource(bevy::winit::WinitSettings { focused_mode: bevy::winit::UpdateMode::Continuous, unfocused_mode: bevy::winit::UpdateMode::Continuous })
        .insert_resource({
            // `smooth-riders`' setting before the first rider loads (a
            // `Startup` system's, before `First`'s sync).
            mods::smooth_riders::set(&args);
            args
        })
        .insert_resource(settings)
        .add_plugins(display::DisplayPlugin)
        .insert_resource(clock)
        .add_plugins((mode::ModePlugin, ui::frontend::FrontendPlugin, ui::loadscreen::LoadScreenPlugin, ui::movie::MoviePlugin, render::screen::ScreenPlugin, render::present::PresentPlugin))
        .add_plugins((render::gs::GsPlugin, render::mesh_changes::MeshChangesPlugin, world::WorldPlugin, ui::flycam::FlyCamPlugin, ride::RidePlugin, ui::hud::HudPlugin, ui::anim_viewer::AnimViewerPlugin, audio::SoundPlugin, audio::race_music::RaceMusicPlugin, audio::speech::SpeechPlugin, trace_view::TraceViewPlugin, audio::world_sound::WorldSoundPlugin, world::stream::StreamPlugin, save::SavePlugin, fx::wipe::WipePlugin))
        .add_plugins((render::sky::SkyPlugin, render::fog::FogPlugin, render::glow::GlowPlugin, render::tint::TintPlugin, fx::lightning::LightningPlugin, fx::trail::TrailPlugin, fx::sparkle::SparklePlugin, fx::snow::SnowPlugin, fx::spray::SprayPlugin, fx::sparks::SparksPlugin, fx::punch::PunchPlugin, fx::ribbon::RibbonPlugin, render::rider_light::RiderLightPlugin, render::shadow::ShadowPlugin, render::lens::LensPlugin))
        .add_plugins(fx::points::PointsPlugin)
        .add_plugins(fx::beam::BeamPlugin)
        .add_plugins(update::UpdatePlugin)
        .add_plugins(editor::EditorPlugin)
        .add_plugins(setup::screen::SetupScreenPlugin)
        .add_plugins((fx::anger::AngerPlugin, fx::splash::SplashPlugin, render::passes::PassesPlugin, render::projection::FarCullPlugin, render::in_view::InViewPlugin, render::cull::CullPlugin, render::tess::TessPlugin, ui::inspect::InspectPlugin, mods::ModsPlugin, mods::post::PostPlugin, views::ViewsPlugin, game_replay::GameReplayPlugin))
        .add_plugins((ui::overlay::OverlayPlugin, ui::select_layer::SelectLayerPlugin, ui::debug::DebugPlugin, render::encoding::EncodingPlugin, mods::hd::HdPlugin, mods::soft_seams::SoftSeamsPlugin, smooth::SmoothPlugin, window_icon::WindowIconPlugin))
        .add_plugins((render::dynamic::DynamicPlugin::<render::gs::ModelMaterial>::default(), render::dynamic::DynamicPlugin::<render::gs::RiderMaterial>::default(), render::pass_buffers::PassBuffersPlugin));

    // A `--screenshot` run's frames are each one tick (1/60 s) of time,
    // whatever the machine's frame times, as the front end's and the
    // loading screen's ticks are: its picture of frame N is the same on
    // every run (`tools/repro-check.sh`).
    if screenshot {
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / 60.0)));
    }
    // With `SSX3_FPS` set, the frame time logged each second.
    if std::env::var_os("SSX3_FPS").is_some() {
        app.add_plugins((bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(), bevy::diagnostic::LogDiagnosticsPlugin::default())).add_systems(Last, log_worst_frame);
    }
    app.run()
}

/// With `SSX3_FPS`: each second's longest and mean frame (the wall clock's,
/// also in a `--screenshot` run, whose `Time<Real>` is a tick a frame), for
/// hitches the per-second averages hide.
fn log_worst_frame(mut last: Local<Option<std::time::Instant>>, mut worst: Local<(f32, f32, u32)>) {
    let now = std::time::Instant::now();
    let dt = last.replace(now).map_or(0.0, |t| (now - t).as_secs_f32());
    worst.0 = worst.0.max(dt);
    worst.1 += dt;
    worst.2 += 1;
    if worst.1 >= 1.0 {
        info!("worst frame: {:.2} ms (mean {:.3} ms)", worst.0 * 1000.0, worst.1 * 1000.0 / worst.2 as f32);
        *worst = (0.0, 0.0, 0);
    }
}
