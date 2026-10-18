//! The event select's map (`cFEStateEventSelect`, id 19; the overlays' map
//! object `0x200748`–`0x2066D8`, `docs/code/frontend.md`, *The event
//! select*): the peak list, a peak's modes and a mode's events on the
//! `Map` screen, and the event chosen written into NewRace.
//!
//! Ported for the front end's map (the map's mode gp−0xB5C = 0, set by the
//! flow), Next Event's (mode 1) and the transport's (modes 2–4: the pause
//! menu's, after an event's results, after free ride's): the confirm popup,
//! the events the career shuts, the entry gone to, the info page (Square)
//! and the goals' pages (the medals, the big challenges and collectibles,
//! the money) are ported (`docs/code/frontend.md`, *The info page*).

use crate::fe_async::AsyncTextures;
use crate::ui::{Ctx, Screen, flag};

/// An event record (`0x43D550`, 100 bytes; `docs/code/backend.md`): its
/// name (`+0x04`, what `0x144C60` returns), its code (`+0x34`, the name of
/// its section and of its location in the stream index) and its peak
/// (`+0x54`). 22 is the debug track.
pub const EVENTS: [(&str, &str, u8); 23] = [
    ("Snow Jam", "ARA1", 0),
    ("Metro-City", "BRA2", 0),
    ("Ruthless Ridge", "CRA3", 1),
    ("Intimidator", "DRA4", 1),
    ("Gravitude", "ERA5", 2),
    ("R&B", "ASS1", 0),
    ("Style Mile", "DSS2", 1),
    ("Kick Doubt", "ESS3", 2),
    ("Crow's Nest", "ABA1", 0),
    ("Launch Time", "CBA2", 1),
    ("Much-2-Much", "EBA3", 2),
    ("The Junction", "BHP1", 0),
    ("Schizophrenia", "CHP2", 1),
    ("Perpendiculous", "EHP3", 2),
    ("Happiness", "ABC1", 0),
    ("Ruthless", "DBC2", 1),
    ("The Throne", "EBC3", 2),
    ("Green Base Station", "A", 0),
    ("Blue Base Station", "B", 0),
    ("Yellow Mid Station", "C", 1),
    ("Red Mid Station", "D", 1),
    ("Black Top Station", "E", 2),
    ("Debug Track", "dbg", 0),
];

/// `wstr_sprintf` as the map uses it: each `%d`, `%s` or `%S` in turn
/// takes the next argument.
pub(crate) fn printf(f: &str, args: &[String]) -> String {
    let mut out = String::new();
    let mut rest = f;
    let mut args = args.iter();
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.chars().next() {
            Some('d' | 's' | 'S') => {
                out.push_str(args.next().map_or("", String::as_str));
                rest = &tail[1..];
            }
            Some('%') => {
                out.push('%');
                rest = &tail[1..];
            }
            _ => {
                out.push('%');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// An event's name (`0x144C60`); none past the table (23, the map's
/// unused entries).
pub fn event_name(event: u8) -> &'static str {
    EVENTS.get(usize::from(event)).map_or("", |e| e.0)
}

/// A map entry (0x6C bytes): `+0x00` the event, `+0x04` the kind, `+0x08`
/// the event type, `+0x0C` left out of the front end's map (the
/// challenges and the stations), `+0x10` named by its event, `+0x14` a
/// name of its own, `+0x32` its help's string key, `+0x55` the path drawn
/// for it on the peak's picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub event: u8,
    pub kind: u8,
    pub event_type: u8,
    pub hidden: bool,
    pub named: bool,
    #[serde(deserialize_with = "ssx3_formats::wire::static_str")]
    pub name: ssx3_formats::wire::Name,
    #[serde(deserialize_with = "ssx3_formats::wire::static_str")]
    pub help: ssx3_formats::wire::Name,
    #[serde(deserialize_with = "ssx3_formats::wire::static_str")]
    pub path: ssx3_formats::wire::Name,
}

#[allow(clippy::too_many_arguments)]
const fn e(event: u8, kind: u8, event_type: u8, hidden: bool, named: bool, name: &'static str, help: &'static str, path: &'static str) -> Entry {
    Entry { event, kind, event_type, hidden, named, name, help, path }
}

/// The races of each peak (`0x477E10`, 4 entries of 0x6C per peak).
pub const RACE: [[Entry; 4]; 3] = [
    [e(0, 0, 0, false, true, "", "kT_HELPARA1", "ara1path"), e(1, 0, 0, false, true, "", "kT_HELPBRA2Blah", "bra0path"), e(14, 5, 4, false, false, "", "", "abc1path"), e(14, 5, 6, true, false, "", "", "peak1racepath")],
    [e(2, 0, 0, false, true, "", "kT_HELPCRA3", "cra3path"), e(3, 0, 0, false, true, "", "kT_HELPDRA4", "dra4path"), e(15, 5, 4, false, false, "", "", "dbc2path"), e(15, 5, 7, true, false, "", "", "peak2racepath")],
    [e(4, 0, 0, false, true, "", "kT_HELPERA5", "era5path"), e(16, 5, 4, false, false, "", "", "ebc3path"), e(16, 5, 8, true, false, "", "", "peak3racepath"), e(23, 7, 14, true, false, "DONOTUSE", "DONOTUSE", "")],
];

/// The freestyle events (`0x478320`, 5 per peak).
pub const FREESTYLE: [[Entry; 5]; 3] = [
    [e(5, 1, 1, false, true, "", "kT_HELPASS1", "ass1path"), e(8, 2, 3, false, true, "", "kT_HELPABA1", "aba1path"), e(11, 3, 2, false, true, "", "kT_HELPBHP1", "bhp1path"), e(14, 6, 5, false, false, "Happiness Jam", "", "abc1path"), e(14, 6, 9, true, false, "", "", "peak1fspath")],
    [e(6, 1, 1, false, true, "", "kT_HELPDSS2", "dss2path"), e(9, 2, 3, false, true, "", "kT_HELPCBA2", "cba2path"), e(12, 3, 2, false, true, "", "kT_HELPCHP2", "chp2path"), e(15, 6, 5, false, false, "Ruthless Jam", "", "dbc2path"), e(15, 6, 10, true, false, "", "", "peak2fspath")],
    [e(7, 1, 1, false, true, "", "kT_HELPESS3", "ess3path"), e(10, 2, 3, false, true, "", "kT_HELPEBA3", "eba3path"), e(13, 3, 2, false, true, "", "kT_HELPEHP3", "ehp3path"), e(16, 6, 5, false, false, "Throne Jam", "", "ebc3path"), e(16, 6, 11, true, false, "", "", "peak3fspath")],
];

/// The free ride places (`0x478978`, 8 per peak): free ride (kind 4, type
/// 12) from an event's course or a station.
pub const FREERIDE: [[Entry; 8]; 3] = [
    [
        e(14, 4, 12, false, true, "", "kT_HELPABC1", "abc1path"),
        e(17, 4, 12, true, false, "Green Station", "", ""),
        e(5, 4, 12, false, true, "", "kT_HELPASS1", "ass1path"),
        e(0, 4, 12, false, true, "", "kT_HELPARA1", "ara1path"),
        e(8, 4, 12, false, true, "", "kT_HELPABA1", "aba1path"),
        e(18, 4, 12, true, false, "Blue Station", "", ""),
        e(1, 4, 12, false, true, "", "kT_HELPBRA2Blah", "bra0path"),
        e(11, 4, 12, false, true, "", "kT_HELPBHP1", "bhp1path"),
    ],
    [
        e(19, 4, 12, true, false, "Yellow Station", "", ""),
        e(2, 4, 12, false, true, "", "kT_HELPCRA3", "cra3path"),
        e(9, 4, 12, false, true, "", "kT_HELPCBA2", "cba2path"),
        e(12, 4, 12, false, true, "", "kT_HELPCHP2", "chp2path"),
        e(15, 4, 12, false, true, "", "kT_HELPDBC2", "dbc2path"),
        e(20, 4, 12, true, false, "Red Station", "", ""),
        e(6, 4, 12, false, true, "", "kT_HELPDSS2", "dss2path"),
        e(3, 4, 12, false, true, "", "kT_HELPDRA4", "dra4path"),
    ],
    [
        e(16, 4, 12, false, true, "", "kT_HELPEBC3", "ebc3path"),
        e(21, 4, 12, true, false, "Black Station", "", ""),
        e(4, 4, 12, false, true, "", "kT_HELPERA5", "era5path"),
        e(10, 4, 12, false, true, "", "kT_HELPEBA3", "eba3path"),
        e(13, 4, 12, false, true, "", "kT_HELPEHP3", "ehp3path"),
        e(7, 4, 12, false, true, "", "kT_HELPESS3", "ess3path"),
        e(23, 7, 14, true, true, "DONOTUSE", "DONOTUSE", ""),
        e(23, 7, 14, true, true, "DONOTUSE", "DONOTUSE", ""),
    ],
];

/// The entries of a mode (0 race, 1 freestyle, 2 free ride) on a peak.
pub fn entries(peak: usize, mode: usize) -> &'static [Entry] {
    let p = peak.min(2);
    match mode {
        0 => &RACE[p],
        1 => &FREESTYLE[p],
        _ => &FREERIDE[p],
    }
}

