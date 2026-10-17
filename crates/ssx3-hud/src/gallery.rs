//! The reward galleries (`129 rewardgallery`; `docs/code/frontend-online.md`
//! *The reward gallery*): one state per kind of reward on a shared base
//! (`fe_gallery_new` `0x1CEEE8`, id 0x2F, vtable `0x46A008`), opened from
//! the rewards room. A grid of 4 rows by 8 cells over every reward of the
//! kind: an owned one shows its icon, one for sale here a dollar sign, the
//! rest a question mark; an owned reward is viewed, one on this peak's lodge
//! bought.

use crate::charequip::{Picture, money};
use crate::eventselect::printf;
use crate::lodge::{BuyDesc, Text};
use crate::reward_list::RewardNames;
use crate::ui::{self, Ctx, Screen};
use ssx3_formats::lui::name_hash;

/// Rows and cells shown (`+0x58`, `+0x5C`).
const ROWS: usize = 4;
const COLUMNS: usize = 8;
/// The uploaded icons' ids (each image of the icon file under its name).
pub const ICON_TEXTURE: u16 = 0x200;
/// The cells' colour (`0x4C6218`: `fe2_static_init` A 0.6, R G B 1) and
/// the focused cell's (`0x4C6208`, white).
const CELL: [f32; 4] = [0.6, 1.0, 1.0, 1.0];
const FOCUSED: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// A reward of the kind (its 16-byte record in the rewards file).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reward {
    /// `+0x00`: its name.
    pub name: String,
    /// `+0x04`: its picture (a cheat character's face texture).
    pub file: String,
    /// `+0x08`: its code (the icon's name, its first four characters; a
    /// cheat character's help text).
    pub code: String,
    /// `+0x0C` the cost ÷ 10, `+0x0E` the peak it is sold on.
    pub cost: i16,
    pub peak: i8,
}

impl Reward {
    /// The kind's `+0x11C` (`0x1DFBE0`): the cost × 10 when positive.
    pub fn price(&self) -> i32 {
        let c = i32::from(self.cost);
        if c > 0 { c * 10 } else { c }
    }
}

/// The kind's rewards, from the rewards file's section of its type.
pub fn rewards(names: &RewardNames, kind: u32) -> Vec<Reward> {
    let k = kind as usize;
    let (Some(n), Some(r)) = (names.types.get(k), names.records.get(k)) else { return Vec::new() };
    n.iter()
        .zip(r)
        .map(|(name, (file, code, word))| Reward { name: name.clone(), file: file.clone(), code: code.clone(), cost: *word as u16 as i16, peak: (*word >> 16) as u8 as i8 })
        .collect()
}

/// What the gallery asks of the front end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GalleryOut {
    None,
    /// The buy popup (`fe_gallery_open_buy`, `0x1D0558`).
    Buy(Box<BuyDesc>),
    /// An owned reward viewed (`fe_gallery_view`, `0x1D0440`: a preview, or
    /// for a video the movie player).
    View(usize),
    /// Back: the factory's back state (from a lodge or not).
    Back,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Gallery {
    pub player: u8,
    pub character: u8,
    /// `+0x4C` the kind (3 posters … 8 cheat characters).
    pub kind: u32,
    /// `+0x54` the money.
    pub money: i32,
    /// `+0x8F0`: the peak where buying is possible (1–3 from a lodge, −1
    /// from the main menu).
    pub peak: i32,
    pub list: Vec<Reward>,
    /// Which are owned (`0x1574D8`).
    pub owned: Vec<bool>,
    /// `+0x64` the first row shown; the focused cell's index on the page.
    first: usize,
    focus: usize,
    /// `+0x70`, `+0x74`: the select bar's offset from the first cell.
    bar: [f32; 2],
    /// The icons asked for, by name.
    icons: Vec<String>,
    pub pictures: Vec<Picture>,
}

fn find(s: &Screen, name: &str) -> Option<usize> {
    s.find_name(name)
}

