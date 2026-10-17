//! The bragging rights (`cFEStateBraggingRights`, id 20, 0x73C bytes,
//! `65bragrights`; `docs/code/frontend.md`, *The bragging rights*):
//! Multiplayer's screen between the event select and the race, where each
//! player picks handicaps in a column of its own, on its own pad, and the
//! race starts once both have confirmed. Read 2026-10-11 (`fe_brag_new`
//! `0x192D38`, its setup `0x192DB8`, start `0x1935A0`, update `0x193370`,
//! objects `0x193688`, events `0x193930`, answers `0x193D30`, the column
//! helpers `0x192728`–`0x1929A8`, `fe_brag_set` `0x193E18` and its getter
//! `0x193F70`). What the flow does with its answers is
//! `crate::frontend`'s.

use crate::frontend::Rules;
use crate::ui::{Ctx, Owner, Screen, flag};
use ssx3_formats::lui::name_hash;

/// The handicaps' labels (`0x440D08`, by handicap).
pub const LABELS: [&str; 8] = [
    "kT_OVRCMNGiveHeadStart",
    "kT_FEGiveFullBoost",
    "kT_OVRCMNGiveFastRec",
    "kT_OVRCMNTakeNoUber",
    "kT_OVRCMNTakeLeakAd",
    "kT_OVRCMNTakeBaseChar",
    "kT_OVRCMNTakeHalfPts",
    "kT_OVRCMNStartInHole",
];

/// The handicaps offered by the event's type (`0x535612`; the setup's
/// switch over the gp tables gp−0x19E0…gp−0x19B8): a race the head start,
/// full boost, fast recovery, no uber, leak adrenaline and base character
/// (gp−0x19E0: 0–5); a rival time challenge the five after the head start
/// (gp−0x19C0: 1–5); slope style, half pipe, big air and rival points the
/// seven after it, half points and start in a hole among them (gp−0x19D8,
/// −0x19C8, −0x19D0, −0x19B8: 1–7). Any other type leaves the list null
/// and the count 0: no rows.
pub fn handicaps(event_type: u8) -> &'static [u8] {
    match event_type {
        0 => &[0, 1, 2, 3, 4, 5],
        4 => &[1, 2, 3, 4, 5],
        1 | 2 | 3 | 5 => &[1, 2, 3, 4, 5, 6, 7],
        _ => &[],
    }
}

/// A handicap's value for a column (`0x193F70(…, column, handicap)`): the
/// "give" ones (head start, full boost, fast recovery) and the start in a
/// hole read the other player's record, the "take" ones the column's own;
/// −1 for none.
pub fn get(rules: &Rules, column: usize, handicap: u8) -> i32 {
    let other = usize::from(column == 0);
    let word = |p: usize| if p == 0 { rules.flags } else { rules.second };
    let bit = |p: usize, b: u32| (word(p) >> b & 1) as i32;
    match handicap {
        0 => rules.ahead[other],
        1 => bit(other, 3),
        2 => bit(other, 0),
        3 => bit(column, 4),
        4 => bit(column, 5),
        5 => bit(column, 1),
        6 => bit(column, 2),
        7 => rules.hole[other],
        _ => -1,
    }
}

/// `fe_brag_set` (`0x193E18(…, column, handicap, value)`, its jump table
/// `0x45FAF0`): a 12-byte record at `0x5302B8`, the other player's for the
/// head start (`+0x08`), full boost (bit 3), fast recovery (bit 0) and the
/// start in a hole (`+0x04`); the column's own for no uber (bit 4), leak
/// adrenaline (bit 5), base character (bit 1) and half points (bit 2). A
/// bit takes the value's bit 0.
pub fn set(rules: &mut Rules, column: usize, handicap: u8, value: i32) {
    let other = usize::from(column == 0);
    let (player, b) = match handicap {
        0 => {
            rules.ahead[other] = value;
            return;
        }
        7 => {
            rules.hole[other] = value;
            return;
        }
        1 => (other, 3),
        2 => (other, 0),
        3 => (column, 4),
        4 => (column, 5),
        5 => (column, 1),
        6 => (column, 2),
        _ => return,
    };
    let word = if player == 0 { &mut rules.flags } else { &mut rules.second };
    *word = (*word & !(1 << b)) | (((value & 1) as u32) << b);
}

