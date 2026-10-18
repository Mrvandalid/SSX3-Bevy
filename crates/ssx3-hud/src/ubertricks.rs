//! The uber tricks (`cFEStateUberTrick`, id 18, vtable `0x46C900`;
//! `docs/code/frontend.md` *The uber tricks*): `66ut_btnmap`, the rider
//! details' Uber Tricks. Two menus: the grabs (`MenuMain`, each a slot of
//! the BAGT interface's table) and the tricks of the grab chosen
//! (`MenuTrick`); an owned trick is assigned to its grab, one for sale is
//! bought in World Circuit.
//!
//! The BAGT interface (id 6) keeps, per profile and character, records of
//! 6 bytes (`0x5308C0` + profile × 0x13EC + character × 0x1FE + slot × 6;
//! `bagt_commit` `0x14F9D0` copies them to the character's record at
//! `+0xBE6`): byte 0 (`grab_uber_index(…, 0)`), byte 1 the trick assigned
//! (`grab_uber_index(…, 1)`, set by `0x14FDF0`), the word at `+2` a bit per
//! trick still for sale (`0x150028`; buying, `0x14FE78`, clears it), the
//! word at `+4` a bit per trick available (`0x1500B8`). The slots' tricks
//! are the executable's (`0x45AAE4` + slot × 0x14: the count and a list of
//! 8-byte entries: the anim, a second anim, the name's index into
//! `0x43CD60`, the price).

use crate::charequip::money;
use crate::lodge::{BuyDesc, Text};
use crate::ui::{self, Ctx, Screen, flag};
use ssx3_formats::lui::name_hash;

/// A slot's trick (its 8-byte entry).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Trick {
    pub anim: u16,
    pub name: String,
    pub price: u16,
}

/// The slots' tricks (`0x45AAE4`): 15 slots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tables {
    pub slots: Vec<Vec<Trick>>,
}

impl Tables {
    /// Read from the executable: each slot's count (`+0x00`) and list
    /// (`+0x04`); each entry's name `0x116938` (the string at `0x43CD60` +
    /// index × 4).
    pub fn read(exe: &ssx3_formats::elf::Image) -> Option<Tables> {
        let cstr = |addr: u32| -> String {
            let mut s = Vec::new();
            let mut a = addr;
            while let Some(&[c]) = exe.read(a, 1) {
                if c == 0 || s.len() > 64 {
                    break;
                }
                s.push(c);
                a += 1;
            }
            String::from_utf8_lossy(&s).into_owned()
        };
        let mut slots = Vec::new();
        for k in 0..15u32 {
            let rec = exe.fixed(0x45AAE4 + 0x14 * k, 8)?;
            let count = u16::from_le_bytes([rec[0], rec[1]]);
            let list = u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]);
            let mut v = Vec::new();
            for t in 0..u32::from(count) {
                let e = exe.read(list + 8 * t, 8)?;
                let name_ix = u16::from_le_bytes([e[4], e[5]]);
                let name = exe.fixed_u32(0x43CD60 + 4 * u32::from(name_ix)).map(cstr).unwrap_or_default();
                v.push(Trick { anim: u16::from_le_bytes([e[0], e[1]]), name, price: u16::from_le_bytes([e[6], e[7]]) });
            }
            slots.push(v);
        }
        Some(Tables { slots })
    }
}

/// The grabs' items and their slots (`0x1850F0`): their names written in,
/// `done` −1.
const GRABS: [(&str, &str, i32); 6] = [("mute", "Mute", 1), ("indy", "Indy", 3), ("stalefish", "Stalefish", 2), ("method", "Method", 0), ("nose", "Nose Grab", 4), ("tail", "Tail Grab", 9)];

/// What the state asks of the front end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UberOut {
    None,
    /// The records changed and committed (`bagt_commit`).
    Commit,
    /// The buy popup over it (`fe_buypopup_new`, `0x1CAFA0`).
    Buy(Box<BuyDesc>),
    /// The refusal sound (4).
    Refuse,
    /// Back through the flow.
    Back,
    /// The rider view to play a trick's anim (event 7).
    Preview(u16),
}

#[derive(Debug, Clone)]
pub struct UberTricks {
    pub player: u8,
    pub character: u8,
    /// The character's 15 records (from its record's `+0xBE6`).
    pub records: [u8; 0x5A],
    pub money: i32,
    /// The setup's mode (`0x535611`, 0 World Circuit).
    mode: u8,
    tables: Tables,
}

