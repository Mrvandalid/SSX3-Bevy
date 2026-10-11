//! The race's flow as the overlays meet it: the GameModule's states for a
//! Quick Play race (`gamemodule_state_step`, `0x230F30`;
//! `docs/code/gameflow.md`, *The states*) and the overlays' part of its
//! tick (`0x20D018`, `ov_after_close` `0x20CD40`).
//!
//! A race goes set-up (1) → the screen before it (2, `40race_pre`) → the
//! countdown (3) → racing (4) → the finish (5, `finishov`) → the results
//! (7, `43final_standings`). A restart from the pause menu sets the race up
//! again in place (`0x230298`: state 1); from the results it's tried again
//! (state 13, then 1). What the game must do comes back as [`Event`]s.

use crate::overlay::{Overlays, Request};
use crate::ui::{self, Ctx};

/// What the flow asks of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The race set up again on its grid (`0x230170`: the world's scripts
    /// reset and started, the cameras' start, the HUD's message 7; the
    /// event's handler set up again, `gamemode_init_handler`; every rider
    /// placed anew by state 1).
    Reset,
    /// The countdown begins (state 3's enter, `0x2349A8`: the riders'
    /// Countdown phase, the location's `StartlightBegin`).
    Countdown,
    /// The rivalries decay (the finish, races: `aggression_decay`).
    Decay,
    /// The race is left for the front end (`race_leave(…, 0)`).
    Leave,
    /// The race is left for the next (`race_leave(…, 1)`: PreGameLoad,
    /// cGameLoadScreen and the GameModule again), with the event the map
    /// chose written into NewRace (`map_event` in mode 1).
    NextEvent(crate::eventselect::Chosen),
    /// Each view's chase camera made anew on the camera its player chose, at
    /// once (`cam_ctrl_recreate`, `0x162300`: the finish's leave).
    CameraRecreate,
    /// The race's sounds reset (`audio_race_sound_reset`, `0x286ED8`: the
    /// screen before the race closing, `gamestate_intro_end`).
    SoundReset,
}

/// What the flow reads of the race each tick.
#[derive(Debug, Clone, Copy, Default)]
pub struct Status {
    /// The countdown reached 0 this tick (`StartgateOpen`, GO).
    pub started: bool,
    /// `race_over` (`0x12A250`): every human player past the line.
    pub over: bool,
    /// Every human player's speed at most 277.77777 cm/s (gp−0x517C,
    /// 10 km/h; `gamestate_finish_tick`).
    pub stopped: bool,
    /// The player marked DNF (`0x5360A8`).
    pub dnf: bool,
    /// There are AI riders: the set-up's phase 3 sets the AI on (`+0x8C`,
    /// `+0x14`).
    pub ai: bool,
}

/// The script engine's cinematics as the race's states call on them
/// (gp−0x84C; `docs/code/nis.md`), channel 0 the intros and the finish's.
pub trait Cinematics {
    /// `0x27A820`: the race's intro queued on channel 0 (0 the set-up's
    /// mode's, 1 and 2 the gate alone, 3 the riders and the gate).
    fn queue_intro(&mut self, which: u32);
    /// `0x278C60`: a channel's first entry readied.
    fn prepare(&mut self, ch: usize);
    /// `0x278C90`: a channel started (with its start transition's fade in,
    /// and its script at once); its state after (3 playing).
    fn start(&mut self, ch: usize, with_transition: bool, now: bool) -> u8;
    /// `0x278DC8`: a channel stopped.
    fn stop(&mut self, ch: usize);
    /// `0x278F48`: 0 idle, 1 playing, 2 held by its start transition, 3
    /// paused, 4 at its end with a next, 5 at its end with none.
    fn status(&self, ch: usize) -> u8;
    /// `0x278E70`: entry `k`'s situation (28 none).
    fn situation(&self, ch: usize, k: usize) -> u32;
    /// `0x278F00`: the player's state (0 idle, 1 loading, 2 loaded, 3
    /// playing).
    fn load_state(&self, ch: usize) -> u8;
    /// `0x278FC0`: the one playing waits on its start transition.
    fn waiting(&self) -> bool;
    /// One plays (the engine's `+0x550` not 2).
    fn playing(&self) -> bool;
    /// `0x278D68`: a channel paused or resumed.
    fn pause(&mut self, ch: usize, on: bool);
    /// `0x278F70`: the entries queued.
    fn count(&self, ch: usize) -> usize;
    /// `0x2EA548` on the view: the letterbox off at once.
    fn letterbox_off(&mut self);
    /// `0x278B10`: the skip's debounce (the engine's `+0x554`) set.
    fn skip_debounce(&mut self, n: i32);
}

