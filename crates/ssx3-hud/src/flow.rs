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
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    /// The race set up again on its grid (`0x230170`: the world's scripts
    /// reset and started, the cameras' start, the HUD's message 7; the
    /// event's handler set up again, `gamemode_init_handler`; every rider
    /// placed anew by state 1).
    Reset,
    /// The script manager's mission stopped (`wscript_mission_abort`
    /// `0x30B520`: the retry's, the transport's and the teleport's enters).
    MissionAbort,
    /// The countdown begins (state 3's enter, `0x2349A8`: the riders'
    /// Countdown phase, the location's `StartlightBegin`).
    Countdown,
    /// The rivalries decay (the finish, races: `aggression_decay`).
    Decay,
    /// The race is left for the front end (`race_leave(…, 0)`).
    Leave,
    /// The race is left for the lodge (the lodge overlay's Yes: the front
    /// end's resume gp−0x172C = 39, then `race_leave(…, 0)`).
    Lodge,
    /// The profile saved to the memory card (the save dialog's Yes,
    /// `memcard_save_state_new`, `0x2110D0`; the options overlay's Save).
    Save,
    /// The options overlay chose a player's camera (`cam_ctrl_choose`):
    /// the player and the camera's id.
    Camera(usize, u32),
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
    /// World Circuit's rider slots' new-career flags cleared
    /// (`player_set_career_new(…, 0)`, `0x145CB0`: free ride's enter,
    /// state 11, and the results', state 7), which `rider_restart` reads
    /// for a new career's first drop and the front end for free ride's
    /// start at Happiness.
    CareerNewClear,
    /// The player's rider marked DNF (`rider_mark_dnf`, `0x1253D0`: when
    /// it has no finish time yet; the Give Up dialog).
    GiveUp,
    /// State 15 (`gamestate_teleport_enter`, `0x235F30`): the player put
    /// at the event's transport spot (`rider_reset_to_start` with kind 2
    /// and the Mission interface's `+0x10`, [`Overlays::mission_start`]:
    /// 1 from the transport, a session point) and its motion reset
    /// (`rider_reset_motion`), in free ride (the race reset just before).
    Teleport,
    /// State 14 going to another event than the one raced, its phase 2 once
    /// the transport's flight plays: the section manager's relocation
    /// (`+0x1C8`) set and the event's sections streamed in
    /// (`section_stream_event(…, event, 7)`), which begins the event change
    /// ([`Flow::event_ready`] next).
    StreamEvent(u8),
    /// `section_event_ready` (`0x22DF40`): the race setup's event the one
    /// streaming (`+0x1BC`), committed; the start sequence's begin loads its
    /// cinematics (`scriptengine_load_event_files`, `0x2788C0`).
    EventReady(u8),
    /// State 11's phase 0, the event's sections in: the stream asked for
    /// the player's spawn point (`rider_spawn_point`, `0x123F38`) in the
    /// view slot its camera doesn't use, radius 45,000 (gp−0x5170; the
    /// view on, `zones_view_set`).
    StreamArrival,
    /// State 13's phase 0 (World Circuit's retry): the AI riders deleted
    /// and made anew (`0x12B030`, `0x12B000`, `riders_create_ai`).
    AiAnew,
    /// State 13's phase 1 (World Circuit's retry, the riders set up): the
    /// stream asked for the player's start point (`rider_start_point`) in
    /// the view slot its camera doesn't use, radius 45,000 (gp−0x5178;
    /// `zones_view_set`).
    StreamStart,
    /// States 1's and 10's leave (`gamestate_setup_leave` `0x234628`,
    /// `gamestate_start_leave` `0x235740`): with one view, the view slot
    /// its camera doesn't use turned off (the zone manager's `+0x240`), the
    /// one [`Event::StreamArrival`] and [`Event::StreamStart`] turn on.
    OtherViewOff,
    /// State 11's phase 1: the relocation over (`+0x1C8` cleared) and the
    /// event loaded (`section_load_event(…, event, 7)`: activated).
    LoadEvent,
    /// The transport map's Yes (`map_event`, its last call):
    /// `music_set_next_event` (`0x28F280`) with the chosen entry's event.
    MusicNextEvent(u8),
    /// The riders' placement begun by hiding the AI riders and the actors
    /// for good (`riders_ai_hide` `0x12AB20`, `riders_actors_hide`
    /// `0x12AC48`: each shown rider's `+0x884` cleared, `+0x888` the
    /// renderer's frame count + 4): the side sequence's begin, state 1's
    /// phase 1 for a solo placement. [`Status::hiding`] until they settle.
    RidersHide,
    /// State 1's phase 3 for a solo placement, the hidden riders settled:
    /// the AI riders and the actors deleted (`0x12B030`, `0x12B000`).
    RidersDelete,
    /// `riders_setup_step` (`0x1296F8`): a tick of the set-up of the first
    /// computer rider not set up ([`Status::setting_up`]), from state 1's
    /// phase 2, the side sequence's phase 3 and the retry's phase 1.
    RidersSetupStep,
    /// State 1's phase 1 outside a solo placement: in World Circuit with
    /// no AI riders, the actors wanted made (`0x128998`: `+0x94` 0 for a
    /// race, else 2, then `riders_create_actors` `0x129FF8` the missing
    /// ones; nothing outside World Circuit), and `+0x8C` cleared.
    ActorsMake,
    /// State 1's phase 3 (each tick once channel 1 is idle): the actors on
    /// (`+0x8C` = 1 when there are any, `+0x84`): ticked and drawn.
    ActorsOn,
    /// State 1's leave (`gamestate_setup_leave` `0x234628`): the actors
    /// off (`+0x8C` = 0), kept but neither ticked nor drawn.
    ActorsOff,
    /// The side sequence's phase 2, the hidden riders settled: the game
    /// mode selected (free ride's after the transport), the AI count and
    /// characters written and the riders placed (`0x12B030`, `0x12B000`
    /// deleting the AI riders and actors, `0x128958` making the count's).
    SidePlace,
    /// `riders_restart` (`0x1297C8`) outside free ride: state 1's phase 3
    /// as its intro reaches the gate's shot (`riders_restart(0)`,
    /// `0x1289F0`) and its leave (`riders_restart_in(3)`): the riders'
    /// tick count (`+0x08`, `game_tick`) back to 0; the riders it restarts
    /// are where the race's set-up already put them.
    RidersRestart,
    /// State 14's enter with parameter 1–3 (the transport's): the player's
    /// rider restarted (`rider_restart`, `0x11D390`) between its flight's
    /// readying and its start.
    PlayerRestart,
    /// `nis_queue_transport` (`0x27A588`)'s last call:
    /// `music_game_event(20, 1)` (`0x28E5E8`), back to the mountain.
    MusicToMountain,
    /// `gamestate_start_tick` (`0x2356D0`): the transport's flight that
    /// was playing as state 10 entered is over: the section manager's
    /// `+0x1A4` set, which lets the skies' hand-over swap the `SkyBox`
    /// (`section_sky_swap`, `0x22DE88`).
    SkyStart,
    /// State 10 entered from the event change (`gamestate_start_enter`'s
    /// `wscriptman_reset` and `scripts_start`: the world's scripts reset
    /// and started), which the race's load leaves fresh.
    ScriptsReset,
    /// `section_enter_event` (`0x22D6B8`) took the player into the event
    /// raced, of this kind and type (NewRace's), and asked state 1 with
    /// parameter 1: the port leaves free ride for the event's race
    /// (`docs/deviations.md`).
    EnterEvent { kind: u8, event_type: u8 },
    /// `section_enter_event`'s `0x12B180` before NewRace changes: each
    /// rider's run statistics into the career bests
    /// (`score_update_bests_wc`, with no time or score) and cleared
    /// (`trick_stats_reset`), the set-up's type and kind still free ride's.
    RunBests { kind: u8, event_type: u8 },
    /// `music_next_song` (`0x28F808`, the session overlay's Yes): the
    /// race's music on to its next song.
    NextSong,
    /// The audio options chose a radio mode: stored for the character
    /// (`0x158868`) and applied (`music_set_radio_mode`).
    RadioMode(u32),
    /// The radio's Back in a race: the character's songs owned and
    /// playlist stored, the playlist given the music
    /// (`music_set_custom_playlist`).
    Songs { character: u8, owned: u64, playlist: u64 },
    /// The radio's Square on an owned song in a race: that song started.
    PlaySong(usize),
    /// The profile save's name (`Overlays::named`): the player's slot's
    /// (NewPlayer's) name.
    SlotName,
    /// The rewards' list chosen: `reward_event_start` (`0x158EA0`).
    RewardsSeen,
    /// `replay_race_end` (`0x270418`): the results' loop stopped, the
    /// replay closed (state 13).
    ReplayEnd,
    /// `game_start_replay(…, 0, 0, 0)` (`0x26F5C8`): the results' Replay,
    /// a play-back from the start with the replay cameras and music.
    ReplayStart,
    /// `0x2703E0`: the replay asked to loop (behind the results).
    ReplayLoop,
    /// `0x26F6A8`: the play-back stopped (the replay menu).
    ReplayStop,
    /// `0x26F8B0` with 0: the replay buttons read (the replay menu's input).
    ReplayButtons,
    /// The race's save screens' work on the card (overlays 18 and 19): the
    /// replay saved into a replay file, the settings and records into the
    /// settings file, or a file deleted.
    Card(crate::memcard::Job),
    /// `gamestate_start_side_begin` (`0x234E18`) for a World Circuit
    /// back-country event the player never started: the sound object's
    /// `+0x5790` = 0 (the DJ's next banter the first), `+0x6254` and
    /// `+0x578C` = 1.
    BackCountryIntro,
    /// Its tick's phase 0 for event 14: `music_start_side` (`0x28CA70`:
    /// `pktrans`) then `music_pause`.
    MusicStartSide,
    /// State 10's enter (`gamestate_start_enter` `0x235498`), last of
    /// all: `music_resume` (`0x2B37C0`, the song the start side paused
    /// let go) and `speech_stop_for_pktrans` (`0x2A4890`: the speech's
    /// stream stopped when the song's tag is `pktrans`'s, 0x191).
    MusicStartEnter,
    /// `music_session_start` (`0x286FD0`): the challenge's screen before
    /// the run chosen (overlay 0x14's events, `0x1FDBD0`).
    MusicSessionStart,
    /// A Big Challenge's overlays chose: the script manager's result
    /// (`+0x2AC`: 1 start, 2 start again, 3 decline) for the challenge
    /// (`+0x2A0`), which its next tick's `challenge_end` acts on; the UI's
    /// sound (`0x29D3F8`) with 1 and 2.
    Mission(i32, u32),
    /// A peak challenge restarted (its restart dialog's Yes): the race
    /// left for the challenge's back country again, NewRace's event 14, 15
    /// or 16 by its type (`race_leave(…, 1)`).
    PeakRestart,
}