/// The icon file of a kind (`+0xCC`).
fn icon_file(kind: u32) -> Option<&'static str> {
    Some(match kind {
        3 => "data/char/rwrdps2.big|poster_icon.ssh",
        4 => "data/char/rwrdps2.big|tradingcard_icon.ssh",
        5 => "data/char/rwrdps2.big|gallery_icon.ssh",
        6 => "data/char/rwrdps2.big|video_icon.ssh",
        7 => "data/char/rwrdps2.big|toy_icon.ssh",
        _ => return None,
    })
}

impl Gallery {
    /// `fe_gallery_new` (`0x1CEEE8(…, slot, lodge, kind)`): the slot's
    /// character, its money, the buying peak by the character's last place
    /// from a lodge (0x11–0x12 1, 0x13–0x14 2, 0x15 3, else 1), else −1;
    /// the kind's list (`+0xE4`).
    pub fn new(player: u8, character: u8, kind: u32, money: i32, lodge_place: Option<u32>, names: &RewardNames, owned: Vec<bool>) -> Gallery {
        let peak = match lodge_place {
            None => -1,
            Some(0x13 | 0x14) => 2,
            Some(0x15) => 3,
            Some(_) => 1,
        };
        let list = rewards(names, kind);
        Gallery { player, character, kind, money, peak, list, owned, first: 0, focus: 0, bar: [0.0; 2], icons: Vec::new(), pictures: Vec::new() }
    }

    fn count(&self) -> usize {
        self.list.len()
    }

    /// `+0x60`: the rows the list takes.
    fn rows(&self) -> usize {
        self.count().div_ceil(COLUMNS)
    }

    fn is_owned(&self, i: usize) -> bool {
        self.owned.get(i).copied().unwrap_or(false)
    }

    fn cell(r: usize, c: usize) -> String {
        format!("ic_{r}_{c}")
    }

    /// Each object as it is made (`fe_gallery_object`, `0x1CF868`).
    pub fn object_made(&self, ctx: &Ctx, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let is = |n: &str| h == name_hash(n);
        if is("helptext") || is("orange select bar") {
            screen.set_drawn(k, false);
        } else if is("max_rewards") || is("num_rewards") {
            // `+0x68` and `+0x6C`, both 0 while the objects are made.
            screen.set_text_raw(k, "0");
        } else if is("slash") {
            screen.set_text_raw(k, "/");
        } else if is("Poster icon") {
            let tex = match self.kind {
                3 => "poster icon",
                4 => "trading card icon",
                5 => "art icon",
                6 => "video icon",
                7 => "toys icon",
                _ => return,
            };
            if let ui::Data::Icon(i) = &mut screen.elements[k].data {
                i.texture = ctx.lui.texture(tex).copied();
                i.loaded = None;
            }
        } else if is("screentitle") || is("reward name colon") {
            let keys = if is("screentitle") {
                ["kT_OVRCMNPosters", "kT_OVRCMNTradeCard", "kT_OVRCMNArt", "kT_OVRCMNVideos", "kT_OVRCMNToys", "kT_TITLECheatCharacter"]
            } else {
                ["kT_OVRCMNPosterColon", "kT_OVRCMNCardColon", "kT_OVRCMNArtColon", "kT_OVRCMNVideoColon", "kT_OVRCMNToyColon", "kT_OVRCMNCheatCharColon"]
            };
            if let Some(key) = keys.get((self.kind as usize).wrapping_sub(3)) {
                screen.set_text_key(k, name_hash(key));
            }
        } else if is("Page of text") || is("reward name") || is("reward cost") {
            screen.set_text_raw(k, "");
        } else if is("you have amount") {
            screen.set_text_raw(k, &money(self.money));
        } else {
            for r in 0..ROWS {
                for c in 0..COLUMNS {
                    if is(&Self::cell(r, c)) {
                        screen.elements[k].value = (r * COLUMNS + c) as u32;
                        screen.set_drawn(k, false);
                    } else if is(&format!("bg_{r}_{c}")) {
                        screen.set_drawn(k, false);
                    }
                }
            }
        }
    }

    /// The setup's part after the screen (`fe_gallery_setup`, `0x1CF0F8`):
    /// the rewards file is in at once and the list built (`+0xE4`); the
    /// icon file asked for (`fe_gallery_load_icons`), here read as the
    /// icons are needed.
    pub fn setup(&mut self) {}

