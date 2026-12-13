//! The in-race overlays (`cOVStateOverlay`, `docs/code/ui.md`, *The
//! overlays*) on the UI engine's stack (`uistack_step`, `0x39E800`): the
//! pause menu (`31paus_freeride`; menu 5, a race outside World Circuit),
//! the yes/no dialogs it opens (`87yndialog`), and the resident behind
//! them that draws the PDA (`PDATemplate` and `bganim1`, `0x20D158`); the
//! screen before the race (`40race_pre`, 8), the finish (`finishov`, 12)
//! and the standings after it (`43final_standings`, 11), the last two over
//! the dark blue panel (`OV_darkblue`); the map over the race (`Map`,
//! 0x21: the front end's map object, `crate::eventselect`, in the map's
//! mode 1 for the standings' Next Event).
//!
//! The game pauses while the menu is up (the game-state word's kind 2) and
//! the HUD hides (its hide count, `ov_enter_hide_hud` and `ov_exit`). What
//! the menus ask of the race (restart, leave, go on) comes back as
//! [`Request`]s, and what they leave for the game's flow (gpâˆ’0x9F4,
//! gpâˆ’0x9F0) in [`Overlays::after`] and [`Overlays::choice`]
//! ([`crate::flow`]).

use crate::audio_options::{AudioOptions, AudioOut};
use crate::eventselect::{self, Chosen, Map};
use crate::fe_async::AsyncTextures;
use crate::records::Records;
use crate::reward_list::{RewardList, RewardLog, RewardNames};
use crate::mail::Mailbox;
use crate::memcard;
use crate::radio;
use crate::messages::{Center, CenterOut, View, ViewOut};
use crate::session::{self, Session};
use crate::ui::{self, Ctx, Owner, Screen, StateEvent, flag};
use ssx3_formats::lui::name_hash;

/// The results screens' options (the label table `0x441910`, by id): 0
/// Continue, 1 Next Heat, 2 Go To Map, 3 Next Event, 4 Continue, 5 Restart,
/// 6 Replay, 7 Records, 8 Quit.
const RESULT_LABELS: [&str; 9] = ["kT_CMNContinue", "kT_OVRCMNextHeat", "kT_OVRCMNGoToMap", "kT_OVRCMNNextevnt", "kT_CMNContinue", "kT_BTNRestart", "kT_BTNReplay", "kT_BTNRecords", "kT_BTNQuit"];
/// The standings' options before the event changes the first
/// (`0x46E288`): Go To Map, Restart, Replay, Records, Quit.
const STANDINGS_OPTIONS: [u32; 5] = [2, 5, 6, 7, 8];
/// The freestyle standings' options (`0x46E0C8`): Next Heat, Restart,
/// Replay, Records, Quit.
const FS_STANDINGS_OPTIONS: [u32; 5] = [1, 5, 6, 7, 8];
/// A peak challenge's results' options (`0x46E5F0`): Go To Map,
/// Restart, Quit.
const PEAK_RESULTS_OPTIONS: [u32; 3] = [2, 5, 8];
/// The peak challenges' names by type 6–11 (`peak_challenge_name`).
const PEAK_CHALLENGE_NAMES: [&str; 6] = ["kT_EventPk1Race", "kT_EventPk2Race", "kT_EventAllPeakRace", "kT_EventPk1Jam", "kT_EventPk2Jam", "kT_EventAllPeakJam"];
/// A one-option screen's option (gpâˆ’0x890, never written): Continue.
const ONE_OPTION: u32 = 0;
/// The anim the player's lines pulse with (`0x46E128`, played back and
/// forth, mode 3).
const PULSE: &str = "@TextPulseWhiteOrange";
/// The finish's clock a tick (`0x49D2E4`) and the seconds it stays before
/// it may close (3; 1 when the player didn't finish, `Rider+0x480`).
const FINISH_STEP: f32 = 0.016666668;
/// The results' ticks to seconds (gpâˆ’0x5790, gpâˆ’0x5794).
const TICK_SECONDS: f32 = 0.016666668;

/// A time in whole seconds as the overlays write it (`0x20A1F0`, by the
/// options' language, bits 22â€“24: 0 and 2 "%02.0f:%02.0f", 1 and 3
/// `%02.0f'%02.0f"`; the port's language is 0): minutes and seconds.
pub fn time_text(seconds: i32) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// What the overlays show of the race: the back end's set-up, names,
/// records and results as the game keeps them.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RaceInfo {
    /// The set-up's mode (`0x535611`: 0 World Circuit, 1 Quick Play, 2
    /// Multiplayer), kind (`0x535610`: 0 race) and event type (`0x535612`:
    /// 0 race); the heat (the `GameModeMan`'s `+0x00`: a race outside World
    /// Circuit is the final, 3, `0x239FE0`).
    pub mode: u8,
    pub kind: u8,
    pub event_type: u8,
    pub heat: i32,
    /// The event (`0x52FFF0`: its index in the events table, `0x43D550`,
    /// which is also its id; âˆ’1 when the course is none of them) and its
    /// name (`0x144BF0`: the table's, `0x43D554`).
    pub event_id: i32,
    pub event: String,
    /// Each rider's name by slot (`0x14EEC8`: its character's first name in
    /// `charDB`, `0x530390` + character Ã— 0x88).
    pub names: Vec<String>,
    /// The characters' first names (`charDB`'s, by character), which the
    /// top times give each record's character by.
    pub characters: Vec<String>,
    /// The player's slot (`newplayer_nth_used_slot(â€¦, 0)`).
    pub player: usize,
    /// The results: each slot's time in ticks (`0x536040`), place, 0 first
    /// (`0x536130`), and DNF mark (`0x5360A8`); the slot at each place
    /// (`0x536108`).
    pub times: Vec<i32>,
    pub places: Vec<usize>,
    pub dnf: Vec<bool>,
    pub order: Vec<usize>,
    /// The player's rider out of time or given up (`Rider+0x480`).
    pub player_out: bool,
    /// A trick event's runs: each heat's score by slot (handler 0's rows,
    /// read by its `+0x4C`, `0x239BB8`), and the next heat (the
    /// `GameModeMan`'s `+0x70`).
    pub runs: [[i32; 10]; 3],
    pub next_heat: i32,
    /// The event's medal (the Reward interface's `+0x14`: 0 platinum to 3
    /// bronze; set only in World Circuit, âˆ’1 from each event's start,
    /// `0x158EA0`).
    pub medal: Option<u8>,
    /// Player 1's slot name as the nickname set it (the working slot's at
    /// `0x5349E0`); none for a new game's ([`slot_name`]).
    pub nickname: Option<String>,
    /// The location's rival's first name (`char_first_name` of
    /// `location_rival`), for the challenges' screen before the run.
    pub rival: String,
    /// The `GameModeMan`'s `+0x78` and `+0x7C`: a challenge's time limit
    /// (ticks) and target.
    pub limit: i32,
    pub target: i32,
    /// The player's slot's given-up flag (`0x5360D0`: `rider_mark_dnf`,
    /// the Give Up dialog's; cleared by `gamemode_init_handler`).
    pub given_up: bool,
}

impl Default for RaceInfo {
    /// A Quick Play race.
    fn default() -> Self {
        RaceInfo { mode: 1, kind: 0, event_type: 0, heat: 3, event_id: -1, event: String::new(), names: Vec::new(), characters: Vec::new(), player: 0, times: Vec::new(), places: Vec::new(), dnf: Vec::new(), order: Vec::new(), player_out: false, runs: [[0; 10]; 3], next_heat: 3, medal: None, nickname: None, rival: String::new(), limit: 0, target: 0, given_up: false }
    }
}

impl RaceInfo {
    /// A rider's slot name (`newplayer_name`, `0x147170`): player 1's the
    /// nickname when one is set, else a new game's ([`slot_name`]).
    pub fn slot_name(&self, strings: &ui::Strings, rider: usize) -> String {
        match (&self.nickname, rider) {
            (Some(n), 0) => n.clone(),
            _ => slot_name(strings, rider),
        }
    }

    /// The player's place, 0 first.
    pub fn player_place(&self) -> usize {
        self.places.get(self.player).copied().unwrap_or(0)
    }

    fn name(&self, slot: usize) -> &str {
        self.names.get(slot).map_or("", String::as_str)
    }

    /// A slot's time in whole seconds (ticks Ã— 1/60, truncated).
    fn seconds(&self, slot: usize) -> i32 {
        (self.times.get(slot).copied().unwrap_or(0) as u32 as f32 * TICK_SECONDS) as i32
    }
}

/// The pause menu's options (the label table `0x4417C0`, by id): 1
/// Return, 2 Restart Event, 3 Options, 4 Audio, 5 Quit to Main, 6 Give Up,
/// 7 Restart Challenge, 8 Quit Challenge, 9 Quit Competition, 10 Session,
/// 11 Transport, 12 Messages, 13 Quit to Main.
/// The `online` mod adds a 14th ([`crate::online_map::OPTION`]), its words
/// its own.
const LABELS: [&str; 15] = [
    "Debug",
    "kT_OVRCMNReturn",
    "kT_OVRCMNRestartEvent",
    "kT_BTNOptions",
    "kT_TITLEAudio",
    "kT_OVRCMNQuitToMain",
    "kT_CMNGiveUp",
    "kT_OVRCMNRestartChal",
    "kT_OVRCMNQuitChal",
    "kT_OVRCMNQuitComp",
    "kT_MAPSession",
    "kT_TITLETransport",
    "kT_TITLEMessages",
    "kT_OVRCMNQuitToMain",
    crate::online_map::LABEL,
];
/// Their help lines (14 entries on, `0x4417F8`).
const HELP: [&str; 15] = [
    "Debug",
    "kT_OVRHELPGetBoarding",
    "kT_OVRHELPRestartComp",
    "kT_OVRHELPOptions",
    "kT_OVRHELPChangeMusic",
    "kT_MAPHELPQuitGame",
    "kT_CMNGiveUp",
    "kT_OVRHELPRestartChal",
    "kT_OVRHELPQuitChal",
    "kT_OVRHELPQuitComp",
    "kT_OVRHELPMAP",
    "kT_MAPHELPTransport",
    "kT_OVRHELPMessages",
    "kT_CMNQuitToOnline",
    crate::online_map::HELP,
];
/// Their icons (`0x441830`).
/// (The `online` mod's option takes the debug option's, which no menu
/// lists.)
const ICONS: [&str; 15] = ["transporticon", "conticon", "rstarticon", "opticon", "radioicon", "hexicon", "hexicon", "rstarticon", "hexicon", "hexicon", "sessionicon", "mapicon", "messicon", "hexicon", "transporticon"];
/// Each menu's options (`ov_pause1_setup` â€¦ `ov_pause5_setup`, `+0x9C`
/// from these tables, their count `+0xBC`): 1 a World Circuit event
/// (`0x477DA0`), 2 a challenge (`0x477DB8`), 3 free ride (`0x477D80`), 4
/// free ride while an event streams in (state 11, `0x477DD0`), 5 a race
/// outside World Circuit (`0x477DE8`).
const MENU1: [u32; 6] = [1, 2, 12, 4, 3, 6];
const MENU2: [u32; 6] = [1, 7, 12, 4, 3, 8];
const MENU3: [u32; 7] = [1, 11, 10, 12, 4, 3, 5];
const MENU4: [u32; 5] = [1, 12, 4, 3, 5];
const MENU5: [u32; 5] = [1, 2, 4, 3, 5];

/// A menu's options.
fn menu_options(menu: u32) -> &'static [u32] {
    match menu {
        1 => &MENU1,
        2 => &MENU2,
        3 => &MENU3,
        4 => &MENU4,
        _ => &MENU5,
    }
}

/// The items' colours (`0x4C84E8`â€¦, set by the module's static constructor
/// `0x212830`), A, R, G, B: selected (enabled, disabled), not selected
/// (enabled, disabled).
const SELECTED: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const SELECTED_OFF: [f32; 4] = [1.0, 0.65, 0.65, 0.65];
const NORMAL: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
const NORMAL_OFF: [f32; 4] = [1.0, 0.3, 0.3, 0.3];

/// What the overlays ask of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Request {
    /// The race starts again where it is (`0x230298`: the restart dialog's
    /// Yes from the pause menu).
    Restart,
    /// The race is tried again (the restart dialog's Yes from the results:
    /// state 13, at once).
    Retry,
    /// The race is left for the front end (`race_leave`).
    Leave,
    /// The game's flow goes on to the current state's next
    /// (`gamestate_go_next`, `0x231310`: the finish closing).
    GoNext,
    /// The current game state's flag (its `+0x08`) set: the challenge's
    /// screen before the run chosen (`0x1FDBD0`).
    StateDone,
    /// `music_session_start` (`0x286FD0`): the challenge's screen before
    /// the run chosen.
    MusicSession,
    /// The map (mode 1, the standings' Next Event) chose an event: the
    /// back end's mode 0, the event written into NewRace (`0x535608`, its
    /// kind and type; the rules' 32 bytes at `0x5302B8` cleared when the
    /// kind changed) and `race_leave(â€¦, 1)`: PreGameLoad, cGameLoadScreen
    /// and that race (`map_event`, `0x2018F0`).
    NextEvent(Chosen),
    /// The transport map (modes 2â€“4) chose an entry, its popup's Yes: the
    /// flow sets the transport up (`map_event`: gpâˆ’0x1F34, state 14's
    /// `+0x08` and `+0x18`, NewRace's kind and type, gpâˆ’0x9F4 = 3).
    Transport(eventselect::Entry),
    /// The transport map in mode 3 left at the peaks: state 14 told to go
    /// on where it is (its `+0x08`, and `+0x18` the event raced).
    Stay,
    /// The player's rider gives up (the Give Up dialog's Yes:
    /// `rider_mark_dnf`, `0x1253D0`).
    GiveUp,
    /// A peak challenge restarted from its dialog: the race left for its
    /// back country again (`race_leave(…, 1)`).
    PeakRestart,
    /// A Big Challenge's overlays chose (`0x30B268`–`0x30B420`, the script
    /// manager's `+0x2A0` the challenge, `+0x2AC` the result): 1 started, 2
    /// started again, 3 declined; with the UI's sound (`0x29D3F8`) for
    /// the first two.
    Mission(i32, u32),
    /// The save dialog's Yes (38), the options' Save: the profile saved to
    /// the memory card (`memcard_save_state_new`, `0x2110D0`).
    Save,
    /// The lodge overlay's Yes (31, `ov_lodge_yesno_event` `0x1F7328`):
    /// state 14's `+0x08` set, the front end to resume at the lodge
    /// (gp−0x172C = 39) and `race_leave(…, 0)`.
    Lodge,
    /// The lodge overlay's No or Back: state 14's `+0x08` set, the overlay
    /// closed (the game goes on where it is).
    LodgeDone,
    /// The options overlay's camera choice for a player
    /// (`cam_ctrl_choose` on that view's chase controller): the player
    /// (0, 1) and the camera's id (0x3C Near, 0x3D Mid, 0x3E Far).
    Camera(usize, u32),
    /// The session overlay's Yes (`0x208C70`): the Mission interface's
    /// `+0x10` the point ([`Overlays::mission_start`]), the music on to its
    /// next song (`music_next_song`, `0x28F808`), the game state popped,
    /// every overlay closing (gp−0x9F4 = 3) and state 15 asked (not at
    /// once).
    Session(u32),
    /// The audio options' radio mode stored for the character
    /// (`0x158868`) and applied (`music_set_radio_mode`).
    RadioMode(u32),
    /// The radio's Back in a race (`fe_radio_event`): both masks stored
    /// for the character (`0x1588B8`, `0x158890`) and the playlist given
    /// the music (`music_set_custom_playlist`).
    Songs { character: u8, owned: u64, playlist: u64 },
    /// The profile save's name for the slot (`newplayer_set_slot_name`,
    /// committed), before its save: [`Overlays::named`].
    SlotName,
    /// The radio's Square on an owned song in a race: that song made the
    /// playlist's current and started (`music_start_race(…, 0, 0, −1, 1)`).
    PlaySong(usize),
    /// The rewards' list chosen: `reward_event_start` (`0x158EA0`: the log
    /// cleared, the prize 0 and the medal none).
    RewardsSeen,
    /// The replay's play-back stopped (`0x26F6A8`: the game as it was
    /// before it, the cameras back in play).
    ReplayStop,
    /// The replay asked to loop behind the results (`0x2703E0`).
    ReplayLoop,
    /// The replay's buttons read (`0x26F8B0` with 0): the replay menu's
    /// input with its popup closed.
    ReplayButtons,
    /// The save screens' work on the card (overlays 18 and 19: the replay
    /// saved into a replay file, the settings and records into the
    /// settings file, a file deleted), done by the game on the card file.
    Card(memcard::Job),
    /// `game_start_replay(…, 0, 0, 0)` (`0x26F5C8`): the replay played
    /// again from its start (the replay save's exit).
    ReplayStart,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Pause {
    /// `+0x9C`, `+0xBC`: its options.
    options: Vec<u32>,
    /// `+0xD8`: each option id allowed.
    allowed: [bool; 14],
    /// `+0xD0`: leaving (an option chosen).
    leaving: bool,
    /// `+0xD4`: the transition in still to place the icons.
    fresh: bool,
    /// `+0xC4`: the highlight thread playing (a thread index of the last screen).
    highlight: Option<u32>,
    /// The GameModule in state 11 as it was opened, which its setup reads
    /// (Give Up not allowed).
    streaming: bool,
    /// `+0x110`: the menu (1–6).
    menu: u32,
    /// `+0xC8`, `+0xCC`: the `NewMail` pulse and its step (`ov_pause_setup`:
    /// 0 and 0.05, gp−0x5544).
    pulse: f32,
    step: f32,
}

/// The `NewMail` pulse's step a frame (`0x49D52C`).
const MAIL_PULSE_STEP: f32 = 0.05;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct YesNo {
    /// `+0x9C`: 0 restart, 1 quit, 2 restart the challenge, 3 quit it, 4
    /// quit the competition, 5 give up, 6 save before quitting.
    kind: u32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Finish {
    /// `+0x9C`: seconds since its set-up, counted while it runs.
    timer: f32,
    /// `+0xA0`: it may close (1 from `ov_open`; the finish state's messages
    /// 0 and 1 clear and set it, `0x1E8218`).
    ready: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Standings {
    /// `+0x9C`: its lines still to fill (its transition in, `0x1E6760`).
    fill: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct TopTimes {
    /// `+0xA0`: an item chosen (its setup clears it; once set, the items
    /// do nothing more).
    chosen: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
enum Kind {
    Pause(Pause),
    YesNo(YesNo),
    /// The PDA behind the menus (`0x20D158`, a resident).
    Pda,
    /// Before a race (8, `40race_pre`, vtable `0x472490`).
    PreRace,
    /// Before a challenge (0x14, `68rival_pre`, vtable `0x472208`:
    /// `ov_rival_pre_setup` `0x1FD2B0`, its transition in `0x1FD368`, events
    /// `0x1FDBD0`, answers `0x1FDBC0`).
    RivalPre,
    /// Before a Multiplayer trick event (21, `50multifs_pre`).
    MpFsPre,
    /// Before a trick event (9, `41freestyle_pre`, vtable `0x4723A8`).
    PreTrick,
    /// The finish (12, `finishov`, vtable `0x473A40`; 13 for the trick
    /// events, vtable `0x473968`).
    Finish(Finish),
    /// The final standings (11, `43final_standings`, vtable `0x473BF0`).
    Standings(Standings),
    /// The top times (15, `61toptimes`, vtable `0x473110`).
    TopTimes(TopTimes),
    /// A peak challenge's results (0x16, `70peakchal_results`, vtable
    /// `0x473B18`: `ov_peakchal_results_setup` `0x1E8968`, its start
    /// `0x1E8F18`, events `0x1E8EF0`, answers `0x1E8EE0`).
    PeakResults,
    /// A Big Challenge offered (29, `63bc_start`, vtable `0x4732C8`: its
    /// constructor `0x1F7590`, setup `0x1F73F0`, transition in `0x1F7460`,
    /// objects `0x1F7528`, events `0x1F75E8`, answers `0x1F75D8`): the
    /// challenge's id (`+0x9C`).
    BcStart(u32),
    /// A Big Challenge failed (30, `90bc_fail`, vtable `0x4731F0`:
    /// constructor `0x1F7780`, setup `0x1F7700`, objects `0x1F77B8`,
    /// events `0x1F7848`, answers `0x1F7838`).
    BcFail(u32),
    /// The map (0x21, `Map`, vtable `0x473038`, 0x390 bytes): the map
    /// object at `+0x9C` (`0x200700`), made by its setup.
    Map(Option<Box<Map>>),
    /// The freestyle standings (10, `42freestyle_standings`, vtable
    /// `0x473CC8`), after a trick event's heats 1 and 2.
    FsStandings,
    /// The options (7, `37beoptions`, vtable `0x4727C8`): its menu's
    /// `save` item (the menu and the index), which its answers single out.
    Options(Option<(usize, u8)>),
    /// Entering the lodge (31, `98enterlodge`, vtable `0x4733A0`): a yes/no
    /// (`ov_lodge_setup` `0x1F71E0`, `ov_lodge_start` `0x1F7258`,
    /// `ov_lodge_exit` `0x1F72E0`, `ov_lodge_yesno_event` `0x1F7328`).
    /// `remove_pda` is the overlay's `+0x54`, set by No and Back: `ov_exit`
    /// (`0x20A478`) then removes the PDA (`0x20D1D8`).
    Lodge { remove_pda: bool },
    /// The session points (32, `38session`, vtable `0x472F60`;
    /// [`crate::session`]), made by its setup.
    Session(Option<Box<Session>>),
    /// The message center (34, `112messagecenter`, vtable `0x473F58`;
    /// [`crate::messages`]) and its view, made by its setup.
    Messages(Option<Box<Center>>),
    /// The front end's audio options pushed by the pause menu's Audio
    /// (`cFEStateAudioOptions`, id 16; [`crate::audio_options`]).
    Audio(Option<AudioOptions>),
    /// The rewards' list (16, `62reward_list`, vtable `0x471D48`;
    /// [`crate::reward_list`]).
    RewardList(Option<RewardList>),
    /// The replay menu (17, `64replay`: set-up `0x20DCB0`, input
    /// `0x20DF80`, update `0x20E578`).
    ReplayMenu(ReplayMenu),
    /// Saving the replay (18) or the records (19) on `119Save Replay`
    /// ([`memcard::SaveRace`]), with its confirm popup.
    SaveCard(Box<SaveCard>),
    /// The radio over the audio options' Edit Playlist (`cFEStateRequestLine`,
    /// `fe_radio_new` `0x196BC8`, pushed: `143radio_pda`; [`radio::Radio`]).
    Radio(Option<Box<radio::Radio>>),
}

/// What the radio in a race reads of the career and the music: the
/// character's songs owned and playlist (`reward_songs_owned`,
/// `reward_playlist`), its money, the songs offered (the music's ADDTOFE
/// ones), the set-up's mode and the playlist's current song (the sound
/// object's `+0x508`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RadioView {
    pub character: u8,
    pub owned: u64,
    pub playlist: u64,
    pub money: i32,
    pub songs: Vec<radio::Song>,
    pub mode: u8,
    pub playing: usize,
}

/// A race's save screen and the memory card dialog over it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SaveCard {
    state: memcard::CardState,
    /// The dialog (`fe_memcard_show_dialog`'s `cFEPopupConfirm`, a child
    /// on the `popup` screen), its screen the state's last.
    popup: Option<CardPopup>,
    /// What the state's handlers asked, for its update to act on.
    outs: Vec<memcard::Out>,
    /// The profile save's keyboard for the name (`fe_keyboard_new(…, state,
    /// 0, pads)`, a child on `Fullkeyboard`), its screen the state's last.
    #[serde(skip)]
    keyboard: Option<Box<crate::keyboard::Keyboard>>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CardPopup {
    dialog: memcard::Dialog,
    open: crate::popup::Opening,
    /// Entering (its transition in) until started; then running.
    running: bool,
    again: bool,
    /// Closed after its answer (`uistack_close_top(…, 1)`): gone at the
    /// state's next update, the parent told 0x16.
    closing: bool,
}

/// The replay menu's fields.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct ReplayMenu {
    /// `+0x9C`: its popup (`ReplayMenuPopup`, the menu `ReplayMenu`) open,
    /// the game-state kind 2 pushed.
    open: bool,
    /// `+0xA0`: the timeline hidden (`ReplayTimeLine`, Square).
    timeline_hidden: bool,
    /// `+0xA4`: the help panel's (`bottom`) height on the screen, moving by
    /// `+0xA8` a tick between `+0xAC` (245, shown) and `+0xB0` (480,
    /// hidden).
    help_y: i32,
    help_speed: i32,
    /// `+0xB4`: watching a saved replay (the `Replay`'s `+0x608`).
    saved: bool,
}

/// The help panel's heights (`0x20DCB0`: `+0xAC`, `+0xB0`).
const HELP_SHOWN: i32 = 0xF5;
const HELP_HIDDEN: i32 = 0x1E0;

/// The replay as the replay menu reads it (the GameModule's `Replay`:
/// `+0x484` the tick, `+0x3CC` the last, `+0x630` the camera, `+0x608` a
/// saved replay) and this tick's presses of its player's buttons; the game
/// sets them.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct ReplayView {
    pub tick: u32,
    pub last: u32,
    pub camera: usize,
    pub saved: bool,
    pub keys: ReplayKeys,
}

/// The presses the replay menu's input asks for (`INPUT.MAP`): `UIStart`
/// (Start), `UINext` (Cross or Start), `UIPrevious` (Triangle),
/// `ReplayMenuUp` and `ReplayMenuDown` (the D-pad's), `ReplayTimeLine`
/// (Square); `any` any UI button (the state's input runs only then,
/// `uistate_input`'s `+0x14C`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReplayKeys {
    pub start: bool,
    pub next: bool,
    pub previous: bool,
    pub menu_up: bool,
    pub menu_down: bool,
    pub timeline: bool,
    pub any: bool,
}

/// The replay camera's label (`0x20E6F8`, on `camera`), by its index in
/// `ssx3_race::game_replay::CAMERAS`.
pub fn replay_camera_label(camera: usize) -> String {
    match camera {
        0 => "-  Web-cam".into(),
        1 => "-  Manual-cam".into(),
        2 => "-  Near-cam".into(),
        3 => "-  Mid-cam".into(),
        4 => "-  Far-cam".into(),
        5 => "-  2:00".into(),
        6 => "-  10:00".into(),
        7 => "-  4:00".into(),
        8 => "-  8:00".into(),
        n => (n + 1).to_string(),
    }
}

/// The stack's id for the front end's audio options (its state id 16, kept
/// apart from the overlays' ids).
pub const AUDIO_STATE: u32 = 0x1010;
/// The front end's radio (`cFEStateRequestLine`, id 17) as the audio
/// options push it in a race.
pub const RADIO_STATE: u32 = 0x1011;
/// The profile save (overlay 36, 0x24) from the options' Save (purpose
/// 0x2A)…
pub const PROFILE_SAVE: u32 = 0x24;
/// …and from Quit to Main's question (purpose 0x18).
pub const PROFILE_SAVE_QUIT: u32 = 0x1024;

