//! The career stats (`cFEStateCareerStats`, id 0x2A, vtable `0x473478`,
//! `35car_stat`; `docs/code/frontend.md`, *The career stats*, read
//! 2026-10-11): the lodge's rider details' Career Stats. Four pages,
//! switched by Left and Right: the highlights (the career-best levels'
//! goals and the monster tricks they unlock), the race platinums, the
//! freestyle platinums and the rider's bests. Up and Down scroll the first
//! three.
//!
//! What it reads of the career comes in as a [`Stats`] (the game reads the
//! profile through the back end's interfaces).

use crate::overlay::time_text;
use crate::ui::{Ctx, Screen};
use ssx3_formats::lui::name_hash;

/// `0x477D10`: the race page's events by row (each peak's back-country
/// race first), and `0x477D30` their peaks.
pub const RACE_EVENTS: [u8; 8] = [14, 0, 1, 15, 2, 3, 16, 4];
const RACE_PEAKS: [u8; 8] = [0, 0, 0, 1, 1, 1, 2, 2];
/// `0x477D50`: the freestyle page's events by row, four a peak (the back
/// country's first).
pub const FREESTYLE_EVENTS: [u8; 12] = [14, 5, 8, 11, 15, 6, 9, 12, 16, 7, 10, 13];

/// The event type a race row's medal and target are read for: the back
/// country's rival time challenge (4) on each peak's first row, else a
/// race (0).
pub fn race_type(row: usize) -> u8 {
    if row.is_multiple_of(3) { 4 } else { 0 }
}

/// The same for a freestyle row: the rival points challenge (5) on each
/// peak's first, else the event's own type (`newrace_type_of_event`).
pub fn freestyle_type(row: usize) -> u8 {
    if row & 3 == 0 { 5 } else { crate::overlay::event_type_of_event(u32::from(FREESTYLE_EVENTS[row])) }
}

/// `0x4417A0`: the eight career goals' string keys (`kT_STAT…`, a level's
/// number after them).
const GOAL_KEYS: [&str; 8] = ["kT_STATStayOnRail", "kT_STATHoldHandplt", "kT_STATStayInAir", "kT_STATKOPeopleRace", "kT_STATDoUberGrind", "kT_STATDoSupUber", "kT_STATGetPoints", "kT_CMNDoXCombo"];
/// `0x441740`: the named combination each goal level unlocks (24, three a
/// goal).
pub const MONSTER_TRICKS: [u32; 24] = [1, 3, 4, 5, 6, 7, 2, 8, 10, 12, 11, 19, 18, 22, 23, 9, 24, 20, 13, 15, 14, 17, 21, 16];

/// What the career stats read of one character's career.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    /// The peak 2 and 3 passes not yet given (the record's flags, bits 12
    /// and 13: `0x157BE0`).
    pub peak_locked: [bool; 2],
    /// The eight career-best levels, 0–3 (`score_best_level_of`).
    pub best_levels: [u8; 8],
    /// The ten career bests, value and event (`0x1552F8`, the record's
    /// `+0xDE4`).
    pub bests: [(u32, u32); 10],
    /// Each race and freestyle row's medal platinum (`reward_medal` 0 for
    /// the row's type and event).
    pub race_platinum: [bool; 8],
    pub freestyle_platinum: [bool; 12],
    /// Each row's platinum target (`newrace_platinum_target`; 0 none): a
    /// race's in seconds, a freestyle event's in points.
    pub race_targets: [i32; 8],
    pub freestyle_targets: [i32; 12],
}

/// The state (0x74 bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CareerStats {
    pub player: u8,
    pub character: u8,
    /// `+0x48`: the page, 0–3.
    pub page: i32,
    /// `+0x4C`, `+0x50`, `+0x54`: the first row shown of the highlights,
    /// the races and the freestyle events.
    pub first: [i32; 3],
    /// `+0x58`, `+0x5C`, `+0x60`: the race rows, the platinums among them
    /// and a bit per platinum; `+0x68`, `+0x6C`, `+0x70` the freestyle
    /// ones.
    pub race_rows: i32,
    pub race_count: i32,
    pub race_bits: u32,
    pub fs_rows: i32,
    pub fs_count: i32,
    pub fs_bits: u32,
    pub stats: Stats,
    /// Each named combination's name and the jump it names, spelled
    /// (`trick_name_spell`, `trick_named_combo_name`), by id.
    pub combos: Vec<(String, String)>,
}