/// `0x2003D0(peak, item, mode)`: an entry by peak, item and mode; any other
/// mode gives the first race.
pub fn entry(peak: usize, item: usize, mode: usize) -> Option<Entry> {
    if mode > 2 {
        return Some(RACE[0][0]);
    }
    entries(peak, mode).get(item).copied()
}

/// The item colours (`0x4C8528`–`0x4C8558`, the module's static
/// constructor `0x212830`), A, R, G, B: focused (`0x208420`, either way
/// white) and not (`0x208480`, black), the same open or shut.
const FOCUSED: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const UNFOCUSED: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

/// The paths' colours (`0x2066D8`, gp−0x5520… and gp−0x5514…): lit and
/// not.
const PATH_LIT: [f32; 4] = [1.0, 0.890_196_14, 0.164_705_89, 0.035_294_12];
const PATH_DIM: [f32; 4] = [1.0, 0.870_588_3, 0.517_647_1, 0.133_333_34];

/// Each peak's paths on its picture (`0x470FE8`, `0x471060`, `0x4710C8`).
const PEAK_PATHS: [&[&str]; 3] = [
    &["abc1path", "ass1path", "ara1path", "aba1path", "bra0path", "bhp1path"],
    &["cra3path", "cba2path", "chp2path", "dbc2path", "dss2path", "dra4path"],
    &["ebc3path", "era5path", "eba3path", "ehp3path", "ess3path"],
];

/// The map's pictures in `data/ui/mapgfx.big` (open as the bigfile, `|`):
/// the mountain's (gp−0x1700) and each peak's (`0x440E58`).
const MOUNTAIN_PICTURE: &str = "|map_mtn";
const PEAK_PICTURES: [&str; 3] = ["|map_peakA", "|map_peakB", "|map_peakC"];

/// The picture's fade a tick (gp−0x5530).
const FADE_STEP: f32 = 0.1;

/// The 14 menus `0x2030E8` puts away before showing a level's.
const MENUS: [&str; 14] = [
    "SP_PeakList",
    "SPG_Peak1Goals",
    "SPG_Peak2Goals",
    "SPG_Peak3Goals",
    "Peak1RaceLocations",
    "Peak1FreestyleLocations",
    "Peak1FreerideLocations",
    "Peak2RaceLocations",
    "Peak2FreestyleLocations",
    "Peak2FreerideLocations",
    "Peak3RaceLocations",
    "Peak3FreestyleLocations",
    "Peak3FreerideLocations",
    "ConfirmMenu",
];

const MODE_NAMES: [&str; 3] = ["Race", "Freestyle", "Freeride"];

/// The map's globals (gp−0xB5C…gp−0xB4C), kept across states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Globals {
    /// gp−0xB5C: the map's mode (0 the front end; 1–4 the pause menu's
    /// transport).
    pub mode: u32,
    /// gp−0xB58: come back to (from the rules): the level kept.
    pub back: bool,
    /// gp−0xB54: the level shown: 0 the peaks, 1 a peak's modes, 2 a mode's
    /// events.
    pub level: u32,
    /// gp−0xB50: the mode chosen (0 race, 1 freestyle, 2 free ride, 3
    /// earnings).
    pub category: u32,
    /// gp−0xB4C: the peak chosen (0–2).
    pub peak: u32,
}

/// What the career says the map may offer (the character save: the
/// career in memory's, a new career's without a profile).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Career {
    /// Peaks 2 and 3 shut (`player_peak_locked`, `0x146008`: the record's
    /// `+0x278` bits 12 and 13, which a new career sets).
    pub peak_locked: [bool; 2],
    /// The player's character's flags (the record's `+0x278`, 64 bits;
    /// `charsave_reset` sets bits 6–19), which shut the challenges on the
    /// map in modes 2 and up (`map_event_shut`, `0x200D48`).
    pub flags: u64,
    /// The events the player has started a game at in World Circuit (the
    /// record's `+0xACC`, a bit per event: `player_event_mark` from state
    /// 10's leave), which `player_event_new` (`0x145D38`) reads.
    pub events_done: u32,
    /// What the info page's goals read (`map_peak_list_details`): the best
    /// medal of each race and freestyle entry (`reward_medal`, `0x158980`,
    /// 0xFF none) by the tables [`RACE`] and [`FREESTYLE`]; each peak's four
    /// paths done (`reward_path_done`); each peak's big challenges done and
    /// in all (`0x154450`, `0x1543D8`), its collectibles found and in all
    /// (`0x153630`, `0x153400`), the four tiers of each (`0x158900`,
    /// `0x1588E0`: `0x45AC38`, `0x45AC08`, 0 the best), its earnings goal
    /// (`0x158920`) and the lifetime earnings (`econ_rider_earned`); the
    /// eight career-best levels summed (`score_best_level_of`).
    pub race_medals: [[u8; 4]; 3],
    pub freestyle_medals: [[u8; 5]; 3],
    pub paths_done: [[bool; 4]; 3],
    pub challenges: [(i32, i32); 3],
    pub collectibles: [(i32, i32); 3],
    pub challenge_tiers: [[i32; 4]; 3],
    pub collectible_tiers: [[i32; 4]; 3],
    pub earnings: [u32; 3],
    pub earned: u32,
    pub best_levels: i32,
}

impl Default for Career {
    fn default() -> Career {
        Career {
            peak_locked: [true, true],
            flags: 0xF_FFC0,
            events_done: 0,
            race_medals: [[0xFF; 4]; 3],
            freestyle_medals: [[0xFF; 5]; 3],
            paths_done: [[false; 4]; 3],
            challenges: [(0, 0); 3],
            collectibles: [(0, 0); 3],
            challenge_tiers: [[0; 4]; 3],
            collectible_tiers: [[0; 4]; 3],
            earnings: [0; 3],
            earned: 0,
            best_levels: 0,
        }
    }
}

/// The info page's weights of the mountain's completion
/// (`map_peak_list_details`, gp−0x552C, gp−0x5528, gp−0x5524): 1/14 a gold,
/// 1/12 a rival or peak challenge, 1/24 a career-best level.
const PER_GOLD: f32 = 0.071_428_575;
const PER_CHALLENGE: f32 = 0.083_333_336;
const PER_LEVEL: f32 = 0.041_666_668;

impl Career {
    /// `reward_medal` for (type, event), as the tables hold it.
    pub fn medal(&self, event_type: u8, event: u8) -> u8 {
        for p in 0..3 {
            for (k, e) in RACE[p].iter().enumerate() {
                if e.event_type == event_type && e.event == event {
                    return self.race_medals[p][k];
                }
            }
            for (k, e) in FREESTYLE[p].iter().enumerate() {
                if e.event_type == event_type && e.event == event {
                    return self.freestyle_medals[p][k];
                }
            }
        }
        0xFF
    }

    /// `map_event_shut` (`0x200D48`): an event of a type on a peak shut by
    /// the career, only in the map's modes 2 and up: the rival time
    /// challenge (type 4) by bit 6 + the peak (`career_challenge_locked`,
    /// `0x1464D0`, with 1), the rival points challenge (5) by bit 9 + the
    /// peak (with 0), the peak challenges (6–11) by bit 14 + type − 6
    /// (`career_peak_challenge_locked`, `0x146A70`); nothing else.
    pub fn event_shut(&self, mode: u32, event_type: u8, peak: usize) -> bool {
        if mode < 2 {
            return false;
        }
        let bit = match event_type {
            4 if peak < 3 => 6 + peak,
            5 if peak < 3 => 9 + peak,
            6..=11 => 14 + usize::from(event_type - 6),
            _ => return false,
        };
        self.flags >> bit & 1 != 0
    }
}

/// The event written into NewRace (`0x2018F0`'s choice on the events).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Chosen {
    pub event: u8,
    pub kind: u8,
    pub event_type: u8,
}

