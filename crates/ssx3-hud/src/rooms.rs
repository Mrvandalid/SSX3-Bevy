//! The rider details' rooms (`docs/code/frontend-online.md`, *The trophy
//! rooms*; read again 2026-10-11): the rewards room (`128rewardsroom`,
//! id 46), the mountain room (`125mountainroom`, id 43), the peak room
//! (`126peakroom`, id 44) and the trophy room (`127trophyroom`, id 45), and
//! the career goals they share (`fe_goal_count`, `fe_goal_name`,
//! `fe_goal_medal`, `fe_goal_detail`).
//!
//! What they read of the career comes in as a [`Record`] per character
//! (the game builds it from the profile), and the rewards file's names and
//! pictures as [`RewardNames`]. Their pictures (the peak pass, the trophy,
//! the medals; the outfit cache's files, `0x19DA48`) are asked for as
//! [`Picture`]s and taken as in the tick after (`docs/deviations.md`).

use crate::charequip::{Picture, money};
use crate::eventselect::{event_name, printf};
use crate::reward_list::RewardNames;
use crate::ui::{Ctx, Screen, flag};
use ssx3_formats::lui::name_hash;

/// The ids the rooms' pictures are uploaded under (the graphics manager's
/// `+0x174`): the pass, then the trophy and the four medals.
pub const PASS_TEXTURE: u16 = 0x110;
pub const TROPHY_TEXTURE: u16 = 0x111;

/// `0x45A6F8`'s shape: by peak and path, five (type, event) pairs.
pub type Paths = [[[(i8, u8); 5]; 4]; 3];

/// What the rooms read of the executable and the rewards file.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Tables {
    /// `0x45A6F8`: each peak's four paths, five (type, event) pairs each, a
    /// negative type ending the list.
    pub paths: Paths,
    pub names: RewardNames,
}

impl Tables {
    /// `fe_goal_count` (`0x1CE738(peak, path)`): the entries listed before
    /// the first negative type (at most five).
    pub fn goal_count(&self, peak: usize, path: usize) -> usize {
        self.paths.get(peak).and_then(|p| p.get(path)).map_or(0, |l| l.iter().take_while(|e| e.0 >= 0).count())
    }

    /// `0x156B00(peak, path)`: the trophy record (the rewards file's type 0,
    /// path × 3 + peak): its name, picture file and icon.
    fn trophy(&self, peak: usize, path: usize) -> (&str, &str, &str) {
        let k = path * 3 + peak;
        let name = self.names.types[0].get(k).map_or("", String::as_str);
        self.names.records[0].get(k).map_or((name, "", ""), |r| (name, r.0.as_str(), r.1.as_str()))
    }

    /// `0x156B50(path, medal)`: the medal record (type 1, path × 4 +
    /// medal): its picture file and icon.
    fn medal(&self, path: usize, medal: usize) -> (&str, &str) {
        self.names.records[1].get(path * 4 + medal).map_or(("", ""), |r| (r.0.as_str(), r.1.as_str()))
    }

    /// `reward_kind_total` (`0x157280`): kinds 3–7 the rewards file's
    /// counts, 8 (the extra characters) 20.
    pub fn kind_total(&self, kind: usize) -> usize {
        match kind {
            3..=7 => self.names.types[kind].len(),
            8 => 0x14,
            _ => 0,
        }
    }
}

/// What the rooms read of one character's career (profile 0 of the slot's
/// character).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The highest peak open (`career_peak_locked` `0x146008` clear).
    pub peak_open: i32,
    /// `fe_goal_medal` (`0x1CEDD8`) by peak, path and goal: the race and
    /// freestyle paths the medal held (`reward_medal`, −1 none, 0 platinum
    /// to 3 bronze); the explore path's goal 0 the collectibles' tier, 1
    /// the big challenges' (`reward_collectible_tier`,
    /// `reward_challenge_tier`); the earnings path 1 once the lifetime
    /// earnings reach the peak's goal, else −1 (`reward_earnings_tier`
    /// `0x158B60`).
    pub medals: [[[i32; 5]; 4]; 3],
    /// `0x1589D0`: the best value of each race and freestyle goal (its
    /// result record's `+0x04`, 0 none).
    pub best: [[[u32; 5]; 4]; 3],
    /// `reward_path_done` (`0x157C60`).
    pub paths_done: [[bool; 4]; 3],
    /// `econ_earned`: the lifetime earnings.
    pub earned: i32,
    /// Each peak's collectibles found (`0x1536F8`) and in all (`0x153400`),
    /// its big challenges done (`mission_big_challenges`) and in all.
    pub collectibles: [(i32, i32); 3],
    pub challenges: [(i32, i32); 3],
    /// `reward_kind_owned` (`0x157588`) of kinds 3–8 (posters, cards, art,
    /// videos, figures, extra characters).
    pub owned: [usize; 6],
    /// The extra characters owned, a bit per id from 10 (the record's
    /// `+0xF57`).
    pub extra: u32,
    /// The character's radio mode (`reward_radio_mode` `0x158770`) and
    /// whether it has a playlist (`0x158828` > 0), which the audio options
    /// read.
    pub radio_mode: u32,
    pub playlist: bool,
    /// The songs owned (`reward_songs_owned` `0x158798`, the record's
    /// `+0xF70`) and the playlist (`reward_playlist` `0x1587C0`, `+0xF78`),
    /// a bit per song, which the radio shows and changes.
    pub songs_owned: u64,
    pub songs: u64,
    /// The uber tricks' 15 records (the record's `+0xBE6`, the BAGT
    /// interface's), which the uber tricks show and change.
    pub tricks: [u8; 0x5A],
    /// Each reward of kinds 3–8 owned (`0x1574D8`), by index, which the
    /// galleries show.
    pub items: [Vec<bool>; 6],
    /// What the career stats show.
    pub stats: crate::careerstats::Stats,
}