/// The menus of the four pages (`0x1F5BF0`), one active.
const MENUS: [&str; 4] = ["highlightsMenu", "race_platinumdummyMenu", "fs_platinumdummyMenu", "ridersbestDummyMenu"];

fn shown(s: &mut Screen, name: &str, on: bool) {
    if let Some(k) = s.find_name(name) {
        s.set_drawn(k, on);
    }
}

fn raw(s: &mut Screen, name: &str, text: &str) {
    if let Some(k) = s.find_name(name) {
        s.set_text_raw(k, text);
    }
}

impl CareerStats {
    /// `fe_careerstats_new` (`0x1F54F8`) and the counts of its setup
    /// (`fe_careerstats_count`, `0x1F6F78`): peak 1's rows always, peak 2's
    /// (3 races, 4 freestyle events) and peak 3's (2, 4) while their pass
    /// is given; the platinums among all eight races and twelve freestyle
    /// events, whatever their peak.
    pub fn new(player: u8, character: u8, stats: Stats, combos: Vec<(String, String)>) -> CareerStats {
        let mut c = CareerStats { player, character, stats, combos, ..CareerStats::default() };
        for (peak, races) in [(0usize, 3), (1, 3), (2, 2)] {
            if peak == 0 || !c.stats.peak_locked[peak - 1] {
                c.race_rows += races;
                c.fs_rows += 4;
            }
        }
        for i in 0..8 {
            if c.stats.race_platinum[i] {
                c.race_bits |= 1 << i;
                c.race_count += 1;
            }
        }
        for i in 0..12 {
            if c.stats.freestyle_platinum[i] {
                c.fs_bits |= 1 << i;
                c.fs_count += 1;
            }
        }
        c
    }

    /// `fe_careerstats_setup` (`0x1F5550`, after `35car_stat` is loaded
    /// with its thread 0): every field cleared (the page, the scrolls, the
    /// counts), the counts made (`0x1F6F78`), the page's groups shown
    /// (`0x1F5A80`); the music's screen 8 (`fe_music_screen`, the front end's setup).
    pub fn setup(&mut self, screen: &mut Screen) {
        let (stats, combos) = (std::mem::take(&mut self.stats), std::mem::take(&mut self.combos));
        *self = CareerStats::new(self.player, self.character, stats, combos);
        self.show_groups(screen);
    }

    /// `fe_careerstats_groups` (`0x1F5A80`): the four pages' groups hidden
    /// and the page's shown; the dashes drawn with the race and freestyle
    /// pages only.
    pub fn show_groups(&self, screen: &mut Screen) {
        let groups = ["highlights", "race_platinum", "freestyle_platinum", "ridersbest"];
        for g in groups {
            shown(screen, g, false);
        }
        if let Some(g) = groups.get(self.page as usize) {
            shown(screen, g, true);
        }
        let dashes = !matches!(self.page, 0 | 3);
        shown(screen, "horizontal dash", dashes);
        shown(screen, "vertical dash", dashes);
    }

    /// `fe_careerstats_page` (`0x1F5BF0`): the page kept, the four menus
    /// made inactive and the page's active, its rows filled. The menus to
    /// (de)activate, in order, for the caller (which holds the owner).
    pub fn set_page(&mut self, ctx: &Ctx, screen: &mut Screen, page: i32) -> Vec<(usize, bool)> {
        self.page = page;
        let mut act: Vec<(usize, bool)> = MENUS.iter().filter_map(|m| screen.find_name(m)).map(|k| (k, false)).collect();
        if let Some(k) = MENUS.get(page as usize).and_then(|m| screen.find_name(m)) {
            act.push((k, true));
        }
        match page {
            0 => self.fill_highlights(ctx, screen),
            1 => self.fill_races(screen),
            2 => self.fill_freestyle(screen),
            3 => self.fill_bests(screen),
            _ => {}
        }
        act
    }