/// The map object (`+0x48` of the state, 0x2F4 bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Map {
    /// `+0x00`: the info page shown rather than the map (Square, modes
    /// 2 and up).
    pub info: bool,
    /// `+0x04`–`+0x0C`: each peak open.
    pub peaks: [bool; 3],
    /// `+0x10`–`+0x1C`: each mode open (race, freestyle, free ride,
    /// earnings).
    pub modes: [bool; 4],
    /// `+0x20`: each event open, by peak, mode and item (`+0x20 + peak ×
    /// 0x60 + mode × 0x20 + item × 4`).
    pub events: [[[bool; 8]; 3]; 3],
    /// `+0x2CC`: the confirm popup up (modes 2 and up).
    pub popup: bool,
    /// `+0x2D4`: the picture asked for (0 none, 1 the mountain, 2 + the
    /// peak).
    pub asked: u32,
    /// `+0x2D8`: the async slot (`0x1A3C28`; none when all are busy).
    pub slot: Option<usize>,
    /// `+0x2DC`: the picture loaded; `+0x2E0` its fade.
    pub picture: bool,
    pub fade: f32,
    /// The FEModule's async loader (`+0x11C`), lent to the map while one
    /// of its routines runs (`FeOwner::map_do`).
    pub textures: AsyncTextures,
    /// `+0x2F0`: done (the flow told).
    pub done: bool,
    /// Elements to (de)activate once the routine that asked returns (the
    /// game's calls happen last in `0x2030E8`, so the order holds).
    pub acts: Vec<(usize, bool)>,
    /// UI sounds asked for (`FEUISound` 4 refused, 6 accepted).
    pub sounds: Vec<u32>,
    /// The event chosen, once.
    pub chosen: Option<Chosen>,
    /// `+0x260`: the entry the confirm popup is about (modes 2 and up).
    pub entry: Option<Entry>,
    /// The confirm popup's Yes in modes 2 and up: the entry to go to,
    /// once (`map_event`'s transport; the flow does the rest).
    pub transport: Option<Entry>,
    /// Back at the peaks in mode 3 (after a free ride's results): the
    /// state's `+0x08` set and `+0x18` the event raced (the transport's
    /// own event: back where it was), once.
    pub stay: bool,
    /// The career the map was set up with.
    pub career: Career,
}

/// An owner that takes no events.
struct Quiet;

impl crate::ui::Owner for Quiet {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

fn find(s: &Screen, name: &str) -> Option<usize> {
    s.find_name(name)
}

/// `uistate_hide_object` (`0x39E408`) and `0x39E498`: an object drawn or
/// not by name (all of them are on `Map`).
fn draw(s: &mut Screen, name: &str, on: bool) {
    if let Some(k) = find(s, name) {
        s.set_drawn(k, on);
    }
}

fn key(s: &mut Screen, name: &str, key: &str) {
    if let Some(k) = find(s, name) {
        s.set_text_key(k, ssx3_formats::lui::name_hash(key));
    }
}

fn menu_selected(s: &Screen, name: &str) -> u8 {
    match find(s, name).map(|k| &s.elements[k].data) {
        Some(crate::ui::Data::Menu(m)) => m.selected,
        _ => 0,
    }
}

impl Map {
    /// The map object's setup (`0x200748`) after its constructor
    /// (`0x200700`: nothing outside modes 2 and up).
    pub fn new(ctx: &Ctx, s: &mut Screen, g: &mut Globals, career: &Career, textures: &mut AsyncTextures) -> Map {
        let mut m = Map {
            info: false,
            peaks: [true; 3],
            modes: [true; 4],
            events: [[[false; 8]; 3]; 3],
            popup: false,
            asked: 0,
            slot: None,
            picture: false,
            fade: 0.0,
            textures: std::mem::take(textures),
            done: false,
            acts: Vec::new(),
            sounds: Vec::new(),
            chosen: None,
            entry: None,
            transport: None,
            stay: false,
            career: *career,
        };
        // Modes 1, 3 and 4 call `0x20D158` (the transport's).
        if g.mode != 0 || !g.back {
            g.level = 0;
        }
        m.set_info(s, false);
        // `+0x2D0` −1, `+0x2D4` 0, `+0x2D8` an async slot; `MapPic` off.
        m.slot = m.textures.free_slot();
        draw(s, "MapPic", false);
        m.done = false;
        m.open_peaks(career);
        m.open_modes(g);
        m.titles(ctx, s, g);
        m.ask_picture(g);
        m.popup_show(ctx, s, g);
        *textures = std::mem::take(&mut m.textures);
        if g.mode >= 2 {
            // `0x203D88` (its mountain's and goals' pages aren't ported),
            // `feart` hidden, `title_title` shown.
            m.peak_list_details(ctx, s, g);
            draw(s, "feart", false);
            draw(s, "title_title", true);
        } else {
            for name in ["femaptab back", "maptab"] {
                draw(s, name, false);
            }
            if g.mode == 0 {
                draw(s, "pdaart", false);
            } else {
                for name in ["pdatitle", "pdabuttons", "locktab1", "locktab2"] {
                    draw(s, name, false);
                }
            }
        }
        if g.mode == 4 {
            for name in ["pdabtext2", "pdaps2tri", "pdaxbb", "pdangcb"] {
                draw(s, name, false);
            }
        }
        for name in [
            "PEAKno",
            "pdaPEAKno back",
            "fePEAKno back",
            "SP_GameInfo",
            "HelpText",
            "peak1outline",
            "peak2outline",
            "peak3outline   ",
            "P1you are here",
            "P2you are here",
            "P3you are here",
            "SP_InfoDataTitle",
        ] {
            draw(s, name, false);
        }
        m
    }

    /// `0x203D00`: the info page on or off, and `maptab text` says which
    /// the button shows.
    fn set_info(&mut self, s: &mut Screen, on: bool) {
        self.info = on;
        key(s, "maptab text", if on { "kT_BTNShowMap" } else { "kT_BTNShowInfo" });
    }

    /// `0x201798`: peak 1 open; peaks 2 and 3 as the career says (in
    /// Multiplayer, shut only when both players' careers have them shut).
    fn open_peaks(&mut self, career: &Career) {
        self.peaks = [true, !career.peak_locked[0], !career.peak_locked[1]];
    }

    /// `0x201768`: race and freestyle open; free ride only outside the
    /// front end's map (modes 2 and up); earnings shut.
    fn open_modes(&mut self, g: &Globals) {
        self.modes = [true, true, g.mode >= 2, false];
    }

    /// `0x200A18` (the state's `+0x94` on `SP_PeakList`): the menu on Peak 1
    /// (item 2: the list runs Peak 3, Peak 2, Peak 1, Mountain) on the
    /// front end's map, else on the race's event's peak.
    pub fn peak_list_item(g: &Globals, event_peak: u8) -> u8 {
        if g.mode < 2 { 2 } else { 2u8.saturating_sub(event_peak) }
    }

    /// `0x200AB8`, the transition in (`+0x3C`): entering again, the level
    /// shown, the lists filled, the event's details and the info page.
    pub fn transition_in(&mut self, ctx: &Ctx, s: &mut Screen, g: &mut Globals, again: bool) {
        if again {
            self.show_level(ctx, s, g, g.level);
            self.fill(s, g);
            self.event_details(s, g);
            let info = self.info;
            self.set_info(s, info);
        }
    }

    /// `0x200B08`, the start (`+0x34`): the level shown; the overlay music
    /// (`music_overlay_start`, not ported).
    pub fn start(&mut self, ctx: &Ctx, s: &mut Screen, g: &mut Globals) {
        self.show_level(ctx, s, g, g.level);
    }

    /// `0x2030E8`: every menu put away and hidden, then the level's shown
    /// and active, with the title.
    pub fn show_level(&mut self, ctx: &Ctx, s: &mut Screen, g: &mut Globals, level: u32) {
        self.set_info(s, false);
        g.level = level;
        for name in MENUS {
            if let Some(k) = find(s, name) {
                self.acts.push((k, false));
                s.set_drawn(k, false);
            }
        }
        if self.popup {
            // The confirm popup (modes 2 and up): `Locks` hidden,
            // `ConfirmMenu` shown and active (its No hidden and passed over
            // only with `+0x2D0` at 1, which nothing sets).
            draw(s, "Locks", false);
            if let Some(k) = find(s, "ConfirmMenu") {
                s.set_drawn(k, true);
                self.acts.push((k, true));
            }
            return;
        }
        let peak_name = |p: u32| format!("SPG_Peak{}Goals", p.min(2) + 1);
        match level {
            1 => {
                self.peak_details(ctx, s, g);
                if let Some(k) = find(s, &peak_name(g.peak)) {
                    s.elements[k].set(flag::DOWN, true);
                    s.set_drawn(k, true);
                    self.acts.push((k, true));
                }
                if g.mode < 2 {
                    key(s, "title_title", "kT_FEHelpSelectMode");
                }
            }
            2 => {
                let menu = if g.peak <= 2 && g.category <= 2 { Some(format!("Peak{}{}Locations", g.peak + 1, MODE_NAMES[g.category as usize])) } else { None };
                if let Some(k) = menu.and_then(|n| find(s, &n)) {
                    s.elements[k].set(flag::DOWN, true);
                    s.set_drawn(k, true);
                    self.acts.push((k, true));
                }
                if g.mode < 2 {
                    key(s, "title_title", "kT_240SelectEvent");
                }
            }
            0 => {
                self.peak_list_details(ctx, s, g);
                if let Some(k) = find(s, "SP_PeakList") {
                    s.elements[k].set(flag::DOWN, true);
                    self.acts.push((k, true));
                    s.set_drawn(k, true);
                }
                if g.mode < 2 {
                    key(s, "title_title", "kT_240SelectPeak");
                }
            }
            _ => {}
        }
    }