/// A state on the stack (`uistate_new`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct State {
    /// `+0x98`: the overlay's id (5 the pause menu, 8 before the race, 11
    /// the standings, 12 the finish, 0x17 restart, 0x18 quit).
    id: u32,
    kind: Kind,
    /// `+0x40`: the screen its handlers find objects on (the one its last
    /// set-up loaded first), an index into `screens`.
    main: usize,
    /// Bits 8â€“13 of `+0x1C`: 1 waiting, 2 setup, 4 entering, 3 start, 5
    /// running, 6 leaving, 7 closing, 8 closed.
    phase: u8,
    /// Bit 4: entering again; bit 5 active; bit 3 drawn; bit 7 destroyed
    /// when closed.
    again: bool,
    active: bool,
    drawn: bool,
    destroy: bool,
    /// `+0x24`: its screens, in the order loaded.
    screens: Vec<Screen>,
}

/// The overlays' stack and what they keep between states.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Overlays {
    /// The stack, its top first (`UIEngine+0x18`).
    stack: Vec<State>,
    /// The residents (`+0x34`): the PDA.
    residents: Vec<State>,
    /// The HUD's hide count (`+0x3D8`), which the overlays raise while open.
    pub hide: u32,
    /// The game-state history (gpâˆ’0x69C, `0x5360E8`): kind 2 paused.
    pub game_states: Vec<u8>,
    /// gpâˆ’0xC88: the pause menu's item last chosen.
    remembered: u8,
    /// gpâˆ’0x9E8: a restart asked from the pause menu.
    pub(crate) from_pause: bool,
    /// The `autosave` mod's seam (`docs/mods.md`): World Circuit's Quit
    /// leaves without the save question. False, the game's, unless the
    /// game's side sets it for the mod.
    pub skip_save_question: bool,
    /// The `online` mod's seam (`docs/online.md`, *A heat's results*): the
    /// standings show their first item alone, with its offline option
    /// (Next Heat, Go To Map), as the game's online standings show item 0
    /// alone; the mod takes its choice. False, the game's, unless the
    /// game's side sets it for the mod.
    pub one_item_standings: bool,
    /// The `online` mod's lobby on the transport's map
    /// (`crate::online_map`): none, the game's (free ride's pause menu
    /// without its Online Map, the map without markers). Not a race's
    /// state: never saved with it.
    #[serde(skip)]
    pub online_map: Option<crate::online_map::OnlineMap>,
    /// gpâˆ’0x9F4: what the game's flow does next tick (`0x20D018`): 1 after
    /// an overlay's choice (`ov_after_close`), 2 the state's screen done, 3
    /// every overlay closed, 4 on to the transport.
    pub after: u8,
    /// gpâˆ’0x9F0: the option the results' menu chose.
    pub choice: u32,
    /// gpâˆ’0xFB4: the finish showed platinum.
    platinum: bool,
    /// The Big Challenges' overlays (29, 30): the challenge the request
    /// named, the one under way (the script manager's `+0x2A0`, which
    /// their constructors take without a request), whether a mission runs
    /// (`0x30B5E8`), and each challenge's name and description keys (the
    /// big challenges' table, `0x43EA10`: id, `+0x04`, `+0x08`).
    challenge_asked: Option<u32>,
    pub challenge_under_way: u32,
    pub mission_running: bool,
    pub challenge_keys: Vec<(u32, u32, u32)>,
    /// What the overlays show of the race.
    pub info: RaceInfo,
    /// The records (the Score interface's): the screen before the race,
    /// the finish, the results and the top times read them.
    pub records: Records,
    /// What the overlays asked of the game since last taken.
    pub requests: Vec<Request>,
    /// The UI sounds played (`OVUISound`), since last taken.
    pub sounds: Vec<u32>,
    /// The front-end sounds asked by number (`fe_sound`, `0x294CA0`: the
    /// race screens' 14 as they set up or start), since last taken.
    pub fe_sounds: Vec<u32>,
    /// The PA's intro asked by the screens before a race and a trick
    /// event (`pa_line_20c0`, `0x2A2EE8`: `cue_speech`'s command 0
    /// without its song), since last taken.
    pub pa_intro: u32,
    /// The game manager's ticks run (`[gp−0x848]+0x1C`, counted from boot
    /// by `main_loop`), which the PDA's thermometer reads: the caller sets
    /// it each tick.
    pub ticks: u32,
    /// The stack operations a state's handlers asked for while it ran.
    ops: Vec<Op>,
    /// The map's globals (gpâˆ’0xB5Câ€¦gpâˆ’0xB4C), which the front end's map
    /// shares; the career it opens (`player_peak_locked`).
    pub map: eventselect::Globals,
    pub career: eventselect::Career,
    /// The front end's async loader (`fe_async_tick`, which
    /// `gamemodule_tick` runs too, `0x230E50`), which the map asks its
    /// picture of.
    pub textures: AsyncTextures,
    /// The options word (`0x535010`), which the options overlay reads and
    /// writes: bits 0–3 music, 4–7 speech, 8–11 effects (0–11), 16 the
    /// arcade sounds, 17 the DJ, 30–31 the HUD (0 full, 1 minimal, 2
    /// none).
    pub options: u32,
    /// The players' chosen cameras (`gp+0x1D60`), which the options
    /// overlay shows; and the views (the riders' manager's `+0x10`).
    pub cameras: [u32; 2],
    pub views: u32,
    /// The session areas' table (`0x440370`), from the executable.
    pub session_areas: Vec<session::Area>,
    /// What the session overlay reads of the world: the kind-2 starts,
    /// where the player is, its money.
    pub world: session::World,
    /// The Mission interface's `+0x10` (interface 10): the kind-2 start
    /// state 15 puts the player at (1 from the transport, a session point
    /// from the session overlay).
    pub mission_start: u32,
    /// The player's character's messages (its record's store and the
    /// message center's flags), which the message center reads and
    /// changes; `mail_changed` once it has, for the game to keep.
    pub mailbox: Mailbox,
    pub mail_changed: bool,
    /// The player's character's radio mode (`0x158770`, its record's
    /// `+0xF80`) and whether it has a playlist (`0x158828`), which the
    /// audio options read; the item they were left on (the front end's menu
    /// memory, gp+0x1E10, for state 16).
    pub radio_mode: u32,
    pub playlist: bool,
    pub audio_menu: u8,
    /// The name the profile save's keyboard gave the slot, for the caller
    /// to take with [`Request::SlotName`].
    #[serde(default)]
    pub named: Option<String>,
    /// What the radio reads ([`RadioView`]), set by the caller.
    #[serde(default)]
    pub radio: RadioView,
    /// What the rewards' list shows (the Reward interface's prize and
    /// medal, its log) and the rewards file's names.
    pub reward_log: RewardLog,
    pub reward_names: RewardNames,
    /// What the replay menu reads of the replay ([`ReplayView`]).
    pub replay: ReplayView,
    /// What the card holds, as the save screens (18, 19) see it; the game
    /// sets it.
    pub card: memcard::CardView,
    /// GameModule `+0x224`: the human players' pads unplugged, a bit each
    /// (`gamemodule_pause_wanted` `0x231830`, every tick it runs).
    pub unplugged: u32,
    /// The pause menu offers Return alone: opened offline with a pad
    /// unplugged or with `0x231AA8` refusing (`ov_pause_setup`'s `+0xD8`).
    pub return_only: bool,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Op {
    CloseTop,
    /// `uistack_close_top` with the state put straight in phase 7 (the
    /// map's `0x208600`).
    CloseTopNow,
    CloseAll,
    Open(u32),
}

impl Overlays {
    /// The game paused: a pause menu or dialog has the game-state kind 2
    /// pushed.
    pub fn paused(&self) -> bool {
        self.game_states.last().is_some_and(|&k| k != 0)
    }

    /// `ov_pause_menu_up` (`0x20CBE8`): the pause menu (`cOVTemplate_PauseMenu`,
    /// id 5) is on the stack, a dialog over it or not. The GameModule's tick
    /// then skips the world and its tick count (`0x230B10`).
    pub fn pause_menu_up(&self) -> bool {
        self.stack.iter().any(|s| (1..=6).contains(&s.id))
    }

    /// `ov_open_pause` (`0x20CA58`): which pause menu, by the game: online
    /// 6 and a script's challenge running 2 (neither in the port); World
    /// Circuit outside free ride 1; the GameModule in state 11 (free ride
    /// while an event streams in) 4; free ride 3; else 5.
    pub fn pause_menu(&self, state: u8) -> u32 {
        if self.mission_running {
            2
        } else if self.info.mode == 0 && self.info.kind != 4 {
            1
        } else if state == 11 {
            4
        } else if self.info.kind == 4 {
            3
        } else {
            5
        }
    }

    /// `ov_can_pause` (`0x20CC30`): no pause menu up, and no state on top.
    pub fn can_pause(&self) -> bool {
        !self.stack.iter().any(|s| s.id <= 6 && s.phase != 8) && self.stack.iter().all(|s| !s.active)
    }

    /// The GameModule's pause (`0x230A24`) in state `state`: the menu for
    /// the event ([`Self::pause_menu`]), the game-state kind 2 pushed. Give
    /// Up isn't allowed in state 11 (`ov_pause_setup`'s `+0xD8`).
    pub fn pause(&mut self, state: u8) {
        let menu = self.pause_menu(state);
        if self.open(menu)
            && let Some(Kind::Pause(p)) = self.stack.first_mut().map(|s| &mut s.kind)
        {
            p.streaming = state == 11;
        }
        self.game_states.push(2);
    }

    /// The `online` mod's Online Map opened by its key (`crate::online_map`)
    /// in free ride (state 4): the transport's map (mode 2) as the pause
    /// menu's would open it, without the menu, the game-state kind 2 pushed
    /// as a pause pushes it (popped as the map closes). False when it can't
    /// open (the mod off, not riding free, a menu up).
    pub fn open_online_map(&mut self, state: u8) -> bool {
        if self.online_map.is_none() || self.info.kind != 4 || state != 4 || self.paused() || !self.can_pause() {
            return false;
        }
        if !self.open(0x21) {
            return false;
        }
        self.map.mode = 2;
        if let Some(m) = self.online_map.as_mut() {
            (m.open, m.by_key) = (true, true);
        }
        self.game_states.push(2);
        true
    }

    /// `ov_open` (`0x20AB98`): the overlay of an id made (phase 1) and
    /// pushed (`uistack_push`, `0x39EE70`): with nothing active it starts
    /// (phase 2); else a running top closes (phase 7, kept) and this waits.
    /// False for an overlay the port hasn't (nothing pushed).
    pub(crate) fn open(&mut self, id: u32) -> bool {
        let kind = match id {
            // Free ride's menu with the `online` mod's Online Map last.
            3 if self.online_map.is_some() => Kind::Pause(Pause { options: [menu_options(id), &[crate::online_map::OPTION]].concat(), allowed: [true; 14], leaving: false, fresh: true, highlight: None, streaming: false, menu: id, pulse: 0.0, step: MAIL_PULSE_STEP }),
            1..=5 => Kind::Pause(Pause { options: menu_options(id).to_vec(), allowed: [true; 14], leaving: false, fresh: true, highlight: None, streaming: false, menu: id, pulse: 0.0, step: MAIL_PULSE_STEP }),
            8 => Kind::PreRace,
            9 => Kind::PreTrick,
            0x14 => Kind::RivalPre,
            0x15 => Kind::MpFsPre,
            0xA => Kind::FsStandings,
            0xB => Kind::Standings(Standings { fill: false }),
            // `+0xA0` = 1; its id the hash of `finishov`.
            0xC | 0xD => Kind::Finish(Finish { timer: 0.0, ready: true }),
            0xF => Kind::TopTimes(TopTimes { chosen: false }),
            0x16 => Kind::PeakResults,
            // The constructors (`0x1F7590`, `0x1F7780`) take the script
            // manager's request queue's first (`0x30C548`), or the
            // challenge under way ([`Overlays::open_challenge`]).
            0x1D => Kind::BcStart(self.challenge_asked.take().unwrap_or(self.challenge_under_way)),
            0x1E => Kind::BcFail(self.challenge_asked.take().unwrap_or(self.challenge_under_way)),
            // The dialogs 23â€“28 are kinds 0â€“5, 38 kind 6 (`ov_open`).
            0x17..=0x1C => Kind::YesNo(YesNo { kind: id - 0x17 }),
            0x26 => Kind::YesNo(YesNo { kind: 6 }),
            0x21 => Kind::Map(None),
            7 => Kind::Options(None),
            0x1F => Kind::Lodge { remove_pda: false },
            0x20 => Kind::Session(None),
            0x22 => Kind::Messages(None),
            AUDIO_STATE => Kind::Audio(None),
            RADIO_STATE => Kind::Radio(None),
            0x10 => Kind::RewardList(None),
            0x11 => Kind::ReplayMenu(ReplayMenu::default()),
            0x12 | 0x13 => Kind::SaveCard(Box::new(SaveCard { state: memcard::CardState::Race(memcard::SaveRace::new(id == 0x12)), popup: None, outs: Vec::new(), keyboard: None })),
            // The profile save (`memcard_save_state_new(…, 0x24, purpose)`):
            // from the options' Save (0x2A) or Quit to Main's question (0x18).
            PROFILE_SAVE | PROFILE_SAVE_QUIT => {
                let purpose = if id == PROFILE_SAVE { 0x2A } else { 0x18 };
                Kind::SaveCard(Box::new(SaveCard { state: memcard::CardState::Profile(memcard::ProfileSave::new(purpose)), popup: None, outs: Vec::new(), keyboard: None }))
            }
            _ => return false,
        };
        // `uistate_new` (`0x39DDF0`) leaves the state word at 0x218: phase
        // 2, drawn, entering again (bit 4).
        let mut s = State { id, kind, main: 0, phase: 1, again: true, active: false, drawn: true, destroy: false, screens: Vec::new() };
        match self.stack.iter_mut().find(|s| s.active) {
            None => {
                s.phase = 2;
                s.active = true;
            }
            Some(top) => {
                if top.phase == 5 {
                    top.phase = 7;
                }
            }
        }
        self.stack.insert(0, s);
        true
    }

    /// `0x39F390`: every state on the stack closing (phase 7, active,
    /// destroyed once closed), as the race's states do as they begin.
    pub fn close_all(&mut self) {
        for s in &mut self.stack {
            s.phase = 7;
            s.active = true;
            s.destroy = true;
        }
    }

    /// `0x39F5D8`: the first active state's id.
    pub fn first_active(&self) -> Option<u32> {
        self.stack.iter().find(|s| s.active).map(|s| s.id)
    }

    /// `0x20D1D8`: the PDA resident removed.
    pub(crate) fn remove_pda(&mut self) {
        self.residents.clear();
    }

    /// Whether an overlay of this id is on the stack, closing or closed
    /// (phase 7 or 8).
    #[cfg(test)]
    pub(crate) fn closing(&self, id: u32) -> bool {
        self.stack.iter().any(|s| s.id == id && s.phase >= 7)
    }

    /// Whether an overlay of this id is on the stack, not closed.
    pub fn showing(&self, id: u32) -> bool {
        self.stack.iter().any(|s| s.id == id && s.phase != 8)
    }

    /// A message to the finish (`uistack_find` of `finishov`, its `+0xC4`,
    /// `0x1E8218`): 0 it may not close yet, 1 it may.
    pub fn finish_message(&mut self, m: u32) {
        if let Some(Kind::Finish(f)) = self.stack.iter_mut().find(|s| s.id == 0xC || s.id == 0xD).map(|s| &mut s.kind) {
            match m {
                0 => f.ready = false,
                1 => f.ready = true,
                _ => {}
            }
        }
    }

    /// `ui_engine_tick`'s stack part (`uistack_tick`, `0x39EC50`): the
    /// stack stepped (again when a state closed and none set up), then the
    /// residents' updates and screens.
    pub fn tick(&mut self, ctx: &Ctx, input: &ui::Input) {
        if self.step(ctx, input) {
            self.step(ctx, input);
        }
        for i in 0..self.residents.len() {
            let mut r = self.residents.remove(i);
            self.tick_screens(ctx, &mut r);
            self.residents.insert(i, r);
        }
    }

    /// `uistack_step` (`0x39E800`) over the active states, top first.
    fn step(&mut self, ctx: &Ctx, input: &ui::Input) -> bool {
        let (mut set_up, mut closed) = (false, false);
        let mut i = 0;
        while i < self.stack.len() {
            if !self.stack[i].active {
                i += 1;
                continue;
            }
            let mut s = self.stack.remove(i);
            match s.phase {
                2 => {
                    set_up = true;
                    self.setup(ctx, &mut s);
                    s.phase = 4;
                    self.tick_screens(ctx, &mut s);
                    s.drawn = true;
                    if self.transition_in(ctx, &mut s) {
                        s.phase = 3;
                    }
                    s.again = false;
                    self.tick_screens(ctx, &mut s);
                }
                3 => {
                    if s.again {
                        self.transition_in(ctx, &mut s);
                        s.again = false;
                    }
                    self.start(ctx, &mut s);
                    s.phase = 5;
                    self.tick_screens(ctx, &mut s);
                }
                4 => {
                    if self.transition_in(ctx, &mut s) {
                        s.phase = 3;
                    }
                    s.again = false;
                    self.tick_screens(ctx, &mut s);
                }
                5 => {
                    self.update(ctx, &mut s, input);
                    // The handlers' stack operations take effect at once (a
                    // close before the screens' threads run).
                    self.stack.insert(i, s);
                    i += self.apply_ops();
                    s = self.stack.remove(i);
                    self.tick_screens(ctx, &mut s);
                }
                // The transition out: none of these says done, so a thread
                // closes them (0x41).
                6 => {
                    s.again = true;
                    self.tick_screens(ctx, &mut s);
                }
                7 => {
                    closed = true;
                    // `+0x5C` end, `+0x2C` exit (`ov_exit`: the HUD's hide
                    // count down).
                    if !matches!(s.kind, Kind::Pda) {
                        self.hide = self.hide.saturating_sub(1);
                    }
                    if let Kind::Pause(p) = &mut s.kind {
                        p.highlight = None;
                    }
                    // `ov_mpfspre_end` (`0x1FD160`): `music_session_start`.
                    if let Kind::MpFsPre = s.kind {
                        self.requests.push(Request::MusicSession);
                    }
                    // `ov_exit`'s `+0x54` (the lodge's No and Back): the PDA
                    // removed (`0x20D1D8`).
                    if let Kind::Lodge { remove_pda: true } = s.kind {
                        self.remove_pda();
                    }
                    // The map's exit (`0x2085D0`: `map_exit`, then
                    // `ov_exit`): its async slot given back, and in modes 1,
                    // 3 and 4 the PDA removed (`0x20D1D8`).
                    if let Kind::Map(Some(m)) = &mut s.kind {
                        m.textures = std::mem::take(&mut self.textures);
                        m.exit();
                        self.textures = std::mem::take(&mut m.textures);
                        if matches!(self.map.mode, 1 | 3 | 4) {
                            self.remove_pda();
                        }
                        // The `online` mod's Online Map put away; opened by
                        // its key, the game resumed (its pause popped).
                        if let Some(om) = self.online_map.as_mut()
                            && om.open
                        {
                            if om.by_key {
                                self.game_states.pop();
                            }
                            om.closed();
                        }
                    }
                    // The audio options' end (`fe_state_end_save_menu`,
                    // `0x186618`): the menu's item kept.
                    if let Kind::Audio(_) = s.kind
                        && let Some(screen) = s.screens.get(s.main)
                        && let Some(sel) = screen.elements.iter().find_map(|e| match &e.data {
                            ui::Data::Menu(m) => Some(m.selected),
                            _ => None,
                        })
                    {
                        self.audio_menu = sel;
                    }
                    // `ov_savereplay_exit` (`0x1FDEA8`): the save buffers
                    // freed, the game-state word popped, the base's exit
                    // (`0x1D5900`), the replay played again from its start;
                    // 19's (`0x1FEC88`) the base's.
                    if let Kind::SaveCard(c) = &s.kind
                        && c.state.replay()
                    {
                        self.game_states.pop();
                        self.requests.push(Request::ReplayStart);
                    }
                    // The session's exit (`0x208BC0`): its slot given back.
                    if let Kind::Session(Some(se)) = &mut s.kind {
                        se.textures = std::mem::take(&mut self.textures);
                        se.exit();
                        self.textures = std::mem::take(&mut se.textures);
                    }
                    // Every overlay's exit ends in `ov_exit`'s
                    // `uistate_exit` (`0x39DFF0`): its screens destroyed,
                    // so a state set up again (the pause menu back from
                    // Audio) builds them anew, not over the old ones.
                    s.screens.clear();
                    s.main = 0;
                    s.phase = 8;
                    s.active = false;
                    s.drawn = false;
                    if !s.destroy {
                        self.stack.insert(i, s);
                        i += 1;
                    }
                    // With nothing active, the next waiting state (phase 1),
                    // else a closed one (phase 8), starts (`0x39E5E0`).
                    if !self.stack.iter().any(|s| s.active) {
                        self.activate_next();
                    }
                    continue;
                }
                _ => {}
            }
            self.stack.insert(i, s);
            // What its handlers asked of the stack, now it's back on it; a
            // state pushed goes in front, not stepped this time.
            i += 1 + self.apply_ops();
        }
        closed && !set_up
    }

    /// The stack operations the handlers asked for, in order; the states
    /// pushed.
    fn apply_ops(&mut self) -> usize {
        let mut pushed = 0;
        for op in std::mem::take(&mut self.ops) {
            match op {
                Op::CloseTop => {
                    // `uistack_close_top` (`0x39ECE0`, one state): the top
                    // leaves (phase 6), to be destroyed.
                    if let Some(s) = self.stack.iter_mut().find(|s| s.active) {
                        s.phase = 6;
                        s.destroy = true;
                    }
                }
                Op::CloseTopNow => {
                    if let Some(s) = self.stack.iter_mut().find(|s| s.active) {
                        s.phase = 7;
                        s.destroy = true;
                    }
                }
                Op::CloseAll => self.close_all(),
                Op::Open(id) => {
                    if self.open(id) {
                        pushed += 1;
                    }
                }
            }
        }
        pushed
    }

    /// `0x39E5E0`: the first state waiting (phase 1), else the first closed
    /// (phase 8), set up again (phase 2, drawn, entering again, active).
    fn activate_next(&mut self) {
        let next = self.stack.iter().position(|s| s.phase == 1).or_else(|| self.stack.iter().position(|s| s.phase == 8));
        if let Some(k) = next {
            let s = &mut self.stack[k];
            s.phase = 2;
            s.drawn = true;
            s.again = true;
            s.active = true;
        }
    }

