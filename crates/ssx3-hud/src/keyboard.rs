//! The on-screen keyboard (`cKeyboardPopup`, `Fullkeyboard`, vtable
//! `0x46BB08`; `docs/code/frontend-online.md`, *The on-screen keyboard*,
//! read again 2026-10-11): an 84-cell grid of keys, 14 × 6, two layers of
//! labels, a text with a cursor and a window onto it. The rider details
//! open it for the nickname ([`Keyboard::nickname`]).
//!
//! Not ported: a USB keyboard (gp+0x318: taken as absent, so caps lock
//! starts on), the online help popup, the quick messages
//! (F1–F10, which the nickname disables), the password mask (`+0x70`) and
//! the static text (`+0x424`…, empty here).

use crate::ui::{Ctx, Screen};
use ssx3_formats::lui::name_hash;

/// `0x440F90`: the keys as the caps layer labels them (`@` a named key, `*`
/// a cell covered by a wide neighbour).
pub const UPPER: &[u8; 84] = b"@***@@@@@@@@@@~1234567890-=@@QWERTYUIOP[]\\@ASDFGHJKL;'*@@ZXCVBNM,./**@@**** @**@***@";
/// `0x440FE8`: the other layer.
pub const LOWER: &[u8; 84] = b"@***@@@@@@@@@@~!@#$%^&*()_+@@qwertyuiop{}|@asdfghjkl:\"*@@zxcvbnm<>?**@@**** @**@***@";

/// The named keys.
pub const ESC: usize = 0;
pub const BACKSPACE: usize = 0x1B;
pub const TAB: usize = 0x1C;
pub const CAPS: usize = 0x2A;
pub const ENTER: usize = 0x37;
pub const SHIFT: usize = 0x38;
pub const UP: usize = 0x45;
pub const CLEAR: usize = 0x46;
pub const SPACE: usize = 0x4B;
pub const LEFT: usize = 0x4C;
pub const DOWN: usize = 0x4F;
pub const RIGHT: usize = 0x53;

/// The labels' colours (`fe2_static_init`, A, R, G, B): a key disabled
/// `0x4C61B8` (0.4, 0, 0, 0), enabled `0x4C61C8` white; a key's cursor
/// `0x4C61F8` (0.3, 0, 0, 0), the current key's `0x4C61E8` (1, 0, 0, 0).
const DISABLED: [f32; 4] = [0.4, 0.0, 0.0, 0.0];
const ENABLED: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const CURSOR: [f32; 4] = [0.3, 0.0, 0.0, 0.0];
const CURRENT: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
/// gp−0x58F8, gp−0x58FC (`0x49D178`, `0x49D174`): the cursor's alpha as the
/// input and the clearing key leave it.
const LEFT_ALPHA: f32 = 0.3;

/// What a key press asks of the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Done {
    /// Nothing more.
    Stay,
    /// The keyboard closes (`uistack_close_top(…, 1)`) and tells its parent
    /// 0x0D (Enter, the text accepted) or 0x0E (cancelled).
    Close(u32),
}

/// `cKeyboardPopup` (0x444 bytes, `fe_keyboard_new` `0x1CB078`).
#[derive(Debug, Clone)]
pub struct Keyboard {
    /// `+0x54`: the first key clears the text; `+0x58` a space only after a
    /// character; `+0x5C` accepted (Enter).
    pub clear_first: bool,
    pub space_after_char: bool,
    pub accepted: bool,
    /// `+0x60`, `+0x64`: the longest text (63 at most) and the shortest
    /// Enter takes.
    pub max: usize,
    pub min: usize,
    /// `+0x68`, `+0x6C`: caps lock and shift.
    pub caps: bool,
    pub shift: bool,
    /// `+0x74`: the text.
    pub text: Vec<u8>,
    /// `+0x134` the cursor, `+0x138` the window's first character, `+0x13C`
    /// its end.
    pub cursor: usize,
    pub mark: usize,
    pub end: usize,
    /// `+0x140`: the key under the cursor; `+0x144` which layer a move
    /// last found it enabled on (2 the current one).
    pub key: usize,
    hint: u32,
    /// `+0x148`, `+0x298`: each key enabled on the caps layer and on the
    /// other.
    enabled: [[bool; 84]; 2],
    /// `+0x418` a text given, `+0x41C` set up.
    text_given: bool,
    set_up: bool,
    /// `+0x430`, `+0x434`: the last move's direction (0 up, 1 down, 2 left,
    /// 3 right) and the key it left.
    last_dir: u32,
    last_key: usize,
    /// `+0x43C`: 0 `regular`, 1 `compact`, 2 `expanded`.
    pub layout: u32,
    /// `+0x3E8`, `+0x3F4`: `EnterValue`'s place and box;
    /// `+0x400`, `+0x40C`: `CharacterCursor`'s box and place.
    enter_pos: [f32; 3],
    enter_size: [f32; 2],
    cursor_size: [f32; 2],
    cursor_pos: [f32; 3],
    /// `+0x428`: the static text (`0x1CCFB8`), shown in `StaticValue`.
    pub static_text: String,
}

