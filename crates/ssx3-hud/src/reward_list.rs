//! The rewards' list after an event (16, `62reward_list`, vtable
//! `0x471D48`; read 2026-10-11, `docs/code/ui.md` *The rewards' list*): the
//! prize money and, milestone by milestone, what the career gave
//! (`reward_event_result`'s log at `0x4C38F0`), nine lines at a time.
//!
//! The log (`0x158F90`): `+0x00` the session's total, `+0x04` the outfit
//! item given (kind 9), from `+0x06` per milestone (32) ten bytes: kinds
//! 0–7 a count, kind 8 the character, kind 9 an outfit item given; `+0x174`
//! per kind 0–7 a bit array of the values given (`0x15A698` writes it).
//! The values' names are the rewards file's ([`RewardNames`]).

use crate::ui::{self, Ctx, Screen, flag};
use ssx3_formats::lui::name_hash;

/// The rewards file's records' sizes by type (`docs/formats/rewards.md`).
const RECORD: [usize; 9] = [12, 12, 8, 16, 16, 16, 16, 16, 16];

/// The rewards file's names by type (`DATA/BE/RWRDPS2.DAT`, the first
/// word of each record, a string offset from 1 in the pool).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RewardNames {
    pub types: [Vec<String>; 9],
    /// Each record's second and third strings (`+0x04`, `+0x08`: a
    /// trophy's or medal's picture file and its icon's texture name, a
    /// pass's picture file, an extra character's face and help) and its
    /// fourth word (`+0x0C`, the packed word: an extra character's id in
    /// bits 24–31), by type.
    pub records: [Vec<(String, String, u32)>; 9],
}

impl RewardNames {
    pub fn parse(d: &[u8]) -> Option<RewardNames> {
        let word = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let mut at = 0;
        let mut sections = Vec::new();
        for _ in 0..9 {
            let t = word(at)? as usize;
            let n = word(at + 4)? as usize;
            at += 8;
            let size = *RECORD.get(t)?;
            sections.push((t, at, n));
            at += n * size;
        }
        let pool = at + 4;
        let text = |off: u32| -> String {
            if off == 0 {
                return String::new();
            }
            let a = pool + off as usize - 1;
            let end = d[a.min(d.len())..].iter().position(|&c| c == 0).map_or(d.len(), |e| a + e);
            String::from_utf8_lossy(&d[a.min(end)..end]).into_owned()
        };
        let mut names = RewardNames::default();
        for (t, o, n) in sections {
            names.types[t] = (0..n).map(|k| word(o + k * RECORD[t]).map_or_else(String::new, text)).collect();
            let field = |k: usize, f: usize| if 4 * f < RECORD[t] { word(o + k * RECORD[t] + 4 * f).unwrap_or(0) } else { 0 };
            names.records[t] = (0..n).map(|k| (text(field(k, 1)), if RECORD[t] > 8 { text(field(k, 2)) } else { String::new() }, field(k, 3))).collect();
        }
        Some(names)
    }

    /// `0x15AFB0(table, kind, index)`: a value's name by the log's kind,
    /// the file's type of the same number (the table keeps the figures,
    /// kind 7, at `+0x20` and the videos, kind 6, at `+0x24`, the counts
    /// likewise swapped, `0x157380`, `0x1573A0`); kind 9 none.
    pub fn name(&self, kind: u32, index: i64) -> &str {
        let t = match kind {
            0..=8 => kind as usize,
            _ => return "",
        };
        usize::try_from(index).ok().and_then(|i| self.types[t].get(i)).map_or("", String::as_str)
    }
}

/// What the rewards' list reads: the prize paid and the medal (the Reward
/// interface's `+0x10`, `+0x14`), and the log's entries (milestone, kind,
/// value) as granted.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RewardLog {
    pub prize: u32,
    pub medal: Option<u8>,
    pub granted: Vec<(u32, u32, u32)>,
    /// The outfit item given (kind 9; the log's `+0x04`): its name (the
    /// item's `+0x14`) and whether it is a board graphic (its flags'
    /// 0x800).
    pub outfit: Option<(String, bool)>,
}

impl RewardLog {
    /// `0x15A760` (the log's counts summed) above 0, or a prize: the list
    /// has something to show (`ov_after_close`, `ov_open_event_screen`).
    pub fn any(&self) -> bool {
        self.prize != 0 || self.granted.iter().any(|&(m, k, v)| m < 32 && k < 10 && (k != 8 || v != 0))
    }
}