    /// Each screen's tick, its threads' asks applied to the state.
    fn tick_screens(&mut self, ctx: &Ctx, s: &mut State) {
        for k in 0..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let events = {
                let newest = main_unless(&mut s.screens, s.main, k);
                let mut owner = StateOwner { o: self, kind: &mut s.kind, newest };
                screen.tick(ctx, &mut owner)
            };
            s.screens[k] = screen;
            // The message view's threads are its own state's.
            if matches!(s.kind, Kind::Messages(_)) && k > s.main {
                continue;
            }
            // The memory card dialog's are its own state's too.
            if matches!(&s.kind, Kind::SaveCard(c) if c.popup.is_some() || c.keyboard.is_some()) && k + 1 == s.screens.len() {
                continue;
            }
            for e in events {
                match e {
                    StateEvent::Running => s.phase = 3,
                    StateEvent::Leave => s.phase = 6,
                    StateEvent::Close => s.phase = 7,
                    StateEvent::Named(_) => {}
                }
            }
        }
    }

    /// The setup (`+0x24`).
    fn setup(&mut self, ctx: &Ctx, s: &mut State) {
        match &mut s.kind {
            // `ov_pause_setup` (`0x1F81B0`).
            Kind::Pause(p) => {
                let Some(data) = ctx.lui.screen("31paus_freeride") else { return };
                let mut screen = Screen::new(ctx, &data);
                screen.play(0, false);
                self.add_pda(ctx);
                // `ov_enter_hide_hud` (`0x20A3C8`).
                self.hide += 1;
                // The items "0"â€“"7": the options' labels (the key's string,
                // else the key), each its option; the rest hidden and
                // passed over.
                for i in 0..8u8 {
                    let Some(k) = screen.find(name_hash(&char::from(b'0' + i).to_string())) else { continue };
                    match p.options.get(usize::from(i)) {
                        Some(&id) => {
                            let label = LABELS[id as usize];
                            let key = name_hash(label);
                            if ctx.strings.get(key).is_some() {
                                screen.set_text_key(k, key);
                            } else {
                                screen.set_text_raw(k, label);
                            }
                            screen.elements[k].value = id;
                        }
                        None => {
                            screen.elements[k].set(flag::VISIBLE, false);
                            screen.elements[k].set(flag::SKIP, true);
                        }
                    }
                }
                p.fresh = true;
                p.leaving = false;
                // Each option allowed, but Give Up in state 11; offline with
                // a pad unplugged or `0x231AA8` refusing, Return alone.
                p.allowed = [true; 14];
                p.allowed[6] = !p.streaming;
                if self.return_only {
                    p.allowed = [false; 14];
                    p.allowed[1] = true;
                }
                // `0x39B4B0` on the menu, not active yet: the item last
                // chosen waits for it.
                if let Some(m) = screen.find_name("Menu") {
                    screen.menu_select(ctx, &mut Quiet, m, self.remembered);
                }
                s.main = s.screens.len();
                s.screens.push(screen);
            }
            // `0x20D380`: the dialog, its answers' values (yes 0, no 1), the
            // title by kind; the menu on No (`0x20D538`, as each object is
            // made).
            Kind::YesNo(y) => {
                let Some(data) = ctx.lui.screen("87yndialog") else { return };
                let mut screen = Screen::new(ctx, &data);
                screen.play(0, false);
                self.hide += 1;
                if let Some(k) = screen.find_name("yes") {
                    screen.elements[k].value = 0;
                }
                if let Some(k) = screen.find_name("no") {
                    screen.elements[k].value = 1;
                }
                if let Some(k) = screen.find_name("title_quit") {
                    let key = match y.kind {
                        0 => "kT_OVRCMNRestartEvent",
                        1 => "kT_OVRCMNQuitGame",
                        2 => "kT_OVRCMNRestartChal",
                        3 => "kT_OVRCMNQuitChal",
                        4 => "kT_CMNQuitEventQues",
                        5 => "kT_CMNGiveUp",
                        6 => "kT_CMNSaveBeforeQuit",
                        _ => "kT_OVRCMNQuitComp",
                    };
                    screen.set_text_key(k, name_hash(key));
                    if (y.kind == 1 || y.kind == 6)
                        && let Some(c) = screen.find_name("title_quitchallenge")
                    {
                        screen.elements[c].set(flag::VISIBLE, false);
                    }
                }
                if let Some(m) = screen.find_name("Menu0000") {
                    screen.menu_select(ctx, &mut Quiet, m, u8::from(y.kind != 6));
                }
                s.main = s.screens.len();
                s.screens.push(screen);
            }
            Kind::Pda => {}
            // `ov_lodge_setup` (`0x1F71E0`): `98enterlodge` with its thread
            // 0, the PDA resident (`0x20D158`), the HUD hidden.
            Kind::Lodge { .. } => {
                load(ctx, s, "98enterlodge", true);
                self.add_pda(ctx);
                self.hide += 1;
            }
            Kind::PreRace => self.pre_race_setup(ctx, s),
            Kind::MpFsPre => self.mp_fs_pre_setup(ctx, s),
            Kind::PreTrick => self.pre_trick_setup(ctx, s),
            // `ov_rival_pre_setup` (`0x1FD2B0`): `68rival_pre` with thread 0
            // as the screen, `OV_darkblue` with its thread 0, the HUD
            // hidden, `fe_sound(14)`.
            Kind::RivalPre => {
                if load(ctx, s, "68rival_pre", true) {
                    load(ctx, s, "OV_darkblue", false);
                }
                self.hide += 1;
                self.fe_sounds.push(14);
            }
            Kind::Finish(_) if s.id == 0xD => self.trick_finish_setup(ctx, s),
            Kind::Finish(_) => self.finish_setup(ctx, s),
            // `0x1E66B0`: the standings over the dark blue panel, each from
            // its thread 0; the HUD hidden; its lines to fill.
            Kind::Standings(st) => {
                st.fill = true;
                self.hide += 1;
                if !load(ctx, s, "43final_standings", true) {
                    return;
                }
                load(ctx, s, "OV_darkblue", false);
                // As its objects are made (`0x1E75A0`): in Quick Play the
                // menu waits on Restart.
                let screen = &mut s.screens[s.main];
                if self.info.mode == 1
                    && let Some(m) = screen.find_name("overlayMenu")
                {
                    screen.menu_select(ctx, &mut Quiet, m, 1);
                }
            }
            Kind::TopTimes(_) => self.top_times_setup(ctx, s),
            Kind::PeakResults => self.peak_results_setup(ctx, s),
            Kind::BcStart(_) => self.bc_setup(ctx, s, "63bc_start"),
            Kind::BcFail(_) => self.bc_setup(ctx, s, "90bc_fail"),
            Kind::Map(_) => self.map_setup(ctx, s),
            Kind::Options(_) => self.options_setup(ctx, s),
            Kind::FsStandings => self.fs_standings_setup(ctx, s),
            Kind::Session(_) => self.session_setup(ctx, s),
            // `0x1FF5D8`: `62reward_list` (the state's) and `OV_darkblue`,
            // each from its thread 0; the HUD hidden; the lines counted.
            Kind::RewardList(_) => {
                if !load(ctx, s, "62reward_list", true) {
                    return;
                }
                load(ctx, s, "OV_darkblue", false);
                self.hide += 1;
                let r = RewardList::setup(ctx, &mut s.screens[s.main], &self.reward_log, &self.reward_names);
                s.kind = Kind::RewardList(Some(r));
            }
            // `0x196180`: `142audio_pda` with its thread 0, the HUD told 3
            // (its hide count up).
            Kind::Audio(_) => {
                if !load(ctx, s, "142audio_pda", true) {
                    return;
                }
                self.hide += 1;
                let a = AudioOptions::setup(ctx, &mut s.screens[s.main], self.radio_mode, self.playlist);
                s.kind = Kind::Audio(Some(a));
            }
            // `fe_radio_setup` (`0x196DE8`) in a race: the HUD told 3 (its
            // hide count up), `143radio_pda` with its thread 0, `Menu0000`
            // over the songs; the objects (`0x196FD0`) as they are made.
            // Buying is the audio options' editing (`+0x74`), which a race
            // doesn't allow.
            Kind::Radio(_) => {
                self.hide += 1;
                if !load(ctx, s, "143radio_pda", true) {
                    return;
                }
                let v = &self.radio;
                let mut r = radio::Radio::with_masks(0, v.character, false, (v.owned, v.playlist), v.money, v.songs.clone(), v.mode);
                r.race = true;
                let screen = &mut s.screens[s.main];
                r.setup(screen);
                for k in 0..screen.elements.len() {
                    r.object_made(ctx, screen, k);
                }
                s.kind = Kind::Radio(Some(Box::new(r)));
            }
            // `0x1E3DA0` (from the pause menu, `+0x18` = 2: no PDA of its
            // own, the game state left alone).
            Kind::Messages(_) => {
                if !load(ctx, s, "112messagecenter", true) {
                    return;
                }
                self.hide += 1;
                let c = Center::setup(ctx, &mut s.screens[s.main], &self.mailbox, 2);
                s.kind = Kind::Messages(Some(Box::new(c)));
            }
            Kind::ReplayMenu(_) => self.replay_setup(ctx, s),
            // `ov_savereplay_setup` (`0x1FDC78`), `ov_saverecords_setup`
            // (`0x1FE9F0`): `119Save Replay` with its thread 0 as the
            // state's, its texts and rows; `OV_darkblue` with its thread 0;
            // 18 the game-state kind 2 pushed; the HUD hidden.
            Kind::SaveCard(c) if matches!(c.state, memcard::CardState::Profile(_)) => {
                // `0x2111E8`: `121Profilesave_pda` with its thread 0, the PDA
                // resident made (`0x20D158`), the rows numbered, the HUD
                // hidden.
                if !load(ctx, s, "121Profilesave_pda", true) {
                    return;
                }
                if let Kind::SaveCard(c) = &s.kind
                    && let memcard::CardState::Profile(p) = &c.state
                {
                    p.setup(&mut s.screens[s.main]);
                }
                self.add_pda(ctx);
                self.hide += 1;
            }
            Kind::SaveCard(_) => {
                if !load(ctx, s, "119Save Replay", true) {
                    return;
                }
                let Kind::SaveCard(c) = &s.kind else { return };
                if let memcard::CardState::Race(r) = &c.state {
                    r.setup(&mut s.screens[s.main]);
                }
                let replay = c.state.replay();
                load(ctx, s, "OV_darkblue", false);
                if replay {
                    self.game_states.push(2);
                }
                self.hide += 1;
            }
        }
    }

    /// The save screens' update (`fe_memcard_update`, `0x1D8E28`, with
    /// the overlays' input): while the dialog is up it alone takes the
    /// input, the state ticking under it only when the dialog drives it
    /// (the busy message, the overwrite question: `0x1CA570`); else the
    /// input (`ov_update`; left and right the base's `0x1D8C98`), then the
    /// state's update; what they asked acted on.
    fn save_card_update(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        let Kind::SaveCard(c) = &mut s.kind else { return };
        // The dialog closed after its answer: gone, the parent told 0x16
        // (`fe_memcard_answer`: the next dialog shown, if any).
        if c.popup.as_ref().is_some_and(|p| p.closing) {
            s.screens.pop();
            c.popup = None;
            if let Some(d) = c.state.base_mut().dialog_closed() {
                c.outs.push(memcard::Out::Dialog(d));
            }
            self.save_card_outs(ctx, s);
        }
        let Kind::SaveCard(c) = &mut s.kind else { return };
        if let Some(p) = &mut c.popup {
            let k = s.screens.len() - 1;
            if !p.running {
                // `fe_popup_trans_in` (`0x1C5C78`), then its start
                // (`0x1C5BD0`): the menu on the highlighted button, active.
                let desc = popup_desc(ctx, &p.dialog);
                let again = std::mem::take(&mut p.again);
                if p.open.transition_in(ctx, &mut s.screens[k], &desc, again) {
                    p.running = true;
                    let screen = &mut s.screens[k];
                    crate::popup::start(screen);
                    if let Some(m) = screen.find_name("Menu0000") {
                        screen.menu_select(ctx, &mut Quiet, m, crate::popup::default_item(i32::from(p.dialog.highlight), p.dialog.buttons.count()));
                        screen.activate(ctx, &mut Quiet, m, true);
                        crate::popup::answer(screen, m, 5);
                    }
                }
                return;
            }
            if p.dialog.drive {
                self.save_card_tick(ctx, s);
            }
            if *input != ui::Input::default() {
                let k = s.screens.len() - 1;
                let mut screen = std::mem::take(&mut s.screens[k]);
                let took = {
                    let mut owner = StateOwner { o: self, kind: &mut s.kind, newest: None };
                    group_input(ctx, &mut screen, &mut owner, 0, input)
                };
                s.screens[k] = screen;
                if let Some(sound) = took.filter(|&n| n != 0) {
                    self.sounds.push(sound);
                }
            }
            self.save_card_outs(ctx, s);
            return;
        }
        // The keyboard over it (`fe_keyboard_input`) takes every button; its
        // close tells the state 0x16, Enter first 0xD (`0x211C10`: the name,
        // then the save).
        if let Some(kb) = &mut c.keyboard {
            let k = s.screens.len() - 1;
            let (sound, done) = kb.input(ctx, &mut s.screens[k], input);
            self.sounds.extend(sound);
            if let crate::keyboard::Done::Close(_) = done {
                let accepted = kb.accepted;
                let text = String::from_utf8_lossy(&kb.text).into_owned();
                c.keyboard = None;
                s.screens.pop();
                c.state.base_mut().keyboard_closed();
                if accepted && let memcard::CardState::Profile(p) = &mut c.state {
                    let (name, more) = p.named(ctx, &text);
                    self.named = Some(name);
                    self.requests.push(Request::SlotName);
                    c.outs.extend(more);
                }
                self.save_card_outs(ctx, s);
            }
            self.save_card_tick(ctx, s);
            return;
        }
        if c.state.base_mut().input(&mut s.screens[s.main], input.dirs[2], input.dirs[3]) {
            // Taken by the base: no more input this tick.
        } else {
            self.update_input(ctx, s, input);
        }
        self.save_card_outs(ctx, s);
        self.save_card_tick(ctx, s);
    }

    /// The state's own update ([`memcard::SaveRace::update`]) and what it
    /// asked.
    fn save_card_tick(&mut self, ctx: &Ctx, s: &mut State) {
        let Kind::SaveCard(c) = &mut s.kind else { return };
        let outs = c.state.update(ctx, &mut s.screens[s.main], &mut Quiet, &self.card);
        c.outs.extend(outs);
        self.save_card_outs(ctx, s);
    }

    /// The save screens' asks: a dialog pushed (the `popup` screen loaded
    /// with its thread 0, `fe_popup_setup` `0x1C5B40`), described again
    /// (`0x1C5E20`: laid out again at full size, started again) or closed;
    /// a job for the card file; the finish (`0x1FDF48`, `0x1FECA8`: the
    /// state and its dialog closed at once, phase 7).
    fn save_card_outs(&mut self, ctx: &Ctx, s: &mut State) {
        let Kind::SaveCard(c) = &mut s.kind else { return };
        for o in std::mem::take(&mut c.outs) {
            match o {
                memcard::Out::Dialog(d) => {
                    let Some(data) = ctx.lui.screen("popup") else { continue };
                    if c.popup.take().is_some() {
                        s.screens.pop();
                    }
                    let mut screen = Screen::new(ctx, &data);
                    screen.play(0, false);
                    s.screens.push(screen);
                    c.popup = Some(CardPopup { dialog: d, open: crate::popup::Opening::default(), running: false, again: true, closing: false });
                }
                memcard::Out::Redescribe(d) => {
                    if let Some(p) = &mut c.popup {
                        let k = s.screens.len() - 1;
                        p.dialog = d;
                        if p.running {
                            let screen = &mut s.screens[k];
                            p.open.redescribe(ctx, screen, &popup_desc(ctx, &p.dialog));
                            crate::popup::start(screen);
                            if let Some(m) = screen.find_name("Menu0000") {
                                screen.menu_select(ctx, &mut Quiet, m, crate::popup::default_item(i32::from(p.dialog.highlight), p.dialog.buttons.count()));
                                screen.activate(ctx, &mut Quiet, m, true);
                                crate::popup::answer(screen, m, 5);
                            }
                        }
                    }
                }
                memcard::Out::CloseDialog => {
                    if let Some(p) = &mut c.popup {
                        p.closing = true;
                    }
                }
                memcard::Out::Job(j) => self.requests.push(Request::Card(j)),
                // The profile save's finish (`0x211AF0`): purpose 0x18
                // leaves the race (`race_leave(…, 0)`); else, as the
                // replay's, the state and its children closed.
                memcard::Out::Finish(0x18) => {
                    self.requests.push(Request::Leave);
                }
                memcard::Out::Finish(_) => {
                    if c.popup.take().is_some() {
                        s.screens.pop();
                    }
                    if c.keyboard.take().is_some() {
                        s.screens.pop();
                    }
                    s.phase = 7;
                    s.destroy = true;
                }
                // The keyboard for the name, over the state: `Fullkeyboard`
                // (`fe_keyboard_new`), the slot's name given, at least one
                // character, the static text `kT_KEYUserName`; set up at once
                // (`fe_keyboard_trans_in`, done) and started.
                memcard::Out::Keyboard(name) => {
                    let Some(data) = ctx.lui.screen("Fullkeyboard") else { continue };
                    let mut screen = Screen::new(ctx, &data);
                    screen.play(0, false);
                    if let Some(k) = screen.find_name("HelpGroup") {
                        screen.set_drawn(k, false);
                    }
                    let label = ctx.strings.get(name_hash("kT_KEYUserName")).unwrap_or("");
                    let mut kb = crate::keyboard::Keyboard::profile_name(&name, label);
                    kb.transition_in(ctx, &mut screen, false);
                    kb.start(ctx, &mut screen);
                    s.screens.push(screen);
                    c.keyboard = Some(Box::new(kb));
                }
            }
        }
    }

    /// The replay menu's set-up (`0x20DCB0`): `64replay` with its thread 0,
    /// the HUD hidden, the popup and the help's `showhelp` hidden, the
    /// timeline shown (`hidetimeline` shown, `showtimeline` hidden), the
    /// help panel up; the camera's label; watching a saved replay its
    /// `+0xB4` (the menu then on item 2, `option_savereplay` neither drawn
    /// nor enabled); the menu silent as it moves (`+0x90` bit 3).
    fn replay_setup(&mut self, ctx: &Ctx, s: &mut State) {
        let saved = self.replay.saved;
        if let Kind::ReplayMenu(m) = &mut s.kind {
            *m = ReplayMenu { open: false, timeline_hidden: false, help_y: HELP_SHOWN, help_speed: 0, saved };
        }
        if !load(ctx, s, "64replay", true) {
            return;
        }
        self.hide += 1;
        set_shown(s, "ReplayMenuPopup", false);
        set_shown(s, "showhelp", false);
        set_shown(s, "hidetimeline", true);
        set_shown(s, "showtimeline", false);
        replay_camera(s, self.replay.camera);
        let screen = &mut s.screens[s.main];
        if let Some(k) = screen.find_name("ReplayMenu") {
            if let ui::Data::Menu(menu) = &mut screen.elements[k].data {
                menu.flags |= 8;
            }
            if saved {
                screen.menu_select(ctx, &mut Quiet, k, 2);
            }
        }
        // `ov_replay_object_made` (`0x20DE78`, as each object is made): the
        // items' values; watching a saved replay, Save replay neither drawn
        // nor enabled.
        for (name, v) in [("option_savereplay", 0), ("option_exitreplay", 1), ("option_continue", 2)] {
            if let Some(k) = screen.find_name(name) {
                screen.elements[k].value = v;
            }
        }
        if saved && let Some(k) = screen.find_name("option_savereplay") {
            screen.set_drawn(k, false);
            screen.elements[k].set(flag::ENABLED, false);
        }
    }

    /// The replay menu's input (`0x20DF80`, as the state's `+0x44`, when a
    /// UI button is pressed): closed, `ReplayMenuUp` and `ReplayMenuDown`
    /// move the help panel (sound 2 when it stands at that end or turns
    /// round), Start opens the popup (sound 6, the game-state kind 2
    /// pushed, the menu moving with sounds), Square shows or hides the
    /// timeline; open, `UINext` chooses: item 1 leaves (the overlay closed
    /// with `TransitionOut`, the play-back stopped, the results' loop asked,
    /// or watching a saved replay the race left), item 0 saves (the
    /// play-back stopped, the save, 18), item 2 goes back to the replay;
    /// `UIPrevious` closes the popup (sound 3). With none taken and the
    /// popup closed, the replay's buttons (`0x26F8B0`). True when taken.
    fn replay_input(&mut self, s: &mut State) -> bool {
        let k = self.replay.keys;
        let Kind::ReplayMenu(m) = &mut s.kind else { return false };
        if !m.open {
            if k.menu_up {
                if m.help_y == HELP_HIDDEN || m.help_speed == 4 {
                    self.sounds.push(2);
                }
                m.help_speed = -4;
                return true;
            }
            if k.menu_down {
                if m.help_y == HELP_SHOWN || m.help_speed == -4 {
                    self.sounds.push(2);
                }
                m.help_speed = 4;
                return true;
            }
        }
        if k.start && !m.open {
            self.sounds.push(6);
            self.game_states.push(2);
            m.open = true;
            let screen = &mut s.screens[s.main];
            if let Some(i) = screen.find_name("ReplayMenu")
                && let ui::Data::Menu(menu) = &mut screen.elements[i].data
            {
                menu.flags &= !8;
            }
            return true;
        }
        if m.open && k.next {
            let screen = &mut s.screens[s.main];
            // The focused item's `+0x18` (`ov_replay_object_made`).
            let chosen = screen.find_name("ReplayMenu").and_then(|i| match &screen.elements[i].data {
                ui::Data::Menu(menu) => menu.focus.map(|f| screen.elements[f].value),
                _ => None,
            });

            match chosen {
                Some(1) => {
                    self.ops.push(Op::CloseTop);
                    if let Some(fr) = screen.labelled("TransitionOut") {
                        screen.play(fr, true);
                    }
                    self.requests.push(Request::ReplayStop);
                    if !m.saved {
                        self.requests.push(Request::ReplayLoop);
                    } else {
                        self.requests.push(Request::Leave);
                    }
                    self.game_states.pop();
                }
                Some(0) => {
                    self.requests.push(Request::ReplayStop);
                    self.ops.push(Op::Open(0x12));
                    self.game_states.pop();
                }
                Some(2) => {
                    m.open = false;
                    self.game_states.pop();
                }
                _ => {}
            }
            return true;
        }
        if !m.open {
            if k.timeline {
                m.timeline_hidden = !m.timeline_hidden;
                let hidden = m.timeline_hidden;
                set_shown(s, "top", !hidden);
                set_shown(s, "hidetimeline", !hidden);
                set_shown(s, "showtimeline", hidden);
                return true;
            }
            self.requests.push(Request::ReplayButtons);
            return false;
        }
        if k.previous {
            self.sounds.push(3);
            self.game_states.pop();
            m.open = false;
            let screen = &mut s.screens[s.main];
            if let Some(i) = screen.find_name("ReplayMenu")
                && let ui::Data::Menu(menu) = &mut screen.elements[i].data
            {
                menu.flags |= 8;
            }
            return true;
        }
        false
    }

    /// The replay menu's update (`0x20E578`): the help panel moved and held
    /// at its ends (`hidehelp` shown at the top, `showhelp` at the bottom),
    /// `bottom` at its height, the popup shown while open; the camera's
    /// label and the timeline's mark (`percentcomplete` at 170 + 315 × the
    /// tick ÷ the last, `0x20E860`).
    fn replay_update(&mut self, s: &mut State) {
        let view = self.replay;
        let Kind::ReplayMenu(m) = &mut s.kind else { return };
        let y = m.help_y + m.help_speed;
        m.help_y = y;
        if !(HELP_SHOWN < y && y < HELP_HIDDEN) {
            m.help_y = if HELP_SHOWN < y { HELP_HIDDEN } else { HELP_SHOWN };
            m.help_speed = 0;
        }
        let (y, open) = (m.help_y, m.open);
        set_shown(s, "hidehelp", y == HELP_SHOWN);
        set_shown(s, "showhelp", y == HELP_HIDDEN);
        set_shown(s, "ReplayMenuPopup", open);
        replay_camera(s, view.camera);
        let Some(screen) = s.screens.get_mut(s.main) else { return };
        if let Some(k) = screen.find_name("bottom") {
            screen.elements[k].pos[1] = y as f32;
        }
        if let Some(k) = screen.find_name("percentcomplete") {
            let f = if view.last < 1 { 0.0 } else { view.tick as f32 / view.last as f32 };
            screen.elements[k].pos[0] = f * 315.0 + 170.0;
        }
    }

    /// The message center's view opened or closed as its events asked: the
    /// view's screen (`113ViewMessage` with its thread 0) loaded, set up
    /// and entered (a child state pushed, `uistack_push_child`), or dropped
    /// (the center told 0x14, `0x1E4658`, the list refilled; the view
    /// closed at once).
    fn messages_views(&mut self, ctx: &Ctx, s: &mut State) {
        let Kind::Messages(Some(c)) = &mut s.kind else { return };
        if std::mem::take(&mut c.closing) {
            s.screens.truncate(s.main + 1);
            c.view_closed(ctx, &mut s.screens[s.main], &self.mailbox);
        }
        if let Some(v) = c.opening.take()
            && let Some(data) = ctx.lui.screen("113ViewMessage")
        {
            let mut screen = Screen::new(ctx, &data);
            screen.play(0, false);
            let v = View::setup(&mut screen, v.id, v.number);
            v.transition_in(ctx, &mut screen, &self.mailbox, true);
            // The child's start: its root active.
            screen.activate(ctx, &mut Quiet, 0, true);
            s.screens.push(screen);
            c.view = Some(v);
        }
        let acts = std::mem::take(&mut c.acts);
        if let Some(screen) = s.screens.get_mut(s.main) {
            let mut screen = std::mem::take(screen);
            {
                let mut owner = StateOwner { o: self, kind: &mut s.kind, newest: None };
                for (k, on) in acts {
                    screen.activate(ctx, &mut owner, k, on);
                }
            }
            s.screens[s.main] = screen;
        }
    }

    /// The session's setup (`0x2086F0`): `38session` with its thread 0 as
    /// the state's screen, the HUD hidden, then the overlay's own
    /// ([`Session::setup`]) for the event's area (NewRace's event record's
    /// id in the areas' table, `0x154668`).
    fn session_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "38session", true) {
            return;
        }
        self.hide += 1;
        let screen = &mut s.screens[s.main];
        let area = self.session_areas.iter().find(|a| a.event == self.info.event_id);
        let mut se = Session::setup(ctx, screen, area, &self.world, std::mem::take(&mut self.textures));
        self.textures = std::mem::take(&mut se.textures);
        s.kind = Kind::Session(Some(Box::new(se)));
        self.session_screen(ctx, s, |_, _, _, _| {});
    }

    /// A routine of the session overlay on its screen, with the loader
    /// lent it; then the activations it asked for (with the state's owner,
    /// so the menus' focus events come back to it).
    fn session_screen(&mut self, ctx: &Ctx, s: &mut State, f: impl FnOnce(&mut Session, &Ctx, &mut Screen, &session::World)) {
        if s.screens.is_empty() {
            return;
        }
        let mut screen = std::mem::take(&mut s.screens[s.main]);
        StateOwner { o: self, kind: &mut s.kind, newest: None }.session_do(ctx, &mut screen, f);
        s.screens[s.main] = screen;
    }

    /// `ov_fsstandings_setup` (`0x1E5BC8`): `42freestyle_standings` and the
    /// dark blue panel, each from its thread 0; the HUD hidden; the event
    /// and the kind's word ("%s - %s"); the title by the heat (1
    /// `kT_OVRCMNQFHeat1Stand` with `total` hidden, 2
    /// `kT_OVRCMNQFHeat2Stand`); `heat1` `kT_OVRCMNScoreColon` outside
    /// World Circuit. Heat 1 going straight to the final (`+0x70` = 3) is
    /// the "final round". A line for each slot with a score (the
    /// `GameModeMan`'s `+0x10` + 1), by the order: `rider_%d` its name,
    /// `run_1.%d` its first run (`gmhandler_run_score(…, 0)`) or "DNF" on
    /// the player's place's line when the player gave up in heat 1; in
    /// heat 2 or the final round `run_2.%d` its second run and `total_%d`
    /// their sum ("DNF" and no total for the player given up; "- - -" on
    /// the player's line in the final round), else `run_2.%d` "- - -" and
    /// no total. In heat 1 without a DNF shown the player's place's
    /// `help_current0%d` (at most the sixth) shown, the others hidden, and
    /// in the final round it says `kT_CMNHELPEarnedEnoughPoints`.
    /// `help_advance` and `help_sorry` hidden, then in heat 2 the first for
    /// the first three, else the second with option 0 the heat (2, Go To
    /// Map); with a DNF shown option 0 Go To Map. The options (`0x46E0C8`:
    /// Next Heat, Restart, Replay, Records, Quit) on `overlayOpt0`–`4`,
    /// the first `kT_OVRCMNFinalRound` when it is Next Heat with `+0x70` at
    /// 3. The player's DNF is its given-up flag (`0x5360D0`, the Give Up
    /// dialog's), not the DNF mark a time up leaves.
    fn fs_standings_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "42freestyle_standings", true) {
            return;
        }
        load(ctx, s, "OV_darkblue", false);
        self.hide += 1;
        let info = self.info.clone();
        let (kind, heat, place) = (info.kind, info.heat, info.player_place());
        let word = match kind {
            1 => ctx.strings.get(name_hash("kT_cmnSlopeCaps")),
            2 => ctx.strings.get(name_hash("kT_cmnBigAirCaps")),
            3 => ctx.strings.get(name_hash("kT_cmnPipeCaps")),
            _ => None,
        }
        .unwrap_or("");
        set_raw(s, "track_event", &format!("{} - {word}", info.event));
        match heat {
            1 => {
                set_key(s, "title", "kT_OVRCMNQFHeat1Stand");
                set_shown(s, "total", false);
            }
            2 => set_key(s, "title", "kT_OVRCMNQFHeat2Stand"),
            _ => {}
        }
        if info.mode != 0 {
            set_key(s, "heat1", "kT_OVRCMNScoreColon");
        }
        let final_round = heat == 1 && info.next_heat == 3;
        // The player's given-up flag (`0x5360D0` + its slot × 4).
        let player_dnf = info.given_up;
        let run = |r: usize, slot: usize| info.runs.get(r).and_then(|row| row.get(slot)).copied().unwrap_or(0);
        let mut dnf_shown = false;
        for (i, &slot) in info.order.iter().enumerate() {
            let n = i + 1;
            let dnf = i == place && player_dnf;
            set_raw(s, &format!("rider_{n}"), info.name(slot));
            if dnf && heat == 1 {
                set_raw(s, &format!("run_1.{n}"), "DNF");
                dnf_shown = true;
            } else {
                set_raw(s, &format!("run_1.{n}"), &run(0, slot).to_string());
            }
            if heat == 2 || final_round {
                if dnf {
                    set_raw(s, &format!("run_2.{n}"), "DNF");
                    dnf_shown = true;
                    set_drawn(s, &format!("total_{n}"), false);
                } else {
                    set_raw(s, &format!("run_2.{n}"), &run(1, slot).to_string());
                    set_raw(s, &format!("total_{n}"), &(run(0, slot) + run(1, slot)).to_string());
                    if i == place && final_round {
                        set_raw(s, &format!("run_2.{n}"), "- - -");
                    }
                }
            } else {
                set_raw(s, &format!("run_2.{n}"), "- - -");
                set_drawn(s, &format!("total_{n}"), false);
            }
        }
        let mut current = None;
        for n in 1..7 {
            let name = format!("help_current0{n}");
            if heat == 1 && place.min(5) + 1 == n && !dnf_shown {
                set_shown(s, &name, true);
                current = Some(n);
            } else {
                set_shown(s, &name, false);
            }
        }
        if final_round && let Some(n) = current {
            set_key(s, &format!("help_current0{n}"), "kT_CMNHELPEarnedEnoughPoints");
        }
        let mut options = FS_STANDINGS_OPTIONS;
        set_shown(s, "help_advance", false);
        set_shown(s, "help_sorry", false);
        if dnf_shown {
            options[0] = 2;
        } else if heat == 2 {
            if place < 3 {
                set_shown(s, "help_advance", true);
            } else {
                set_shown(s, "help_sorry", true);
                options[0] = heat as u32;
            }
        }
        let screen = &mut s.screens[s.main];
        for (i, &o) in options.iter().enumerate() {
            if let Some(k) = screen.find_name(&format!("overlayOpt{i}")) {
                let key = if i == 0 && o == 1 && info.next_heat == 3 { "kT_OVRCMNFinalRound" } else { RESULT_LABELS[o as usize] };
                screen.set_text_key(k, name_hash(key));
                screen.elements[k].value = o;
            }
        }
    }

    /// `ov_peakchal_results_setup` (`0x1E8968`): `70peakchal_results` and
    /// the dark blue panel, each from its thread 0; the HUD hidden;
    /// `title1` `kT_TITLERivalChallenge`, `title2` the challenge's name
    /// (`peak_challenge_name`, types 6–11). A time challenge (6–8):
    /// `label_target_timescore` `kT_OVRCMNTimeToBeatColon`,
    /// `label_timescore` `kT_OVRCMNYourTimeColon`, `target_timescore` the
    /// limit (`+0x78` × 1/60 to whole seconds, unsigned, `ov_time_text`),
    /// `timescore` the player's time (`0x536040` × 1/60) or "DNF" with the
    /// DNF mark (`0x5360A8`); a points challenge `kT_OVRCMNScoreToBeatColon`,
    /// `kT_CMNYourScore`, the target (`+0x7C`) and the score as "%d", or
    /// "DNF". `helptext` by the player's place (`0x536130` of its slot): 0–3
    /// `kT_HELPCongratWonChal`, else `kT_HELPSorryBeatTime` (time) or
    /// `kT_HELPSorryBeatScore`, not drawn when the player gave up
    /// (`0x5360D0`). The options (`0x46E5F0`: Go To Map, Restart, Quit) on
    /// `overlayOpt0`–`2`, the label table's (`0x441910`) by id, each its id
    /// as its value; `overlayOpt3` and `4` not drawn and passed over.
    fn peak_results_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "70peakchal_results", true) {
            return;
        }
        load(ctx, s, "OV_darkblue", false);
        self.hide += 1;
        let info = self.info.clone();
        let ty = info.event_type;
        set_key(s, "title1", "kT_TITLERivalChallenge");
        if (6..12).contains(&ty) {
            set_key(s, "title2", PEAK_CHALLENGE_NAMES[usize::from(ty - 6)]);
        }
        let slot = info.player;
        let dnf = info.dnf.first().copied().unwrap_or(false);
        let result = info.times.first().copied().unwrap_or(0);
        let time = (6..9).contains(&ty);
        if time {
            set_key(s, "label_target_timescore", "kT_OVRCMNTimeToBeatColon");
            set_key(s, "label_timescore", "kT_OVRCMNYourTimeColon");
            set_raw(s, "target_timescore", &time_text((info.limit as u32 as f32 * TICK_SECONDS) as u32 as i32));
            let mine = if dnf { "DNF".to_string() } else { time_text((result as f32 * TICK_SECONDS) as u32 as i32) };
            set_raw(s, "timescore", &mine);
        } else {
            set_key(s, "label_target_timescore", "kT_OVRCMNScoreToBeatColon");
            set_key(s, "label_timescore", "kT_CMNYourScore");
            set_raw(s, "target_timescore", &info.target.to_string());
            let mine = if dnf { "DNF".to_string() } else { result.to_string() };
            set_raw(s, "timescore", &mine);
        }
        let place = info.places.get(slot).copied().unwrap_or(9);
        let help = if place <= 3 {
            "kT_HELPCongratWonChal"
        } else if time {
            "kT_HELPSorryBeatTime"
        } else {
            "kT_HELPSorryBeatScore"
        };
        set_key(s, "helptext", help);
        if info.given_up {
            set_drawn(s, "helptext", false);
        }
        let screen = &mut s.screens[s.main];
        for i in 0..5 {
            let Some(k) = screen.find_name(&format!("overlayOpt{i}")) else { continue };
            match PEAK_RESULTS_OPTIONS.get(i) {
                Some(&o) => {
                    screen.set_text_key(k, name_hash(RESULT_LABELS[o as usize]));
                    screen.elements[k].value = o;
                }
                None => {
                    screen.elements[k].set(flag::VISIBLE, false);
                    screen.elements[k].set(flag::SKIP, true);
                }
            }
        }
    }

    /// A Big Challenge's overlays' setup (`0x1F73F0`, `0x1F7700`): the
    /// screen with its thread 0, the HUD hidden; their objects
    /// (`0x1F7528`, `0x1F77B8`) `yes` 0, `no` 1, `info` 2.
    fn bc_setup(&mut self, ctx: &Ctx, s: &mut State, name: &str) {
        if !load(ctx, s, name, true) {
            return;
        }
        self.hide += 1;
        let screen = &mut s.screens[s.main];
        for (n, v) in [("yes", 0), ("no", 1), ("info", 2)] {
            if let Some(k) = screen.find_name(n) {
                screen.elements[k].value = v;
            }
        }
    }

    /// The challenge's start's transition in (`0x1F7460`, entering anew):
    /// `chalname` its name, `ObjText` its description wrapped to its box
    /// (the mission interface's `0x153CF8`, `0x153D98`: the big
    /// challenges' table's keys).
    fn bc_start_transition_in(&self, ctx: &Ctx, screen: &mut Screen, id: u32) {
        let Some(&(_, title, text)) = self.challenge_keys.iter().find(|c| c.0 == id) else { return };
        if let Some(k) = screen.find_name("chalname") {
            screen.set_text_raw(k, ctx.strings.get(title).unwrap_or(""));
        }
        if let Some(k) = screen.find_name("ObjText") {
            screen.set_text_wrapped(ctx, k, ctx.strings.get(text).unwrap_or(""));
        }
    }

    /// The GameModule's tick taking the script manager's request
    /// (`0x230854`): overlay 29 (the challenge's start) or 30 (its
    /// failure) for the challenge `id`, the game-state kind 3 pushed.
    pub fn open_challenge(&mut self, overlay: u32, id: u32) {
        self.challenge_asked = Some(id);
        if self.open(overlay) {
            self.game_states.push(3);
        }
        self.challenge_asked = None;
    }

    /// `ov_options_setup` (`0x1F91D0`): `37beoptions` with thread 0, the
    /// HUD hidden; each control filled from the options word and the
    /// cameras, and the sound told the sliders' and switches' levels as
    /// they stand (`options_set_*`: no change). Online's voice chat
    /// (`EATalkPair`, `EATalk`, `EATalksl`): offline both hidden and
    /// passed over.
    fn options_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "37beoptions", true) {
            return;
        }
        self.hide += 1;
        let w = self.options;
        let screen = &mut s.screens[s.main];
        // `0lb`, the HUD: Full 0, Minimal 1, None 2, by bits 30–31.
        if let Some(k) = screen.find_name("0lb") {
            for (i, key) in ["kT_CMNHUDFull", "kT_CMNHUDMinimal", "kT_CMNHUDNone"].iter().enumerate() {
                screen.list_add_key(ctx, k, name_hash(key), i as i32);
            }
            if let Some(i) = screen.list_find(k, (w >> 30) as i32) {
                screen.list_select(k, i);
            }
        }
        // `1lb`, `2lb`: the cameras, Near, Mid, Far (0x3C–0x3E); the
        // second's only with two views; `camera select` and `camera 2
        // select` "%d" of `kT_CMNCameraVar` with 1 and 2.
        let views = self.views;
        for (player, (list, label)) in [("1lb", "camera select"), ("2lb", "camera 2 select")].into_iter().enumerate() {
            let Some(k) = screen.find_name(list) else { continue };
            for (key, id) in [("kT_OVRCMNNear", 0x3C), ("kT_OVRCMNMid", 0x3D), ("kT_OVRCMNFar", 0x3E)] {
                screen.list_add_key(ctx, k, name_hash(key), id);
            }
            if (player == 0 || views > 1)
                && let Some(i) = screen.list_find(k, self.cameras[player] as i32)
            {
                screen.list_select(k, i);
            }
            if let Some(t) = screen.find_name(label)
                && let Some(f) = ctx.strings.get(name_hash("kT_CMNCameraVar"))
            {
                screen.set_text_raw(t, &f.replacen("%d", &(player + 1).to_string(), 1));
            }
        }
        // The sliders: twelve steps (0–11); music bits 0–3, effects 8–11,
        // speech 4–7.
        for (name, shift) in [("4sl", 0), ("5sl", 8), ("6sl", 4)] {
            if let Some(k) = screen.find_name(name) {
                screen.slider_set(k, 12, ((w >> shift) & 0xF) as i32);
            }
        }
        // `7lb` the DJ (bit 17), `8lb` the arcade sounds (bit 16): Off 0,
        // On 1.
        for (name, bit) in [("7lb", 17), ("8lb", 16)] {
            if let Some(k) = screen.find_name(name) {
                screen.list_add_key(ctx, k, name_hash("kT_CMNOff"), 0);
                screen.list_add_key(ctx, k, name_hash("kT_CMNOn"), 1);
                if let Some(i) = screen.list_find(k, ((w >> bit) & 1) as i32) {
                    screen.list_select(k, i);
                }
            }
        }
        if let Some(k) = screen.find_name("EATalkPair") {
            screen.elements[k].set(flag::VISIBLE, false);
            screen.elements[k].set(flag::SKIP, true);
        }
        if let Some(k) = screen.find_name("EATalk") {
            screen.elements[k].set(flag::SKIP, true);
            screen.elements[k].set(flag::VISIBLE, false);
        }
        options_before_draw(&self.info, screen);
        // The `save` item's place in its menu, for the answers.
        let save = screen.find_name("save").and_then(|k| {
            (1..screen.elements.len()).find_map(|m| match &screen.elements[m].data {
                ui::Data::Menu(_) => screen.elements[m].children.iter().position(|&c| c == k).map(|i| (m, i as u8)),
                _ => None,
            })
        });
        s.kind = Kind::Options(save);
    }

    /// The PDA resident (`0x20D158`), once.
    fn add_pda(&mut self, ctx: &Ctx) {
        if !self.residents.is_empty() {
            return;
        }
        let mut pda = State { id: 0x29, kind: Kind::Pda, main: 0, phase: 5, again: false, active: true, drawn: true, destroy: false, screens: Vec::new() };
        for (name, alongside) in [("PDATemplate", false), ("bganim1", true)] {
            if let Some(d) = ctx.lui.screen(name) {
                let mut sc = Screen::new(ctx, &d);
                sc.play(0, alongside);
                pda.screens.push(sc);
            }
        }
        self.pda_thermometer(ctx, &mut pda);
        self.residents.push(pda);
    }

    /// The `online` mod's Online Map's input before the map's menus take
    /// it (`crate::online_map::OnlineMap::input`): a marker asked about
    /// brings the map's confirm popup up with its question, refused the
    /// refusal's sound; a click elsewhere chooses a menu's item under it
    /// (its focus, then Cross). What's left goes on to the menus.
    fn online_map_input(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) -> ui::Input {
        let mut input = *input;
        let popup = matches!(&s.kind, Kind::Map(Some(m)) if m.popup);
        let Some(om) = self.online_map.as_mut() else { return input };
        let act = om.input(&mut input, popup);
        let click = om.click.take();
        match act {
            Some(crate::online_map::Act::Popup(q)) => {
                self.sounds.push(6);
                self.map_screen(ctx, s, |m, ctx, sc, g| {
                    m.popup_ask(ctx, sc, g, &q);
                    0
                });
            }
            Some(crate::online_map::Act::Refused(_)) => self.sounds.push(4),
            None => {
                if let Some(p) = click
                    && !s.screens.is_empty()
                {
                    let mut screen = std::mem::take(&mut s.screens[s.main]);
                    if let Some((menu, i)) = crate::online_map::menu_item_at(ctx, &mut screen, p) {
                        screen.menu_select(ctx, &mut StateOwner { o: self, kind: &mut s.kind, newest: None }, menu, i);
                        input.next = true;
                    }
                    s.screens[s.main] = screen;
                }
            }
        }
        input
    }

    /// The `online` mod's Online Map done with (a drop or a join asked):
    /// every overlay closed and the game resumed, as the transport's choice
    /// closes them (gp−0x9F4 = 3); the pause menu's game state popped here,
    /// the key's as the map closes.
    fn online_done(&mut self) {
        if self.online_map.as_ref().is_some_and(|om| !om.by_key) {
            self.game_states.pop();
        }
        self.after = 3;
    }

    /// The map's setup (`0x2084E0`): `Map` with its thread 0 as the state's
    /// screen, the HUD hidden (`ov_enter_hide_hud`), and the map object's
    /// setup (`map_setup`, `0x200748`: in modes 1, 3 and 4 the PDA resident
    /// first, `0x20D158`). As `Map`'s objects are made (`0x208560` â†’
    /// `0x200A18`) `SP_PeakList` is put on its item.
    fn map_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "Map", true) {
            return;
        }
        self.hide += 1;
        if matches!(self.map.mode, 1 | 3 | 4) {
            self.add_pda(ctx);
        }
        let mut screen = std::mem::take(&mut s.screens[s.main]);
        // The constructor (`0x200700`): in modes 2 and up the peak is the
        // race's event's (NewRace's event record, `+0x54`).
        let peak = eventselect::EVENTS.get(usize::try_from(self.info.event_id).unwrap_or(usize::MAX)).map_or(0, |e| e.2);
        if self.map.mode >= 2 {
            self.map.peak = u32::from(peak);
        }
        if let Some(k) = screen.find_name("SP_PeakList") {
            // The race's event's peak counts only in modes 2 and up.
            screen.menu_select(ctx, &mut Quiet, k, Map::peak_list_item(&self.map, peak));
        }
        let map = Map::new(ctx, &mut screen, &mut self.map, &self.career, &mut self.textures);
        s.kind = Kind::Map(Some(Box::new(map)));
        StateOwner { o: self, kind: &mut s.kind, newest: None }.map_do(ctx, &mut screen, |_, _, _, _| 0);
        s.screens[s.main] = screen;
    }

    /// A routine of the map on its screen (the state's `+0x40`).
    fn map_screen(&mut self, ctx: &Ctx, s: &mut State, f: impl FnOnce(&mut Map, &Ctx, &mut Screen, &mut eventselect::Globals) -> u32) -> u32 {
        if s.screens.is_empty() {
            return 0;
        }
        let mut screen = std::mem::take(&mut s.screens[s.main]);
        let r = StateOwner { o: self, kind: &mut s.kind, newest: None }.map_do(ctx, &mut screen, f);
        s.screens[s.main] = screen;
        r
    }

    /// The transition in (`+0x3C`): the pause menu's first time (`0x1F8490`)
    /// shows only its options' icon groups, one under another 40 apart.
    /// None says done (a thread's 0x42 runs them).
    fn transition_in(&mut self, ctx: &Ctx, s: &mut State) -> bool {
        // `0x208580` (`map_transition_in`): entering again, the level shown
        // and filled; not done (the screen's thread says when).
        if let Kind::Map(_) = s.kind {
            let again = s.again;
            self.map_screen(ctx, s, |m, ctx, sc, g| {
                m.transition_in(ctx, sc, g, again);
                0
            });
            return false;
        }
        // `0x1FFFC0`: the title and the greeting, once.
        if let Kind::RewardList(Some(r)) = &mut s.kind {
            let player = self.info.slot_name(ctx.strings, self.info.player);
            let (event, kind, ty) = (self.info.event.clone(), self.info.kind, self.info.event_type);
            if let Some(screen) = s.screens.get_mut(s.main) {
                r.transition_in(ctx, screen, &event, kind, ty, &player);
            }
            return false;
        }
        // `0x196F88`: entering again, the arrows, buttons and help; not
        // done.
        if let Kind::Radio(Some(r)) = &s.kind {
            let again = s.again;
            if let Some(screen) = s.screens.get_mut(s.main) {
                r.transition_in(screen, again);
            }
            return false;
        }
        // `0x1962E0`: entering again, the playlist's parts hidden.
        if let Kind::Audio(Some(a)) = &s.kind {
            let again = s.again;
            if let Some(screen) = s.screens.get_mut(s.main) {
                a.transition_in(screen, again);
            }
            return false;
        }
        // `0x208838`: entering again, the points listed; never done.
        if let Kind::Session(_) = s.kind {
            let again = s.again;
            self.session_screen(ctx, s, |se, ctx, sc, w| {
                se.transition_in(ctx, sc, again, w);
            });
            return false;
        }
        if let Kind::BcStart(id) = s.kind {
            if s.again
                && let Some(screen) = s.screens.get_mut(s.main)
            {
                self.bc_start_transition_in(ctx, screen, id);
            }
            return false;
        }
        // `ov_mpfspre_transition_in` (`0x1FCF08`), entering anew: big air
        // and pipe move `screendata` 130 right; a race and a Jam move
        // `vsGroup` 40 down, `objectives` 67 down and `topScoreGroup` 48 up.
        // Never done.
        if let Kind::MpFsPre = s.kind {
            if s.again
                && let Some(screen) = s.screens.get_mut(s.main)
            {
                let moves: &[(&str, usize, f32)] = match self.info.kind {
                    2 | 3 => &[("screendata", 0, 130.0)],
                    5 | 6 => &[("vsGroup", 1, 40.0), ("objectives", 1, 67.0), ("topScoreGroup", 1, -48.0)],
                    _ => &[],
                };
                for &(name, axis, by) in moves {
                    if let Some(k) = screen.find_name(name) {
                        screen.elements[k].pos[axis] += by;
                    }
                }
            }
            return false;
        }
        // `ov_rivalpre_transition_in` (`0x1FD368`), entering anew: the
        // challenge's texts (its `name` first set to the player's record's
        // name, which the wrapped line then replaces). Never done.
        if let Kind::RivalPre = s.kind {
            if s.again {
                self.rival_pre_texts(ctx, s);
            }
            return false;
        }
        if let Kind::Standings(st) = &mut s.kind {
            if std::mem::take(&mut st.fill) {
                self.standings_fill(ctx, s);
            }
            return false;
        }
        let Kind::Pause(p) = &mut s.kind else { return false };
        let Some(screen) = s.screens.last_mut() else { return false };
        if p.fresh {
            p.fresh = false;
            for icon in ICONS {
                if let Some(k) = screen.find_name(&format!("{icon} group")) {
                    screen.elements[k].set(flag::VISIBLE, false);
                }
            }
            // The `online` mod's eighth item (`crate::online_map`): the
            // items closer, as many in the game's art as its seven are.
            let gap = if p.options.len() > 7 { crate::online_map::PAUSE_GAP } else { 40.0 };
            for (i, &id) in p.options.iter().enumerate().take(8) {
                if let Some(k) = screen.find_name(&format!("{} group", ICONS[id as usize])) {
                    let e = &mut screen.elements[k];
                    e.set(flag::VISIBLE, true);
                    e.pos = [0.0, i as f32 * gap, 0.0];
                }
            }
            if p.options.len() > 7
                && let Some(first) = screen.find_name("0")
            {
                let y0 = screen.elements[first].pos[1];
                for i in 1..8 {
                    if let Some(k) = screen.find_name(&i.to_string()) {
                        screen.elements[k].pos[1] = y0 + i as f32 * gap;
                    }
                }
            }
        }
        false
    }

    /// The start (`+0x34`): the pause menu colours its items (`0x1F8608`);
    /// then the base (`0x39E010`) activates the first screen's root.
    fn start(&mut self, ctx: &Ctx, s: &mut State) {
        if let Kind::Pause(p) = &s.kind
            && let Some(screen) = s.screens.last_mut()
        {
            for (i, &id) in p.options.iter().enumerate().take(8) {
                let Some(k) = screen.find_name(&i.to_string()) else { continue };
                let on = p.allowed.get(id as usize).copied().unwrap_or(!self.return_only);
                screen.elements[k].argb = match (i as u8 == self.remembered, on) {
                    (true, true) => SELECTED,
                    (true, false) => SELECTED_OFF,
                    (false, true) => NORMAL,
                    (false, false) => NORMAL_OFF,
                };
            }
        }
        // `ov_lodge_start` (`0x1F7258`): `yes` the value 0, `no` 1, then the
        // base's start.
        if let Kind::Lodge { .. } = s.kind
            && let Some(screen) = s.screens.get_mut(s.main)
        {
            for (name, v) in [("yes", 0), ("no", 1)] {
                if let Some(k) = screen.find_name(name) {
                    screen.elements[k].value = v;
                }
            }
        }
        // `0x1FF718`: after the base's, the lines from the first.
        let reward_fill = matches!(s.kind, Kind::RewardList(Some(_)));
        // `fe_radio_start` (`0x196F38`): the rows from the first, the song
        // playing (`0x197EA8`), the buttons and help.
        if let Kind::Radio(Some(r)) = &mut s.kind
            && let Some(screen) = s.screens.get_mut(s.main)
        {
            r.start(ctx, screen);
            r.show_playing(ctx, screen, self.radio.playing);
        }
        // `0x1963B0`, then `fe_state_start_restore_menu` (`0x186588`): the
        // menu on the item it was left on.
        if let Kind::Audio(Some(a)) = &s.kind
            && let Some(screen) = s.screens.get_mut(s.main)
        {
            a.start(screen);
            if let Some(m) = (1..screen.elements.len()).find(|&k| matches!(screen.elements[k].data, ui::Data::Menu(_))) {
                screen.menu_select(ctx, &mut Quiet, m, self.audio_menu);
            }
        }
        if !s.screens.is_empty() {
            let mut screen = std::mem::take(&mut s.screens[0]);
            {
                let newest = main_unless(&mut s.screens, s.main, 0);
                let mut owner = StateOwner { o: self, kind: &mut s.kind, newest };
                screen.activate(ctx, &mut owner, 0, true);
            }
            s.screens[0] = screen;
        }
        // The memory card base's start (`0x1D9860`): `text box message`
        // hidden.
        if let (Kind::SaveCard(c), Some(screen)) = (&s.kind, s.screens.get_mut(s.main)) {
            c.state.start(screen);
        }
        if reward_fill
            && let (Kind::RewardList(Some(r)), Some(screen)) = (&s.kind, s.screens.get_mut(s.main))
        {
            r.fill(screen, 0);
        }
        // `0x2085A0`: after the base's, the map's start (`0x200B08`): the
        // level shown, its menu the only one active.
        if let Kind::Map(_) = s.kind {
            self.map_screen(ctx, s, |m, ctx, sc, g| {
                m.start(ctx, sc, g);
                0
            });
        }
        // `0x208B48`: after the base's, the popup's menu off and hidden.
        if let Kind::Session(_) = s.kind {
            self.session_screen(ctx, s, |se, _, sc, _| se.start(sc));
        }
        // `0x1E41B0`: the list's menu active.
        if let Kind::Messages(Some(c)) = &mut s.kind {
            c.start(&mut s.screens[s.main]);
            self.messages_views(ctx, s);
        }
        // The rest of each start: the player's lines pulse
        // (`@TextPulseWhiteOrange` back and forth, `0x20A738`); before the
        // race the player's name (`0x1FBC20`), in the standings its name and
        // time on its place's line (`0x1E7618`).
        let lines: Vec<String> = match &s.kind {
            Kind::PreRace => vec![format!("rider{}", self.info.player + 1)],
            // `0x1FC7B0`: the player's name and run (its second in heat 2;
            // in Multiplayer the second player's too).
            Kind::PreTrick => {
                let mut v = vec!["p0rider".to_string(), if self.info.heat == 2 { "p0run2" } else { "p0run1" }.to_string()];
                if self.info.mode == 2 {
                    v.extend(["p1rider".to_string(), "p1dashes".to_string()]);
                }
                v
            }
            // `ov_standings_start` (`0x1E7618`): the first player's line;
            // in Multiplayer the second's too, but in its trick events and
            // challenges (kinds 1–3, 5, 6) neither.
            Kind::Standings(_) => {
                let mp = self.info.mode == 2;
                let players = if mp && matches!(self.info.kind, 1..=3 | 5 | 6) {
                    0
                } else if mp {
                    2
                } else {
                    1
                };
                let place = |k: usize| if k == 0 { self.info.player_place() } else { self.info.places.get(k).copied().unwrap_or(k) };
                (0..players).flat_map(|k| {
                    let at = place(k) + 1;
                    [format!("rider{at}"), format!("timePoints{at}")]
                }).collect()
            }
            // The freestyle standings' (`0x1E6510`): the player's name and
            // this heat's run on its place's line (at most the sixth).
            Kind::FsStandings => {
                let at = (self.info.player_place() + 1).min(6);
                vec![format!("rider_{at}"), format!("run_{}.{at}", self.info.heat)]
            }
            // The top times' (`0x1F7F50`): the line of the run just entered
            // (`+0x18`), and in Multiplayer the second player's (`+0x1C`).
            Kind::TopTimes(_) => {
                let ranks = if self.info.mode == 2 { &self.records.rank[..] } else { &self.records.rank[..1] };
                ranks.iter().filter(|&&r| r >= 0).flat_map(|&r| ["", "name", "with", "time"].map(|p| format!("{p}0{}", r + 1))).collect()
            }
            _ => Vec::new(),
        };
        if let Some(screen) = s.screens.get_mut(s.main) {
            for line in lines {
                if let Some(k) = screen.find_name(&line) {
                    screen.animate(ctx, k, name_hash(PULSE), 3);
                }
            }
        }
        // Their starts end with `fe_sound(14)`: before a trick event
        // (`0x1FC7B0`) and a Multiplayer one (`ov_mpfspre_start`), the
        // standings (`0x1E7618`), the freestyle standings (`0x1E6510`) and a
        // peak challenge's results (`0x1E8F18`).
        // Before a trick event `pa_line_20c0` too (`0x1FC89C`).
        if let Kind::PreTrick = s.kind {
            self.pa_intro += 1;
        }
        if matches!(s.kind, Kind::PreTrick | Kind::MpFsPre | Kind::Standings(_) | Kind::FsStandings | Kind::PeakResults) {
            self.fe_sounds.push(14);
        }
    }

    /// The update (`+0x64`): `ov_update` (`0x20E948`) passes the input to
    /// the screens in order (`uistate_input`, `0x39E060`), the first to take
    /// it keeping it.
    fn update(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        if let Kind::ReplayMenu(_) = s.kind {
            let taken = self.replay.keys.any && self.replay_input(s);
            if !taken {
                self.update_input(ctx, s, input);
            }
            self.replay_update(s);
            return;
        }
        if let Kind::SaveCard(_) = s.kind {
            self.save_card_update(ctx, s, input);
            return;
        }
        // The pause menus' (`ov_pause_update` `0x1F8770`): in menus 1, 2
        // and 4 with unread mail, the `NewMail` pulse stepped, turning
        // round at 0 and 1, as that object's alpha.
        if let Kind::Pause(p) = &mut s.kind
            && matches!(p.menu, 1 | 2 | 4)
            && self.mailbox.unread() > 0
        {
            p.pulse += p.step;
            if 1.0 <= p.pulse || p.pulse < 0.0 {
                p.pulse = if 1.0 <= p.pulse { 1.0 } else { 0.0 };
                p.step = -p.step;
            }
            let pulse = p.pulse;
            if let Some(screen) = s.screens.get_mut(s.main)
                && let Some(k) = screen.find_name("NewMail")
            {
                let [_, r, g, b] = screen.elements[k].argb;
                screen.set_colour(k, [pulse, r, g, b]);
            }
        }
        // The `online` mod's Online Map takes its markers' input first.
        let online = matches!(s.kind, Kind::Map(_)) && self.online_map.as_ref().is_some_and(|m| m.open);
        let input = &if online { self.online_map_input(ctx, s, input) } else { *input };
        self.update_input(ctx, s, input);
        // The map's: after any button its `0x2027B8` (`0x2086A0`, which asks
        // the input for Up and Down); then `ov_update` and `map_update`
        // (`0x2086C0`, in that order).
        if let Kind::Map(_) = s.kind {
            if *input != ui::Input::default() {
                let up_down = input.dirs[0] || input.dirs[1];
                self.map_screen(ctx, s, |m, ctx, sc, g| {
                    m.after_input(ctx, sc, g, up_down);
                    0
                });
            }
            self.map_screen(ctx, s, |m, _, sc, g| {
                m.update(sc, g);
                0
            });
            if online && let Some(mut om) = self.online_map.take() {
                if let Some(screen) = s.screens.get_mut(s.main) {
                    om.sync(ctx, screen, &self.map);
                }
                self.online_map = Some(om);
            }
        }
        // The message center's views opened or closed by its events.
        if let Kind::Messages(_) = s.kind {
            self.messages_views(ctx, s);
        }
        // The session's: after input with Up or Down the highlight
        // (`0x209348` → `0x209EC0`); then `ov_update` and its own
        // (`0x2093B8`).
        if let Kind::Session(_) = s.kind {
            let up_down = input.dirs[0] || input.dirs[1];
            self.session_screen(ctx, s, |se, _, sc, _| {
                if up_down {
                    se.highlight(sc);
                }
                se.update(sc);
            });
        }
        // The options' "before drawing" (`0x1FA148`), each frame.
        if let Kind::Options(_) = s.kind
            && let Some(screen) = s.screens.get_mut(s.main)
        {
            options_before_draw(&self.info, screen);
        }
        // The finish's own (`0x1E80E0`): its clock, and once it may close
        // and has stood 3 s (1 s when the player didn't finish), every
        // overlay closed and the game's flow on.
        if let Kind::Finish(f) = &mut s.kind {
            let wait = if self.info.player_out { 1.0 } else { 3.0 };
            f.timer += FINISH_STEP;
            if f.ready && wait <= f.timer {
                self.ops.push(Op::CloseAll);
                self.requests.push(Request::GoNext);
            }
        }
    }

    fn update_input(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        if *input == ui::Input::default() {
            return;
        }
        // With the message view up, the view (the child on top) takes the
        // input alone.
        let from = match &s.kind {
            Kind::Messages(Some(c)) if c.view.is_some() => s.main + 1,
            _ => 0,
        };
        for k in from..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let took = {
                let newest = main_unless(&mut s.screens, s.main, k);
                let mut owner = StateOwner { o: self, kind: &mut s.kind, newest };
                group_input(ctx, &mut screen, &mut owner, 0, input)
            };
            s.screens[k] = screen;
            if let Some(sound) = took {
                if sound != 0 {
                    self.sounds.push(sound);
                }
                break;
            }
        }
    }

    /// The PDA's thermometer (`0x20A7C0`): its format with âˆ’10 âˆ’ (the
    /// minutes) mod 15 and 'C'.
    fn pda_thermometer(&self, ctx: &Ctx, r: &mut State) {
        let Some(screen) = r.screens.first_mut() else { return };
        let Some(k) = screen.find_name("temperature") else { return };
        let ui::Data::Text(t) = &screen.elements[k].data else { return };
        let Some(format) = ctx.strings.get(t.key) else { return };
        let degrees = -10 - ((self.ticks / 3600) % 15) as i32;
        let text = format.replacen("%d", &degrees.to_string(), 1).replacen("%C", "C", 1);
        screen.set_text_raw(k, &text);
    }

    /// `0x20D220`: a results screen with one option (Continue, gpâˆ’0x890):
    /// the HUD hidden, the menu silent as it moves, the first item labelled
    /// with its option, the other four hidden and passed over.
    fn one_option(&mut self, s: &mut State) {
        self.hide += 1;
        let screen = &mut s.screens[s.main];
        if let Some(m) = screen.find_name("overlayMenu")
            && let ui::Data::Menu(menu) = &mut screen.elements[m].data
        {
            menu.flags |= 8;
        }
        for i in 0..5 {
            let Some(k) = screen.find_name(&format!("overlayOpt{i}")) else { continue };
            if i == 0 {
                screen.set_text_key(k, name_hash(RESULT_LABELS[ONE_OPTION as usize]));
                screen.elements[k].value = ONE_OPTION;
            } else {
                screen.elements[k].set(flag::VISIBLE, false);
                screen.elements[k].set(flag::SKIP, true);
            }
        }
    }

    /// Before the race (`0x1FB700`): `40race_pre` and the dark blue panel,
    /// each from its thread 0; one option; the event and its kind; the tab
    /// for the heat (World Circuit) or the mode's title; the heat's
    /// objective; each rider's name, the lines past the riders hidden; the
    /// event's record time.
    fn pre_race_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "40race_pre", true) {
            return;
        }
        load(ctx, s, "OV_darkblue", false);
        self.one_option(s);
        let info = &self.info;
        let caps = ctx.strings.get(name_hash("kT_cmnRaceCaps")).unwrap_or("");
        set_raw(s, "track_event", &format!("{} - {caps}", info.event));
        for tab in ["tab_qualifier", "tab_semifinal", "tab_final"] {
            set_shown(s, tab, false);
        }
        if info.mode == 0 {
            match info.heat {
                0 | 1 => set_shown(s, "tab_qualifier", true),
                2 => set_shown(s, "tab_semifinal", true),
                3 => set_shown(s, "tab_final", true),
                _ => {}
            }
            set_shown(s, "title", false);
        } else {
            set_key(s, "title", if info.mode == 2 { "kT_CMNStateMultiPlay" } else { "kT_CMNStateQuickPlay" });
        }
        let objective = match info.heat {
            1 => "kT_CMNRaceTop3SemiFinal",
            2 => "kT_OVRRaceObjectives20",
            _ => "kT_OVRRaceObjectives15",
        };
        set_key(s, "objTextLine1", objective);
        // The riders by slot (the riders' manager's count, `+0x78`).
        for i in 0..6 {
            let line = format!("rider{}", i + 1);
            match info.names.get(i) {
                Some(n) => set_raw(s, &line, n),
                None => set_drawn(s, &line, false),
            }
        }
        set_raw(s, "topTime", &time_text(self.records.value(info.event_id, info.event_type, 0)));
        self.fe_sounds.push(14);
        // `pa_line_20c0` (`0x1FBBE8`).
        self.pa_intro += 1;
    }

    /// Before a Multiplayer trick event (`ov_mpfspre_setup` `0x1FC8C0`):
    /// `50multifs_pre` and `OV_darkblue`, each from its thread 0; the HUD
    /// hidden; `title1` `kT_CMNStateMultiPlay`; `title2` the event's name
    /// and its kind's word ("%s - %s": slope style, big air, pipe, race;
    /// none for the others) or "%s - Jam" (kind 6); `name` the first
    /// player's name, `vs` `kT_OVRCMNVs` of the second's (in Multiplayer
    /// `newplayer_display_name`, else the riders' first names); kinds 1–3
    /// show `obj2` and `bullet2` with `kT_OVRCMNCollPointAndMulti` (1) or
    /// `kT_OVRCMNCollPointIcons`, else hide them; `screendata1` hidden for
    /// big air and pipe, it and `screendata` for a race and a Jam; `obj1`
    /// `kT_HELPFirstToBottom` (type 4) or `kT_OVRCMNBeatOppMaxTrick`; the
    /// record: a time (types 0, 4: `kT_OVRCMNRecordTime`) or a score
    /// (`kT_OVRCMNRecordScore`, "%d"), the run statistics' first.
    fn mp_fs_pre_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "50multifs_pre", true) {
            return;
        }
        load(ctx, s, "OV_darkblue", false);
        self.hide += 1;
        let info = self.info.clone();
        set_key(s, "title1", "kT_CMNStateMultiPlay");
        let word = match info.kind {
            1 => Some("kT_cmnSlopeCaps"),
            2 => Some("kT_cmnBigAirCaps"),
            3 => Some("kT_cmnPipeCaps"),
            5 => Some("kT_cmnRaceCaps"),
            _ => None,
        }
        .and_then(|k| ctx.strings.get(name_hash(k)))
        .unwrap_or("");
        let title = if info.kind == 6 { format!("{} - Jam", info.event) } else { format!("{} - {word}", info.event) };
        set_raw(s, "title2", &title);
        let name = |k: usize| if info.mode == 2 { info.slot_name(ctx.strings, k) } else { info.name(if k == 0 { info.player } else { usize::from(info.player == 0) }).to_string() };
        set_raw(s, "name", &name(0));
        if (1..=3).contains(&info.kind) {
            set_shown(s, "obj2", true);
            set_shown(s, "bullet2", true);
            set_key(s, "obj2", if info.kind == 1 { "kT_OVRCMNCollPointAndMulti" } else { "kT_OVRCMNCollPointIcons" });
        } else {
            set_shown(s, "obj2", false);
            set_shown(s, "bullet2", false);
        }
        let vs = ctx.strings.get(name_hash("kT_OVRCMNVs")).unwrap_or("%s");
        set_raw(s, "vs", &crate::eventselect::printf(vs, &[name(1)]));
        match info.kind {
            2 | 3 => set_shown(s, "screendata1", false),
            5 | 6 => {
                set_shown(s, "screendata", false);
                set_shown(s, "screendata1", false);
            }
            _ => {}
        }
        set_key(s, "obj1", if info.event_type == 4 { "kT_HELPFirstToBottom" } else { "kT_OVRCMNBeatOppMaxTrick" });
        let record = self.records.value(info.event_id, info.event_type, 0);
        if matches!(info.event_type, 0 | 4) {
            set_key(s, "topScoreLabel", "kT_OVRCMNRecordTime");
            set_raw(s, "topScore", &time_text(record));
        } else {
            set_key(s, "topScoreLabel", "kT_OVRCMNRecordScore");
            set_raw(s, "topScore", &record.to_string());
        }
    }

    /// The challenge's screen's transition in (`0x1FD368`), by the type: `title2`
    /// the event's name with `%s - %s` and `kT_cmnRaceCaps` (4), `%s - Jam`
    /// (5) or the peak challenge's name (6–11, `peak_challenge_name`);
    /// `title1` `kT_TITLERivalChallenge`; `name` wrapped, the rival's first
    /// name in `kT_OVRCMNChallengeBy` (4, 5), `kT_HELPChalPeakRace` (6–8)
    /// or `kT_HELPChalPeakJam`; then `obj1` and `obj2`: the rival time
    /// challenge `kT_HELPFirstToBottom` and `kT_HELPBeatChallengePeakRace`,
    /// the rival points one `kT_HELPGetToBottomPoints` and
    /// `kT_HELPBeatChallPeakJam`, `obj2` and `bullet2` hidden in Quick Play
    /// or when the back country's peak challenge is already open
    /// (`career_peak_challenge_locked` false for the event's: 14 → 6 or 9,
    /// 15 → 7 or 10, 16 → 8 or 11), and `timescoretobeat` hidden; a time
    /// challenge `timescoretobeat` "%s %s" of `kT_OVRCMNTimeToBeatColon`
    /// and the limit (`+0x78` ticks × 1/60 to whole seconds, `ov_time_text`),
    /// `obj1` `kT_HELPRaceToBottom`, `obj2` `kT_HELPBeatPostedTime` on peak 3
    /// or while the next peak's pass is still to give (types 6, 7:
    /// `player_peak_pass_pending` of peak 2 or 3 false), else
    /// `kT_HELPBeatPostedTimePass`; a points challenge "%s %d" of
    /// `kT_OVRCMNScoreToBeatColon` and the target (`+0x7C`),
    /// `kT_HELPMakeWayDnSlope`, and `kT_HELPBeatPostedScore` or
    /// `…ScorePass` the same way. PAL 2.00's (`0x1FD3E8` there,
    /// `docs/releases.md`) gives peaks 2 and 3 (types 10, 11)
    /// `kT_HELPMakeWayDnMtn` instead.
    fn rival_pre_texts(&mut self, ctx: &Ctx, s: &mut State) {
        if s.screens.is_empty() {
            return;
        }
        let info = self.info.clone();
        let get = |k: &str| ctx.strings.get(name_hash(k)).unwrap_or("").to_string();
        let ty = info.event_type;
        match ty {
            4 => set_raw(s, "title2", &format!("{} - {}", info.event, get("kT_cmnRaceCaps"))),
            5 => set_raw(s, "title2", &format!("{} - Jam", info.event)),
            6..=11 => {
                set_key(s, "title2", PEAK_CHALLENGE_NAMES[usize::from(ty - 6)]);
            }
            _ => {}
        }
        set_key(s, "title1", "kT_TITLERivalChallenge");
        let help = match ty {
            4 | 5 => "kT_OVRCMNChallengeBy",
            6..=8 => "kT_HELPChalPeakRace",
            _ => "kT_HELPChalPeakJam",
        };
        let name = crate::eventselect::printf(&get(help), std::slice::from_ref(&info.rival));
        {
            let screen = &mut s.screens[s.main];
            if let Some(k) = screen.find_name("name") {
                screen.set_text_wrapped(ctx, k, &name);
            }
        }
        let flags = self.career.flags;
        let locked = |t: u8| flags >> (14 + u32::from(t - 6)) & 1 != 0;
        let pass_pending = |peak: u32| flags >> (11 + peak) & 1 != 0;
        let rival_kept = |base: u8| info.mode != 1 && !matches!(info.event_id, 14..=16 if !locked(base + (info.event_id - 14) as u8));
        let wrap = |s: &mut State, n: &str, t: &str| {
            let screen = &mut s.screens[s.main];
            if let Some(k) = screen.find_name(n) {
                screen.set_text_wrapped(ctx, k, t);
            }
        };
        match ty {
            4 | 5 => {
                let (o1, o2, base) = if ty == 4 { ("kT_HELPFirstToBottom", "kT_HELPBeatChallengePeakRace", 6) } else { ("kT_HELPGetToBottomPoints", "kT_HELPBeatChallPeakJam", 9) };
                set_key(s, "obj1", o1);
                set_key(s, "obj2", o2);
                if !rival_kept(base) {
                    set_shown(s, "obj2", false);
                    set_shown(s, "bullet2", false);
                }
                set_shown(s, "timescoretobeat", false);
            }
            6..=8 => {
                let secs = (info.limit as u32 as f32 * TICK_SECONDS) as i32;
                wrap(s, "timescoretobeat", &format!("{} {}", get("kT_OVRCMNTimeToBeatColon"), time_text(secs)));
                set_key(s, "obj1", "kT_HELPRaceToBottom");
                let plain = ty == 8 || (ty == 7 && !pass_pending(2)) || (ty == 6 && !pass_pending(1));
                set_key(s, "obj2", if plain { "kT_HELPBeatPostedTime" } else { "kT_HELPBeatPostedTimePass" });
            }
            9..=11 => {
                wrap(s, "timescoretobeat", &format!("{} {}", get("kT_OVRCMNScoreToBeatColon"), info.target));
                let v2 = ssx3_formats::release::current() == ssx3_formats::release::Release::PalV2;
                set_key(s, "obj1", if v2 && ty != 9 { "kT_HELPMakeWayDnMtn" } else { "kT_HELPMakeWayDnSlope" });
                let plain = ty == 11 || (ty == 10 && !pass_pending(2)) || (ty == 9 && !pass_pending(1));
                set_key(s, "obj2", if plain { "kT_HELPBeatPostedScore" } else { "kT_HELPBeatPostedScorePass" });
            }
            _ => {}
        }
    }

    /// Before a trick event (`0x1FBD68`): `41freestyle_pre` and the dark
    /// blue panel, each from its thread 0; one option; the event and its
    /// kind's word; the objectives by mode and heat; the heat's tab (World
    /// Circuit) or the mode's title; the column heads; the first three
    /// riders of the order other than the player, with their runs; the
    /// player's line; the event's record score.
    fn pre_trick_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "41freestyle_pre", true) {
            return;
        }
        load(ctx, s, "OV_darkblue", false);
        self.one_option(s);
        let info = self.info.clone();
        let caps = match info.kind {
            1 => Some("kT_cmnSlopeCaps"),
            2 => Some("kT_cmnBigAirCaps"),
            3 => Some("kT_cmnPipeCaps"),
            _ => None,
        }
        .and_then(|k| ctx.strings.get(name_hash(k)))
        .unwrap_or("");
        set_raw(s, "track_event", &format!("{} - {caps}", info.event));
        // A heat's run for a slot (the handler's `+0x4C`, `0x239BB8`): 0
        // before that heat.
        let run = |slot: usize, r: usize| if info.heat < r as i32 { 0 } else { info.runs[r].get(slot).copied().unwrap_or(0) };
        let player = info.player;
        if info.mode == 0 {
            match info.heat {
                1 => {
                    set_key(s, "objText1", "kT_FSOBJ2HeatsQF");
                    set_key(s, "objText2", "kT_FSOBJHeatsGrandTtl");
                }
                2 => {
                    // The points still wanted for third place over both runs
                    // (`0x536110`, the order's third).
                    let third = info.order.get(2).copied().unwrap_or(0);
                    let wanted = run(third, 0) + run(third, 1) - run(player, 0);
                    if wanted < 1 {
                        set_key(s, "objText1", "kT_CMNHELPEarnedEnoughPoints");
                    } else {
                        let f = ctx.strings.get(name_hash("kT_FSOBJEarnXpts")).unwrap_or("%d");
                        set_raw(s, "objText1", &f.replacen("%d", &wanted.to_string(), 1));
                    }
                    set_drawn(s, "objText2", false);
                    set_shown(s, "bullet1", false);
                }
                _ => {
                    set_key(s, "objText1", "kT_FSOBJFinalSolo");
                    set_key(s, "objText2", "kT_OVRCMNPlaceTop3Medal");
                }
            }
        } else {
            set_key(s, "objText1", "kT_OVRCMNPlaceTop3Medal");
            if info.mode == 2 {
                set_drawn(s, "objText2", false);
            } else {
                set_key(s, "objText2", if info.kind == 1 { "kT_OVRCMNCollPointAndMulti" } else { "kT_OVRCMNCollPointIcons" });
            }
        }
        for tab in ["heat1_tab", "heat2_tab", "finalheat_tab"] {
            set_shown(s, tab, false);
        }
        if info.mode != 0 {
            set_key(s, "title", if info.mode == 2 { "kT_CMNStateMultiPlay" } else { "kT_CMNStateQuickPlay" });
        } else {
            match info.heat {
                2 => set_shown(s, "heat2_tab", true),
                0 | 1 => set_shown(s, "heat1_tab", true),
                3 => set_shown(s, "finalheat_tab", true),
                _ => {}
            }
            set_shown(s, "title", false);
        }
        let second_run = info.mode == 0 && info.heat == 2;
        set_key(s, "heat1", if info.mode == 0 && info.heat < 3 { "kT_OVRCMNHeat1" } else { "kT_OVRCMNScoreColon" });
        if info.mode != 0 || info.heat == 1 || info.heat == 3 {
            set_shown(s, "column_secondrun", false);
            set_shown(s, "column_total", false);
        }
        // The order's first three but the player (passed over once).
        let mut j = 0;
        for i in 1..4 {
            let mut slot = info.order.get(j).copied().unwrap_or(j);
            if slot == player {
                j += 1;
                slot = info.order.get(j).copied().unwrap_or(j);
            }
            set_raw(s, &format!("rider_{i}"), info.name(slot));
            set_raw(s, &format!("run_1.{i}"), &run(slot, if info.heat == 3 { 2 } else { 0 }).to_string());
            if second_run {
                set_raw(s, &format!("run_2.{i}"), &run(slot, 1).to_string());
                set_raw(s, &format!("total_{i}"), &(run(slot, 0) + run(slot, 1)).to_string());
            } else {
                set_raw(s, &format!("run_2.{i}"), "- - -");
            }
            j += 1;
        }
        set_raw(s, "p0rider", info.name(player));
        set_raw(s, "p0run1", &if second_run { run(player, 0).to_string() } else { "- - -".to_string() });
        if info.mode != 2 {
            set_drawn(s, "p1rider", false);
            set_shown(s, "p1dashes", false);
        }
        set_raw(s, "topScore", &self.records.value(info.event_id, info.event_type, 0).to_string());
    }

    /// The trick events' finish (13, `0x1E8248`): as the race's, but the
    /// heat's run line shown (not in a points challenge), the medals in the
    /// final heat or the rival challenges (platinum in the rival time one
    /// too), the place's mark (`place6` past sixth), the points total
    /// (`kT_OVRCMNPointstotal` of the result), and the panel and 3D view
    /// hidden in Multiplayer, when the player didn't finish, in the points
    /// challenges and in World Circuit's first heat with the final next.
    fn trick_finish_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "finishov", true) {
            return;
        }
        self.hide += 1;
        if let Kind::Finish(f) = &mut s.kind {
            f.timer = 0.0;
        }
        let screen = &mut s.screens[s.main];
        if let Some(m) = screen.find_name("Menu0000")
            && let ui::Data::Menu(menu) = &mut screen.elements[m].data
        {
            menu.flags |= 8;
        }
        let info = self.info.clone();
        for run in ["firstrun", "secondrun", "thirdrun", "finalrun"] {
            set_shown(s, run, false);
        }
        if info.kind != 6 {
            match info.heat {
                2 => set_shown(s, "secondrun", true),
                0 | 1 => set_shown(s, "firstrun", true),
                3 => set_shown(s, "finalrun", true),
                _ => {}
            }
        }
        let place = info.player_place();
        self.platinum = info.medal == Some(0) && (info.heat == 3 || info.event_type == 4 || info.event_type == 5);
        set_shown(s, "platinum", self.platinum);
        for (m, name) in [(1u8, "gold"), (2, "silver"), (3, "bronze")] {
            set_shown(s, name, info.medal == Some(m) && (info.heat == 3 || info.event_type == 5));
        }
        for i in 1..7 {
            set_drawn(s, &format!("place{i}"), i == place + 1);
        }
        if place > 5 {
            set_shown(s, "place6", true);
        }
        let total = ctx.strings.get(name_hash("kT_OVRCMNPointstotal")).unwrap_or("%d");
        let result = info.times.get(info.player).copied().unwrap_or(0);
        set_raw(s, "pointstotal", &total.replacen("%d", &result.to_string(), 1));
        set_drawn(s, "new_record", self.records.new_record());
        if info.mode == 2 || info.player_out || (9..=11).contains(&info.event_type) || (info.heat == 1 && info.next_heat == 3) {
            set_shown(s, "screendata", false);
            set_shown(s, "3D Ov", false);
        }
        // `fe_sound(14)` whatever the panel, unlike 12's.
        self.fe_sounds.push(14);
    }

    /// The finish (`ov_finish_setup`, `0x1E7BF8`): `finishov` from its thread
    /// 0, the HUD hidden, its clock at 0, its menu silent; the trick events'
    /// run lines hidden; the player's time; only the player's place shown;
    /// the event's medal (only in the final heat or a rival time
    /// challenge); the new record's line; the panel and the 3D view hidden
    /// in Multiplayer, when the player didn't finish, and in the time
    /// challenges.
    fn finish_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if !load(ctx, s, "finishov", true) {
            return;
        }
        self.hide += 1;
        if let Kind::Finish(f) = &mut s.kind {
            f.timer = 0.0;
        }
        let screen = &mut s.screens[s.main];
        if let Some(m) = screen.find_name("Menu0000")
            && let ui::Data::Menu(menu) = &mut screen.elements[m].data
        {
            menu.flags |= 8;
        }
        for run in ["firstrun", "secondrun", "thirdrun", "finalrun"] {
            set_shown(s, run, false);
        }
        let info = self.info.clone();
        set_raw(s, "pointstotal", &time_text(info.seconds(info.player)));
        for i in 1..7 {
            set_drawn(s, &format!("place{i}"), i == info.player_place() + 1);
        }
        let medal = |m: u8| info.medal == Some(m) && (info.heat == 3 || info.event_type == 4);
        self.platinum = medal(0);
        for (m, name) in ["platinum", "gold", "silver", "bronze"].into_iter().enumerate() {
            set_shown(s, name, medal(m as u8));
        }
        set_drawn(s, "new_record", self.records.new_record());
        if info.mode == 2 || info.player_out || (6..=8).contains(&info.event_type) {
            set_shown(s, "screendata", false);
            set_shown(s, "3D Ov", false);
        } else {
            self.fe_sounds.push(14);
        }
        let _ = ctx;
    }

    /// The standings' lines (their transition in, `0x1E6760`, once): the
    /// event and its kind, the title by mode (and heat), the column's word,
    /// each place's rider and time (the player's "DNF" when it didn't
    /// finish), the help line and the options by the player's place, the
    /// medal by it in the final heat. Multiplayer's two-player lines aren't
    /// here (the port has no Multiplayer).
    fn standings_fill(&mut self, ctx: &Ctx, s: &mut State) {
        let info = self.info.clone();
        let (kind, mode, heat, place) = (info.kind, info.mode, info.heat, info.player_place());
        let challenge = (5..=6).contains(&kind);
        // A challenge's (or Multiplayer's trick event's) panel lower down.
        if (kind != 0 && mode == 2) || challenge {
            set_shown(s, "screenData", true);
            let screen = &mut s.screens[s.main];
            if let Some(k) = screen.find_name("screenData") {
                screen.elements[k].pos[1] = 200.0;
            }
        }
        let caps = match kind {
            0 | 5 => Some("kT_cmnRaceCaps"),
            1 => Some("kT_cmnSlopeCaps"),
            2 => Some("kT_cmnBigAirCaps"),
            3 => Some("kT_cmnPipeCaps"),
            _ => None,
        }
        .and_then(|k| ctx.strings.get(name_hash(k)))
        .unwrap_or("");
        let event = if kind == 6 { format!("{} - Jam", info.event) } else { format!("{} - {caps}", info.event) };
        set_raw(s, "track_event", &event);
        let title = match (mode, kind) {
            (2, _) => Some("kT_OVRCMNMultiPlayResults"),
            (1, _) => Some("kT_OVRCMNQuickPlayResults"),
            (_, 0) => match heat {
                1 => Some("kT_OVRQualifierResults"),
                2 => Some("kT_OVRSemiFinalResults"),
                3 => Some("kT_OVRFinalResults"),
                _ => None,
            },
            _ if challenge => Some("kT_TITLERivalChallenge"),
            _ => Some("kT_OVRFinalResults"),
        };
        if let Some(t) = title {
            set_key(s, "title", t);
        }
        set_key(s, "finalScoreTime", if kind == 0 || kind == 5 { "kT_OVRCMNTime" } else { "kT_OVRCMNScore" });
        let rows = if challenge {
            2
        } else if kind == 0 {
            info.names.len()
        } else if mode == 2 {
            2
        } else {
            6
        };
        let mut dnf_shown = false;
        for i in 0..6 {
            let n = i + 1;
            if i >= rows {
                for line in [format!("rider{n}"), format!("timePoints{n}"), format!("rank{n}")] {
                    set_shown(s, &line, false);
                }
                continue;
            }
            let slot = info.order.get(i).copied().unwrap_or(i);
            // Only the player's line tells its DNF.
            let dnf = i == place && info.dnf.get(info.player).copied().unwrap_or(false);
            set_raw(s, &format!("rider{n}"), info.name(slot));
            let value = if dnf {
                dnf_shown = true;
                "DNF".to_string()
            } else if kind == 0 || kind == 5 {
                time_text(info.seconds(slot))
            } else {
                info.times.get(slot).copied().unwrap_or(0).to_string()
            };
            set_raw(s, &format!("timePoints{n}"), &value);
        }
        let mut options = STANDINGS_OPTIONS;
        let help = if challenge {
            if place == 0 { "kT_HELPCongratWonChal" } else { "kT_OVRHELPSorryLose" }
        } else if kind == 0 && heat < 3 {
            if place < 3 {
                options[0] = 1;
                if heat == 1 { "kT_OVRCongratGoToSemi" } else { "kT_OVRRaceObjectives7" }
            } else if heat == 1 {
                "kT_OVRCMNSorryGetThirdSemi"
            } else {
                "kT_OVRCMNSorryGetThird"
            }
        } else if self.platinum {
            "kT_OVRCongratulationsPlatinum"
        } else {
            match place {
                0 => "kT_OVRCongratulationsGold",
                1 => "kT_OVRCongratulationsSilver",
                2 => "kT_OVRCongratulationsBronze",
                _ => "kT_OVRHELPSorryLose",
            }
        };
        set_key(s, "helptext", help);
        if mode == 1 {
            options[0] = 3;
        }
        if dnf_shown && mode != 2 && mode != 1 {
            options[0] = 2;
        }
        // The medal by the player's place, in the final heat and the rival
        // challenges; platinum's picture on gold's in World Circuit.
        for m in ["gold", "silver", "bronze"] {
            set_shown(s, m, false);
        }
        let shown = !(mode != 2 && challenge && place != 0);
        if (heat == 3 || challenge) && shown {
            match place {
                0 => set_shown(s, "gold", true),
                1 => set_shown(s, "silver", true),
                2 => set_shown(s, "bronze", true),
                _ => {}
            }
            if mode == 0 && self.platinum {
                let screen = &mut s.screens[s.main];
                if let Some(k) = screen.find_name("gold")
                    && let ui::Data::Icon(icon) = &mut screen.elements[k].data
                {
                    icon.texture = ctx.lui.texture("platinum").copied();
                }
            }
        }
        // The options (offline): each item its label and option.
        let screen = &mut s.screens[s.main];
        for (i, &o) in options.iter().enumerate() {
            if let Some(k) = screen.find_name(&format!("overlayOpt{i}")) {
                screen.set_text_key(k, name_hash(RESULT_LABELS[o as usize]));
                screen.elements[k].value = o;
                // The `online` mod's seam: the first item alone.
                if i > 0 && self.one_item_standings {
                    screen.elements[k].set(flag::VISIBLE, false);
                    screen.elements[k].set(flag::SKIP, true);
                }
            }
        }
    }

    /// The top times (`ov_toptimes_setup`, `0x1F79A0`): its item not yet
    /// chosen; `61toptimes` and the dark blue panel, each from its thread 0
    /// (as its objects are made, `0x1F7EB0`: `continue` labelled Continue,
    /// or Return when the standings' Records opened it, gpâˆ’0x9F0 set, its
    /// value 0, and `saverecords` 1); the HUD hidden; the event and its
    /// kind's word; the time or the points column, heading and help line by
    /// the kind; the platforms' button icons shown (`ngca`, `xba`, `ps2x`;
    /// the screen has only the last); no help line from the standings; and
    /// each of the event's five records: its name, its character's first
    /// name and its value (a time, or "%d"). `fe_sound(14)` last.
    fn top_times_setup(&mut self, ctx: &Ctx, s: &mut State) {
        if let Kind::TopTimes(t) = &mut s.kind {
            t.chosen = false;
        }
        if !load(ctx, s, "61toptimes", true) {
            return;
        }
        {
            let screen = &mut s.screens[s.main];
            if let Some(k) = screen.find_name("continue") {
                screen.set_text_key(k, name_hash(if self.choice == 0 { "kT_CMNContinue" } else { "kT_OVRCMNReturn" }));
                screen.elements[k].value = 0;
            }
            if let Some(k) = screen.find_name("saverecords") {
                screen.elements[k].value = 1;
            }
        }
        load(ctx, s, "OV_darkblue", false);
        self.hide += 1;
        let info = self.info.clone();
        let (event, ty, kind) = (info.event_id, info.event_type, info.kind);
        let title = match ty {
            5 => format!("{} - Jam", info.event),
            // A peak challenge's name (`0x1FD1D8`, not read: the port has
            // no challenges).
            6..=11 => info.event.clone(),
            _ => {
                let word = match kind {
                    0 | 5 => Some("kT_cmnRaceCaps"),
                    1 => Some("kT_cmnSlopeCaps"),
                    2 => Some("kT_cmnBigAirCaps"),
                    3 => Some("kT_cmnPipeCaps"),
                    _ => None,
                };
                format!("{} - {}", info.event, word.and_then(|k| ctx.strings.get(name_hash(k))).unwrap_or(""))
            }
        };
        set_raw(s, "track_xxx", &title);
        let times = kind == 0 || kind == 5;
        for (name, on) in [("time", times), ("points", !times), ("top5record", times), ("top5scores", !times), ("helptext01", times), ("helptext02", !times)] {
            set_shown(s, name, on);
        }
        for name in ["ngca", "xba", "ps2x"] {
            set_shown(s, name, true);
        }
        if self.choice != 0 {
            set_shown(s, "helptext01", false);
            set_shown(s, "helptext02", false);
        }
        for i in 0..5 {
            let n = i + 1;
            set_raw(s, &format!("name0{n}"), self.records.name(event, ty, i));
            let character = self.records.character(event, ty, i).and_then(|c| info.characters.get(c as usize)).map_or("", String::as_str);
            set_raw(s, &format!("with0{n}"), character);
            let value = self.records.value(event, ty, i);
            set_raw(s, &format!("time0{n}"), &if times { time_text(value) } else { value.to_string() });
        }
        self.fe_sounds.push(14);
    }

    /// The overlays' draw (`uistack_draw`, `0x39E730`): the stack's drawn
    /// states from the newest (the list's first, where a push goes:
    /// [`crate::frontend::Frontend::draw`]), then the residents; within a
    /// layer the renderer keeps that order.
    pub fn draw(&mut self, ctx: &Ctx, out: &mut ui::Output) {
        for s in self.stack.iter_mut().chain(&mut self.residents) {
            if s.drawn || matches!(s.kind, Kind::Pda) {
                for screen in &mut s.screens {
                    screen.draw(ctx, out);
                }
            }
        }
    }
}