impl Keyboard {
    /// `fe_keyboard_new` (`0x1CB078`): the cursor on `Q` (29), 63
    /// characters at most, caps lock on, the layout compact; the default
    /// keys (`0x1CE2F0`): every cell but the covered ones, Tab, `\`, Up and
    /// Down; Space with a text when `+0x58` says so; then Esc and F1–F10
    /// off (`0x1CE4B0`).
    pub fn new() -> Keyboard {
        let mut k = Keyboard {
            clear_first: false,
            space_after_char: false,
            accepted: false,
            max: 0x3F,
            min: 0,
            caps: true,
            shift: false,
            text: Vec::new(),
            cursor: 0,
            mark: 0,
            end: 0,
            key: 0x1D,
            hint: 2,
            enabled: [[false; 84]; 2],
            text_given: false,
            set_up: false,
            last_dir: 0,
            last_key: 0x2B,
            layout: 1,
            enter_pos: [0.0; 3],
            enter_size: [0.0; 2],
            cursor_size: [0.0; 2],
            cursor_pos: [0.0; 3],
            static_text: String::new(),
        };
        for (i, &c) in UPPER.iter().enumerate() {
            let on = match i {
                _ if c == b'*' || i == TAB => false,
                UP | DOWN | 0x29 => false,
                SPACE => false,
                _ => true,
            };
            k.set_enabled(i, on, 2);
        }
        for i in 0..0xE {
            k.set_enabled(i, false, 2);
        }
        k
    }

    /// The rider details' nickname (`fe_riderdetail_event` `0x183780`,
    /// `fe_lodgerider_event` `0x1F4448`): the cursor on Enter, eight
    /// characters at most, Space after a character, the shifted digits
    /// (`0x1CE450`) and `~ [ ] ; ' - = , . /` off; the slot's name.
    pub fn nickname(name: &str) -> Keyboard {
        let mut k = Keyboard::new();
        k.key = ENTER;
        k.max = 8;
        k.set_enabled(SPACE, true, 2);
        k.space_after_char = true;
        for i in 0xF..0x19 {
            k.set_enabled(i, false, 1);
        }
        for i in [0xE, 0x27, 0x28, 0x34, 0x1A, 0x19, 0x35, 0x40, 0x41, 0x42] {
            k.set_enabled(i, false, 2);
        }
        k.give_text(name.as_bytes());
        k
    }

    /// The profile's name (`fe_profileload_event` `0x18FDC8`, chosen in a
    /// save): as the nickname, and at least one character (`0x1CD0F8`,
    /// `+0x64` = 1), the first key clearing the text (`+0x54`), the static
    /// text `static_text` (`0x1CCFB8`, `kT_KEYUserName`).
    pub fn profile_name(name: &str, static_text: &str) -> Keyboard {
        let mut k = Keyboard::nickname(name);
        k.min = 1;
        k.clear_first = true;
        k.static_text = static_text.to_string();
        k
    }

    /// The options' cheat codes (`fe_options_event`, `0x1889F0`, item `6`):
    /// the defaults, an empty text and static text, Space enabled on both
    /// layers.
    pub fn cheat_code() -> Keyboard {
        let mut k = Keyboard::new();
        k.give_text(b"");
        k.set_enabled(SPACE, true, 2);
        k
    }

    /// `fe_keyboard_set_key_enabled` (`0x1CE410(key, on, layer)`): layer 0
    /// the caps layer, 1 the other, 2 both.
    fn set_enabled(&mut self, key: usize, on: bool, layer: u8) {
        if key >= 84 {
            return;
        }
        if layer != 1 {
            self.enabled[0][key] = on;
        }
        if layer != 0 {
            self.enabled[1][key] = on;
        }
    }

    /// The layer a key shows: the caps layer when caps lock and shift
    /// differ; on the digits' row (15–26) when shift is off.
    fn caps_layer(&self, key: usize) -> bool {
        if (0xF..0x1B).contains(&key) { !self.shift } else { self.caps != self.shift }
    }

    /// `fe_keyboard_key_enabled` (`0x1CE5A8`): on the layer shown, and on
    /// the other.
    fn key_enabled(&self, key: usize) -> (bool, bool) {
        if key >= 84 {
            return (false, false);
        }
        let l = usize::from(!self.caps_layer(key));
        (self.enabled[l][key], self.enabled[1 - l][key])
    }

    fn on(&self, key: usize) -> bool {
        self.key_enabled(key).0
    }

    /// `0x1CB460`: the text given, the cursor at its end, the window from
    /// its start to its end; Space and Enter by it; the labels, and once
    /// set up the text shown.
    pub fn give_text(&mut self, text: &[u8]) {
        self.text_given = true;
        self.text = text.iter().copied().take(0x3F).collect();
        self.cursor = self.text.len();
        self.mark = 0;
        self.end = self.text.len();
        if self.space_after_char {
            self.set_enabled(SPACE, !self.text.is_empty(), 2);
        }
        let ok = self.text.len() >= self.min;
        self.set_enabled(ENTER, ok, 2);
    }