/// A player's column (`+0x6D0` + 0x34 × column; built by `0x192728`, vtable
/// `0x46ACB8`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Column {
    /// `+0x00`: its menu (`1Menu`, `2Menu`).
    pub menu: Option<usize>,
    /// `+0x04`: its group (`player1 info`, `player2 info`).
    pub info: Option<usize>,
    /// `+0x08`: a list box a row (`<column><row>`, `11`–`28`).
    pub boxes: [Option<usize>; 8],
    /// `+0x28`: confirmed (`0x192778`).
    pub done: bool,
    /// `+0x2C`: the rows used, a bit each (`0x1929A0`).
    pub mask: u32,
}

/// The state's own fields.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Brag {
    /// `+0x738`: the handicaps offered, a row each.
    pub list: &'static [u8],
    pub columns: [Column; 2],
}

/// What an element's event asks of the flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Done {
    Stay,
    /// Both columns confirmed: the flow's next with the element's value.
    Next(u32),
    /// Back: the flow's back, the rules' 32 bytes cleared.
    Back(u32),
}

/// An owner that hears nothing: the menus activated as they are made,
/// whose focus events the game sends to a column not yet holding its menu.
struct Quiet;

impl Owner for Quiet {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

/// The colours of `0x1927E8` (A, R, G, B): the row selected white, a
/// handicap turned on in (151, 11, 0) / 255 (gp−0x59CC, gp−0x59C8, 0), one
/// off in (37, 7, 5) / 255 (gp−0x59C4, gp−0x59C0, gp−0x59BC).
const SELECTED: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const ON: [f32; 4] = [1.0, 0.592_156_9, 0.043_137_256, 0.0];
const OFF: [f32; 4] = [1.0, 0.145_098_05, 0.027_450_98, 0.019_607_844];

impl Brag {
    /// `0x193688`, each object as it is made: the two menus kept and
    /// activated (the column's menu cleared meanwhile, so the focus events
    /// colour nothing), each made to take input and focus alongside (its
    /// flag bit 0, its `+0x90` bit 0); `Player<n> title` and `Player<n>
    /// name` the player's character's full name (`rider_character_record`
    /// of the slot); the info groups kept; a list box `<column><row>` kept
    /// in its column, its value the column, made to run across (bit 0
    /// cleared) and to grey while passed over (`+0xC4`).
    pub fn object_made(&mut self, ctx: &Ctx, screen: &mut Screen, k: usize, names: [&str; 2]) {
        let h = screen.elements[k].hash;
        let is = |n: &str| h == name_hash(n);
        if let Some(c) = ["1Menu", "2Menu"].iter().position(|n| is(n)) {
            self.columns[c].menu = None;
            screen.activate(ctx, &mut Quiet, k, true);
            self.columns[c].menu = Some(k);
            screen.elements[k].flags |= flag::DOWN;
            if let crate::ui::Data::Menu(m) = &mut screen.elements[k].data {
                m.flags |= 1;
            }
        } else if is("Player1 title") || is("Player1 name") {
            screen.set_text_raw(k, names[0]);
        } else if is("Player2 title") || is("Player2 name") {
            screen.set_text_raw(k, names[1]);
        } else if is("player1 info") {
            self.columns[0].info = Some(k);
        } else if is("player2 info") {
            self.columns[1].info = Some(k);
        } else {
            for c in 0..2 {
                for row in 0..8 {
                    if is(&format!("{}{}", c + 1, row + 1)) {
                        self.columns[c].boxes[row] = Some(k);
                        screen.elements[k].value = c as u32;
                        screen.elements[k].flags &= !flag::DOWN;
                        screen.set_greyed(k, true);
                    }
                }
            }
        }
    }