    /// `0x200E30`: the lists' items given their values, colours and names,
    /// and which events are open.
    pub fn fill(&mut self, s: &mut Screen, g: &Globals) {
        for (name, value, open) in [("Peak3", 2, self.peaks[2]), ("Peak2", 1, self.peaks[1]), ("Peak1", 0, self.peaks[0]), ("Mountain", 3, false)] {
            if let Some(k) = find(s, name) {
                s.elements[k].value = value;
                colour(s, k, false, open);
            }
        }
        for p in 1..=3 {
            for (i, mode) in ["Race", "Freestyle", "Freeride", "Earnings"].iter().enumerate() {
                let Some(k) = find(s, &format!("Peak{p}{mode}Goal")) else { continue };
                s.elements[k].value = i as u32;
                colour(s, k, false, self.modes[i]);
                // Free ride and earnings are left out of the front end's map.
                if i >= 2 && g.mode < 2 {
                    s.elements[k].set(flag::SKIP, true);
                    s.set_drawn(k, false);
                }
            }
        }
        for peak in 0..3 {
            for mode in 0..3 {
                let n = [4, 5, 8][mode];
                for (i, en) in entries(peak, mode).iter().enumerate().take(n) {
                    // `+0x140…` (each event's medal, `0x200B98`) feeds only
                    // the other modes' boxes: not kept.
                    let k = find(s, &format!("Peak{}{}Loc{}", peak + 1, MODE_NAMES[mode], i));
                    let open = if g.mode < 2 && en.hidden {
                        if let Some(k) = k {
                            s.set_drawn(k, false);
                            s.elements[k].set(flag::SKIP, true);
                        }
                        false
                    } else {
                        // `0x200D48`: shut by the career only in the other
                        // modes.
                        !self.career.event_shut(g.mode, en.event_type, peak)
                    };
                    self.events[peak][mode][i] = open;
                    let Some(k) = k else { continue };
                    if en.event == 23 {
                        s.elements[k].set(flag::SKIP, true);
                        continue;
                    }
                    colour(s, k, false, open);
                    let text = if en.named {
                        event_name(en.event).to_string()
                    } else if !en.name.is_empty() {
                        en.name.to_string()
                    } else if en.event_type == 4 {
                        // `%S` of the event's name.
                        event_name(en.event).to_string()
                    } else {
                        // `0x1FD1D8(type, name)`: the challenges' names
                        // (never shown on the front end's map).
                        String::new()
                    };
                    s.set_text_raw(k, &text);
                    s.elements[k].value = i as u32;
                }
            }
        }
        for (name, value) in [("ConfirmMenu_Yes", 0), ("ConfirmMenu_No", 1)] {
            if let Some(k) = find(s, name) {
                s.elements[k].value = value;
                colour(s, k, false, true);
            }
        }
    }

    /// `0x203D88` on the front end's map: the peak list's art, `phl` and
    /// `Locks` shown; each peak's lock or empty box; `Mountain` passed over;
    /// the help of the peak in focus.
    fn peak_list_details(&mut self, ctx: &Ctx, s: &mut Screen, g: &Globals) {
        for name in ["SP_PeakList Art", "phl", "Locks"] {
            draw(s, name, !self.popup);
        }
        for name in ["peaklistcheck0", "peaklist emptybox0", "lock0"] {
            draw(s, name, false);
        }
        // A peak's check shows once its four reward paths are done
        // (`reward_path_done`).
        for i in 1..=3 {
            draw(s, &format!("peaklist check{i}"), self.career.paths_done[i - 1].iter().all(|&d| d));
        }
        if g.mode < 2
            && let Some(k) = find(s, "Mountain")
        {
            s.elements[k].set(flag::SKIP, true);
            s.set_drawn(k, false);
        }
        for name in ["PEAKno", "pdaPEAKno back", "fePEAKno back"] {
            draw(s, name, false);
        }
        for i in 1..=3 {
            if g.level == 0 && !self.peaks[i - 1] {
                draw(s, &format!("peaklist emptybox{i}"), false);
            } else {
                draw(s, &format!("lock{i}"), false);
                if g.mode < 2 {
                    draw(s, &format!("peaklist emptybox{i}"), false);
                }
            }
        }
        let Some(help) = find(s, "HelpText") else { return };
        s.set_drawn(help, false);
        let Some(list) = find(s, "SP_PeakList") else { return };
        let focus = match &s.elements[list].data {
            crate::ui::Data::Menu(m) => m.focus,
            _ => None,
        };
        let Some(f) = focus else { return };
        let peak = s.elements[f].value as usize;
        if peak > 2 {
            self.mountain_page(s);
            return;
        }
        draw(s, "SP_GameInfo", false);
        s.set_drawn(help, true);
        let pda = g.mode >= 2;
        let text = match (self.peaks[peak], peak, pda) {
            (true, _, false) => "kT_FEChoosePeakSelMode",
            (true, _, true) => "kT_MAPHELPOnPeak",
            (false, 1, false) => "kT_10HELPUnlockPeak2",
            (false, 1, true) => "kT_MAPHELPLockedPeak2",
            (false, _, false) => "kT_10HELPUnlockPeak3",
            (false, _, true) => "kT_MAPHELPLockedPeak3",
        };
        s.set_text_key(help, ssx3_formats::lui::name_hash(text));
        if pda {
            self.peak_page(ctx, s, peak);
        }
    }

    /// `map_peak_list_details` on a peak in modes 2 and up: its goals.
    /// `SP_InfoLabelTitle` `kT_CMNPeakNumGoals` of its number; the races
    /// (its four entries, three on peak 3) with a medal of them, the
    /// freestyle events (five), the free ride goal (the big challenges and
    /// the collectibles each at their lowest tier, of 2), the earnings goal
    /// (passed, of 1), each its check when complete.
    fn peak_page(&mut self, ctx: &Ctx, s: &mut Screen, peak: usize) {
        let c = &self.career;
        if let (Some(k), Some(f)) = (find(s, "SP_InfoLabelTitle"), ctx.strings.get(ssx3_formats::lui::name_hash("kT_CMNPeakNumGoals"))) {
            s.set_text_raw(k, &f.replacen("%d", &(peak + 1).to_string(), 1));
        }
        let races = if peak == 2 { 3 } else { 4 };
        let race = c.race_medals[peak][..races].iter().filter(|&&m| m != 0xFF).count();
        let fs = c.freestyle_medals[peak].iter().filter(|&&m| m != 0xFF).count();
        let (done, _) = c.challenges[peak];
        let (found, _) = c.collectibles[peak];
        let freeride = usize::from(c.challenge_tiers[peak][3] <= done) + usize::from(c.collectible_tiers[peak][3] <= found);
        let earnings = usize::from(c.earnings[peak] < c.earned);
        for (name, check, text, ok) in [
            ("SP_RaceGoal", "SP_Racecheck", format!("{race} / {races}"), race >= races),
            ("SP_FreestyleGoal", "SP_Freestylecheck", format!("{fs} / 5"), fs >= 5),
            ("SP_FreerideGoal", "SP_Freeridecheck", format!("{freeride} / 2"), freeride >= 2),
            ("SP_EarningsGoal", "SP_Earningscheck", format!("{earnings} / 1"), earnings >= 1),
        ] {
            if let Some(k) = find(s, name) {
                s.set_text_raw(k, &text);
            }
            draw(s, check, ok);
        }
    }

