//! The outfit shop (`cFEStateCharEquip`, id 14, 0xAF0 bytes, vtable
//! `0x46A188`; `12equ_char`) in its two flavours: **equip**, as the
//! character setup's Equip Gear (`fe_charequip_new(…, player, 0, 0)`) and
//! the lodge's (`(…, 0, 0, 1)`) open it, the character's owned items as a
//! tree of folders, each with a box ticked while it is worn, put on or taken
//! off through `outfit_equip` while the equip points stay within the limit;
//! and **buy**, the lodge's Buy Gear (`(…, 0, 1, 1)`): the items not yet
//! owned that the lodge's peak sells, each with a dollar sign green or red
//! by the money, bought through the buy popup (`bolt_unlock`). In the lodge
//! Square switches between the two. Spec: `docs/code/frontend.md`, *The
//! outfit shop*.
//!
//! The rider view and its camera (`0x19C020`) are `crate::rider_view`'s.
//! The item icons (`bolt01` equipping, `largeshape` buying)
//! are asked for as [`Picture`]s, which the game loads (the outfit cache,
//! `BoltFileIndexManager`, is the game's files at once).

use std::sync::Arc;

use ssx3_formats::lui::name_hash;
use ssx3_formats::rider::bolt::{Bolt, Item};

use crate::ui::{self, Ctx, Screen};

/// The equip points an outfit may take (gp−0x1818).
pub const LIMIT: i32 = 3392;
/// Where the points bars start (`0x19BCC8`, `0x19BD80`: 0x5DC).
const BAR_FROM: i32 = 1500;
/// The top of the tree (gp−0x1F20).
const ROOT: i16 = -1;
/// The boards' folder (gp−0x1F10), which turns the rider view (its mode 3,
/// and 4 coming out; the port has no view).
const BOARDS: i16 = 3;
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
/// The ticks before a focused item's preview is asked for
/// (`fe_charequip_ask_preview` `0x19A520` from the focus: 0x14).
const PREVIEW_DELAY: i32 = 0x14;

/// Each character's icons archive (`0x14B700`, the strings at `0x45A018`,
/// by character number): its images are the items' icons by name (`i044`),
/// and the buy previews are files beside it (`moby_icon_044.ssh`).
pub const ICONS: [&str; 10] = [
    "data/char/mobytxp.big|moby_icons.ssh",
    "data/char/kaoritxp.big|kaori_icons.ssh",
    "data/char/allegtxp.big|arielle_icons.ssh",
    "data/char/mactxp.big|mac_icons.ssh",
    "data/char/zoetxp.big|zoe_icons.ssh",
    "data/char/grifftxp.big|grommet_icons.ssh",
    "data/char/elisetxp.big|elise_icons.ssh",
    "data/char/natetxp.big|rocco_icons.ssh",
    "data/char/psymotxp.big|psymon_icons.ssh",
    "data/char/viggotxp.big|deiter_icons.ssh",
];

/// The ids the shop's pictures are uploaded under (the canvas's loaded
/// textures; the async loader's slots are 0–4): the icon (`+0xA68`) and the
/// preview (`+0xA70`).
pub const ICON_TEXTURE: u16 = 0x100;
pub const PREVIEW_TEXTURE: u16 = 0x101;

/// A picture the shop asks the game to upload under `id`: a file
/// (`data/char/…big|….ssh`) and, for an icon, the image in it by name (the
/// first four characters, `fe_charequip_icon` `0x19A0D0`); else its first.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Picture {
    pub id: u16,
    pub file: String,
    pub image: Option<String>,
}

/// An item's price (`+0x0E` × 10 when positive, as every reader of it
/// has it).
pub fn price(item: &Item) -> i32 {
    let p = i32::from(item.price);
    if p > 0 { p * 10 } else { p }
}

/// The preview's file for an icon (`fe_charequip_ask_preview`): the icons
/// archive's name up to its last `.` less one character, `_`, the icon's
/// digits from its first, and the rest from that `.` (`%s_%s%s`):
/// `data/char/mobytxp.big|moby_icon_044.ssh`.
pub fn preview_file(archive: &str, icon: &str) -> String {
    let dot = archive.rfind('.').unwrap_or(archive.len());
    let base = &archive[..dot.saturating_sub(1)];
    let digits = icon.trim_start_matches(|c: char| !c.is_ascii_digit());
    format!("{base}_{digits}{}", &archive[dot..])
}

/// The outfits the front end reads and changes: the outfit data and, per
/// character 0–9, its record's states in the player's profile (item id and
/// flags: 0x02 owned, 0x04 equipped as the shop shows it, 0x10 worn), and
/// its money (`econ_money`).
#[derive(Debug, Clone, Default)]
pub struct Wardrobe {
    pub bolt: Option<Arc<Bolt>>,
    pub states: Vec<Vec<(i16, u16)>>,
    pub money: [i32; 10],
    /// The outfits' part and texture files' sizes by their names as the
    /// Bolt items give them, lower case (`data/char/mdlps2.big|moby_topa.mpf`),
    /// for the outfit cache's room (`crate::outfit_cache`).
    pub sizes: Arc<std::collections::HashMap<String, u32>>,
}