    /// `0x1CD120`: a key's element name, `keyboard_<key>` (its label) or
    /// `cursor_<key>` (its back); none for a covered cell.
    pub fn key_name(key: usize, cursor: bool) -> Option<String> {
        let base = match key {
            0 => "ESC".to_string(),
            4..=0xD => format!("Q{}", key - 3),
            BACKSPACE => "back".into(),
            TAB => "tab".into(),
            CAPS => "caps".into(),
            ENTER => "enter".into(),
            SHIFT => "Lshift".into(),
            UP => "arrUp".into(),
            CLEAR => "clear".into(),
            SPACE => "space".into(),
            LEFT => "arrLeft".into(),
            DOWN => "arrDown".into(),
            RIGHT => "arrRight".into(),
            _ if UPPER.get(key).is_none_or(|&c| c == b'*') => return None,
            _ => char::from(UPPER[key]).to_string(),
        };
        Some(format!("{}{base}", if cursor { "cursor_" } else { "keyboard_" }))
    }

    /// `0x1CD750`: each key's label (a named key's string key, `0x1CD9E8`;
    /// else its character on the layer shown) in white when enabled, else
    /// dimmed; each key's cursor shown in the compact layout below the top
    /// row, else dimmed and shown; the current key's cursor black.
    pub fn refresh(&self, ctx: &Ctx, screen: &mut Screen) {
        for key in 0..84 {
            let Some(label) = Self::key_name(key, false) else { continue };
            if let Some(k) = screen.find_name(&label) {
                screen.set_colour(k, if self.on(key) { ENABLED } else { DISABLED });
                if UPPER[key] == b'@' || UPPER[key] == b' ' {
                    self.named_label(ctx, screen, k, key);
                } else {
                    let c = if self.caps_layer(key) { UPPER[key] } else { LOWER[key] };
                    screen.set_text_raw(k, &char::from(c).to_string());
                }
            }
            if let Some(k) = Self::key_name(key, true).and_then(|n| screen.find_name(&n)) {
                if self.layout == 1 {
                    screen.set_drawn(k, key > 0xD);
                } else {
                    screen.set_colour(k, CURSOR);
                    screen.set_drawn(k, true);
                }
            }
        }
        if let Some(k) = Self::key_name(self.key, true).and_then(|n| screen.find_name(&n)) {
            screen.set_colour(k, CURRENT);
        }
    }

    /// `0x1CD9E8`: a named key's label: Esc and F1–F10 hidden in the
    /// compact layout (F-keys `Q1`…), the others their `kT_POPUPKeyboard…`
    /// keys, Caps Lock and Shift always white.
    fn named_label(&self, ctx: &Ctx, screen: &mut Screen, k: usize, key: usize) {
        let _ = ctx;
        let id = match key {
            0 => {
                screen.set_drawn(k, self.layout != 1);
                "kT_POPUPKeyboardESC"
            }
            4..=0xD => {
                screen.set_drawn(k, self.layout != 1);
                screen.set_text_raw(k, &format!("Q{}", key - 3));
                return;
            }
            BACKSPACE => "kT_POPUPKeyboardBackspace",
            TAB => "kT_POPUPKeyboardTab",
            CAPS | SHIFT => {
                screen.set_text_key(k, name_hash(if key == CAPS { "kT_POPUPKeyboardCapsLock" } else { "kT_POPUPKeyboardShift" }));
                screen.set_colour(k, ENABLED);
                return;
            }
            ENTER => "kT_POPUPKeyboardEnter",
            CLEAR => "kT_POPUPKeyboardClear",
            SPACE => "kT_POPUPKeyboardSpace",
            _ => return,
        };
        screen.set_text_key(k, name_hash(id));
    }

