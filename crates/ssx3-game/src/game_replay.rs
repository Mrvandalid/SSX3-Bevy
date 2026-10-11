//! The game's replays in a race (`ssx3_ride::game_replay`, the GameModule's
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
use ssx3_ride::board::Input;
use ssx3_ride::game_replay::{Buttons, Host, Replay};
use ssx3_ride::trick::TrickInput;

use crate::mode::RaceApp;

/// A player's recorded word: the input, the trick input, and a reset asked
/// (the pad word's `ResetPath`, which the autopilot's air tricks ask).
pub(crate) type Word = (Input, TrickInput, bool);

/// The game as a frame holds it.
#[derive(Clone)]
pub(crate) struct Snapshot {
    race: ssx3_ride::race::Race,
    world: ssx3_ride::collide::Dynamics,
    scripts: Option<ssx3_ride::scripted::Scripts>,
    begun: bool,
    transition: Option<f32>,
    was_resetting: bool,
}

/// The race's replay, and the replay buttons pressed since the last tick.
#[derive(Resource, Default)]
pub(crate) struct GameReplay {
    pub(crate) replay: Replay<Snapshot, Word>,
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

pub(crate) struct GameReplayPlugin;

impl Plugin for GameReplayPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<GameReplay>()
            .add_systems(Update, read_keys.in_set(crate::mode::RaceSystems))
            .add_systems(FixedUpdate, after.after(crate::hud::tick).in_set(crate::ride::RaceTick).run_if(crate::stream::state_steps));
    }
}

/// The game a replay saves and restores, and its cameras.
struct Game<'a> {
    ride: &'a mut crate::ride::Ride,
    scripts: Option<&'a mut crate::world::WorldScripts>,
    sounds: Vec<u32>,
}

impl Host<Snapshot> for Game<'_> {
    fn save(&mut self) -> Snapshot {
        let r = &*self.ride;
        Snapshot { race: r.race.clone(), world: r.world.dynamics(), scripts: self.scripts.as_ref().map(|s| s.scripts.clone()), begun: r.begun, transition: r.transition, was_resetting: r.was_resetting }
    }

    fn restore(&mut self, s: &Snapshot) {
        let r = &mut *self.ride;
        r.race = s.race.clone();
        r.world.set_dynamics(&s.world);
        if let (Some(w), Some(sc)) = (self.scripts.as_deref_mut(), s.scripts.as_ref()) {
            w.scripts = sc.clone();
        }
        (r.begun, r.transition, r.was_resetting) = (s.begun, s.transition, s.was_resetting);
        // Drawn from where it now is, not moved there between steps.
        r.prev = r.race.racers.iter().map(|x| x.board.clone()).collect();
        r.prev_inputs = r.race.racers.iter().map(|x| x.anim.inputs).collect();
        r.prev_turns = r.race.racers.iter().map(|x| crate::ride::turns(&x.board)).collect();
        r.ups = r.race.racers.iter().map(|x| crate::ride::dir_to_bevy(x.board.normal)).collect();
        r.last = ssx3_ride::race::RaceEvents::default();
        r.pilot = None;
    }

    fn camera_restore(&mut self) {
        let t = crate::ride::camera_target(self.ride, 0);
        if let Some(c) = self.ride.camera.as_mut() {
            c.replay_restore(&t);
            c.reset(&t);
            self.ride.cam_prev = (c.view, c.look);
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
fn take_keys(replay: &mut GameReplay, hud: &crate::hud::GameHud) -> Keys {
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
pub(crate) fn tick(replay: Option<ResMut<GameReplay>>, ride: Option<ResMut<crate::ride::Ride>>, scripts: Option<ResMut<crate::world::WorldScripts>>, hud: Option<ResMut<crate::hud::GameHud>>, trace: Option<Res<crate::trace_view::TraceView>>) {
    let (Some(mut replay), Some(mut ride), Some(mut hud)) = (replay, ride, hud) else { return };
    if trace.is_some() {
        return;
    }
    let keys = take_keys(&mut replay, &hud);
    replay.taken = keys;
    // The menu reads its presses every tick, the popup open or not.
    view(&replay.replay, &mut hud, &keys);
    if hud.paused() {
        return;
    }
    if hud.flow.state == 5 {
        replay.replay.finish();
    }
    let mut game = Game { ride: &mut ride, scripts: scripts.map(|s| s.into_inner()), sounds: Vec::new() };
    replay.replay.tick(&mut game, buttons(&keys));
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
    let sounds = std::mem::take(&mut game.sounds);
    hud.flow.overlays.sounds.extend(sounds);
}

/// What the replay menu reads of the replay and the keys.
fn view(r: &Replay<Snapshot, Word>, hud: &mut crate::hud::GameHud, k: &Keys) {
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
fn after(replay: Option<ResMut<GameReplay>>, ride: Option<ResMut<crate::ride::Ride>>, scripts: Option<ResMut<crate::world::WorldScripts>>, hud: Option<ResMut<crate::hud::GameHud>>) {
    let (Some(mut replay), Some(mut ride), Some(mut hud)) = (replay, ride, hud) else { return };
    let keys = std::mem::take(&mut replay.taken);
    let mut game = Game { ride: &mut ride, scripts: scripts.map(|s| s.into_inner()), sounds: Vec::new() };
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
            Event::ReplayEnd => r.race_end(&mut game),
            Event::ReplayStart => r.start(&mut game, false, false),
            Event::ReplayLoop => r.ask_loop(),
            Event::ReplayStop => r.stop(&mut game),
            Event::ReplayButtons => {
                r.buttons(&mut game, buttons(&keys));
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
    let sounds = std::mem::take(&mut game.sounds);
    hud.flow.overlays.sounds.extend(sounds);
}