/// What the flow reads of the race each tick.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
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
    /// View 0's screen transition busy (the GameModule's transition
    /// manager 0, `0x230688`: running, `+0x44`, or a capture asked and
    /// pending, its script interface's `+0x44` `0x2E49B8`).
    pub transition: bool,
    /// There are AI riders: the set-up's phase 3 sets the AI on (`+0x8C`,
    /// `+0x14`).
    pub ai: bool,
    /// The section manager's relocation (`+0x1C8`): the transport's.
    pub relocating: bool,
    /// The event loaded's sections all in (`section_event_in(+0x1BC)`,
    /// `0x22D268`).
    pub event_in: bool,
    /// The arrival's view streamed in: its loaded radius over every loaded
    /// location (`zones_view_radius_all`) at least 20,000 (gp−0x516C).
    pub arrival_in: bool,
    /// The retry's view ([`Event::StreamStart`]) streamed in: its loaded
    /// radius over every loaded location at least 20,000 (gp−0x5174).
    pub start_view_in: bool,
    /// The event's handler's `+0x98` (the heats on): the retry's intro
    /// is the riders' and the gate's (3) with it, else the gate's (2).
    pub heats_flag: bool,
    /// A replay plays (the GameModule's `Replay` in state 1–9).
    pub replay: bool,
    /// Riders hidden ([`Event::RidersHide`]) not yet settled: the
    /// renderer's frame count not past the hide's + 4
    /// (`riders_ai_hide_settled` `0x12ABD0`, `riders_actors_hide_settled`
    /// `0x12ACF8`, each rider's `rider_hide_settled` `0x11C0E0`).
    pub hiding: bool,
    /// Computer riders made anew not yet set up (`riders_ready`
    /// `0x12A180` false): the states waiting on it step them
    /// ([`Event::RidersSetupStep`]).
    pub setting_up: bool,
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
    /// `0x278B78`: a situation at the end of a channel's queue with its
    /// flags (1 skippable, 2 passed over by a skip, 8 looping), no rider
    /// cast (the lodge's 0x16 and 0x17, the transport's 0xB on channel 1).
    fn queue(&mut self, _ch: usize, _situation: u32, _flags: u32) {}
    /// `nis_queue_finish` (`0x27A988`): the finish's cinematics on channel
    /// 0 (World Circuit's podium, the Big Challenge's intro), from what the
    /// race left.
    fn queue_finish(&mut self) {}
    /// `nis_queue_transport` (`0x27A588`): the transport's departure and
    /// flight on channel 1 (the helicopter's, or `gondola`'s), started.
    fn queue_transport(&mut self, _gondola: bool, _departure: bool) {}
    /// `nis_transport_arrive` (`0x27A718`): channel 1 on past the flight
    /// (its end transition first); whether it was flying.
    fn transport_arrive(&mut self) -> bool {
        false
    }
    /// `nis_in_flight` (`0x27A7A8`): channel 1 is the one playing (the
    /// engine's `+0x550`) and its first entry is the transport's flight
    /// (situations 0xC–0xE, 0x12–0x14).
    fn in_flight(&self) -> bool {
        false
    }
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
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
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
    /// State 14's `+0x18` (the event to go to; 23 none) and `+0x1C`.
    target: i32,
    wait: bool,
    /// gp−0x1F34: the event the transport map chose (state 14 with
    /// parameter 1 takes it).
    transport_event: i32,
    /// Arrived by the port's reload of an event (the transport from a race
    /// the port can't put away in place, [`Event::StreamEvent`]): state 10
    /// goes on to state 15 (`docs/deviations.md`).
    pub arrive: bool,
    /// The side state (`+0x204`): state 10's start sequence beside the
    /// current state (`gamestate_start_side_begin` `0x234E18`, its tick
    /// `0x234F58`), and one requested (`+0x208`).
    side: Option<Side>,
    side_requested: bool,
    /// State 10's `+0x14` once its start sequence has become the current
    /// state: the back country's intro was queued on channel 1, which
    /// state 10's enter starts in World Circuit.
    start_intro: bool,
    /// The pause opened this tick ([`Self::pause_check`]): the GameModule's
    /// tick then skips the UI engine's tick, the state step and the world
    /// (`0x230A24`–`0x230AF4` branch to the tick's end).
    pause_opened: bool,
    /// State 10's `+0x1C`: the transport's flight was playing as it
    /// entered (`nis_in_flight`).
    start_flight: bool,
    /// The riders' manager in its Race phase as state 11 entered (from
    /// free ride's state 4: native 68's change, `section_event_ready`);
    /// the transport's state 14 put it in PreRace. The riders ride on
    /// through state 11 then ([`Self::race_runs`]).
    ride_on: bool,
    /// What the flow asked of the game since last taken.
    pub events: Vec<Event>,
    /// Watching a saved replay (gp−0x1EC8): the game's load goes to state
    /// 16 and restores the recording's states with its first frame; the
    /// port runs its states to the recording's start again, without the
    /// screen before the race ([`Self::watch_replay`]).
    pub watching: bool,
    /// A replay plays, as the race's status last said ([`Status::replay`]).
    replay: bool,
    /// The states the replay's return frame holds (`replay_save_return`,
    /// taken as a loop or a play-back begins): `replay_race_end` restores
    /// them before the flow goes on, so the state left is the one the
    /// replay interrupted (the results, 7), not the replayed frame's.
    loop_return: Option<States>,
    /// The handler's `+0x98`, as the race's status last said
    /// ([`Status::heats_flag`]).
    heats_flag: bool,
    /// The loading text (the GameModule's `+0x94`), which the states want
    /// by their bits ([`crate::loadtext`]).
    pub loadtext: crate::loadtext::LoadText,
}

impl Default for Flow {
    fn default() -> Self {
        Flow::new(Overlays::default())
    }
}

/// The states as a replay's frame keeps them (`gamemodule_save_state`,
/// `0x231338`, in `snapshot_save`): the current state and its parameter
/// (`+0x214`, `+0x218`), the request and its parameter (`+0x210`,
/// `+0x21C`), and each state's fields (its next, `gamestate_base_save`
/// `0x2339C8`; the set-up's `+0x08`, `+0x10`, `+0x14`, `+0x1C`, the
/// finish's `+0x10`, `+0x14`, …), which the port keeps once for the state
/// it is in. Not the overlays, nor the side state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct States {
    state: u8,
    param: u32,
    request: Option<(u8, u32)>,
    next: u8,
    next_param: u32,
    done: bool,
    phase: u8,
    timer: i32,
    target: i32,
    wait: bool,
}

/// World Circuit's retry waits at least this many ticks for a race
/// (`gamestate_retry_tick`'s 0x78).
const RETRY_WAIT: i32 = 120;

/// State 14's `+0x18` when it goes nowhere.
const NO_EVENT: i32 = 23;

/// State 10's start sequence as the side state: its phase (`+0x10`), its
/// ticks (`+0x18`) and whether the back country's player event plays its
/// intro (`+0x14`).
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct Side {
    phase: u8,
    ticks: i32,
    intro: bool,
    /// The riders hidden at the begin, placed at phase 2 (an event change:
    /// [`Event::RidersHide`], [`Event::SidePlace`]); not at the load, which
    /// sets the race up with its riders itself.
    hide: bool,
}

/// The back country's events (14–16).
fn back_country(event: i32) -> bool {
    (14..=16).contains(&event)
}

impl Flow {
    /// The race's states as the load leaves them: its start sequence run
    /// (the riders on the grid), state 10 entered on the first tick
    /// ([`Self::tick_with`]).
    pub fn new(overlays: Overlays) -> Flow {
        Flow { overlays, state: 0, param: 0, request: None, next: 0, next_param: 0, done: false, phase: 0, timer: 0, target: NO_EVENT, wait: false, transport_event: NO_EVENT, arrive: false, side: None, side_requested: false, start_intro: false, pause_opened: false, start_flight: false, ride_on: false, events: Vec::new(), watching: false, replay: false, loop_return: None, heats_flag: false, loadtext: Default::default() }
    }

    /// The event raced (NewRace's event record's id, `newrace_event_record`;
    /// −1 none).
    fn current_event(&self) -> i32 {
        self.overlays.info.event_id
    }

    /// `section_event_ready` (`0x22DF40`, from `section_tick`'s event
    /// change): state 11 at once, the race setup's event the one loaded
    /// (`+0x1BC`), committed ([`Event::EventReady`]), and state 10's start
    /// sequence asked for as the side state
    /// (`gamemodule_request_side_state`).
    pub fn event_ready(&mut self, event: u8, race: &Status, nis: &mut dyn Cinematics) {
        self.ride_on = self.state == 4;
        self.set_state(11, 0, true, race, nis);
        self.overlays.info.event_id = i32::from(event);
        self.events.push(Event::EventReady(event));
        self.side_requested = true;
    }

    /// `section_change_restart` (`0x22DFE0`): the event change over, state
    /// 10 (not at once). (The riders' manager's `+0x2C`(3) only with the
    /// section manager's `+0x1CC`, which only `0x22E108`, uncalled, sets.)
    pub fn section_restart(&mut self) {
        self.request = Some((10, 0));
    }

    /// `gamemodule_side_state_done` (`0x22DFC0`): no side state, or its
    /// sequence at its end (phase 5).
    pub fn side_done(&self) -> bool {
        self.side.is_none_or(|s| s.phase >= 5)
    }

    /// The state step alone, as the GameModule runs it while a blocking load
    /// holds the race (`0x2306A8`).
    pub fn step_held(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        self.step(race, nis);
    }