    /// `fe_keyboard_trans_in` (`0x1CD390`), the first time: set up; caps
    /// lock from the USB keyboard object's `+0x88` bit 1 (`usb_caps`: the
    /// object is made at boot, `usbkb_create`, so with no keyboard 0, off),
    /// shift off; the window and cursor at the start; the labels;
    /// the layout's back shown (`back_com`, `back_exp`, `back_reg`) and its
    /// thread played alongside; `EnterValue`'s and `CharacterCursor`'s
    /// boxes and places kept; the
    /// window's arrows hidden; the text given again; `StaticValue` empty;
    /// the cursor placed. Done at once.
    pub fn transition_in(&mut self, ctx: &Ctx, screen: &mut Screen, usb_caps: bool) {
        self.set_up = true;
        self.caps = usb_caps;
        self.shift = false;
        if !self.text_given {
            self.text.clear();
        }
        self.mark = 0;
        self.end = 0;
        self.cursor = 0;
        self.refresh(ctx, screen);
        let shown = |name: &str| match name {
            "back_com" => self.layout == 1 || self.layout > 2,
            "back_exp" => self.layout == 2,
            _ => self.layout == 0,
        };
        for n in ["back_com", "back_exp", "back_reg"] {
            if let Some(k) = screen.find_name(n) {
                screen.set_drawn(k, shown(n));
            }
        }
        let thread = match self.layout {
            0 => "regular",
            2 => "expanded",
            _ => "compact",
        };
        if let Some(f) = screen.labelled(thread) {
            screen.play(f, true);
        }
        if let Some(k) = screen.find_name("CharacterCursor") {
            self.cursor_size = screen.size_of(k, [0.0; 2]);
            self.cursor_pos = screen.elements[k].pos;
        }
        if let Some(k) = screen.find_name("EnterValue") {
            self.enter_size = screen.size_of(k, [0.0; 2]);
            self.enter_pos = screen.elements[k].pos;
        }
        for n in ["ExtendCursorLeft", "ExtendCursorRight"] {
            if let Some(k) = screen.find_name(n) {
                screen.set_drawn(k, false);
            }
        }
        if self.text_given {
            let t = self.text.clone();
            self.give_text(&t);
            self.refresh(ctx, screen);
            self.show_text(ctx, screen, false);
        }
        if let Some(k) = screen.find_name("StaticValue") {
            screen.set_text_raw(k, &self.static_text);
        }
        self.place_cursor(ctx, screen);
    }

    /// `0x1CD338`: the cursor kept inside the longest text, placed.
    pub fn start(&mut self, ctx: &Ctx, screen: &mut Screen) {
        if self.cursor == self.max {
            self.cursor -= 1;
        }
        self.place_cursor(ctx, screen);
    }

    /// The width of `text` in `EnterValue`'s font at its scale
    /// (`font_measure` after `0x1CE510`).
    fn width(ctx: &Ctx, screen: &Screen, k: usize, text: &[u8], to_advance: bool) -> f32 {
        let e = &screen.elements[k];
        let (font, shadow) = match &e.data {
            crate::ui::Data::Text(t) => (t.font, t.shadow),
            _ => (0, None),
        };
        let m = ctx.fonts[usize::from(font == 1)];
        m.measure(text, [e.scale[0], e.scale[1]], shadow.map_or([0.0; 2], |_| [2.0, 2.0]), to_advance)[2]
    }

    fn window(&self, end: usize) -> Vec<u8> {
        self.text.get(self.mark.min(self.text.len())..end.min(self.text.len()).max(self.mark.min(self.text.len()))).unwrap_or_default().to_vec()
    }

    /// `0x1CC920` then `0x1CC890`: the window fitted to `EnterValue`'s box
    /// (less the cursor's width with the cursor at the end, unless that is
    /// what overflows while moving left): while too wide its start moves
    /// on (or, moving left, its end back); while room is left and the end
    /// is short of the longest text, its end moves on; the arrows shown
    /// when text lies before or after it; the window's text shown; the
    /// cursor placed.
    pub fn show_text(&mut self, ctx: &Ctx, screen: &mut Screen, moving_left: bool) {
        let Some(k) = screen.find_name("EnterValue") else { return };
        let room = self.enter_size[0];
        let cw = self.cursor_size[0];
        if !self.text.is_empty() {
            let mut w = Self::width(ctx, screen, k, &self.window(self.end), false);
            let mut limit = room;
            if self.cursor == self.text.len() {
                limit -= cw;
                if limit < w && moving_left {
                    limit += cw;
                }
            }
            while limit < w && self.mark < self.end {
                if moving_left {
                    self.end -= 1;
                } else {
                    self.mark += 1;
                }
                w = Self::width(ctx, screen, k, &self.window(self.end), false);
            }
            if w < room - cw && self.end < self.max {
                loop {
                    self.end += 1;
                    w = Self::width(ctx, screen, k, &self.window(self.end), false);
                    if room - cw <= w || self.max <= self.end {
                        break;
                    }
                }
            }
        }
        let visible = if self.text.is_empty() { Vec::new() } else { self.window(self.end) };
        if let Some(l) = screen.find_name("ExtendCursorLeft") {
            screen.set_drawn(l, self.mark != 0);
        }
        if let Some(r) = screen.find_name("ExtendCursorRight") {
            let on = !self.text.is_empty() && self.end < self.text.len();
            screen.set_drawn(r, on);
        }
        screen.set_text_raw(k, &String::from_utf8_lossy(&visible));
        self.place_cursor(ctx, screen);
    }

    /// `fe_keyboard_place_cursor` (`0x1CCC78`): `EnterValue`'s box and
    /// place read again (`+0x3F4`, `+0x3E8`: as its threads have moved it,
    /// the compact layout's 29 lower); `CharacterCursor` as wide as the
    /// character under it (its own box on none), placed after the window's
    /// text up to the cursor, its y `EnterValue`'s plus its box's height,
    /// less its own height and 2 (`+0x410`).
    pub fn place_cursor(&mut self, ctx: &Ctx, screen: &mut Screen) {
        let (Some(k), Some(c)) = (screen.find_name("EnterValue"), screen.find_name("CharacterCursor")) else { return };
        self.enter_size = screen.size_of(k, [0.0; 2]);
        self.enter_pos = screen.elements[k].pos;
        self.cursor_pos[1] = self.enter_pos[1] + self.enter_size[1] - self.cursor_size[1] - 2.0;
        let mut size = self.cursor_size;
        if let Some(&ch) = self.text.get(self.cursor) {
            size[0] = Self::width(ctx, screen, k, &[ch], ch == b' ');
        }
        screen.set_size(c, size);
        let before = self.window(self.cursor);
        let w = Self::width(ctx, screen, k, &before, true);
        screen.elements[c].pos = [w + self.enter_pos[0], self.cursor_pos[1], self.cursor_pos[2]];
    }

