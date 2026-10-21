//! SSX 3's race HUD (`cOVStateHUD1P`, `docs/code/ui.md`, *The HUD*) as plain
//! Rust: its state, updated each tick as `hud_update` (`0x1EA978`) does,
//! and what `hud_draw` (`0x1EC440`) draws, as quads in the game's 640 × 480
//! space for the game to put on screen. The fonts' metrics, the layout
//! records and the overlay textures come from the disc and the executable
//! ([`Assets`]).
//!
//! What a race shows is ported for one player (the first view): the
//! countdown and GO, the clock, the race position, the score, the trick's
//! name, the meter (its coil, stem and the trick level's letters), the
//! speedometer, the switch icon, the progress bar and the finish. The UI
//! engine's screens ([`ui`]) carry the in-race overlays ([`overlay`]): the
//! pause menu and its dialogs, the screen before the race, the finish, the
//! standings and the top times, which the race's flow ([`flow`]: the
//! GameModule's states, with the restart in place) opens, over the records
//! the runs are entered in ([`records`]). What isn't ported is listed in
//! `docs/deviations.md` (*The HUD*).

pub mod audio_options;

pub mod brag;
pub mod careerstats;
pub mod credits;
pub mod optscreens;
pub mod charequip;
pub mod keyboard;
pub mod lodge;
pub mod draw;
pub mod eventselect;
pub mod fe_async;
pub mod loading;
pub mod loadtext;
pub mod mail;
pub mod memcard;
pub mod messages;
pub mod options;
pub mod outfit_cache;
pub mod feed;
pub mod flow;
pub mod gallery;
pub mod frontend;
pub mod font;
pub mod online_map;
pub mod online_ui;
pub mod overlay;
pub mod place;
pub mod popup;
pub mod progress;
pub mod radio;
pub mod records;
pub mod reward_list;
pub mod rider_view;
pub mod rooms;
pub mod session;
pub mod song;
pub mod ubertricks;
pub mod ui;

use ssx3_formats::hud_layout::Record;
use ssx3_formats::lui::Lui;

pub use draw::{FontId, Prim, Quad, Source, Vertex};
pub use feed::Feed;
pub use font::Metrics;

/// What the HUD draws from: the layout records (all 169), the overlay's
/// texture table (`OV.LUI`, its images in `OV_1.SSH`) and the two fonts.
pub struct Assets {
    pub layout: Vec<Record>,
    pub textures: Lui,
    pub fefont: Metrics,
    pub hudfont: Metrics,
    /// The glyph texts may name the port's own buttons
    /// ([`draw::PORT_BUTTONS`]): set by the `crisp-ui` mod with its glyphs
    /// on, which draws them; false otherwise (the game's buttons only).
    pub port_glyphs: bool,
}

impl Assets {
    /// From a dump of the disc (`ssx3-extract extract`): the executable,
    /// `DATA/UI/OV.LUI` and the fonts in `DATA/FONTS`.
    pub fn load(extracted: &std::path::Path) -> Result<Assets, String> {
        let read = |p: &str| ssx3_formats::data::read(extracted.join(p)).map_err(|e| format!("{p}: {e}"));
        let exe = ssx3_formats::elf::Image::parse(&ssx3_formats::data::read(ssx3_formats::release::exe_path(extracted)).map_err(|e| format!("the executable: {e}"))?).map_err(|e| e.to_string())?;
        let layout = ssx3_formats::hud_layout::records(&exe).ok_or("the HUD's layout records aren't in the executable")?;
        let textures = ssx3_formats::lui::parse(&read("DATA/UI/OV.LUI")?).map_err(|e| e.to_string())?;
        let font = |name: &str| -> Result<Metrics, String> { Ok(Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{name}.SFN"))?).map_err(|e| e.to_string())?)) };
        Ok(Assets { layout, textures, fefont: font("FEFONT")?, hudfont: font("HUDFONT")?, port_glyphs: false })
    }
}

/// The riders' manager's phase (`docs/code/race.md`): 4 Countdown, 5 Race,
/// 6 EndRace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Phase {
    Countdown,
    Race,
    EndRace,
}

/// What the HUD reads of the race each tick.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Race {
    pub phase: Phase,
    /// Ticks to the start (the riders' manager's `+0x1C`).
    pub to_start: i32,
    /// The race's elapsed ticks (`+0x0C`).
    pub elapsed: i32,
    /// The riders racing (`0x5355F8`).
    pub riders: usize,
    /// `race_over` (`0x12A250`): every human player past the line.
    pub over: bool,
    /// The game paused (the game-state word's bit 0): the update keeps only
    /// its flags.
    pub paused: bool,
    /// The event type (`0x535612`), which picks the flags' word.
    pub event_type: u8,
    /// The event's time limit in ticks while its timer runs (the
    /// `GameModeMan`'s `+0x78` with `+0x88` set, and race rule 9 clear):
    /// the clock counts down from it.
    pub limit: Option<u32>,
    /// Each rider racing (the riders' manager's `+0x28`), the view's first.
    pub racers: Vec<progress::Racer>,
    /// The `GameModeMan`'s `+0x7C` when its `+0x8C` is set (a points
    /// challenge's target, "GOAL: %d").
    pub goal: Option<i32>,
    /// A Big Challenge under way (the script manager's `+0x2A0` with a
    /// mission running, `0x30B5E8`) and its one-tick requests.
    pub challenge: Option<Challenge>,
    /// The collectibles count element 0x80 draws (`hud_draw_collectibles`
    /// `0x21F9F8`): the event's found and in all, none until its sections
    /// are in (`section_event_loaded` `0x22D380`).
    pub collectibles: Option<(i32, i32)>,
}