    /// Native 68's game states (`native_stream_zone`, `0x301F38`, a
    /// person's rider in a zone's volume): mode 3 state 14 with parameter 2
    /// (the transport map; its sound, `0x2A4710`, not played), mode 4
    /// state 14 with parameter 0 (the lodge), as requests
    /// (`gamemodule_set_state(…, 0)`), in any mode (the stations' volumes
    /// are loaded only where their sections are).
    pub fn zone(&mut self, mode: u8) {
        match mode {
            3 => self.request = Some((14, 2)),
            4 => self.request = Some((14, 0)),
            _ => {}
        }
    }

    /// `section_enter_event` (`0x22D6B8`, native 67's: the player's rider
    /// in an event's start volume, `entry` the ride state's in `0x445A40`):
    /// in World Circuit free ride (NewRace's mode 0, kind 4) with the
    /// section manager's event loaded (`+0x1BC`, `loaded`; not NewRace's)
    /// outside the back country's events (14–16) and with the GameModule racing (state
    /// 4), any entry but 1 sets the event up: the back end's mode 0, the
    /// player's trick statistics and bests (`0x12B180`) and the riders'
    /// manager's `+0x0C` cleared, NewRace's kind and type by the entry (2
    /// race, 3 slope style, 4 big air, 5 half pipe, 6 rival time challenge;
    /// any other free ride's kept), committed, the game mode selected for
    /// the type, and state 1 with parameter 1 (the port makes the event's
    /// handler and riders on [`Event::EnterEvent`], before the step).
    pub fn enter_event(&mut self, entry: u8, loaded: usize) {
        let info = &self.overlays.info;
        if info.mode != 0 || info.kind != 4 || (14..=16).contains(&loaded) || entry == 1 || self.state != 4 {
            return;
        }
        self.events.push(Event::RunBests { kind: info.kind, event_type: info.event_type });
        let (kind, event_type) = match entry {
            2 => (0, 0),
            3 => (1, 1),
            4 => (2, 3),
            5 => (3, 2),
            6 => (5, 4),
            _ => (info.kind, info.event_type),
        };
        self.overlays.info.kind = kind;
        self.overlays.info.event_type = event_type;
        // Free ride kept (no volume on the disc asks this) needs no new
        // riders.
        if kind != 4 {
            self.events.push(Event::EnterEvent { kind, event_type });
        }
        self.request = Some((1, 1));
    }

    /// The transport map's choice (`map_event`'s popup Yes in modes 2–4):
    /// NewRace's kind and type the entry's for the challenges (kinds 5, 6;
    /// the game mode selected), else free ride's when not in it; then by
    /// the map's mode: from the pause menu (2) gp−0x1F34 the event, state
    /// 14 with parameter 1 asked and the game-state word popped; after the
    /// results (3, 4) with state 14 up, its `+0x08` set and its `+0x18` the
    /// event (gp−0x1F34 too); gp−0x9F4 = 3 (the PDA removed, every overlay
    /// closed); the music's next event ([`Event::MusicNextEvent`]).
    fn transport_chosen(&mut self, en: crate::eventselect::Entry) {
        let info = &mut self.overlays.info;
        if matches!(en.kind, 5 | 6) {
            (info.kind, info.event_type) = (en.kind, en.event_type);
        } else if info.kind != 4 {
            (info.kind, info.event_type) = (4, 12);
        }
        let event = i32::from(en.event);
        if matches!(self.overlays.map.mode, 3 | 4) {
            if self.state == 14 {
                self.done = true;
                self.target = event;
                self.transport_event = event;
            }
        } else {
            self.transport_event = event;
            self.request = Some((14, 1));
            self.overlays.game_states.pop();
        }
        self.overlays.after = 3;
        self.events.push(Event::MusicNextEvent(en.event));
    }

    /// The `online` mod's travel to another player's place (`docs/
    /// online.md`, *Dropping near a player*): the transport map's choice of
    /// `event` as the pause menu's map makes it (mode 2, [`Self::
    /// transport_chosen`]), from free ride, the game-state word left alone
    /// (no pause pushed it): free ride's kind and type, state 14 with
    /// parameter 1 (the flight there), the music's next event.
    pub fn transport_to(&mut self, event: u8) {
        let info = &mut self.overlays.info;
        if info.kind != 4 {
            (info.kind, info.event_type) = (4, 12);
        }
        self.transport_event = i32::from(event);
        self.request = Some((14, 1));
        self.overlays.after = 3;
        self.events.push(Event::MusicNextEvent(event));
    }

    /// Whether the riders tick: from the countdown on (before it, set-up
    /// places them and the screen before the race holds the game, kind 1).
    pub fn race_runs(&self) -> bool {
        matches!(self.state, 3 | 4 | 5 | 7) || (self.state == 11 && self.ride_on)
    }

    /// The GameModule's tick took a script's request (`0x230854`: a Big
    /// Challenge's start or failure opened, [`Overlays::open_challenge`]):
    /// the rest of its tick skipped as the pause skips it.
    pub fn request_taken(&mut self) {
        self.pause_opened = true;
    }

    /// The GameModule's pause (`0x230A24`, step 4 of `gamemodule_tick`,
    /// before the world's step): with Start pressed (`gamemodule_pause_wanted`
    /// `0x231830`), no pause menu up and the menu allowed (`ov_can_pause`),
    /// the event's pause menu opens and the game-state kind 2 is pushed.
    /// True when it opened: the caller pauses the sound (`audio_pause`
    /// `0x289898`, the click `0x294C70`) and the rest of the tick skips
    /// the UI, the state step and the world ([`Self::tick_with`]).
    ///
    /// `unplugged` is the human players' pads unplugged, a bit each
    /// (`+0x224`): one unplugged pauses with or without Start, its menu
    /// Return alone. `cinematic_pausable` is the script engine's
    /// `0x278AC8` (`ssx3_race::nis::Nis::pausable`).
    ///
    /// Nothing opens while a replay plays (the GameModule's `+0x28`, the
    /// replay, in states 1–9, at `0x230A24`), as the last status said. (The
    /// other check there, the `PlaybackMan`'s `+0x70` at 1, is its
    /// development play-back, which never runs on the retail disc.)
    pub fn pause_check(&mut self, start: bool, unplugged: u32, cinematic_pausable: bool) -> bool {
        // `gamemodule_pause_wanted`: offline, Start pauses only when
        // `0x231AA8` allows; an unplugged pad pauses regardless.
        self.overlays.unplugged = unplugged;
        let allowed = self.pause_allowed(cinematic_pausable);
        let wanted = unplugged != 0 || (start && allowed);
        if !self.overlays.paused() && wanted && !self.replay && self.overlays.can_pause() {
            self.overlays.return_only = unplugged != 0 || !allowed;
            self.overlays.pause(self.state);
            self.pause_opened = true;
        }
        self.pause_opened
    }

    /// `0x231AA8`: a pause may offer the menu: neither the state requested
    /// (`+0x210`) nor the current one (`+0x214`) is 1, 5, 10 or 14, and
    /// the cinematic playing, if any, allows it (`0x278AC8`).
    fn pause_allowed(&self, cinematic_pausable: bool) -> bool {
        let barred = |s: u8| matches!(s, 1 | 5 | 10 | 14);
        !self.request.is_some_and(|(s, _)| barred(s)) && cinematic_pausable && !barred(self.state)
    }

    /// One tick of the GameModule as far as the overlays go: `0x20D018`,
    /// the pause (Start, when the menu may open: [`Self::pause_check`];
    /// the game crate checks it before the race's step and passes `false`
    /// here), the UI engine's tick, what the overlays asked, then the
    /// state step; on the tick the pause opened, none of the last three.
    pub fn tick(&mut self, ctx: &Ctx, input: &ui::Input, start: bool, race: &Status) {
        self.tick_with(ctx, input, start, race, &mut NoCinematics);
    }

    /// [`Self::tick`] with the script engine's cinematics, which the race's
    /// states start, wait on and stop (`docs/code/nis.md`); the load's start
    /// sequence (state 10's side state, `gamestate_start_side_begin`
    /// `0x234E18` and its tick) queues and readies the intro first.
    pub fn tick_with(&mut self, ctx: &Ctx, input: &ui::Input, start: bool, race: &Status, nis: &mut dyn Cinematics) {
        self.replay = race.replay;
        self.heats_flag = race.heats_flag;
        if self.state == 0 {
            self.load_start(race, nis);
        }
        self.after_tick(nis);
        self.pause_check(start, self.overlays.unplugged, true);
        if std::mem::take(&mut self.pause_opened) {
            return;
        }
        self.overlays.tick(ctx, input);
        // `ov_pulse_tick` (`0x1F31D0`), beside the overlays'.
        self.loadtext.tick();
        // The front end's async loader, which `gamemodule_tick` runs near
        // its end too (`fe_async_tick` at `0x230E50`): the map's picture.
        self.overlays.textures.tick();
        for r in std::mem::take(&mut self.overlays.requests) {
            match r {
                Request::Restart => self.restart_in_place(nis),
                // The replay ended, `0x238220`, state 13 at once.
                Request::Retry => {
                    self.replay_end();
                    self.set_state(13, 0, true, race, nis);
                }
                Request::Leave => {
                    self.race_leave();
                    self.events.push(Event::Leave);
                }
                Request::Save => self.events.push(Event::Save),
                Request::Camera(player, id) => self.events.push(Event::Camera(player, id)),
                Request::NextEvent(c) => {
                    self.race_leave();
                    self.events.push(Event::NextEvent(c));
                }
                Request::Transport(en) => self.transport_chosen(en),
                // Mode 3's Back at the peaks: state 14 goes on where it is.
                Request::Stay => {
                    if self.state == 14 {
                        self.done = true;
                        self.target = self.current_event();
                    }
                }
                Request::GiveUp => self.events.push(Event::GiveUp),
                // `ov_lodge_yesno_event` (`0x1F7328`): state 14's `+0x08`
                // either way; Yes leaves for the lodge.
                Request::Lodge | Request::LodgeDone => {
                    if self.state == 14 {
                        self.done = true;
                    }
                    if r == Request::Lodge {
                        self.race_leave();
                        self.events.push(Event::Lodge);
                    }
                }
                // The session overlay's Yes: the music's next song, state 15
                // (the Mission interface's `+0x10` set by the overlay).
                Request::RadioMode(m) => self.events.push(Event::RadioMode(m)),
                Request::Songs { character, owned, playlist } => self.events.push(Event::Songs { character, owned, playlist }),
                Request::PlaySong(s) => self.events.push(Event::PlaySong(s)),
                Request::SlotName => self.events.push(Event::SlotName),
                Request::RewardsSeen => self.events.push(Event::RewardsSeen),
                Request::ReplayStop => self.events.push(Event::ReplayStop),
                Request::ReplayLoop => self.replay_begin(Event::ReplayLoop),
                Request::ReplayButtons => self.events.push(Event::ReplayButtons),
                Request::Card(j) => self.events.push(Event::Card(j)),
                Request::ReplayStart => self.replay_begin(Event::ReplayStart),
                Request::Session(_) => {
                    self.events.push(Event::NextSong);
                    self.request = Some((15, 0));
                }
                // `0x231310` on the state, its `gamestate_go_next`
                // (`0x233978`): the state's next with its parameter, unless
                // the next is 0.
                Request::StateDone => self.done = true,
                Request::MusicSession => self.events.push(Event::MusicSessionStart),
                Request::Mission(r, id) => self.events.push(Event::Mission(r, id)),
                Request::PeakRestart => self.events.push(Event::PeakRestart),
                Request::GoNext => {
                    if self.next != 0 {
                        self.request = Some((self.next, self.next_param));
                    }
                }
            }
        }
        self.step(race, nis);
    }