    /// `map_peak_list_details` on the mountain (modes 2 and up):
    /// `SP_GameInfo` shown, `SP_Info` hidden; the golds (a race or
    /// freestyle event's gold or platinum, the challenges left out) of 14,
    /// the rival and peak challenges with a medal of 12, the big challenges
    /// and the collectibles found of all, the career-best levels of 24,
    /// each its check when complete; the completion: (golds / 14 +
    /// challenges / 12 + the big challenges' share + the collectibles' +
    /// levels / 24) × 20 per cent, 100 only when exact, else at most 99.
    fn mountain_page(&mut self, s: &mut Screen) {
        let c = &self.career;
        draw(s, "SP_GameInfo", true);
        draw(s, "SP_Info", false);
        key(s, "SP_GameStat1Label", "kT_MAPGoldColon");
        let mut gold = 0;
        for p in 0..3 {
            let races = if p == 2 { 3 } else { 4 };
            for (k, e) in RACE[p][..races].iter().enumerate() {
                if !matches!(e.event_type, 4 | 6 | 7 | 8) && c.race_medals[p][k] < 2 {
                    gold += 1;
                }
            }
            for (k, e) in FREESTYLE[p].iter().enumerate() {
                if !matches!(e.event_type, 5 | 9 | 10 | 11) && c.freestyle_medals[p][k] < 2 {
                    gold += 1;
                }
            }
        }
        let mut rival = 0;
        for (event, types) in [(14, [4, 6, 5, 9]), (15, [4, 7, 5, 10]), (16, [4, 8, 5, 11])] {
            rival += types.iter().filter(|&&t| c.medal(t, event) != 0xFF).count();
        }
        let (done, all) = c.challenges.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let (found, total) = c.collectibles.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let levels = c.best_levels;
        for (name, check, text, ok) in [
            ("SP_GameStat1", "SP_GameStat1check", format!("{gold} / 14"), gold >= 14),
            ("SP_GameStat2", "SP_GameStat2check", format!("{rival} / 12"), rival >= 12),
            ("SP_GameStat3", "SP_GameStat3check", format!("{done} / {all}"), done >= all),
            ("SP_GameStat4", "SP_GameStat4check", format!("{found} / {total}"), found >= total),
            ("SP_GameStat5", "SP_GameStat5check", format!("{levels} / 24"), levels >= 24),
        ] {
            if let Some(k) = find(s, name) {
                s.set_text_raw(k, &text);
            }
            draw(s, check, ok);
        }
        key(s, "SP_GameStat2Label", "kT_MAPRivalChalColon");
        key(s, "SP_GameStat5Label", "kT_MAPCareerHighColon");
        let share = (gold as f32 * PER_GOLD + rival as f32 * PER_CHALLENGE + done as f32 / all as f32 + found as f32 / total as f32 + levels as f32 * PER_LEVEL) * 20.0;
        let pct = if share == 100.0 {
            100
        } else if 99.0 <= share {
            99
        } else {
            share as i32
        };
        if let Some(k) = find(s, "SP_GameComplete") {
            s.set_text_raw(k, &format!("{pct}%"));
        }
    }

    /// `0x2050E0` on the front end's map: the peak's name, its paths lit
    /// by the mode in focus, the help.
    fn peak_details(&mut self, ctx: &Ctx, s: &mut Screen, g: &Globals) {
        if g.mode < 2 {
            for i in (0..4).rev() {
                draw(s, &format!("peakgoal emptybox{i}"), false);
            }
        }
        draw(s, "PEAKno", true);
        draw(s, if g.mode == 0 { "fePEAKno back" } else { "pdaPEAKno back" }, true);
        key(s, "PEAKno", ["kT_Peak1name", "kT_Peak2name", "kT_Peak3name"][g.peak.min(2) as usize]);
        let focus = menu_selected(s, &format!("SPG_Peak{}Goals", g.peak + 1));
        if g.level == 1 {
            let group = ["racegroup", "fsgroup", "freeridegroup"][usize::from(focus.min(2))];
            self.paths(s, g, &format!("peak{}{}", g.peak + 1, group));
        }
        for i in (0..4).rev() {
            draw(s, &format!("peakgoal check{i}"), false);
        }
        if g.mode < 2 {
            key(s, "HelpText", "kT_FEChooseModeSelEvent");
            return;
        }
        self.goals_page(ctx, s, g, focus);
    }

    /// `map_peak_details` in modes 2 and up: each path's check (`peakgoal
    /// check3` the race path's … `check0` the earnings path's) when done,
    /// then the page of the mode in focus: the races or the freestyle
    /// events (each its name and medal, `[%s]`, and its check, the count
    /// done), the free ride (the big challenges and the collectibles
    /// against their tiers: the next tier's "at" or, below the lowest,
    /// the bronze's, done from the lowest on), the earnings (the goal and
    /// what was earned, done when reached).
    fn goals_page(&mut self, ctx: &Ctx, s: &mut Screen, g: &Globals, focus: u8) {
        let c = self.career;
        let peak = g.peak.min(2) as usize;
        for path in 0..4 {
            if c.paths_done[peak][path] {
                draw(s, &format!("peakgoal check{}", 3 - path), true);
            }
        }
        let st = |key: &str| ctx.strings.get(ssx3_formats::lui::name_hash(key)).unwrap_or("").to_string();
        let set = |s: &mut Screen, name: &str, text: &str| {
            if let Some(k) = find(s, name) {
                s.set_text_raw(k, text);
            }
        };
        let n = (peak + 1).to_string();
        match focus {
            0 | 1 => {
                let race = focus == 0;
                key(s, "HelpText", if race { "kT_CMNHELPGetMdlRaceRival" } else { "kT_CMNHELPGetMdlFSRival" });
                set(s, "SPG_EventGoalTitle", &printf(&st(if race { "kT_CMNPeakNumRaceGoal" } else { "kT_CMNPeakNumFreestyleGoal" }), std::slice::from_ref(&n)));
                let count = if !race {
                    5
                } else if peak == 2 {
                    3
                } else {
                    4
                };
                if race {
                    for name in ["SPG_Event4check", "SPG_Event4box", "SPG_Event4", "SPG_Event4back"] {
                        draw(s, name, false);
                    }
                    if peak == 2 {
                        for name in ["SPG_Event3check", "SPG_Event3box", "SPG_Event3", "SPG_Event3back"] {
                            draw(s, name, false);
                        }
                    }
                }
                let mut done = 0;
                for i in 0..count {
                    let (en, medal) = if race { (RACE[peak][i], c.race_medals[peak][i]) } else { (FREESTYLE[peak][i], c.freestyle_medals[peak][i]) };
                    let name = if en.named {
                        event_name(en.event).to_string()
                    } else if !en.name.is_empty() {
                        en.name.to_string()
                    } else if race && en.event_type == 4 {
                        format!("{} {}", event_name(en.event), st("kT_cmnRaceCaps"))
                    } else if !race && en.event_type == 5 {
                        format!("{} Jam", event_name(en.event))
                    } else {
                        // `0x1FD1D8`: the peak challenges' names.
                        let key = match en.event_type {
                            6 => "kT_EventPk1Race",
                            7 => "kT_EventPk2Race",
                            8 => "kT_EventAllPeakRace",
                            9 => "kT_EventPk1Jam",
                            10 => "kT_EventPk2Jam",
                            11 => "kT_EventAllPeakJam",
                            _ => "",
                        };
                        st(key)
                    };
                    draw(s, &format!("SPG_Event{i}box"), true);
                    draw(s, &format!("SPG_Event{i}back"), true);
                    let medal_text = if medal == 0xFF {
                        draw(s, &format!("SPG_Event{i}check"), false);
                        String::new()
                    } else {
                        done += 1;
                        draw(s, &format!("SPG_Event{i}check"), true);
                        // `0x205038`: the medal's name.
                        let key = match medal {
                            1 => "kT_CMNGold",
                            2 => "kT_CMNSilver",
                            3 => "kT_CMNBronze",
                            _ => "kT_CMNPlatinum",
                        };
                        format!("[{}]", st(key))
                    };
                    set(s, &format!("SPG_Event{i}"), &format!("{name} {medal_text}"));
                    if !race {
                        draw(s, &format!("SPG_Event{i}"), true);
                        draw(s, &format!("SPG_Event{i}Checkbox"), true);
                    }
                }
                set(s, "SPG_EventGoalComp", &printf(&st("kT_CMNNumComplete"), &[done.to_string(), count.to_string()]));
            }
            2 => {
                key(s, "HelpText", "kT_CMNHELPGetMdlChallColl");
                set(s, "SPG_FreerideTitle", &printf(&st("kT_CMNPeakFRGoals"), std::slice::from_ref(&n)));
                let mut complete = 0;
                for (have, all, tiers, label, label_key, current, check) in [
                    (c.challenges[peak].0, c.challenges[peak].1, c.challenge_tiers[peak], "SPG_ChallengesLabel", "kT_CMNChalCompNum", "SPG_ChallengesCurrent", "SPG_Challengescheck"),
                    (c.collectibles[peak].0, c.collectibles[peak].1, c.collectible_tiers[peak], "SPG_CollectablesLabel", "kT_CMNColllectNum", "SPG_CollectablesCurrent", "SPG_Collectablescheck"),
                ] {
                    set(s, label, &printf(&st(label_key), &[have.to_string(), all.to_string()]));
                    let next = (0..4).rev().find(|&t| have < tiers[t]);
                    let reached = next != Some(3);
                    match next {
                        None => draw(s, current, false),
                        Some(t) => {
                            let key = ["kT_CMNPlatinumAt", "kT_CMNGoldAt", "kT_CMNSilverAt", "kT_CMNBronzeAt"][t];
                            set(s, current, &printf(&st(key), &[tiers[t].to_string()]));
                        }
                    }
                    draw(s, check, reached);
                    complete += usize::from(reached);
                }
                set(s, "SPG_FreerideComp", &printf(&st("kT_CMNNumComplete"), &[complete.to_string(), "2".to_string()]));
            }
            3 => {
                key(s, "HelpText", "kT_CMNHELPEarnCashEvChalColl");
                set(s, "SPG_EarningsTitle", &printf(&st("kT_CMNPeakEarnGoal"), &[n]));
                let goal = c.earnings[peak];
                set(s, "SPG_EarningsGoal", &printf(&st("kT_CMNEarnNum"), &[crate::charequip::money(goal as i32)]));
                set(s, "SPG_Earnings", &printf(&st("kT_CMNYouEarnedNum"), &[crate::charequip::money(c.earned as i32)]));
                let done = goal <= c.earned;
                set(s, "SPG_EarningsComp", &printf(&st("kT_CMNNumComplete"), &[usize::from(done).to_string(), "1".to_string()]));
                draw(s, "SPG_Earningscheck", done);
            }
            _ => {}
        }
    }