/// No cinematics: every channel idle.
pub struct NoCinematics;

impl Cinematics for NoCinematics {
    fn queue_intro(&mut self, _: u32) {}
    fn prepare(&mut self, _: usize) {}
    fn start(&mut self, _: usize, _: bool, _: bool) -> u8 {
        0
    }
    fn stop(&mut self, _: usize) {}
    fn status(&self, _: usize) -> u8 {
        0
    }
    fn situation(&self, _: usize, _: usize) -> u32 {
        28
    }
    fn load_state(&self, _: usize) -> u8 {
        0
    }
    fn waiting(&self) -> bool {
        false
    }
    fn playing(&self) -> bool {
        false
    }
    fn pause(&mut self, _: usize, _: bool) {}
    fn count(&self, _: usize) -> usize {
        0
    }
    fn letterbox_off(&mut self) {}
    fn skip_debounce(&mut self, _: i32) {}
}

/// The finish waits this many ticks before its screen (`+0x14`,
/// `gamestate_finish_enter` `0x233B28`).
const FINISH_WAIT: i32 = 180;

/// The GameModule's states as a race needs them.
#[derive(Debug, Clone)]
pub struct Flow {
    pub overlays: Overlays,
    /// `+0x214`: the current state; its parameter.
    pub state: u8,
    pub param: u32,
    /// `+0x210`, `+0x21C`: a state requested and its parameter.
    request: Option<(u8, u32)>,
    /// The current state's `+0x00` (its next) and `+0x04` (the next's
    /// parameter), `+0x08` (a flag it waits on, set as its screen closes),
    /// `+0x10` (a phase) and `+0x14` (a timer).
    next: u8,
    next_param: u32,
    done: bool,
    phase: u8,
    timer: i32,
    /// What the flow asked of the game since last taken.
    pub events: Vec<Event>,
}

impl Default for Flow {
    fn default() -> Self {
        Flow::new(Overlays::default())
    }
}

impl Flow {
    /// The race's states as the load leaves them: its start sequence run
    /// (the riders on the grid), state 10 entered on the first tick
    /// ([`Self::tick_with`]).
    pub fn new(overlays: Overlays) -> Flow {
        Flow { overlays, state: 0, param: 0, request: None, next: 0, next_param: 0, done: false, phase: 0, timer: 0, events: Vec::new() }
    }

    /// Whether the riders tick: from the countdown on (before it, set-up
    /// places them and the screen before the race holds the game, kind 1).
    pub fn race_runs(&self) -> bool {
        matches!(self.state, 3 | 4 | 5 | 7)
    }

    /// One tick of the GameModule as far as the overlays go: `0x20D018`,
    /// the pause (Start, when the menu may open: `0x230A24`), the UI
    /// engine's tick, what the overlays asked, then the state step.
    pub fn tick(&mut self, ctx: &Ctx, input: &ui::Input, start: bool, race: &Status) {
        self.tick_with(ctx, input, start, race, &mut NoCinematics);
    }

    /// [`Self::tick`] with the script engine's cinematics, which the race's
    /// states start, wait on and stop (`docs/code/nis.md`); the load's start
    /// sequence (state 10's side state, `gamestate_start_side_begin`
    /// `0x234E18` and its tick) queues and readies the intro first.
    pub fn tick_with(&mut self, ctx: &Ctx, input: &ui::Input, start: bool, race: &Status, nis: &mut dyn Cinematics) {
        if self.state == 0 {
            // Quick Play's start sequence: channel 0 stopped, the intro for
            // the set-up's mode queued (`0x27A820` with 0) and readied
            // (`0x278C60`); then state 10.
            nis.stop(0);
            nis.queue_intro(0);
            nis.prepare(0);
            self.request = Some((10, 0));
        }
        self.after_tick(nis);
        if !self.overlays.paused() && start && self.overlays.can_pause() {
            self.overlays.pause();
        }
        self.overlays.tick(ctx, input);
        // The front end's async loader, which `gamemodule_tick` runs near
        // its end too (`fe_async_tick` at `0x230E50`): the map's picture.
        self.overlays.textures.tick();
        for r in std::mem::take(&mut self.overlays.requests) {
            match r {
                Request::Restart => self.restart_in_place(nis),
                // The replay ended, `0x238220`, state 13 at once.
                Request::Retry => self.set_state(13, 0, true, race, nis),
                Request::Leave => self.events.push(Event::Leave),
                Request::NextEvent(c) => self.events.push(Event::NextEvent(c)),
                // `0x231310` on the state, its `gamestate_go_next`
                // (`0x233978`): the state's next with its parameter, unless
                // the next is 0.
                Request::GoNext => {
                    if self.next != 0 {
                        self.request = Some((self.next, self.next_param));
                    }
                }
            }
        }
        self.step(race, nis);
    }

