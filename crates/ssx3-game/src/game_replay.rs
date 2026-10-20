//! The game's replays in a race (`ssx3_race::game_replay`, the GameModule's
//! `Replay`; `docs/code/replays.md`): recorded from the countdown to the
//! finish, looped behind the results, played from the results' Replay with
//! its menu (`ssx3_hud`'s overlay 17) and the replay cameras.
//!
//! Each fixed tick, as `gamemodule_tick` orders it: the replay's tick
//! (`replay_tick`, `0x26F1D0`) after the pause and before the race's step,
//! which records the players' words or plays them back (`crate::ride`'s
//! step, `0x26CEA0`) and stands still while the replay holds the world
//! (`0x26FFA8`); after the HUD's tick, what the flow asked of the replay
//! (the results' loop, the Replay choice, the menu's choices and buttons).
//!
//! A snapshot (`snapshot_save`, `0x26D540`) is the race, what it changed in
//! the collision world, the world scripts and the ride's own state around
//! the step; the camera and the HUD's flow are not in it, as the game's
//! cameras and overlays aren't.
//!
//! Buttons (`DATA/CONFIG/INPUT.MAP`'s replay buttons): Escape Start, Enter
//! or Space Cross (play and pause), E R1 and Q L1 (a frame on or back), C
//! Circle (a step; held, slow), Backspace Triangle (the next camera),
//! Delete Square (the timeline), the arrows the D-pad; a pad's own. In
//! `SSX3_UI_KEYS`: `start`, `next`, `back`, `option`, `r1`, `l1`,
//! `circle`, `up`, `down`.

use bevy::prelude::*;
use ssx3_rider::board::Input;
use ssx3_race::game_replay::{Buttons, Host, Replay, Saved, runs_from_bytes, runs_to_bytes};
use ssx3_rider::trick::TrickInput;
use ssx3_save::replay::{NO_FRAME, ReplayFile, ReplaySetup, SavedFrame, StartFrame};

use crate::mode::RaceApp;

/// A player's recorded pad words (`player_make_input`'s, by the rider's
/// state: `ssx3_rider::pad_word`).
pub(crate) type Word = ssx3_rider::pad_word::Words;

/// The game as a frame holds it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Snapshot {
    race: ssx3_race::race::Race,
    world: ssx3_rider::collide::Dynamics,
    scripts: Option<ssx3_race::scripted::Scripts>,
    begun: bool,
    transition: Option<f32>,
    was_resetting: bool,
    /// The GameModule's states (`gamemodule_save_state`, `0x231338`).
    flow: Option<ssx3_hud::flow::States>,
    /// The back end (`be_save`): the Mission interface's part of profile
    /// 0's record of rider 0's character (`crate::save::Career::mission_save`).
    back_end: Option<Vec<u8>>,
}

/// The race's replay, and the replay buttons pressed since the last tick.
#[derive(Resource, Default)]
pub(crate) struct GameReplay {
    /// The frames shared (`Arc`), so the replay's state is cheap to copy
    /// (a race of the `online` mod keeps one each tick).
    pub(crate) replay: Replay<std::sync::Arc<Snapshot>, Word>,
    pressed: Keys,
    /// The keys this tick took, for the menu after the HUD's tick.
    taken: Keys,
}

/// The buttons latched each frame for the next tick.
#[derive(Debug, Clone, Copy, Default)]
struct Keys {
    start: bool,
    cross: bool,
    r1: bool,
    l1: bool,
    circle: bool,
    circle_held: bool,
    triangle: bool,
    square: bool,
    up: bool,
    down: bool,
}

/// A saved replay to watch (the load replay's, gp−0x1EC8 set): the race is
/// built from its set-up and run to the recording's start, where the file
/// takes over ([`install`]).
#[derive(Resource, Default)]
pub(crate) struct Watch(pub(crate) Option<ReplayFile>);