/// `ui_screen_load` of a screen for the state, its thread 0 played as the
/// main thread; `main` makes it the state's `+0x40`. False when the `.LUI`
/// hasn't it.
fn load(ctx: &Ctx, s: &mut State, name: &str, main: bool) -> bool {
    let Some(data) = ctx.lui.screen(name) else { return false };
    let mut screen = Screen::new(ctx, &data);
    screen.play(0, false);
    if main {
        s.main = s.screens.len();
    }
    s.screens.push(screen);
    true
}

/// The state's `+0x40` screen while another is the one being worked on
/// (`k`).
fn main_unless(screens: &mut [Screen], main: usize, k: usize) -> Option<&mut Screen> {
    if main == k { None } else { screens.get_mut(main) }
}

/// `uistate_hide_object` (`0x39E408`) and `0x39E498`: an object by name
/// hidden or shown (its drawn bit) on each of the state's screens.
fn set_shown(s: &mut State, name: &str, on: bool) {
    let h = name_hash(name);
    for screen in &mut s.screens {
        if let Some(k) = screen.find(h) {
            screen.elements[k].set(flag::VISIBLE, on);
        }
    }
}

/// The replay camera's label on `camera` (`0x20E6F8`).
fn replay_camera(s: &mut State, camera: usize) {
    let Some(screen) = s.screens.get_mut(s.main) else { return };
    if let Some(k) = screen.find_name("camera") {
        screen.set_text_raw(k, &replay_camera_label(camera));
    }
}