impl Wardrobe {
    /// A file's size as the outfit cache counts it (0 for one unknown).
    pub fn size_of(&self, name: &str) -> u32 {
        self.sizes.get(&name.to_ascii_lowercase()).copied().unwrap_or(0)
    }

    /// Character `c`'s record's entries (`charsave_record`'s `+0x290`:
    /// item and flags), in order.
    pub fn states(&self, c: u8) -> &[(i16, u16)] {
        self.states.get(usize::from(c)).map_or(&[], Vec::as_slice)
    }

    /// An item's state in the record (0 for one it doesn't hold).
    fn state(&self, c: u8, id: i16) -> u16 {
        self.states(c).iter().find(|s| s.0 == id).map_or(0, |s| s.1)
    }

    fn worn(&self, c: u8) -> Vec<i16> {
        self.states(c).iter().filter(|s| s.1 & 0x10 != 0).map(|s| s.0).collect()
    }

    /// The items character `c` wears (flag 0x10), as a model is dressed
    /// (empty for none known: a new career's outfit).
    pub fn worn_items(&self, c: u8) -> Vec<i16> {
        self.worn(c)
    }

    /// The character's money (`econ_money`).
    pub fn money_of(&self, c: u8) -> i32 {
        self.money.get(usize::from(c)).copied().unwrap_or(0)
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

    /// `charsave_set_item_owned` (`0x151CB8`): an item's state bit 0x02.
    fn set_owned(&mut self, c: u8, id: i16) {
        if let Some(s) = self.states.get_mut(usize::from(c)).and_then(|st| st.iter_mut().find(|s| s.0 == id)) {
            s.1 |= 2;
        }
    }

    /// `bolt_unlock` (`0x14B560`): the item owned, and with it every item
    /// of the character whose price is minus its id (a bundle); paid for
    /// when asked (`econ_spend`, the price as the shop shows it). The money
    /// left (`econ_money` when not paying).
    pub fn unlock(&mut self, c: u8, id: i16, pay: bool) -> i32 {
        let Some(b) = self.bolt.clone() else { return self.money_of(c) };
        self.set_owned(c, id);
        for item in b.items_of(c) {
            if price(item) == -i32::from(id) {
                self.set_owned(c, item.id);
            }
        }
        if pay && let Some(m) = self.money.get_mut(usize::from(c)) {
            *m -= b.item(c, id).map_or(0, price);
        }
        self.money_of(c)
    }
}

/// The shop's state (the fields of `cFEStateCharEquip`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Equip {
    /// `+0x44` the player, `+0xBC` their character.
    pub player: u8,
    pub character: u8,
    /// `+0xC8`: buying (else equipping).
    pub buy: bool,
    /// `+0xAE4`: opened from the lodge.
    pub lodge: bool,
    /// `+0xCC`: the peak whose items are sold (from the character's last
    /// place in the lodge or buying, else −1).
    peak: i32,
    /// `+0xC0` the money, `+0xC4` the equip points in use.
    money: i32,
    points: i32,
    /// `+0x124` the folder's items (count `+0x958`).
    items: Vec<i16>,
    /// `+0xD0` the folders opened, the top first (depth `+0x120`).
    folders: Vec<i16>,
    /// `+0xA78`: each shown row's change to the points if chosen.
    changes: [i32; ROWS],
    /// `+0xA60`: the icons archive is in.
    icons_in: bool,
    /// `+0x95C` the ticks before the preview is asked for (−1 none),
    /// `+0x960` its file, `+0xA6C` asked, `+0xA70` the preview's texture.
    preview_delay: i32,
    preview_file: String,
    preview_asked: bool,
    preview: Option<u16>,
    /// The pictures to upload, since last taken.
    pub pictures: Vec<Picture>,
    /// `shop-preview`: the item bought that the equip question offers, and
    /// whether it was answered Yes.
    pub offer: Option<i16>,
    pub offer_yes: bool,
    /// `shop-preview`: the rider shows the item, so its picture isn't
    /// drawn over it.
    pub no_picture: bool,
}

/// The `shop-preview` mod's seams (`docs/mods.md`); both off, the
/// game's shop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShopMod {
    /// Buying, the rider shown wearing the focused item as well as the
    /// item's picture (the game hides the rider in Buy Gear).
    pub preview: bool,
    /// An item bought that fits the equip points, the question whether to
    /// put it on now.
    pub equip_question: bool,
}