/// The milestones' headers (`0x441868`).
const HEADERS: [&str; 32] = [
    "kT_REWMtnConquer",
    "kT_REWAllEvents",
    "kT_REWPeak1Comp",
    "kT_REWPeak2Comp",
    "kT_REWPeak3Comp",
    "kT_REWRaceGoalPK1",
    "kT_REWRaceGoalPK1",
    "kT_REWRaceGoalPK1",
    "kT_REWFSGoalPk3",
    "kT_REWFSGoalPk3",
    "kT_REWFSGoalPk3",
    "kT_REWExploreGoalPk1",
    "kT_REWExploreGoalPk1",
    "kT_REWExploreGoalPk1",
    "kT_REWEarningsGoalPk1",
    "kT_REWEarningsGoalPk1",
    "kT_REWEarningsGoalPk1",
    "kT_REWGoldEarned",
    "kT_REWGoldEarned",
    "kT_REWGoldEarned",
    "kT_REWHapinessRace",
    "kT_REWRuthlessRace",
    "kT_REWThroneRace",
    "kT_REWHapinessFS",
    "kT_REWRuthlessFS",
    "kT_REWThroneFS",
    "kT_REWPeak1Race",
    "kT_REWPeak2Race",
    "kT_REWPeak3Race",
    "kT_REWPeak1FS",
    "kT_REWPeak2FS",
    "kT_REWPeak3FS",
];

/// The kinds' labels (`0x4418E8`; kind 2, the passes, has none).
/// A label's one string placeholder filled: the texts write it as `%s` or
/// `%S` (the game's formatter takes either; `kT_REWAccessory` is "Accessory [%S]").
fn sub(label: &str, name: &str) -> String {
    match label.find("%s").into_iter().chain(label.find("%S")).min() {
        Some(i) => format!("{}{name}{}", &label[..i], &label[i + 2..]),
        None => label.to_string(),
    }
}

const KIND_LABELS: [&str; 9] = ["kT_REWTrophy", "kT_REWMedal", "", "kT_REWPoster", "kT_REWTradeCard", "kT_REWArt", "kT_REWVideo", "kT_REWToy", "kT_REWCheatChar"];

/// The list's indent (`0x470058`).
/// A greyed line's colour (`0x1FFD50`'s `+0x88`: A 1, then gp−0x553C,
/// −0x5538, −0x5534), ARGB.
const LINE_GREYED: [f32; 4] = [1.0, 0.396_078_47, 0.721_568_64, 0.788_235_37];
const INDENT: &str = "      ";

/// The lines `0x1FF800` gives, in order (it is asked one line at a time,
/// or with −1 to count them): the prize (`kT_CMNCashEarnedNum` of
/// `fe_format_money`), then for each milestone with something its header
/// (`kT_REWPlatEarned` for 17–19 with platinum, else its own) and its
/// rewards: kinds 0–7 by ascending value (a cursor per kind runs on across
/// the milestones), the pass's own name or the kind's label of the value's
/// name, indented; a character (kind 8, past 9) `kT_REWCheatChar` of its
/// name; an outfit item (kind 9) `kT_REWAccessory`, or
/// `kT_REWBoardGraphic` for a board's, of its name.
pub fn lines(ctx: &Ctx, log: &RewardLog, names: &RewardNames) -> Vec<String> {
    let st = |key: &str| ctx.strings.get(name_hash(key)).unwrap_or("").to_string();
    let mut out = Vec::new();
    if log.prize != 0 {
        out.push(st("kT_CMNCashEarnedNum").replacen("%s", &crate::charequip::money(log.prize as i32), 1).replacen("%S", &crate::charequip::money(log.prize as i32), 1));
    }
    let mut counts = [[0u32; 8]; 32];
    let mut bits: [Vec<u32>; 8] = Default::default();
    let mut character = [0u32; 32];
    let mut outfit = [false; 32];
    for &(m, k, v) in &log.granted {
        let m = m as usize;
        if m >= 32 {
            continue;
        }
        match k {
            0..=7 => {
                counts[m][k as usize] += 1;
                bits[k as usize].push(v);
            }
            8 => character[m] = v & 0xFF,
            9 => outfit[m] = true,
            _ => {}
        }
    }
    for b in &mut bits {
        b.sort_unstable();
        b.dedup();
    }
    let mut cursor = [0u32; 8];
    for m in 0..32 {
        let header = out.len();
        out.push(String::new());
        for k in 0..8 {
            let mut left = counts[m][k];
            while left > 0 {
                let v = cursor[k];
                if bits[k].contains(&v) {
                    left -= 1;
                    let name = names.name(k as u32, i64::from(v));
                    out.push(if k == 2 { format!("{INDENT}{}", st(name)) } else { format!("{INDENT}{}", sub(&st(KIND_LABELS[k]), name)) });
                }
                cursor[k] = v + 1;
                if cursor[k] > 0x400 {
                    break;
                }
            }
        }
        if character[m] > 9 {
            let name = names.name(8, i64::from(character[m]) - 10);
            out.push(format!("{INDENT}{}", sub(&st(KIND_LABELS[8]), name)));
        }
        if outfit[m]
            && let Some((name, board)) = &log.outfit
        {
            out.push(format!("{INDENT}{}", sub(&st(if *board { "kT_REWBoardGraphic" } else { "kT_REWAccessory" }), name)));
        }
        if out.len() == header + 1 {
            out.pop();
        } else {
            let key = if (17..20).contains(&m) && log.medal == Some(0) { "kT_REWPlatEarned" } else { HEADERS[m] };
            out[header] = st(key);
        }
    }
    out
}