impl Default for Record {
    /// A new career's.
    fn default() -> Record {
        Record {
            peak_open: 0,
            medals: [[[-1; 5]; 4]; 3],
            best: [[[0; 5]; 4]; 3],
            paths_done: [[false; 4]; 3],
            earned: 0,
            collectibles: [(0, 0); 3],
            challenges: [(0, 0); 3],
            owned: [0; 6],
            extra: 0,
            radio_mode: 0,
            playlist: false,
            songs_owned: 0,
            songs: 0,
            tricks: [0; 0x5A],
            items: Default::default(),
            // A new career's flags hold the peak 2 and 3 passes back.
            stats: crate::careerstats::Stats { peak_locked: [true; 2], ..Default::default() },
        }
    }
}

impl Record {
    fn medal(&self, peak: usize, path: usize, goal: usize) -> i32 {
        self.medals.get(peak).and_then(|p| p.get(path)).and_then(|g| g.get(goal)).copied().unwrap_or(-1)
    }

    fn path_done(&self, peak: usize, path: usize) -> bool {
        self.paths_done.get(peak).and_then(|p| p.get(path)).copied().unwrap_or(false)
    }
}

fn hide(screen: &mut Screen, name: &str) -> Option<usize> {
    let k = screen.find_name(name)?;
    screen.set_drawn(k, false);
    Some(k)
}

fn set_icon(ctx: &Ctx, screen: &mut Screen, k: usize, texture: &str) {
    if let crate::ui::Data::Icon(i) = &mut screen.elements[k].data {
        i.texture = ctx.lui.texture_by_hash(name_hash(texture)).copied();
        i.loaded = None;
    }
}

fn set_loaded(screen: &mut Screen, k: usize, id: u16) {
    if let crate::ui::Data::Icon(i) = &mut screen.elements[k].data {
        i.loaded = Some(id);
        i.texture = None;
    }
}

/// `fe_goal_name` (`0x1CE7A0`): the earnings path `kT_OVRCMNEarnings`; the
/// explore path `kT_OVRCMNCollectibles` (goal 0) or `kT_TITLEBigChallenges`;
/// else by the entry's type: 4 the peak's back country race (`Happiness`,
/// `Ruthless`, `Throne` and `kT_cmnRaceCaps` through `%s`), 5 its jam, 6–11
/// the peak challenges' keys, any other the event's name.
fn goal_name(ctx: &Ctx, screen: &mut Screen, k: usize, t: &Tables, peak: usize, path: usize, goal: usize) {
    match path {
        3 => return screen.set_text_key(k, name_hash("kT_OVRCMNEarnings")),
        2 => return screen.set_text_key(k, name_hash(if goal == 0 { "kT_OVRCMNCollectibles" } else { "kT_TITLEBigChallenges" })),
        _ => {}
    }
    let (ty, event) = t.paths[peak.min(2)][path.min(3)][goal.min(4)];
    let key = match ty {
        4 => {
            let f = ["Happiness %s", "Ruthless %s", "Throne %s"].get(peak).copied().unwrap_or("");
            let race = ctx.strings.get(name_hash("kT_cmnRaceCaps")).unwrap_or("").to_string();
            return screen.set_text_raw(k, &printf(f, &[race]));
        }
        5 => {
            if let Some(n) = ["Happiness Jam", "Ruthless Jam", "Throne Jam"].get(peak) {
                screen.set_text_raw(k, n);
            }
            return;
        }
        6 => "kT_EventPk1Race",
        7 => "kT_EventPk2Race",
        8 => "kT_EventAllPeakRace",
        9 => "kT_EventPk1Jam",
        10 => "kT_EventPk2Jam",
        11 => "kT_EventAllPeakJam",
        _ => return screen.set_text_raw(k, event_name(event)),
    };
    screen.set_text_key(k, name_hash(key));
}