/// A Big Challenge under way as `hud_update` (`0x1EB370`) and the draw read
/// it: its id (`hud+0x18C`), its number (its index in the big challenges'
/// table + 1, `0x1542B0`) and whether it is done
/// (`charsave_big_challenge_done`), and the script manager's one-tick
/// requests: native 98's score and goal (`+0x08`, `+0x0C`), native 75's
/// count and total (`+0x14`, `+0x18`), native 76's clock (`+0x20` ticks,
/// `+0x24` negative counting down), native 81's height (the rider's above
/// the instance, cm: `wscript_height_request` `0x3098D0`), native 83's
/// trick (its name, `0x116950` of the descriptor).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Challenge {
    pub id: u32,
    pub number: i32,
    pub done: bool,
    pub score: Option<(i32, i32)>,
    pub count: Option<(i32, i32)>,
    pub timer: Option<(i32, i32)>,
    pub height: Option<f32>,
    pub trick: Option<String>,
}

/// What the HUD reads of the view's rider.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Player {
    /// Its place, 0 first (`Rider+0xEC`).
    pub place: usize,
    /// Its time at the finish in ticks (the results' `0x536040`), once over
    /// the line (its finish timer `Rider+0x470` running).
    pub finished: Option<i32>,
    /// Out of time (`Rider+0x480`).
    pub time_up: bool,
    /// Its speed, cm/s (the machine's velocity's length).
    pub speed: f32,
    /// Riding switch (`Rider+0x320` ≠ `+0x324`).
    pub switch: bool,
    /// In a points event (kinds other than 0 and 5: the trick events),
    /// what the finish display and the records board read.
    pub points: Option<Points>,
    /// Its banked score (`trick+0x198`), which the goal's check reads.
    pub score: i32,
}

/// A points event's numbers as the HUD reads them (`hud_update`,
/// `hud_draw_finished`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Points {
    /// The view's rider's banked score (`trick+0x198`).
    pub score: i32,
    /// The view's `+0x7C`: in heat 2 of a trick event (the `GameModeMan`'s
    /// `+0x00`), the slot's first run (`gmhandler_run_score(…, 0)`), else 0.
    pub bonus: i32,
    /// The results (`0x536040`) and the order (`0x536108`), by slot.
    pub results: Vec<i32>,
    pub order: Vec<usize>,
    /// The view's rider's slot (its `+0x6C0` vtable `+0x3C`).
    pub slot: usize,
    /// Its character's name (`charDB`'s `+0x00`, `rider_character_record`,
    /// `0x14EE58`).
    pub name: String,
}

/// A row of the records board (`hud+0x3DC` + 24 each): the player's (its
/// name drawn) or a record's, and the score as text.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BoardRow {
    pub player: bool,
    pub text: String,
}

/// `hud_update`'s records board (`0x1EB1A8`): three rows down the order;
/// while the player's score (`trick+0x198` + the view's `+0x7C`) is below
/// the next result (signed) that result's row, else the player's (its score;
/// the score then −1, so it shows once and the record waits for the next
/// row).
pub fn records_board(p: &Points) -> [BoardRow; 3] {
    let mut score = p.score.wrapping_add(p.bonus);
    let mut next = 0;
    std::array::from_fn(|_| {
        let record = p.order.get(next).and_then(|&k| p.results.get(k)).copied().unwrap_or(0);
        if score < record {
            next += 1;
            BoardRow { player: false, text: record.to_string() }
        } else {
            let row = BoardRow { player: true, text: score.to_string() };
            score = -1;
            row
        }
    })
}

/// The HUD flags (`+0x3CC`, `docs/code/ui.md`, *The HUD flags*) read here.
pub mod flags {
    pub const POSITION: u32 = 0x1;
    pub const SCORE: u32 = 0x2;
    pub const CLOCK: u32 = 0x4;
    pub const HUNDREDTHS: u32 = 0x8;
    pub const RECORDS: u32 = 0x10;
    pub const GOAL: u32 = 0x20;
    pub const PERCENT: u32 = 0x40;
    pub const COUNT: u32 = 0x80;
    /// Free ride's money (message 25) and its money messages in place of
    /// the points' (46–48 drawn, 35, 36 and 38 not).
    pub const MONEY: u32 = 0x100;
    pub const FREE_RIDE_MONEY: u32 = 0x200;
    pub const SCORE_CHALLENGE: u32 = 0x400;
    pub const NAMES: u32 = 0x4000;
    pub const SPEED: u32 = 0x8000;
    /// The song box (message 5, kept across the rebuild).
    pub const SONG: u32 = 0x10000;
    pub const FINISH: u32 = 0x100000;
    pub const METER: u32 = 0x200000;
    /// The hints (a save's hint flag; a new profile's has it).
    pub const HINTS: u32 = 0x1000000;
    pub const UBER_HINT: u32 = 0x2000000;
    pub const PANELS: u32 = 0x4000000;
    pub const SWITCH: u32 = 0x10000000;
    /// The mail icon flashing (`hud_update`, `0x1EB76C`).
    pub const MAIL: u32 = 0x80000;
    /// Kept from tick to tick: the song box and the two message texts.
    pub const CARRIED: u32 = 0x70000;
    /// What stays once the race is over (`race_over`).
    pub const AFTER_RACE: u32 = 0x170000;
    /// The word for a race (`0x477CB8`, by the game mode byte `0x535612`; 0
    /// races, rival time and rival points).
    pub const RACE_EVENT: u32 = 0x1530C047;
    /// The words by event type (`0x477CB8`): race, slope style, half pipe,
    /// big air, the rival time and points challenges, the six peak
    /// challenges, free ride, mission.
    pub const BY_EVENT_TYPE: [u32; 14] = [RACE_EVENT, 0x1530C056, 0x1530C016, 0x1530C016, RACE_EVENT, RACE_EVENT, 0x1530C006, 0x1530C006, 0x1530C006, 0x1530C006, 0x1530C006, 0x1530C006, 0x1530C380, 0x1530C380];
}

