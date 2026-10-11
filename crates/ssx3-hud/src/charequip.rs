//! The outfit shop's equip flavour (`cFEStateCharEquip`, id 14, 0xAF0
//! bytes, vtable `0x46A188`; `12equ_char`), as the character setup's Equip
//! Gear opens it (`fe_charequip_new(…, player, 0, 0)`): the character's
//! items as a tree of folders, each owned item with a box ticked while it is
//! worn; choosing one puts it on or takes it off through `outfit_equip`
//! when the equip points stay within the limit, written to the profile's
//! record at once. Spec: `docs/code/frontend.md`, *The outfit shop*.
//!
//! Not ported (the front end has no 3D views): the rider view and its
//! camera (`0x19C020`, `0x19F420`), the item's preview on it and the
//! loading text, the item icons' archive (`0x19DA48`; `bolt01` stays
//! hidden), and the buy flavour and the lodge's.

use std::sync::Arc;

use ssx3_formats::lui::name_hash;
use ssx3_formats::rider::bolt::Bolt;

use crate::ui::{self, Ctx, Screen};

/// The equip points an outfit may take (gp−0x1818).
pub const LIMIT: i32 = 3392;
/// Where the points bars start (`0x19BCC8`, `0x19BD80`: 0x5DC).
const BAR_FROM: i32 = 1500;
/// The top of the tree (gp−0x1F20).
const ROOT: i16 = -1;
/// The rows the list shows (`1`–`6`, `check1`–`check6`; `0x440E18`,
/// `0x440E30`).
const ROWS: usize = 6;
/// A row's points change before it is worked out (`0xFFFE7961`).
const NO_CHANGE: i32 = -99_999;
/// The prospective bar's colours (A, R, G, B; `fe2_static_init`): over the
/// limit `0x4C60E8`, within it `0x4C60F8`.
const OVER: [f32; 4] = [1.0, 0.2, 0.117_647_07, 0.117_647_07];
const WITHIN: [f32; 4] = [1.0, 0.862_745_17, 0.341_176_48, 0.0];
/// An empty list's row (`0x4C6108`).
const WHITE: [f32; 4] = [1.0; 4];
/// The menu over the rows.
const MENU: &str = "MnuGroups";

/// The outfits the front end reads and changes: the outfit data and, per
/// character 0–9, its record's states in the player's profile (item id and
/// flags: 0x02 owned, 0x04 equipped as the shop shows it, 0x10 worn), and
/// its money (`econ_money`).
#[derive(Debug, Clone, Default)]
pub struct Wardrobe {
    pub bolt: Option<Arc<Bolt>>,
    pub states: Vec<Vec<(i16, u16)>>,
    pub money: [i32; 10],
}

impl Wardrobe {
    fn states(&self, c: u8) -> &[(i16, u16)] {
        self.states.get(usize::from(c)).map_or(&[], Vec::as_slice)
    }

    /// An item's state in the record (0 for one it doesn't hold).
    fn state(&self, c: u8, id: i16) -> u16 {
        self.states(c).iter().find(|s| s.0 == id).map_or(0, |s| s.1)
    }

    fn worn(&self, c: u8) -> Vec<i16> {
        self.states(c).iter().filter(|s| s.1 & 0x10 != 0).map(|s| s.0).collect()
    }

    /// The equip points of what the character wears (`outfit_points`
    /// `0x14B478`).
    fn points(&self, c: u8) -> i32 {
        self.bolt.as_ref().map_or(0, |b| b.points(c, &self.worn(c)))
    }

    /// `outfit_equip` (`0x14AFB0`) on the record: its worn bits from
    /// [`Bolt::equip`].
    fn equip(&mut self, c: u8, id: i16, on: bool) {
        let Some(b) = self.bolt.clone() else { return };
        let mut worn = self.worn(c);
        b.equip(c, id, on, &mut worn);
        if let Some(states) = self.states.get_mut(usize::from(c)) {
            for s in states {
                s.1 = if worn.contains(&s.0) { s.1 | 0x10 } else { s.1 & !0x10 };
            }
        }
    }

    /// `outfit_commit` (`0x14AEA8`): each state's bit 4 its worn bit.
    fn commit(&mut self, c: u8) {
        if let Some(states) = self.states.get_mut(usize::from(c)) {
            for s in states {
                s.1 = if s.1 & 0x10 != 0 { s.1 | 4 } else { s.1 & !4 };
            }
        }
    }
}