/// The overlay's state: `+0x9C` the lines' count, `+0x48` the title set.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RewardList {
    pub lines: Vec<String>,
    titled: bool,
}

impl RewardList {
    /// The setup (`0x1FF5D8`) after `62reward_list` and `OV_darkblue` are
    /// loaded with their threads 0 and the HUD hidden: the lines counted;
    /// `Menu0000` not wrapping, its count the lines' when more than it
    /// shows, else silent as it moves; `up` and `down` hidden.
    pub fn setup(ctx: &Ctx, screen: &mut Screen, log: &RewardLog, names: &RewardNames) -> RewardList {
        let r = RewardList { lines: lines(ctx, log, names), titled: false };
        if let Some(m) = screen.find_name("Menu0000") {
            screen.elements[m].set(flag::WRAP, false);
            let shown = match &screen.elements[m].data {
                ui::Data::Menu(menu) => usize::from(menu.shown),
                _ => 0,
            };
            if shown < r.lines.len() {
                screen.menu_set_count(m, r.lines.len() as u8);
            } else if let ui::Data::Menu(menu) = &mut screen.elements[m].data {
                menu.flags |= 8;
            }
        }
        for name in ["up", "down"] {
            if let Some(k) = screen.find_name(name) {
                screen.elements[k].set(flag::VISIBLE, false);
            }
        }
        r
    }

    /// The transition in (`0x1FFFC0`), once: `title_rewardlisting` the
    /// event (a rival points challenge "%S - Jam", a peak challenge its
    /// name, else "%S - %s" with the kind's word) and `1text`
    /// `kT_OVRCMNCongratUser` of the player's name. Done at once.
    pub fn transition_in(&mut self, ctx: &Ctx, screen: &mut Screen, event: &str, kind: u8, event_type: u8, player: &str) -> bool {
        if !self.titled {
            let st = |key: &str| ctx.strings.get(name_hash(key)).unwrap_or("").to_string();
            let title = if event_type == 5 {
                format!("{event} - Jam")
            } else if (5..12).contains(&event_type) {
                st(["", "", "", "", "", "", "kT_EventPk1Race", "kT_EventPk2Race", "kT_EventAllPeakRace", "kT_EventPk1Jam", "kT_EventPk2Jam", "kT_EventAllPeakJam"][usize::from(event_type)])
            } else {
                let word = match kind {
                    0 | 5 => st("kT_cmnRaceCaps"),
                    1 => st("kT_cmnSlopeCaps"),
                    2 => st("kT_cmnBigAirCaps"),
                    3 => st("kT_cmnPipeCaps"),
                    _ => String::new(),
                };
                format!("{event} - {word}")
            };
            if let Some(k) = screen.find_name("title_rewardlisting") {
                screen.set_text_raw(k, &title);
            }
            if let Some(k) = screen.find_name("1text") {
                screen.set_text_raw(k, &st("kT_OVRCMNCongratUser").replacen("%s", player, 1).replacen("%S", player, 1));
            }
        }
        self.titled = true;
        false
    }

    /// `0x1FFD50(first)`: the nine lines `0`–`8` from `first`, greyed and
    /// passed over when there are fewer than ten; `up` while scrolled,
    /// `down` while lines lie below.
    pub fn fill(&self, screen: &mut Screen, first: usize) {
        for i in 0..9 {
            let Some(k) = screen.find_name(&i.to_string()) else { continue };
            screen.set_text_raw(k, self.lines.get(first + i).map_or("", String::as_str));
            if self.lines.len() < 10 {
                // Its greyed colour (`+0x88`) (1, 0.39607847, 0.72156864,
                // 0.78823537), gp−0x553C…−0x5534.
                screen.set_greyed_argb(k, LINE_GREYED);
                screen.set_greyed(k, true);
                screen.elements[k].set(flag::SKIP, true);
            }
        }
        if let Some(k) = screen.find_name("up") {
            screen.elements[k].set(flag::VISIBLE, first != 0);
        }
        if let Some(k) = screen.find_name("down") {
            screen.elements[k].set(flag::VISIBLE, first + 9 < self.lines.len());
        }
    }

    /// The answers (`0x1FF790`): 2 and 3 (the window moving) nothing when
    /// the list doesn't scroll; 4 the lines from the first shown, the sound
    /// alone; 7–9 nothing; else thread and sound.
    pub fn answer(&self, screen: &mut Screen, n: u32, index: u8) -> u32 {
        match n {
            2 | 3 if self.lines.len() < 10 => 0,
            4 => {
                self.fill(screen, usize::from(index));
                1
            }
            7..=9 => 0,
            _ => 0x101,
        }
    }
}

#[cfg(test)]
mod sub_tests {
    #[test]
    fn a_label_takes_either_placeholder() {
        assert_eq!(super::sub("Accessory [%S]", "Beanie"), "Accessory [Beanie]");
        assert_eq!(super::sub("Poster: %s", "Zoe"), "Poster: Zoe");
        assert_eq!(super::sub("Plain", "x"), "Plain");
    }
}