    /// `fe_careerstats_highlights` (`0x1F5DE8`): the arrows by the scroll
    /// (up past the first row, down while three more rows than shown
    /// remain of the 24); three rows from the first: `hl<n>` the goal's
    /// level (`kT_STAT…<level>`), its tick or its box by whether the
    /// career's best level is past it, `hlsec<n>` "<name> Monster Trick",
    /// `hlsec<n>a` the trick spelled once unlocked, else
    /// `kT_FEUnlockMonsterTrick`.
    pub fn fill_highlights(&self, _ctx: &Ctx, screen: &mut Screen) {
        let first = self.first[0];
        shown(screen, "HL_arrowup", first >= 1);
        shown(screen, "HL_arrowdown", first + 3 < 0x18);
        for n in 1..=3 {
            let i = (first + n - 1) as usize;
            let (goal, level) = (i / 3, i % 3);
            let mut done = false;
            if let Some(k) = screen.find_name(&format!("hl{n}")) {
                screen.set_text_key(k, name_hash(&format!("{}{}", GOAL_KEYS.get(goal).copied().unwrap_or(""), level + 1)));
                done = level < usize::from(self.stats.best_levels.get(goal).copied().unwrap_or(0));
                shown(screen, &format!("checkmark{n}"), done);
                shown(screen, &format!("checkbox{n}"), !done);
            }
            let combo = MONSTER_TRICKS.get(i).copied().unwrap_or(0) as usize;
            let (name, parts) = self.combos.get(combo).cloned().unwrap_or_default();
            raw(screen, &format!("hlsec{n}"), &format!("{name} Monster Trick"));
            if let Some(k) = screen.find_name(&format!("hlsec{n}a")) {
                if done {
                    screen.set_text_raw(k, &parts);
                } else {
                    screen.set_text_key(k, name_hash("kT_FEUnlockMonsterTrick"));
                }
            }
        }
    }

    /// `fe_careerstats_races` (`0x1F6128`): the arrows (down while five
    /// more rows than shown remain), `race_medals` "<platinums> / <rows>",
    /// then five rows from the first: the peak's number, the event's name
    /// ("<name> Race" on each peak's first), the platinum time and the
    /// medal while platinum; a row past the list hidden.
    pub fn fill_races(&self, screen: &mut Screen) {
        let first = self.first[1];
        shown(screen, "race_arrowup", first >= 1);
        shown(screen, "race_arrowdown", first + 5 < self.race_rows);
        raw(screen, "race_medals", &format!("{} / {}", self.race_count, self.race_rows));
        for n in 0..5 {
            let i = first + n;
            if i < self.race_rows {
                let i = i as usize;
                raw(screen, &format!("race_peakNum{n}"), &format!("{}", RACE_PEAKS[i] + 1));
                let name = crate::eventselect::event_name(RACE_EVENTS[i]);
                let name = if i.is_multiple_of(3) { format!("{name} Race") } else { name.to_string() };
                raw(screen, &format!("race_track{n}"), &name);
                raw(screen, &format!("time{n}"), &time_text(self.stats.race_targets[i]));
                shown(screen, &format!("race_medal{n}"), self.race_bits & 1 << i != 0);
            } else {
                for f in ["race_peakNum", "race_track", "time", "race_medal"] {
                    shown(screen, &format!("{f}{n}"), false);
                }
            }
        }
    }

    /// `fe_careerstats_freestyle` (`0x1F64D8`): as the races, the peak by
    /// the row (four a peak), "<name> Jam" on each peak's first, the
    /// platinum points.
    pub fn fill_freestyle(&self, screen: &mut Screen) {
        let first = self.first[2];
        shown(screen, "fs_arrowup", first >= 1);
        shown(screen, "fs_arrowdown", first + 5 < self.fs_rows);
        raw(screen, "fs_medals", &format!("{} / {}", self.fs_count, self.fs_rows));
        for n in 0..5 {
            let i = first + n;
            if i < self.fs_rows {
                let i = i as usize;
                raw(screen, &format!("fs_peakNum{n}"), &format!("{}", i / 4 + 1));
                let name = crate::eventselect::event_name(FREESTYLE_EVENTS[i]);
                let name = if i & 3 == 0 { format!("{name} Jam") } else { name.to_string() };
                raw(screen, &format!("fs_track{n}"), &name);
                raw(screen, &format!("fs_points{n}"), &format!("{}", self.stats.freestyle_targets[i]));
                shown(screen, &format!("fs_medal{n}"), self.fs_bits & 1 << i != 0);
            } else {
                for f in ["fs_peakNum", "fs_track", "fs_points", "fs_medal"] {
                    shown(screen, &format!("{f}{n}"), false);
                }
            }
        }
    }