    /// `0x230298`: the race reset (`0x230170`, the handler set up again,
    /// every rider's reward value cleared), then state 1 with parameter 2
    /// at once (`audio_race_restart` after).
    fn restart_in_place(&mut self, nis: &mut dyn Cinematics) {
        self.events.push(Event::Reset);
        self.request = Some((1, 2));
        self.step(&Status::default(), nis);
    }

    /// `gamemodule_set_state` (`0x231240`): the request kept; with `now` a
    /// step at once.
    fn set_state(&mut self, state: u8, param: u32, now: bool, race: &Status, nis: &mut dyn Cinematics) {
        self.request = Some((state, param));
        if now {
            self.step(race, nis);
        }
    }

    /// `gamemodule_state_step` (`0x230F30`): the current state's tick
    /// (state 3 not with a request pending), then a request: the state
    /// leaves and the new one enters with its parameter.
    fn step(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        if !(self.state == 3 && self.request.is_some()) {
            self.state_tick(race, nis);
        }
        if let Some((state, param)) = self.request.take() {
            self.leave(nis);
            self.enter(state, param, nis);
        }
    }

    fn enter(&mut self, state: u8, param: u32, nis: &mut dyn Cinematics) {
        self.state = state;
        self.param = param;
        self.done = false;
        // `+0x04`: 0 from each state's constructor; only state 10's enter
        // writes it (`0x235554`: 1 for World Circuit's back country, whose
        // next is 1, which the port hasn't; else 0).
        self.next_param = 0;
        self.next = match state {
            // `gamestate_start_enter` (`0x235498`): World Circuit outside the
            // back country rides on at once (4); else state 1 (parameter 0).
            10 => {
                let back_country = (14..=16).contains(&self.overlays.info.event_id);
                if self.overlays.info.mode != 0 {
                    1
                } else if self.overlays.info.kind == 4 && !back_country {
                    4
                } else if self.overlays.info.kind == 4 {
                    // World Circuit's back country: state 1 with parameter
                    // 1 (`0x235554` writes the next's parameter).
                    self.next_param = 1;
                    1
                } else {
                    // A World Circuit event the port races from its load:
                    // as riding into its start (`section_enter_event`,
                    // `0x22D6B8`, from free ride's state 4) asks, state 1
                    // with parameter 1 (`docs/deviations.md`, *The front
                    // end*).
                    self.next_param = 1;
                    1
                }
            }
            1 => 2,
            2 => 3,
            3 => 4,
            4 => 5,
            5 => 7,
            7 => 14,
            12 => 7,
            13 => 1,
            _ => 0,
        };
        match state {
            // `gamestate_start_enter` (`0x235498`) outside World Circuit:
            // with no cinematic playing, channel 1 starts, else channel 0,
            // without the start transition's fade in (`0x278C90` with 0, 1).
            10 => {
                if self.overlays.info.mode != 0 && !nis.playing() {
                    nis.start(1, false, true);
                    if !nis.playing() {
                        nis.start(0, false, true);
                    }
                }
            }
            // The event's set-up (`gamestate_setup_enter`, `0x2340A8`): with
            // parameter 1 (outside free ride) the intro for the set-up's mode
            // queued and readied on channel 0, with 2 (the restart in place)
            // the gate's alone (`0x278DC8`, `0x27A820`, `0x278C60`).
            1 => {
                self.phase = 0;
                let intro = match param {
                    1 if self.overlays.info.kind != 4 => Some(0),
                    2 => Some(1),
                    _ => None,
                };
                if let Some(which) = intro {
                    nis.stop(0);
                    nis.queue_intro(which);
                    nis.prepare(0);
                }
            }
            // `gamestate_intro_enter` (`0x236A88`): the event's screen
            // (`ov_open_event_screen(2)`, `0x20A940`: a race's is 8, a
            // trick event's 9; [`event_screen`]) and the game-state kind 1
            // pushed (which holds the cinematics, flag 8); the letterbox
            // off at once (`0x2EA548`).
            2 => {
                match event_screen(&self.overlays.info) {
                    Some(id) => {
                        self.overlays.open(id);
                    }
                    None => self.overlays.after = 2,
                }
                self.overlays.game_states.push(1);
                nis.letterbox_off();
            }
            // `gamestate_countdown_enter` (`0x2349A8`): free ride and the
            // time and points challenges (kinds 4–6) have none, the next
            // state at once.
            3 => {
                if (4..=6).contains(&self.overlays.info.kind) {
                    self.request = Some((self.next, self.next_param));
                } else {
                    self.events.push(Event::Countdown);
                    self.overlays.close_all();
                }
            }
            // `gamestate_racing_enter` (`0x234CF8`).
            4 => self.overlays.close_all(),
            // `gamestate_finish_enter` (`0x233B28`): the overlays closed,
            // the cinematic stopped.
            5 => {
                self.overlays.close_all();
                nis.stop(0);
                self.phase = 0;
                self.timer = FINISH_WAIT;
            }
            // `gamestate_results_enter` (`0x236C78`): the cinematic stopped,
            // the event's results screen.
            7 => {
                nis.stop(0);
                self.open_results();
            }
            // `gamestate_retry_enter` (`0x235978`): the race reset; Quick
            // Play goes straight to phase 3.
            13 => {
                self.events.push(Event::Reset);
                self.phase = 3;
            }
            _ => {}
        }
    }