/// The big message (`+0x3C0`, `+0x3C4`).
pub const BIG_NONE: u32 = 0x50;
pub const BIG_GO: u32 = 8;
/// MISSION SUCCESS (0x3A).
pub const BIG_MISSION: u32 = 0x3A;
/// Its progress a tick (`0x49D32C`) and the clock's ticks to seconds
/// (`0x49D338`).
const BIG_STEP: f32 = 0.016666668;
const TICK_SECONDS: f32 = 0.016666668;
/// The mail flash's steps a tick (gp−0x5730, gp−0x572C) and its length.
const MAIL_STEP: [f32; 2] = [0.016_666_668, 0.016_666_668];
const MAIL_TIME: f32 = 5.0;

/// The low-time blink's step a tick (`0x49D33C`).
const BLINK_STEP: f32 = 0.016666668;
/// "Press X to skip"'s blink step (gp−0x576C).
const SKIP_BLINK_STEP: f32 = 0.008333334;
/// The race position's flash a tick, for a place other than first and for
/// first (`0x49D348`, `0x49D34C`), and first place's pulse (`0x49D350`).
const FLASH_STEP: f32 = 0.14841716;
const FLASH_STEP_FIRST: f32 = 0.026456889;
const PULSE_STEP: f32 = 0.026782159;
/// The trick level's pulse: 0.033333335 / ((1 − p) 0.9104144 + 0.02997256)
/// a tick, p the level timer's gauge (`0x49D354`…`0x49D35C`).
const LEVEL_PULSE: [f32; 3] = [0.02997256, 0.9104144, 0.033333335];
/// Message 10's pulse a tick (`0x49D360`) and message 1's (`0x49D364`).
const LETTERS_PULSE: f32 = 0.087916344;
const STARS_PULSE: f32 = 0.020833334;
/// The goal's pop a tick (gp−0x5708).
const GOAL_STEP: f32 = 0.016666668;
/// The trick level's colours (`0x4C7E28`, `0x4C7E48`, `0x4C7E68`,
/// `0x4C7E88`, set by the module's static constructor `0x212830`), ARGB:
/// below level 5, below 10, 10, above.
pub const LEVEL_COLOURS: [[f32; 4]; 4] = [[1.0, 1.0, 0.797643, 0.0], [1.0, 0.922267, 0.341797, 0.0], [1.0, 0.784764, 0.060547, 0.040625], [1.0, 0.8, 0.45, 1.0]];

/// A view's state (`+0x48`, 0x8C bytes).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct View {
    /// `+0x44`, `+0x48`, `+0x4C`: the last place, its change flash (0 to 1,
    /// −1 none) and first place's pulse (0 to 2, −1 none).
    pub last_place: i32,
    pub flash: f32,
    pub pulse: f32,
    /// `+0x54`: the trick level's colour (ARGB); `+0x64` its pulse (−1 none).
    pub level_colour: [f32; 4],
    pub level_pulse: f32,
    /// `+0x80`, `+0x84`: flags cleared and set for this view.
    pub clear: u32,
    pub set: u32,
    /// `+0x88`: the finish display (1 finished, 2 time up), or which of the
    /// trick messages' icons shows (3 "Collect +%s" for message 0x31, 4
    /// `Off Limits` for 0x33, 5 `monster trick` for 0x32, 6 `knkd` for
    /// 0x2C).
    pub finish: u8,
    /// `+0x68`: message 10's pulse (0.5 to 1, wrapping; −1 none).
    pub letters_pulse: f32,
    /// `+0x6C`, `+0x70`: message 1's stars as last seen (−1 none), and the
    /// pulse when they change (0 to 1; −1 none).
    pub stars: i32,
    pub stars_pulse: f32,
    /// `+0x74`: the goal reached ("GOAL: %d" then green); `+0x78` its pop
    /// as it is reached (0 to 1 over a second; −1 none). `hud_setup` starts
    /// them at 0 and −1.
    pub goal_met: bool,
    pub goal_pop: f32,
}

impl Default for View {
    fn default() -> Self {
        View { last_place: -1, flash: -1.0, pulse: -1.0, level_colour: [0.0; 4], level_pulse: -1.0, clear: 0, set: 0, finish: 0, letters_pulse: -1.0, stars: -1, stars_pulse: -1.0, goal_met: false, goal_pop: -1.0 }
    }
}