/// The shop's state (the fields of `cFEStateCharEquip` the equip flavour
/// uses).
#[derive(Debug, Clone)]
pub struct Equip {
    /// `+0x44` the player, `+0xBC` their character.
    pub player: u8,
    pub character: u8,
    /// `+0xC0` the money, `+0xC4` the equip points in use.
    money: i32,
    points: i32,
    /// `+0x124` the folder's items (count `+0x958`).
    items: Vec<i16>,
    /// `+0xD0` the folders opened, the top first (depth `+0x120`).
    folders: Vec<i16>,
    /// `+0xA78`: each shown row's change to the points if chosen.
    changes: [i32; ROWS],
}

/// What a button did to the shop.
pub enum Done {
    /// Nothing more.
    Stay,
    /// The record's states changed (the profile to be written).
    Changed,
    /// Back from the top: the flow's back.
    Leave,
}

impl Equip {
    /// `fe_charequip_new` (`0x198DF0`) for the equip flavour: the money,
    /// the states committed (`outfit_commit`), the points in use, the top
    /// folder's items.
    pub fn new(player: u8, character: u8, w: &mut Wardrobe) -> Equip {
        w.commit(character);
        let mut e = Equip { player, character, money: w.money.get(usize::from(character)).copied().unwrap_or(0), points: w.points(character), items: Vec::new(), folders: vec![ROOT], changes: [NO_CHANGE; ROWS] };
        e.fill(w, ROOT);
        e
    }

    fn depth(&self) -> usize {
        self.folders.len() - 1
    }

    /// `fe_charequip_fill` (`0x19B1B8`), equipping: the items the shop
    /// lists in `folder` (`bolt_items_in_folder(…, folder, −1, 0)`), those
    /// named: an item (flag 4) when owned (state 0x02), a folder (flag
    /// 0x20) when it holds an owned item (`0x19B008`, through its folders);
    /// sorted by their place (`0x198DD8`, the i16 at +0x0A; the game's
    /// `qsort`, here a stable sort).
    fn fill(&mut self, w: &Wardrobe, folder: i16) {
        self.items.clear();
        let Some(b) = w.bolt.as_ref() else { return };
        let c = self.character;
        let owned = |id: i16| w.state(c, id) & 2 != 0;
        let mut items: Vec<(i16, i16)> = Vec::new();
        for item in b.in_folder(c, folder, -1, false) {
            if item.name.is_empty() || item.flags & 0x24 == 0 {
                continue;
            }
            let shown = if item.flags & 0x20 == 0 { owned(item.id) } else { b.in_folder(c, item.id, -1, true).iter().any(|i| i.flags & 4 != 0 && i.flags & 0x20 == 0 && owned(i.id)) };
            if shown {
                items.push((item.order, item.id));
            }
        }
        items.sort_by_key(|i| i.0);
        self.items = items.into_iter().map(|i| i.1).collect();
    }

    /// The `heading` (`0x19BC18`): `kT_FECategories` at the top, else the
    /// folder's name as a string key.
    fn heading(&self, w: &Wardrobe, screen: &mut Screen, folder: i16) {
        let Some(k) = screen.find_name("heading") else { return };
        let key = if folder == ROOT { name_hash("kT_FECategories") } else { w.bolt.as_ref().and_then(|b| b.item(self.character, folder)).map_or(0, |i| name_hash(&i.name)) };
        screen.set_text_key(k, key);
    }

    /// Each object as it is made (`0x199490`).
    pub fn object_made(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let is = |n: &str| h == name_hash(n);
        if is("title equip character") {
            screen.set_text_key(k, name_hash("kT_CMNEquipGear"));
        } else if is("heading") {
            self.heading(w, screen, ROOT);
        } else if is(MENU) {
            screen.menu_set_count(k, self.items.len() as u8);
        } else if is("1right") {
            screen.set_text_raw(k, &money_text(self.money, 0));
        } else if is("2right") || is("points") {
            screen.set_text_raw(k, "");
        } else if ["helptext", "btext5", "ps2sq", "xby", "ngcy", "buytotals", "barandpoints", "overbar", "overbar2", "equip btm left", "largeshape"].iter().any(|n| is(n)) {
            // Shown only in the lodge or when buying; the bars and the
            // help as the list is focused.
            screen.set_drawn(k, false);
        } else if let Some(r) = (0..ROWS).find(|r| is(&(r + 1).to_string())) {
            screen.elements[k].value = r as u32;
            if r < self.items.len() {
                self.row(ctx, w, screen, r);
            } else {
                screen.set_drawn(k, false);
            }
        } else if let Some(r) = (0..ROWS).find(|r| is(&format!("check{}", r + 1))) {
            if r < self.items.len() {
                self.row(ctx, w, screen, r);
            } else {
                screen.set_drawn(k, false);
            }
        }
    }

