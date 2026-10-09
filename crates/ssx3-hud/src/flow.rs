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
    /// The race is left for the front end (`race_leave`).
    Leave,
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
    /// The current state's `+0x00` (its next), `+0x08` (a flag it waits
    /// on, set as its screen closes), `+0x10` (a phase) and `+0x14` (a
    /// timer).
    next: u8,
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
    /// The race's states from the event's set-up (state 1 with parameter
    /// 0: the start's next outside World Circuit, `gamestate_start_enter`
    /// `0x235498`; the riders are on the grid).
    pub fn new(overlays: Overlays) -> Flow {
        let mut f = Flow { overlays, state: 0, param: 0, request: None, next: 0, done: false, phase: 0, timer: 0, events: Vec::new() };
        f.enter(1, 0);
        f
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
        self.after_tick();
        if !self.overlays.paused() && start && self.overlays.can_pause() {
            self.overlays.pause();
        }
        self.overlays.tick(ctx, input);
        for r in std::mem::take(&mut self.overlays.requests) {
            match r {
                Request::Restart => self.restart_in_place(),
                // The replay ended, `0x238220`, state 13 at once.
                Request::Retry => self.set_state(13, 0, true, race),
                Request::Leave => self.events.push(Event::Leave),
                // `gamestate_go_next` (`0x231310`).
                Request::GoNext => self.request = Some((self.next, 0)),
            }
        }
        self.step(race);
    }

    /// `0x230298`: the race reset (`0x230170`, the handler set up again,
    /// every rider's reward value cleared), then state 1 with parameter 2
    /// at once (`audio_race_restart` after).
    fn restart_in_place(&mut self) {
        self.events.push(Event::Reset);
        self.request = Some((1, 2));
        self.step(&Status::default());
    }

    /// `gamemodule_set_state` (`0x231240`): the request kept; with `now` a
    /// step at once.
    fn set_state(&mut self, state: u8, param: u32, now: bool, race: &Status) {
        self.request = Some((state, param));
        if now {
            self.step(race);
        }
    }

    /// `gamemodule_state_step` (`0x230F30`): the current state's tick
    /// (state 3 not with a request pending), then a request: the state
    /// leaves and the new one enters with its parameter.
    fn step(&mut self, race: &Status) {
        if !(self.state == 3 && self.request.is_some()) {
            self.state_tick(race);
        }
        if let Some((state, param)) = self.request.take() {
            self.leave();
            self.enter(state, param);
        }
    }

    fn enter(&mut self, state: u8, param: u32) {
        self.state = state;
        self.param = param;
        self.done = false;
        self.next = match state {
            1 => 2,
            2 => 3,
            3 => 4,
            4 => 5,
            5 => 7,
            7 => 14,
            13 => 1,
            _ => 0,
        };
        match state {
            // The event's set-up (`gamestate_setup_enter`, `0x2340A8`): the
            // riders are placed and the intro's NIS prepared (parameters 1
            // and 2), which the port hasn't.
            1 => self.phase = 0,
            // `gamestate_intro_enter` (`0x236A88`): the event's screen
            // (`ov_open_event_screen(2)`, `0x20A940`: a race's is 8) and
            // the game-state kind 1 pushed.
            2 => {
                self.overlays.open(8);
                self.overlays.game_states.push(1);
            }
            // `gamestate_countdown_enter` (`0x2349A8`).
            3 => {
                self.events.push(Event::Countdown);
                self.overlays.close_all();
            }
            // `gamestate_racing_enter` (`0x234CF8`).
            4 => self.overlays.close_all(),
            // `gamestate_finish_enter` (`0x233B28`).
            5 => {
                self.overlays.close_all();
                self.phase = 0;
                self.timer = FINISH_WAIT;
            }
            // `gamestate_results_enter` (`0x236C78`): the event's results
            // screen.
            7 => self.open_results(),
            // `gamestate_retry_enter` (`0x235978`): the race reset; Quick
            // Play goes straight to phase 3.
            13 => {
                self.events.push(Event::Reset);
                self.phase = 3;
            }
            _ => {}
        }
    }

    fn leave(&mut self) {
        match self.state {
            // `gamestate_intro_leave` (`0x236B60`): the word popped.
            2 => {
                self.overlays.game_states.pop();
            }
            // `gamestate_finish_leave` (`0x233EE0`): the next state back
            // to 7.
            5 => self.next = 7,
            // `0x236D78`: every overlay closed.
            7 => self.overlays.close_all(),
            _ => {}
        }
    }

    fn state_tick(&mut self, race: &Status) {
        match self.state {
            // `gamestate_setup_tick` (`0x234288`, its phase at `+0x1C`): 0
            // the NIS loaded, 1 the riders placed, 2 the placement done, 3
            // the NIS's channels idle, then on; a tick each, with no NIS to
            // wait for and the riders placed at once.
            1 => {
                if self.phase < 3 {
                    self.phase += 1;
                } else {
                    self.phase = 4;
                    self.request = Some((self.next, 0));
                }
            }
            // `gamestate_intro_tick` (`0x236B20`). (State 7's goes on to 14,
            // the lodge or the map, which a Quick Play race never asks for.)
            2 => {
                if self.done {
                    self.request = Some((self.next, 0));
                }
            }
            // `gamestate_countdown_tick` (`0x234B40`): at 0, `StartgateOpen`,
            // GO and on.
            3 => {
                if race.started {
                    self.request = Some((self.next, 0));
                }
            }
            // The riders' Race phase (`riders_race_phase_tick`, `0x113DB0`)
            // asks for the finish once the race is over.
            4 => {
                if race.over {
                    self.request = Some((5, 0));
                }
            }
            5 => self.finish_tick(race),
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
    fn finish_tick(&mut self, race: &Status) {
        if self.timer != 0 {
            self.timer -= 1;
            if self.timer == 0 {
                self.overlays.open(0xC);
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
                let info = &self.overlays.info;
                if info.kind == 0 {
                    self.events.push(Event::Decay);
                }
                self.phase = 1;
            }
            1 => {
                self.overlays.finish_message(1);
                self.phase = 2;
            }
            // World Circuit's free ride goes on (`gamestate_go_next`).
            _ => {
                let info = &self.overlays.info;
                if info.mode == 0 && info.kind == 4 {
                    self.request = Some((self.next, 0));
                }
            }
        }
    }

    /// `0x20D018`, each tick before the UI: what the last tick's overlays
    /// left in gp−0x9F4.
    fn after_tick(&mut self) {
        match self.overlays.after {
            1 => self.after_close(),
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
    fn after_close(&mut self) {
        self.overlays.after = 0;
        let Some(id) = self.overlays.first_active() else { return };
        match id {
            // The screens before an event: the state's flag next tick.
            8 | 9 | 0x14 | 0x15 => self.overlays.after = 2,
            // The standings, by the option chosen.
            0xA | 0xB => match self.overlays.choice {
                // Next Heat: the replay ended, state 13 at once.
                1 => self.set_state(13, 0, true, &Status::default()),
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
                // Next Event (the replay ended, the map, 0x21), the
                // Multiplayer standings (0x23) and Replay (the replay menu,
                // 0x11, with the replay): screens the port hasn't.
                3 | 4 | 6 => {}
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
        assert!(f.events.contains(&Event::Countdown));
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
        assert_eq!(f.state, 7);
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