    /// `fe_brag_setup` (`0x192DB8`), after the screen's load: the handicaps
    /// by the event's type, the rows past them hidden in both columns
    /// (`0x1929A0`, `0x1929A8`); each row's label (`1`–`8`) the handicap's,
    /// and in each column its list box's choices (the head start Off, 5 s,
    /// 10 s, 15 s, 20 s; the start in a hole Off, 3,000, 5,000, 10,000,
    /// 15,000; the others No and Yes) on the value the records hold (the
    /// first when none matches); `ongroup` hidden (shown online only, with
    /// `x_continue2` and `nml_player2` hidden, then `fegroup` and `x
    /// nml_player2` too).
    pub fn setup(&mut self, ctx: &Ctx, screen: &mut Screen, event_type: u8, rules: &Rules) {
        self.list = handicaps(event_type);
        let mask = (1u32 << self.list.len()) - 1;
        for c in 0..2 {
            self.columns[c].mask = mask;
            self.hide_rows(screen, c);
        }
        for (row, &h) in self.list.iter().enumerate() {
            if let Some(k) = screen.find_name(&(row + 1).to_string()) {
                screen.set_text_key(k, name_hash(LABELS[usize::from(h)]));
            }
            for c in 0..2 {
                let Some(lb) = self.columns[c].boxes[row] else { continue };
                match h {
                    0 => {
                        screen.list_add_key(ctx, lb, name_hash("kT_CMNOff"), 0);
                        for (t, v) in [("5s", 5), ("10s", 10), ("15s", 15), ("20s", 20)] {
                            screen.list_add_raw(lb, t, v);
                        }
                    }
                    7 => {
                        screen.list_add_key(ctx, lb, name_hash("kT_CMNOff"), 0);
                        for v in [3000, 5000, 10000, 15000] {
                            screen.list_add_raw(lb, &v.to_string(), v);
                        }
                    }
                    _ => {
                        screen.list_add_key(ctx, lb, name_hash("kT_CMNNo"), 0);
                        screen.list_add_key(ctx, lb, name_hash("kT_CMNYes"), 1);
                    }
                }
                let at = screen.list_find(lb, get(rules, c, h)).unwrap_or(0);
                screen.list_select(lb, at);
            }
        }
        if let Some(k) = screen.find_name("ongroup") {
            screen.set_drawn(k, false);
        }
    }

    /// `0x1929A8`: each row the column doesn't use: its list box passed
    /// over and hidden, and its arrows (`<row>arrw_left`, `<row>arrw_right`
    /// and the same with `1`), label (`<row + 1>`), box (`box<row + 1>`)
    /// and backings (`w1<row + 1>`, `w2<row + 1>`) hidden.
    pub fn hide_rows(&self, screen: &mut Screen, column: usize) {
        let col = &self.columns[column];
        for row in 0..8 {
            if col.mask >> row & 1 != 0 {
                continue;
            }
            let Some(lb) = col.boxes[row] else { continue };
            screen.elements[lb].set(flag::SKIP, true);
            screen.set_drawn(lb, false);
            let (r, n) = (row, row + 1);
            for name in [format!("{r}arrw_left"), format!("{r}arrw_right"), format!("{r}arrw_left1"), format!("{r}arrw_right1"), format!("{n}"), format!("box{n}"), format!("w1{n}"), format!("w2{n}")] {
                if let Some(k) = screen.find_name(&name) {
                    screen.set_drawn(k, false);
                }
            }
        }
    }

    /// `0x192778`: confirmed or not, each list box passed over (or not).
    pub fn confirm(&mut self, screen: &mut Screen, column: usize, done: bool) {
        self.columns[column].done = done;
        for lb in self.columns[column].boxes.into_iter().flatten() {
            screen.elements[lb].set(flag::SKIP, done);
        }
    }

    /// `0x1927E8`: a column's rows coloured (nothing before its menu is
    /// kept): the selected white, the others by their choice's value, off
    /// or on.
    pub fn colour(&self, screen: &mut Screen, column: usize) {
        let col = &self.columns[column];
        let Some(menu) = col.menu else { return };
        let selected = screen.menu(menu).selected;
        for (row, lb) in col.boxes.iter().enumerate() {
            let Some(lb) = *lb else { continue };
            if col.mask >> row & 1 == 0 {
                continue;
            }
            let argb = if row == usize::from(selected) {
                SELECTED
            } else if screen.list_value(lb) == 0 {
                OFF
            } else {
                ON
            };
            screen.set_colour(lb, argb);
        }
    }

    /// `0x1940B8` (and the start's same lines): one column confirmed and
    /// the other not plays `wait 1` (the first's) or `wait 2`.
    pub fn waiting(&self, screen: &mut Screen) {
        let thread = match (self.columns[0].done, self.columns[1].done) {
            (true, false) => "wait 1",
            (false, true) => "wait 2",
            _ => return,
        };
        if let Some(f) = screen.labelled(thread) {
            screen.play(f, true);
        }
    }