    /// `fe_careerstats_bests` (`0x1F68D8`): the rider's bests (profile 0's
    /// record of rider 0's character): each its value and "[<event>]", or
    /// "-" and "- - -" while none; handplants and air time in seconds, the
    /// longest rail × 0.01 in metres (gp−0x5548); the best combo under
    /// `kT_ovrcmnBestCombo`.
    pub fn fill_bests(&self, screen: &mut Screen) {
        let b = &self.stats.bests;
        let rows: [(usize, &str, &str, u8); 7] = [
            (0, "ko", "ko_event", 0),
            (5, "handplants", "handplants_event", 1),
            (1, "ubers", "ubers_event", 0),
            (2, "superubers", "superubers_event", 0),
            (3, "ubergrinds", "ubergrinds_event", 0),
            (6, "longrail", "longrail_event", 2),
            (7, "airtime", "airtime_event", 1),
        ];
        for (i, value, event, unit) in rows {
            let (v, e) = b[i];
            if (v as i32) < 1 {
                raw(screen, value, "-");
                raw(screen, event, "- - -");
            } else {
                let text = match unit {
                    1 => format!("{} sec.", v as i32),
                    2 => format!("{:.1} m.", v as i32 as f32 * 0.01),
                    _ => format!("{}", v as i32),
                };
                raw(screen, value, &text);
                raw(screen, event, &format!("[{}]", crate::eventselect::event_name(e as u8)));
            }
        }
        if let Some(k) = screen.find_name("favoriteEvent_label") {
            screen.set_text_key(k, name_hash("kT_ovrcmnBestCombo"));
        }
        let combo = b[4].0 as i32;
        raw(screen, "favoriteEvent", &if combo < 1 { "-".to_string() } else { format!("{combo}") });
    }

    /// `fe_careerstats_input` (`0x1F5710`): Left a page back (wrapping to
    /// the last; the thread `hll`), else Right a page on (wrapping to the
    /// first; `hlr`), the page then set and its groups shown; then on the
    /// first three pages Up scrolls a row back while not at the first,
    /// Down a row on while more remain (the thread `<page> up` or `down`,
    /// sound 2; sound 4 at the end). The sound (1 for a page) and whether
    /// it took the input; the menus to (de)activate.
    pub fn input(&mut self, ctx: &Ctx, screen: &mut Screen, input: &crate::ui::Input) -> (Option<u32>, bool, Vec<(usize, bool)>) {
        let [up, down, left, right] = input.dirs;
        let mut sound = None;
        let mut took = false;
        let mut act = Vec::new();
        if left || right {
            if let Some(f) = screen.labelled(if left { "hll" } else { "hlr" }) {
                screen.play(f, true);
            }
            let mut page = self.page + if left { -1 } else { 1 };
            if page < 0 {
                page = 3;
            } else if page > 3 {
                page = 0;
            }
            sound = Some(1);
            took = true;
            act = self.set_page(ctx, screen, page);
            self.show_groups(screen);
        }
        let page = self.page;
        if !(0..3).contains(&page) || !(up || down) {
            return (sound, took, act);
        }
        let p = page as usize;
        let (rows, shown) = match page {
            0 => (0x18, 3),
            1 => (self.race_rows, 5),
            _ => (self.fs_rows, 5),
        };
        let can = if up { self.first[p] >= 1 } else { self.first[p] + shown < rows };
        if !can {
            return (Some(4), took, act);
        }
        self.first[p] += if up { -1 } else { 1 };
        match page {
            0 => self.fill_highlights(ctx, screen),
            1 => self.fill_races(screen),
            _ => self.fill_freestyle(screen),
        }
        let thread = ["high", "race", "free"][p];
        if let Some(f) = screen.labelled(&format!("{thread} {}", if up { "up" } else { "down" })) {
            screen.play(f, true);
        }
        (Some(2), true, act)
    }
}