/// `fe_goal_detail` (`0x1CEA28`): earnings `kT_CMNYouEarnedNum` with the
/// lifetime earnings as money; explore `kT_CMNColllectNum` (goal 0) or
/// `kT_CMNChalCompNum` with the count and the total; a race goal
/// `kT_OVRCMNYourBestTime` with the best value split by 60 (`divu`) as
/// `%02.0f:%02.0f`; a freestyle goal `kT_OVRCMNYourBestScore` with it.
fn goal_detail(ctx: &Ctx, screen: &mut Screen, k: usize, r: &Record, peak: usize, path: usize, goal: usize) {
    let key = |h: &str| ctx.strings.get(name_hash(h)).map(str::to_string);
    let text = match path {
        3 => key("kT_CMNYouEarnedNum").map(|f| printf(&f, &[money(r.earned)])),
        2 => {
            let (n, all) = if goal == 0 { r.collectibles[peak.min(2)] } else { r.challenges[peak.min(2)] };
            key(if goal == 0 { "kT_CMNColllectNum" } else { "kT_CMNChalCompNum" }).map(|f| printf(&f, &[n.to_string(), all.to_string()]))
        }
        0 => {
            let best = r.best[peak.min(2)][0][goal.min(4)];
            let time = format!("{:02.0}:{:02.0}", (best / 60) as f32, (best % 60) as f32);
            key("kT_OVRCMNYourBestTime").map(|f| printf(&f, &[time]))
        }
        1 => key("kT_OVRCMNYourBestScore").map(|f| printf(&f, &[r.best[peak.min(2)][1][goal.min(4)].to_string()])),
        _ => None,
    };
    if let Some(t) = text {
        screen.set_text_raw(k, &t);
    }
}

/// The rewards room's items and the kind each carries
/// (`fe_rewardsroom_object`, `0x1D4D20`), and the counts' texts with the
/// kind each counts.
const REWARD_ITEMS: [(&str, u32); 6] = [("art", 5), ("video", 6), ("poster", 3), ("toys", 7), ("trading cards", 4), ("cheat character", 8)];
const REWARD_COUNTS: [(&str, usize); 6] = [("txtmdl_0", 5), ("txtmdl_1", 3), ("txtmdl_2", 7), ("txtmdl_3", 4), ("txtmdl_4", 8), ("txtmdl_5", 6)];

/// `fe_rewardsroom_object` (`0x1D4D20`): the items' kinds as their values;
/// each count "owned / total" (`fe_rewardsroom_count_text` `0x1D4FD8`:
/// `reward_kind_owned` of `reward_kind_total`, `%d / %d`).
pub fn rewards_object(screen: &mut Screen, k: usize, t: &Tables, r: &Record) {
    let h = screen.elements[k].hash;
    if let Some(&(_, v)) = REWARD_ITEMS.iter().find(|(n, _)| name_hash(n) == h) {
        screen.elements[k].value = v;
    } else if let Some(&(_, kind)) = REWARD_COUNTS.iter().find(|(n, _)| name_hash(n) == h) {
        screen.set_text_raw(k, &format!("{} / {}", r.owned[kind - 3], t.kind_total(kind)));
    }
}

/// The mountain room's markers by the entry's type (0 race, 1 slope
/// style, 2 super pipe, 3 big air, 4 back country race, 5 back country
/// freestyle) and how many of each the screen has (`fe_mountainroom_object`
/// keeps them at `+0x58`…`+0xA4`).
const MARKERS: [(&str, usize); 6] = [("mrk_race_", 5), ("mrk_slopestyle_", 3), ("mrk_superpipe_", 3), ("mrk_bigair_", 3), ("mrk_racebackcountry_", 3), ("mrk_freestylebackcountry_", 3)];

/// `cFEStateMountainRoom` (id 43, 0xC8 bytes, vtable `0x469498`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Mountain {
    pub player: u8,
    pub character: u8,
    /// `+0xB4`: the highest peak open.
    pub peak_open: i32,
    /// `+0xB8`: the character's average level (`stats_average_level`).
    pub level: i32,
    /// `+0xBC`: the pass's picture asked for and not yet in; `+0xC4` its
    /// texture once uploaded.
    pub asked: bool,
    pub pass: Option<u16>,
    /// What the room asks the game to upload.
    pub pictures: Vec<Picture>,
}

impl Mountain {
    /// `fe_mountainroom_new` (`0x1D26C0`): the slot's character, the
    /// highest peak open, the average level of its stats (each ÷ 5, summed,
    /// ÷ 7, at least 1: `stats_average_level` `0x148950`), its pass for that
    /// peak (the rewards file's type 2, character × 3 + peak; `0x156B98`),
    /// whose picture is asked for at once (`fe_mountainroom_load_pass`
    /// `0x1D31A8`: the outfit cache, kind 10).
    pub fn new(player: u8, character: u8, stats: &[i32; 7], t: &Tables, r: &Record) -> Mountain {
        let level = (stats.iter().map(|&s| s / 5).sum::<i32>() / 7).max(1);
        let mut m = Mountain { player, character, peak_open: r.peak_open, level, asked: false, pass: None, pictures: Vec::new() };
        let k = usize::from(character) * 3 + r.peak_open.clamp(0, 2) as usize;
        if let Some((file, _, _)) = t.names.records[2].get(k)
            && !file.is_empty()
        {
            m.pictures.push(Picture { id: PASS_TEXTURE, file: file.clone(), image: None });
            m.asked = true;
        }
        m
    }