    /// `fe_keyboard_insert_char` (`0x1CC668`): written over the character
    /// at the cursor, or at the end (the cursor moving on, held on the
    /// last place).
    fn insert(&mut self, c: u8) {
        if self.cursor >= self.text.len() {
            self.text.truncate(self.cursor);
            self.text.push(c);
            if self.cursor + 1 == self.max {
                self.end = self.cursor + 1;
            } else {
                if self.cursor + 1 < self.max {
                    self.cursor += 1;
                }
                self.end += 1;
            }
        } else {
            self.text[self.cursor] = c;
            if self.cursor + 1 < self.max {
                self.cursor += 1;
            }
        }
    }

    /// `0x1CC810`: the key's character on the layer shown.
    fn type_key(&mut self) {
        let c = if self.caps_layer(self.key) { UPPER[self.key] } else { LOWER[self.key] };
        self.insert(c);
    }

    /// `fe_keyboard_press` (`0x1CC228`) for the key under the cursor; from
    /// a USB keyboard's character (`typed`) the key's own action is skipped
    /// (the character was put in), the rest done.
    pub fn press(&mut self, ctx: &Ctx, screen: &mut Screen) -> Done {
        self.press_from(ctx, screen, false)
    }

    fn press_from(&mut self, ctx: &Ctx, screen: &mut Screen, typed: bool) -> Done {
        let mut cleared = false;
        let mut done = Done::Stay;
        if self.clear_first && self.key != ENTER && self.key != CLEAR {
            self.clear_first = false;
            let key = std::mem::replace(&mut self.key, CLEAR);
            self.press(ctx, screen);
            cleared = true;
            self.key = key;
        }
        let mut left = false;
        if !typed && self.on(self.key) {
            match self.key {
                ESC => done = Done::Close(0x0E),
                4..=0xD | TAB | UP | DOWN => {}
                BACKSPACE => {
                    let len = self.text.len();
                    if self.cursor == len {
                        if self.mark == self.cursor {
                            self.mark = 0;
                        } else {
                            self.cursor = self.cursor.saturating_sub(1);
                            self.text.truncate(self.cursor);
                            self.end = self.cursor;
                        }
                    } else if self.cursor != 0 {
                        self.cursor -= 1;
                        self.text.remove(self.cursor);
                        left = self.mark == self.cursor + 1;
                        if left {
                            self.mark = self.cursor;
                        }
                        if self.end > self.text.len() {
                            self.end = self.text.len();
                        }
                    }
                }
                CAPS => self.caps = !self.caps,
                SHIFT => self.shift = !self.shift,
                ENTER => {
                    self.accepted = true;
                    done = Done::Close(0x0D);
                }
                CLEAR => {
                    self.text.clear();
                    self.cursor = 0;
                    self.end = 0;
                    self.mark = 0;
                }
                LEFT => {
                    if self.cursor == self.mark {
                        if self.cursor != 0 {
                            self.mark = self.cursor - 1;
                        }
                        left = true;
                    }
                    self.cursor = self.cursor.saturating_sub(1);
                }
                RIGHT => {
                    if self.cursor != self.text.len() {
                        if self.cursor + 1 < self.max {
                            self.cursor += 1;
                        }
                        if self.end == self.cursor {
                            self.end += 1;
                        }
                    }
                }
                _ => self.type_key(),
            }
        }
        if self.key != SHIFT && self.shift {
            self.shift = false;
        }
        self.show_text(ctx, screen, left);
        if self.space_after_char {
            let on = !self.text.is_empty();
            self.set_enabled(SPACE, on, 2);
        }
        let ok = self.text.len() >= self.min;
        self.set_enabled(ENTER, ok, 2);
        self.refresh(ctx, screen);
        if cleared && let Some(k) = Self::key_name(CLEAR, true).and_then(|n| screen.find_name(&n)) {
            screen.set_colour(k, [LEFT_ALPHA, 0.0, 0.0, 0.0]);
        }
        done
    }

    /// `fe_keyboard_find_char` (`0x1CC730`): a USB keyboard's character
    /// to its key: `` ` `` the key 0xE at once; else the first key whose
    /// two characters hold it (not a `*` key, nor one `@` on both), made
    /// current when enabled. Whether found (and enabled).
    fn find_char(&mut self, c: u8) -> bool {
        if c == b'`' {
            self.key = 0xE;
            return true;
        }
        let Some(k) = (0..84).find(|&i| (UPPER[i] == c || LOWER[i] == c) && UPPER[i] != b'*' && !(UPPER[i] == b'@' && LOWER[i] == b'@')) else { return false };
        if !self.on(k) {
            return false;
        }
        self.key = k;
        true
    }

