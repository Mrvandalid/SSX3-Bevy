//! The session overlay (32, `38session`, vtable `0x472F60`; read
//! 2026-10-11, `docs/code/ui.md` *The session overlay*): free ride's pause
//! menu's Session. A map of the event's run (its picture `|ses_<code>` from
//! `MAPGFX.BIG` through the front end's async loader) with a marker where
//! the player is and one per session point; the list of points, Top of Run
//! to Bottom of Run; a point chosen asks to be confirmed, and Yes puts the
//! player there: the Mission interface's `+0x10` the point, the music on to
//! its next song (`music_next_song`), every overlay closed and state 15
//! (`gamestate_teleport_enter`), which puts the player at the kind-2 path
//! start of that id.
//!
//! The overlay's own fields: `+0xBC` the popup up, `+0xC0` the points'
//! count, `+0xC4` the async slot, `+0xC8` the picture in, `+0xCC` its fade,
//! `+0xD0` `MapPic`, `+0xD4` the screen, `+0xD8` the point chosen, `+0xDC`
//! closing, `+0xE0` the player's marker, `+0xE4`… the points' markers,
//! `+0x104`… their highlights, `+0x124`… the highlights' places (12 bytes
//! each), `+0x1CC` the highlights' size, `+0x1D0` its step.

use crate::fe_async::AsyncTextures;
use crate::ui::{self, Ctx, Screen, flag};
use ssx3_formats::lui::name_hash;

/// The session areas' table (`0x440370`, 22 records of 0x2C bytes up to
/// `0x440737`; `0x154668`, `0x1546A0`, `0x1546E8`, `0x1547D0` on the
/// Mission interface, interface 10).
const AREAS: u32 = 0x440370;
const AREA_SIZE: u32 = 0x2C;
const AREA_COUNT: u32 = 22;

/// The highlight's size swings between these (`0x2093B8`'s 18 and 21.5),
/// by the step (`0x49D568`, gp−0x5500 and gp−0x54FC: ±0.16), from 1 at the
/// set-up.
const PULSE_LOW: f32 = 18.0;
const PULSE_HIGH: f32 = 21.5;
const PULSE_STEP: f32 = 0.16;
/// The picture's fade a tick (gp−0x5504).
const FADE_STEP: f32 = 0.1;
/// What a session costs on the popup (`0x208FD0`: "$%d" of 500; nothing
/// in the overlay takes it from the player).
const COST: i32 = 500;
/// `pathman_nearest_open_start`'s first best distance (gp−0x4A44).
const FAR: f32 = 10_000_000.0;

/// The items' colours (`0x4C8538` focused, `0x4C8558` not; set by the
/// module's static constructor `0x212830`): A, R, G, B.
const FOCUSED: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const PLAIN: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

/// A record of the areas' table: the event it belongs to (`+0x00`), its
/// picture's name (`+0x04`, `ses_<code>`), its session points (`+0x18`)
/// and the map's corners in the world's x and y (`+0x1C`–`+0x28`: x and y
/// at one, x and y at the other).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Area {
    pub event: i32,
    pub picture: String,
    pub count: i32,
    pub corners: [f32; 4],
}

/// The table from the executable.
pub fn areas(exe: &ssx3_formats::elf::Image) -> Vec<Area> {
    (0..AREA_COUNT)
        .filter_map(|i| {
            let r = exe.fixed(AREAS + i * AREA_SIZE, AREA_SIZE as usize)?;
            let word = |o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]);
            let name = &r[4..0x18];
            let picture = String::from_utf8_lossy(name.split(|&c| c == 0).next().unwrap_or(&[])).into_owned();
            Some(Area { event: word(0) as i32, picture, count: word(0x18) as i32, corners: [0x1C, 0x20, 0x24, 0x28].map(|o| f32::from_bits(word(o))) })
        })
        .collect()
}

/// What the overlay reads of the world: the path manager's start records
/// of kind 2 (id and place, in the file's order; `pathman_find_start` falls
/// back to the table's first record, `first`), and where the player is
/// (the GameModule's view's target, `+0x0C` `+0x28` `+0x6C0` vtable
/// `+0x2C`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct World {
    pub starts: Vec<(u32, [f32; 3])>,
    pub first: Option<[f32; 3]>,
    pub player: [f32; 3],
    /// The player's character's money (`econ_money`, interface 11).
    pub money: i32,
}