    /// The start (`0x1935A0`), after `uistate_start`: the waiting thread,
    /// both columns coloured.
    pub fn start(&self, screen: &mut Screen) {
        self.waiting(screen);
        self.colour(screen, 0);
        self.colour(screen, 1);
    }

    /// Triangle on a confirmed column (the update, `0x193370`): open again
    /// (`0x192778(…, 0)`), its unused rows hidden again, its menu on the
    /// first row and its thread (`11` or `21`) played as the main one.
    /// (Online the network is told, `0x265428`.) The menu's selection is
    /// the caller's (it needs the state as the owner).
    pub fn reopen(&mut self, screen: &mut Screen, column: usize) {
        self.confirm(screen, column, false);
        self.hide_rows(screen, column);
        if let Some(f) = screen.labelled(if column == 0 { "11" } else { "21" }) {
            screen.play(f, false);
        }
    }

    /// The column a list box is in (`0x192950` over both).
    fn column_of(&self, k: usize) -> Option<(usize, usize)> {
        (0..2).find_map(|c| self.columns[c].boxes.iter().position(|&b| b == Some(k)).map(|row| (c, row)))
    }

    /// `0x193930`, an element's event: focus and its loss colour its
    /// column (the element's value); chosen confirms the column it is in
    /// (`0x192778(…, 1)`, then the waiting thread), and with both confirmed
    /// the flow goes on; back the flow's back; a choice changed sets its
    /// handicap for the column (`fe_brag_set`). Square does nothing
    /// offline.
    pub fn event(&mut self, screen: &mut Screen, rules: &mut Rules, k: usize, event: u32) -> Done {
        let value = screen.elements[k].value;
        match event {
            1 | 2 => {
                self.colour(screen, (value as usize).min(1));
                Done::Stay
            }
            5 => {
                if let Some((c, _)) = self.column_of(k) {
                    self.confirm(screen, c, true);
                    self.waiting(screen);
                }
                if self.columns[0].done && self.columns[1].done { Done::Next(value) } else { Done::Stay }
            }
            6 => Done::Back(value),
            9 => {
                let c = (value as usize).min(1);
                let row = self.columns[c].boxes.iter().position(|&b| b == Some(k));
                if let Some(&h) = row.and_then(|r| self.list.get(r)) {
                    let v = screen.list_value(k);
                    set(rules, c, h, v);
                }
                Done::Stay
            }
            _ => Done::Stay,
        }
    }

    /// `0x193D30`, the menus' questions: 5 (the selection moved) colours
    /// the menu's column, 0x101; 6 (chosen) the sound alone (1), or with
    /// the item's event-2 thread once both columns are confirmed;
    /// 8 and 9 the thread; the rest both.
    pub fn answer(&self, screen: &mut Screen, menu: usize, n: u32) -> u32 {
        match n {
            5 => {
                if let Some(c) = (0..2).find(|&c| self.columns[c].menu == Some(menu)) {
                    self.colour(screen, c);
                }
                0x101
            }
            6 if self.columns[0].done && self.columns[1].done => 0x101,
            6 => 1,
            8 | 9 => 0x100,
            _ => 0x101,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The "give" handicaps land in the other player's record, the "take"
    /// ones in the column's own; the getter reads them back.
    #[test]
    fn records_by_column() {
        let mut r = Rules::default();
        set(&mut r, 0, 0, 10);
        set(&mut r, 0, 1, 1);
        set(&mut r, 0, 3, 1);
        set(&mut r, 1, 7, 5000);
        set(&mut r, 1, 6, 1);
        assert_eq!((r.ahead, r.hole), ([0, 10], [5000, 0]));
        assert_eq!((r.flags, r.second), (1 << 4, (1 << 3) | (1 << 2)));
        for (c, h, v) in [(0, 0, 10), (0, 1, 1), (0, 3, 1), (1, 7, 5000), (1, 6, 1), (1, 3, 0)] {
            assert_eq!(get(&r, c, h), v);
        }
        assert_eq!(get(&r, 0, 8), -1);
    }
}