/// `--watch <n>`: the card's (`--save`'s) replay file `n` watched, as the
/// load replay starts it (`crate::ui::frontend`'s `start_race`); false when
/// there is none to watch.
pub(crate) fn watch_from_args(args: &crate::Args, commands: &mut Commands) -> bool {
    let Some(n) = args.watch else { return false };
    let Some(path) = &args.save else {
        warn!("--watch: this run has no memory card (--no-save, or a reproducible run without --save)");
        return false;
    };
    let card = match ssx3_save::Card::load(std::path::Path::new(path)) {
        Ok(c) => c,
        Err(e) => {
            warn!("--watch: {path}: {e}");
            return false;
        }
    };
    let Some(file) = card.replays.get(n).and_then(|f| f.as_deref()).and_then(ReplayFile::from_card) else {
        warn!("--watch: the card has no replay {n}");
        return false;
    };
    let Some(s) = ReplaySetup::from_bytes(&file.back_end) else {
        warn!("--watch: replay {n}'s set-up doesn't read");
        return false;
    };
    info!("watching replay {n}: location {:?}, {:?}", s.location, s.rider);
    commands.insert_resource(crate::mode::RaceSetup { location: s.location, rider: s.rider, viewer: s.frontend.is_none(), frontend: s.frontend, rider2: None, arrive: false, rand: s.rand.map(|x| ssx3_rider::rand::Rand { x }) });
    commands.insert_resource(Watch(Some(file)));
    true
}

pub(crate) struct GameReplayPlugin;

impl Plugin for GameReplayPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<GameReplay>()
            // (`tick` and `after` run in `crate::ride`'s race tick: `after`
            // right after the HUD's state step, whose calls on the replay
            // it makes, then `tick`.)
            .add_systems(Update, read_keys.in_set(crate::mode::RaceSystems));
    }
}

impl GameReplay {
    /// `replay_manual_cam_views` (`0x26F7A0`): paused (state 3), the views
    /// updated this tick when `ReplayCycleCamera` was pressed, or on the
    /// Manual camera (0xB) when any of the free camera's inputs (0x30–0x33)
    /// is off centre.
    pub(crate) fn manual_views(&self, i: &Input, k: &TrickInput) -> bool {
        let r = &self.replay;
        if r.state != 3 {
            return false;
        }
        let manual = ssx3_race::game_replay::CAMERAS[r.camera] == 0x0B;
        let sticks = i.steer != 0.0 || k.flip != 0.0 || k.adjust[1] != 0.0 || k.press != [0.0; 2];
        self.taken.triangle || (manual && sticks)
    }
}

/// The game a replay saves and restores, and its cameras.
struct Game<'a> {
    ride: &'a mut crate::ride::Ride,
    scripts: Option<&'a mut crate::world::WorldScripts>,
    flow: Option<&'a mut ssx3_hud::flow::Flow>,
    sounds: Vec<u32>,
    /// The replay's music started (true) or stopped, in order.
    music: Vec<bool>,
    /// The career (the back end) and the player's name its profile goes by.
    career: Option<(&'a mut crate::save::Career, String)>,
}

impl Game<'_> {
    /// Rider 0's character, whose record the Mission interface saves.
    fn character(&self) -> usize {
        self.ride.race.racers.first().map_or(0, |r| r.board.character)
    }
}