    /// `fe_keyboard_input`'s USB keyboard (`0x1CDBE0`, after the pad's
    /// buttons): the key waiting (the input's `+0x14C`), by its code
    /// (`+0x154`): Backspace (8), Tab (9), Enter (0xD), Shift (0x10), Caps
    /// Lock (0x14), Escape (0x1B), the arrows (0x25–0x28) and F1–F10
    /// (0x70–0x79) make their key current when enabled and press it; any
    /// other its character (`+0x15C`, −1 none) above 0x1F is found
    /// ([`Self::find_char`]) and, the current key enabled, put in (`` ` ``
    /// as `~`), then the press runs without the key's own action. A key
    /// not found or not enabled does nothing. Whether a press ran.
    fn usb_key(&mut self, ctx: &Ctx, screen: &mut Screen, code: i32, ch: i32) -> Option<Done> {
        let to = match code {
            8 => Some(BACKSPACE),
            9 => Some(TAB),
            0xD => {
                self.key = ENTER;
                return Some(self.press_from(ctx, screen, false));
            }
            0x10 => Some(SHIFT),
            0x14 => Some(CAPS),
            0x1B => Some(ESC),
            0x25 => Some(LEFT),
            0x26 => Some(UP),
            0x27 => Some(RIGHT),
            0x28 => Some(DOWN),
            0x70..=0x79 => Some(code as usize - 0x6C),
            _ => None,
        };
        if let Some(k) = to {
            if !self.on(k) {
                return None;
            }
            self.key = k;
            return Some(self.press_from(ctx, screen, false));
        }
        if ch > 0x1F {
            let c = ch as u8;
            if !self.find_char(c) || !self.on(self.key) {
                return None;
            }
            self.insert(if c == b'`' { b'~' } else { c });
        }
        Some(self.press_from(ctx, screen, true))
    }

    /// A move's start (`+0x430`, `+0x434`): the last direction and key
    /// kept, this one's recorded; whether the move goes back to the key it
    /// came from (the opposite direction last time, and for right, up and
    /// down the layer hint 2 or 0 and that key enabled; left, `0x1CB548`,
    /// goes back without asking).
    fn begin(&mut self, dir: u32, opposite: u32, check: bool) -> bool {
        let (old_key, old_dir) = (self.last_key, self.last_dir);
        self.last_key = self.key;
        self.last_dir = dir;
        if old_dir != opposite {
            return false;
        }
        let back = !check || ((self.hint == 2 || self.hint == 0) && self.on(old_key));
        if back {
            self.key = old_key;
        }
        back
    }

    /// A move's end: on a key disabled on the layer shown, the move again
    /// (not recorded), and the hint the layer before the move flipped when
    /// the other layer has it; else the hint 2.
    fn settle(&mut self, layer: bool, again: fn(&mut Keyboard, bool)) {
        let (on, other) = self.key_enabled(self.key);
        if on {
            self.hint = 2;
            return;
        }
        again(self, false);
        if other {
            self.hint = u32::from(!layer);
        }
    }

    /// A helper's fallback when the key it tried is disabled: the hint by
    /// the other layer.
    fn hint_from(&mut self, other: bool, layer: bool) {
        if other {
            self.hint = u32::from(!layer);
        }
    }

    /// Steps of 14 from `from` (`0x1CC128`, `0x1CC188`, `0x1CC1D8`,
    /// `0x1CC0D8`) until a key is enabled (held inside the grid).
    fn walk(&mut self, from: isize, step: isize) {
        let mut k = from;
        while (0..84).contains(&k) && !self.on(k as usize) {
            k += step;
        }
        if (0..84).contains(&k) {
            self.key = k as usize;
        }
    }

    /// Tries `to`: taken when enabled; its two layers.
    fn try_key(&mut self, to: usize) -> (bool, bool) {
        let (on, other) = self.key_enabled(to);
        if on {
            self.key = to;
        }
        (on, other)
    }

    /// Left (`0x1CB548`): back to the key it came from after a move right;
    /// else one key left, a row's first to its last, past covered cells.
    pub fn left(&mut self, pressed: bool) {
        let layer = self.caps_layer(self.key);
        if pressed && self.begin(2, 3, false) {
            return;
        }
        self.key = if self.key.is_multiple_of(14) { self.key + 13 } else { self.key - 1 };
        while self.key > 0 && UPPER[self.key] == b'*' {
            self.key -= 1;
        }
        self.settle(layer, Keyboard::left);
    }