/// An object of the `+0x40` screen drawn or not (its `+0x4C`).
fn set_drawn(s: &mut State, name: &str, on: bool) {
    let screen = &mut s.screens[s.main];
    if let Some(k) = screen.find_name(name) {
        screen.elements[k].set(flag::VISIBLE, on);
    }
}

/// A text of the `+0x40` screen set to a string (`ui_text_set_raw`,
/// `0x3A09E0` for a wide one).
fn set_raw(s: &mut State, name: &str, text: &str) {
    let screen = &mut s.screens[s.main];
    if let Some(k) = screen.find_name(name) {
        screen.set_text_raw(k, text);
    }
}

/// A text of the `+0x40` screen set to a key (`ui_text_set_id`).
fn set_key(s: &mut State, name: &str, key: &str) {
    let screen = &mut s.screens[s.main];
    if let Some(k) = screen.find_name(name) {
        screen.set_text_key(k, name_hash(key));
    }
}

/// An owner that hears nothing: a menu not active yet only keeps its
/// selection.
struct Quiet;

/// A memory card dialog's description (`fe_confirmpopup_describe`
/// `0x1D9AC8`): its message, and Yes and No, one relabelled Continue, or
/// none.
fn popup_desc(_ctx: &Ctx, d: &memcard::Dialog) -> crate::popup::Desc {
    let labels = match d.buttons {
        memcard::Buttons::None => Vec::new(),
        memcard::Buttons::Continue => vec!["kT_CMNContinue"],
        memcard::Buttons::YesNo => vec!["kT_CMNYes", "kT_CMNNo"],
    };
    crate::popup::Desc { message: d.message.clone(), labels }
}