    /// `0x207478`: the event in focus: its name, type, help, path, medal
    /// and best.
    pub fn event_details(&mut self, s: &mut Screen, g: &Globals) {
        if g.level == 2 {
            draw(s, "HelpText", true);
        }
        draw(s, "Peak Locations Art", !self.popup);
        draw(s, "ehl", !self.popup);
        if g.level == 2 {
            draw(s, "PEAKno", true);
            draw(s, if g.mode == 0 { "fePEAKno back" } else { "pdaPEAKno back" }, true);
        }
        let (peak, mode) = (g.peak.min(2) as usize, g.category as usize);
        let item = if mode <= 2 { usize::from(menu_selected(s, &format!("Peak{}{}Locations", peak + 1, MODE_NAMES[mode]))) } else { 0 };
        // The first race unless the mode is one of the three.
        let en = if mode <= 2 { entries(peak, mode).get(item).copied().unwrap_or(RACE[0][0]) } else { RACE[0][0] };
        // The boxes and checks of the other modes' goals.
        for i in 0..8 {
            draw(s, &format!("SE_box{i}"), false);
            draw(s, &format!("SE_check{i}"), false);
        }
        if let Some(k) = find(s, "SE_Run") {
            s.set_text_raw(k, event_name(en.event));
        }
        let open = self.events[peak].get(mode).and_then(|m| m.get(item)).copied().unwrap_or(false);
        let mut ty = en.event_type;
        if (17..22).contains(&en.event) {
            ty = 12;
            if g.level == 2 {
                key(s, "HelpText", "kT_CMNHELPStations");
            }
        } else {
            let help = if en.help.is_empty() {
                match en.event_type {
                    4 => Some(if open { "kT_HELPChalAvail" } else { "kT_HELPLockCompRace" }),
                    5 => Some(if open { "kT_HELPChalAvail" } else { "kT_HELPLockCompFree" }),
                    // 6–11 shut: `kT_HELPLockCompEvent` with the event's
                    // name (the challenges, never on the front end's map).
                    6..=11 if open => Some("kT_HELPChalAvail"),
                    _ => None,
                }
            } else if g.level == 2 {
                Some(en.help)
            } else {
                None
            };
            if let Some(h) = help {
                key(s, "HelpText", h);
            }
            // A free ride entry (type 12) takes its event's type
            // (`newrace_type_of_event`, `0x145870`).
            if en.event_type == 12 {
                ty = crate::overlay::event_type_of_event(u32::from(en.event));
            }
        }
        // The jump table `0x471400`: the type's caption on `SE_Event`, and
        // on `PEAKno` (the challenges put `Rival` there).
        let caption = match ty {
            0 => Some("kT_cmnRaceCaps"),
            1 => Some("kT_cmnSlopeCaps"),
            2 => Some("kT_CMNSuperpipe"),
            3 => Some("kT_cmnBigAirCaps"),
            4 | 5 => Some("kT_TITLERivalChallenge"),
            6..=8 => Some("kT_MAPChal10"),
            9..=11 => Some("kT_MAPChal9"),
            12 => Some("kT_CMNStateFreeRide"),
            _ => None,
        };
        if let Some(c) = caption {
            key(s, "SE_Event", c);
            if (4..=11).contains(&ty) {
                if let Some(k) = find(s, "PEAKno") {
                    s.set_text_raw(k, "Rival");
                }
            } else {
                key(s, "PEAKno", c);
            }
        }
        if g.level == 2 {
            self.paths(s, g, en.path);
        }
        if mode == 2 {
            // Free ride: the collectibles and big challenges found
            // (modes 2 and up): not ported.
            key(s, "SE_Data1Label", "kT_MAPCollectibles");
            key(s, "SE_Data2Label", "kT_MAPBigChallenges");
        } else {
            draw(s, "SE_Data1Label", true);
            draw(s, "SE_Data1", true);
            key(s, "SE_Data1Label", "kT_MAPMedal");
            // `reward_medal`: none on a new career.
            key(s, "SE_Data1", "kT_CMNNoMedal");
            // The best time or score (`0x155158`): none on a new career.
            key(s, "SE_Data2Label", if mode == 0 { "kT_CMNTopTime" } else { "kT_CMNTopScore" });
            if let Some(k) = find(s, "SE_Data2") {
                s.set_text_raw(k, "-");
            }
        }
    }

    /// `0x2066D8`: the paths on the peak's picture lit by a name: a path's
    /// own name lights it alone among its peak's; a mode's group or path
    /// list lights that mode's.
    fn paths(&mut self, s: &mut Screen, g: &Globals, name: &str) {
        let set = |s: &mut Screen, path: &str, lit: bool| {
            if let Some(k) = find(s, path) {
                s.elements[k].argb = if lit { PATH_LIT } else { PATH_DIM };
            }
        };
        if find(s, name).is_some() || name.is_empty() {
            if g.peak <= 2 {
                for p in PEAK_PATHS[g.peak as usize] {
                    set(s, p, *p == name);
                }
            }
            return;
        }
        // A mode's paths: its peak's dimmed, then the mode's lit.
        let lists: [(&str, usize, &[&str]); 6] = [
            ("peak1racepath", 0, &["abc1path", "ara1path", "bra0path"]),
            ("peak1fspath", 0, &["abc1path", "ass1path"]),
            ("peak2racepath", 1, &["dbc2path", "dra4path"]),
            ("peak2fspath", 1, &["dbc2path", "dss2path"]),
            ("peak3racepath", 2, &["ebc3path", "era5path"]),
            ("peak3fspath", 2, &["ebc3path", "ess3path"]),
        ];
        if let Some((_, peak, lit)) = lists.iter().find(|l| l.0 == name) {
            for p in PEAK_PATHS[*peak] {
                set(s, p, lit.contains(p));
            }
            return;
        }
        // A mode's group: the peak's paths dimmed, then each of the mode's
        // open events' paths (the entries before its challenge) lit; free
        // ride lights them all.
        for peak in 0..3 {
            for (mode, group, count) in [(0, "racegroup", [3, 3, 2][peak]), (1, "fsgroup", 4), (2, "freeridegroup", 0)] {
                if name != format!("peak{}{}", peak + 1, group) {
                    continue;
                }
                let all = mode == 2;
                for p in PEAK_PATHS[peak] {
                    set(s, p, all);
                }
                for en in entries(peak, mode).iter().take(count) {
                    set(s, en.path, true);
                }
                return;
            }
        }
    }