    /// Right (`0x1CB698`): back after a move left; else one key right, a
    /// row's last to its first, past covered cells.
    pub fn right(&mut self, pressed: bool) {
        let layer = self.caps_layer(self.key);
        if pressed && self.begin(3, 2, true) {
            return;
        }
        self.key = if self.key % 14 == 13 { self.key - 13 } else { self.key + 1 };
        while self.key < 83 && UPPER[self.key] == b'*' {
            self.key += 1;
        }
        self.settle(layer, Keyboard::right);
    }

    /// Up (`0x1CB838`): back after a move down; the rows' special cases
    /// (`0x1CBF68` the bottom row, `0x1CBDF8` the digits, `0x1CBBB8` the
    /// top); else a row up (the top to the bottom), left past covered
    /// cells.
    pub fn up(&mut self, pressed: bool) {
        let layer = self.caps_layer(self.key);
        if pressed && self.begin(0, 1, true) {
            return;
        }
        let k = self.key;
        let handled = if (0x46..0x54).contains(&k) {
            self.up_from_bottom(layer)
        } else if (0xE..0x1C).contains(&k) {
            self.up_from_digits(layer)
        } else if k < 0xE {
            self.up_from_top(layer)
        } else {
            false
        };
        if handled {
            return;
        }
        self.key = if self.key < 0xE { self.key + 0x46 } else { self.key - 0xE };
        while self.key > 0 && UPPER[self.key] == b'*' {
            self.key -= 1;
        }
        self.settle(layer, Keyboard::up);
    }

    /// Down (`0x1CB9F8`): back after a move up; the rows' special cases
    /// (`0x1CC008` the fifth row, `0x1CBD30` the bottom, `0x1CBC90` the
    /// top); else a row down (the bottom to the top), right past covered
    /// cells.
    pub fn down(&mut self, pressed: bool) {
        let layer = self.caps_layer(self.key);
        if pressed && self.begin(1, 0, true) {
            return;
        }
        let k = self.key;
        let handled = if (0x38..0x46).contains(&k) {
            self.down_from_fifth(layer)
        } else if (0x46..0x54).contains(&k) {
            self.down_from_bottom(layer)
        } else if k < 0xE {
            self.down_from_top(layer)
        } else {
            false
        };
        if handled {
            return;
        }
        self.key = if self.key >= 0x46 { self.key - 0x46 } else { self.key + 0xE };
        while self.key < 83 && UPPER[self.key] == b'*' {
            self.key += 1;
        }
        self.settle(layer, Keyboard::down);
    }

    /// `0x1CBBB8`: from F2–F5 to Space, F6–F7 to Left, F8–F9 to Down; when
    /// that key is off, a column up from the bottom row to a key enabled.
    fn up_from_top(&mut self, layer: bool) -> bool {
        let to = match self.key {
            5..=8 => SPACE,
            9..=10 => LEFT,
            11..=12 => DOWN,
            _ => return false,
        };
        let (on, other) = self.try_key(to);
        if !on {
            self.hint_from(other, layer);
            self.walk(self.key as isize + 0x38, -0xE);
        }
        true
    }

    /// `0x1CBDF8`: with Esc on, `2`–`3` up to F1 and `4` to F2; else from
    /// `~`–`7` to Space (from `5`, when it is off, the column of `B`), `8`
    /// to Left, `=` to Right, `9`–`0` to Down; when off, a column up from
    /// the bottom row.
    fn up_from_digits(&mut self, layer: bool) -> bool {
        if self.on(ESC) {
            self.key = match self.key {
                0x10..=0x11 => 4,
                0x12 => 5,
                _ => return false,
            };
            return true;
        }
        let to = match self.key {
            0xF..=0x16 => SPACE,
            0x17 => LEFT,
            0x1A => RIGHT,
            0x18..=0x19 => DOWN,
            _ => return false,
        };
        let (on, other) = self.try_key(to);
        if on {
            return true;
        }
        self.hint_from(other, layer);
        if to == SPACE && self.key == 0x14 {
            self.walk(0x3E, -0xE);
        } else {
            self.walk(self.key as isize + 0x38, -0xE);
        }
        true
    }

    /// `0x1CBF68`: from Left or Down up to `/`; when off, a column up.
    fn up_from_bottom(&mut self, layer: bool) -> bool {
        if self.key != LEFT && self.key != DOWN {
            return false;
        }
        let (on, other) = self.try_key(0x42);
        if !on {
            self.hint_from(other, layer);
            self.walk(self.key as isize - 0xE, -0xE);
        }
        true
    }

    /// `0x1CBC90`: F1 down to `2`, F2 to `4`; when off, a column down.
    fn down_from_top(&mut self, layer: bool) -> bool {
        let to = match self.key {
            4 => 0x10,
            5 => 0x12,
            _ => return false,
        };
        let (on, other) = self.try_key(to);
        if !on {
            self.hint_from(other, layer);
            self.walk(self.key as isize + 0xE, 0xE);
        }
        true
    }