    /// The start (`fe_gallery_start`, `0x1CF1B0`): the select bar's offset
    /// from the first cell kept, the first row 0, and (the list and the
    /// icons in) the focus on the first cell, the page and the help.
    pub fn start(&mut self, ctx: &Ctx, screen: &mut Screen) {
        if let (Some(c), Some(b)) = (find(screen, &Self::cell(0, 0)), find(screen, "orange select bar")) {
            let (pc, pb) = (screen.world_pos(c), screen.world_pos(b));
            self.bar = [pb[0] - pc[0], pb[1] - pc[1]];
        }
        self.first = 0;
        self.focus = 0;
        self.fill_page(ctx, screen);
        self.help(screen, 0);
    }

    /// The icon of an owned reward (`+0xD4`, the posters' `0x1D11F0`: the
    /// image named by the first four characters of its code, uploaded from
    /// the icon file; the cheat characters' `+0xDC`, `0x1D1AA8`: the face
    /// texture named by its picture).
    fn owned_icon(&mut self, ctx: &Ctx, screen: &mut Screen, k: usize, i: usize) {
        let Some(r) = self.list.get(i).cloned() else { return };
        let Some(file) = icon_file(self.kind) else {
            if let ui::Data::Icon(icon) = &mut screen.elements[k].data {
                icon.texture = ctx.lui.texture(&r.file).copied();
                icon.loaded = None;
            }
            return;
        };
        let name: String = r.code.chars().take(4).collect();
        let n = match self.icons.iter().position(|x| *x == name) {
            Some(n) => n,
            None => {
                self.icons.push(name.clone());
                self.pictures.push(Picture { id: ICON_TEXTURE + (self.icons.len() - 1) as u16, file: file.to_string(), image: Some(name) });
                self.icons.len() - 1
            }
        };
        if let ui::Data::Icon(icon) = &mut screen.elements[k].data {
            icon.texture = None;
            icon.loaded = Some(ICON_TEXTURE + n as u16);
        }
    }

    /// `fe_gallery_fill_row` (`0x1D08D8`): each cell of the row with a
    /// reward shown with its background, its icon (owned), `dollar sign`
    /// (for sale on this lodge's peak) or `questmark`, in the cells'
    /// colour; past the list both hidden.
    fn fill_row(&mut self, ctx: &Ctx, screen: &mut Screen, r: usize) {
        for c in 0..COLUMNS {
            let i = (self.first + r) * COLUMNS + c;
            let (Some(k), bg) = (find(screen, &Self::cell(r, c)), find(screen, &format!("bg_{r}_{c}"))) else { continue };
            let shown = i < self.count();
            screen.set_drawn(k, shown);
            if let Some(b) = bg {
                screen.set_drawn(b, shown);
            }
            if !shown {
                continue;
            }
            if self.is_owned(i) {
                self.owned_icon(ctx, screen, k, i);
            } else {
                let sale = self.peak >= 0 && self.list.get(i).is_some_and(|r| i32::from(r.peak) == self.peak);
                if let ui::Data::Icon(icon) = &mut screen.elements[k].data {
                    icon.texture = ctx.lui.texture(if sale { "dollar sign" } else { "questmark" }).copied();
                    icon.loaded = None;
                }
            }
            screen.set_colour(k, CELL);
        }
    }

    /// `fe_gallery_fill_page` (`0x1D0B48`): the rows, then the arrows, the
    /// select bar, the counts, the page and the focused reward's texts.
    fn fill_page(&mut self, ctx: &Ctx, screen: &mut Screen) {
        for r in 0..ROWS {
            self.fill_row(ctx, screen, r);
        }
        // `fe_gallery_arrows` (`0x1D10F0`).
        if let Some(k) = find(screen, "arrow_up") {
            screen.set_drawn(k, self.first > 0);
        }
        if let Some(k) = find(screen, "arrow_down") {
            screen.set_drawn(k, self.first + ROWS < self.rows());
        }
        self.place_cursor(ctx, screen);
        // `fe_gallery_count_text` (`0x1D0F00`): `max_rewards` the owned
        // count (`+0x6C`, which nothing sets: 0), `num_rewards` the count.
        if let Some(k) = find(screen, "max_rewards") {
            screen.set_text_raw(k, "0");
        }
        if let Some(k) = find(screen, "num_rewards") {
            screen.set_text_raw(k, &self.count().to_string());
        }
        self.page_text(ctx, screen);
        self.item_text(screen);
    }