    /// The load's start (`gamemodule_load`'s first state, gameflow.md
    /// step 7): state 10's start sequence, then state 10.
    fn load_start(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        // Quick Play's start sequence: channel 0 stopped, the intro for
        // the set-up's mode queued (`0x27A820` with 0) and readied
        // (`0x278C60`); then state 10. World Circuit queues none there
        // (`gamestate_start_side_begin`: `0x27A820(0)` in Quick Play
        // only): its event's intro comes with state 1's parameter 1.
        if self.overlays.info.mode != 0 {
            nis.stop(0);
            nis.queue_intro(0);
            nis.prepare(0);
        } else {
            // World Circuit's: the side state stepped by the load until
            // it is done (`gamemodule_side_state_done`), the 180 ticks
            // a back-country intro waits among them: a thread yield
            // between steps (`0x3E4F80(0)`), no frame.
            self.side_begin(nis, false);
            for _ in 0..240 {
                if self.side_done() {
                    break;
                }
                self.side_tick(race, nis);
            }
        }
        self.request = Some((10, 0));
    }

    /// `race_reset` (`0x230170`): the race's reset ([`Event::Reset`]: the
    /// scripts, the replay, the race, the HUD's message 7, the sounds),
    /// and its `scriptengine_reset` (`0x278708`): both cinematic channels
    /// stopped (`nis_stop_both`).
    fn race_reset(&mut self, nis: &mut dyn Cinematics) {
        self.events.push(Event::Reset);
        nis.stop(0);
        nis.stop(1);
    }

    /// `0x230298`: the race reset (`0x230170`, the handler set up again,
    /// every rider's reward value cleared), then state 1 with parameter 2
    /// at once (`audio_race_restart` after).
    fn restart_in_place(&mut self, nis: &mut dyn Cinematics) {
        self.race_reset(nis);
        self.request = Some((1, 2));
        self.step(&Status::default(), nis);
    }

    /// `race_leave` (`0x230478`)'s part in the race: the replay ended
    /// (`replay_race_end`) and state 6 asked for (not at once), whose enter
    /// asks for state 10 (`gamestate_restart_enter`, `0x233A38`); the race
    /// runs on until the GameModule may leave (`ssx3-game`'s `RaceLeave`).
    fn race_leave(&mut self) {
        self.replay_end();
        self.request = Some((6, 0));
    }

    /// `replay_race_end` (`0x270418`): the replay's end, its return frame
    /// (unless a saved replay) restored at once: the GameModule's states
    /// back to those the loop or play-back began from, so that a state
    /// asked for next leaves the results (state 7's leave, `0x236D78`,
    /// closing every overlay), as `ov_after_close`'s Next Heat does.
    fn replay_end(&mut self) {
        self.events.push(Event::ReplayEnd);
        if let Some(s) = self.loop_return.take()
            && self.replay
            && !self.watching
        {
            self.set_states(&s);
        }
    }

    /// A loop behind the results (`0x2703E0`) or a play-back from the
    /// start (`game_start_replay`) begun: its return frame taken with the
    /// states as they are.
    fn replay_begin(&mut self, e: Event) {
        self.loop_return = Some(self.states());
        self.events.push(e);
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
        // Nothing offline while a pad is unplugged (`+0x224`).
        if self.overlays.unplugged != 0 {
            return;
        }
        if !(self.state == 3 && self.request.is_some()) {
            self.state_tick(race, nis);
        }
        // A requested side state begins, and a side state ticks each step.
        if std::mem::take(&mut self.side_requested) {
            self.side_begin(nis, true);
        }
        if self.side.is_some() {
            self.side_tick(race, nis);
        }
        if let Some((state, param)) = self.request.take() {
            self.leave(nis);
            // The side state that becomes the current state is no longer
            // the side state.
            if state == 10 {
                self.side = None;
            }
            let from = self.state;
            self.enter(state, param, nis);
            if state == 10 && from == 11 {
                self.events.push(Event::ScriptsReset);
            }
        }
    }

    /// `gamestate_start_side_begin` (`0x234E18`): the ticks 0, channel 0
    /// stopped, the cinematics' lists reset and the event's files loaded
    /// (the game's, with [`Event::EventReady`]), the riders' placement
    /// begun; in World Circuit the back country's player event's intro
    /// (`player_event_new`, unread: taken as none), else Quick Play's intro
    /// queued (`0x27A820(0)`); phase 0.
    fn side_begin(&mut self, nis: &mut dyn Cinematics, hide: bool) {
        nis.stop(0);
        let event = self.current_event();
        let mut intro = false;
        if self.overlays.info.mode != 0 {
            nis.queue_intro(0);
        } else if back_country(event) && self.overlays.career.events_done & (1 << event) == 0 {
            // `player_event_new` (`0x145D38`): the player's character's
            // `+0xACC` bit for the event clear.
            intro = true;
            self.events.push(Event::BackCountryIntro);
        }
        self.start_intro = intro;
        self.side = Some(Side { intro, hide, ..Side::default() });
        if hide {
            self.events.push(Event::RidersHide);
        }
    }

    /// `gamestate_start_side_tick` (`0x234F58`), by its phase: 0 once the
    /// files are in (the port's at once), channel 0 readied; without the
    /// intro, a relocation into the back country queues the arrival (0x10,
    /// 0x11, flags 3) on channel 1; 1 once neither channel loads; 2 the
    /// riders placed (World Circuit's free ride and an event without AI
    /// riders on at once; the AI's placement is the race's, which the port
    /// sets up at its load); 3 the riders set up (a step of theirs a tick
    /// till then); 4 the intro's 180 ticks;
    /// 5 done.
    fn side_tick(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        let Some(mut side) = self.side else { return };
        side.ticks += 1;
        let event = self.current_event();
        match side.phase {
            0 => {
                nis.prepare(0);
                if !side.intro {
                    if race.relocating && back_country(event) {
                        nis.queue(1, 0x10, 3);
                        nis.queue(1, 0x11, 3);
                    }
                } else {
                    // The back country's intro on channel 1, flags 3
                    // (`nis_queue_plain`): its movie (0x1D–0x1F), then for
                    // event 14 the music's `pktrans` paused and its own
                    // arrival (0, 1), for 15 and 16 the back country's
                    // (0x10, 0x11); readied.
                    if event == 14 {
                        nis.queue(1, 0x1D, 3);
                        self.events.push(Event::MusicStartSide);
                        nis.queue(1, 0, 3);
                        nis.queue(1, 1, 3);
                    } else {
                        nis.queue(1, if event == 15 { 0x1E } else { 0x1F }, 3);
                        nis.queue(1, 0x10, 3);
                        nis.queue(1, 0x11, 3);
                    }
                    nis.prepare(1);
                }
                side.phase = 1;
            }
            1 => {
                if nis.load_state(0) != 1 && nis.load_state(1) != 1 {
                    side.phase = 2;
                }
            }
            // `riders_ai_hide_settled`, `riders_actors_hide_settled`.
            2 if !race.hiding => {
                if side.hide {
                    self.events.push(Event::SidePlace);
                }
                side.phase = 3;
            }
            3 if race.setting_up => self.events.push(Event::RidersSetupStep),
            3 => side.phase = 4,
            4 if !side.intro || side.ticks >= 180 => side.phase = 5,
            _ => {}
        }
        self.side = Some(side);
    }