/// The HUD's state.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Hud {
    /// `+0x3CC`.
    pub flags: u32,
    /// The big message: `+0x3C4` its id ([`BIG_NONE`], [`BIG_GO`]) and
    /// `+0x3C0` its progress.
    pub big: u32,
    pub big_progress: f32,
    /// `+0x17C`…`+0x188`: hours, minutes, seconds, hundredths.
    pub clock: [i32; 4],
    /// `+0x3D0`: the low-time blink (−1 off).
    pub blink: f32,
    pub view: View,
    /// The player's trick object's records.
    pub feed: Feed,
    /// The race's progress bar.
    pub progress: progress::Progress,
    /// `+0x3D8`: the hide count (messages 3 and 4: each open overlay
    /// raises it); while up, the draw stops before the HUD's elements.
    pub hide: u32,
    /// `+0x3D4`: hidden (messages 0 and 1: a cinematic starts and stops,
    /// `0x2760B0`, `0x276590`); the draw stops there too.
    pub hidden: bool,
    /// A replay playing back (the GameModule's `Replay`, `+0x28`, its
    /// state 1–9): the draw stops there too (`hud_draw`, `0x1EC9D0`).
    #[serde(default)]
    pub replaying: bool,
    /// `+0x55C`: which of the two Uber hints (L1 or R1 with Square):
    /// `rand_clock() & 1` at `hud_setup`, the other each time the trick
    /// level's message reaches its end.
    pub uber_hint: usize,
    /// Whether the view's rider has seen the hints (`profile_hint_seen`
    /// with 1 or 2, `0x1EBA5C`: its profile character's events started,
    /// `+0xACC`, against the masks `0x18924C` and `0x21A490` at
    /// `0x45A3E4`); the update then clears the hints (0x1000000) for the
    /// view. A new profile hasn't.
    pub hints_seen: bool,
    /// The song box (`+0x190`–`+0x3B4`).
    pub song: song::SongBox,
    /// `+0xC94`: "Press X to skip"'s blink, a cycle of 2 s (−1 off).
    pub skip_blink: f32,
    /// `+0xB48`: its text, "%s @skip %s" of `kT_OVRCMNPress` and
    /// `kT_OVRCMNToSkip` (`hud_setup`, `0x1EA898`).
    pub skip_text: String,
    /// What the update reads for the blink: the game-state word's bit 3
    /// clear (no state pushed) and `nis_skip_prompt` (`0x279008`) of the
    /// cinematic playing (`ssx3_race::nis::Nis::skip_prompt`).
    pub skippable: bool,
    /// What the draw reads: the renderer's screen window's height (`gfx`
    /// `+0x6B9C`; 1, or the letterbox's), and a movie playing (the script
    /// engine's `+0x504`).
    pub window_height: f32,
    pub movie: bool,
    /// The screen window's top (`gfx+0x6B98`; 0, or the letterbox's 0.125),
    /// a fraction of the screen.
    pub window_top: f32,
    /// The records board's three rows (flag 0x10, `hud_update`).
    pub board: [BoardRow; 3],
    /// The player's name on it (the first three letters, as drawn).
    pub board_name: String,
    /// The HUD option (bits 30–31 of the options word `0x535010`, the
    /// options overlay's `0lb`): 0 full, 1 minimal, 2 none.
    pub option: u32,
    /// The views drawn (the GameModule's view list `+0x10`: 2 in split
    /// screen), which pick the layout table, and the second player's view
    /// with two players (`docs/code/multiplayer.md`).
    pub views: usize,
    /// The racer the (first) view follows: 0, the game's player, but in a
    /// race of the port's `online` mod, where this machine's player rides
    /// its own slot. The progress bar's middle marker and its sides.
    pub you: usize,
    pub second: Option<SecondView>,
    /// The race's goal as the last update read it ([`Race::goal`]).
    pub goal: Option<i32>,
    /// `+0x3C8`: the big message's value (MISSION SUCCESS's money).
    pub big_value: i32,
    /// The Big Challenge under way as the last update read it.
    pub challenge: Option<Challenge>,
    /// `+0x160`–`+0x168`: the mail icon's flash: on (message 8), its
    /// pulse (a second's cycle) and its time (to 5 s).
    pub mail: (bool, f32, f32),
}

/// The second player's view in split screen: its view state (the HUD's
/// second 0x8C-byte view) and its rider's trick messages (its trick
/// object's records).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SecondView {
    pub view: View,
    pub feed: Feed,
}

/// What the HUD option's minimal (1) clears, from the flags and each
/// view's (`hud_update`, `0x1EB930`, `0x1EC184`: the mask 0xF8EF7FBF).
pub const MINIMAL_CLEARS: u32 = 0x0710_8040;

impl Default for Hud {
    fn default() -> Self {
        Hud {
            you: 0,
            flags: 0,
            big: BIG_NONE,
            big_progress: 0.0,
            clock: [0; 4],
            blink: -1.0,
            view: View::default(),
            feed: Feed::default(),
            progress: progress::Progress::default(),
            hide: 0,
            hidden: false,
            replaying: false,
            uber_hint: 0,
            hints_seen: false,
            song: song::SongBox::default(),
            skip_blink: -1.0,
            skip_text: String::new(),
            skippable: false,
            window_height: 1.0,
            movie: false,
            window_top: 0.0,
            board: Default::default(),
            board_name: String::new(),
            option: 0,
            views: 1,
            second: None,
            goal: None,
            big_value: 0,
            challenge: None,
            mail: (false, 0.0, 0.0),
        }
    }
}

impl Hud {
    /// Message 6 (`hud_message`, `0x1EC3C0`): GO, which the countdown's
    /// last tick sends (`gamestate_countdown_tick`, `0x234B40`).
    pub fn go(&mut self) {
        self.big = BIG_GO;
        self.big_progress = 0.0;
    }

    /// Messages 8 and 9 (`hud_message`, `0x1EC40C`, `0x1EC41C`): the mail
    /// flash on (a message arrived, `msgcenter_add` `0x1E3028`: on, its
    /// time 0, the pulse as it was), or off (on, pulse and time 0; the
    /// flag left as it is).
    pub fn mail_flash(&mut self, on: bool) {
        self.mail = if on { (true, self.mail.1, 0.0) } else { (false, 0.0, 0.0) };
    }