impl Owner for Quiet {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

/// A group's input (`0x3982E8`): unless passed over, each child in turn
/// until one takes it; a menu's own (`0x39AB50`).
fn group_input(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, k: usize, input: &ui::Input) -> Option<u32> {
    match screen.elements[k].kind {
        ui::GROUP => {
            if screen.elements[k].is(flag::SKIP) {
                return None;
            }
            for c in screen.elements[k].children.clone() {
                if let Some(s) = group_input(ctx, screen, owner, c, input) {
                    return Some(s);
                }
            }
            None
        }
        ui::MENU => ui::menu_input(ctx, screen, owner, k, input),
        _ => None,
    }
}

/// A state answering its screens' menus.
struct StateOwner<'a> {
    o: &'a mut Overlays,
    kind: &'a mut Kind,
    /// The state's newest screen (its `+0xC0` or `+0x40`, the one its
    /// handlers find objects and threads on) when it isn't the screen
    /// asking.
    newest: Option<&'a mut Screen>,
}

impl StateOwner<'_> {
    /// A routine of the map on its screen, then the activations it asked
    /// for (with this owner, so the menus' focus events come back to the
    /// map), its sounds, and the event it chose: in mode 1 the race left
    /// for it (`race_leave(â€¦, 1)`).
    fn map_do(&mut self, ctx: &Ctx, screen: &mut Screen, f: impl FnOnce(&mut Map, &Ctx, &mut Screen, &mut eventselect::Globals) -> u32) -> u32 {
        let Kind::Map(Some(m)) = &mut *self.kind else { return 0 };
        m.textures = std::mem::take(&mut self.o.textures);
        let r = f(m, ctx, screen, &mut self.o.map);
        self.o.textures = std::mem::take(&mut m.textures);
        let acts = std::mem::take(&mut m.acts);
        self.o.sounds.append(&mut m.sounds);
        if let Some(c) = m.chosen.take()
            && self.o.map.mode == 1
        {
            self.o.requests.push(Request::NextEvent(c));
        }
        // The `online` mod's Online Map: an event chosen joins a player's
        // open invitation to it (no transport), else is the transport's and
        // entered after it; the map's popup in the room's words.
        let online = self.o.online_map.as_ref().is_some_and(|om| om.open);
        if let Some(en) = m.transport.take() {
            if online && self.o.online_map.as_mut().is_some_and(|om| om.entry_chosen(en)) {
                self.o.online_done();
            } else {
                // (The transport's flow pops the pause's game state.)
                if let Some(om) = self.o.online_map.as_mut() {
                    om.by_key = false;
                }
                self.o.requests.push(Request::Transport(en));
            }
        }
        if online && let Some(om) = self.o.online_map.as_mut() {
            if !m.popup {
                (om.worded, om.popup, om.shown) = (None, None, None);
            } else if om.popup.is_none()
                && let Some(en) = m.entry
            {
                om.worded = om.entry_question(&en);
            }
            if m.popup
                && om.worded != om.shown
                && let Some(w) = &om.worded
            {
                m.popup_text(screen, w);
                om.shown = om.worded.clone();
            }
        }
        if std::mem::take(&mut m.stay) {
            self.o.requests.push(Request::Stay);
        }
        for (k, on) in acts {
            screen.activate(ctx, self, k, on);
        }
        r
    }

    /// A routine of the session overlay on its screen, the loader lent it,
    /// then the activations it asked for.
    fn session_do(&mut self, ctx: &Ctx, screen: &mut Screen, f: impl FnOnce(&mut Session, &Ctx, &mut Screen, &session::World)) {
        let Kind::Session(Some(se)) = &mut *self.kind else { return };
        se.textures = std::mem::take(&mut self.o.textures);
        f(se, ctx, screen, &self.o.world);
        self.o.textures = std::mem::take(&mut se.textures);
        let acts = std::mem::take(&mut se.acts);
        for (k, on) in acts {
            screen.activate(ctx, self, k, on);
        }
    }
}