    fn enter(&mut self, state: u8, param: u32, nis: &mut dyn Cinematics) {
        self.state = state;
        self.param = param;
        self.done = false;
        // `+0x04`: 0 from each state's constructor; only state 10's enter
        // writes it (`0x235554`: 1 for World Circuit's back country, whose
        // next is 1; else 0).
        self.next_param = 0;
        self.next = match state {
            // `gamestate_start_enter` (`0x235498`): World Circuit outside the
            // back country rides on at once (4); else state 1 (parameter 0).
            10 => {
                let back_country = (14..=16).contains(&self.overlays.info.event_id);
                if self.overlays.info.mode != 0 {
                    1
                } else if self.arrive {
                    // Arrived by the port's transport: placed as state 15
                    // places the player (`docs/deviations.md`), at the
                    // transport's spot (the Mission interface's `+0x10` = 1).
                    self.overlays.mission_start = 1;
                    15
                } else if matches!(self.overlays.info.kind, 4..=6) && !back_country {
                    // Free ride, and a challenge run streaming on into a
                    // station or a course (kinds 5 and 6: its handler kept,
                    // its clock running), rides on.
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
            11 => 10,
            14 => 4,
            15 => 10,
            6 => 8,
            _ => 0,
        };
        match state {
            // `gamestate_restart_enter` (`0x233A38`): state 10 asked for.
            6 => self.request = Some((10, 0)),
            // `gamestate_start_enter` (`0x235498`) outside World Circuit:
            // with no cinematic playing, channel 1 starts, else channel 0,
            // without the start transition's fade in (`0x278C90` with 0, 1).
            10 => {
                self.start_flight = nis.in_flight();
                self.loadtext.hide(0);
                // World Circuit: with the back country's intro (`+0x14`)
                // channel 1 started with its start transition
                // (`nis_play(1, 1, 0)`).
                if self.overlays.info.mode == 0 && self.start_intro {
                    nis.start(1, true, false);
                }
                if self.overlays.info.mode != 0 && !nis.playing() {
                    nis.start(1, false, true);
                    if !nis.playing() {
                        nis.start(0, false, true);
                    }
                }
                // Last in the enter, whatever the mode: the music resumed
                // and the speech stopped for `pktrans`.
                self.events.push(Event::MusicStartEnter);
            }
            // The event's set-up (`gamestate_setup_enter`, `0x2340A8`): with
            // parameter 1 (outside free ride) the intro for the set-up's mode
            // queued and readied on channel 0, with 2 (the restart in place)
            // the gate's alone (`0x278DC8`, `0x27A820`, `0x278C60`).
            1 => {
                self.phase = 0;
                self.loadtext.hide(0);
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
            2 if self.watching => self.request = Some((self.next, self.next_param)),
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
            // `gamestate_racing_enter` (`0x234CF8`): the overlays closed
            // while no replay plays (a play-back runs the states again).
            4 => {
                if !self.replay {
                    self.overlays.close_all();
                }
            }
            // `gamestate_finish_enter` (`0x233B28`): the overlays closed,
            // the cinematic stopped.
            5 => {
                self.overlays.close_all();
                nis.stop(0);
                self.phase = 0;
                self.timer = FINISH_WAIT;
                self.loadtext.show(4);
            }
            // `gamestate_results_enter` (`0x236C78`): the cinematic stopped,
            // the event's results screen.
            // `gamestate_results_enter` (`0x236C78`): in World Circuit each
            // rider slot's new-career flag cleared (`0x145CB0`), the NIS
            // stopped, the results' screen.
            7 => {
                if self.overlays.info.mode == 0 {
                    self.events.push(Event::CareerNewClear);
                }
                nis.stop(0);
                self.open_results();
            }
            // `gamestate_retry_enter` (`0x235978`): the mission stopped,
            // the handler set up again and the race reset; the time and
            // points challenges (kinds 5, 6) and the other modes than World
            // Circuit go straight to phase 3. World Circuit's (the AI count
            // and characters written again and the riders placed, which the
            // port's reset does): for a race (`+0x18` set) the gondola's
            // flight on channel 1 (`nis_queue_transport(1, 0)`), then
            // channel 0 stopped, the intro queued (3 with the handler's
            // `+0x98`, else 2) and readied, the loading text's bit 3;
            // phase 0, its ticks 0.
            13 => {
                self.events.push(Event::MissionAbort);
                self.race_reset(nis);
                let info = &self.overlays.info;
                if matches!(info.kind, 5 | 6) || info.mode != 0 {
                    self.phase = 3;
                } else {
                    // The riders placed: the AI riders and (with two or
                    // more) the actors hidden for good (`0x12AB20`,
                    // `0x12AC48`), which phase 0 waits on.
                    self.events.push(Event::RidersHide);
                    self.wait = info.kind == 0;
                    if self.wait {
                        nis.queue_transport(true, false);
                        // Its last call: `music_game_event(20, 1)`, a new
                        // race song (and with it the song box).
                        self.events.push(Event::MusicToMountain);
                    }
                    nis.stop(0);
                    nis.queue_intro(if self.heats_flag { 3 } else { 2 });
                    nis.prepare(0);
                    self.loadtext.show(3);
                    self.phase = 0;
                    self.timer = 0;
                }
            }
            // `gamestate_transport_enter` (`0x236128`): the mission stopped,
            // the riders' PreRace phase, the player's
            // reward value cleared; `+0x18` none, phase 0, `+0x14` the
            // parameter, `+0x08` and `+0x1C` clear; with parameter 1
            // `+0x08` set and `+0x18` the event the map chose (gp−0x1F34).
            // Going to the event raced: `race_reset`. Parameter 0 queues the
            // lodge's cinematics (0x16 with flags 3, 0x17 with 1) on channel
            // 1, readies and plays them (`nis_play(1, 1, 0)`); 1–3 the
            // transport's (0xB with flags 3, not for 1), readied, the
            // player's `rider_restart`, played (`nis_play(1, param == 2,
            // 0)`).
            14 => {
                self.events.push(Event::MissionAbort);
                self.target = NO_EVENT;
                self.phase = 0;
                self.wait = false;
                if param == 1 {
                    self.done = true;
                    self.target = self.transport_event;
                }
                if self.target == self.current_event() {
                    self.race_reset(nis);
                }
                match param {
                    0 => {
                        nis.queue(1, 0x16, 3);
                        nis.queue(1, 0x17, 1);
                        nis.prepare(1);
                        nis.start(1, true, false);
                    }
                    1..=3 => {
                        if param != 1 {
                            nis.queue(1, 0xB, 3);
                        }
                        nis.prepare(1);
                        self.events.push(Event::PlayerRestart);
                        nis.start(1, param == 2, false);
                    }
                    _ => {}
                }
            }
            // `gamestate_freeride_enter` (`0x236778`): the back end's mode 0,
            // the replay reset, World Circuit's rider slot flags cleared
            // (`0x145CB0`, the new-career flags); phase 0.
            11 => {
                if self.overlays.info.mode == 0 {
                    self.events.push(Event::CareerNewClear);
                }
                self.phase = 0;
            }
            // `gamestate_teleport_enter` (`0x235F30`): the mission stopped,
            // free ride's game mode (`gamemode_select(…, 12)`), the race
            // reset (`0x230170`), the player at the event's transport spot,
            // a fade (the view's transition, not in the port).
            15 => {
                self.events.push(Event::MissionAbort);
                self.arrive = false;
                let info = &mut self.overlays.info;
                (info.kind, info.event_type) = (4, 12);
                self.race_reset(nis);
                self.events.push(Event::Teleport);
            }
            _ => {}
        }
    }

    /// The states for a replay's frame ([`States`]).
    pub fn states(&self) -> States {
        States { state: self.state, param: self.param, request: self.request, next: self.next, next_param: self.next_param, done: self.done, phase: self.phase, timer: self.timer, target: self.target, wait: self.wait }
    }

    /// A frame's states restored (`gamemodule_restore_state`): set as they
    /// were, no state left or entered.
    pub fn set_states(&mut self, s: &States) {
        (self.state, self.param, self.request, self.next, self.next_param) = (s.state, s.param, s.request, s.next, s.next_param);
        (self.done, self.phase, self.timer, self.target, self.wait) = (s.done, s.phase, s.timer, s.target, s.wait);
    }

    /// A saved replay installed at the recording's start
    /// (`gamestate_replay_enter`, `0x236EC0`, state 16's: the replay menu,
    /// 17).
    pub fn watch_replay(&mut self) {
        self.watching = true;
        self.loadtext.hide(0);
        self.overlays.open(0x11);
    }

    fn leave(&mut self, nis: &mut dyn Cinematics) {
        match self.state {
            2 if self.watching => {
                nis.stop(0);
                self.events.push(Event::SoundReset);
            }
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
            // `gamestate_retry_leave` (`0x235DF8`): the loading text's bit
            // 3 cleared.
            13 => self.loadtext.hide(3),
            // `gamestate_setup_leave` and `gamestate_start_leave`: with one
            // view, the other slot's stream view off (their other parts
            // are the race's); state 1's outside free ride with
            // `riders_restart_in(3)`.
            1 | 10 => {
                if self.state == 1 && self.overlays.info.kind != 4 {
                    self.events.push(Event::RidersRestart);
                }
                if self.state == 1 {
                    self.events.push(Event::ActorsOff);
                }
                self.events.push(Event::OtherViewOff);
            }
            _ => {}
        }
    }

    /// State 1's solo placement (`gamestate_setup_tick` phase 1): free
    /// ride (kind 4), and the Time and Points Challenges (kind 5 but type
    /// 4, kind 6 but type 5: not the rival ones).
    fn solo_placement(&self) -> bool {
        let info = &self.overlays.info;
        info.kind == 4 || (info.kind == 5 && info.event_type != 4) || (info.kind == 6 && info.event_type != 5)
    }

    fn state_tick(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        match self.state {
            // `gamestate_start_tick` (`0x2356D0`): once the flight that was
            // playing as it entered is over, the skies' swap allowed; on
            // once channel 1 is idle.
            10 => {
                if self.start_flight && !nis.in_flight() {
                    self.events.push(Event::SkyStart);
                    self.start_flight = false;
                }
                if nis.status(1) == 0 {
                    self.request = Some((self.next, self.next_param));
                }
            }
            // `gamestate_setup_tick` (`0x234288`, its phase at `+0x1C`): 0
            // waits on the cinematic's start transition (`0x278FC0`), 1 the
            // riders placed, 2 the placement done (a step of the computer
            // riders' set-up a tick till they are), 3 channel 1 idle, then channel 0 started
            // if it is only loaded, and on once it is idle or showing the
            // gate (situation 5). Before phase 3 a cinematic at its end
            // waits (paused), after it goes on.
            1 => {
                if self.phase < 3 {
                    self.loadtext.show(2);
                } else {
                    self.loadtext.hide(2);
                }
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
                    1 => {
                        if self.solo_placement() {
                            self.events.push(Event::RidersHide);
                        } else {
                            self.events.push(Event::ActorsMake);
                        }
                        self.phase = 2;
                    }
                    2 if race.setting_up => self.events.push(Event::RidersSetupStep),
                    2 => self.phase = 3,
                    _ => {
                        if nis.status(1) != 0 {
                            return;
                        }
                        self.events.push(Event::ActorsOn);
                        // Started without its transition's fade in with
                        // the AI on (`nis_play(0, +0x14 == 0, 1)`).
                        if nis.load_state(0) == 2 {
                            nis.start(0, !race.ai, true);
                            return;
                        }
                        if nis.status(0) != 0 && nis.situation(0, 0) != 5 {
                            return;
                        }
                        // Outside free ride `riders_restart(0)`
                        // (`0x1289F0`), on every tick this waits.
                        if self.overlays.info.kind != 4 {
                            self.events.push(Event::RidersRestart);
                        }
                        // A solo placement waits for its hidden riders to
                        // settle, then deletes them.
                        if self.solo_placement() {
                            if race.hiding {
                                return;
                            }
                            self.events.push(Event::RidersDelete);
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
            // `gamestate_retry_tick` (`0x235BA0`), counting its ticks: phase
            // 0 once the AI riders have settled hidden (`0x12ABD0`) deletes them and makes them anew
            // ([`Event::AiAnew`]), phase 1 once they are set up
            // (`riders_ready`, else a step of theirs): the AI
            // on and the stream asked for the player's start
            // ([`Event::StreamStart`]); phase 2, for a race, waits until
            // that view is in to 20,000, 120 ticks have passed, channel 0
            // isn't loading (`0x278F00`), nothing waits on its start
            // transition (`0x278FC0`) and view 0's screen transition is
            // idle (`0x230688`, [`Status::transition`]), then the gondola on past its flight
            // (`nis_transport_arrive`); phase 3: state 1 with parameter 3.
            13 => {
                self.timer += 1;
                match self.phase {
                    0 if !race.hiding => {
                        self.events.push(Event::AiAnew);
                        self.phase = 1;
                    }
                    0 => {}
                    1 if race.setting_up => self.events.push(Event::RidersSetupStep),
                    1 => {
                        self.events.push(Event::StreamStart);
                        self.phase = 2;
                    }
                    2 => {
                        if self.wait {
                            if !race.start_view_in || self.timer < RETRY_WAIT || nis.load_state(0) == 1 || nis.waiting() || race.transition {
                                return;
                            }
                            nis.transport_arrive();
                        }
                        self.phase = 3;
                    }
                    _ => self.request = Some((1, 3)),
                }
            }
            14 => self.transport_tick(nis),
            // `gamestate_teleport_tick` (`0x236070`): state 1, parameter 0.
            15 => self.request = Some((1, 0)),
            11 => self.freeride_tick(race, nis),
            _ => {}
        }
    }

    /// `gamestate_freeride_tick` (`0x236838`), with the transport's
    /// relocation (`+0x1C8`): phase 0 once the event's sections are in
    /// (`0x22D268`), the stream asked for the arrival
    /// ([`Event::StreamArrival`]); phase 1 once that is in and the
    /// cinematic doesn't wait on its start transition (`0x278FC0`): the
    /// transport on past its flight (`0x27A718`), the relocation over and
    /// the event loaded ([`Event::LoadEvent`]), phase 2.
    fn freeride_tick(&mut self, race: &Status, nis: &mut dyn Cinematics) {
        if !race.relocating {
            return;
        }
        match self.phase {
            0 if race.event_in => {
                self.events.push(Event::StreamArrival);
                self.phase = 1;
            }
            // (`0x236930`: and view 0's screen transition idle, as the
            // retry's phase 2.)
            1 if race.arrival_in && !race.transition && !nis.waiting() => {
                nis.transport_arrive();
                self.events.push(Event::LoadEvent);
                self.phase = 2;
            }
            _ => {}
        }
    }

    /// `gamestate_transport_tick` (`0x2362F0`), by its phase (`+0x10`).
    fn transport_tick(&mut self, nis: &mut dyn Cinematics) {
        let (event_id, kind, mode) = (self.overlays.info.event_id, self.overlays.info.kind, self.overlays.info.mode);
        match self.phase {
            // Once channel 1 is idle or at its end: parameter 0 the lodge
            // (31, `98enterlodge`), 2 the transport map (0x21; its mode 3
            // after free ride beyond the courses, event past 16, else 4),
            // either with the game-state kind 2 pushed and `+0x08` cleared;
            // 1 and 3 straight on.
            0 => {
                if !matches!(nis.status(1), 0 | 4 | 5) {
                    return;
                }
                let opened = match self.param {
                    0 => Some(0x1F),
                    2 => {
                        self.overlays.map.mode = if event_id > 16 && kind == 4 { 3 } else { 4 };
                        Some(0x21)
                    }
                    _ => None,
                };
                if let Some(id) = opened {
                    if self.overlays.open(id) {
                        self.overlays.game_states.push(2);
                        self.done = false;
                    } else {
                        self.done = true;
                    }
                }
                self.phase = 1;
            }
            // Once `+0x08`: the skip's debounce 30, the word popped (not
            // for parameter 1); parameter 0 on to phase 2; the event raced
            // (outside the back country) state 15 (the Mission interface's
            // `+0x10` = 1, the transport spot's id); the back country's in
            // World Circuit clears `+0x08`; else the transport's cinematic
            // (`0x27A588`) and phase 2.
            1 => {
                if !self.done {
                    return;
                }
                nis.skip_debounce(30);
                if self.param != 1 {
                    self.overlays.game_states.pop();
                }
                if self.param == 0 {
                    self.phase = 2;
                    return;
                }
                if self.target == event_id && !back_country(self.target) {
                    self.phase = 3;
                    self.overlays.mission_start = 1;
                    self.request = Some((15, 0));
                    return;
                }
                if back_country(self.target) && mode == 0 {
                    self.done = false;
                }
                // `nis_queue_transport`: the gondola between the peaks, the
                // helicopter to or from the back country.
                nis.queue_transport(!back_country(event_id) && !back_country(self.target), true);
                // Its last call: `music_game_event(20, 1)`, back to the
                // mountain.
                self.events.push(Event::MusicToMountain);
                self.phase = 2;
            }
            // Parameter 0 goes on (state 4). Else on channel 1's first
            // entry: the transition (0xD, 0x13) sets the loading text's bit
            // 0 and waits; the flight (0xE, 0x14)
            // with `+0x08` set streams the event in (`+0x1C` cleared,
            // [`Event::StreamEvent`]) and goes to phase 3, else sets
            // `+0x08` and `+0x1C` and streams on the next tick.
            2 => {
                if self.param == 0 {
                    self.phase = 3;
                    self.request = Some((self.next, self.next_param));
                    return;
                }
                let situation = nis.situation(1, 0);
                if matches!(situation, 0xD | 0x13) {
                    self.loadtext.show(0);
                }
                if !matches!(situation, 0xE | 0x14) {
                    return;
                }
                if !self.done {
                    self.done = true;
                    self.wait = true;
                    return;
                }
                self.wait = false;
                if let Ok(e) = u8::try_from(self.target) {
                    self.events.push(Event::StreamEvent(e));
                }
                self.phase = 3;
            }
            // Phase 3 does nothing: the stream's event change moves the game
            // on (`section_tick`, [`Flow::event_ready`]).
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
            // While a replay plays the screen never opens (the timer spent).
            if self.timer == 0 && !self.replay {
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
                // podium when a human placed in the top three (and the Big
                // Challenge's intro when due), which a Quick Play race never
                // queues; with one queued state 12 shows it.
                nis.stop(0);
                nis.queue_finish();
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
                    self.loadtext.hide(4);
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
                self.replay_end();
                self.done = true;
            }
            // The PDA removed (`0x20D1D8`), every overlay closed.
            3 => {
                self.overlays.after = 0;
                self.overlays.remove_pda();
                self.overlays.close_all();
            }
            // On to state 14 with parameter 2 (the transport map: World
            // Circuit's Go To Map).
            4 => {
                self.overlays.after = 0;
                self.request = Some((14, 2));
            }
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
                1 => {
                    self.replay_end();
                    self.set_state(13, 0, true, &Status::default(), nis);
                }
                // Go To Map: the replay ended, on to the map.
                2 => {
                    self.replay_end();
                    self.overlays.after = 4;
                }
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
                    self.replay_end();
                    self.overlays.map.mode = 1;
                    self.overlays.open(0x21);
                }
                // Replay: the replay ended (the results' loop stopped), the
                // replay menu (0x11) and a play-back from the start.
                6 => {
                    self.replay_end();
                    self.overlays.open(0x11);
                    self.replay_begin(Event::ReplayStart);
                }
                // The Multiplayer standings (0x23): a screen the port
                // hasn't.
                4 => {}

                // Any other choice goes on as the top times do.
                _ => self.after_top_times(),
            },
            0xF => self.after_top_times(),
            // A peak challenge's results: Go To Map (the replay ended,
            // gp−0x9F4 = 4), Restart (the dialog, not from the pause menu)
            // or Quit (its dialog, whether online or not); nothing else.
            0x16 => match self.overlays.choice {
                2 => self.overlays.after = 4,
                5 => {
                    self.overlays.from_pause = false;
                    self.overlays.open(0x17);
                }
                8 => {
                    self.overlays.open(0x18);
                }
                _ => {}
            },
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
    /// (`0x20A8F8`: a race's are the final standings, 11). The rewards
    /// (`0x158FA0`'s log counted, `0x15A760`, or the Reward interface's
    /// `+0x10`) come only from World Circuit's events. Outside the peak
    /// challenges (types 6–11) the replay is asked to loop behind them
    /// (`0x2703E0`).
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
        } else if o.reward_log.any() {
            0x10
        } else {
            crate::overlay::results_screen(o.info.event_type, o.info.heat)
        };
        o.open(next);
        if !(6..=11).contains(&o.info.event_type) {
            self.replay_begin(Event::ReplayLoop);
        }
    }


    /// `ov_after_close` with the top times on top (and the standings'
    /// choices it doesn't name): the save (19) when gp−0x9F0 is 0x13, which
    /// the port hasn't; else the rewards' list (16) when there are any, else
    /// the results screen.
    fn after_top_times(&mut self) {
        let o = &mut self.overlays;
        let next = if o.choice == 0x13 {
            0x13
        } else if o.reward_log.any() {
            0x10
        } else {
            crate::overlay::results_screen(o.info.event_type, o.info.heat)
        };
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
        // The dump at `SSX3_EXTRACTED`, else at the repository's root (as
        // `draw.rs`'s retail tests); none, and the test skips.
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        if !root.join("SLES_516.97").is_file() {
            return None;
        }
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

    const NEXT: Input = Input { dirs: [false; 4], select: false, next: true, previous: false, option: false, misc: false, r1: false, l1: false, cam: crate::ui::Cam { zoom: 0.0, rotate: 0.0, pan: 0.0 }, key: None };
    const BACK: Input = Input { dirs: [true, false, true, false], select: false, next: false, previous: false, option: false, misc: false, r1: false, l1: false, cam: crate::ui::Cam { zoom: 0.0, rotate: 0.0, pan: 0.0 }, key: None };
    const DOWN: Input = Input { dirs: [false, true, false, false], select: false, next: false, previous: false, option: false, misc: false, r1: false, l1: false, cam: crate::ui::Cam { zoom: 0.0, rotate: 0.0, pan: 0.0 }, key: None };
    /// On a menu that runs down or across.
    const ON: Input = Input { dirs: [false, true, false, true], select: false, next: false, previous: false, option: false, misc: false, r1: false, l1: false, cam: crate::ui::Cam { zoom: 0.0, rotate: 0.0, pan: 0.0 }, key: None };

    fn run(f: &mut Flow, ctx: &Ctx, n: usize, race: &Status) {
        for _ in 0..n {
            f.tick(ctx, &Input::default(), false, race);
        }
    }

    /// The transport's cinematics as far as the flow asks: the flight on
    /// channel 1 from `queue_transport` until `transport_arrive`.
    #[derive(Default)]
    struct Flights {
        queued: Option<bool>,
        flying: bool,
    }

    impl Cinematics for Flights {
        fn queue_intro(&mut self, _: u32) {}
        fn prepare(&mut self, _: usize) {}
        fn start(&mut self, _: usize, _: bool, _: bool) -> u8 {
            0
        }
        fn stop(&mut self, _: usize) {}
        fn status(&self, ch: usize) -> u8 {
            u8::from(ch == 1 && self.flying)
        }
        fn situation(&self, ch: usize, _: usize) -> u32 {
            if ch == 1 && self.flying { 0xE } else { 28 }
        }
        fn load_state(&self, _: usize) -> u8 {
            0
        }
        fn waiting(&self) -> bool {
            false
        }
        fn playing(&self) -> bool {
            self.flying
        }
        fn pause(&mut self, _: usize, _: bool) {}
        fn count(&self, _: usize) -> usize {
            0
        }
        fn letterbox_off(&mut self) {}
        fn skip_debounce(&mut self, _: i32) {}
        fn queue_transport(&mut self, gondola: bool, _: bool) {
            self.queued = Some(gondola);
            self.flying = true;
        }
        fn transport_arrive(&mut self) -> bool {
            std::mem::take(&mut self.flying)
        }
    }

    /// The calls the flow makes on the cinematics.
    #[derive(Default)]
    struct Log(Vec<String>);

    impl Cinematics for Log {
        fn queue_intro(&mut self, w: u32) {
            self.0.push(format!("intro {w}"));
        }
        fn prepare(&mut self, ch: usize) {
            self.0.push(format!("prepare {ch}"));
        }
        fn start(&mut self, ch: usize, t: bool, now: bool) -> u8 {
            self.0.push(format!("start {ch} {t} {now}"));
            3
        }
        fn stop(&mut self, ch: usize) {
            self.0.push(format!("stop {ch}"));
        }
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
        fn queue(&mut self, ch: usize, situation: u32, flags: u32) {
            self.0.push(format!("queue {ch} {situation:#x} {flags}"));
        }
    }

    /// `race_leave`: the replay ended, state 6 asked for (not at once),
    /// whose enter asks for the start (10), as the race runs on until the
    /// GameModule may leave.
    #[test]
    fn the_leave_restarts_through_state_6() {
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 1, ..info() };
        f.state = 4;
        f.race_leave();
        assert_eq!((f.events.as_slice(), f.state), ([Event::ReplayEnd].as_slice(), 4));
        let mut nis = Log::default();
        f.step(&Status::default(), &mut nis);
        assert_eq!(f.state, 6);
        f.step(&Status::default(), &mut nis);
        assert_eq!(f.state, 10);
    }

    #[test]
    fn the_back_country_plays_its_movie_the_first_time() {
        for (event, movie, after) in [(14, "0x1d", ["0x0", "0x1"]), (15, "0x1e", ["0x10", "0x11"]), (16, "0x1f", ["0x10", "0x11"])] {
            let mut f = Flow::new(Overlays::default());
            f.overlays.info = RaceInfo { mode: 0, kind: 4, event_type: 12, event_id: event, ..info() };
            let mut nis = Log::default();
            f.load_start(&Status::default(), &mut nis);
            f.step(&Status::default(), &mut nis);
            let want = ["stop 0".to_string(), "prepare 0".into(), format!("queue 1 {movie} 3"), format!("queue 1 {} 3", after[0]), format!("queue 1 {} 3", after[1]), "prepare 1".into(), "start 1 true false".into()];
            assert_eq!(nis.0, want, "event {event}");
            assert_eq!(f.events.first(), Some(&Event::BackCountryIntro));
            assert_eq!(f.events.contains(&Event::MusicStartSide), event == 14);
            // Started before: none.
            let mut f = Flow::new(Overlays::default());
            f.overlays.info = RaceInfo { mode: 0, kind: 4, event_type: 12, event_id: event, ..info() };
            f.overlays.career.events_done = 1 << event;
            let mut nis = Log::default();
            f.load_start(&Status::default(), &mut nis);
            f.step(&Status::default(), &mut nis);
            assert_eq!(nis.0, ["stop 0", "prepare 0"]);
        }
    }

    /// A peak challenge streaming on into a station rides on (state 10's
    /// next is 4, not the set-up); its results' choices: Go To Map on to
    /// the transport map, Restart and Quit their dialogs.
    #[test]
    fn a_peak_challenge_rides_on_and_its_results_choose() {
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 5, event_type: 6, event_id: 14, ..info() };
        let mut nis = Log::default();
        f.state = 4;
        f.event_ready(18, &Status::default(), &mut nis);
        assert_eq!(f.state, 11);
        f.enter(10, 0, &mut nis);
        assert_eq!((f.next, f.next_param), (4, 0));
        f.overlays.info.event_id = 14;
        f.enter(10, 0, &mut nis);
        assert_eq!((f.next, f.next_param), (1, 1));
        for (choice, after, dialog) in [(2, 4, None), (5, 0, Some(0x17)), (8, 0, Some(0x18)), (7, 0, None)] {
            let mut f = Flow::new(Overlays::default());
            f.overlays.info = RaceInfo { mode: 0, kind: 5, event_type: 6, event_id: 0, ..info() };
            f.overlays.open(0x16);
            f.overlays.choice = choice;
            f.after_close(&mut nis);
            assert_eq!(f.overlays.after, after, "choice {choice}");
            assert_eq!((f.overlays.showing(0x17), f.overlays.showing(0x18)), (dialog == Some(0x17), dialog == Some(0x18)), "choice {choice}");
        }
    }

    /// World Circuit's retry of a race (`gamestate_retry_enter`, its
    /// tick): the gondola's flight and the intro queued, the loading text's
    /// bit 3, the stream asked for the start, then the wait for that view
    /// and 120 ticks before the gondola goes on and state 1 is asked for.
    #[test]
    fn next_heat_over_the_loop_leaves_the_results() {
        // The standings up in state 7 and the loop behind them begun; the
        // loop's frames lay the race's states (4) over the flow's.
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 0, heat: 1, ..info() };
        f.state = 7;
        f.overlays.open(0xB);
        f.replay_begin(Event::ReplayLoop);
        f.events.clear();
        f.replay = true;
        let mut frame = f.states();
        frame.state = 4;
        f.set_states(&frame);
        // Next Heat: `replay_race_end` gives the results back before
        // state 13 is entered, so state 7's leave closes the standings.
        f.overlays.choice = 1;
        let mut nis = Flights::default();
        f.after_close(&mut nis);
        assert_eq!(f.state, 13);
        assert!(f.overlays.closing(0xB), "the standings closed by state 7's leave");
        assert_eq!(f.events.first(), Some(&Event::ReplayEnd));
    }

    #[test]
    fn world_circuits_retry_waits_for_its_view_and_the_flight() {
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 0, event_type: 0, event_id: 0, ..info() };
        let mut nis = Flights::default();
        f.heats_flag = true;
        f.set_state(13, 0, true, &Status::default(), &mut nis);
        assert_eq!(f.state, 13);
        assert_eq!(nis.queued, Some(true));
        assert!(f.events.contains(&Event::Reset));
        assert!(f.events.contains(&Event::MusicToMountain), "the flight's music_game_event(20, 1)");
        assert_eq!(f.loadtext.wanted & 8, 8);
        let mut ticks = 0;
        let streamed = Status { start_view_in: true, ..Status::default() };
        while f.state == 13 && ticks < 300 {
            let race = if ticks < 50 { Status::default() } else { streamed };
            f.step(&race, &mut nis);
            ticks += 1;
        }
        assert!(f.events.contains(&Event::StreamStart));
        assert_eq!(f.state, 1);
        assert!(!nis.flying, "the gondola on past its flight");
        assert!(ticks > RETRY_WAIT as usize, "{ticks}");
        assert_eq!(f.loadtext.wanted & 8, 0);
        // Quick Play's goes straight to phase 3.
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 1, kind: 0, ..info() };
        let mut nis = Flights::default();
        f.set_state(13, 0, true, &Status::default(), &mut nis);
        assert_eq!((f.phase, nis.queued), (3, None));
    }