impl Host<std::sync::Arc<Snapshot>> for Game<'_> {
    fn save(&mut self) -> std::sync::Arc<Snapshot> {
        let c = self.character();
        let back_end = self.career.as_mut().and_then(|(career, name)| career.mission_save(name, c));
        let r = &*self.ride;
        std::sync::Arc::new(Snapshot { race: r.race.clone(), world: r.world.dynamics(), scripts: self.scripts.as_ref().map(|s| s.scripts.saved()), begun: r.begun, transition: r.transition, was_resetting: r.was_resetting, flow: self.flow.as_ref().map(|f| f.states()), back_end })
    }

    fn restore(&mut self, s: &std::sync::Arc<Snapshot>) {
        let r = &mut *self.ride;
        r.race = s.race.clone();
        r.world.set_dynamics(&s.world);
        if let (Some(w), Some(sc)) = (self.scripts.as_deref_mut(), s.scripts.as_ref()) {
            w.scripts.load_frame(sc);
        }
        (r.begun, r.transition, r.was_resetting) = (s.begun, s.transition, s.was_resetting);
        if let (Some(f), Some(st)) = (self.flow.as_deref_mut(), s.flow.as_ref()) {
            f.set_states(st);
        }
        let c = r.race.racers.first().map_or(0, |x| x.board.character);
        if let (Some((career, name)), Some(b)) = (self.career.as_mut(), s.back_end.as_ref()) {
            career.mission_load(name, c, b);
        }
        // Drawn from where it now is, not moved there between steps.
        r.prev = r.race.racers.iter().map(|x| x.board.clone()).collect();
        r.prev_inputs = r.race.racers.iter().map(|x| x.anim.inputs).collect();
        r.last = ssx3_race::race::RaceEvents::default();
        r.pilot = None;
    }

    fn camera_restore(&mut self) {
        let t = crate::ride::camera_target(self.ride, 0);
        if let Some(c) = self.ride.camera.as_mut() {
            c.replay_restore(&t);
            c.reset(&t);
            self.ride.cam_prev = (c.view, c.look);
            self.ride.lens_clear = true;
        }
    }

    fn replay_cameras(&mut self, id: u32) {
        self.replay_triggers();
        self.force_camera(id);
    }

    fn replay_triggers(&mut self) {
        if let Some(t) = self.ride.triggers.as_mut() {
            t.set_modes(1);
        }
    }

    fn force_camera(&mut self, id: u32) {
        let t = crate::ride::camera_target(self.ride, 0);
        if let Some(c) = self.ride.camera.as_mut() {
            c.debug_force(id, &t);
        }
    }

    fn play_cameras(&mut self) {
        if let Some(t) = self.ride.triggers.as_mut() {
            t.set_modes(2);
        }
        let t = crate::ride::camera_target(self.ride, 0);
        if let Some(c) = self.ride.camera.as_mut() {
            c.debug_release(&t);
        }
    }

    fn sound(&mut self, id: u32) {
        self.sounds.push(id);
    }

    fn music_start(&mut self) {
        self.music.push(true);
    }

    fn music_stop(&mut self) {
        self.music.push(false);
    }
}

/// The replay buttons each frame, latched for the next tick (held: Circle
/// as it is now).
fn read_keys(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, args: Res<crate::Args>, replay: Option<ResMut<GameReplay>>) {
    let Some(mut replay) = replay else { return };
    let k = &mut replay.pressed;
    let pad = |b: GamepadButton| !args.no_pad && pads.iter().any(|p| p.just_pressed(b));
    k.start |= keys.just_pressed(KeyCode::Escape) || pad(GamepadButton::Start);
    k.cross |= keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) || pad(GamepadButton::South);
    k.r1 |= keys.just_pressed(KeyCode::KeyE) || pad(GamepadButton::RightTrigger);
    k.l1 |= keys.just_pressed(KeyCode::KeyQ) || pad(GamepadButton::LeftTrigger);
    k.circle |= keys.just_pressed(KeyCode::KeyC) || pad(GamepadButton::East);
    k.circle_held = keys.pressed(KeyCode::KeyC) || (!args.no_pad && pads.iter().any(|p| p.pressed(GamepadButton::East)));
    k.triangle |= keys.just_pressed(KeyCode::Backspace) || pad(GamepadButton::North);
    k.square |= keys.just_pressed(KeyCode::Delete) || pad(GamepadButton::West);
    k.up |= keys.just_pressed(KeyCode::ArrowUp) || pad(GamepadButton::DPadUp);
    k.down |= keys.just_pressed(KeyCode::ArrowDown) || pad(GamepadButton::DPadDown);
}