    /// `0x202B20`: the level's title, which groups show, and the peak's
    /// indicators.
    pub fn titles(&mut self, _ctx: &Ctx, s: &mut Screen, g: &Globals) {
        match g.level {
            0 => {
                key(s, "SubTitle", "kT_240SelectPeak");
                draw(s, "SelectPeak", true);
                draw(s, "SP_Info", false);
                draw(s, "SelectPeakGoal", false);
                draw(s, "SelectEvent", false);
                if !self.popup {
                    draw(s, "Locks", true);
                }
                draw(s, "Indicators", false);
                draw(s, "SP_Info", false);
                let item = menu_selected(s, "SP_PeakList");
                if self.info && item != 3 {
                    draw(s, "SP_Info", true);
                }
                if item == 3 {
                    self.hide_tabs(s);
                } else if g.mode >= 2 {
                    self.show_tabs(s);
                }
            }
            1 => {
                key(s, "SubTitle", "kT_FESelPeakGoal");
                draw(s, "SelectPeak", false);
                draw(s, "SelectPeakGoal", true);
                draw(s, "SelectEvent", false);
                draw(s, "Locks", false);
                draw(s, "Indicators", true);
                for i in 0..3 {
                    draw(s, &format!("peak{i}indicators"), false);
                }
                draw(s, &format!("peak{}indicators", g.peak), true);
                for name in ["SPG_RaceFSEvents", "SPG_FreerideGoals", "SPG_EarningsGoals", "SPG_InfoBack"] {
                    draw(s, name, false);
                }
                let item = menu_selected(s, &format!("SPG_Peak{}Goals", g.peak + 1));
                if self.info || item == 3 {
                    draw(s, "SPG_InfoBack", true);
                    match item {
                        2 => draw(s, "SPG_FreerideGoals", true),
                        3 => draw(s, "SPG_EarningsGoals", true),
                        _ => draw(s, "SPG_RaceFSEvents", true),
                    }
                }
                if item == 3 {
                    self.hide_tabs(s);
                } else if g.mode >= 2 {
                    self.show_tabs(s);
                }
            }
            2 => {
                draw(s, "Locks", false);
                let title = match g.category {
                    0 => "kT_FESelRaceEvent",
                    1 => "kT_FESelFSEvent",
                    _ => "kT_FESelFREvent",
                };
                key(s, "SubTitle", title);
                draw(s, "SelectPeak", false);
                draw(s, "SelectPeakGoal", false);
                draw(s, "SelectEvent", true);
                draw(s, "Indicators", true);
                for i in 0..3 {
                    draw(s, &format!("peak{i}indicators"), false);
                }
                draw(s, &format!("peak{}indicators", g.peak), true);
                draw(s, "SE_Info", self.info);
                self.event_details(s, g);
                for i in 0..3 {
                    draw(s, &format!("peak{i}indicators"), false);
                }
                draw(s, &format!("peak{}indicators", g.peak), true);
            }
            _ => {}
        }
    }

    fn hide_tabs(&self, s: &mut Screen) {
        for name in ["maptab", "pdamaptab back", "pdabtext1", "pdaps2x", "pdaxba", "pdangca"] {
            draw(s, name, false);
        }
    }

    fn show_tabs(&self, s: &mut Screen) {
        for name in ["maptab", "pdamaptab back", "pdabtext1", "pdaps2x", "pdaxba", "pdangca"] {
            draw(s, name, true);
        }
    }

    /// `map_popup_show` (`0x203AA0`): the confirm popup shown or not (only
    /// modes 2 and up raise it); without it, `maptab` shown. With it:
    /// `ConfirmPopup` shown and `ConfirmMenu` on its first item (Yes);
    /// `Popup1` hidden, `Popup2` shown, `maptab` hidden, `P2_TransportNow`
    /// asking to go to the peak now (level 0, `kT_OVRCMNGoPeakNow`) or to
    /// the area (`kT_MAPTransArea`); `ConfirmMenu_No_x` hidden; then, with
    /// `+0x2D0` at 1 (which nothing sets: the setup's −1), `ConfirmMenu_Yes`
    /// `kT_BTNOK` and No hidden and passed over, else Yes `kT_CMNYes` and No
    /// shown and open.
    fn popup_show(&mut self, ctx: &Ctx, s: &mut Screen, g: &Globals) {
        if !self.popup {
            draw(s, "ConfirmPopup", false);
            draw(s, "maptab", true);
            return;
        }
        draw(s, "ConfirmPopup", true);
        if let Some(k) = find(s, "ConfirmMenu") {
            // Not active yet (the level's show activates it), so kept for
            // then.
            s.menu_select(ctx, &mut Quiet, k, 0);
        }
        draw(s, "Popup1", false);
        draw(s, "Popup2", true);
        draw(s, "maptab", false);
        key(s, "P2_TransportNow", if g.level == 0 { "kT_OVRCMNGoPeakNow" } else { "kT_MAPTransArea" });
        draw(s, "ConfirmMenu_No_x", false);
        key(s, "ConfirmMenu_Yes", "kT_CMNYes");
        if let Some(k) = find(s, "ConfirmMenu_No") {
            s.elements[k].set(flag::SKIP, false);
            s.set_drawn(k, true);
        }
    }

    /// Focus on the confirm popup's items (`map_event`'s focus with the
    /// popup up): the focused colour (open), and Yes's or No's marks
    /// (`_x`, `_a`, `_na`) shown, the other's hidden.
    fn popup_focus(&mut self, s: &mut Screen, element: usize, focused: bool) {
        colour(s, element, focused, true);
        if !focused {
            return;
        }
        let yes = s.elements[element].value == 0;
        for mark in ["x", "a", "na"] {
            draw(s, &format!("ConfirmMenu_Yes_{mark}"), yes);
            draw(s, &format!("ConfirmMenu_No_{mark}"), !yes);
        }
    }

    /// `0x202870`, after the state's input each tick (`+0x64`): with the
    /// picture not loaded, its fade 0, `MapPic` off and the peak outlines
    /// (level 0) or the indicators (else) hidden; loaded, the fade up by
    /// 0.1 (gp−0x5530) while under 1, `MapPic` in its colour at that alpha
    /// and shown, with the outlines or the indicators. Then, while not
    /// done: the `you are here` marks hidden (shown only in modes 2 and up,
    /// on the race's peak), and once the slot has loaded (`0x1A39F8` = 3)
    /// with the picture not yet taken, `MapPic`'s texture is the slot's
    /// (`+0x7C` none, `+0x78` the upload), loaded, its fade 0.
    pub fn update(&mut self, s: &mut Screen, g: &Globals) {
        let outlines: &[&str] = if g.level == 0 { &["peak1outline", "peak2outline", "peak3outline   "] } else { &["Indicators"] };
        if !self.picture {
            self.fade = 0.0;
            draw(s, "MapPic", false);
            for name in outlines {
                draw(s, name, false);
            }
        } else {
            if self.fade < 1.0 {
                self.fade += FADE_STEP;
            }
            if let Some(k) = find(s, "MapPic") {
                s.elements[k].argb[0] = self.fade;
            }
            draw(s, "MapPic", true);
            for name in outlines {
                draw(s, name, true);
            }
        }
        if !self.done {
            for i in 1..=3 {
                draw(s, &format!("P{i}you are here"), false);
            }
            let Some(slot) = self.slot else { return };
            if self.textures.state(slot) == 3
                && !self.picture
                && let Some(k) = find(s, "MapPic")
                && let crate::ui::Data::Icon(icon) = &mut s.elements[k].data
            {
                icon.texture = None;
                icon.loaded = self.textures.texture(slot);
                self.picture = true;
                self.fade = 0.0;
            }
        }
    }

    /// `0x2039D8`: the level's picture asked of the async loader unless it
    /// is the one asked already: level 0 the mountain (gp−0x1700), levels 1
    /// and 2 the peak's (`0x440E58`); the slot's old file given back first
    /// (`0x1A38F8`), and the picture not loaded till it comes.
    fn ask_picture(&mut self, g: &Globals) {
        let (asked, name) = match g.level {
            0 => (1, MOUNTAIN_PICTURE),
            1 | 2 => match PEAK_PICTURES.get(g.peak as usize) {
                Some(name) => (g.peak + 2, *name),
                None => return,
            },
            _ => return,
        };
        if self.asked == asked {
            return;
        }
        if let Some(slot) = self.slot {
            self.textures.release(slot);
            self.textures.request(slot, name, true);
        }
        self.picture = false;
        self.asked = asked;
    }

    /// `0x200B38`, the state's exit (`+0x2C`, after its end): the slot
    /// given back (the transport's `0x20D1D8` and the overlay music's stop
    /// aren't the front end's).
    pub fn exit(&mut self) {
        if let Some(slot) = self.slot {
            self.textures.release(slot);
        }
    }

    /// `0x2027B8`, after input (`+0x4C`): on Up or Down, the level's
    /// details again.
    pub fn after_input(&mut self, ctx: &Ctx, s: &mut Screen, g: &Globals, up_down: bool) {
        if !up_down {
            return;
        }
        match g.level {
            0 => {
                self.peak_list_details(ctx, s, g);
                self.titles(ctx, s, g);
            }
            1 => {
                self.peak_details(ctx, s, g);
                self.titles(ctx, s, g);
            }
            2 => self.event_details(s, g),
            _ => {}
        }
    }