    /// `fe_gallery_place_cursor` (`0x1D0F78`): the select bar at the focused
    /// cell plus its offset, shown; the focused cell's icon again (owned)
    /// and its colour the focused one.
    fn place_cursor(&mut self, ctx: &Ctx, screen: &mut Screen) {
        let Some(k) = find(screen, &Self::cell(self.focus / COLUMNS, self.focus % COLUMNS)) else { return };
        if let Some(b) = find(screen, "orange select bar") {
            let p = screen.world_pos(k);
            screen.elements[b].pos[0] = p[0] + self.bar[0];
            screen.elements[b].pos[1] = p[1] + self.bar[1];
            screen.set_drawn(b, true);
        }
        let i = self.first * COLUMNS + self.focus;
        if self.is_owned(i) {
            self.owned_icon(ctx, screen, k, i);
        }
        screen.set_colour(k, FOCUSED);
    }

    /// `fe_gallery_page_text` (`0x1D0C10`): `kT_OVRCMNPageOf` with the page
    /// and the pages (by four rows); `R1_ps2` and `L1_ps2` with more than
    /// one page.
    fn page_text(&self, ctx: &Ctx, screen: &mut Screen) {
        let Some(k) = find(screen, "Page of text") else { return };
        let Some(f) = ctx.strings.get(name_hash("kT_OVRCMNPageOf")) else {
            screen.set_text_raw(k, "");
            return;
        };
        let pages = self.rows().div_ceil(ROWS);
        let page = self.first.div_ceil(ROWS) + 1;
        screen.set_text_raw(k, &printf(f, &[page.to_string(), pages.to_string()]));
        for n in ["R1_ps2", "L1_ps2"] {
            if let Some(b) = find(screen, n) {
                screen.set_drawn(b, pages > 1);
            }
        }
    }

    /// `fe_gallery_item_text` (`0x1D0D78`): `reward name` the focused
    /// reward's name, `reward cost` its price when above 0 and not owned.
    fn item_text(&self, screen: &mut Screen) {
        let i = self.first * COLUMNS + self.focus;
        let r = self.list.get(i);
        if let Some(k) = find(screen, "reward name") {
            screen.set_text_raw(k, r.map_or("", |r| r.name.as_str()));
        }
        if let Some(k) = find(screen, "reward cost") {
            let cost = r.map_or(0, Reward::price);
            let text = if cost < 1 || self.is_owned(i) { String::new() } else { money(cost) };
            screen.set_text_raw(k, &text);
        }
    }

    /// `fe_gallery_help` (`0x1D0690`): the help line for reward `i`.
    fn help(&self, screen: &mut Screen, i: usize) {
        let Some(k) = find(screen, "helptext") else { return };
        screen.set_drawn(k, false);
        let Some(r) = self.list.get(i) else { return };
        let peak = i32::from(r.peak);
        screen.set_drawn(k, true);
        let peak_key = |p: i32| match p {
            1 => "kT_129HELPBuyInPeak1",
            2 => "kT_129HELPBuyInPeak2",
            _ => "kT_129HELPBuyInPeak3",
        };
        let key: String = if self.kind == 8 {
            if self.is_owned(i) {
                "kT_129HELPSelectCheatChar".into()
            } else if peak < 0 {
                r.code.clone()
            } else if self.peak < 0 {
                "kT_129HELPBuyInCTM".into()
            } else if peak != self.peak {
                peak_key(peak).into()
            } else if self.money < r.price() {
                "kT_129HELPSaveCashItem".into()
            } else {
                "kT_129HELPBuyItem".into()
            }
        } else if self.is_owned(i) {
            "kT_129HELPViewItem".into()
        } else if self.peak < 0 {
            "kT_129HELPBuyInCTM".into()
        } else if peak != self.peak {
            peak_key(peak).into()
        } else if self.money < r.price() {
            "kT_129HELPSaveCashItem".into()
        } else {
            "kT_129HELPBuyItem".into()
        };
        screen.set_text_key(k, name_hash(&key));
    }