fn find(s: &Screen, name: &str) -> Option<usize> {
    s.find_name(name)
}

fn drawn(s: &mut Screen, name: &str, on: bool) {
    if let Some(k) = find(s, name) {
        s.set_drawn(k, on);
    }
}

impl UberTricks {
    pub fn new(player: u8, character: u8, records: [u8; 0x5A], money: i32, mode: u8, tables: Tables) -> UberTricks {
        UberTricks { player, character, records, money, mode, tables }
    }

    fn word(&self, slot: usize, at: usize) -> u16 {
        let o = 6 * slot + at;
        if o + 1 >= self.records.len() {
            return 0;
        }
        u16::from_le_bytes([self.records[o], self.records[o + 1]])
    }

    /// `0x1500B8`: the trick available (the word at `+4`).
    pub fn available(&self, slot: usize, t: usize) -> bool {
        t < 16 && self.word(slot, 4) >> t & 1 != 0
    }

    /// `0x150028`: the trick still for sale (the word at `+2`).
    pub fn for_sale(&self, slot: usize, t: usize) -> bool {
        t < 16 && self.word(slot, 2) >> t & 1 != 0
    }

    /// `grab_uber_index(…, 1)`: the trick assigned, −1 for a slot without
    /// tricks.
    pub fn assigned(&self, slot: usize) -> i32 {
        if self.tables.slots.get(slot).is_none_or(Vec::is_empty) {
            return -1;
        }
        i32::from(self.records[6 * slot + 1])
    }

    fn price(&self, slot: usize, t: usize) -> i32 {
        self.tables.slots.get(slot).and_then(|v| v.get(t)).map_or(0, |e| i32::from(e.price))
    }

    /// The focused item's value of a menu (its `+0xA0`'s `+0x18`).
    fn focused_value(screen: &Screen, menu: &str) -> Option<i32> {
        let m = find(screen, menu)?;
        let ui::Data::Menu(menu) = &screen.elements[m].data else { return None };
        let k = menu.focus?;
        Some(screen.elements[k].value as i32)
    }

    /// The parent menu of an element (its `+0x40`).
    fn in_menu(screen: &Screen, k: usize, menu: &str) -> bool {
        screen.elements[k].parent.is_some_and(|p| Some(p) == find(screen, menu))
    }

    /// The setup's part (`0x184A20` after the screen and its thread 0;
    /// the rider view and its camera in `crate::rider_view`, the music's
    /// screen 5 not ported): the
    /// costs hidden (`0x1846D8(…, 0)`) and the buttons' help (`0x1847F0`).
    pub fn setup(&self, screen: &mut Screen) {
        show_costs(screen, false);
        show_buttons(screen, false);
    }

    /// Each object as it is made (`0x1850F0`): the grabs' names and slots,
    /// `done` −1.
    pub fn object_made(&self, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        if let Some(&(_, text, v)) = GRABS.iter().find(|(n, _, _)| name_hash(n) == h) {
            screen.set_text_raw(k, text);
            screen.elements[k].value = v as u32;
        } else if h == name_hash("done") {
            screen.elements[k].value = u32::MAX;
        }
    }

    /// `0x183B78`: the grabs' side: `hilite right` hidden, `hilite left`
    /// and `helptext_choose` shown, `helptext_custom` hidden; `0x183C78`
    /// the other way round.
    fn side(screen: &mut Screen, tricks: bool) {
        drawn(screen, "hilite right", tricks);
        drawn(screen, "hilite left", !tricks);
        drawn(screen, "helptext_choose", !tricks);
        drawn(screen, "helptext_custom", tricks);
    }

    /// The start (`0x184C50`, before `uistate_start`): the grabs' side,
    /// `MenuMain` active and `MenuTrick` not.
    pub fn start(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn ui::Owner) {
        Self::side(screen, false);
        if let Some(m) = find(screen, "MenuMain") {
            screen.activate(ctx, owner, m, true);
        }
        if let Some(m) = find(screen, "MenuTrick") {
            screen.activate(ctx, owner, m, false);
        }
    }