impl World {
    /// `pathman_find_start(…, 2, id)` (`0x26B308`): that record's place,
    /// else the first record's.
    fn start(&self, id: u32) -> Option<[f32; 3]> {
        self.starts.iter().find(|s| s.0 == id).map(|s| s.1).or(self.first)
    }

    /// `pathman_nearest_open_start` (`0x26B3A8`): of the kind-2 records
    /// with an id from 1 up to the event's count (`0x1546A0`), the nearest
    /// to `p` (in 3D) under 10,000,000; its id, or −1.
    fn nearest_open(&self, p: [f32; 3], count: i32) -> i32 {
        let mut best = (FAR, -1);
        for &(id, q) in &self.starts {
            if id == 0 || id as i32 > count {
                continue;
            }
            let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
            let d = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if d < best.0 {
                best = (d, id as i32);
            }
        }
        best.1
    }
}

/// What an event of the overlay asks of the stack and the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    None,
    /// Back with no popup: the overlay closed at once (`uistack_close_top`
    /// with its phase 7), the pause menu set up again under it.
    Close,
    /// Yes on the popup: the session point chosen.
    Go(u32),
}

/// The overlay's state.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Session {
    popup: bool,
    chosen: u32,
    closing: bool,
    loaded: bool,
    alpha: f32,
    size: f32,
    step: f32,
    slot: Option<usize>,
    count: i32,
    picture: String,
    corners: [f32; 4],
    map_pic: Option<usize>,
    player: Option<usize>,
    dots: [Option<usize>; 8],
    highlights: [Option<usize>; 8],
    bases: [[f32; 3]; 8],
    /// `+0x9C`…: each item a point (set by the transition in, read by
    /// nothing found).
    open: [bool; 8],
    /// Activations asked (element, on), which need the state's owner.
    pub acts: Vec<(usize, bool)>,
    /// The front end's async loader (the overlays', lent while the
    /// overlay works).
    pub textures: AsyncTextures,
}

/// A marker's place on the map: the world's (x, y) across the area's
/// corners as fractions (their magnitude) of 356 × 266 from (252, 97),
/// truncated, less 5 (`0x2096F0`, `0x2099B8`).
fn map_place(corners: [f32; 4], x: f32, y: f32) -> [f32; 2] {
    let fx = ((x - corners[0]) / (corners[2] - corners[0])).abs();
    let fy = ((y - corners[1]) / (corners[3] - corners[1])).abs();
    [((fx * 356.0) as i32 + 0xFC) as f32 - 5.0, ((fy * 266.0) as i32 + 0x61) as f32 - 5.0]
}

impl Session {
    /// The set-up (`0x2086F0`) after the screen is loaded with its thread
    /// 0 and the HUD hidden: an async slot (`fe_async_free_slot`), the
    /// popup down, the highlights' size 1 and step 0.16, `MapPic` hidden,
    /// the markers cleared; the picture asked (`0x208F58`), the popup's
    /// look (`0x208FD0`), the player's marker (`0x2096F0`) and the points'
    /// (`0x2099B8`).
    pub fn setup(ctx: &Ctx, screen: &mut Screen, area: Option<&Area>, world: &World, textures: AsyncTextures) -> Session {
        let slot = textures.free_slot();
        let mut s = Session { size: 1.0, step: PULSE_STEP, slot, textures, ..Session::default() };
        s.map_pic = screen.find_name("MapPic");
        if let Some(k) = s.map_pic {
            screen.elements[k].set(flag::VISIBLE, false);
        }
        if let Some(a) = area {
            s.count = a.count;
            s.picture = format!("|{}", a.picture);
            s.corners = a.corners;
        }
        s.ask_picture();
        s.refresh_popup(ctx, screen, world);
        s.add_player(ctx, screen, world);
        s.add_points(ctx, screen, world);
        s
    }

    /// `0x208F58`: the slot's old file given back and the area's picture
    /// asked (`0x1A3830`: "|" + the name + ".ssh", asynchronously; nothing
    /// for an event without an area); not in yet.
    fn ask_picture(&mut self) {
        if let Some(slot) = self.slot {
            self.textures.release(slot);
            if !self.picture.is_empty() {
                self.textures.request(slot, &self.picture, true);
            }
        }
        self.loaded = false;
    }