    /// `0x1D29D8`: `Numb 1`–`Numb 3` written `1`–`3` (after the screen is
    /// loaded with its thread 0; the music's screen 7 isn't ported).
    pub fn setup(&self, screen: &mut Screen) {
        for (n, v) in [("Numb 1", "1"), ("Numb 2", "2"), ("Numb 3", "3")] {
            if let Some(k) = screen.find_name(n) {
                screen.set_text_raw(k, v);
            }
        }
    }

    /// `fe_mountainroom_object` (`0x1D2B18`): the title; `Group peak pass`,
    /// `Front`, the markers and `helptext` hidden; `level numb back` and
    /// `front` the level's digit texture (`nm<level>w`); `Peak pass text`
    /// 0 and `peak1`–`peak3` 1–3.
    pub fn object_made(&self, ctx: &Ctx, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let is = |n: &str| name_hash(n) == h;
        if is("screentitle") {
            screen.set_text_key(k, name_hash("kT_TITLETrophyRoom"));
        } else if is("Group peak pass") || is("Front") || is("helptext") || MARKERS.iter().any(|(p, n)| (0..*n).any(|i| is(&format!("{p}{i}")))) {
            screen.set_drawn(k, false);
        } else if is("level numb back") || is("level numb front") {
            let digit = char::from(b'0'.wrapping_add(self.level as u8));
            set_icon(ctx, screen, k, &format!("nm{digit}w"));
        } else if let Some(v) = ["Peak pass text", "peak1", "peak2", "peak3"].iter().position(|n| is(n)) {
            screen.elements[k].value = v as u32;
        }
    }

    /// `fe_mountainroom_markers` (`0x1D3388`): on each peak's race and
    /// freestyle paths, each entry's marker of its type, the next free one,
    /// shown, in `dot_visit arrow` with a medal held (below 4, unsigned)
    /// and `dot_loc arrow` without.
    pub fn markers(&self, ctx: &Ctx, screen: &mut Screen, t: &Tables, r: &Record) {
        let mut next = [0usize; 6];
        for peak in 0..3 {
            for path in 0..2 {
                for (goal, &(ty, _)) in t.paths[peak][path].iter().enumerate() {
                    if ty < 0 {
                        break;
                    }
                    let Some(&(prefix, n)) = MARKERS.get(ty as usize) else { continue };
                    let i = next[ty as usize];
                    next[ty as usize] += 1;
                    let held = (r.medal(peak, path, goal) as u32) < 4;
                    if i < n
                        && let Some(k) = screen.find_name(&format!("{prefix}{i}"))
                    {
                        set_icon(ctx, screen, k, if held { "dot_visit arrow" } else { "dot_loc arrow" });
                        screen.set_drawn(k, true);
                    }
                }
            }
        }
    }

    /// `fe_mountainroom_show_pass` (`0x1D3328`): `Group peak pass` shown,
    /// and `Front` once the pass's picture is in.
    pub fn show_pass(&self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("Group peak pass") {
            screen.set_drawn(k, true);
        }
        if self.pass.is_some()
            && let Some(k) = screen.find_name("Front")
        {
            screen.set_drawn(k, true);
        }
    }

    /// `0x1D2EE8` (the state's `+0x44`, before the screens' input): while
    /// `Group peak pass` is shown it takes every button, and Triangle
    /// (`UIPrevious`) plays sound 3 and hides it. The sound, if any.
    pub fn before_input(&self, screen: &mut Screen, previous: bool) -> Option<Option<u32>> {
        let g = screen.find_name("Group peak pass")?;
        if !screen.elements[g].is(flag::VISIBLE) {
            return None;
        }
        if previous {
            screen.set_drawn(g, false);
            return Some(Some(3));
        }
        Some(None)
    }

    /// `0x1D3168` and `0x1D3208`: once the pass's picture is in (here the
    /// tick after it was asked for), `peak pass` drawn with it; when the
    /// group is shown but not `Front`, shown again; the request given back.
    pub fn update(&mut self, screen: &mut Screen) {
        if !self.asked || !self.pictures.is_empty() {
            return;
        }
        let Some(k) = screen.find_name("peak pass") else { return };
        self.pass = Some(PASS_TEXTURE);
        set_loaded(screen, k, PASS_TEXTURE);
        let shown = |n: &str| screen.find_name(n).is_some_and(|k| screen.elements[k].is(flag::VISIBLE));
        if shown("Group peak pass") && !shown("Front") {
            self.show_pass(screen);
        }
        self.asked = false;
    }

    /// Focus (`fe_mountainroom_event`'s event 1): `helptext` shown with the
    /// item's help: `kT_HELPViewPass` (0), `kT_HELPViewTrophies` (1, and 2
    /// and 3 when open), `kT_MAPHELPLockedPeak2`/`3` while shut; any other
    /// value no key.
    pub fn focus(&self, screen: &mut Screen, value: u32) {
        let Some(k) = screen.find_name("helptext") else { return };
        let key = match value {
            0 => name_hash("kT_HELPViewPass"),
            1 => name_hash("kT_HELPViewTrophies"),
            2 if self.peak_open < 1 => name_hash("kT_MAPHELPLockedPeak2"),
            3 if self.peak_open < 2 => name_hash("kT_MAPHELPLockedPeak3"),
            2 | 3 => name_hash("kT_HELPViewTrophies"),
            _ => 0,
        };
        screen.set_drawn(k, true);
        screen.set_text_key(k, key);
    }
}