    /// `0x183E50`: the tricks of the focused grab's slot (slot 1 without a
    /// focus). Each of `Trick00`–`08` passed over, hidden and −1, and its
    /// box `ck00`–`08` hidden and −1; then each available trick in turn on
    /// the next row: its name, shown, taken part in, its index the value;
    /// its box shown: `checkbox` assigned, `empty box` owned, `yell_dollar
    /// sign` for sale. Then the buttons that do the grab (`InstBtn0`,
    /// `InstBtn1`: by the slot, `0x45D5B0`; `InstBtn2` `square NML`), each
    /// sized from its texture × 0.8 (`0x183D78`), and the instruction's
    /// texts and buttons laid out across.
    pub fn fill(&self, ctx: &Ctx, screen: &mut Screen) {
        for i in 0..9 {
            if let Some(k) = find(screen, &format!("Trick{i:02}")) {
                screen.elements[k].set(flag::SKIP, true);
                screen.set_drawn(k, false);
                screen.elements[k].value = u32::MAX;
            }
            if let Some(k) = find(screen, &format!("ck{i:02}")) {
                screen.set_drawn(k, false);
                screen.elements[k].value = u32::MAX;
            }
        }
        let slot = Self::focused_value(screen, "MenuMain").unwrap_or(1);
        let Ok(slot) = usize::try_from(slot) else { return };
        let assigned = self.assigned(slot);
        let tricks = self.tables.slots.get(slot).cloned().unwrap_or_default();
        let mut row = 0;
        for (t, trick) in tricks.iter().enumerate() {
            if !self.available(slot, t) {
                continue;
            }
            if let Some(k) = find(screen, &format!("Trick{row:02}")) {
                screen.set_text_raw(k, &trick.name);
                screen.set_drawn(k, true);
                screen.elements[k].set(flag::SKIP, false);
                screen.elements[k].value = t as u32;
            }
            if let Some(k) = find(screen, &format!("ck{row:02}")) {
                screen.set_drawn(k, true);
                let tex = if self.for_sale(slot, t) {
                    "yell_dollar sign"
                } else if assigned == t as i32 {
                    "checkbox"
                } else {
                    "empty box"
                };
                if let ui::Data::Icon(i) = &mut screen.elements[k].data {
                    i.texture = ctx.lui.texture(tex).copied();
                    i.loaded = None;
                }
            }
            row += 1;
        }
        self.lay_out_buttons(ctx, screen, slot);
    }

    /// The instruction (`0x183E50`'s end): the buttons by the slot (0
    /// `bsl2`; 1 `bsl1`; 2 `bsr1`; 3 `bsr2`; 4 `bsl2` and `bsl1`; 9 `bsr1`
    /// and `bsr2`; else none), `InstBtn2` `square NML`; then across: the
    /// first button after `inst0` (its width + 10), the second after the
    /// first (+ its width + 10, when it has a texture), `InstBtn2` after
    /// `inst2` (+ 10), `inst1` after both buttons.
    fn lay_out_buttons(&self, ctx: &Ctx, screen: &mut Screen, slot: usize) {
        let (b0, b1) = match slot {
            0 => (Some("bsl2"), None),
            1 => (Some("bsl1"), None),
            2 => (Some("bsr1"), None),
            3 => (Some("bsr2"), None),
            4 => (Some("bsl2"), Some("bsl1")),
            9 => (Some("bsr1"), Some("bsr2")),
            _ => (None, None),
        };
        let mut sizes = [[0.0f32; 2]; 3];
        for (i, (name, tex)) in [("InstBtn0", b0), ("InstBtn1", b1), ("InstBtn2", Some("square NML"))].into_iter().enumerate() {
            let Some(k) = find(screen, name) else { return };
            let t = tex.and_then(|n| ctx.lui.texture(n).copied());
            if let ui::Data::Icon(icon) = &mut screen.elements[k].data {
                icon.texture = t;
                icon.loaded = None;
            }
            match t {
                // `0x183D78` with gp−0x5A00… (0.8): the texture's size.
                Some(t) => {
                    let size = [(t.uv[2] - t.uv[0]) * ICON_SCALE * 256.0, (t.uv[3] - t.uv[1]) * ICON_SCALE * 256.0];
                    screen.set_size(k, size);
                    screen.set_drawn(k, true);
                }
                None => screen.set_drawn(k, false),
            }
            sizes[i] = screen.size_of(k, [0.0; 2]);
        }
        let (Some(i0), Some(i1), Some(i2)) = (find(screen, "inst0"), find(screen, "inst1"), find(screen, "inst2")) else { return };
        let (Some(k0), Some(k1), Some(k2)) = (find(screen, "InstBtn0"), find(screen, "InstBtn1"), find(screen, "InstBtn2")) else { return };
        let w0 = screen.text_size(ctx, i0)[0] + 10.0;
        let w2 = screen.text_size(ctx, i2)[0] + 10.0;
        let p0 = screen.world_pos(i0);
        let p2 = screen.world_pos(i2);
        let mut x = p0[0] + w0;
        screen.elements[k0].pos[0] = x;
        let mut s1 = sizes[1][0];
        let has1 = matches!(&screen.elements[k1].data, ui::Data::Icon(i) if i.texture.is_some());
        if has1 {
            s1 += 10.0;
            x += sizes[0][0] + 10.0;
        } else {
            s1 = 0.0;
        }
        screen.elements[k1].pos[0] = x;
        screen.elements[k2].pos[0] = p2[0] + w2;
        let x1 = screen.elements[i0].pos[0] + w0 + 10.0 + sizes[0][0] + s1;
        screen.elements[i1].pos[0] = x1;
    }