    /// `fe_gallery_input` (`0x1CF2B8`): Triangle leaves (sound 3, the cells
    /// hidden, `TransitionOut`); Cross on the focused reward views an owned
    /// one (not a cheat character) or buys one for sale here within the
    /// money; the directions move the focus round the page (Left and Right
    /// wrapping in the row, Up wrapping in the four rows, Down back to the
    /// top past the rows or the list), L1 and R1 page by four rows. The
    /// index held to the list's last;
    /// a change fills the page and the help (sound 2 for up and down, 1
    /// otherwise), none the refusal (4). Some(sound) when taken.
    pub fn input(&mut self, ctx: &Ctx, screen: &mut Screen, input: &ui::Input) -> (Option<u32>, GalleryOut) {
        if input.previous {
            for r in 0..ROWS {
                for c in 0..COLUMNS {
                    if let Some(k) = find(screen, &Self::cell(r, c)) {
                        screen.set_drawn(k, false);
                    }
                }
            }
            if let Some(f) = screen.labelled("TransitionOut") {
                screen.play(f, true);
            }
            return (Some(3), GalleryOut::Back);
        }
        let (mut r, mut c) = (self.focus / COLUMNS, self.focus % COLUMNS);
        let mut first = self.first;
        if input.next {
            let i = first * COLUMNS + self.focus;
            if self.count() == 0 {
                return (Some(4), GalleryOut::None);
            }
            if self.is_owned(i) {
                if self.kind != 8 {
                    return (Some(6), GalleryOut::View(i));
                }
                return (Some(4), GalleryOut::None);
            }
            if self.peak < 0 {
                return (Some(4), GalleryOut::None);
            }
            let Some(rw) = self.list.get(i) else { return (Some(4), GalleryOut::None) };
            if i32::from(rw.peak) == self.peak && rw.price() <= self.money {
                let kinds = ["kT_OVRCMNPosterColon", "kT_OVRCMNCardColon", "kT_OVRCMNArtColon", "kT_OVRCMNVideoColon", "kT_OVRCMNToyColon", "kT_OVRCMNCheatCharColon"];
                let kind = kinds.get((self.kind as usize).wrapping_sub(3)).map_or(Text::Raw(String::new()), |k| Text::Key(k));
                // `buydesc_set_reward` (`0x1CAA60`): no credits (−1).
                let desc = BuyDesc { cost: rw.price(), money: self.money, credits: -1, name: Text::Raw(rw.name.clone()), kind, question: Text::Key("kT_OVRCMNBuyItem") };
                return (Some(6), GalleryOut::Buy(Box::new(desc)));
            }
            return (Some(4), GalleryOut::None);
        }
        let [up, down, left, right] = input.dirs;
        let changed = if left {
            c = if c == 0 { COLUMNS - 1 } else { c - 1 };
            true
        } else if right {
            c += 1;
            // Past the row, or past the list: back to the first cell.
            if c >= COLUMNS || self.count() <= (first + r) * COLUMNS + c {
                c = 0;
            }
            true
        } else if up {
            r = if r == 0 { ROWS - 1 } else { r - 1 };
            true
        } else if down {
            r += 1;
            if r < ROWS {
                if self.rows() < first + r {
                    r = 0;
                }
            } else {
                r = 0;
            }
            true
        } else if input.l1 {
            // L1 (`+0xDC`) a page back (`+0x58`, four rows), from the first
            // page to the last.
            first = match first.checked_sub(ROWS) {
                Some(f) => f,
                // (rows − 1) / 4 × 4, a signed division (0 with no rows).
                None => self.rows().saturating_sub(1) / ROWS * ROWS,
            };
            true
        } else if input.r1 {
            // R1 (`+0xCC`) a page on, past the rows back to the first.
            first += ROWS;
            if first >= self.rows() {
                first = 0;
            }
            true
        } else {
            false
        };
        if !changed {
            return (None, GalleryOut::None);
        }
        let mut i = r * COLUMNS + c + first * COLUMNS;
        if self.count() <= i {
            i = self.count().saturating_sub(1);
        }
        let v = i.saturating_sub(first * COLUMNS);
        if v != self.focus || first != self.first {
            self.first = first;
            self.focus = v;
            self.fill_page(ctx, screen);
            self.help(screen, i);
            return (Some(if up || down { 2 } else { 1 }), GalleryOut::None);
        }
        (Some(4), GalleryOut::None)
    }