    /// `0x1CBD30`: from Left down (round) to F6 with Esc on, else to `8`;
    /// from Space to `5`; when off, a column down from the top row.
    fn down_from_bottom(&mut self, layer: bool) -> bool {
        let other = match self.key {
            LEFT => {
                if self.on(ESC) {
                    self.key = 9;
                    return true;
                }
                let (on, other) = self.try_key(0x17);
                if on {
                    return true;
                }
                other
            }
            SPACE => {
                let (on, other) = self.try_key(0x13);
                if on {
                    return true;
                }
                other
            }
            _ => return false,
        };
        self.hint_from(other, layer);
        self.walk(self.key as isize - 0x38, 0xE);
        true
    }

    /// `0x1CC008`: from `Z`–`.` down to Space, from `/` to Left; when off,
    /// a column down from the top row.
    fn down_from_fifth(&mut self, layer: bool) -> bool {
        let to = match self.key {
            0x39..=0x41 => SPACE,
            0x42 => LEFT,
            _ => return false,
        };
        let (on, other) = self.try_key(to);
        if !on {
            self.hint_from(other, layer);
            self.walk(self.key as isize - 0x38, 0xE);
        }
        true
    }

    /// `fe_keyboard_input` (`0x1CDBE0`, the state's `+0x44`, which takes
    /// every button): Circle nothing; the current key's cursor dimmed;
    /// left, right, up, down move; Cross presses the key; Square (the help,
    /// online only) nothing here; Triangle closes it, the parent told 0x0E;
    /// R1 toggles caps lock and L1 shift; the new key's cursor black. The sound (1, 6 going back) and what the
    /// stack should do.
    pub fn input(&mut self, ctx: &Ctx, screen: &mut Screen, input: &crate::ui::Input) -> (Option<u32>, Done) {
        if input.misc {
            return (None, Done::Stay);
        }
        if let Some(k) = Self::key_name(self.key, true).and_then(|n| screen.find_name(&n)) {
            screen.set_colour(k, [LEFT_ALPHA, 0.0, 0.0, 0.0]);
        }
        let mut sound = None;
        let mut done = Done::Stay;
        if input.dirs[2] {
            self.left(true);
            sound = Some(1);
        } else if input.dirs[3] {
            self.right(true);
            sound = Some(1);
        } else if input.dirs[0] {
            self.up(true);
            sound = Some(1);
        } else if input.dirs[1] {
            self.down(true);
            sound = Some(1);
        } else if input.next {
            done = self.press(ctx, screen);
            sound = Some(1);
        } else if input.option {
            // The help: online only.
        } else if input.previous {
            done = Done::Close(0x0E);
            sound = Some(6);
        } else if input.r1 || input.l1 {
            // R1 (`+0xCC`) caps lock, else L1 (`+0xDC`) shift, then the
            // labels again (`0x1CD750`).
            if input.r1 {
                self.caps = !self.caps;
            } else {
                self.shift = !self.shift;
            }
            self.refresh(ctx, screen);
            sound = Some(1);
        } else if let Some((code, ch)) = input.key
            && let Some(d) = self.usb_key(ctx, screen, code, ch)
        {
            done = d;
            sound = Some(1);
        }
        if let Some(k) = Self::key_name(self.key, true).and_then(|n| screen.find_name(&n)) {
            screen.set_colour(k, CURRENT);
        }
        (sound, done)
    }
}
impl Default for Keyboard {
    fn default() -> Keyboard {
        Keyboard::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fe_keyboard_find_char`: a typed character to its key, either case;
    /// `` ` `` to 0xE.
    #[test]
    fn usb_characters_find_their_keys() {
        let mut k = Keyboard::nickname("");
        assert!(k.find_char(b'q') && k.key == 29);
        assert!(k.find_char(b'Q') && k.key == 29);
        assert!(k.find_char(b'`') && k.key == 0xE);
        // `*` is `8`'s other character (the `*` keys are the covered ones).
        assert!(k.find_char(b'*') && k.key == 22);
    }

    #[test]
    fn typing_overwrites_and_holds_at_the_end() {
        let mut k = Keyboard::nickname("ABCDEFG");
        assert_eq!((k.cursor, k.end), (7, 7));
        k.insert(b'H');
        // The eighth character: the cursor held on the last place.
        assert_eq!((k.text.as_slice(), k.cursor), (&b"ABCDEFGH"[..], 7));
        k.insert(b'Z');
        assert_eq!(k.text.as_slice(), b"ABCDEFGZ");
        k.cursor = 2;
        k.insert(b'x');
        assert_eq!((k.text.as_slice(), k.cursor), (&b"ABxDEFGZ"[..], 3));
    }

    #[test]
    fn moves_skip_covered_and_disabled_keys() {
        let mut k = Keyboard::nickname("");
        // Enter, up: `\` is off, so Back.
        k.up(true);
        assert_eq!(k.key, BACKSPACE);
        // Left: `=` and `-` off on the nickname, so `0`.
        k.left(true);
        assert_eq!(k.key, 0x18);
        // Right after left goes back.
        k.right(true);
        assert_eq!(k.key, BACKSPACE);
        assert_eq!(Keyboard::key_name(SPACE, true).as_deref(), Some("cursor_space"));
        assert_eq!(Keyboard::key_name(1, false), None);
    }
}