    /// The element events (`fe_ubertrick_event`, `0x1852D8`).
    pub fn event(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn ui::Owner, element: usize, event: u32) -> UberOut {
        let value = screen.elements[element].value as i32;
        let on_main = Self::in_menu(screen, element, "MenuMain");
        let on_tricks = Self::in_menu(screen, element, "MenuTrick");
        match event {
            1 if on_main => {
                let has_tricks = find(screen, "MenuTrick").is_some();
                let key = if !has_tricks || value == -1 {
                    show_tricks(screen, false);
                    "kT_FEHELPAcceptTrick"
                } else {
                    show_tricks(screen, true);
                    self.fill(ctx, screen);
                    "kT_66HELPChooseCat"
                };
                if let Some(k) = find(screen, "helptext_choose") {
                    screen.set_text_key(k, name_hash(key));
                }
                UberOut::None
            }
            1 if on_tricks => {
                let (Some(slot), Some(t)) = (Self::focused_value(screen, "MenuMain"), Self::focused_value(screen, "MenuTrick")) else { return UberOut::None };
                let (slot, t) = (slot.max(0) as usize, t.max(0) as usize);
                let key = if !self.available(slot, t) || self.for_sale(slot, t) {
                    if self.mode != 0 {
                        Some("kT_FEHELPTrickBuyCTM")
                    } else if !self.for_sale(slot, t) {
                        None
                    } else if self.money < self.price(slot, t) {
                        Some("kT_OVRCMNSaveCashUber")
                    } else {
                        Some("kT_FEHELPTrickAvailBuy")
                    }
                } else {
                    Some("kT_66HELPCustomUber")
                };
                if let (Some(key), Some(k)) = (key, find(screen, "helptext_custom")) {
                    screen.set_text_key(k, name_hash(key));
                }
                self.show_cost(screen, slot, t);
                UberOut::None
            }
            5 if on_tricks => {
                let Some(slot) = Self::focused_value(screen, "MenuMain") else { return UberOut::None };
                let (slot, t) = (slot.max(0) as usize, value.max(0) as usize);
                if self.available(slot, t) && !self.for_sale(slot, t) {
                    self.records[6 * slot + 1] = t as u8;
                    self.fill(ctx, screen);
                    return UberOut::Commit;
                }
                if self.mode == 0 {
                    if !self.for_sale(slot, t) {
                        return UberOut::None;
                    }
                    let price = self.price(slot, t);
                    if price <= self.money {
                        let name = self.tables.slots.get(slot).and_then(|v| v.get(t)).map(|e| e.name.clone()).unwrap_or_default();
                        return UberOut::Buy(Box::new(BuyDesc { cost: price, money: self.money, credits: 0, name: Text::Raw(name), kind: Text::Key("kT_OVRCMNUbertrick"), question: Text::Key("kT_OVRCMNBuyThisUber") }));
                    }
                }
                UberOut::Refuse
            }
            5 if on_main => {
                if value == -1 {
                    return UberOut::Back;
                }
                if let Some(m) = find(screen, "MenuMain") {
                    screen.activate(ctx, owner, m, false);
                }
                if let Some(m) = find(screen, "MenuTrick") {
                    screen.menu_select(ctx, owner, m, 0);
                    screen.activate(ctx, owner, m, true);
                }
                Self::side(screen, true);
                show_costs(screen, true);
                show_buttons(screen, true);
                UberOut::None
            }
            6 if on_tricks => {
                if let Some(m) = find(screen, "MenuMain") {
                    screen.activate(ctx, owner, m, true);
                }
                if let Some(m) = find(screen, "MenuTrick") {
                    screen.activate(ctx, owner, m, false);
                    let focus = match &screen.elements[m].data {
                        ui::Data::Menu(menu) => menu.focus,
                        _ => None,
                    };
                    if let Some(k) = focus {
                        screen.set_colour(k, [1.0, 0.0, 0.0, 0.0]);
                    }
                    screen.menu_select(ctx, owner, m, 0xFF);
                }
                Self::side(screen, false);
                show_costs(screen, false);
                show_buttons(screen, false);
                UberOut::None
            }
            6 => UberOut::Back,
            // 7 (Square) on a trick: its anim (the entry's first half
            // word) for the rider view to play, once the view is set up.
            7 if on_tricks => {
                let (Some(slot), Some(t)) = (Self::focused_value(screen, "MenuMain"), Self::focused_value(screen, "MenuTrick")) else { return UberOut::None };
                match self.tables.slots.get(slot.max(0) as usize).and_then(|v| v.get(t.max(0) as usize)) {
                    Some(e) => UberOut::Preview(e.anim),
                    None => UberOut::None,
                }
            }
            _ => UberOut::None,
        }
    }