    fn leave(&mut self, nis: &mut dyn Cinematics) {
        match self.state {
            // `gamestate_intro_leave` (`0x236B60`): the word popped;
            // `gamestate_intro_end` (`0x236BB0`): the cinematic stopped,
            // (outside free ride the AI on, which the race already is) and
            // the race's sounds reset.
            2 => {
                self.overlays.game_states.pop();
                nis.stop(0);
                self.events.push(Event::SoundReset);
            }
            // `gamestate_finish_leave` (`0x233EE0`): each view's camera
            // made anew (`cam_ctrl_recreate`), phase 2, channel 0 started
            // with its transition's fade in, not at once (`nis_play(0, 1,
            // 0)`: nothing when the finish queued none), the skip's debounce
            // 1 (`0x278B10`), the next state back to 7.
            5 => {
                self.events.push(Event::CameraRecreate);
                self.phase = 2;
                nis.start(0, true, false);
                nis.skip_debounce(1);
                self.next = 7;
            }
            // `0x236D78`: every overlay closed.
            7 => self.overlays.close_all(),
            _ => {}
        }
    }

    fn state_tick(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        match self.state {
            // `gamestate_start_tick` (`0x2356D0`): on once channel 1 is idle.
            10 => {
                if nis.status(1) == 0 {
                    self.request = Some((self.next, self.next_param));
                }
            }
            // `gamestate_setup_tick` (`0x234288`, its phase at `+0x1C`): 0
            // waits on the cinematic's start transition (`0x278FC0`), 1 the
            // riders placed, 2 the placement done (the riders placed at
            // once: a tick each), 3 channel 1 idle, then channel 0 started
            // if it is only loaded, and on once it is idle or showing the
            // gate (situation 5). Before phase 3 a cinematic at its end
            // waits (paused), after it goes on.
            1 => {
                if self.phase < 3 {
                    if nis.status(0) == 4 {
                        nis.pause(0, true);
                    }
                } else if nis.status(0) == 3 {
                    nis.pause(0, false);
                }
                match self.phase {
                    0 => {
                        if !nis.waiting() {
                            self.phase = 1;
                        }
                    }
                    1 | 2 => self.phase += 1,
                    _ => {
                        if nis.status(1) != 0 {
                            return;
                        }
                        // Started without its transition's fade in with
                        // the AI on (`nis_play(0, +0x14 == 0, 1)`).
                        if nis.load_state(0) == 2 {
                            nis.start(0, !race.ai, true);
                            return;
                        }
                        if nis.status(0) != 0 && nis.situation(0, 0) != 5 {
                            return;
                        }
                        self.phase = 4;
                        self.request = Some((self.next, self.next_param));
                    }
                }
            }
            // `gamestate_intro_tick` (`0x236B20`). (State 7's goes on to 14,
            // the lodge or the map, which a Quick Play race never asks for.)
            2 => {
                if self.done {
                    self.request = Some((self.next, self.next_param));
                }
            }
            // `gamestate_countdown_tick` (`0x234B40`): at 0, `StartgateOpen`,
            // GO and on.
            3 => {
                if race.started {
                    self.request = Some((self.next, self.next_param));
                }
            }
            // The riders' Race phase (`riders_race_phase_tick`, `0x113DB0`)
            // asks for the finish once the race is over.
            4 => {
                if race.over {
                    self.request = Some((5, 0));
                }
            }
            5 => self.finish_tick(race, nis),
            // `gamestate_finishcam_tick` (`0x236E18`): on once channel 0 is
            // idle or at its end with none next.
            12 => {
                if matches!(nis.status(0), 0 | 5) {
                    self.request = Some((self.next, self.next_param));
                }
            }
            // `gamestate_retry_tick` (`0x235BA0`), phase 3: state 1 with
            // parameter 3.
            13 if self.phase == 3 => self.request = Some((1, 3)),
            _ => {}
        }
    }