    /// `0x208FD0`: without the popup `ConfirmPopup` hidden, the points'
    /// menu active and `ConfirmMenu` not; with it `ConfirmPopup` shown,
    /// `ConfirmMenu` on its first item, `Popup1` shown and `Popup2` hidden,
    /// the points' menu inactive, `ConfirmMenu` active and drawn; the title
    /// "%s: %d" of `kT_MAPSessionPt` and the item's number, the money, the
    /// cost, the extra line, and the answers' look (`ConfirmMenu_No_x`
    /// hidden, Yes labelled, No drawn and not passed over, shown). (The
    /// retail `38session` has none of the title, money and cost texts, and
    /// no `Popup2`.)
    fn refresh_popup(&mut self, ctx: &Ctx, screen: &mut Screen, world: &World) {
        let points = screen.find_name("SessionViewPoints");
        let confirm = screen.find_name("ConfirmMenu");
        let shown = |screen: &mut Screen, name: &str, on: bool| {
            if let Some(k) = screen.find_name(name) {
                screen.elements[k].set(flag::VISIBLE, on);
            }
        };
        if !self.popup {
            shown(screen, "ConfirmPopup", false);
            if let Some(k) = points {
                self.acts.push((k, true));
            }
            if let Some(k) = confirm {
                self.acts.push((k, false));
            }
            return;
        }
        shown(screen, "ConfirmPopup", true);
        if let Some(k) = confirm {
            screen.menu_select(ctx, &mut Quiet, k, 0);
        }
        shown(screen, "Popup1", true);
        shown(screen, "Popup2", false);
        let mut index = 0;
        if let Some(k) = points {
            self.acts.push((k, false));
            if let ui::Data::Menu(m) = &screen.elements[k].data {
                index = u32::from(m.selected);
            }
        }
        if let Some(k) = confirm {
            self.acts.push((k, true));
            screen.elements[k].set(flag::VISIBLE, true);
        }
        if let (Some(f), Some(k)) = (ctx.strings.get(name_hash("kT_MAPSessionPt")), screen.find_name("PopupTitle")) {
            screen.set_text_raw(k, &format!("{f}: {}", index + 1));
        }
        if let Some(k) = screen.find_name("P1_CashAvailable") {
            screen.set_text_raw(k, &format!("${}", world.money));
        }
        if let Some(k) = screen.find_name("P1_SessionCost") {
            screen.set_text_raw(k, &format!("${COST}"));
        }
        if let Some(k) = screen.find_name("P1_ExtraText") {
            screen.set_text_key(k, name_hash("kT_OVRCMNSessArea"));
        }
        shown(screen, "ConfirmMenu_No_x", false);
        if let Some(k) = screen.find_name("ConfirmMenu_Yes") {
            screen.set_text_key(k, name_hash("kT_CMNYes"));
        }
        if let Some(k) = screen.find_name("ConfirmMenu_No") {
            screen.elements[k].set(flag::VISIBLE, true);
            screen.elements[k].set(flag::SKIP, false);
        }
        shown(screen, "ConfirmMenu_No", true);
    }

    /// `0x2096F0`: the player's marker (`location`, 17 × 17, layer field
    /// 0xD) at its place on the map, at `MapPic`'s depth, hidden.
    fn add_player(&mut self, ctx: &Ctx, screen: &mut Screen, world: &World) {
        let z = self.map_pic.map_or(0.0, |k| screen.elements[k].pos[2]);
        let [x, y] = map_place(self.corners, world.player[0], world.player[1]);
        self.player = Some(screen.add_icon(ctx, "location", [x, y, z], [17.0, 17.0], 0xD));
    }

    /// `0x2099B8`: for each point (ids 1 to the count) with kind-2 starts
    /// in the world (`0x26B2C0`), its marker (`dot_visited`, 18 × 18, layer
    /// field 0xB) and its highlight (`indicator`, 18 × 18, layer field
    /// 0xC, its place kept), at the start's place on the map, hidden.
    fn add_points(&mut self, ctx: &Ctx, screen: &mut Screen, world: &World) {
        let z = self.map_pic.map_or(0.0, |k| screen.elements[k].pos[2]);
        for i in 0..self.count.clamp(0, 8) as usize {
            if world.starts.is_empty() {
                continue;
            }
            let Some(p) = world.start(i as u32 + 1) else { continue };
            let [x, y] = map_place(self.corners, p[0], p[1]);
            self.dots[i] = Some(screen.add_icon(ctx, "dot_visited", [x, y, z], [18.0, 18.0], 0xB));
            self.bases[i] = [x, y, z];
            self.highlights[i] = Some(screen.add_icon(ctx, "indicator", [x, y, z], [18.0, 18.0], 0xC));
        }
    }