/// This tick's buttons: those latched, and the key script's for this tick.
fn take_keys(replay: &mut GameReplay, hud: &crate::ui::hud::GameHud) -> Keys {
    let mut k = std::mem::take(&mut replay.pressed);
    replay.pressed.circle_held = k.circle_held;
    for (_, key) in hud.script.iter().filter(|(t, _)| *t == hud.ticks) {
        match key.as_str() {
            "start" => k.start = true,
            "next" => k.cross = true,
            "back" => k.triangle = true,
            "option" => k.square = true,
            "r1" => k.r1 = true,
            "l1" => k.l1 = true,
            "circle" => k.circle = true,
            "up" => k.up = true,
            "down" => k.down = true,
            _ => {}
        }
    }
    k
}

fn buttons(k: &Keys) -> Buttons {
    Buttons { exit: k.start, play: k.cross, forward: k.r1, backward: k.l1, step: k.circle, slow: k.circle_held, camera: k.triangle }
}

/// `replay_tick` (`0x26F1D0`), before the race's step: not while the
/// game-state word holds the world (the pause menu, the replay menu's
/// popup); the finish's request (`replay_finish` from the finish state's
/// entry, `0x26F778`) first. Then the replay menu's view of it.
pub(crate) fn tick(replay: Option<ResMut<GameReplay>>, ride: Option<ResMut<crate::ride::Ride>>, scripts: Option<ResMut<crate::world::WorldScripts>>, hud: Option<ResMut<crate::ui::hud::GameHud>>, trace: Option<Res<crate::trace_view::TraceView>>, watch: Option<ResMut<Watch>>, (mut music, career): (Option<ResMut<crate::audio::race_music::RaceMusic>>, Option<ResMut<crate::save::Career>>)) {
    let (Some(mut replay), Some(mut ride), Some(mut hud)) = (replay, ride, hud) else { return };
    if trace.is_some() {
        return;
    }
    let mut watch = watch.filter(|w| w.0.is_some());
    if watch.is_some() {
        hud.flow.watching = true;
    }
    let keys = take_keys(&mut replay, &hud);
    replay.taken = keys;
    // The menu reads its presses every tick, the popup open or not.
    view(&replay.replay, &mut hud, &keys);
    if hud.riders_held() {
        return;
    }
    if hud.flow.state == 5 {
        replay.replay.finish();
    }
    let hud = &mut *hud;
    let name = hud.player_name();
    let mut game = Game { ride: &mut ride, scripts: scripts.map(|s| s.into_inner()), flow: Some(&mut hud.flow), sounds: Vec::new(), music: Vec::new(), career: career.map(|c| (c.into_inner(), name)) };
    replay.replay.tick(&mut game, buttons(&keys));
    // The recording's first frame just taken: a saved replay takes over.
    if let Some(w) = watch.as_mut()
        && replay.replay.state == 0
        && replay.replay.rec_tick == 1
        && let Some(file) = w.0.take()
    {
        install(&mut replay.replay, &mut game, &file);
        if let Some(f) = game.flow.as_deref_mut() {
            f.watch_replay();
        }
    }
    // Where your rider is as the recording's tick k begins, recorded and
    // played back (a check that a play-back runs the race again).
    let r = &replay.replay;
    let k = match r.state {
        0 => Some(r.rec_tick.wrapping_sub(1)),
        1 | 2 if r.advanced => Some(r.tick.wrapping_sub(1)),
        _ => None,
    };
    if let Some(k) = k.filter(|k| k % 600 == 0)
        && let Some(x) = game.ride.race.racers.first()
    {
        debug!("replay {} at {k}: {:?}", if r.state == 0 { "recorded" } else { "played" }, x.board.pos);
    }
    let (sounds, calls) = (std::mem::take(&mut game.sounds), std::mem::take(&mut game.music));
    hud.flow.overlays.sounds.extend(sounds);
    if let Some(m) = music.as_deref_mut() {
        m.calls.extend(calls.iter().map(|&on| if on { crate::audio::race_music::MusicCall::ReplayStart } else { crate::audio::race_music::MusicCall::ReplayStop }));
        m.blocked = replay.replay.playing();
    }
}