    /// `0x2018B0`: done, and the picture put away.
    fn finish(&mut self, s: &mut Screen) {
        self.done = true;
        self.picture = false;
        draw(s, "MapPic", false);
    }

    /// `0x2018F0` on the front end's map: an element's event; 1 when the
    /// map is done (the state then goes on, or back).
    pub fn event(&mut self, ctx: &Ctx, s: &mut Screen, g: &mut Globals, element: usize, event: u32) -> u32 {
        let value = s.elements[element].value as usize;
        match event {
            // Focus: the item's colour, and in levels 1 and 2 the
            // highlight (`pghl`, `ehl`) put 100 below the item's place.
            1 | 2 if self.popup => {
                self.popup_focus(s, element, event == 1);
                0
            }
            1 | 2 => {
                let focused = event == 1;
                let open = match g.level {
                    0 => self.peaks.get(value).copied().unwrap_or(false),
                    1 => self.modes.get(value).copied().unwrap_or(false),
                    2 => self.event_open(g, value),
                    _ => {
                        // `0x4C8538` on any other level.
                        s.elements[element].argb = FOCUSED;
                        return 0;
                    }
                };
                colour(s, element, focused, open);
                if focused && g.level >= 1 {
                    let hl = if g.level == 1 { "pghl" } else { "ehl" };
                    if let Some(k) = find(s, hl) {
                        s.elements[k].pos[1] = s.elements[element].pos[1] + 100.0;
                    }
                }
                0
            }
            // The confirm popup's answer (modes 2 and up): Yes goes to the
            // entry (at the peaks, the peak's: the transport's own); No
            // puts the popup away.
            5 if self.popup => {
                self.sounds.push(6);
                if value != 0 {
                    self.popup_down(ctx, s, g);
                    return 0;
                }
                if let Some(en) = self.entry {
                    self.transport = Some(en);
                }
                // At the peaks `map_event` stops there (the flow closes
                // every overlay); at the events it is done (`0x2018B0`).
                if g.level != 0 {
                    self.finish(s);
                }
                0
            }
            5 => match g.level {
                0 => {
                    if value > 2 || !self.peaks[value] {
                        self.sounds.push(4);
                        return 0;
                    }
                    self.sounds.push(6);
                    // Peaks 2 and 3 ask `player_event_new` of their back
                    // country's event (0xF, 0x10); never started there, in
                    // modes 2 and up the confirm popup comes up about that
                    // event's free ride (`0x201A3C`: the free ride places'
                    // entry, peak 2's fifth, peak 3's first), the info page
                    // off, the level shown again with its titles.
                    let back_country = match value {
                        1 => Some((0xF, FREERIDE[1][4])),
                        2 => Some((0x10, FREERIDE[2][0])),
                        _ => None,
                    };
                    if let Some((event, en)) = back_country
                        && self.career.events_done & (1 << event) == 0
                        && g.mode >= 2
                    {
                        self.entry = Some(en);
                        self.popup = true;
                        self.set_info(s, false);
                        let level = g.level;
                        self.show_level(ctx, s, g, level);
                        self.titles(ctx, s, g);
                        self.popup_show(ctx, s, g);
                        return 0;
                    }
                    g.peak = value as u32;
                    self.show_level(ctx, s, g, 1);
                    self.titles(ctx, s, g);
                    self.ask_picture(g);
                    0
                }
                1 => {
                    if !self.modes.get(value).copied().unwrap_or(false) {
                        self.sounds.push(4);
                        return 0;
                    }
                    self.sounds.push(6);
                    g.category = value as u32;
                    self.show_level(ctx, s, g, 2);
                    self.titles(ctx, s, g);
                    self.ask_picture(g);
                    0
                }
                2 => {
                    if g.mode < 2 && self.event_open(g, value) {
                        self.sounds.push(6);
                        if let Some(en) = entry(g.peak as usize, value, g.category as usize) {
                            // NewRace: the event (`0x535608`), gp−0x1F38 = 1,
                            // the kind and the type, committed.
                            self.chosen = Some(Chosen { event: en.event, kind: en.kind, event_type: en.event_type });
                        }
                        self.finish(s);
                        return 1;
                    }
                    if g.mode < 2 || !self.event_open(g, value) {
                        self.sounds.push(4);
                        return 0;
                    }
                    // Modes 2 and up: the popup asks first, about this
                    // entry (`+0x260`), the info page off.
                    self.sounds.push(6);
                    self.popup = true;
                    self.set_info(s, false);
                    self.entry = entry(g.peak as usize, value, g.category as usize);
                    let level = g.level;
                    self.show_level(ctx, s, g, level);
                    self.titles(ctx, s, g);
                    self.popup_show(ctx, s, g);
                    0
                }
                _ => 0,
            },
            6 => {
                if self.popup {
                    self.popup_down(ctx, s, g);
                    return 0;
                }
                // Mode 3 (after a free ride's results) at the peaks: back
                // where it was (the state's `+0x08` and `+0x18`, the
                // overlay music stopped), done.
                if g.mode == 3 && g.level == 0 {
                    self.stay = true;
                    self.finish(s);
                    return 1;
                }
                match g.level {
                    1 => {
                        self.show_level(ctx, s, g, 0);
                        self.titles(ctx, s, g);
                        self.ask_picture(g);
                        0
                    }
                    2 => {
                        self.show_level(ctx, s, g, 1);
                        self.titles(ctx, s, g);
                        0
                    }
                    _ if g.mode == 4 => 0,
                    _ => {
                        self.finish(s);
                        1
                    }
                }
            }
            // Square (`0x202304`): in modes 2 and up without the popup, the
            // info page turned over (`0x203D00`, sound 6), but not on the
            // mountain's row or a peak's earnings row; then the titles and
            // the picture.
            7 if g.mode >= 2 && !self.popup => {
                let list = match g.level {
                    0 => Some("SP_PeakList".to_string()),
                    1 => Some(format!("SPG_Peak{}Goals", g.peak + 1)),
                    _ => None,
                };
                if list.is_none_or(|l| menu_selected(s, &l) != 3) {
                    let on = !self.info;
                    self.set_info(s, on);
                    self.sounds.push(6);
                }
                self.titles(ctx, s, g);
                self.ask_picture(g);
                0
            }
            _ => 0,
        }
    }

    /// The `online` mod's lobby on the map (`crate::online_map`): the
    /// confirm popup up as the map's own comes up, about no entry, asking
    /// `text`.
    pub fn popup_ask(&mut self, ctx: &Ctx, s: &mut Screen, g: &mut Globals, text: &str) {
        self.popup = true;
        self.entry = None;
        self.set_info(s, false);
        let level = g.level;
        self.show_level(ctx, s, g, level);
        self.titles(ctx, s, g);
        self.popup_show(ctx, s, g);
        self.popup_text(s, text);
    }

    /// The `online` mod's: the confirm popup's question in words of its own.
    pub fn popup_text(&self, s: &mut Screen, text: &str) {
        if let Some(k) = find(s, "P2_TransportNow") {
            s.set_text_raw(k, text);
        }
    }

    /// The `online` mod's: the confirm popup put away as its No does.
    pub fn popup_close(&mut self, ctx: &Ctx, s: &mut Screen, g: &mut Globals) {
        self.popup_down(ctx, s, g);
    }

    /// The popup put away (`+0x2CC` 0), the level shown again with its
    /// title.
    fn popup_down(&mut self, ctx: &Ctx, s: &mut Screen, g: &mut Globals) {
        self.popup = false;
        let level = g.level;
        self.show_level(ctx, s, g, level);
        self.titles(ctx, s, g);
        self.popup_show(ctx, s, g);
    }

    fn event_open(&self, g: &Globals, item: usize) -> bool {
        let (p, m) = (g.peak as usize, g.category as usize);
        p < 3 && m < 3 && self.events[p][m].get(item).copied().unwrap_or(false)
    }
}

/// `0x208420` (focused) and `0x208480` (not): the item's colour; open or
/// shut look alike.
fn colour(s: &mut Screen, k: usize, focused: bool, _open: bool) {
    s.elements[k].argb = if focused { FOCUSED } else { UNFOCUSED };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Peak 1's events on the front end's map: two races and a rival time
    /// challenge; slope style, big air, half pipe and a rival points
    /// challenge.
    #[test]
    fn front_end_offers() {
        let shown = |es: &[Entry]| es.iter().filter(|e| !e.hidden).map(|e| (e.event, e.event_type)).collect::<Vec<_>>();
        assert_eq!(shown(&RACE[0]), [(0, 0), (1, 0), (14, 4)]);
        assert_eq!(shown(&FREESTYLE[0]), [(5, 1), (8, 3), (11, 2), (14, 5)]);
        assert_eq!(event_name(14), "Happiness");
        assert_eq!(EVENTS[0].1, "ARA1");
    }
}