    /// The transition in (`0x208838`), only when entering again (its
    /// argument): `SessionPoint0`–`7` the points (`kT_CMNTopOfRun` the
    /// first, `kT_CMNBottomOfRun` the last unless there are two, else "%s
    /// %d" of `kT_MAPSessionPt` and the number; the number in `+0x18`), the
    /// rest hidden and passed over; the points' menu on the nearest open
    /// start to the player (its id − 1, 0 for none); the highlight
    /// (`0x209EC0`); Yes 0 and No 1, both plain. Never says done.
    pub fn transition_in(&mut self, ctx: &Ctx, screen: &mut Screen, again: bool, world: &World) -> bool {
        if !again {
            return false;
        }
        let point = ctx.strings.get(name_hash("kT_MAPSessionPt"));
        for i in 0..8usize {
            let Some(k) = screen.find_name(&format!("SessionPoint{i}")) else { continue };
            if (i as i32) < self.count {
                self.open[i] = true;
                let Some(f) = point else { continue };
                let n = i as i32 + 1;
                if i == 0 {
                    screen.set_text_key(k, name_hash("kT_CMNTopOfRun"));
                } else if i as i32 == self.count - 1 && self.count != 2 {
                    screen.set_text_key(k, name_hash("kT_CMNBottomOfRun"));
                } else {
                    screen.set_text_raw(k, &format!("{f} {n}"));
                }
                screen.elements[k].value = n as u32;
            } else {
                self.open[i] = false;
                screen.elements[k].set(flag::VISIBLE, false);
                screen.elements[k].set(flag::SKIP, true);
            }
        }
        if let Some(m) = screen.find_name("SessionViewPoints") {
            let id = world.nearest_open(world.player, self.count);
            let i = if id == 0 { 0 } else { (id - 1) as u8 };
            screen.menu_select(ctx, &mut Quiet, m, i);
        }
        self.highlight(screen);
        for (name, value) in [("ConfirmMenu_Yes", 0), ("ConfirmMenu_No", 1)] {
            if let Some(k) = screen.find_name(name) {
                screen.elements[k].value = value;
                screen.elements[k].argb = PLAIN;
            }
        }
        false
    }

    /// The start (`0x208B48`) after the base's: `ConfirmMenu` inactive and
    /// hidden.
    pub fn start(&mut self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("ConfirmMenu") {
            self.acts.push((k, false));
            screen.elements[k].set(flag::VISIBLE, false);
        }
    }

    /// `0x209EC0` (after input with Up or Down, `0x209348`, and the
    /// transition in): the player's marker shown; the point focused in the
    /// points' menu (its `+0xA0`'s `+0x18`, 1 with none) its highlight
    /// shown and marker hidden, the others the reverse.
    pub fn highlight(&mut self, screen: &mut Screen) {
        if let Some(k) = self.player {
            screen.elements[k].set(flag::VISIBLE, true);
        }
        let mut focused = 1;
        if let Some(m) = screen.find_name("SessionViewPoints")
            && let ui::Data::Menu(menu) = &screen.elements[m].data
            && let Some(f) = menu.focus
        {
            focused = screen.elements[f].value as i32;
        }
        for i in 0..self.count.clamp(0, 8) as usize {
            let on = i as i32 == focused - 1;
            if let Some(k) = self.dots[i] {
                screen.elements[k].set(flag::VISIBLE, !on);
            }
            if let Some(k) = self.highlights[i] {
                screen.elements[k].set(flag::VISIBLE, on);
            }
        }
    }

    /// The update (`0x2093B8`, after `ov_update`; nothing once closing):
    /// the picture faded in by 0.1 a tick once in (else its fade 0 and it
    /// hidden), taken from the slot when the loader has it; the
    /// highlights' size swung between 18 and 21.5, each highlight kept
    /// centred on its place.
    pub fn update(&mut self, screen: &mut Screen) {
        if self.closing {
            return;
        }
        if let Some(k) = self.map_pic {
            if self.loaded {
                if self.alpha < 1.0 {
                    self.alpha += FADE_STEP;
                }
                screen.elements[k].argb[0] = self.alpha;
                screen.elements[k].set(flag::VISIBLE, true);
            } else {
                self.alpha = 0.0;
                screen.elements[k].set(flag::VISIBLE, false);
            }
        }
        if let Some(slot) = self.slot
            && self.textures.state(slot) == 3
            && !self.loaded
            && let Some(k) = self.map_pic
            && let ui::Data::Icon(icon) = &mut screen.elements[k].data
        {
            icon.texture = None;
            icon.loaded = self.textures.texture(slot);
            self.loaded = true;
            self.alpha = 0.0;
        }
        if 0.0 < self.step {
            if PULSE_HIGH < self.size {
                self.step = -PULSE_STEP;
            }
        } else if self.size < PULSE_LOW {
            self.step = PULSE_STEP;
        }
        self.size += self.step;
        for i in 0..8 {
            if let Some(k) = self.highlights[i] {
                let d = (self.size - PULSE_LOW) * 0.5;
                let b = self.bases[i];
                screen.elements[k].pos = [b[0] - d, b[1] - d, b[2]];
                screen.elements[k].size = [self.size, self.size];
            }
        }
    }