/// The peak room's goal rows (`fe_peakroom_object`, `0x441140`…): the
/// medal's back, the medal, the goal's name, its box, the check and the
/// cross, per row 0–4.
fn row_names(i: usize) -> [String; 6] {
    [format!("mdl_back{i}"), format!("mdl_{i}"), format!("txtmdl_{i}"), format!("{i}text blocks"), format!("{}check", i + 1), format!("{}nocheck", i + 1)]
}
const TROPHIES: [&str; 4] = ["trph_race", "trph_freestyle", "trph_explore", "trph_earn"];
const PATH_ITEMS: [&str; 4] = ["race", "freestyle", "explore", "earnings"];

/// `cFEStatePeakRoom` (id 44, 0xE4 bytes, vtable `0x4693C8`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PeakRoom {
    pub player: u8,
    pub character: u8,
    /// `+0xE0`.
    pub peak: usize,
}

impl PeakRoom {
    /// `fe_peakroom_object` (`0x1D3940`): the title by the peak
    /// (`kT_Peak1name`–`3name`); `helptext` hidden; each path's trophy its
    /// record's icon once the path is done, else hidden; the path items the
    /// path; every goal row's parts hidden, the row its value.
    pub fn object_made(&self, ctx: &Ctx, screen: &mut Screen, k: usize, t: &Tables, r: &Record) {
        let h = screen.elements[k].hash;
        if h == name_hash("screentitle") {
            let key = ["kT_Peak1name", "kT_Peak2name", "kT_Peak3name"][self.peak.min(2)];
            screen.set_text_key(k, name_hash(key));
        }
        if h == name_hash("helptext") {
            screen.set_drawn(k, false);
            return;
        }
        for path in 0..4 {
            if h == name_hash(TROPHIES[path]) {
                if r.path_done(self.peak, path) {
                    set_icon(ctx, screen, k, t.trophy(self.peak, path).2);
                } else {
                    screen.set_drawn(k, false);
                }
                return;
            }
            if h == name_hash(PATH_ITEMS[path]) {
                screen.elements[k].value = path as u32;
                return;
            }
        }
        for i in 0..5 {
            if row_names(i).iter().any(|n| name_hash(n) == h) {
                screen.set_drawn(k, false);
                screen.elements[k].value = i as u32;
                return;
            }
        }
    }

    /// Focus (`fe_peakroom_event`'s event 1): the help (`0x1D3F10`:
    /// `kT_HELPSelectGoal` on a path done, else `kT_HELP_LockedGoal`), then
    /// the path's goals (`fe_peakroom_show_goals` `0x1D3FC8`): every row
    /// hidden; each goal listed its name, box and back shown, and its medal
    /// (the medal record's icon) with the check, or the cross without one.
    pub fn focus(&self, ctx: &Ctx, screen: &mut Screen, t: &Tables, r: &Record, path: usize) {
        if let Some(k) = screen.find_name("helptext") {
            let key = if r.path_done(self.peak, path) { "kT_HELPSelectGoal" } else { "kT_HELP_LockedGoal" };
            screen.set_text_key(k, name_hash(key));
            screen.set_drawn(k, true);
        }
        for i in 0..5 {
            for n in row_names(i) {
                hide(screen, &n);
            }
        }
        for goal in 0..t.goal_count(self.peak, path) {
            let [back, medal, name, block, check, cross] = row_names(goal);
            let m = r.medal(self.peak, path, goal);
            if let Some(k) = screen.find_name(&name) {
                goal_name(ctx, screen, k, t, self.peak, path, goal);
                screen.set_drawn(k, true);
            }
            for n in [&block, &back] {
                if let Some(k) = screen.find_name(n) {
                    screen.set_drawn(k, true);
                }
            }
            if m == -1 {
                if let Some(k) = screen.find_name(&cross) {
                    screen.set_drawn(k, true);
                }
            } else {
                if let Some(k) = screen.find_name(&medal) {
                    set_icon(ctx, screen, k, t.medal(path, m.clamp(0, 3) as usize).1);
                    screen.set_drawn(k, true);
                }
                if let Some(k) = screen.find_name(&check) {
                    screen.set_drawn(k, true);
                }
            }
        }
    }

    /// Back: the four trophies hidden.
    pub fn back(&self, screen: &mut Screen) {
        for n in TROPHIES {
            hide(screen, n);
        }
    }
}

/// The trophy room's rows: the trophy, then the five goals.
const TROPHY_ROWS: [&str; 6] = ["trophy", "event_0", "event_1", "event_2", "event_3", "event_4"];