    /// `gamestate_finish_tick` (`0x233BB0`): 180 ticks on, the finish's
    /// screen (`0x20CCA8`: a race's is 12), told not to close yet unless
    /// the camera's part is over; phase 0 waits for every human to slow to
    /// 10 km/h (unless DNF), starts the finish camera (a NIS the port
    /// hasn't) and in races decays the rivalries; phase 1, the camera done,
    /// tells the screen it may close.
    fn finish_tick(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        if self.timer != 0 {
            self.timer -= 1;
            if self.timer == 0 {
                // `ov_open_finish` (`0x20CCA8`): a race's, or any in
                // Multiplayer, 12; the trick events' and the points
                // challenge's 13; free ride's none (the flow on, gp−0x9F4
                // = 2).
                let info = &self.overlays.info;
                match (info.kind, info.mode) {
                    (0, _) | (_, 2) => {
                        self.overlays.open(0xC);
                    }
                    (1..=3 | 6, _) => {
                        self.overlays.open(0xD);
                    }
                    (4, _) => self.overlays.after = 2,
                    _ => {
                        self.overlays.open(0xC);
                    }
                }
                if self.phase != 2 {
                    self.overlays.finish_message(0);
                }
            }
        }
        match self.phase {
            0 => {
                if !race.dnf && !race.stopped {
                    return;
                }
                // The finish's cinematic (`0x27A988`) is World Circuit's
                // podium when a human placed in the top three (and its
                // medal's), which a Quick Play race never queues; with one
                // queued state 12 shows it.
                nis.stop(0);
                nis.prepare(0);
                if nis.count(0) > 0 {
                    self.next = 12;
                }
                let info = &self.overlays.info;
                if info.kind == 0 {
                    self.events.push(Event::Decay);
                }
                self.phase = 1;
            }
            1 => {
                if nis.load_state(0) != 1 {
                    self.overlays.finish_message(1);
                    self.phase = 2;
                }
            }
            // World Circuit's free ride goes on (`gamestate_go_next`).
            _ => {
                let info = &self.overlays.info;
                if info.mode == 0 && info.kind == 4 {
                    self.request = Some((self.next, self.next_param));
                }
            }
        }
    }

    /// `0x20D018`, each tick before the UI: what the last tick's overlays
    /// left in gp−0x9F4.
    fn after_tick(&mut self, nis: &mut dyn Cinematics) {
        match self.overlays.after {
            1 => self.after_close(nis),
            // The state's screen done: the replay ended, the state's flag.
            2 => {
                self.overlays.after = 0;
                self.done = true;
            }
            // The PDA removed (`0x20D1D8`), every overlay closed.
            3 => {
                self.overlays.after = 0;
                self.overlays.remove_pda();
                self.overlays.close_all();
            }
            // On to state 14 with parameter 2 (the map), which Quick Play
            // never asks for.
            4 => self.overlays.after = 0,
            _ => {}
        }
    }