/// What a button did to the shop.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Done {
    /// Nothing more.
    Stay,
    /// The record's states changed (the profile to be written).
    Changed,
    /// Back from the top: the flow's back.
    Leave,
    /// Buying an item the money covers: the buy popup over the shop
    /// (`fe_charequip_open_buy` `0x19C820`, `buydesc_set_item` `0x1CAB58`:
    /// the item's name, `kT_CMNItemColon`, `kT_OVRCMNBuyItem`, its price
    /// and the money).
    Buy { name: String, price: i32, money: i32 },
}

impl Equip {
    /// `fe_charequip_new` (`0x198DF0`): the money, the states committed
    /// (`outfit_commit`), the points in use; in the lodge or buying, the
    /// peak by the character's last place (`charsave_last_place`, the
    /// record's `+0x27C`: 0x11 and 0x12 peak 1, 0x13 and 0x14 peak 2, 0x15
    /// peak 3, anything else 1), else −1; the top folder's items; the icons
    /// archive asked for (`0x19DA48`).
    pub fn new(player: u8, character: u8, buy: bool, lodge: bool, last_place: u32, w: &mut Wardrobe) -> Equip {
        w.commit(character);
        let peak = if buy || lodge {
            match last_place {
                0x13 | 0x14 => 2,
                0x15 => 3,
                _ => 1,
            }
        } else {
            -1
        };
        let mut e = Equip {
            player,
            character,
            buy,
            lodge,
            peak,
            money: w.money_of(character),
            points: w.points(character),
            items: Vec::new(),
            folders: vec![ROOT],
            changes: [NO_CHANGE; ROWS],
            offer: None,
            offer_yes: false,
            no_picture: false,
            icons_in: false,
            preview_delay: -1,
            preview_file: String::new(),
            preview_asked: false,
            preview: None,
            pictures: Vec::new(),
        };
        e.fill(w, ROOT);
        e
    }

    fn depth(&self) -> usize {
        self.folders.len() - 1
    }

    /// The folder shown and how deep (`+0xD0`, `+0x120`); the boards'
    /// folder turns the rider view (`fe_charequip_event`: opened, its mode
    /// 3; left, 4).
    pub fn folder(&self) -> (i16, usize) {
        (self.folders.last().copied().unwrap_or(ROOT), self.depth())
    }

    /// Whether `folder` is the boards' (gp−0x1F10).
    pub fn is_boards(folder: i16) -> bool {
        folder == BOARDS
    }