/// `cFEStateTrophyRoom` (id 45, 0xA0 bytes, vtable `0x4692F8`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TrophyRoom {
    pub player: u8,
    pub character: u8,
    /// `+0x54`, `+0x58`.
    pub peak: usize,
    pub path: usize,
    /// `+0x60`–`+0x70`: the trophy's and the four medals' pictures once in;
    /// `+0x74`… asked for and not yet in.
    pub textures: [Option<u16>; 5],
    pub asked: [bool; 5],
    /// `+0x9C`: the row focused (−1 none).
    pub focused: i32,
    pub pictures: Vec<Picture>,
}

impl TrophyRoom {
    /// `fe_trophyroom_new` (`0x1D42B0`) and `0x1D4960`: the trophy's
    /// picture asked for, and each of the path's four medals' that has a
    /// file (the outfit cache, kind 10).
    pub fn new(player: u8, character: u8, peak: usize, path: usize, t: &Tables) -> TrophyRoom {
        let mut r = TrophyRoom { player, character, peak: peak.min(2), path: path.min(3), textures: [None; 5], asked: [false; 5], focused: -1, pictures: Vec::new() };
        let mut files = vec![(0, t.trophy(r.peak, r.path).1.to_string())];
        files.extend((0..4).map(|m| (m + 1, t.medal(r.path, m).0.to_string())));
        for (i, file) in files {
            if i == 0 || !file.is_empty() {
                r.pictures.push(Picture { id: TROPHY_TEXTURE + i as u16, file, image: None });
                r.asked[i] = true;
            }
        }
        r
    }

    /// `fe_trophyroom_object` (`0x1D4438`): `bitmap` drawn by the row
    /// focused (none: hidden); `stats` hidden; the title by the path; the
    /// rows their index, those past the goals hidden and passed over, the
    /// trophy's row its record's name, the others the goals' names; the
    /// boxes past the goals hidden and passed over.
    pub fn object_made(&self, ctx: &Ctx, screen: &mut Screen, k: usize, t: &Tables, r: &Record) {
        let h = screen.elements[k].hash;
        if h == name_hash("bitmap") {
            self.show_bitmap(screen, r);
            return;
        }
        if h == name_hash("stats") {
            screen.set_drawn(k, false);
            return;
        }
        if h == name_hash("screentitle") {
            let key = ["kT_TITLERaceTrophy", "kT_TITLEFSTrophy", "kT_TITLEExploreTrophy", "kT_TITLEEarningsTrophy"][self.path];
            screen.set_text_key(k, name_hash(key));
            return;
        }
        let count = t.goal_count(self.peak, self.path);
        for (i, row) in TROPHY_ROWS.iter().enumerate() {
            if h == name_hash(row) {
                screen.elements[k].value = i as u32;
                if count < i {
                    screen.set_drawn(k, false);
                    screen.elements[k].set(flag::SKIP, true);
                } else if i == 0 {
                    screen.set_text_raw(k, t.trophy(self.peak, self.path).0);
                } else {
                    goal_name(ctx, screen, k, t, self.peak, self.path, i - 1);
                }
                return;
            }
            if h == name_hash(&format!("{i}text blocks")) {
                if count < i {
                    screen.set_drawn(k, false);
                    screen.elements[k].set(flag::SKIP, true);
                }
                return;
            }
        }
    }

    /// `0x1D47E8`: the trophy (row 0, its path done) or the goal's medal
    /// (held) drawn in `bitmap` once its picture is in; else hidden.
    pub fn show_bitmap(&self, screen: &mut Screen, r: &Record) {
        let Some(k) = screen.find_name("bitmap") else { return };
        let texture = match self.focused {
            0 if r.path_done(self.peak, self.path) => self.textures[0],
            v if v > 0 => match r.medal(self.peak, self.path, v as usize - 1) {
                -1 => None,
                m => self.textures.get(m as usize + 1).copied().flatten(),
            },
            _ => None,
        };
        match texture {
            Some(id) => {
                screen.set_drawn(k, true);
                set_loaded(screen, k, id);
            }
            None => screen.set_drawn(k, false),
        }
    }

    /// Focus (`0x1D46E0`'s event 1): the row kept, the bitmap, and the
    /// details (`0x1D48D8`: `stats` hidden on the trophy's row, else shown
    /// with the goal's detail).
    pub fn focus(&mut self, ctx: &Ctx, screen: &mut Screen, r: &Record, value: u32) {
        self.focused = value as i32;
        self.show_bitmap(screen, r);
        let Some(k) = screen.find_name("stats") else { return };
        if value == 0 {
            screen.set_drawn(k, false);
        } else {
            screen.set_drawn(k, true);
            goal_detail(ctx, screen, k, r, self.peak, self.path, value as usize - 1);
        }
    }

    /// `0x1D47A8` and `0x1D4A68`: the pictures still asked for (here in the
    /// tick after), each taken in and the bitmap drawn again.
    pub fn update(&mut self, screen: &mut Screen, r: &Record) {
        if !self.pictures.is_empty() {
            return;
        }
        for i in 0..5 {
            if std::mem::take(&mut self.asked[i]) {
                self.textures[i] = Some(TROPHY_TEXTURE + i as u16);
                self.show_bitmap(screen, r);
            }
        }
    }
}