    /// Message 5 (`hud_message`, `0x1EC328`): a song started
    /// (`music_play_named`, `0x28F1A0`, sends it while the music
    /// category's scalar is above 0): the song box's flag, set when the
    /// song has a title; a new title starts the box.
    pub fn song_started(&mut self, song: song::Song) {
        self.flags &= !flags::SONG;
        if self.song.started(song) {
            self.flags |= flags::SONG;
        }
    }

    /// The song box's part of `hud_update` (`0x1EABD8`, after the flags and
    /// the blink, stopped by the pause like the rest): with its flag, laid
    /// out after the message, then its 8 s; at the end the flag cleared.
    pub fn update_song(&mut self, a: &Assets, race: &Race) {
        if race.paused || self.flags & flags::SONG == 0 {
            return;
        }
        let scale = a.layout[song::RECORD].scale;
        if !self.song.update(scale, &a.fefont, &a.hudfont) {
            self.flags &= !flags::SONG;
        }
    }

    /// `hud_update` (`0x1EA978`) for a race with one human player: the
    /// flags, the big message, the clock and the view.
    pub fn update(&mut self, race: &Race, you: &Player) {
        use flags::*;
        self.flags = BY_EVENT_TYPE.get(usize::from(race.event_type)).copied().unwrap_or(RACE_EVENT) | (self.flags & CARRIED);
        // The mode object's goal (`+0x8C`, `0x1EAA38`): the score and
        // "GOAL: %d", and not free ride's 0x100.
        self.goal = race.goal;
        if race.goal.is_some() {
            self.flags = (self.flags | SCORE | GOAL) & !0x100;
        }
        // A Big Challenge under way (`0x1EB370`): its id kept, 0x400000 set
        // and 0x80 cleared; native 98's score 0x400 (the run's score and
        // the free-ride flags 0x100 and 0x200 off), native 75's count
        // 0x800, native 81's height 0x1000, native 83's trick 0x6000.
        self.challenge.clone_from(&race.challenge);
        if let Some(c) = &race.challenge {
            self.flags = (self.flags | 0x40_0000) & !0x80;
            if c.score.is_some() {
                self.flags = (self.flags | 0x400) & !0x302;
            }
            if c.count.is_some() {
                self.flags |= 0x800;
            }
            if c.height.is_some() {
                self.flags |= 0x1000;
            }
            if c.trick.is_some() {
                self.flags |= 0x6000;
            }
        }
        // More than one rider: the position, no records board or goal.
        if race.riders > 1 {
            self.flags = (self.flags & !(RECORDS | GOAL)) | POSITION;
        }
        // By the riders' phase: positions only while racing; no clock once
        // the race has ended.
        let clock_wanted = match race.phase {
            Phase::EndRace => {
                self.flags &= !(RECORDS | GOAL);
                false
            }
            Phase::Race => true,
            Phase::Countdown => {
                self.flags &= !POSITION;
                true
            }
        };
        if clock_wanted {
            self.flags |= CLOCK;
        }
        // The HUD option at minimal (`0x1EB914`): the clock, the panels,
        // the meter and the names gone, and the trick messages' 0x4000
        // unless 0x2000 is set.
        if self.option == 1 {
            let had = self.flags;
            self.flags &= !MINIMAL_CLEARS;
            if had & 0x2000 == 0 {
                self.flags &= !0x4000;
            }
        }
        if race.over {
            self.flags &= AFTER_RACE;
        }
        // "Press X to skip"'s blink (`0x1EAB34`): while a cinematic may be
        // skipped (and no game state is pushed), 1/120 a tick round 0–1,
        // starting at 0; otherwise −1.
        self.skip_blink = if !self.skippable {
            -1.0
        } else if self.skip_blink < 0.0 {
            0.0
        } else {
            let mut b = self.skip_blink + SKIP_BLINK_STEP;
            while b > 1.0 {
                b -= 1.0;
            }
            b
        };
        // Paused (the game-state word's bit 0): nothing more.
        if race.paused {
            return;
        }
        // The big message runs a second.
        if self.big != BIG_NONE {
            if self.big_progress >= 1.0 {
                self.big = BIG_NONE;
                self.big_progress = 0.0;
            } else {
                self.big_progress = (self.big_progress + BIG_STEP).min(1.0);
            }
        }
        // The clock: the race's ticks, or with a time limit the ticks left
        // (the limit's whole seconds (× 1/60 cut to an unsigned word,
        // `0x4135E8`) × 60 less the elapsed ticks), its seconds rounded up
        // without hundredths; counting down with 10 s or less the low-time
        // blink runs (a second's cycle), held at 0.5 at zero.
        // A challenge's clock (native 76, the update's mode 2): its ticks,
        // with hundredths (0xC), counting down while its second word is
        // negative.
        let timer = race.challenge.as_ref().and_then(|c| c.timer);
        if timer.is_some() {
            self.flags |= CLOCK | HUNDREDTHS;
        }
        if clock_wanted || timer.is_some() {
            let down = timer.map_or(race.limit.is_some(), |t| t.1 < 0);
            let ticks = match (timer, race.limit) {
                (Some(t), _) => t.0,
                (None, Some(limit)) => (((limit as f32) * TICK_SECONDS) as u32 as i32).wrapping_mul(60).wrapping_sub(race.elapsed),
                (None, None) => race.elapsed,
            };
            if ticks < 1 {
                self.clock = [0; 4];
            } else {
                let mut s = (ticks as f32 * TICK_SECONDS) as i32;
                let hundredths = if self.flags & HUNDREDTHS != 0 {
                    ((ticks as f32 * TICK_SECONDS - s as f32) * 100.0) as i32
                } else {
                    if down && ticks - s * 60 > 0 {
                        s += 1;
                    }
                    0
                };
                self.clock = [s / 3600, s % 3600 / 60, s % 3600 % 60, hundredths];
            }
            self.blink = if !down || ticks > 600 {
                -1.0
            } else if ticks < 1 {
                0.5
            } else if self.blink < 0.0 {
                0.0
            } else {
                let mut b = self.blink + BLINK_STEP;
                while b > 1.0 {
                    b -= 1.0;
                }
                b
            };
        }
        // The mail flash (`0x1EB72C`): on, neither hidden nor under an
        // overlay, the flag set and the pulse on by 1/60 (wrapping past
        // 1); its time on by 1/60 to 5 s, and at 5 s it ends (on, pulse,
        // time 0 and the flag cleared).
        if self.mail.0 && !self.hidden && self.hide == 0 {
            self.flags |= flags::MAIL;
            let mut p = self.mail.1 + MAIL_STEP[0];
            if 1.0 < p {
                while 1.0 < p {
                    p -= 1.0;
                }
            }
            self.mail.1 = p;
            if MAIL_TIME <= self.mail.2 {
                self.mail = (false, 0.0, 0.0);
                self.flags &= !flags::MAIL;
            } else {
                self.mail.2 = (self.mail.2 + MAIL_STEP[1]).min(MAIL_TIME);
            }
        }
        // The records board (flag 0x10): the player's score (plus the
        // view's bonus) against the results in the order: the first result
        // it isn't below takes the player's row (once), the others the
        // records', each "%d".
        if self.flags & RECORDS != 0
            && let Some(pts) = &you.points
        {
            self.board = records_board(pts);
            self.board_name = pts.name.chars().take(3).collect();
        }
        self.update_view(you);
        // A mission's messages starting (`0x1EC0CC`): 0x1A GO; 0x1B (which
        // sets 0x400000 while it shows) MISSION SUCCESS with its money.
        if let Some(s) = self.feed.get(feed::id::MISSION_STARTED)
            && s.progress() == 0.0
        {
            (self.big, self.big_progress, self.big_value) = (BIG_GO, 0.0, 0);
        }
        if let Some(s) = self.feed.get(feed::id::MISSION_DONE) {
            let (p, money) = (s.progress(), s.points);
            self.flags |= 0x40_0000;
            if p == 0.0 {
                (self.big, self.big_progress, self.big_value) = (BIG_MISSION, 0.0, money);
            }
        }
        if self.big != BIG_NONE {
            self.flags &= !FINISH;
        }
        // The riders' distances along the radar, then (as the bar's draw
        // does, once a tick) their sides eased.
        self.progress.update(&race.racers);
        if self.progress_drawn() {
            self.progress.ease(self.you.min(race.racers.len().saturating_sub(1)), race.racers.len());
        }
    }