impl Owner for StateOwner<'_> {
    /// The message center's list asks with its screen (`0x1E45C0`: the
    /// window scrolled refills it).
    fn menu_ask(&mut self, ctx: &Ctx, screen: &mut Screen, menu: usize, n: u32, index: u8) -> u32 {
        // `fe_radio_answer` (`0x197808`): in a race Square on an owned song
        // plays it, then the song playing shown.
        if let Kind::Radio(Some(r)) = &mut *self.kind {
            let (a, song) = r.answer(ctx, screen, n, index);
            if let Some(s) = song.filter(|_| n == 8) {
                self.o.radio.playing = s;
                self.o.requests.push(Request::PlaySong(s));
                r.show_playing(ctx, screen, s);
            }
            return a;
        }
        if let Kind::RewardList(Some(r)) = &*self.kind {
            return r.answer(screen, n, index);
        }
        // A memory card dialog's confirm popup (`0x1CA1C8`).
        if let Kind::SaveCard(c) = &*self.kind
            && c.popup.is_some()
            && screen.find_name("Menu0000") == Some(menu)
        {
            return crate::popup::answer(screen, menu, n);
        }
        if let Kind::Messages(Some(c)) = &mut *self.kind
            && c.view.is_none()
        {
            let mail = std::mem::take(&mut self.o.mailbox);
            let r = c.answer(ctx, screen, &mail, n, index);
            self.o.mailbox = mail;
            return r;
        }
        self.menu_query(menu, n, index)
    }

    /// `0x1FAB38` for the options: back the thread alone; else both.
    fn list_query(&mut self, _screen: &mut Screen, _list: usize, n: u32) -> u32 {
        match self.kind {
            Kind::Options(_) if n == 4 => 0x100,
            _ => 0x101,
        }
    }

    fn element_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) {
        // The save screens: with the dialog up its button chosen
        // (`fe_popup_event` `0x1CA2E0`: the parent told 0x0F + n, its
        // `fe_memcard_answer` `0x1D8748`); else the state's events.
        if let Kind::SaveCard(c) = &mut *self.kind {
            let value = screen.elements[element].value;
            let card = self.o.card.clone();
            if c.popup.as_ref().is_some_and(|p| p.running && !p.closing) {
                if event == 5 {
                    c.state.base_mut().answer(ctx, &card, value, &mut c.outs);
                }
            } else {
                let name = self.o.info.slot_name(ctx.strings, 0);
                let outs = c.state.event(ctx, &card, value, event, &name);
                c.outs.extend(outs);
            }
            return;
        }
        // `0x208600`: every event to the map (`map_event`); when it says
        // done the state closes at once (`uistack_close_top`, phase 7).
        if let Kind::Map(_) = self.kind {
            // The `online` mod's popup about a marker: Yes asks of the mod
            // and the map is done with (every overlay closed); No and Back
            // put it away as the map's own.
            if matches!(event, 5 | 6) && self.o.online_map.as_ref().is_some_and(|om| om.open && om.popup.is_some()) {
                let yes = event == 5 && screen.elements[element].value == 0;
                self.o.sounds.push(6);
                let done = self.o.online_map.as_mut().is_some_and(|om| om.answer(yes));
                self.map_do(ctx, screen, |m, ctx, sc, g| {
                    m.popup_close(ctx, sc, g);
                    0
                });
                if done {
                    self.o.online_done();
                }
                return;
            }
            if self.map_do(ctx, screen, |m, ctx, sc, g| m.event(ctx, sc, g, element, event)) == 1 {
                self.o.ops.push(Op::CloseTopNow);
            }
            return;
        }
        // `0x1FF748`: chosen, the flow's next step after it and
        // `reward_event_start` (the log cleared).
        if let Kind::RewardList(_) = self.kind {
            if event == 5 {
                self.o.after = 1;
                self.o.reward_log = RewardLog::default();
                self.o.requests.push(Request::RewardsSeen);
            }
            return;
        }
        // `fe_audioopt_event` (`0x196718`).
        if let Kind::Audio(Some(a)) = &mut *self.kind {
            match a.event(ctx, screen, element, event) {
                AudioOut::Mode(m) => {
                    self.o.radio_mode = m;
                    self.o.requests.push(Request::RadioMode(m));
                }
                AudioOut::Close(m) => {
                    self.o.radio_mode = m;
                    self.o.requests.push(Request::RadioMode(m));
                    self.o.ops.push(Op::CloseTop);
                }
                // `fe_radio_new(…, player, may_edit)` pushed over it.
                AudioOut::Radio => self.o.ops.push(Op::Open(RADIO_STATE)),
                AudioOut::None => {}
            }
            return;
        }
        // `fe_radio_event` (`0x197538`) in a race: Back stores both masks
        // and gives the music the playlist, then closes.
        if let Kind::Radio(Some(r)) = &mut *self.kind {
            if let radio::RadioOut::Close = r.event(ctx, screen, element, event) {
                self.o.radio.owned = r.owned;
                self.o.radio.playlist = r.playlist;
                self.o.playlist = r.playlist != 0;
                self.o.requests.push(Request::Songs { character: r.character, owned: r.owned, playlist: r.playlist });
                self.o.ops.push(Op::CloseTop);
            }
            return;
        }
        // `0x1E4248` (the list) and, with the view up, `0x1E5848` (the
        // view's, its screen not the state's main one).
        if let Kind::Messages(Some(c)) = &mut *self.kind {
            let mut mail = std::mem::take(&mut self.o.mailbox);
            let before = mail.clone();
            match (c.view, self.newest.as_deref_mut()) {
                (Some(v), Some(center)) => {
                    if v.event(&mut mail, event) == ViewOut::Close {
                        c.closing = true;
                    }
                    let _ = center;
                }
                _ => match c.event(ctx, screen, &mut mail, element, event) {
                    CenterOut::View(id, number) => c.opening = Some(View { id, number }),
                    CenterOut::Close => {
                        if let Some(fr) = screen.labelled("TransitionOut") {
                            screen.play(fr, true);
                        }
                        self.o.ops.push(Op::CloseTop);
                    }
                    CenterOut::None => {}
                },
            }
            if mail != before {
                self.o.mail_changed = true;
            }
            self.o.mailbox = mail;
            return;
        }
        // `0x208C70`: Back without the popup closes the overlay at once
        // (`uistack_close_top` and its phase 7); Yes goes to the point.
        if let Kind::Session(_) = self.kind {
            let mut out = session::Outcome::None;
            self.session_do(ctx, screen, |se, ctx, sc, w| out = se.event(ctx, sc, w, element, event));
            match out {
                session::Outcome::Close => self.o.ops.push(Op::CloseTopNow),
                session::Outcome::Go(point) => {
                    self.o.mission_start = point;
                    self.o.game_states.pop();
                    self.o.after = 3;
                    self.o.requests.push(Request::Session(point));
                }
                session::Outcome::None => {}
            }
            return;
        }
        let newest = self.newest.as_deref_mut();
        match self.kind {
            Kind::Options(_) => options_event(self.o, screen, element, event),
            Kind::Pause(p) => pause_event(self.o, p, screen, newest, element, event),
            Kind::YesNo(y) => yesno_event(self.o, y, screen, newest, element, event),
            Kind::Lodge { remove_pda } => lodge_event(self.o, remove_pda, screen, element, event),
            // The replay menu's events: its input (`0x20DF80`) chooses.
            Kind::Pda | Kind::Map(_) | Kind::Session(_) | Kind::Messages(_) | Kind::Audio(_) | Kind::RewardList(_) | Kind::ReplayMenu(_) | Kind::SaveCard(_) | Kind::Radio(_) => {}
            // `0x20D360`: chosen, the flow's next step after it.
            Kind::PreRace | Kind::PreTrick | Kind::MpFsPre => {
                if event == 5 {
                    self.o.after = 1;
                }
            }
            // `0x1FDBD0`: chosen, every overlay closed (gp−0x9F4 = 3), the
            // game state's flag set (its `+0x08`), `music_session_start`
            // and the top closed.
            Kind::RivalPre => {
                if event == 5 {
                    self.o.after = 3;
                    self.o.requests.push(Request::StateDone);
                    self.o.requests.push(Request::MusicSession);
                    self.o.ops.push(Op::CloseTop);
                }
            }
            // `0x1E81A8`: chosen once it may close, every overlay closed
            // and the game's flow on.
            Kind::Finish(f) => {
                if event == 5 && f.ready {
                    self.o.ops.push(Op::CloseAll);
                    self.o.requests.push(Request::GoNext);
                }
            }
            // `0x1E7BD0` (the freestyle standings' `0x1E6688` the same):
            // chosen, the flow's next step after it, with the option.
            // A Big Challenge offered (`0x1F75E8`): Yes starts it (none
            // running: `0x30B268`, result 1) or starts it again (`0x30B420`,
            // 2), with the sound; No or back declines it (`0x30B380`, 3);
            // either way the game-state word popped and every overlay
            // closed (gp−0x9F4 = 3).
            Kind::BcStart(id) => {
                let id = *id;
                let value = screen.elements[element].value;
                let result = match (event, value) {
                    (5, 0) => Some(if self.o.mission_running { 2 } else { 1 }),
                    (5, _) | (6, _) => Some(3),
                    _ => None,
                };
                if let Some(r) = result {
                    self.o.requests.push(Request::Mission(r, id));
                    self.o.game_states.pop();
                    self.o.after = 3;
                }
            }
            // Its failure (`0x1F7848`): Yes tries again (`0x30B420`, 2, with
            // the sound), Info opens its start again (29), No or back gives
            // it up (`0x30B380`, 3; back first plays `TransitionOut`); the
            // top closed and the game-state word popped.
            Kind::BcFail(id) => {
                let id = *id;
                let value = screen.elements[element].value;
                match (event, value) {
                    (5, 2) => self.o.ops.push(Op::Open(0x1D)),
                    (5, v) | (6, v) => {
                        if event == 6
                            && let Some(f) = screen.labelled("TransitionOut")
                        {
                            screen.play(f, true);
                        }
                        let r = if event == 5 && v == 0 { 2 } else { 3 };
                        self.o.requests.push(Request::Mission(r, id));
                        self.o.ops.push(Op::CloseTop);
                        self.o.game_states.pop();
                    }
                    _ => {}
                }
            }
            // A peak challenge's results (`0x1E8EF0`) the same.
            Kind::Standings(_) | Kind::FsStandings | Kind::PeakResults => {
                if event == 5 {
                    self.o.after = 1;
                    self.o.choice = screen.elements[element].value;
                }
            }
            // `0x1F8120`: chosen, its `+0xD4` (`ov_toptimes_chosen`,
            // `0x1F8160`): once, Continue (0) the flow's next step after
            // it; Save Records (1) the save (19, `ov_open(0x13)`), which
            // the port hasn't.
            Kind::TopTimes(t) => {
                if event == 5 && !t.chosen {
                    match screen.elements[element].value {
                        0 => {
                            t.chosen = true;
                            self.o.after = 1;
                        }
                        1 => {
                            t.chosen = true;
                            self.o.ops.push(Op::Open(0x13));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn menu_query(&mut self, _menu: usize, n: u32, _index: u8) -> u32 {
        match self.kind {
            // `0x1F8950`.
            Kind::Pause(_) => match n {
                6 => 0,
                8 | 9 => 0x100,
                _ => 0x101,
            },
            // `0x1FAAC0`: chosen, the thread alone but on `save` (thread
            // and sound); the moves 8 and 9 the thread alone.
            Kind::Options(save) => match n {
                6 if *save != Some((_menu, _index)) => 0x100,
                8 | 9 => 0x100,
                _ => 0x101,
            },
            // `0x20D5B0`; the lodge's `0x1F7300` the same.
            Kind::YesNo(_) | Kind::Lodge { .. } => {
                if (8..10).contains(&n) {
                    0x100
                } else {
                    0x101
                }
            }
            // The replay menu's answers aren't read: the base's.
            Kind::Pda | Kind::ReplayMenu(_) => 0x101,
            // The memory card base's (`0x1D54A8`) and the popup's
            // (`0x1CA2E0`'s state, the same).
            Kind::SaveCard(c) => c.state.answer(n),
            Kind::Session(_) => session::answers(n),

            Kind::Messages(Some(c)) => match c.view {
                Some(v) => v.answer(n),
                None => 0x101,
            },
            Kind::Messages(None) => 0x101,
            Kind::Audio(Some(a)) => a.answer(n, _index),
            Kind::Audio(None) => 0x101,
            Kind::Radio(_) => 0x101,
            // `0x1FF790` without its screen (4 refills it, through
            // `menu_ask`).
            Kind::RewardList(r) => match n {
                2 | 3 if r.as_ref().is_some_and(|r| r.lines.len() < 10) => 0,
                4 => 1,
                7..=9 => 0,
                _ => 0x101,
            },
            // `0x208658` (`0x202780`): chosen, misc and 9 neither (the map
            // plays its own sounds); else both.
            Kind::Map(_) => {
                if matches!(n, 6 | 8 | 9) {
                    0
                } else {
                    0x101
                }
            }
            // `0x20D350`, `0x1E7BC0`, `0x1F8110`: chosen, the item's thread
            // and sound.
            // (The freestyle standings' `0x1E6678` the same.)
            // (A peak challenge's results', `0x1E8EE0`, the same.)
            Kind::PreRace | Kind::PreTrick | Kind::MpFsPre | Kind::RivalPre | Kind::Standings(_) | Kind::FsStandings | Kind::TopTimes(_) | Kind::PeakResults | Kind::BcStart(_) | Kind::BcFail(_) => {
                if n == 6 {
                    0x101
                } else {
                    0
                }
            }
            // `0x1E81F8`: the same once it may close.
            Kind::Finish(f) => {
                if n == 6 && f.ready {
                    0x101
                } else {
                    0
                }
            }
        }
    }
}

/// The options overlay's "before drawing" (`+0x74`, `0x1FA148`, each
/// frame): outside Multiplayer (or online) the second player's camera row
/// (`2`) passed over and its `camera 2 select` and `2lb` greyed out
/// (`fe_item_grey_out`); outside free ride (the kind byte not 4) `save`
/// greyed out.
fn options_before_draw(info: &RaceInfo, screen: &mut Screen) {
    let grey = |screen: &mut Screen, name: &str| {
        if let Some(k) = screen.find_name(name) {
            let e = &mut screen.elements[k];
            e.set(flag::SKIP, true);
            if e.argb[0] > 0.5 {
                e.argb[0] = 0.5;
            }
        }
    };
    if info.mode != 2 {
        if let Some(k) = screen.find_name("2") {
            screen.elements[k].set(flag::SKIP, true);
        }
        grey(screen, "camera 2 select");
        grey(screen, "2lb");
    }
    if info.kind != 4 {
        grey(screen, "save");
    }
}

/// `ov_options_event` (`0x1FA280`): back closes the overlay (the pause
/// menu then set up again); `save` chosen pushes the profile save
/// (`memcard_save_state_new` with 0x2A, [`memcard::ProfileSave`]); a
/// control's change (9)
/// writes the options word (the HUD from `0lb`'s selected index, the
/// sliders' values, the DJ and arcade switches), or a camera
/// (`cam_ctrl_choose` on the player's chase controller); then the Options
/// interface's `+0xC` (not read).
fn options_event(o: &mut Overlays, screen: &mut Screen, element: usize, event: u32) {
    let hash = screen.elements[element].hash;
    match event {
        6 => o.ops.push(Op::CloseTop),
        5 if hash == name_hash("save") => o.ops.push(Op::Open(PROFILE_SAVE)),
        9 => {
            let w = &mut o.options;
            let named = |n: &str| hash == name_hash(n);
            if named("0lb") {
                let i = match &screen.elements[element].data {
                    ui::Data::ListBox(l) => u32::from(l.selected),
                    _ => 0,
                };
                *w = (*w & 0x3FFF_FFFF) | (i << 30);
            } else if named("1lb") || named("2lb") {
                let player = usize::from(named("2lb"));
                let id = screen.list_value(element) as u32;
                o.cameras[player] = id;
                o.requests.push(Request::Camera(player, id));
            } else if let Some(shift) = [("4sl", 0), ("5sl", 8), ("6sl", 4)].iter().find(|(n, _)| named(n)).map(|&(_, s)| s) {
                let v = screen.slider_value(element) as u32 & 0xF;
                *w = (*w & !(0xF << shift)) | (v << shift);
            } else if named("7lb") || named("8lb") {
                let bit = if named("7lb") { 17 } else { 16 };
                let on = screen.list_value(element) != 0;
                *w = (*w & !(1 << bit)) | (u32::from(on) << bit);
            }
        }
        _ => {}
    }
}

/// `ov_pause_event` (`0x1F8990`): the element's colour on its own screen;
/// the objects and threads it finds on the state's newest screen.
fn pause_event(o: &mut Overlays, p: &mut Pause, screen: &mut Screen, newest: Option<&mut Screen>, element: usize, event: u32) {
    let id = (screen.elements[element].value as usize).min(14);
    let allowed = p.allowed.get(id).copied().unwrap_or(id == crate::online_map::OPTION as usize && !o.return_only);
    match event {
        // Focus: the selected colour, the icon's highlight thread
        // (`0x1F8E40`: "%s_S" alongside, once), the help line.
        1 => {
            if !p.leaving {
                screen.elements[element].argb = if allowed { SELECTED } else { SELECTED_OFF };
            }
            let top = newest.unwrap_or(screen);
            if !p.leaving
                && p.highlight.is_none()
                && let Some(fr) = top.labelled(&format!("{}_S", ICONS[id]))
            {
                p.highlight = Some(top.play_id(fr, true));
            }
            if let Some(k) = top.find_name("help0") {
                if id == crate::online_map::OPTION as usize {
                    top.set_text_raw(k, HELP[id]);
                } else {
                    top.set_text_key(k, name_hash(HELP[id]));
                }
            }
        }
        // Focus lost: the plain colour, the highlight thread sent to "%s_R".
        2 => {
            if p.leaving {
                return;
            }
            screen.elements[element].argb = if allowed { NORMAL } else { NORMAL_OFF };
            let top = newest.unwrap_or(screen);
            if let Some(fr) = top.labelled(&format!("{}_R", ICONS[id]))
                && let Some(t) = p.highlight.take().and_then(|t| top.thread_mut(t))
            {
                t.frame = fr;
                t.last = 0xFFFF;
            }
        }
        // Chosen: refused (sound 4) when not allowed; else accepted (6),
        // the menu's selection remembered, `trans_out` played, and the
        // option's action.
        5 => {
            if !allowed {
                o.sounds.push(4);
                return;
            }
            o.sounds.push(6);
            let top = newest.unwrap_or(screen);
            if let Some(m) = top.find_name("Menu")
                && let ui::Data::Menu(menu) = &top.elements[m].data
            {
                o.remembered = menu.selected;
            }
            if let Some(fr) = top.labelled("trans_out") {
                top.play(fr, true);
            }
            p.leaving = true;
            match id {
                // Return: the PDA gone, the menu closed, the game resumed.
                1 => {
                    o.residents.clear();
                    o.ops.push(Op::CloseTop);
                    o.game_states.pop();
                }
                2 => {
                    o.from_pause = true;
                    o.ops.push(Op::Open(0x17));
                }
                5 | 13 => o.ops.push(Op::Open(0x18)),
                // Give Up: its dialog (28).
                6 => o.ops.push(Op::Open(0x1C)),
                // Transport: the map in mode 2 (gpâˆ’0xB5C) over the menu.
                11 => {
                    o.map.mode = 2;
                    o.ops.push(Op::Open(0x21));
                }
                // The `online` mod's Online Map: the transport's map, as
                // the room's (`crate::online_map`).
                14 => match o.online_map.as_mut() {
                    Some(m) => {
                        (m.open, m.by_key) = (true, false);
                        o.map.mode = 2;
                        o.ops.push(Op::Open(0x21));
                    }
                    None => p.leaving = false,
                },
                // Options: overlay 7 over the menu.
                3 => o.ops.push(Op::Open(7)),
                // Session: overlay 32 over the menu.
                10 => o.ops.push(Op::Open(0x20)),
                // Messages: the message center (34) over the menu.
                12 => o.ops.push(Op::Open(0x22)),
                // Audio: the front end's audio options pushed over the
                // menu (`fe_audioopt_new(…, 0, 0)`, `uistack_push`).
                4 => o.ops.push(Op::Open(AUDIO_STATE)),
                // A Big Challenge's: Restart Challenge and Quit Challenge,
                // their dialogs (25, 26).
                7 => o.ops.push(Op::Open(0x19)),
                8 => o.ops.push(Op::Open(0x1A)),
                // Quit Competition (9, its dialog 27): `ov_pause_event` opens
                // 0x1B, but no menu's table (`0x477D80`–`0x477DE8`, the
                // online menu's) lists option 9, so it is never chosen.
                _ => p.leaving = false,
            }
        }
        // Back: as Return without `trans_out`.
        6 => {
            o.residents.clear();
            o.game_states.pop();
            o.ops.push(Op::CloseTop);
        }
        _ => {}
    }
}

/// `ov_yesno_event` (`0x20D5D8`).
fn yesno_event(o: &mut Overlays, y: &mut YesNo, screen: &mut Screen, newest: Option<&mut Screen>, element: usize, event: u32) {
    let answer = screen.elements[element].value;
    let top = newest.unwrap_or(screen);
    match event {
        5 => {
            if let Some(fr) = top.labelled("TransitionOut") {
                top.play(fr, true);
            }
            match (answer, y.kind) {
                // Yes, restart (outside the peak challenges, types 6â€“11):
                // from the pause menu the game resumed and the race restarted
                // in place (`0x230298`); from the results it's tried again
                // (the replay ended, `0x238220`, state 13 at once). Either
                // way the flow closes every overlay next (gpâˆ’0x9F4 = 3).
                // Yes, restart a peak challenge (types 6–11): the race
                // left for its back country again (the replay ended, the
                // word popped from the pause, NewRace's event 14, 15 or 16
                // by the type, kind and type kept, `gamemode_select`,
                // `race_leave(…, 1)`), every overlay closed next.
                (0, 0) if (6..=11).contains(&o.info.event_type) => {
                    if o.from_pause {
                        o.game_states.pop();
                    }
                    o.after = 3;
                    o.requests.push(Request::PeakRestart);
                }
                (0, 0) => {
                    if o.from_pause {
                        o.game_states.pop();
                        o.requests.push(Request::Restart);
                    } else {
                        o.requests.push(Request::Retry);
                    }
                    o.after = 3;
                }
                // Yes, quit: the race ended (the replay's, the back end's
                // interfaces 4 and 7); in World Circuit the save dialog
                // (38) first (`0x20D158`'s PDA, already up under the pause
                // menu), else `race_leave(â€¦, 0)`.
                (0, 1) => {
                    if o.info.mode == 0 && !o.skip_save_question {
                        o.ops.push(Op::Open(0x26));
                    } else {
                        o.requests.push(Request::Leave);
                    }
                }
                // Yes, restart the challenge: its start offered again (29).
                (0, 2) => o.ops.push(Op::Open(0x1D)),
                // Yes, quit the challenge: the game resumed, every overlay
                // closed next, the script manager's abort (`0x30B480`:
                // result 4 for the challenge under way, none under way).
                (0, 3) => {
                    o.game_states.pop();
                    o.after = 3;
                    let id = o.challenge_under_way;
                    o.requests.push(Request::Mission(4, id));
                }
                // Yes, give up: the game resumed (the word popped), every
                // overlay closed next tick, the player's rider marked DNF.
                (0, 5) => {
                    o.game_states.pop();
                    o.after = 3;
                    o.requests.push(Request::GiveUp);
                }
                // Save before quitting: Yes pushes the profile save
                // (`memcard_save_state_new`, `0x2110D0`, purpose 0x18), whose
                // finish leaves (`race_leave(…, 0)`); No leaves without
                // saving.
                (0, 6) => o.ops.push(Op::Open(PROFILE_SAVE_QUIT)),
                (1, 6) => o.requests.push(Request::Leave),
                (1, kind) if kind != 6 => o.ops.push(Op::CloseTop),
                _ => {}
            }
        }
        6 if y.kind != 6 => {
            if let Some(fr) = top.labelled("TransitionOut") {
                top.play(fr, true);
            }
            o.ops.push(Op::CloseTop);
        }
        _ => {}
    }
}

/// `ov_lodge_yesno_event` (`0x1F7328`): chosen (5), state 14's `+0x08`
/// set either way; `yes` (0) resumes the front end at the lodge and leaves
/// the race (`race_leave(…, 0)`), `no` (1) sets `+0x54` (the PDA removed
/// at the exit) and closes the overlay; Back (6) does the same.
fn lodge_event(o: &mut Overlays, remove_pda: &mut bool, screen: &Screen, element: usize, event: u32) {
    match (event, screen.elements[element].value) {
        (5, 0) => o.requests.push(Request::Lodge),
        (5, 1) | (6, _) => {
            *remove_pda = true;
            o.requests.push(Request::LodgeDone);
            o.ops.push(Op::CloseTop);
        }
        _ => {}
    }
}

/// `newrace_type_of_event` (`0x145870`, a jump table at `0x459D50`): an
/// event's type (the event types, `0x43E578`): events 0â€“4 race (0), 5â€“7
/// slope style (1), 8â€“10 big air (3), 11â€“13 half pipe (2), and the back
/// country's 14â€“16 and every other free ride (12).
pub fn event_type_of_event(event: u32) -> u8 {
    match event {
        0..=4 => 0,
        5..=7 => 1,
        8..=10 => 3,
        11..=13 => 2,
        _ => 12,
    }
}

/// `0x1458C8` (beside `newrace_type_of_event`, a jump table at `0x459DA0`;
/// no caller found, so perhaps reached through a pointer the scans miss):
/// an event type's kind (`0x43E3CC`'s: 0 race, 1 slope style, 2 big air, 3
/// half pipe, 4 free ride, 5 time challenge, 6 points challenge). Race 0,
/// slope style 1, half pipe (type 2) 3, big air (type 3) 2, the rival time
/// and points challenges (4, 5) 5 and 6, free ride and mission (12, 13) 4;
/// the peak challenges (6â€“11) and anything past 13 0, where the types'
/// table gives the peak challenges 5 and 6 (time, points).
pub fn kind_of_event_type(event_type: u32) -> u8 {
    match event_type {
        1 => 1,
        2 => 3,
        3 => 2,
        4 => 5,
        5 => 6,
        12 | 13 => 4,
        _ => 0,
    }
}

/// The events table (`0x43D550`, 23 records of 100 bytes: `+0x00` the id,
/// `+0x04` the name in 32 bytes, `+0x34` the code; `docs/code/backend.md`):
/// the event whose code is `code` (`ARA1` is Snow Jam), its index and name
/// (`0x144BF0`).
pub fn event_by_code(exe: &ssx3_formats::elf::Image, code: &str) -> Option<(usize, String)> {
    let text = |b: &[u8]| String::from_utf8_lossy(b.split(|&c| c == 0).next().unwrap_or(&[])).into_owned();
    (0..23).find_map(|i| {
        let r = exe.fixed(0x43D550 + 100 * i as u32, 100)?;
        (text(&r[0x34..0x44]) == code).then(|| (i, text(&r[0x04..0x24])))
    })
}

/// `ov_results_screen` (`0x20A8F8`): the results screen for an event type
/// and heat: a peak challenge's (types 6â€“11) 0x16; the final standings
/// (11) for types 0, 4 and 5 or the final heat; else the freestyle
/// standings (10).
pub fn results_screen(event_type: u8, heat: i32) -> u32 {
    let t = u32::from(event_type);
    if t.wrapping_sub(6) < 6 {
        0x16
    } else if t.wrapping_sub(4) > 1 && t != 0 && heat != 3 {
        0xA
    } else {
        0xB
    }
}

/// A rider's slot name as a new game has it (`0x147170`: the working
/// slot's name, empty without a profile, made from `kT_MEMPlayerName` with
/// the rider's index + 1, "PLAYER 1").
pub fn slot_name(strings: &ui::Strings, rider: usize) -> String {
    strings.get(name_hash("kT_MEMPlayerName")).map_or_else(String::new, |f| f.replacen("%d", &(rider + 1).to_string(), 1))
}

/// The characters' first names (`charDB.dbl`, ten records of 0x88 bytes,
/// the first name at `+0x20`, 16 bytes; what `0x14EEC8` gives for a rider
/// outside the special ids 10â€“29).
pub fn first_names(chardb: &[u8]) -> Vec<String> {
    chardb.chunks_exact(0x88).map(|r| String::from_utf8_lossy(r[0x20..0x30].split(|&c| c == 0).next().unwrap_or(&[])).into_owned()).collect()
}

/// The override characters' first names, 10–29 (`0x43F638` + id × 8: eight
/// bytes each, as the executable spells them).
pub const OVERRIDE_FIRST_NAMES: [&str; 20] = [
    "Brodi", "Eddie", "JP", "Luther", "Marisol", "Marty", "Seeiah", "Hiro", "Jurgen", "Luther", "Stretch", "Cudmore", "Bun San", "Churchl", "Gutless", "Snowbal", "Legend", "? Rider", "Canhuck", "Myth",
];

/// A rider's first name (`char_first_name` `0x14EEC8(…, character,
/// override)`): with an override of 10–29 its own name
/// ([`OVERRIDE_FIRST_NAMES`]), else its character's (`names`, from
/// [`first_names`]). The standings (`ov_standings_setup`) and the screen
/// before the race (`ov_prerace_setup`) pass the seat's character and
/// override (`+0x18`, `+0x40`).
pub fn first_name(names: &[String], character: usize, over: i32) -> String {
    match usize::try_from(over).ok().and_then(|o| o.checked_sub(10)).and_then(|o| OVERRIDE_FIRST_NAMES.get(o)) {
        Some(name) => (*name).to_string(),
        None => names.get(character).cloned().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Input, Strings};

    /// `char_first_name`: an override seat's own name, else the character's.
    #[test]
    fn an_override_seat_has_its_own_name() {
        let names: Vec<String> = ["Moby", "Kaori", "Allegra", "Mac", "Zoe"].map(String::from).to_vec();
        assert_eq!(first_name(&names, 4, 0), "Zoe");
        assert_eq!(first_name(&names, 4, 10), "Brodi");
        assert_eq!(first_name(&names, 3, 29), "Myth");
        assert_eq!(first_name(&names, 3, 30), "Mac");
    }

    #[test]
    fn events_types_and_kinds() {
        let types: Vec<u8> = (0..18).map(event_type_of_event).collect();
        assert_eq!(types, [0, 0, 0, 0, 0, 1, 1, 1, 3, 3, 3, 2, 2, 2, 12, 12, 12, 12]);
        let kinds: Vec<u8> = (0..15).map(kind_of_event_type).collect();
        assert_eq!(kinds, [0, 1, 3, 2, 5, 6, 0, 0, 0, 0, 0, 0, 4, 4, 0]);
    }

    /// The objective line before the race and the standings' help line
    /// wrap (their records' bit 7) to their boxes as the screens' first
    /// frames set them: each line's advances within the box.
    #[test]
    fn retail_the_race_screens_wrap_their_lines() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        for (id, name) in [(8, "objTextLine1"), (0xB, "helptext")] {
            let info = RaceInfo { event: "Snow Jam".into(), names: ["Zoe", "Mac", "Kaori", "Moby", "Elise", "Psymon"].map(String::from).to_vec(), times: vec![10_800; 6], places: (0..6).collect(), dnf: vec![false; 6], order: (0..6).collect(), ..RaceInfo::default() };
            let mut o = Overlays { info, ..Overlays::default() };
            o.open(id);
            for _ in 0..60 {
                o.tick(&ctx, &Input::default());
            }
            o.draw(&ctx, &mut ui::Output::default());
            let s = &o.stack[0];
            let screen = &s.screens[s.main];
            let e = &screen.elements[screen.find_name(name).unwrap()];
            let ui::Data::Text(t) = &e.data else { panic!("{name} isn't a text") };
            assert!(e.is(flag::WRAP) && e.size[0] > 0.0, "{name}");
            assert!(t.lines.len() > 1, "{name}: {:?}", t.lines.iter().map(|l| String::from_utf16_lossy(l)).collect::<Vec<_>>());
            let font = ctx.fonts[usize::from(t.font == 1)];
            for l in &t.lines {
                let sum: f32 = l.iter().map(|&c| font.lookup_code(c).map_or(0.0, |g| f32::from(g.advance)) * e.scale[0]).sum();
                assert!(sum <= e.size[0], "{name}: {:?} {sum} > {}", String::from_utf16_lossy(l), e.size[0]);
            }
        }
    }

    /// A World Circuit qualifier's standings (the final standings' screen,
    /// heat 1): the player through gets Next Heat, one out Go To Map; with
    /// the `online` mod's seam that item alone.
    #[test]
    fn retail_a_heats_standings_and_the_one_item_seam() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        for (player, one, option) in [(1, false, 1), (1, true, 1), (4, true, 2)] {
            let names = ["Ann (Zoe)", "Bob (Mac)", "Kaori", "Moby", "Elise", "Psymon"].map(String::from).to_vec();
            let info = RaceInfo { mode: 0, heat: 1, event: "Snow Jam".into(), names, times: vec![10_800; 6], places: (0..6).collect(), dnf: vec![false; 6], order: (0..6).collect(), player, ..RaceInfo::default() };
            let mut o = Overlays { info, one_item_standings: one, ..Overlays::default() };
            o.open(results_screen(0, 1));
            for _ in 0..60 {
                o.tick(&ctx, &Input::default());
            }
            let s = &o.stack[0];
            let screen = &s.screens[s.main];
            let item = |i: usize| &screen.elements[screen.find_name(&format!("overlayOpt{i}")).unwrap()];
            assert_eq!(item(0).value, option, "player at {player}");
            for i in 1..5 {
                assert_eq!(item(i).is(flag::VISIBLE), !one, "item {i}");
                assert_eq!(item(i).is(flag::SKIP), one, "item {i}");
            }
            let line = &screen.elements[screen.find_name("rider1").unwrap()];
            assert!(matches!(&line.data, ui::Data::Text(_)));
        }
    }

    #[test]
    fn retail_the_options_change_the_word() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else {
            return;
        };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![
            ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(),
            ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap(),
        ]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays { options: 0x120F_0AAA, cameras: [0x3D; 2], views: 1, ..Overlays::default() };
        o.info.kind = 4;
        o.open(7);
        let idle = Input::default();
        for _ in 0..60 {
            o.tick(&ctx, &idle);
        }
        let press = |o: &mut Overlays, dirs: [bool; 4]| {
            o.tick(&ctx, &Input { dirs, ..Input::default() });
            o.tick(&ctx, &idle);
        };
        // Right on the HUD: Minimal, then None.
        press(&mut o, [false, false, false, true]);
        assert_eq!(o.options >> 30, 1);
        press(&mut o, [false, false, false, true]);
        assert_eq!(o.options >> 30, 2);
        // Down to the camera, right: Far.
        press(&mut o, [false, true, false, false]);
        press(&mut o, [false, false, false, true]);
        assert_eq!(o.cameras[0], 0x3E);
        assert!(o.requests.contains(&Request::Camera(0, 0x3E)));
        // Down past the second camera (passed over) to the music: left.
        press(&mut o, [false, true, false, false]);
        press(&mut o, [false, false, true, false]);
        assert_eq!(o.options & 0xF, 9);
        // Back closes it.
        o.tick(&ctx, &Input { previous: true, ..Input::default() });
        for _ in 0..60 {
            o.tick(&ctx, &idle);
        }
        assert!(o.stack.is_empty());
    }

    /// The session overlay on Snow Jam's area (event 0, seven points): the
    /// list from Top of Run, the menu on the nearest open start, a point
    /// chosen, the popup's Yes going there; Back closing it.
    #[test]
    fn retail_the_session_points() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let exe = ssx3_formats::elf::Image::parse(&read("SLES_516.97")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let areas = session::areas(&exe);
        assert_eq!(areas.len(), 22);
        let area = areas.iter().find(|a| a.event == 0).unwrap();
        assert_eq!((area.picture.as_str(), area.count), ("ses_ARA1", 7));
        let starts: Vec<(u32, [f32; 3])> = (1..=7).map(|i| (i, [i as f32 * 1000.0, 0.0, 0.0])).collect();
        let world = session::World { starts, first: None, player: [3100.0, 0.0, 0.0], money: 1234 };
        let mut o = Overlays { session_areas: areas, world, ..Overlays::default() };
        (o.info.kind, o.info.event_id) = (4, 0);
        let idle = Input::default();
        let open = |o: &mut Overlays| {
            o.open(0x20);
            for _ in 0..60 {
                o.tick(&ctx, &idle);
            }
        };
        open(&mut o);
        o.draw(&ctx, &mut ui::Output::default());
        {
            let s = &o.stack[0];
            let screen = &s.screens[s.main];
            let text = |n: &str| {
                let ui::Data::Text(t) = &screen.elements[screen.find_name(n).unwrap()].data else { panic!() };
                t.lines.iter().map(|l| String::from_utf16_lossy(l)).collect::<Vec<_>>().join(" ")
            };
            assert_eq!(text("SessionPoint0"), strings.get(name_hash("kT_CMNTopOfRun")).unwrap());
            assert_eq!(text("SessionPoint6"), strings.get(name_hash("kT_CMNBottomOfRun")).unwrap());
            assert!(text("SessionPoint3").ends_with(" 4"));
            assert!(!screen.elements[screen.find_name("SessionPoint7").unwrap()].is(flag::VISIBLE));
            let ui::Data::Menu(m) = &screen.elements[screen.find_name("SessionViewPoints").unwrap()].data else { panic!() };
            assert_eq!(m.selected, 2, "nearest open start: id 3");
        }
        let press = |o: &mut Overlays, input: Input| {
            o.tick(&ctx, &input);
            o.tick(&ctx, &idle);
        };
        // Down to point 4, chosen: the popup; Yes.
        press(&mut o, Input { dirs: [false, true, false, false], ..Input::default() });
        press(&mut o, Input { next: true, ..Input::default() });
        let s = &o.stack[0];
        let screen = &s.screens[s.main];
        assert!(screen.elements[screen.find_name("ConfirmPopup").unwrap()].is(flag::VISIBLE));
        press(&mut o, Input { next: true, ..Input::default() });
        assert_eq!(o.requests, [Request::Session(4)]);
        assert_eq!((o.mission_start, o.after), (4, 3));
        // Back closes it at once.
        let mut o = Overlays { session_areas: o.session_areas.clone(), world: o.world.clone(), info: o.info.clone(), ..Overlays::default() };
        open(&mut o);
        press(&mut o, Input { previous: true, ..Input::default() });
        assert!(o.stack.iter().all(|s| s.phase == 8 || !s.active), "{:?}", o.stack.iter().map(|s| (s.id, s.phase)).collect::<Vec<_>>());
    }

    /// The message center: two messages newest first, then the FAQ's five
    /// folders; a message viewed (read), back to the list; a folder opened;
    /// a message deleted with Square.
    #[test]
    fn retail_the_message_center() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut mail = Mailbox::default();
        mail.add(0, 0, &mut || 0);
        mail.add(0xFC, 0, &mut || 1);
        let mut o = Overlays { mailbox: mail, ..Overlays::default() };
        let idle = Input::default();
        let tick = |o: &mut Overlays, input: Input| {
            o.tick(&ctx, &input);
            for _ in 0..40 {
                o.tick(&ctx, &idle);
            }
        };
        o.open(0x22);
        tick(&mut o, idle);
        tick(&mut o, idle);
        o.draw(&ctx, &mut ui::Output::default());
        let text = |o: &Overlays, k: usize, n: &str| {
            let s = &o.stack[0];
            let screen = &s.screens[k];
            let ui::Data::Text(t) = &screen.elements[screen.find_name(n).unwrap()].data else { panic!() };
            t.lines.iter().map(|l| String::from_utf16_lossy(l)).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(text(&o, 0, "Number0"), "1.");
        assert_eq!(text(&o, 0, "Number2"), "+");
        assert_eq!(text(&o, 0, "TotalMessagesLabel"), "Total messages: 2");
        assert_eq!(text(&o, 0, "UnreadMessagesLabel"), "Unread: 2");
        // The newest (0xFC) viewed: read, its view up; back closes it.
        tick(&mut o, Input { next: true, ..idle });
        assert!(o.mail_changed && o.mailbox.is_read(1));
        assert_eq!(o.stack[0].screens.len(), 2);
        o.draw(&ctx, &mut ui::Output::default());
        assert!(!text(&o, 1, "MessageLine0").is_empty());
        tick(&mut o, Input { previous: true, ..idle });
        assert_eq!(o.stack[0].screens.len(), 1);
        // Down twice to the first folder: opened.
        tick(&mut o, Input { dirs: [false, true, false, false], ..idle });
        tick(&mut o, Input { dirs: [false, true, false, false], ..idle });
        tick(&mut o, Input { next: true, ..idle });
        assert!(o.mailbox.flag(7));
        o.draw(&ctx, &mut ui::Output::default());
        assert_eq!(text(&o, 0, "Number2"), "-");
        assert_eq!(text(&o, 0, "Number3"), " >");
        // Up twice, Square: the newest deleted.
        tick(&mut o, Input { dirs: [true, false, false, false], ..idle });
        tick(&mut o, Input { dirs: [true, false, false, false], ..idle });
        tick(&mut o, Input { option: true, ..idle });
        assert_eq!(o.mailbox.entries, [(0, 0)]);
        // Back closes the center.
        tick(&mut o, Input { previous: true, ..idle });
        for _ in 0..60 {
            o.tick(&ctx, &idle);
        }
        assert!(o.stack.iter().all(|s| s.phase == 8 || !s.active));
    }

    /// The audio options: BIG Mountain chosen, the playlist's modes refused
    /// without a playlist, back closing with the mode.
    #[test]
    fn retail_the_audio_options() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays::default();
        let idle = Input::default();
        let tick = |o: &mut Overlays, input: Input| {
            o.tick(&ctx, &input);
            for _ in 0..40 {
                o.tick(&ctx, &idle);
            }
        };
        o.open(AUDIO_STATE);
        tick(&mut o, idle);
        tick(&mut o, idle);
        // Down to BIG Mountain: chosen.
        tick(&mut o, Input { dirs: [false, true, false, false], ..idle });
        tick(&mut o, Input { next: true, ..idle });
        assert_eq!(o.requests, [Request::RadioMode(2)]);
        // Down to the playlist with the DJ: refused.
        tick(&mut o, Input { dirs: [false, true, false, false], ..idle });
        tick(&mut o, Input { next: true, ..idle });
        assert_eq!(o.requests.len(), 1);
        tick(&mut o, Input { previous: true, ..idle });
        assert_eq!(o.requests, [Request::RadioMode(2), Request::RadioMode(2)]);
        for _ in 0..60 {
            o.tick(&ctx, &idle);
        }
        assert!(o.stack.iter().all(|s| s.phase == 8 || !s.active));
    }

    /// The audio options' Edit Playlist with a playlist: the radio pushed
    /// over them (`143radio_pda`), an owned song taken out of the list,
    /// Square on an owned song playing it, Back giving the masks and
    /// closing it.
    #[test]
    fn retail_the_radio_in_a_race() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays { playlist: true, ..Default::default() };
        o.radio = RadioView { owned: 0b111, playlist: 0b011, songs: (0..10).map(|i| radio::Song { title: format!("Song {i}"), artist: format!("Band {i}") }).collect(), playing: 1, ..Default::default() };
        let idle = Input::default();
        let tick = |o: &mut Overlays, input: Input| {
            o.tick(&ctx, &input);
            for _ in 0..40 {
                o.tick(&ctx, &idle);
            }
        };
        o.open(AUDIO_STATE);
        tick(&mut o, idle);
        tick(&mut o, idle);
        for _ in 0..4 {
            tick(&mut o, Input { dirs: [false, true, false, false], ..idle });
        }
        tick(&mut o, Input { next: true, ..idle });
        tick(&mut o, idle);
        let top = o.stack.iter().rev().find(|s| s.active).unwrap();
        assert_eq!(top.id, RADIO_STATE);
        assert!(!top.screens.is_empty(), "143radio_pda loaded");
        let screen = &top.screens[top.main];
        let k = screen.find_name("CurrentSong").unwrap();
        assert!(screen.elements[k].is(flag::VISIBLE));
        // The first song (owned, in the list), once the transition in is
        // over: taken out.
        tick(&mut o, idle);
        tick(&mut o, Input { next: true, ..idle });
        // Square on it (owned): played.
        tick(&mut o, Input { option: true, ..idle });
        assert!(o.requests.contains(&Request::PlaySong(0)), "{:?}", o.requests);
        tick(&mut o, Input { previous: true, ..idle });
        assert!(o.requests.contains(&Request::Songs { character: 0, owned: 0b111, playlist: 0b010 }), "{:?}", o.requests);
        for _ in 0..60 {
            o.tick(&ctx, &idle);
        }
        assert!(o.stack.iter().any(|s| s.id == AUDIO_STATE && s.active && s.phase != 8));
    }

    /// The rewards' list: the prize, a peak's race path (its pass) and a
    /// peak conquered (its character), each under its header.
    #[test]
    fn retail_the_replay_menu() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays { replay: ReplayView { tick: 30, last: 60, camera: 3, ..ReplayView::default() }, ..Overlays::default() };
        assert!(o.open(0x11));
        while o.stack[0].phase != 5 {
            o.tick(&ctx, &Input::default());
        }
        o.tick(&ctx, &Input::default());

        let shown = |o: &Overlays, name: &str| {
            let s = &o.stack[0];
            let screen = &s.screens[s.main];
            screen.find_name(name).map(|k| screen.elements[k].is(flag::VISIBLE))
        };
        {
            let s = &o.stack[0];
            let screen = &s.screens[s.main];
            let ui::Data::Text(t) = &screen.elements[screen.find_name("camera").unwrap()].data else { panic!() };
            assert_eq!(t.lines.first().map(|l| String::from_utf16_lossy(l)).as_deref(), Some("-  Mid-cam"));

            assert_eq!(screen.elements[screen.find_name("percentcomplete").unwrap()].pos[0], 327.5);
        }
        assert_eq!((shown(&o, "ReplayMenuPopup"), shown(&o, "hidehelp"), shown(&o, "showhelp")), (Some(false), Some(true), Some(false)));
        // Closed, a press reads the replay's buttons.
        o.replay.keys = ReplayKeys { next: true, any: true, ..ReplayKeys::default() };
        o.tick(&ctx, &Input::default());
        assert_eq!(o.requests, [Request::ReplayButtons]);
        o.requests.clear();
        // Start opens the popup and pauses the game.
        o.replay.keys = ReplayKeys { start: true, next: true, any: true, ..ReplayKeys::default() };
        o.tick(&ctx, &Input::default());
        o.replay.keys = ReplayKeys::default();
        o.tick(&ctx, &Input::default());
        assert_eq!((shown(&o, "ReplayMenuPopup"), o.game_states.as_slice()), (Some(true), [2].as_slice()));
        let s = &o.stack[0];
        let screen = &s.screens[s.main];
        let m = screen.find_name("ReplayMenu").unwrap();
        let ui::Data::Menu(menu) = &screen.elements[m].data else { panic!() };
        // Its items: Save replay, Exit replay, Continue.
        let labels: Vec<Option<&str>> = screen
            .elements
            .iter()
            .filter(|e| e.parent == Some(m))
            .map(|e| match &e.data {
                ui::Data::Text(t) => ctx.strings.get(t.key),
                _ => None,
            })
            .collect();
        assert_eq!((menu.selected, labels), (0, vec![Some("Save replay"), Some("Exit replay"), Some("Continue")]));
        // Down to Exit replay and chosen: the overlay closes, the play-back
        // stops, the loop asked, the game goes on.
        o.tick(&ctx, &Input { dirs: [false, true, false, false], ..Input::default() });
        o.replay.keys = ReplayKeys { next: true, any: true, ..ReplayKeys::default() };
        o.tick(&ctx, &Input::default());
        assert_eq!((o.requests.as_slice(), o.game_states.as_slice()), ([Request::ReplayStop, Request::ReplayLoop].as_slice(), [].as_slice()));
    }

    /// Before a Multiplayer big air: the event and its kind's word, the
    /// two players, `screendata` moved 130 right as it comes in, and the
    /// event's record score.
    #[test]
    fn retail_before_a_multiplayer_trick_event() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let info = RaceInfo { mode: 2, kind: 2, event_type: 2, event: "Fort Wilson".into(), ..RaceInfo::default() };
        let mut o = Overlays { info, ..Overlays::default() };
        let start_x = {
            // Slope style's stays where its file has it.
            let mut p = Overlays { info: RaceInfo { kind: 1, ..o.info.clone() }, ..Overlays::default() };
            assert!(p.open(0x15));
            p.tick(&ctx, &Input::default());
            let s = &p.stack[0];
            let screen = &s.screens[s.main];
            screen.find_name("screendata").map(|k| screen.elements[k].pos[0])
        };
        assert!(o.open(0x15));
        while o.stack[0].phase != 5 && o.stack[0].phase != 4 {
            o.tick(&ctx, &Input::default());
        }
        let s = &o.stack[0];
        let screen = &s.screens[s.main];
        let text = |name: &str| {
            let ui::Data::Text(t) = &screen.elements[screen.find_name(name).unwrap()].data else { panic!("{name}") };
            t.lines.iter().map(|l| String::from_utf16_lossy(l)).collect::<Vec<_>>().join(" ")
        };
        let big_air = strings.get(name_hash("kT_cmnBigAirCaps")).unwrap();
        assert_eq!(text("title2"), format!("Fort Wilson - {big_air}"));
        assert!(text("vs").contains('2'), "{}", text("vs"));
        assert!(start_x.is_some());
        assert_eq!(screen.find_name("screendata").map(|k| screen.elements[k].pos[0]), start_x.map(|x| x + 130.0));
        assert_eq!(text("topScore"), "0");
    }

    #[test]
    fn retail_the_rewards_list() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let names = RewardNames::parse(&read("DATA/BE/RWRDPS2.DAT")).unwrap();
        assert_eq!(names.types[2].len(), 30);
        let log = RewardLog { prize: 5000, medal: Some(1), granted: vec![(2, 8, 0x12), (5, 2, 4)], outfit: None };
        let lines = crate::reward_list::lines(&ctx, &log, &names);
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert!(lines[2].starts_with("      ") && lines[4].starts_with("      "), "{lines:?}");
        let mut o = Overlays { reward_log: log, reward_names: names, ..Overlays::default() };
        o.open(0x10);
        for _ in 0..60 {
            o.tick(&ctx, &Input::default());
        }
        o.draw(&ctx, &mut ui::Output::default());
        let s = &o.stack[0];
        let screen = &s.screens[s.main];
        let ui::Data::Text(t) = &screen.elements[screen.find_name("0").unwrap()].data else { panic!() };
        assert!(!t.lines.is_empty());
        // Pressed while it runs (its thread starts it again now and then).
        while o.stack[0].phase != 5 {
            o.tick(&ctx, &Input::default());
        }
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        assert_eq!((o.after, o.requests.as_slice()), (1, [Request::RewardsSeen].as_slice()));
    }

    /// The lodge's question (31): No closes it and, at its exit, removes
    /// the PDA (`+0x54`, `ov_exit` `0x20A478`), the HUD shown again.
    #[test]
    fn retail_lodge_no_removes_the_pda() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays::default();
        assert!(o.open(0x1F));
        let idle = Input::default();
        for _ in 0..120 {
            o.tick(&ctx, &idle);
        }
        assert_eq!((o.stack[0].phase, o.hide, o.residents.len()), (5, 1, 1));
        // Down to No, chosen.
        o.tick(&ctx, &Input { dirs: [false, true, false, false], ..Input::default() });
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        assert!(o.requests.contains(&Request::LodgeDone));
        for _ in 0..30 {
            o.tick(&ctx, &idle);
        }
        assert_eq!((o.hide, o.stack.len(), o.residents.len()), (0, 0, 0));
    }

    #[test]
    fn retail_pause_and_return() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays::default();
        assert!(o.can_pause());
        o.pause(4);
        assert!(o.paused());
        let idle = Input::default();
        for _ in 0..120 {
            o.tick(&ctx, &idle);
        }
        // Running, the HUD hidden, the PDA and the menu drawn.
        assert_eq!((o.stack[0].phase, o.hide, o.residents.len()), (5, 1, 1));
        let mut out = ui::Output::default();
        o.draw(&ctx, &mut out);
        assert!(out.quads().count() > 0 && out.prims().count() > 0);
        // Down: Restart Event focused; up again; then Return chosen.
        o.tick(&ctx, &Input { dirs: [false, true, false, false], ..Input::default() });
        assert_eq!(o.sounds, [1]);
        o.tick(&ctx, &Input { dirs: [true, false, false, false], ..Input::default() });
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        for _ in 0..10 {
            o.tick(&ctx, &idle);
        }
        assert!(!o.paused());
        assert_eq!((o.hide, o.stack.len(), o.residents.len()), (0, 0, 0));
    }

    /// The `online` mod's Online Map: free ride's pause menu with it last,
    /// chosen, the transport's map up as the room's; Back at the peaks
    /// closes it back to the menu. Without the mod, the game's menu.
    #[test]
    fn retail_free_ride_pause_with_the_online_map() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays::default();
        o.info.kind = 4;
        o.pause(4);
        assert!(matches!(&o.stack[0].kind, Kind::Pause(p) if p.options == MENU3), "the game's menu without the mod");
        o.close_all();
        o.stack.clear();
        o.game_states.clear();
        o.online_map = Some(crate::online_map::OnlineMap::default());
        o.pause(4);
        assert!(matches!(&o.stack[0].kind, Kind::Pause(p) if p.options.last() == Some(&crate::online_map::OPTION)));
        let idle = Input::default();
        for _ in 0..120 {
            o.tick(&ctx, &idle);
        }
        for _ in 0..7 {
            o.tick(&ctx, &Input { dirs: [false, true, false, false], ..Input::default() });
            o.tick(&ctx, &idle);
        }
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        for _ in 0..120 {
            o.tick(&ctx, &idle);
        }
        assert!(o.showing(0x21) && o.online_map.as_ref().is_some_and(|m| m.open && !m.by_key));
        assert_eq!(o.map.mode, 2);
        o.tick(&ctx, &Input { previous: true, ..Input::default() });
        for _ in 0..60 {
            o.tick(&ctx, &idle);
        }
        assert!(!o.showing(0x21) && o.online_map.as_ref().is_some_and(|m| !m.open));
        assert!(o.paused(), "back to the pause menu");
    }

    #[test]
    fn retail_restart_no_comes_back() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays::default();
        o.pause(4);
        let idle = Input::default();
        let run = |o: &mut Overlays, n: usize| (0..n).for_each(|_| o.tick(&ctx, &idle));
        run(&mut o, 120);
        o.tick(&ctx, &Input { dirs: [false, true, false, false], ..Input::default() });
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        run(&mut o, 120);
        // The dialog up (on No), the menu closed under it, still paused.
        assert_eq!((o.stack.len(), o.stack[0].id, o.stack[0].phase, o.stack[1].phase), (2, 0x17, 5, 8));
        assert!(o.paused());
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        run(&mut o, 120);
        // No: the menu set up again and running, the HUD hidden once.
        assert_eq!((o.stack.len(), o.stack[0].id, o.stack[0].phase, o.hide), (1, 5, 5, 1));
        assert!(o.requests.is_empty());
    }

    /// The profile save (36) over an empty card: the first row chosen once
    /// the card is checked, the keyboard for the name over it (the slot's
    /// name given, the cursor on Enter), Enter: the name kept, the save
    /// after the busy message, Continue and the state closes; from Quit to
    /// Main's question the race left instead.
    #[test]
    fn retail_the_profile_save() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let idle = Input::default();
        let next = Input { next: true, ..Input::default() };
        let run = |o: &mut Overlays, n: usize| (0..n).for_each(|_| o.tick(&ctx, &idle));
        let keyboard = |o: &Overlays| o.stack.iter().any(|s| matches!(&s.kind, Kind::SaveCard(c) if c.keyboard.is_some()));
        for quit in [false, true] {
            let mut o = Overlays::default();
            assert!(o.open(if quit { PROFILE_SAVE_QUIT } else { PROFILE_SAVE }));
            run(&mut o, 100);
            let s = &o.stack.iter().find(|s| s.id == PROFILE_SAVE || s.id == PROFILE_SAVE_QUIT).unwrap();
            assert_eq!(s.phase, 5);
            assert!(s.screens[s.main].find_name("player6").is_some(), "121Profilesave_pda loaded");
            o.tick(&ctx, &next);
            run(&mut o, 5);
            assert!(keyboard(&o), "the keyboard for the name");
            o.tick(&ctx, &next);
            run(&mut o, 5);
            assert!(!keyboard(&o));
            assert_eq!(o.requests.first(), Some(&Request::SlotName));
            assert!(o.named.as_deref().is_some_and(|n| !n.is_empty()), "{:?}", o.named);
            run(&mut o, 200);
            assert!(o.requests.contains(&Request::Card(memcard::Job::Save { bind: memcard::Bind::Profile, slot: 0 })), "{:?}", o.requests);
            o.tick(&ctx, &next);
            run(&mut o, 10);
            if quit {
                assert!(o.requests.contains(&Request::Leave), "{:?}", o.requests);
            } else {
                assert!(!o.requests.contains(&Request::Leave));
                assert!(o.stack.iter().all(|s| s.phase == 8 || !s.active), "the save screen closes");
            }
        }
    }

    #[test]
    fn retail_the_save_screens() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let idle = Input::default();
        let next = Input { next: true, ..Input::default() };
        let run = |o: &mut Overlays, n: usize| (0..n).for_each(|_| o.tick(&ctx, &idle));
        let popup = |o: &Overlays| match &o.stack[0].kind {
            Kind::SaveCard(c) => c.popup.as_ref().map(|p| (p.dialog.buttons, p.running)),
            _ => None,
        };

        // The records (19) over an empty card: the row saved after the busy
        // message, Continue, and the state closes.
        let mut o = Overlays::default();
        assert!(o.open(0x13));
        run(&mut o, 40);
        assert_eq!((o.stack[0].id, o.stack[0].phase), (0x13, 5));
        assert!(!o.paused());
        o.tick(&ctx, &next);
        // The manager's check (state 6's 60 ticks), then the save's busy
        // message from its making the directory (0xF), the card device's
        // calls a poll each.
        run(&mut o, 100);
        assert_eq!(popup(&o), Some((memcard::Buttons::None, true)));
        // (The writing's 60 ticks, 0x11 and 0x12.)
        run(&mut o, 70);
        assert_eq!(o.requests, [Request::Card(memcard::Job::Save { bind: memcard::Bind::Settings, slot: 0 })]);
        assert_eq!(popup(&o), Some((memcard::Buttons::Continue, true)));
        o.tick(&ctx, &next);
        run(&mut o, 5);
        assert!(o.stack.is_empty() || o.stack[0].phase == 8, "the save screen closes");

        // The replay (18) over a card with replay 0: paused; the first row
        // asks to overwrite, No goes back to the list.
        let mut o = Overlays::default();
        o.card.replays[0] = Some("Replay".into());
        assert!(o.open(0x12));
        run(&mut o, 40);
        assert_eq!((o.stack[0].id, o.stack[0].phase), (0x12, 5));
        assert!(o.paused());
        o.tick(&ctx, &next);
        run(&mut o, 100);
        assert_eq!(popup(&o), Some((memcard::Buttons::YesNo, true)));
        // No lit from the start (the question's default 1, `0x1C7610`).
        o.tick(&ctx, &next);
        run(&mut o, 5);
        assert_eq!(popup(&o), None);
        assert!(o.requests.is_empty());
        // Back: the state closes, the game-state word popped, the replay
        // played again.
        o.tick(&ctx, &Input { previous: true, ..Input::default() });
        run(&mut o, 5);
        assert!(!o.paused());
        assert_eq!(o.requests, [Request::ReplayStart]);
    }

    #[test]
    fn times_read_as_minutes_and_seconds() {
        assert_eq!((time_text(177), time_text(59), time_text(3600)), ("02:57".to_string(), "00:59".to_string(), "60:00".to_string()));
        // The results' ticks to whole seconds, truncated.
        let info = RaceInfo { times: vec![10_799], ..RaceInfo::default() };
        assert_eq!(info.seconds(0), 179);
    }

    #[test]
    fn retail_the_events_names_and_records() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let exe = ssx3_formats::elf::Image::parse(&std::fs::read(root.join("SLES_516.97")).unwrap()).unwrap();
        assert_eq!(event_by_code(&exe, "ARA1"), Some((0, "Snow Jam".to_string())));
        assert_eq!(event_by_code(&exe, "ERA5"), Some((4, "Gravitude".to_string())));
        let names = first_names(&std::fs::read(root.join("DATA/BE/CHARDB.DBL")).unwrap());
        assert_eq!((names.len(), names[2].as_str(), names[9].as_str()), (10, "Allegra", "Viggo"));
        // A new game's name for the player's rider.
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        assert_eq!(slot_name(&strings, 0), "PLAYER 1");
    }

    /// The top times after a run entered fourth on Snow Jam: the event's
    /// five records with their characters' names, Continue, the race's
    /// help line; from the standings' Records, Return and no help line.
    /// The finish shows `new_record` while the run's rank stands.
    #[test]
    fn retail_the_top_times_lines() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let exe = ssx3_formats::elf::Image::parse(&read("SLES_516.97")).unwrap();
        let mut records = Records::defaults(&exe).unwrap();
        records.submit(&crate::records::Run { profile: 0, character: 4, name: "PLAYER 1", event: 0, event_type: 0, kind: 0, result: 12_000, humans: 1, rules: false });
        let info = RaceInfo { event_id: 0, event: "Snow Jam".into(), characters: first_names(&read("DATA/BE/CHARDB.DBL")), ..RaceInfo::default() };
        let text = |o: &Overlays, name: &str| {
            let s = &o.stack[0];
            let screen = &s.screens[s.main];
            let e = &screen.elements[screen.find_name(name).unwrap()];
            let ui::Data::Text(t) = &e.data else { panic!("{name} isn't a text") };
            (t.key, t.lines.iter().map(|l| String::from_utf16_lossy(l)).collect::<Vec<_>>().join("/"), e.is(flag::VISIBLE))
        };
        for choice in [0, 1] {
            let mut o = Overlays { info: info.clone(), records: records.clone(), choice, ..Overlays::default() };
            assert!(o.open(0xF));
            for _ in 0..90 {
                o.tick(&ctx, &Input::default());
            }
            assert_eq!((o.stack[0].phase, o.hide), (5, 1));
            let caps = strings.get(name_hash("kT_cmnRaceCaps")).unwrap();
            assert_eq!(text(&o, "track_xxx").1, format!("Snow Jam - {caps}"));
            assert_eq!((text(&o, "name01").1, text(&o, "with01").1, text(&o, "time01").1), ("BOMBER".into(), "Griff".into(), "02:57".into()));
            assert_eq!((text(&o, "name04").1, text(&o, "with04").1, text(&o, "time04").1), ("PLAYER 1".into(), "Zoe".into(), "03:20".into()));
            assert_eq!(text(&o, "time05").1, "03:24");
            let label = if choice == 0 { "kT_CMNContinue" } else { "kT_OVRCMNReturn" };
            assert_eq!(text(&o, "continue").0, name_hash(label));
            assert_eq!((text(&o, "helptext01").2, text(&o, "helptext02").2, text(&o, "points").2), (choice == 0, false, false));
            let mut out = ui::Output::default();
            o.draw(&ctx, &mut out);
            assert!(out.quads().count() > 0);
        }
        // The finish with the rank standing, and without.
        for (rank, shown) in [([3, -1], true), ([-1, -1], false)] {
            let mut o = Overlays { info: info.clone(), records: records.clone(), ..Overlays::default() };
            o.records.rank = rank;
            o.open(0xC);
            o.tick(&ctx, &Input::default());
            let s = &o.stack[0];
            let screen = &s.screens[s.main];
            assert_eq!(screen.elements[screen.find_name("new_record").unwrap()].is(flag::VISIBLE), shown);
        }
    }

    #[test]
    fn the_results_screen_by_type_and_heat() {
        // A race, big air in its final, a slope style heat, a peak challenge.
        assert_eq!((results_screen(0, 1), results_screen(2, 3), results_screen(1, 2), results_screen(7, 3)), (0xB, 0xB, 0xA, 0x16));
        assert_eq!((results_screen(4, 0), results_screen(5, 0), results_screen(12, 3)), (0xB, 0xB, 0xB));
    }
}