/// The bio's characters' names in its string keys (`kT_DNA1Moby`…: the
/// tables at `0x45E5B8`, `0x45EEF0`, `0x45F350`, eight, twelve and four
/// keys a character) and in its pictures' elements (`0x45E090`).
const BIO_KEYS: [&str; 10] = ["Moby", "Kaori", "Allegra", "Mac", "Zoe", "Griff", "Elise", "Nate", "Psymon", "Viggo"];
const BIO_PICTURES: [&str; 10] = ["moby", "kaori", "aeriel", "mac", "zoe", "grommet", "elise", "roco", "psymon", "deiter"];

/// `cFEStateRiderBio` (id 15, vtable `0x46ADA0`; `fe_bio_new` `0x190890`):
/// `+0x48` the slot's character, `+0x4C` the page (0 the DNA, 1 the
/// favourites, 2 the questions, 3 the full bio).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Bio {
    pub player: u8,
    pub character: u8,
    pub page: u8,
}

impl Bio {
    /// `fe_bio_setup` (`0x1908F8`, after `14rid_prof` is loaded with its
    /// thread 0): `ListBox0000` given `kT_14Heading1`–`4` (each value 0);
    /// the page 0; the page and the character shown.
    pub fn setup(&mut self, ctx: &Ctx, screen: &mut Screen, first_name: &str) {
        if let Some(k) = screen.find_name("ListBox0000") {
            for n in 1..=4 {
                screen.list_add_key(ctx, k, name_hash(&format!("kT_14Heading{n}")), 0);
            }
        }
        self.page = 0;
        self.show_page(ctx, screen, first_name);
        self.show_character(screen);
    }

    /// `fe_bio_show_page` (`0x190A40`): each page's labels and texts shown
    /// and the others' hidden (the dashes with the DNA and the
    /// favourites), then its texts: `DNA1`–`DNA8` (`0x190E18`), `FAVES1`–
    /// `FAVES12` (`0x190F80`), `QNA1`–`QNA4` (`0x1910F8`) the character's
    /// keys; the full bio (`0x191260`) `BIOAutoScrollText` scrolled back
    /// and given `kT_FULLBIO1<first name>`.
    pub fn show_page(&self, ctx: &Ctx, screen: &mut Screen, first_name: &str) {
        let shown: &[&str] = match self.page {
            0 => &["DNALabels", "DNAText", "vertical dash", "horizontal dash"],
            1 => &["FavesLabels", "FavesText", "vertical dash", "horizontal dash"],
            2 => &["QNALabels", "QNAText"],
            3 => &["BIOAutoScrollText"],
            _ => return,
        };
        for n in ["DNALabels", "DNAText", "FavesLabels", "FavesText", "QNALabels", "QNAText", "BIOAutoScrollText", "vertical dash", "horizontal dash"] {
            if let Some(k) = screen.find_name(n) {
                screen.set_drawn(k, shown.contains(&n));
            }
        }
        let c = BIO_KEYS[usize::from(self.character).min(9)];
        let (kind, count) = match self.page {
            0 => ("DNA", 8),
            1 => ("FAVES", 12),
            2 => ("QNA", 4),
            _ => {
                if let Some(k) = screen.find_name("BIOAutoScrollText") {
                    screen.scroll_clear(k);
                    screen.scroll_set_key(ctx, k, name_hash(&format!("kT_FULLBIO1{first_name}")));
                }
                return;
            }
        };
        for i in 1..=count {
            if let Some(k) = screen.find_name(&format!("{kind}{i}")) {
                screen.set_text_key(k, name_hash(&format!("kT_{kind}{i}{c}")));
            }
        }
    }

    /// `fe_bio_show_character` (`0x190D10`): of the ten characters'
    /// pictures (`<name>` and `<name>_s`), the character's shown and the
    /// others hidden.
    pub fn show_character(&self, screen: &mut Screen) {
        for (i, name) in BIO_PICTURES.iter().enumerate() {
            let on = i == usize::from(self.character);
            for n in [name.to_string(), format!("{name}_s")] {
                if let Some(k) = screen.find_name(&n) {
                    screen.set_drawn(k, on);
                }
            }
        }
    }
}

/// The characters' faces (`0x440B78`), the cheat character select's first
/// picture.
const FACES: [&str; 10] = ["mobyface", "kaoriface", "allegraface", "macface", "zoeface", "griffface", "eliseface", "nateface", "psymonface", "viggoface"];
/// The select's six pictures (`0x440BA0`).
const PICS: [&str; 6] = ["pic1", "pic2", "pic3", "pic4", "pic5", "pic6"];
/// A picture's box (`fe2_static_init`): `0x4C60A8` (100, 128), focused
/// `0x4C60B8` (130, 166).
const PIC_SIZE: [f32; 2] = [100.0, 128.0];
const PIC_FOCUSED: [f32; 2] = [130.0, 166.0];