    /// The retry's phase 1 steps the computer riders' set-up a tick at a
    /// time (`riders_setup_step`) and moves on the tick it finds them set
    /// up.
    #[test]
    fn the_retry_waits_for_the_riders_set_up() {
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 0, event_type: 0, event_id: 0, ..info() };
        let mut nis = Flights::default();
        f.set_state(13, 0, true, &Status::default(), &mut nis);
        f.step(&Status::default(), &mut nis);
        assert!(f.events.contains(&Event::AiAnew));
        let setting = Status { setting_up: true, ..Status::default() };
        for _ in 0..5 {
            f.events.clear();
            f.step(&setting, &mut nis);
            assert_eq!(f.events, [Event::RidersSetupStep]);
        }
        f.events.clear();
        f.step(&Status::default(), &mut nis);
        assert!(f.events.contains(&Event::StreamStart));
    }

    #[test]
    fn the_transport_streams_the_next_event_in_place() {
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 4, event_type: 12, event_id: 14, ..info() };
        let mut nis = Flights::default();
        let mut race = Status::default();
        f.state = 4;
        // From the back country's Happiness (14) to Snow Jam (0): the map's
        // choice, state 14 with parameter 1.
        f.transport_event = 0;
        f.request = Some((14, 1));
        for _ in 0..3 {
            f.step(&race, &mut nis);
        }
        // Phase 1 queued the helicopter's flight (to or from the back
        // country); phase 2 streams once it flies.
        assert_eq!(nis.queued, Some(false));
        // Its last call: the music back to the mountain.
        // The transport stops any mission (03da1a6), then the music goes back
        // to the mountain.
        assert_eq!(f.events, [Event::MissionAbort, Event::PlayerRestart, Event::MusicToMountain]);
        f.events.clear();
        f.step(&race, &mut nis);
        assert_eq!(f.events, [Event::StreamEvent(0)]);
        f.events.clear();
        race.relocating = true;
        // The section tick's event change: state 11, the start sequence
        // beside it.
        f.event_ready(0, &race, &mut nis);
        assert_eq!((f.state, f.overlays.info.event_id), (11, 0));
        // (State 11's enter clears World Circuit's new-career flags.)
        assert_eq!(f.events, [Event::CareerNewClear, Event::EventReady(0)]);
        f.events.clear();
        // The start sequence's begin hides the race's AI riders for good.
        f.step(&race, &mut nis);
        assert!(f.events == [Event::RidersHide] && !f.side_done());
        f.events.clear();
        race.hiding = true;
        race.event_in = true;
        f.step(&race, &mut nis);
        assert_eq!(f.events, [Event::StreamArrival]);
        f.events.clear();
        race.arrival_in = true;
        f.step(&race, &mut nis);
        assert_eq!(f.events, [Event::LoadEvent]);
        assert!(!nis.flying);
        race.relocating = false;
        // Its placement waits for the hidden riders to settle.
        for _ in 0..4 {
            f.step(&race, &mut nis);
        }
        assert!(!f.side_done() && !f.events.contains(&Event::SidePlace), "{:?}", f.events);
        f.events.clear();
        race.hiding = false;
        for _ in 0..4 {
            f.step(&race, &mut nis);
        }
        assert!(f.side_done());
        assert_eq!(f.events, [Event::SidePlace]);
        // The change's restart: state 10 (its enter resuming the music),
        // its scripts reset, then free ride on Snow Jam (state 4) once
        // channel 1 is idle.
        f.events.clear();
        f.section_restart();
        f.step(&race, &mut nis);
        assert_eq!((f.state, f.events.as_slice()), (10, &[Event::MusicStartEnter, Event::ScriptsReset][..]));
        f.step(&race, &mut nis);
        assert_eq!(f.state, 4);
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
        // The retry stops any mission (03da1a6) before the reset.
        assert_eq!(f.events, [Event::ReplayEnd, Event::MissionAbort, Event::Reset]);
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
        // Again (set up again: its screens were destroyed as it closed,
        // `uistate_exit` `0x39DFF0`, so the menu is back on Restart; up to
        // Next Event), and Peak 1, Race, down to Metro-City: the race left
        // for it.
        f.tick(&ctx, &up, false, &stopped);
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
        // `race_leave(…, 1)`: the replay ended first.
        assert_eq!(f.events, [Event::ReplayEnd, Event::NextEvent(chosen)]);
    }

    /// World Circuit's free ride at Happiness: Start, the free ride menu
    /// (3); Transport, the map in mode 2; Peak 1, Race, Snow Jam, Yes:
    /// state 14 with parameter 1 sets out for Snow Jam.
    #[test]
    fn retail_free_rides_transport_sets_out_for_an_event() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 4, event_type: 12, event_id: 14, ..info() };
        let idle = Status::default();
        run(&mut f, &ctx, 30, &idle);
        assert_eq!(f.state, 4);
        f.tick(&ctx, &Input::default(), true, &idle);
        run(&mut f, &ctx, 120, &idle);
        assert!(f.overlays.showing(3) && f.overlays.paused());
        f.tick(&ctx, &DOWN, false, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 120, &idle);
        assert!(f.overlays.showing(0x21));
        assert_eq!(f.overlays.map.mode, 2);
        assert!(drawn(&mut f, &ctx) > 0);
        for level in [1, 2] {
            f.tick(&ctx, &NEXT, false, &idle);
            run(&mut f, &ctx, 5, &idle);
            assert_eq!(f.overlays.map.level, level);
        }
        // Snow Jam: the popup asks; Yes.
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 5, &idle);
        assert_eq!(f.state, 4);
        f.events.clear();
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 5, &idle);
        // State 14 waits for the transport's flight (none without the
        // cinematics) to stream Snow Jam in; the map's choice tells the
        // music the next event (Snow Jam, 0) and the departure leaves the
        // event's music for the mountain's; the player restarted as it enters.
        assert_eq!(f.events, [Event::MusicNextEvent(0), Event::MissionAbort, Event::PlayerRestart, Event::MusicToMountain]);
        assert_eq!((f.state, f.param, f.phase, f.target), (14, 1, 2, 0));
        assert!(!f.overlays.paused() && !f.overlays.showing(0x21) && !f.overlays.showing(3));
    }

    /// Peak 2 open but its back country never started: choosing it on the
    /// transport map asks to go there (Ruthless's free ride, event 15).
    #[test]
    fn retail_a_new_peak_asks_to_go_there() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 4, event_type: 12, event_id: 14, ..info() };
        f.overlays.career.peak_locked = [false, true];
        let idle = Status::default();
        run(&mut f, &ctx, 30, &idle);
        f.tick(&ctx, &Input::default(), true, &idle);
        run(&mut f, &ctx, 120, &idle);
        f.tick(&ctx, &DOWN, false, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 120, &idle);
        assert!(f.overlays.showing(0x21));
        // Up to Peak 2 and chosen: the popup, the level kept.
        f.tick(&ctx, &Input { dirs: [true, false, false, false], ..Input::default() }, false, &idle);
        run(&mut f, &ctx, 5, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 5, &idle);
        assert_eq!(f.overlays.map.level, 0);
        // Yes: off to Ruthless's free ride.
        f.events.clear();
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 5, &idle);
        assert_eq!((f.state, f.phase, f.target), (14, 2, 15));
        // Started there once: no popup, on to the modes.
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, kind: 4, event_type: 12, event_id: 14, ..info() };
        f.overlays.career.peak_locked = [false, true];
        f.overlays.career.events_done = 1 << 15;
        run(&mut f, &ctx, 30, &idle);
        f.tick(&ctx, &Input::default(), true, &idle);
        run(&mut f, &ctx, 120, &idle);
        f.tick(&ctx, &DOWN, false, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 120, &idle);
        f.tick(&ctx, &Input { dirs: [true, false, false, false], ..Input::default() }, false, &idle);
        run(&mut f, &ctx, 5, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 5, &idle);
        assert_eq!((f.overlays.map.level, f.overlays.map.peak), (1, 1));
    }

    /// A World Circuit race's standings: Go To Map, state 14 and the map in
    /// mode 4; the race's own event again: state 15 puts the player back
    /// at its start in free ride, and on to riding.
    #[test]
    fn retail_go_to_map_after_a_race_puts_the_player_back_in_free_ride() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = RaceInfo { mode: 0, ..info() };
        let stopped = to_results(&mut f, &ctx);
        run(&mut f, &ctx, 60, &stopped);
        assert!(f.overlays.showing(0xB));
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 120, &stopped);
        assert_eq!(f.state, 14);
        assert!(f.overlays.showing(0x21) && f.overlays.paused());
        assert_eq!(f.overlays.map.mode, 4);
        // Back at the peaks does nothing in mode 4.
        f.tick(&ctx, &Input { previous: true, ..Input::default() }, false, &stopped);
        run(&mut f, &ctx, 5, &stopped);
        assert!(f.overlays.showing(0x21));
        for level in [1, 2, 2] {
            f.tick(&ctx, &NEXT, false, &stopped);
            run(&mut f, &ctx, 5, &stopped);
            assert_eq!(f.overlays.map.level, level);
        }
        f.events.clear();
        f.tick(&ctx, &NEXT, false, &stopped);
        run(&mut f, &ctx, 30, &Status::default());
        assert!(f.events.contains(&Event::Teleport) && f.events.contains(&Event::Reset), "{:?}", f.events);
        assert_eq!((f.state, f.overlays.info.kind, f.overlays.paused()), (4, 4, false));
        // Riding into the start volume again: the race.
        f.events.clear();
        f.enter_event(2, 0);
        assert_eq!(f.events, [Event::RunBests { kind: 4, event_type: 12 }, Event::EnterEvent { kind: 0, event_type: 0 }]);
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

    #[test]
    fn retail_an_unplugged_pad_pauses_with_return_alone_and_start_waits_out_the_intro() {
        let Some(r) = retail() else { return };
        let ctx = Ctx { lui: &r.a.textures, strings: &r.strings, fonts: [&r.a.fefont, &r.a.hudfont] };
        let mut f = Flow::new(Overlays::default());
        f.overlays.info = info();
        let idle = Status::default();
        f.tick(&ctx, &Input::default(), false, &idle);
        // State 10 (the start): Start doesn't pause (`0x231AA8`).
        assert_eq!(f.state, 10);
        assert!(!f.pause_check(true, 0, true));
        run(&mut f, &ctx, 60, &idle);
        f.tick(&ctx, &NEXT, false, &idle);
        run(&mut f, &ctx, 3, &idle);
        f.tick(&ctx, &Input::default(), false, &Status { started: true, ..idle });
        assert_eq!(f.state, 4);
        // A cinematic that doesn't allow it: no pause on Start.
        assert!(!f.pause_check(true, 0, false));
        // A replay playing: no pause, Start or unplugged.
        f.replay = true;
        assert!(!f.pause_check(true, 1, true));
        f.replay = false;
        // The pad unplugged: the menu without Start, its tick skipping the
        // UI and the state step; Return alone offered.
        assert!(f.pause_check(false, 1, true));
        f.tick(&ctx, &Input::default(), false, &idle);
        assert!(f.overlays.paused() && f.overlays.return_only);
        assert_eq!(f.state, 4);
    }
}