    /// The element events (`0x208C70`): with the popup up, focus colours
    /// the answer (`0x209630`) and shows its button marks (`_x`, `_a`,
    /// `_na`: Yes's or No's), focus lost uncolours it (`0x209690`).
    /// Chosen: without the popup it opens for the point (its `+0x18` kept
    /// as `+0xD8`), No plain; with it Yes goes there, No closes it. Back
    /// closes the popup, else the overlay.
    pub fn event(&mut self, ctx: &Ctx, screen: &mut Screen, world: &World, element: usize, event: u32) -> Outcome {
        let value = screen.elements[element].value;
        match event {
            1 if self.popup => {
                screen.elements[element].argb = FOCUSED;
                let (on, off) = if value == 0 { ("Yes", "No") } else { ("No", "Yes") };
                for mark in ["x", "a", "na"] {
                    for (who, shown) in [(on, true), (off, false)] {
                        if let Some(k) = screen.find_name(&format!("ConfirmMenu_{who}_{mark}")) {
                            screen.elements[k].set(flag::VISIBLE, shown);
                        }
                    }
                }
            }
            2 if self.popup => screen.elements[element].argb = PLAIN,
            5 if !self.popup => {
                self.popup = true;
                self.chosen = value;
                self.refresh_popup(ctx, screen, world);
                if let Some(k) = screen.find_name("ConfirmMenu_No") {
                    screen.elements[k].argb = PLAIN;
                }
            }
            5 if value == 0 => {
                self.close(screen);
                return Outcome::Go(self.chosen);
            }
            5 => {
                self.popup = false;
                self.refresh_popup(ctx, screen, world);
            }
            6 if self.popup => {
                self.popup = false;
                self.refresh_popup(ctx, screen, world);
            }
            6 => {
                self.close(screen);
                return Outcome::Close;
            }
            _ => {}
        }
        Outcome::None
    }

    /// `0x20A0D0` (the markers taken away) and `0x208C00` (closing: no
    /// more updates, the picture out, `MapPic` hidden).
    fn close(&mut self, screen: &mut Screen) {
        for k in [self.player].into_iter().chain(self.dots).chain(self.highlights).flatten() {
            screen.elements[k].set(flag::VISIBLE, false);
        }
        self.player = None;
        self.dots = [None; 8];
        self.highlights = [None; 8];
        self.closing = true;
        self.loaded = false;
        if let Some(k) = self.map_pic {
            screen.elements[k].set(flag::VISIBLE, false);
        }
    }

    /// The exit (`0x208BC0`): the slot given back, the markers taken away.
    pub fn exit(&mut self) {
        if let Some(slot) = self.slot {
            self.textures.release(slot);
        }
    }
}

/// The answers (`0x208F40`): the moves (8, 9) neither the thread nor the
/// sound, else both.
pub fn answers(n: u32) -> u32 {
    if matches!(n, 8 | 9) { 0 } else { 0x101 }
}

/// An owner that hears nothing (a menu set before it is active).
struct Quiet;

impl ui::Owner for Quiet {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_lie_across_the_corners() {
        let c = [100.0, -50.0, -100.0, 50.0];
        assert_eq!(map_place(c, 100.0, -50.0), [247.0, 92.0]);
        assert_eq!(map_place(c, -100.0, 50.0), [603.0, 358.0]);
        assert_eq!(map_place(c, 0.0, 0.0), [425.0, 225.0]);
    }

    #[test]
    fn the_nearest_open_start() {
        let w = World { starts: vec![(0, [0.0; 3]), (1, [100.0, 0.0, 0.0]), (2, [10.0, 0.0, 0.0]), (3, [1.0, 0.0, 0.0])], first: None, player: [0.0; 3], money: 0 };
        assert_eq!(w.nearest_open([0.0; 3], 2), 2);
        assert_eq!(w.nearest_open([0.0; 3], 3), 3);
        assert_eq!(w.nearest_open([0.0; 3], 0), -1);
    }
}