    /// `ov_after_close` (`0x20CD40`): by the first active overlay and the
    /// choice its menu left (gp−0x9F0).
    fn after_close(&mut self, nis: &mut dyn Cinematics) {
        self.overlays.after = 0;
        let Some(id) = self.overlays.first_active() else { return };
        match id {
            // The screens before an event: the state's flag next tick.
            8 | 9 | 0x14 | 0x15 => self.overlays.after = 2,
            // The standings, by the option chosen.
            0xA | 0xB => match self.overlays.choice {
                // Next Heat: the replay ended, state 13 at once.
                1 => self.set_state(13, 0, true, &Status::default(), nis),
                // Go To Map: on to the map.
                2 => self.overlays.after = 4,
                // Restart: the dialog (not from the pause menu).
                5 => {
                    self.overlays.from_pause = false;
                    self.overlays.open(0x17);
                }
                // Records: the top times, from the standings (gp−0x9F0 = 1).
                7 => {
                    self.overlays.choice = 1;
                    self.overlays.open(0xF);
                }
                // Quit: the dialog (offline).
                8 => {
                    self.overlays.open(0x18);
                }
                // Next Event: the replay ended, the map in mode 1
                // (gp−0xB5C = 1) over the race (0x21).
                3 => {
                    self.overlays.map.mode = 1;
                    self.overlays.open(0x21);
                }
                // The Multiplayer standings (0x23) and Replay (the replay
                // menu, 0x11, with the replay): screens the port hasn't.
                4 | 6 => {}
                // Any other choice goes on as the top times do.
                _ => self.after_top_times(),
            },
            0xF => self.after_top_times(),
            // The rewards' list: the results.
            0x10 => {
                let info = &self.overlays.info;
                let next = crate::overlay::results_screen(info.event_type, info.heat);
                self.overlays.open(next);
            }
            _ => {}
        }
    }

    /// `ov_open_event_screen(7)` (`0x20A940`), the results: in free ride
    /// none (gp−0x9F4 = 4); after a run entered in the records (the Score
    /// interface's `+0x18` or `+0x1C` ≥ 0) the top times (15, gp−0x9F0
    /// cleared; online the results screen instead); else with rewards to
    /// show their list (16), else the results screen for the event
    /// (`0x20A8F8`: a race's are the final standings, 11). The rewards'
    /// list is empty here (`0x158FA0`: the milestones granted this event,
    /// and the Reward interface's `+0x10`): only World Circuit grants
    /// rewards, and a new career's mountain isn't mastered. The replay's
    /// call outside the peak challenges (`0x2703E0`) isn't here.
    fn open_results(&mut self) {
        let o = &mut self.overlays;
        if o.info.kind == 4 {
            o.after = 4;
            return;
        }
        o.after = 0;
        let next = if o.records.new_record() {
            o.choice = 0;
            0xF
        } else {
            crate::overlay::results_screen(o.info.event_type, o.info.heat)
        };
        o.open(next);
    }

    /// `ov_after_close` with the top times on top (and the standings'
    /// choices it doesn't name): the save (19) when gp−0x9F0 is 0x13, which
    /// the port hasn't; else the rewards' list (16) when there are any (none
    /// here, as in [`Self::open_results`]), else the results screen.
    fn after_top_times(&mut self) {
        let o = &mut self.overlays;
        let next = if o.choice == 0x13 { 0x13 } else { crate::overlay::results_screen(o.info.event_type, o.info.heat) };
        o.open(next);
    }
}