    /// The first shown item and the selected one (`+0x98`, `+0x95`).
    fn window(screen: &Screen) -> (usize, usize) {
        screen.find_name(MENU).map_or((0, 0), |m| (usize::from(screen.menu(m).first), usize::from(screen.menu(m).selected)))
    }

    /// `fe_charequip_row` (`0x19B818`): row `r`'s item (the window's first
    /// plus `r`): an item's name as written, a folder's as a string key; an
    /// item's box ticked while equipped (state 0x04: `checkbox`, else
    /// `empty box`) and the change to the points if it were chosen
    /// (`outfit_equip` tried on a copy of the states); a folder has no box.
    fn row(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, r: usize) {
        let (first, _) = Self::window(screen);
        let Some(&id) = self.items.get(first + r) else { return };
        let Some(item) = w.bolt.as_ref().and_then(|b| b.item(self.character, id)) else { return };
        self.changes[r] = NO_CHANGE;
        let mut icon = None;
        let folder = item.flags & 0x20 != 0;
        if !folder {
            let equipped = w.state(self.character, id) & 4 != 0;
            let mut trial = w.clone();
            let before = trial.points(self.character);
            trial.equip(self.character, id, !equipped);
            self.changes[r] = trial.points(self.character) - before;
            icon = Some(if equipped { "checkbox" } else { "empty box" });
        }
        if let Some(k) = screen.find_name(&(r + 1).to_string()) {
            if folder {
                screen.set_text_key(k, name_hash(&item.name));
            } else {
                screen.set_text_raw(k, &item.name);
            }
            screen.set_drawn(k, true);
        }
        if let Some(k) = screen.find_name(&format!("check{}", r + 1)) {
            match icon.and_then(|n| ctx.lui.texture_by_hash(name_hash(n))) {
                Some(t) => {
                    screen.set_drawn(k, true);
                    if let ui::Data::Icon(i) = &mut screen.elements[k].data {
                        i.texture = Some(*t);
                        i.loaded = None;
                    }
                }
                None => screen.set_drawn(k, false),
            }
        }
    }

    /// `fe_charequip_rows` (`0x19B650`): every row hidden; with `reset`
    /// the menu over the items (at least one); the rows from the window's
    /// first filled; none filled, row `1` says `kT_FEEmpty` in white and the
    /// menu has one item. The item to select (the same row, or the first
    /// with `reset`), when `select`.
    fn rows(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, reset: bool, select: bool) -> Option<u8> {
        let m = screen.find_name(MENU)?;
        for r in 0..ROWS {
            for name in [(r + 1).to_string(), format!("check{}", r + 1)] {
                if let Some(k) = screen.find_name(&name) {
                    screen.set_drawn(k, false);
                }
            }
        }
        if reset {
            screen.menu_set_count(m, self.items.len().max(1) as u8);
        }
        let (first, selected) = Self::window(screen);
        let mut filled = 0;
        while first + filled < self.items.len() && filled < ROWS {
            self.row(ctx, w, screen, filled);
            filled += 1;
        }
        let mut at = selected as i32 - first as i32;
        if filled == 0 {
            if let Some(k) = screen.find_name("1") {
                screen.set_drawn(k, true);
                screen.elements[k].argb = WHITE;
                screen.set_text_key(k, name_hash("kT_FEEmpty"));
            }
            filled = 1;
            at = 0;
            let menu = screen.menu_mut(m);
            menu.count = 1;
            menu.first = 0;
        }
        at = at.min(filled as i32 - 1).max(0);
        if reset {
            at = 0;
        }
        select.then(|| screen.menu(m).first + at as u8)
    }

    /// `0x19BCC8`: `overbar` shown, its height the points in use from 1,500
    /// up to the limit (not below 0).
    fn bar(&self, screen: &mut Screen) {
        let Some(k) = screen.find_name("overbar") else { return };
        let f = ((self.points - BAR_FROM) as f32 / (LIMIT - BAR_FROM) as f32).max(0.0);
        screen.set_drawn(k, true);
        screen.elements[k].scale = [1.0, -f, 1.0];
    }

    /// `0x19BD80`: `overbar2` shown with the points `change` would make,
    /// 0–1, red over the limit.
    fn prospect(&self, screen: &mut Screen, change: i32) {
        let Some(k) = screen.find_name("overbar2") else { return };
        let f = ((self.points + change - BAR_FROM) as f32 / (LIMIT - BAR_FROM) as f32).clamp(0.0, 1.0);
        screen.elements[k].argb = if LIMIT < self.points + change { OVER } else { WITHIN };
        screen.set_drawn(k, true);
        screen.elements[k].scale = [1.0, -f, 1.0];
    }