/// `replay_race_end` (`0x270418`) where the flow asks for it (Next Heat,
/// the retry: the replay ended, then state 13 at once), ahead of the events
/// the flow made after it: the loop's return frame restored before the race
/// is reset, as the game's order has it. The flow's own states stay those it
/// went on to (the state entered after the end).
pub(crate) fn race_end(replay: Option<&mut GameReplay>, ride: &mut crate::ride::Ride, scripts: Option<&mut crate::world::WorldScripts>, hud: &mut crate::ui::hud::GameHud, music: Option<&mut crate::audio::race_music::RaceMusic>, career: &mut crate::save::Career) {
    let Some(replay) = replay else { return };
    let states = hud.flow.states();
    let name = hud.player_name();
    let mut game = Game { ride, scripts, flow: Some(&mut hud.flow), sounds: Vec::new(), music: Vec::new(), career: Some((career, name)) };
    replay.replay.race_end(&mut game);
    let (sounds, calls) = (game.sounds, game.music);
    hud.flow.set_states(&states);
    hud.flow.overlays.sounds.extend(sounds);
    if let Some(m) = music {
        m.calls.extend(calls.iter().map(|&on| if on { crate::audio::race_music::MusicCall::ReplayStart } else { crate::audio::race_music::MusicCall::ReplayStop }));
        m.blocked = replay.replay.playing();
    }
}

/// What the replay menu reads of the replay and the keys.
fn view(r: &Replay<std::sync::Arc<Snapshot>, Word>, hud: &mut crate::ui::hud::GameHud, k: &Keys) {
    let any = k.start || k.cross || k.r1 || k.l1 || k.circle || k.triangle || k.square || k.up || k.down;
    hud.flow.overlays.replay = ssx3_hud::overlay::ReplayView {
        tick: r.tick,
        last: r.last,
        camera: r.camera,
        saved: r.saved,
        keys: ssx3_hud::overlay::ReplayKeys { start: k.start, next: k.cross || k.start, previous: k.triangle, menu_up: k.up, menu_down: k.down, timeline: k.square, any },
    };
}

/// After the HUD's tick: what the flow asked of the replay this tick, in
/// order (the race's reset and the countdown's enter reset it, the
/// countdown's restarts it: `0x26EF50`, `0x26F4E0`); the replay camera's
/// return to the chosen after 10 s (`cam_ctrl_update`'s end).
pub(crate) fn after(replay: Option<ResMut<GameReplay>>, ride: Option<ResMut<crate::ride::Ride>>, scripts: Option<ResMut<crate::world::WorldScripts>>, hud: Option<ResMut<crate::ui::hud::GameHud>>, mut career: Option<ResMut<crate::save::Career>>, setup: Option<Res<crate::mode::RaceSetup>>, mut music: Option<ResMut<crate::audio::race_music::RaceMusic>>) {
    let (Some(mut replay), Some(mut ride), Some(mut hud)) = (replay, ride, hud) else { return };
    let keys = std::mem::take(&mut replay.taken);
    let hud = &mut *hud;
    let name = hud.player_name();
    let mut game = Game { ride: &mut ride, scripts: scripts.map(|s| s.into_inner()), flow: Some(&mut hud.flow), sounds: Vec::new(), music: Vec::new(), career: career.as_deref_mut().map(|c| (c, name)) };
    let r = &mut replay.replay;
    for e in std::mem::take(&mut hud.replay_events) {
        use ssx3_hud::flow::Event;
        debug!("tick {}: replay {} {e:?}", hud.ticks, r.state);
        match e {
            Event::Reset => r.reset(),
            Event::Countdown => {
                r.reset();
                r.restart();
            }
            Event::ReplayStart => r.start(&mut game, false, false),
            Event::ReplayLoop => r.ask_loop(),
            Event::ReplayStop => r.stop(&mut game),
            Event::ReplayButtons => {
                r.buttons(&mut game, buttons(&keys));
            }
            Event::Card(ssx3_hud::memcard::Job::Save { slot, .. }) => {
                if let (Some((career, _)), Some(setup)) = (game.career.as_mut(), setup.as_deref()) {
                    save(r, game.ride, setup, career, slot);
                }
            }
            _ => {}
        }
    }
    let playing = r.playing();
    let at_start = r.tick == 0;
    let t = crate::ride::camera_target(game.ride, 0);
    if let Some(c) = game.ride.camera.as_mut() {
        c.replay_time(playing, at_start, &t);
    }
    let (sounds, calls) = (std::mem::take(&mut game.sounds), std::mem::take(&mut game.music));
    hud.flow.overlays.sounds.extend(sounds);
    if let Some(m) = music.as_deref_mut() {
        m.calls.extend(calls.iter().map(|&on| if on { crate::audio::race_music::MusicCall::ReplayStart } else { crate::audio::race_music::MusicCall::ReplayStop }));
        m.blocked = replay.replay.playing();
    }
}