    /// `0x184590`: `cost_num` the trick's price, `have_num` the money.
    fn show_cost(&self, screen: &mut Screen, slot: usize, t: usize) {
        if let Some(k) = find(screen, "cost_num") {
            screen.set_text_raw(k, &money(self.price(slot, t)));
        }
        if let Some(k) = find(screen, "have_num") {
            screen.set_text_raw(k, &money(self.money));
        }
    }

    /// The buy popup closed (`fe_ubertrick_child_news`, `0x184FB0`): with
    /// Yes the price spent (`econ_spend`), the trick no longer for sale
    /// (`0x14FE78`), committed, `helptext_custom` `kT_66HELPCustomUber` and
    /// the costs again; either way the rows again.
    pub fn bought(&mut self, ctx: &Ctx, screen: &mut Screen, yes: bool, cost: i32) -> bool {
        let mut done = false;
        if yes
            && let (Some(slot), Some(t)) = (Self::focused_value(screen, "MenuMain"), Self::focused_value(screen, "MenuTrick"))
        {
            let (slot, t) = (slot.max(0) as usize, t.max(0) as usize);
            self.money -= cost;
            if t < 16 && 6 * slot + 3 < self.records.len() {
                let w = self.word(slot, 2) & !(1 << t);
                self.records[6 * slot + 2..6 * slot + 4].copy_from_slice(&w.to_le_bytes());
            }
            if let Some(k) = find(screen, "helptext_custom") {
                screen.set_text_key(k, name_hash("kT_66HELPCustomUber"));
            }
            self.show_cost(screen, slot, t);
            done = true;
        }
        self.fill(ctx, screen);
        done
    }

    /// The menus' answers (`0x185A48`): `MenuTrick` 9 the thread alone,
    /// else both; `MenuMain` 8 and 9 the thread alone, else both.
    pub fn answer(screen: &Screen, menu: usize, n: u32) -> u32 {
        if Some(menu) == find(screen, "MenuTrick") {
            if n == 9 { 0x100 } else { 0x101 }
        } else if (8..10).contains(&n) {
            0x100
        } else {
            0x101
        }
    }
}

/// The scale of the instruction's buttons (gp−0x5A00…−0x59F8, 0.8).
const ICON_SCALE: f32 = 0.8;

/// `0x1846D8`: `cost_num`, `cost_text`, `have_num`, `have_text`.
fn show_costs(screen: &mut Screen, on: bool) {
    for n in ["cost_num", "cost_text", "have_num", "have_text"] {
        drawn(screen, n, on);
    }
}

/// `0x1847F0`: `btext5`, `ps2sq`.
fn show_buttons(screen: &mut Screen, on: bool) {
    for n in ["btext5", "ps2sq"] {
        drawn(screen, n, on);
    }
}

/// `0x184898`: `To Execute info`, `Checkboxes`, `MenuTrick`, `InstBtn0`–`2`.
fn show_tricks(screen: &mut Screen, on: bool) {
    for n in ["To Execute info", "Checkboxes", "MenuTrick", "InstBtn0", "InstBtn1", "InstBtn2"] {
        drawn(screen, n, on);
    }
}