/// `cFEStateCheatCharSelect` (id 10, 0x1E4 bytes, vtable `0x46CB70`;
/// `fe_cheatchar_new` `0x182290(…, parent, slot, character)`): the
/// character's own face first, then each extra character it owns in the
/// rewards file's order (type 8, owned by the record's id bit,
/// `0x157F50`): `+0x78` the count, `+0x7C` the ids (the first 0), `+0xF4`
/// the faces, `+0x16C` the names (the first the character's first name).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CheatChar {
    pub player: u8,
    pub entries: Vec<(u8, String, String)>,
    /// `+0x70`: the id chosen (0 the character's own); `+0x74` chosen.
    pub chosen: u32,
    pub done: bool,
}

impl CheatChar {
    /// `fe_cheatchar_new`: `owned` the record's extra characters, a bit per
    /// id from 10.
    pub fn new(player: u8, character: u8, first_name: &str, t: &Tables, owned: u32) -> CheatChar {
        let mut entries = vec![(0, FACES[usize::from(character).min(9)].to_string(), first_name.to_string())];
        for (name, (face, _, word)) in t.names.types[8].iter().zip(&t.names.records[8]) {
            let id = (word >> 24) as u8;
            if (10..30).contains(&id) && owned >> (id - 10) & 1 != 0 {
                entries.push((id, face.clone(), name.clone()));
            }
        }
        CheatChar { player, entries, chosen: 0, done: false }
    }

    /// `0x1824F8` (objects): `6pics` the value 0, running across, its count
    /// the entries' when more than five; `arrowleft` and `arrowright` shown
    /// with more than six; `nametext` emptied; `pic1`–`pic6` their index,
    /// the first at the focused box, each its entry's face, those past the
    /// entries hidden and passed over.
    pub fn object_made(&self, ctx: &Ctx, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let n = self.entries.len();
        if h == name_hash("6pics") {
            screen.elements[k].value = 0;
            screen.elements[k].set(flag::DOWN, false);
            if n > 5 {
                screen.menu_set_count(k, n as u8);
            }
        } else if h == name_hash("arrowleft") || h == name_hash("arrowright") {
            screen.set_drawn(k, n > 6);
        } else if h == name_hash("nametext") {
            screen.set_text_raw(k, "");
        } else if let Some(i) = PICS.iter().position(|p| name_hash(p) == h) {
            screen.elements[k].value = i as u32;
            if i == 0 {
                screen.set_size(k, PIC_FOCUSED);
            }
            match self.entries.get(i) {
                Some(e) => set_icon(ctx, screen, k, &e.1),
                None => {
                    screen.set_drawn(k, false);
                    screen.elements[k].set(flag::SKIP, true);
                }
            }
        }
    }

    fn first(screen: &Screen) -> usize {
        screen.find_name("6pics").and_then(|m| match &screen.elements[m].data {
            crate::ui::Data::Menu(menu) => Some(usize::from(menu.first)),
            _ => None,
        }).unwrap_or(0)
    }

    /// `fe_cheatchar_event` (`0x182700`): focus lost, the picture's box
    /// back; focus, the focused box and `nametext` the entry's name (the
    /// value plus the menu's first shown); chosen, its id (0 for the first)
    /// set as the slot's cheat character and committed, `+0x74` set, closed;
    /// back, none, closed. Whether it closes.
    pub fn event(&mut self, screen: &mut Screen, k: usize, event: u32) -> bool {
        let at = screen.elements[k].value as usize + Self::first(screen);
        match event {
            2 => screen.set_size(k, PIC_SIZE),
            1 => {
                screen.set_size(k, PIC_FOCUSED);
                if let (Some(t), Some(e)) = (screen.find_name("nametext"), self.entries.get(at)) {
                    let name = e.2.clone();
                    screen.set_text_raw(t, &name);
                }
            }
            5 => {
                self.chosen = if at == 0 { 0 } else { self.entries.get(at).map_or(0, |e| u32::from(e.0)) };
                self.done = true;
                return true;
            }
            6 => {
                self.chosen = 0;
                return true;
            }
            _ => {}
        }
        false
    }

    /// `0x182878` (the menu's questions): 1 an item within the entries; 5
    /// (scrolled) the pictures again from the first shown (`0x1828E0`),
    /// then both; 7–9 the thread; else both.
    pub fn ask(&self, ctx: &Ctx, screen: &mut Screen, n: u32, index: u8) -> u32 {
        match n {
            1 => u32::from(usize::from(index) < self.entries.len()),
            5 => {
                let first = Self::first(screen);
                for (i, p) in PICS.iter().enumerate() {
                    if let (Some(k), Some(e)) = (screen.find_name(p), self.entries.get(first + i)) {
                        let face = e.1.clone();
                        set_icon(ctx, screen, k, &face);
                    }
                }
                0x101
            }
            7..=9 => 0x100,
            _ => 0x101,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_counts() {
        let mut t = Tables::default();
        t.paths[0][0] = [(0, 1), (1, 2), (-1, 0), (0, 0), (0, 0)];
        t.paths[0][1] = [(-1, 0); 5];
        t.paths[1][0] = [(0, 0); 5];
        assert_eq!(t.goal_count(0, 0), 2);
        assert_eq!(t.goal_count(0, 1), 0);
        assert_eq!(t.goal_count(1, 0), 5);
        assert_eq!(t.kind_total(8), 20);
    }
}