/// `replay_load_saved` (`0x271480`) at the recording's start: the file's
/// start frame laid over the race run again to it (its random numbers,
/// rivalries and stats: the port's frame isn't the game's whole state),
/// that state the replay's first frame (the later ones aren't kept: played
/// again from it), the channels filled; state 8, which starts it paused.
fn install(r: &mut Replay<std::sync::Arc<Snapshot>, Word>, game: &mut Game, file: &ReplayFile) {
    let Some(first) = file.frames.first() else {
        warn!("the saved replay has no frame");
        return;
    };
    match StartFrame::from_bytes(&first.data) {
        Some(start) => {
            if !start.apply(&mut game.ride.race) {
                warn!("the saved replay: the riders don't stand where the recording's did; it will part");
            }
        }
        None => warn!("the saved replay's first frame doesn't read"),
    }
    let saved = Saved::<Word> {
        key_every: file.key_every,
        held: file.held,
        rec_tick: file.rec_tick,
        last: file.last,
        frames: vec![first.tick],
        channels: file.channels.iter().map(|c| c.as_ref().and_then(|(_, b)| runs_from_bytes(b))).collect(),
    };
    let state = game.save();
    r.load_saved(saved, vec![state]);
    info!("the saved replay installed: {} ticks", file.last);
}

/// The replay save's job (overlay 18's chosen row, `0x23C9C0(manager, 0,
/// −1)`): the replay as its save writes it (`0x270DD0`) into the card's
/// replay file `slot`, dated, the card written.
fn save(r: &Replay<std::sync::Arc<Snapshot>, Word>, ride: &crate::ride::Ride, setup: &crate::mode::RaceSetup, career: &mut crate::save::Career, slot: usize) {
    let players = if r.channels[1].is_empty() { 1 } else { 2 };
    let s = r.saved(players);
    let frames = r.frames().iter().filter(|f| s.frames.contains(&f.tick));
    let file = ReplayFile {
        key_every: s.key_every,
        held: s.held,
        rec_tick: s.rec_tick,
        last: s.last,
        players: players as u32,
        race_words: [0; 2],
        frames: frames.enumerate().map(|(k, f)| SavedFrame { size: 0, tick: f.tick, data: if k == 0 { StartFrame::of(&f.state.race).to_bytes() } else { NO_FRAME.to_vec() } }).collect(),
        channels: s.channels.iter().map(|c| c.as_ref().map(|runs| (runs.len() as u32, runs_to_bytes(runs)))).collect(),
        back_end: ReplaySetup {
            location: setup.location,
            rider: setup.rider.clone(),
            frontend: setup.frontend.clone(),
            characters: ride.race.racers.iter().map(|x| x.board.character as u8).collect(),
            rand: setup.rand.map(|r| r.x),
        }
        .to_bytes(),
    };
    let Some(bytes) = file.to_card() else {
        warn!("the replay doesn't fit its file");
        return;
    };
    let slot = slot.min(ssx3_save::replay::REPLAY_FILES - 1);
    career.card.replays[slot] = Some(bytes);
    career.card.replay_dates[slot] = Some(ssx3_save::CardDate::now());
    career.write_card();
    info!("the replay saved to replay file {slot} ({} ticks)", file.last);
}