    /// The start (`0x1993D8`, with `0x19A270`): the title, `buytotals` and
    /// `largeshape` hidden, `equip btm left` shown; the bars; the rows
    /// filled from the first. The item to select.
    pub fn start(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen) -> Option<u8> {
        if let Some(k) = screen.find_name("title equip character") {
            screen.set_text_key(k, name_hash("kT_CMNEquipGear"));
        }
        for (name, on) in [("buytotals", false), ("largeshape", false), ("equip btm left", true)] {
            if let Some(k) = screen.find_name(name) {
                screen.set_drawn(k, on);
            }
        }
        self.bar(screen);
        self.prospect(screen, 0);
        self.rows(ctx, w, screen, true, true)
    }

    /// The focus moved (`0x19AA40`, then `fe_charequip_help` `0x19A7D0`):
    /// `barandpoints`, `bolt01` and `points` hidden; on an item, the
    /// `barandpoints` shown and `overbar2` at its change (else at 0); the
    /// help by what is focused.
    fn focused(&self, w: &Wardrobe, screen: &mut Screen) {
        let Some(m) = screen.find_name(MENU) else { return };
        for name in ["barandpoints", "bolt01", "points"] {
            if let Some(k) = screen.find_name(name) {
                screen.set_drawn(k, false);
            }
        }
        let (first, selected) = (usize::from(screen.menu(m).first), usize::from(screen.menu(m).selected));
        let item = self.items.get(selected).copied();
        let change = selected.checked_sub(first).and_then(|r| self.changes.get(r)).copied().unwrap_or(0);
        let mut prospect = 0;
        let mut help = "kT_HELPBuyItemInCTM";
        if let Some(id) = item {
            let flags = self.flags(w, id);
            if flags & 0x20 != 0 {
                help = "kT_FEHELPChooseCatContinue";
            } else {
                if flags & 4 != 0 {
                    if let Some(k) = screen.find_name("barandpoints") {
                        screen.set_drawn(k, true);
                    }
                    prospect = change;
                }
                help = if LIMIT < self.points + change { "kT_FEHELPRemoveItems" } else { "kT_FEYourCurrentOutfit" };
            }
        }
        self.prospect(screen, prospect);
        if let Some(k) = screen.find_name("helptext") {
            screen.set_text_key(k, name_hash(help));
            screen.set_drawn(k, true);
        }
    }

    /// An item's flags (its `+0x34`).
    fn flags(&self, w: &Wardrobe, id: i16) -> u32 {
        w.bolt.as_ref().and_then(|b| b.item(self.character, id)).map_or(0, |i| i.flags)
    }

    /// `fe_charequip_event` (`0x199C60`) for the equip flavour, and the
    /// item to select after it. Focus (1): the bars and the help. Chosen
    /// (5) on row `r` (its value): a folder opened (one deeper, the
    /// heading its name, its items, the rows from the first); an item
    /// (flag 4) put on or taken off (`fe_charequip_toggle` `0x19BF20`: by
    /// its state's bit 0x04, through `outfit_equip`, then `outfit_commit`)
    /// when the points in use plus its change stay within the limit, the
    /// points counted again, the rows filled again on the same item, the
    /// bars. Back (6): from the top, the flow's back; in a folder, the
    /// heading, items and rows of the one above (the depth itself goes down
    /// in the menu's question 7, [`Equip::ask`]).
    pub fn event(&mut self, ctx: &Ctx, w: &mut Wardrobe, screen: &mut Screen, element: usize, event: u32) -> (Done, Option<u8>) {
        match event {
            1 => {
                self.focused(w, screen);
                (Done::Stay, None)
            }
            5 => {
                let Some(m) = screen.find_name(MENU) else { return (Done::Stay, None) };
                let r = screen.elements[element].value as usize;
                let at = usize::from(screen.menu(m).first) + r;
                let Some(&id) = self.items.get(at) else { return (Done::Stay, None) };
                let flags = self.flags(w, id);
                if flags & 0x20 != 0 {
                    self.heading(w, screen, id);
                    self.folders.push(id);
                    self.fill(w, id);
                    let select = self.rows(ctx, w, screen, true, true);
                    return (Done::Stay, select);
                }
                let change = self.changes.get(r).copied().unwrap_or(NO_CHANGE);
                if flags & 4 == 0 || LIMIT < change + self.points || !self.toggle(w, screen) {
                    return (Done::Stay, None);
                }
                self.points = w.points(self.character);
                let select = self.rows(ctx, w, screen, false, true);
                self.bar(screen);
                self.prospect(screen, self.changes.get(r).copied().unwrap_or(NO_CHANGE));
                (Done::Changed, select)
            }
            6 => {
                if self.depth() < 1 {
                    return (Done::Leave, None);
                }
                let up = self.folders[self.depth() - 1];
                self.heading(w, screen, up);
                self.fill(w, up);
                let select = self.rows(ctx, w, screen, true, true);
                (Done::Stay, select)
            }
            _ => (Done::Stay, None),
        }
    }