    fn item<'a>(&self, w: &'a Wardrobe, id: i16) -> Option<&'a Item> {
        w.bolt.as_ref().and_then(|b| b.item(self.character, id))
    }

    /// `fe_charequip_fill` (`0x19B1B8`): the items the shop lists in
    /// `folder` (`bolt_items_in_folder(…, folder, −1, 0)`), those named
    /// with flag 4 (an item) or 0x20 (a folder). Equipping: an item when
    /// owned (state 0x02), a folder when it holds an owned item
    /// (`fe_charequip_folder_owned` `0x19B008`, through its folders).
    /// Buying: an item not owned and of the shop's peak (any with no peak),
    /// a folder when it holds one (`fe_charequip_folder_buyable`
    /// `0x19B0D0`: through its folders, an item with flag 4, not a folder,
    /// not owned, of the peak). Sorted by the library's `qsort`
    /// (`0x418AE8`, `ssx3_formats::qsort`) with `0x198DD8` (the first
    /// item's place, the i16 at +0x0A, less the second's), so items of one
    /// place come out in `qsort`'s order, not the listing's.
    fn fill(&mut self, w: &Wardrobe, folder: i16) {
        self.items.clear();
        let Some(b) = w.bolt.as_ref() else { return };
        let c = self.character;
        let owned = |id: i16| w.state(c, id) & 2 != 0;
        let of_peak = |i: &Item| self.peak == -1 || i32::from(i.peak) == self.peak;
        let mut items: Vec<(i16, i16)> = Vec::new();
        for item in b.in_folder(c, folder, -1, false) {
            if item.name.is_empty() || item.flags & 0x24 == 0 {
                continue;
            }
            let inside = || b.in_folder(c, item.id, -1, true);
            let shown = match (item.flags & 0x20 != 0, self.buy) {
                (false, false) => owned(item.id),
                (true, false) => inside().iter().any(|i| i.flags & 4 != 0 && i.flags & 0x20 == 0 && owned(i.id)),
                (false, true) => !owned(item.id) && of_peak(item),
                (true, true) => inside().iter().any(|i| i.flags & 4 != 0 && !owned(i.id) && i32::from(i.peak) == self.peak && i.flags & 0x20 == 0),
            };
            if shown {
                items.push((item.order, item.id));
            }
        }
        ssx3_formats::qsort::qsort(&mut items, &|a: &(i16, i16), b: &(i16, i16)| a.0.cmp(&b.0));
        self.items = items.into_iter().map(|i| i.1).collect();
    }

    /// The `heading` (`0x19BC18`): `kT_FECategories` at the top, else the
    /// folder's name as a string key.
    fn heading(&self, w: &Wardrobe, screen: &mut Screen, folder: i16) {
        let Some(k) = screen.find_name("heading") else { return };
        let key = if folder == ROOT { name_hash("kT_FECategories") } else { self.item(w, folder).map_or(0, |i| name_hash(&i.name)) };
        screen.set_text_key(k, key);
    }

    fn title(buy: bool) -> u32 {
        name_hash(if buy { "kT_CMNBuyGear" } else { "kT_CMNEquipGear" })
    }

    /// Each object as it is made (`fe_charequip_object`, `0x199490`):
    /// `title equip character` the flavour's title; `helptext` hidden;
    /// `btext5` in the lodge the other flavour's title, else hidden;
    /// `ps2sq`, `xby`, `ngcy` hidden outside the lodge; `heading` the top's;
    /// `MnuGroups` over the items; `buytotals` hidden equipping; `1right`
    /// the money; `2right` and `points` emptied; `bolt01` and `equip
    /// points` kept; `barandpoints`, `overbar`, `overbar2`, `equip btm
    /// left`, `largeshape` hidden; the rows filled, or hidden past the
    /// items.
    pub fn object_made(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let is = |n: &str| h == name_hash(n);
        if is("title equip character") {
            screen.set_text_key(k, Self::title(self.buy));
        } else if is("btext5") {
            if self.lodge {
                screen.set_text_key(k, Self::title(!self.buy));
            } else {
                screen.set_drawn(k, false);
            }
        } else if is("ps2sq") || is("xby") || is("ngcy") {
            if !self.lodge {
                screen.set_drawn(k, false);
            }
        } else if is("heading") {
            self.heading(w, screen, ROOT);
        } else if is(MENU) {
            screen.menu_set_count(k, self.items.len() as u8);
        } else if is("buytotals") {
            if !self.buy {
                screen.set_drawn(k, false);
            }
        } else if is("1right") {
            screen.set_text_raw(k, &money(self.money));
        } else if is("2right") || is("points") {
            screen.set_text_raw(k, "");
        } else if ["helptext", "barandpoints", "overbar", "overbar2", "equip btm left", "largeshape"].iter().any(|n| is(n)) {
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

    fn row(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, r: usize) {
        if self.buy { self.row_buy(ctx, w, screen, r) } else { self.row_equip(ctx, w, screen, r) }
    }

    /// A row's box (`check1`–`check6`) shown with a texture of the `.LUI`
    /// by name, or hidden.
    fn row_box(ctx: &Ctx, screen: &mut Screen, r: usize, texture: Option<&str>) {
        let Some(k) = screen.find_name(&format!("check{}", r + 1)) else { return };
        match texture.and_then(|n| ctx.lui.texture_by_hash(name_hash(n))) {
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

    /// A row's text: an item's name as written, a folder's as a string key.
    fn row_text(screen: &mut Screen, r: usize, item: &Item) {
        if let Some(k) = screen.find_name(&(r + 1).to_string()) {
            if item.flags & 0x20 != 0 {
                screen.set_text_key(k, name_hash(&item.name));
            } else {
                screen.set_text_raw(k, &item.name);
            }
            screen.set_drawn(k, true);
        }
    }

    /// `fe_charequip_row` (`0x19B818`): row `r`'s item (the window's first
    /// plus `r`): its text; an item's box ticked while equipped (state
    /// 0x04: `checkbox`, else `empty box`) and the change to the points if
    /// it were chosen (`outfit_equip` tried on a copy of the states); a
    /// folder has no box (`+0xAA0`, 0).
    fn row_equip(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, r: usize) {
        let (first, _) = Self::window(screen);
        let Some(&id) = self.items.get(first + r) else { return };
        let Some(item) = self.item(w, id) else { return };
        self.changes[r] = NO_CHANGE;
        let mut icon = None;
        if item.flags & 0x20 == 0 {
            let equipped = w.state(self.character, id) & 4 != 0;
            let mut trial = w.clone();
            let before = trial.points(self.character);
            trial.equip(self.character, id, !equipped);
            self.changes[r] = trial.points(self.character) - before;
            icon = Some(if equipped { "checkbox" } else { "empty box" });
        }
        Self::row_text(screen, r, item);
        Self::row_box(ctx, screen, r, icon);
    }

    /// `fe_charequip_row_buy` (`0x19BA98`): row `r`'s text; an item's box
    /// `dollarred` when its price is over the money, else `dollargreen`; a
    /// folder's none (`+0xAA0`).
    fn row_buy(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, r: usize) {
        let (first, _) = Self::window(screen);
        let Some(&id) = self.items.get(first + r) else { return };
        let Some(item) = self.item(w, id) else { return };
        let icon = (item.flags & 0x20 == 0).then(|| if self.money < price(item) { "dollarred" } else { "dollargreen" });
        Self::row_text(screen, r, item);
        Self::row_box(ctx, screen, r, icon);
    }

    /// `fe_charequip_rows` (`0x19B650`): every row hidden; with `reset`
    /// the menu over the items (at least one); the rows from the window's
    /// first filled (`fe_charequip_rows_buy` `0x19B5D0` or the equip
    /// flavour's `0x19B550`); none filled, row `1` says `kT_FEEmpty` in
    /// white and the menu has one item. The item to select (the same row,
    /// or the first with `reset`), when `select`.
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

    fn draw_named(screen: &mut Screen, name: &str, on: bool) {
        if let Some(k) = screen.find_name(name) {
            screen.set_drawn(k, on);
        }
    }

    /// The flavour's own start: equipping `0x19A270` (the title, `buytotals`
    /// and `largeshape` hidden, `equip btm left` shown, the view on);
    /// buying `fe_charequip_start_buy` (`0x19A340`: the title, `equip btm
    /// left` and `barandpoints` hidden, the view off, `buytotals` shown).
    fn start_flavour(&self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("title equip character") {
            screen.set_text_key(k, Self::title(self.buy));
        }
        let on: &[(&str, bool)] = if self.buy {
            &[("equip btm left", false), ("barandpoints", false), ("buytotals", true)]
        } else {
            &[("buytotals", false), ("largeshape", false), ("equip btm left", true)]
        };
        for &(name, on) in on {
            Self::draw_named(screen, name, on);
        }
    }

    /// The start (`fe_charequip_start`, `0x1993D8`): the flavour's start;
    /// the bars; the rows filled from the first; the item to select.
    pub fn start(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen) -> Option<u8> {
        self.start_flavour(screen);
        self.bar(screen);
        self.prospect(screen, 0);
        self.rows(ctx, w, screen, true, true)
    }

    /// The focus moved (`fe_charequip_focus` `0x19A9F0`): the flavour's,
    /// then the help.
    fn focused(&mut self, w: &Wardrobe, screen: &mut Screen) {
        if screen.find_name(MENU).is_none() {
            return;
        }
        if self.buy {
            self.focus_buy(w, screen);
        } else {
            self.focus_equip(w, screen);
        }
        self.help(w, screen);
    }

    /// `fe_charequip_focus_equip` (`0x19AA40`): `barandpoints`, `bolt01`
    /// and `points` hidden; on an item (flag 4, not a folder)
    /// `barandpoints` shown, `overbar2` at its change (else at 0), and
    /// once the icons archive is in, `bolt01` shown with the item's icon
    /// (`fe_charequip_icon`, `0x19A0D0`).
    fn focus_equip(&mut self, w: &Wardrobe, screen: &mut Screen) {
        for name in ["barandpoints", "bolt01", "points"] {
            Self::draw_named(screen, name, false);
        }
        let (first, selected) = Self::window(screen);
        let mut prospect = 0;
        if let Some(item) = self.items.get(selected).and_then(|&id| self.item(w, id))
            && item.flags & 4 != 0
            && item.flags & 0x20 == 0
        {
            Self::draw_named(screen, "barandpoints", true);
            prospect = selected.checked_sub(first).and_then(|r| self.changes.get(r)).copied().unwrap_or(0);
            if !item.icon.is_empty()
                && self.icons_in
                && let Some(k) = screen.find_name("bolt01")
            {
                screen.set_drawn(k, true);
                self.pictures.push(Picture { id: ICON_TEXTURE, file: ICONS[usize::from(self.character).min(9)].to_string(), image: Some(item.icon.chars().take(4).collect()) });
                if let ui::Data::Icon(i) = &mut screen.elements[k].data {
                    i.loaded = Some(ICON_TEXTURE);
                    i.texture = None;
                }
            }
        }
        self.prospect(screen, prospect);
    }

    /// `fe_charequip_focus_buy` (`0x19ABB0`): `largeshape` hidden, then on
    /// an item with its preview in, shown with it; `2right` hidden, then on
    /// an item (not a folder) its price.
    fn focus_buy(&mut self, w: &Wardrobe, screen: &mut Screen) {
        let (_, selected) = Self::window(screen);
        let item = self.items.get(selected).and_then(|&id| self.item(w, id));
        if let Some(k) = screen.find_name("largeshape") {
            screen.set_drawn(k, false);
            if item.is_some()
                && !self.no_picture
                && let Some(t) = self.preview
            {
                if let ui::Data::Icon(i) = &mut screen.elements[k].data {
                    i.loaded = Some(t);
                    i.texture = None;
                }
                screen.set_drawn(k, true);
            }
        }
        if let Some(k) = screen.find_name("2right") {
            screen.set_drawn(k, false);
            if let Some(item) = item.filter(|i| i.flags & 0x20 == 0) {
                screen.set_text_raw(k, &money(price(item)));
                screen.set_drawn(k, true);
            }
        }
    }

    /// `fe_charequip_ask_preview` (`0x19A520`): the preview shown so far
    /// given up; on an item with an icon, its preview's file
    /// ([`preview_file`]) to be asked for after `delay` ticks (20 from the
    /// focus).
    fn ask_preview(&mut self, w: &Wardrobe, screen: &Screen, delay: i32) {
        let Some(m) = screen.find_name(MENU) else { return };
        self.preview = None;
        let selected = usize::from(screen.menu(m).selected);
        if let Some(item) = self.items.get(selected).and_then(|&id| self.item(w, id))
            && !item.icon.is_empty()
        {
            self.preview_delay = delay;
            self.preview_file = preview_file(ICONS[usize::from(self.character).min(9)], &item.icon);
        }
    }

    /// `fe_charequip_help` (`0x19A7D0`): `helptext` shown with, past the
    /// items, `kT_HELPBoughtMaxItems` (buying), `kT_HELPBuyItemInCTM`
    /// (equipping outside the lodge) or `kT_HELPNoItemsCTM`; on a folder
    /// `kT_FEHELPChooseCatContinue`; buying, `kT_129HELPSaveCashItem` when
    /// the price is over the money, else `kT_FEHELPItemAvailBuy`;
    /// equipping, `kT_FEHELPRemoveItems` when the row's change would go
    /// over the limit, else `kT_FEYourCurrentOutfit`.
    fn help(&self, w: &Wardrobe, screen: &mut Screen) {
        let Some(k) = screen.find_name("helptext") else { return };
        let (first, selected) = Self::window(screen);
        let key = match self.items.get(selected).and_then(|&id| self.item(w, id)) {
            None if self.buy => "kT_HELPBoughtMaxItems",
            None if !self.lodge => "kT_HELPBuyItemInCTM",
            None => "kT_HELPNoItemsCTM",
            Some(i) if i.flags & 0x20 != 0 => "kT_FEHELPChooseCatContinue",
            Some(i) if self.buy => {
                if self.money < price(i) {
                    "kT_129HELPSaveCashItem"
                } else {
                    "kT_FEHELPItemAvailBuy"
                }
            }
            Some(_) => {
                let change = selected.checked_sub(first).and_then(|r| self.changes.get(r)).copied().unwrap_or(NO_CHANGE);
                if LIMIT < self.points + change { "kT_FEHELPRemoveItems" } else { "kT_FEYourCurrentOutfit" }
            }
        };
        screen.set_text_key(k, name_hash(key));
        screen.set_drawn(k, true);
    }

    /// An item's flags (its `+0x34`).
    fn flags(&self, w: &Wardrobe, id: i16) -> u32 {
        self.item(w, id).map_or(0, |i| i.flags)
    }

    /// `fe_charequip_event` (`0x199C60`), and the item to select after it.
    /// Focus (1): buying, the preview asked for; the focus. Chosen (5) on
    /// row `r` (its value): a folder opened (one deeper, the heading its
    /// name, its items, the rows from the first); an item (flag 4) bought
    /// when the money covers its price (the buy popup, [`Done::Buy`]), or
    /// put on or taken off (`fe_charequip_toggle` `0x19BF20`) when the
    /// points in use plus its change stay within the limit, the points
    /// counted again, the rows filled again on the same item, the bars.
    /// Back (6): from the top, the flow's back; in a folder, the heading,
    /// items and rows of the one above (the depth itself goes down in the
    /// menu's question 7, [`Equip::ask`]).
    pub fn event(&mut self, ctx: &Ctx, w: &mut Wardrobe, screen: &mut Screen, element: usize, event: u32) -> (Done, Option<u8>) {
        match event {
            1 => {
                if self.buy {
                    self.ask_preview(w, screen, PREVIEW_DELAY);
                }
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
                if flags & 4 == 0 {
                    return (Done::Stay, None);
                }
                if self.buy {
                    let Some(item) = self.item(w, id) else { return (Done::Stay, None) };
                    if price(item) <= self.money {
                        return (Done::Buy { name: item.name.clone(), price: price(item), money: self.money }, None);
                    }
                    return (Done::Stay, None);
                }
                let change = self.changes.get(r).copied().unwrap_or(NO_CHANGE);
                if LIMIT < change + self.points || !self.toggle(w, screen) {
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

    /// `fe_charequip_switch` (`0x19A408`, the lodge's Square): the other
    /// flavour, its start, `btext5` the first one's title; back at the top,
    /// the heading, items and rows from the first.
    fn switch(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen) -> Option<u8> {
        self.buy = !self.buy;
        self.start_flavour(screen);
        if let Some(k) = screen.find_name("btext5") {
            screen.set_text_key(k, Self::title(!self.buy));
        }
        self.folders = vec![ROOT];
        self.heading(w, screen, ROOT);
        self.fill(w, ROOT);
        self.rows(ctx, w, screen, true, true)
    }

    /// The menu's questions (`fe_charequip_query` `0x199F58`, `+0xA4`, a
    /// jump table at `0x4604D0`), with the item to select after it: 1 may
    /// it stop on `index` (the first always, any while the list is empty,
    /// else those in the list); 2 and 3 (scrolled) the rows filled again;
    /// 6 (chosen) the item's thread and sound (0x101), or the menu's sound
    /// (0x110) on a row past the list or, equipping, on an item that would
    /// go over the limit (buying always 0x101: the price test's result is
    /// dropped); 7 (back) one folder up when in one (1), else 0x101; 8
    /// (Square) in the lodge the flavours switched (0x101), else the thread;
    /// 9 the thread; the rest 0x101.
    pub fn ask(&mut self, ctx: &Ctx, w: &Wardrobe, screen: &mut Screen, n: u32, index: u8) -> (u32, Option<u8>) {
        let r = match n {
            1 => u32::from(index == 0 || self.items.is_empty() || usize::from(index) < self.items.len()),
            2 | 3 => {
                self.rows(ctx, w, screen, false, false);
                1
            }
            6 => {
                let Some(m) = screen.find_name(MENU) else { return (0x101, None) };
                let (first, selected) = (usize::from(screen.menu(m).first), usize::from(screen.menu(m).selected));
                let Some(&id) = self.items.get(selected) else { return (0x110, None) };
                if self.flags(w, id) & 0x20 != 0 || self.buy {
                    return (0x101, None);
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
            8 if self.lodge => return (0x101, self.switch(ctx, w, screen)),
            8 | 9 => 0x100,
            _ => 0x101,
        };
        (r, None)
    }

    /// The update after the input (`0x199970`): the icons archive in once
    /// (`+0xA60`; the port's at once), then the focus again; `loading text`
    /// shown, buying, while the preview is asked for or waiting
    /// (`+0xA6C` ≥ 0 or `+0x95C` > 0), equipping, while the rider view
    /// isn't shown (`+0xCC8`: [`crate::rider_view::Stages`]); buying, the
    /// preview's tick (`fe_charequip_preview_tick` `0x19A670`: the delay
    /// counted down and the file asked for at 0; once in, uploaded as the
    /// preview and the focus again).
    pub fn update(&mut self, w: &Wardrobe, screen: &mut Screen, view_shown: bool) {
        if !self.icons_in {
            self.icons_in = true;
            self.focused(w, screen);
        }
        if let Some(k) = screen.find_name("loading text") {
            let on = if self.buy { self.preview_asked || self.preview_delay > 0 } else { !view_shown };
            screen.set_drawn(k, on);
        }
        if !self.buy {
            return;
        }
        if self.preview_delay < 1 {
            if self.preview_asked {
                // The game's loads are done by the next tick.
                self.preview = Some(PREVIEW_TEXTURE);
                self.preview_asked = false;
                self.focused(w, screen);
            }
        } else {
            self.preview_delay -= 1;
            if self.preview_delay == 0 {
                self.pictures.push(Picture { id: PREVIEW_TEXTURE, file: self.preview_file.clone(), image: None });
                self.preview_asked = true;
                self.preview_delay = -1;
            }
        }
    }

    /// `fe_charequip_child_news` (`0x1998A8`) on a child closing (0x16):
    /// the buy popup (id 7) answered Yes: the item bought
    /// (`fe_charequip_buy` `0x19BEB8`: `bolt_unlock(…, item, 1)`, the money
    /// left kept), `1right` the money, the item out of the list
    /// (`fe_charequip_remove_item` `0x19B490`: the menu's first at most the
    /// count less 6, its selection at most the count less 1, its count
    /// left as it was) and the rows filled again. The item, when bought.
    pub fn bought(&mut self, ctx: &Ctx, w: &mut Wardrobe, screen: &mut Screen) -> (Option<i16>, Option<u8>) {
        let Some(m) = screen.find_name(MENU) else { return (None, None) };
        let selected = usize::from(screen.menu(m).selected);
        let Some(&id) = self.items.get(selected) else { return (None, None) };
        self.money = w.unlock(self.character, id, true);
        if let Some(k) = screen.find_name("1right") {
            screen.set_text_raw(k, &money(self.money));
        }
        self.items.remove(selected);
        let n = self.items.len() as i32;
        let menu = screen.menu_mut(m);
        menu.first = (i32::from(menu.first).min(n - 6)).max(0) as u8;
        menu.selected = (i32::from(menu.selected).min(n - 1)).max(0) as u8;
        (Some(id), self.rows(ctx, w, screen, false, true))
    }

    /// `shop-preview`: the wardrobe with the focused item (an item, not a
    /// folder) put on, as the view is to wear it; `None` on a folder or
    /// past the items.
    pub fn trial(&self, w: &Wardrobe, screen: &Screen) -> Option<Wardrobe> {
        let (_, selected) = Self::window(screen);
        let &id = self.items.get(selected)?;
        let flags = self.flags(w, id);
        if flags & 0x20 != 0 || flags & 4 == 0 {
            return None;
        }
        let mut trial = w.clone();
        trial.equip(self.character, id, true);
        Some(trial)
    }

    /// `shop-preview`: whether item `id` may be put on as Equip Gear would
    /// let it (its change to the points within the limit).
    pub fn may_wear(&self, w: &Wardrobe, id: i16) -> bool {
        if self.flags(w, id) & 4 == 0 || w.state(self.character, id) & 4 != 0 {
            return false;
        }
        let mut trial = w.clone();
        let before = trial.points(self.character);
        trial.equip(self.character, id, true);
        LIMIT >= w.points(self.character) + trial.points(self.character) - before
    }

    /// `shop-preview`: item `id` put on as Equip Gear's toggle does
    /// (`outfit_equip`, then committed), the points counted again.
    pub fn wear(&mut self, w: &mut Wardrobe, id: i16) {
        w.equip(self.character, id, true);
        w.commit(self.character);
        self.points = w.points(self.character);
    }

    /// An item's name as the rows write it.
    pub fn name_of(&self, w: &Wardrobe, id: i16) -> String {
        self.item(w, id).map(|i| i.name.clone()).unwrap_or_default()
    }

    /// The record's states for the profile.
    pub fn states(&self, w: &Wardrobe) -> Vec<(i16, u16)> {
        w.states(self.character).to_vec()
    }

    /// The pictures asked for since last taken.
    pub fn take_pictures(&mut self) -> Vec<Picture> {
        std::mem::take(&mut self.pictures)
    }

    pub fn is_root(&self) -> bool {
        self.folders.last() == Some(&ROOT)
    }

    /// Whether the folder open is the boards' (the rider view's mode 3).
    pub fn in_boards(&self) -> bool {
        self.folders.last() == Some(&BOARDS)
    }
}

/// The options word's language (`0x535010` bits 22–24), which
/// `fe_format_money` reads each time; the game sets it as its options
/// change ([`set_money_language`]).
static MONEY_LANGUAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Keeps the options word's language for [`money`].
pub fn set_money_language(language: u8) {
    MONEY_LANGUAGE.store(language, std::sync::atomic::Ordering::Relaxed);
}

/// A sum as `fe_format_money` writes it in the options' language.
pub fn money(sum: i32) -> String {
    money_text(sum, MONEY_LANGUAGE.load(std::sync::atomic::Ordering::Relaxed))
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
        assert_eq!(money(12_345), "$ 12,345");
        assert_eq!(money(-1_234_567), "$ -1,234,567");
        assert_eq!(money_text(12_345, 1), "12 345 $");
        assert_eq!(money_text(999, 2), "$ 999");
        assert_eq!(money(0), "$ 0");
    }

    /// The preview's file beside the icons archive.
    #[test]
    fn preview_files() {
        assert_eq!(preview_file(ICONS[0], "i044"), "data/char/mobytxp.big|moby_icon_044.ssh");
        assert_eq!(preview_file(ICONS[2], "i365"), "data/char/allegtxp.big|arielle_icon_365.ssh");
    }

    /// The equip lists' ties: nine folders hold items of one place
    /// (`BOLTPS2.DAT`); in the full lists (everything owned, Equip Gear) and
    /// the shop's (nothing owned, Buy Gear at each peak) the library's
    /// `qsort` leaves them in the listing's order, as a stable sort would.
    #[test]
    fn retail_equip_ties() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let bolt = Arc::new(ssx3_formats::rider::bolt::parse(&std::fs::read(root.join("DATA/CHAR/BOLTPS2.DAT")).unwrap()).unwrap());
        let mut tied = Vec::new();
        for (buy, state, place) in [(false, 2, 0x11), (true, 0, 0x11), (true, 0, 0x13), (true, 0, 0x15)] {
            let states = (0..10u8).map(|c| bolt.items_of(c).map(|i| (i.id, state)).collect()).collect();
            let mut w = Wardrobe { bolt: Some(bolt.clone()), states, ..Default::default() };
            for c in 0..10u8 {
                let mut e = Equip::new(0, c, buy, false, place, &mut w);
                for f in bolt.items_of(c).filter(|i| i.flags & 0x20 != 0).map(|i| i.id) {
                    e.fill(&w, f);
                    let place = |id: &i16| bolt.item(c, *id).unwrap().order;
                    let mut stable = e.items.clone();
                    stable.sort_by_key(place);
                    assert_eq!(e.items, stable, "character {c} folder {f}");
                    if !buy && e.items.windows(2).any(|p| place(&p[0]) == place(&p[1])) {
                        tied.push((c, f));
                    }
                }
            }
        }
        assert_eq!(tied, [(1, 24), (1, 3), (1, 10), (3, 23), (4, 23), (4, 9), (5, 19), (8, 9), (9, 6)]);
    }
}