    /// The buy popup's Yes (`fe_gallery_child_news` `0x1CFD60` →
    /// `fe_gallery_buy` `0x1D0368`): the focused reward granted and paid
    /// (`reward_grant_kind(…, 1)`), the money read again, the reward's
    /// texts, the help, the money and the select bar again (which puts the
    /// icon on the focused cell). The index bought.
    pub fn bought(&mut self, ctx: &Ctx, screen: &mut Screen) -> usize {
        let i = self.first * COLUMNS + self.focus;
        if let Some(r) = self.list.get(i) {
            self.money -= r.price();
        }
        if let Some(o) = self.owned.get_mut(i) {
            *o = true;
        }
        self.item_text(screen);
        self.help(screen, i);
        if let Some(k) = find(screen, "you have amount") {
            screen.set_text_raw(k, &money(self.money));
        }
        self.place_cursor(ctx, screen);
        i
    }
}

/// The id an owned reward's picture is uploaded under (the graphics
/// manager's `+0x174`, the preview's `+0x70`).
pub const PREVIEW_TEXTURE: u16 = 0x120;

/// The shapes and bitmaps a picture is framed in, by its shape (0 square,
/// 1 wider than tall, 2 taller than wide).
const SHAPES: [&str; 3] = ["Square shape", "Horizontal shape", "Vertical shape"];
const BITMAPS: [&str; 3] = ["Square bitmap", "Horizontal bitmap", "Vertical bitmap"];

/// The reward viewer (`cFEStateRewardPoster`'s class, 0x78 bytes,
/// `fe_preview_new` `0x1D1AE8`, id 0x30, vtable `0x469638`; read again
/// 2026-10-11): an owned poster, card, art or toy (kinds 3, 4, 5, 7) shown
/// over the gallery as a child (`fe_gallery_view`, `0x1D0440`; the videos,
/// 6, go to the movie player).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Preview {
    /// `+0x68` the kind, `+0x60` the reward.
    pub kind: u32,
    pub reward: Reward,
    /// `+0x6C`: the picture asked for and not yet in.
    pub asked: bool,
    /// `+0x74`: the shape, once the picture is in (−1 before).
    pub shape: Option<usize>,
    /// The picture asked of the outfit cache (`0x19DA48(cache, the slot's
    /// character, file, 9, 1, 0)`), for the caller to upload.
    pub pictures: Vec<Picture>,
}

impl Preview {
    /// `fe_preview_new` and `fe_preview_set_item` (`0x1D2120`): the kind
    /// and reward kept; for kinds 3, 4, 5 and 7 the picture (its `+0x04`)
    /// asked for (`0x1D2198`).
    pub fn new(kind: u32, reward: Reward) -> Preview {
        let mut p = Preview { kind, reward, asked: false, shape: None, pictures: Vec::new() };
        if matches!(kind, 3 | 4 | 5 | 7) {
            p.pictures.push(Picture { id: PREVIEW_TEXTURE, file: p.reward.file.clone(), image: None });
            p.asked = true;
        }
        p
    }

    /// `fe_preview_object` (`0x1D1CE0`, as `130rewardposter`'s objects are
    /// made): `Poster icon` the kind's texture (`poster icon`, `trading
    /// card icon`, `art icon`, `toys icon`); `screentitle` the kind's key
    /// (`kT_OVRCMNPosters`, `…TradeCard`, `…Art`, `…Video`, `…Toys`);
    /// `reward name` the reward's name for posters, art and toys, hidden for
    /// cards; the three shapes and bitmaps kept and hidden. Then, with a
    /// shape known, its bitmap given the picture and its shape shown.
    pub fn object_made(&self, ctx: &Ctx, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let is = |n: &str| h == name_hash(n);
        if is("Poster icon") {
            let icon = match self.kind {
                3 => Some("poster icon"),
                4 => Some("trading card icon"),
                5 => Some("art icon"),
                7 => Some("toys icon"),
                _ => None,
            };
            if let (Some(name), ui::Data::Icon(i)) = (icon, &mut screen.elements[k].data) {
                i.texture = ctx.lui.texture(name).copied();
                i.loaded = None;
            }
        } else if is("screentitle") {
            let key = match self.kind {
                3 => Some("kT_OVRCMNPosters"),
                4 => Some("kT_OVRCMNTradeCard"),
                5 => Some("kT_OVRCMNArt"),
                6 => Some("kT_OVRCMNVideo"),
                7 => Some("kT_OVRCMNToys"),
                _ => None,
            };
            if let Some(key) = key {
                screen.set_text_key(k, name_hash(key));
            }
        } else if is("reward name") {
            match self.kind {
                3 | 5 | 7 => screen.set_text_raw(k, &self.reward.name),
                4 => screen.set_drawn(k, false),
                _ => {}
            }
        } else if SHAPES.iter().chain(BITMAPS.iter()).any(|n| is(n)) {
            screen.set_drawn(k, false);
        }
        self.show(screen);
    }