/// `ov_open_event_screen(2)` (`0x20A940`), the screen before an event: in
/// free ride none (the flow on, gp−0x9F4 = 2); a race's (type 0) 8 (a
/// replay's menu, 17, while one plays back, which the port hasn't);
/// Multiplayer's other events 0x15; the challenges (types 4–11) 0x14; the
/// trick events 9.
pub fn event_screen(info: &crate::overlay::RaceInfo) -> Option<u32> {
    if info.kind == 4 {
        None
    } else if info.event_type == 0 {
        Some(8)
    } else if info.mode == 2 {
        Some(0x15)
    } else if (4..=11).contains(&info.event_type) {
        Some(0x14)
    } else {
        Some(9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::RaceInfo;
    use crate::ui::{Input, Strings};

    struct Retail {
        a: crate::Assets,
        strings: Strings,
        records: crate::records::Records,
    }

    fn retail() -> Option<Retail> {
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from)?;
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let exe = ssx3_formats::elf::Image::parse(&read("SLES_516.97")).unwrap();
        let records = crate::records::Records::defaults(&exe).unwrap();
        Some(Retail { a, strings, records })
    }

    fn info() -> RaceInfo {
        RaceInfo {
            event: "Snow Jam".into(),
            names: ["Zoe", "Mac", "Kaori", "Moby", "Elise", "Psymon"].map(String::from).to_vec(),
            event_id: 0,
            times: vec![10_800, 10_700, 10_900, 11_000, 11_100, 11_200],
            places: vec![1, 0, 2, 3, 4, 5],
            dnf: vec![false; 6],
            order: vec![1, 0, 2, 3, 4, 5],
            ..RaceInfo::default()
        }
    }

    const NEXT: Input = Input { dirs: [false; 4], select: false, next: true, previous: false, option: false, misc: false };
    const BACK: Input = Input { dirs: [true, false, true, false], select: false, next: false, previous: false, option: false, misc: false };
    const DOWN: Input = Input { dirs: [false, true, false, false], select: false, next: false, previous: false, option: false, misc: false };
    /// On a menu that runs down or across.
    const ON: Input = Input { dirs: [false, true, false, true], select: false, next: false, previous: false, option: false, misc: false };

    fn run(f: &mut Flow, ctx: &Ctx, n: usize, race: &Status) {
        for _ in 0..n {
            f.tick(ctx, &Input::default(), false, race);
        }
    }

    fn drawn(f: &mut Flow, ctx: &Ctx) -> usize {
        let mut out = ui::Output::default();
        f.overlays.draw(ctx, &mut out);
        out.quads().count()
    }

    #[test]
    fn retail_a_race_from_its_screen_to_the_standings_and_again() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = info();
        let idle = Status::default();
        run(&mut f, &ctx, 60, &idle);
        // The screen before the race: the game held, the HUD hidden.
        assert_eq!((f.state, f.race_runs(), f.overlays.hide), (2, false, 1));
        assert!(f.overlays.paused() && drawn(&mut f, &ctx) > 0);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 3, &idle);
        assert_eq!((f.state, f.race_runs()), (3, true));
        // Its close resets the race's sounds (`gamestate_intro_end`).
        assert!(f.events.contains(&Event::Countdown) && f.events.contains(&Event::SoundReset));
        run(&mut f, &ctx, 30, &idle);
        assert_eq!((f.overlays.hide, f.overlays.paused()), (0, false));
        f.tick(&ctx, &Input::default(), false, &Status { started: true, ..idle });
        assert_eq!(f.state, 4);
        let over = Status { over: true, ..idle };
        f.tick(&ctx, &Input::default(), false, &over);
        assert_eq!(f.state, 5);
        // Still moving: the finish's screen comes at 180 ticks and stays.
        run(&mut f, &ctx, 400, &over);
        assert!(f.overlays.showing(0xC) && f.state == 5 && drawn(&mut f, &ctx) > 0);
        // Stopped: the camera's part over, it may close; 3 s after its
        // set-up, the results.
        let stopped = Status { stopped: true, ..over };
        run(&mut f, &ctx, 2, &stopped);
        assert!(f.events.contains(&Event::Decay));
        run(&mut f, &ctx, 10, &stopped);
        // The finish's leave makes the chase camera anew.
        assert_eq!(f.state, 7);
        assert!(f.events.contains(&Event::CameraRecreate));
        run(&mut f, &ctx, 120, &stopped);
        assert!(f.overlays.showing(0xB) && !f.overlays.showing(0xC) && f.overlays.hide == 1);
        assert!(drawn(&mut f, &ctx) > 0);
        // Quick Play's menu waits on Restart: its dialog, Yes, and the race
        // is tried again from its screen.
        f.events.clear();
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert!(f.overlays.showing(0x17) && f.state == 7);
        f.tick(&ctx, &BACK, false, &stopped);
        f.tick(&ctx, &NEXT, false, &stopped);
        assert_eq!(f.events, [Event::Reset]);
        run(&mut f, &ctx, 60, &idle);
        assert_eq!((f.state, f.overlays.hide), (2, 1));
        assert!(f.overlays.showing(8) && !f.overlays.showing(0xB) && !f.overlays.showing(0x17));
    }

    /// From the screen before the race to the finish, stopped: the flow in
    /// the results (state 7).
    fn to_results(f: &mut Flow, ctx: &Ctx) -> Status {
        let idle = Status::default();
        run(f, ctx, 60, &idle);
        f.tick(ctx, &NEXT, false, &idle);
        run(f, ctx, 3, &idle);
        f.tick(ctx, &Input::default(), false, &Status { started: true, ..idle });
        let stopped = Status { over: true, stopped: true, ..idle };
        run(f, ctx, 300, &stopped);
        assert!(f.overlays.showing(0xC));
        run(f, ctx, 300, &stopped);
        assert_eq!(f.state, 7);
        stopped
    }

    #[test]
    fn retail_a_run_in_the_records_shows_the_top_times_then_the_standings() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = info();
        f.overlays.records = r.records.clone();
        // 3:30 on Snow Jam: fifth of the five, as the player crosses.
        f.overlays.records.submit(&crate::records::Run { profile: 0, character: 4, name: "PLAYER 1", event: 0, event_type: 0, kind: 0, result: 12_600, humans: 1, rules: false });
        assert_eq!(f.overlays.records.rank, [4, -1]);
        let stopped = to_results(&mut f, &ctx);
        // The top times first, not the standings.
        run(&mut f, &ctx, 60, &stopped);
        assert!(f.overlays.showing(0xF) && !f.overlays.showing(0xB) && f.overlays.hide == 1);
        assert!(drawn(&mut f, &ctx) > 0);
        // Continue: the standings.
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert!(f.overlays.showing(0xB) && !f.overlays.showing(0xF) && f.overlays.hide == 1);
        // The standings wait on Restart; two on, Records: the top times
        // again (gp−0x9F0 = 1), and Return comes back to the standings.
        f.tick(&ctx, &ON, false, &stopped);
        f.tick(&ctx, &ON, false, &stopped);
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert!(f.overlays.showing(0xF) && !f.overlays.showing(0xB) && f.overlays.choice == 1);
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert!(f.overlays.showing(0xB) && !f.overlays.showing(0xF) && f.overlays.hide == 1 && f.state == 7);
    }

    #[test]
    fn retail_without_a_record_the_results_are_the_standings() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = info();
        f.overlays.records = r.records.clone();
        // 3:36: no place.
        f.overlays.records.submit(&crate::records::Run { profile: 0, character: 4, name: "PLAYER 1", event: 0, event_type: 0, kind: 0, result: 12_960, humans: 1, rules: false });
        let stopped = to_results(&mut f, &ctx);
        run(&mut f, &ctx, 60, &stopped);
        assert!(f.overlays.showing(0xB) && !f.overlays.showing(0xF));
    }

    #[test]
    fn retail_next_event_opens_the_map_and_leaves_for_the_race_chosen() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = info();
        let stopped = to_results(&mut f, &ctx);
        run(&mut f, &ctx, 60, &stopped);
        assert!(f.overlays.showing(0xB));
        // Quick Play's menu waits on Restart; up to Next Event, chosen.
        let up = Input { dirs: [true, false, true, false], ..Input::default() };
        f.tick(&ctx, &up, false, &stopped);
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert!(f.overlays.showing(0x21) && !f.overlays.showing(0xB));
        assert_eq!(f.overlays.map.mode, 1);
        assert!(drawn(&mut f, &ctx) > 0);
        // Back from the peaks: the map closes and the standings come back.
        f.tick(&ctx, &Input { previous: true, ..Input::default() }, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert!(!f.overlays.showing(0x21) && f.overlays.showing(0xB));
        // Again (set up again, the standings' first screen takes the input,
        // its menu still on Next Event: `uistack_step`), and Peak 1, Race,
        // down to Metro-City: the race left for it.
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert!(f.overlays.showing(0x21));
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 5, &stopped);
        assert_eq!(f.overlays.map.level, 1);
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 5, &stopped);
        assert_eq!((f.overlays.map.level, f.overlays.map.category), (2, 0));
        f.events.clear();
        f.tick(&ctx, &DOWN, false, &stopped);
        f.tick(&ctx, &NEXT, false, &stopped);
        let chosen = crate::eventselect::Chosen { event: 1, kind: 0, event_type: 0 };
        assert_eq!(f.events, [Event::NextEvent(chosen)]);
    }

    #[test]
    fn retail_the_pause_menus_restart_sets_the_race_up_in_place() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = info();
        let idle = Status::default();
        run(&mut f, &ctx, 60, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 3, &idle);
        f.tick(&ctx, &Input::default(), false, &Status { started: true, ..idle });
        assert_eq!(f.state, 4);
        f.events.clear();
        // Start: the menu; down to Restart Event, chosen; the dialog's Yes.
        f.tick(&ctx, &Input::default(), true, &idle);
        run(&mut f, &ctx, 120, &idle);
        assert!(f.overlays.paused());
        f.tick(&ctx, &DOWN, false, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 120, &idle);
        f.tick(&ctx, &BACK, false, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        // Set up again in place: state 1 with parameter 2, the game no
        // longer paused, then every overlay closed and the race's screen.
        assert_eq!((f.state, f.param, f.overlays.paused()), (1, 2, false));
        assert_eq!(f.events, [Event::Reset]);
        run(&mut f, &ctx, 60, &idle);
        assert_eq!((f.state, f.overlays.hide), (2, 1));
        assert!(f.overlays.showing(8) && !f.overlays.showing(5) && !f.overlays.showing(0x17));
    }
}