    /// The second view's part of `hud_update` (its step, `0x1EC178`'s
    /// loop over the views) for the second player's rider `you`, after
    /// [`Hud::update`] has set the flags.
    pub fn update_second(&mut self, you: &Player) {
        let Some(mut s) = self.second.take() else { return };
        std::mem::swap(&mut self.view, &mut s.view);
        std::mem::swap(&mut self.feed, &mut s.feed);
        // The second player's rider has no profile of its own here: its
        // hints unseen.
        let seen = std::mem::take(&mut self.hints_seen);
        self.update_view(you);
        self.hints_seen = seen;
        std::mem::swap(&mut self.view, &mut s.view);
        std::mem::swap(&mut self.feed, &mut s.feed);
        self.second = Some(s);
    }

    /// Whether the progress bar is drawn: its flag (copied to gp−0x994 at
    /// the end of `hud_update`), a radar loaded and updated since
    /// (`0x20EDE8`'s own test; `hud_draw` calls it offline).
    pub fn progress_drawn(&self) -> bool {
        !self.hidden && self.hide == 0 && self.flags & flags::PERCENT != 0 && !self.progress.fresh && self.progress.radar.is_some()
    }

    /// The view's part of the update.
    fn update_view(&mut self, you: &Player) {
        let v = &mut self.view;
        v.clear = 0;
        v.set = 0;
        v.finish = 0;
        // Over the line: the finish display and nothing else.
        if you.finished.is_some() {
            v.finish = if you.time_up { 2 } else { 1 };
            v.clear = !flags::FINISH;
            return;
        }
        // The hints off for a rider whose character has seen them
        // (`0x1EBA58`–`0x1EBA90`).
        if self.hints_seen {
            v.clear |= flags::HINTS;
        }
        // The trick messages' icons, one at a time: with the clock, a
        // checkpoint's or a challenge's split (0x29–0x2B) hides them all
        // for the view (`+0x80` gets 0x100000, `0x1EBAA8`); else off the
        // course, a named combination (while names show), another rider
        // punched down.
        let msgs = &self.feed;
        if self.flags & flags::FINISH != 0 {
            if self.flags & flags::CLOCK != 0 && [feed::id::CHECKPOINT, feed::id::SPLIT_TIME, feed::id::SPLIT_POINTS].iter().any(|&m| msgs.active(m)) {
                v.clear |= flags::FINISH;
            } else if msgs.active(feed::id::WRONG_WAY) {
                v.finish = 4;
            } else if self.flags & flags::NAMES != 0 && msgs.active(feed::id::NAMED_COMBO) {
                v.finish = 5;
            } else if msgs.active(feed::id::KNOCKDOWN) {
                v.finish = 6;
            }
        }
        // A collectable's money (message 0x31, whatever the flags,
        // `0x1EBB48`): flag 0x80 set, 0x08400031 cleared, and the icon 3
        // unless the finish's 1–3 holds it.
        if msgs.active(feed::id::COLLECT) {
            v.set |= 0x80;
            v.clear |= 0x0840_0031;
            if v.finish == 0 || v.finish >= 4 {
                v.finish = 3;
            }
        }
        // No trick names while down or just recovered.
        if msgs.active(feed::id::RECOVER) || msgs.active(feed::id::RECOVERED) {
            v.clear |= flags::NAMES;
        }
        // The race position: a flash when it changes (fast unless now first),
        // a pulse while first.
        if self.flags & flags::POSITION == 0 {
            if v.last_place >= 0 {
                v.flash = -1.0;
                v.last_place = -1;
                v.pulse = -1.0;
            }
        } else {
            let place = you.place as i32;
            if v.last_place >= 0 {
                if v.flash >= 0.0 {
                    let step = if place != 0 { FLASH_STEP } else { FLASH_STEP_FIRST };
                    v.flash = if v.flash >= 1.0 { -1.0 } else { (v.flash + step).min(1.0) };
                }
                if v.last_place != place {
                    v.flash = 0.0;
                }
            }
            v.last_place = place;
            if place != 0 {
                v.pulse = -1.0;
            } else if v.pulse < 0.0 {
                v.pulse = 0.0;
            } else {
                v.pulse += PULSE_STEP;
                while v.pulse > 2.0 {
                    v.pulse -= 2.0;
                }
            }
        }
        // The trick level's colour by its level, and its pulse, quicker as
        // its timer runs out.
        match self.feed.get(feed::id::LEVEL_TIMER) {
            None => v.level_pulse = -1.0,
            Some(r) => {
                v.level_colour = LEVEL_COLOURS[match r.value {
                    ..5 => 0,
                    5..10 => 1,
                    10 => 2,
                    _ => 3,
                }];
                let p = r.progress();
                if p == 1.0 {
                    v.level_pulse = -1.0;
                    self.uber_hint = 1 - self.uber_hint;
                } else {
                    if v.level_pulse < 0.0 {
                        v.level_pulse = 1.0;
                    } else {
                        v.level_pulse += LEVEL_PULSE[2] / ((1.0 - p) * LEVEL_PULSE[1] + LEVEL_PULSE[0]);
                        while v.level_pulse > 2.0 {
                            v.level_pulse -= 2.0;
                        }
                    }
                    if ![feed::id::NAME, feed::id::RECOVERED, feed::id::RECOVER].iter().any(|&m| self.feed.active(m)) {
                        v.set |= flags::UBER_HINT;
                    }
                }
            }
        }
        // Message 10's pulse: from a half, round and round while it shows.
        if self.feed.get(feed::id::LETTERS).is_none() {
            v.letters_pulse = -1.0;
        } else if v.letters_pulse < 0.0 {
            v.letters_pulse = 0.5;
        } else {
            v.letters_pulse += LETTERS_PULSE;
            while 1.0 < v.letters_pulse {
                v.letters_pulse -= 1.0;
            }
        }
        // Message 1's stars: a pulse each time their count changes.
        match self.feed.get(feed::id::POINTS) {
            Some(s) => {
                if v.stars_pulse >= 0.0 {
                    v.stars_pulse = if 1.0 <= v.stars_pulse { -1.0 } else { (v.stars_pulse + STARS_PULSE).min(1.0) };
                }
                if v.stars >= 0 && v.stars != s.value {
                    v.stars_pulse = 0.0;
                }
                v.stars = s.value;
            }
            None => {
                if v.stars >= 0 {
                    v.stars_pulse = -1.0;
                    v.stars = -1;
                }
            }
        }
        // The goal (`0x1EC014`): with "GOAL: %d" shown, its pop runs a
        // second (1/60 a tick, gp−0x5708) from the tick the rider's score
        // first reaches the target (signed), which marks it met; a met
        // goal the score has fallen below again is cleared. Without the
        // flag, a met goal is cleared once the mode object has no goal
        // (`+0x8C`).
        if self.flags & flags::GOAL != 0 {
            let target = self.goal.unwrap_or(0);
            if v.goal_pop >= 0.0 {
                v.goal_pop = if 1.0 <= v.goal_pop { -1.0 } else { (v.goal_pop + GOAL_STEP).min(1.0) };
            } else if !v.goal_met {
                if you.score >= target {
                    (v.goal_pop, v.goal_met) = (0.0, true);
                }
            } else if you.score < target {
                (v.goal_pop, v.goal_met) = (-1.0, false);
            }
        } else if v.goal_met && self.goal.is_none() {
            (v.goal_pop, v.goal_met) = (-1.0, false);
        }
        // The HUD option at minimal: the view's flags masked as the HUD's
        // (`0x1EC178`; not for a finished rider, which skips here).
        if self.option == 1 {
            v.set &= !MINIMAL_CLEARS;
            v.clear |= MINIMAL_CLEARS;
        }
    }