    /// The picture in its frame: the shape's bitmap given the picture (its
    /// `+0x78`, `+0x7C` 0) and the shape shown.
    fn show(&self, screen: &mut Screen) {
        let Some(s) = self.shape else { return };
        let (Some(b), Some(f)) = (screen.find_name(BITMAPS[s]), screen.find_name(SHAPES[s])) else { return };
        if let ui::Data::Icon(i) = &mut screen.elements[b].data {
            i.texture = None;
            i.loaded = Some(PREVIEW_TEXTURE);
        }
        screen.set_drawn(f, true);
    }

    /// `fe_preview_update` (`0x1D1FF8`) before the input: while asked,
    /// `fe_preview_poll_picture` (`0x1D21E0`): once the picture is in (its
    /// size, `size`), the shape by it (wider than tall 1, taller 2, else
    /// 0), the picture uploaded, the cache's file let go, and framed.
    pub fn update(&mut self, screen: &mut Screen, size: Option<(u32, u32)>) {
        if !self.asked {
            return;
        }
        let Some((w, h)) = size else { return };
        self.shape = Some(if h < w {
            1
        } else if w < h {
            2
        } else {
            0
        });
        self.asked = false;
        self.show(screen);
    }

    /// `fe_preview_input` (`0x1D2038`): Triangle plays sound 3, hides the
    /// bitmaps, plays `TransitionOut` alongside and closes it; true when
    /// taken.
    pub fn input(&self, screen: &mut Screen, input: &ui::Input) -> bool {
        if !input.previous {
            return false;
        }
        for name in BITMAPS {
            if let Some(k) = screen.find_name(name) {
                screen.set_drawn(k, false);
            }
        }
        if let Some(f) = screen.labelled("TransitionOut") {
            screen.play(f, true);
        }
        true
    }

    /// The menu's question (`0x1D1FC0`): back, 8 and 9 the thread; else
    /// both.
    pub fn answer(n: u32) -> u32 {
        if n == 6 || (8..10).contains(&n) { 0x100 } else { 0x101 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A poster's viewer: its frame chosen by the picture's shape once it is
    /// in, the name shown, the bitmap given the picture.
    #[test]
    fn retail_preview_frames_the_picture() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = ui::Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let reward = Reward { name: "Poster".into(), file: "data/char/rwrdps2.big|poster01.ssh".into(), ..Reward::default() };
        let mut p = Preview::new(3, reward);
        assert_eq!(p.pictures.len(), 1);
        let mut screen = Screen::new(&ctx, &ctx.lui.screen("130rewardposter").unwrap());
        for k in 1..screen.elements.len() {
            p.object_made(&ctx, &mut screen, k);
        }
        let shape = screen.find_name("Vertical shape").unwrap();
        assert!(!screen.elements[shape].is(ui::flag::VISIBLE));
        p.update(&mut screen, None);
        assert!(p.asked);
        p.update(&mut screen, Some((256, 512)));
        assert_eq!(p.shape, Some(2));
        assert!(screen.elements[shape].is(ui::flag::VISIBLE));
        let b = screen.find_name("Vertical bitmap").unwrap();
        assert!(matches!(&screen.elements[b].data, ui::Data::Icon(i) if i.loaded == Some(PREVIEW_TEXTURE)));
    }
}