    /// `fe_charequip_toggle` (`0x19BF20`): the selected item (flag 4) put
    /// on unless its state has 0x04, else taken off; then the states
    /// committed.
    fn toggle(&mut self, w: &mut Wardrobe, screen: &Screen) -> bool {
        let Some(m) = screen.find_name(MENU) else { return false };
        let Some(&id) = self.items.get(usize::from(screen.menu(m).selected)) else { return false };
        if self.flags(w, id) & 4 == 0 {
            return false;
        }
        let on = w.state(self.character, id) & 4 == 0;
        w.equip(self.character, id, on);
        w.commit(self.character);
        true
    }

    /// The menu's questions (`0x199F58`, `+0xA4`): 1 may it stop on
    /// `index` (the first always, any while the list is empty, else those
    /// in the list); 2 and 3 (scrolled) the rows filled again; 6 (chosen)
    /// the thread and the item's sound, or the menu's (0x110) on an empty
    /// row or an item that would go over the limit; 7 (back) one folder up
    /// when in one (1), else 0x101; 8 and 9 the thread; the rest 0x101.
    pub fn ask(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, n: u32, index: u8) -> u32 {
        match n {
            1 => u32::from(index == 0 || self.items.is_empty() || usize::from(index) < self.items.len()),
            2 | 3 => {
                self.rows(ctx, w, screen, false, false);
                1
            }
            6 => {
                let Some(m) = screen.find_name(MENU) else { return 0x101 };
                let (first, selected) = (usize::from(screen.menu(m).first), usize::from(screen.menu(m).selected));
                let Some(&id) = self.items.get(selected) else { return 0x110 };
                if self.flags(w, id) & 0x20 != 0 {
                    return 0x101;
                }
                let change = selected.checked_sub(first).and_then(|r| self.changes.get(r)).copied().unwrap_or(NO_CHANGE);
                if LIMIT < change + self.points { 0x110 } else { 0x101 }
            }
            7 => {
                if self.depth() > 0 {
                    self.folders.pop();
                    1
                } else {
                    0x101
                }
            }
            8 | 9 => 0x100,
            _ => 0x101,
        }
    }

    /// The update after the input (`0x199970`): `loading text` shown while
    /// the rider view's model isn't in (its `+0xCC8`); the port has no
    /// view, taken as in.
    pub fn update(&self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("loading text") {
            screen.set_drawn(k, false);
        }
    }

    /// The record's states for the profile.
    pub fn states(&self, w: &Wardrobe) -> Vec<(i16, u16)> {
        w.states(self.character).to_vec()
    }
}

/// `fe_format_money` (`0x198B28`): American (language 0) `$ 12,345`,
/// French (1) `12 345 $`, German (2) `$ 12.345`, Spanish (3) `12 345 $`;
/// a minus sign before the digits when negative; the digits grouped by
/// three.
pub fn money_text(sum: i32, language: u8) -> String {
    let (before, sep) = match language {
        1 | 3 => (false, ' '),
        2 => (true, '.'),
        0 => (true, ','),
        _ => (true, ' '),
    };
    let mut s = String::new();
    if before {
        s.push_str("$ ");
    }
    if sum < 0 {
        s.push('-');
    }
    let digits = sum.unsigned_abs().to_string();
    for (i, ch) in digits.chars().enumerate() {
        s.push(ch);
        let left = digits.len() - 1 - i;
        if left != 0 && left.is_multiple_of(3) {
            s.push(sep);
        }
    }
    if !before {
        s.push_str(" $");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fe_format_money` by language.
    #[test]
    fn money_by_language() {
        assert_eq!(money_text(12_345, 0), "$ 12,345");
        assert_eq!(money_text(-1_234_567, 0), "$ -1,234,567");
        assert_eq!(money_text(12_345, 1), "12 345 $");
        assert_eq!(money_text(999, 2), "$ 999");
        assert_eq!(money_text(0, 0), "$ 0");
    }
}