    /// The flags as the view draws with them.
    pub fn view_flags(&self) -> u32 {
        (self.flags & !self.view.clear) | self.view.set
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn race(phase: Phase, elapsed: i32) -> Race {
        Race { phase, to_start: 0, elapsed, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None }
    }

    #[test]
    fn the_mail_flash_runs_five_seconds_unless_hidden() {
        let mut h = Hud::default();
        h.mail_flash(true);
        h.hide = 1;
        h.update(&race(Phase::Race, 0), &Player::default());
        assert_eq!((h.flags & flags::MAIL, h.mail.2), (0, 0.0));
        h.hide = 0;
        for _ in 0..300 {
            h.update(&race(Phase::Race, 0), &Player::default());
            assert_ne!(h.flags & flags::MAIL, 0);
        }
        // Its time held at 5 s, then the next tick ends it.
        assert_eq!(h.mail.2, 5.0);
        h.update(&race(Phase::Race, 0), &Player::default());
        assert_eq!((h.mail.0, h.flags & flags::MAIL), (false, 0));
    }

    #[test]
    fn the_clock_counts_the_race() {
        let mut h = Hud::default();
        h.update(&race(Phase::Race, 3723 * 60 + 59), &Player::default());
        assert_eq!(h.clock, [1, 2, 3, 0]);
        assert_ne!(h.flags & flags::CLOCK, 0);
        assert_ne!(h.flags & flags::POSITION, 0);
        // No positions in the countdown; nothing but the finish once over.
        h.update(&race(Phase::Countdown, 0), &Player::default());
        assert_eq!(h.flags & flags::POSITION, 0);
        h.update(&Race { over: true, ..race(Phase::EndRace, 100) }, &Player { finished: Some(100), ..Default::default() });
        assert_eq!(h.view_flags() & !flags::CARRIED, flags::FINISH);
        assert_eq!(h.view.finish, 1);
    }

    #[test]
    fn the_records_board_puts_the_player_in_once() {
        let p = Points { score: 5000, bonus: 0, results: vec![0, 9000, 4000, 3000, 2000, 1000], order: vec![1, 2, 3, 4, 5, 0], slot: 0, name: "Zoe".into() };
        let rows = records_board(&p);
        let texts: Vec<(bool, &str)> = rows.iter().map(|r| (r.player, r.text.as_str())).collect();
        assert_eq!(texts, [(false, "9000"), (true, "5000"), (false, "4000")]);
        // Equal to a record, the player goes above it.
        let rows = records_board(&Points { score: 9000, ..p.clone() });
        assert!(rows[0].player && rows[1].text == "9000");
    }

    /// A points challenge's goal: the score and "GOAL" shown (not 0x100);
    /// the pop runs a second from the tick the score reaches the target,
    /// then the goal stays met.
    #[test]
    fn a_points_challenges_goal_pops_once_met() {
        let mut h = Hud::default();
        let jam = Race { riders: 1, event_type: 9, limit: Some(43_200), goal: Some(130_000), ..race(Phase::Race, 60) };
        let you = |score| Player { score, ..Default::default() };
        h.update(&jam, &you(1_000));
        assert_eq!(h.flags & !flags::CARRIED, 0x1530C026);
        assert_eq!((h.view.goal_met, h.view.goal_pop), (false, -1.0));
        h.update(&jam, &you(130_000));
        assert_eq!((h.view.goal_met, h.view.goal_pop), (true, 0.0));
        let mut ticks = 0;
        while h.view.goal_pop < 1.0 {
            h.update(&jam, &you(130_000));
            ticks += 1;
        }
        assert!((59..=61).contains(&ticks), "{ticks}");
        h.update(&jam, &you(130_000));
        assert_eq!((h.view.goal_met, h.view.goal_pop), (true, -1.0));
        // A time challenge: no goal, the clock and the score's word alone.
        let mut h = Hud::default();
        h.update(&Race { riders: 1, event_type: 6, limit: Some(48_000), ..race(Phase::Race, 60) }, &you(0));
        assert_eq!(h.flags & !flags::CARRIED, 0x1530C006);
    }

    #[test]
    fn a_trick_events_clock_counts_down_and_blinks() {
        let mut h = Hud::default();
        // Big air, alone: score, clock and records; no position.
        let big_air = |elapsed| Race { riders: 1, event_type: 3, limit: Some(3600), ..race(Phase::Race, elapsed) };
        h.update(&big_air(61), &Player::default());
        assert_eq!(h.flags & !flags::CARRIED, 0x1530C016);
        // 3,539 ticks left: 58.98 s, shown rounded up.
        assert_eq!(h.clock, [0, 0, 59, 0]);
        assert_eq!(h.blink, -1.0);
        // At 10 s the blink starts, then steps a 60th a tick.
        h.update(&big_air(3000), &Player::default());
        assert_eq!((h.clock, h.blink), ([0, 0, 10, 0], 0.0));
        h.update(&big_air(3001), &Player::default());
        assert_eq!(h.blink, 0.016666668);
        h.update(&big_air(3600), &Player::default());
        assert_eq!((h.clock, h.blink), ([0; 4], 0.5));
    }

    #[test]
    fn go_lasts_a_second() {
        let mut h = Hud::default();
        h.go();
        let mut ticks = 0;
        while h.big == BIG_GO {
            h.update(&race(Phase::Race, ticks), &Player::default());
            ticks += 1;
        }
        // 60 ticks to reach 1 (or 61, by the sum's rounding), one more to end.
        assert!((61..=62).contains(&ticks), "{ticks}");
    }

    #[test]
    fn a_new_place_flashes() {
        let mut h = Hud::default();
        let r = race(Phase::Race, 10);
        h.update(&r, &Player { place: 2, ..Default::default() });
        assert_eq!((h.view.last_place, h.view.flash), (2, -1.0));
        h.update(&r, &Player { place: 1, ..Default::default() });
        assert_eq!(h.view.flash, 0.0);
        h.update(&r, &Player { place: 1, ..Default::default() });
        assert_eq!(h.view.flash, FLASH_STEP);
        // First: the pulse starts.
        h.update(&r, &Player { place: 0, ..Default::default() });
        assert_eq!(h.view.pulse, 0.0);
    }
}
