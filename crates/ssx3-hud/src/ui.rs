//! The UI engine's screens at run time, as the overlays use them
//! (`docs/code/ui.md`, *The screen engine*): a screen's objects made into
//! elements (`ui_screen_create_objects`, `0x39CA20`), its threads stepped a
//! frame a tick (`ui_screen_tick`, `0x39D2C8`), the anims they start
//! applied to their elements' channels, and the elements drawn
//! (`uistate_draw`, each type's draw) as primitives in the 640 × 480 space.
//! The menu's input (`0x39AB50`) is here too; what a state does with its
//! elements' events is the overlay's (`crate::overlay`).

use crate::draw::{FontId, Prim, Quad, Source, Vertex};
use crate::font::Metrics;
use ssx3_formats::loc::Loc;
use ssx3_formats::lui::{self, Command, Lui, name_hash};

/// The object types the overlays draw (`ui_object_new`, `0x39CBC8`).
pub const GROUP: u16 = 0x10;
pub const ICON: u16 = 0x11;
pub const LIST_BOX: u16 = 0x12;
pub const MENU: u16 = 0x13;
pub const PAIR: u16 = 0x15;
pub const SLIDER: u16 = 0x16;
pub const TEXT: u16 = 0x17;
pub const VECTOR: u16 = 0x18;
pub const PROGRESS: u16 = 0x19;
pub const SCROLL_TEXT: u16 = 0x20;

/// The colour a greyed text or list box takes (`0x4C60C8`, copied to their
/// `+0x88` by `ui_text_new`, the list box's constructor `0x3992B8` and the
/// rules' greyed rows `0x1924C0`): in the bss, with no store `code-refs`
/// finds, but PCSX2's memory holds (0.5, 0, 0, 0) in the menus
/// (2026-10-11): black at half the alpha, so a greyed row shows dimmed.
pub const GREYED: [f32; 4] = [0.5, 0.0, 0.0, 0.0];

/// An element's flags (`+0x14`; 0x1204B at first, `ui_element_new`).
pub mod flag {
    /// Bit 0, the record's bit 6: a menu runs down (up and down move it)
    /// rather than across.
    pub const DOWN: u32 = 1 << 0;
    /// Bit 2: a text's string is in place (set by its refresh).
    pub const READY: u32 = 1 << 2;
    /// Bit 3: enabled (a text without it takes its disabled colour).
    pub const ENABLED: u32 = 1 << 3;
    /// Bit 4: active (a menu takes input; the item focused).
    pub const ACTIVE: u32 = 1 << 4;
    /// Bit 5: passed over (a menu skips the item; a group or menu takes no
    /// input).
    pub const SKIP: u32 = 1 << 5;
    /// Bit 6, the record's bit 9: drawn.
    pub const VISIBLE: u32 = 1 << 6;
    /// Bit 7, the record's bit 7: a menu wraps round; a text wraps.
    pub const WRAP: u32 = 1 << 7;
    pub const START: u32 = 0x1204B;
}

/// The localised strings the engine looks keys up in (the game manager's
/// `+0x8C`): in a race the common table and the overlays' (`CMN`, `OV`) of
/// the language (`0x195BA8` and the race's load).
#[derive(Debug, Clone, Default)]
pub struct Strings(pub Vec<Loc>);

impl Strings {
    /// The strings object's `+0x24`: the string of a key's hash, else none.
    pub fn get(&self, hash: u32) -> Option<&str> {
        self.0.iter().find_map(|t| t.get(hash))
    }
}

/// An anim playing on an element (`UIAnim`, 0x14 bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AnimState {
    /// The anim's index in the `.LUI`'s list.
    pub anim: usize,
    /// `+0x08`: the frame last applied (−1 none).
    pub last: i16,
    /// `+0x0A`: its frame.
    pub frame: i16,
    /// `+0x0C`: mode 0's thread frame it started on.
    pub start: u16,
    /// `+0x0E`: mode 3's direction (true backward).
    pub back: bool,
}

/// A thread (`UIThread`, 0x14 bytes).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Thread {
    /// `+0x0C`, `+0x0E`: its frame and the frame last run.
    pub frame: u16,
    pub last: u16,
    /// `+0x10`: an end frame it stops at (0xFFFF none); `+0x12` its step.
    pub end: u16,
    pub step: i8,
    /// Bit 24 of `+0x10`: alive; bit 25: the screen's main thread.
    pub alive: bool,
    pub main: bool,
    /// Which thread it is, for an owner that keeps one.
    pub id: u32,
}

/// What a screen's threads ask of the state that owns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StateEvent {
    /// 0x42: run (phase 3).
    Running,
    /// 0x43: leave (phase 6); the root deactivated.
    Leave,
    /// 0x41: close (phase 7).
    Close,
    /// 0x30: an event by name.
    Named(u32),
}

/// A menu's own fields (`UIMenu`, 0xA8 bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Menu {
    /// `+0x90`: bit 0 focus plays alongside; bit 2 asks the state which
    /// items it may stop on; bit 3 no sound on moving.
    pub flags: u8,
    /// `+0x91`–`+0x94`: the directions (the input's `+0x14` ids, 0 up,
    /// 1 down, 2 left, 3 right): back and forward down, back and forward
    /// across.
    pub up: u8,
    pub down: u8,
    pub left: u8,
    pub right: u8,
    /// `+0x95`: the selected item; `+0x96`, `+0x97` the item count and how
    /// many show; `+0x98` the first shown.
    pub selected: u8,
    pub count: u8,
    pub shown: u8,
    pub first: u8,
    /// `+0xA0`: the focused item (an element index); `+0xA4` a selection
    /// waiting for the menu to activate (0xFF none).
    pub focus: Option<usize>,
    pub pending: u8,
}

/// An icon's fields (`UIIcon`, 0x88 bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Icon {
    /// `+0x74`: bit 1 flips the texture across; bits 2–3 turn its corners
    /// a quarter each.
    pub flags: u32,
    /// `+0x78`: a texture uploaded outside the `.LUI` (the front end's
    /// async loader's, [`crate::fe_async`]), drawn whole when `+0x7C` is
    /// none (`ui_icon_draw`, `0x3985C8`).
    pub loaded: Option<u16>,
    /// `+0x7C`: the texture, by its name's hash (found in the `.LUI`).
    pub texture: Option<lui::Texture>,
}

/// A text's fields (`UIText`, 0xBC bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Text {
    /// `+0x74` bits 0–1: the font (the engine's list: `fefont`, `hudfont`).
    pub font: u8,
    /// `+0x74` bit 2: a drop shadow, in `+0x78`'s colour (its last three
    /// bytes, the record's `+0x29`–`+0x2B`).
    pub shadow: Option<[f32; 3]>,
    /// `+0xB0`: the string key's hash (0 none).
    pub key: u32,
    /// `+0xB4`, `+0xAC`: the string's lines (split at CR or a doubled
    /// backslash, [`split_lines`]); none until its first refresh.
    pub lines: Vec<Vec<u16>>,
    /// `+0x74` bit 4 (vtable `+0xCC`, `0x3A59F8`): passed over, it draws
    /// in its greyed colour (`+0x88`, [`GREYED`]).
    pub greyed: bool,
    /// `+0x88`: that colour ([`GREYED`] as made; a screen may set its own:
    /// [`Screen::set_greyed_argb`]).
    pub greyed_argb: [f32; 4],
}

/// A scrolling text's fields (0xD0 bytes, `ui_scrolltext_new` `0x3A0C98`,
/// vtable `0x493BE8`; `ui_object_new`'s case 0x20): a string cut into lines
/// to the box's width, as many shown as the box's height takes, from the
/// first shown.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScrollText {
    /// `+0x74` bits 1–2: the font.
    pub font: u8,
    /// `+0x74` bit 3: a drop shadow in `+0x78`'s colour (the record's
    /// `+0x29`–`+0x2B`).
    pub shadow: Option<[f32; 3]>,
    /// `+0xC0`: the string key's hash (0 none).
    pub key: u32,
    /// `+0xBC` the lines, `+0xC8` their count.
    pub lines: Vec<Vec<u16>>,
    /// `+0xC6`: the first line shown; `+0xC4` the line chosen (with `+0x74`
    /// bit 0, which the constructor clears and nothing here sets).
    pub first: u16,
    pub selected: u16,
    pub selectable: bool,
}

/// A progress bar's fields (`cUIProgress`, 0x88 bytes; `ui_object_new`'s
/// case 0x19, its load `0x39BE18`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    /// `+0x74`, `+0x78`: the record's `+0x20` and `+0x24` children: the
    /// back and the bar.
    pub back: Option<usize>,
    pub bar: Option<usize>,
    /// `+0x7C` the value, `+0x80` the maximum (10 at the load; `+0x84` is
    /// 100 and read by nothing here).
    pub value: i32,
    pub max: i32,
}

/// A slider's fields (`cUISlider`, 0x90 bytes, vtable `0x493CB8`;
/// `ui_object_new` binds the record's `+0x24` and `+0x28` children).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slider {
    /// `+0x88`, `+0x8C`: the track and the knob.
    pub track: Option<usize>,
    pub knob: Option<usize>,
    /// `+0x74` the value, `+0x78` the count of steps (10 at the load,
    /// `ui_slider_load` `0x39DB00`, which also sets `+0x80` to 100, read by
    /// nothing here).
    pub value: i32,
    pub max: i32,
}

/// A pair's fields (`UIPair`, 0x80 bytes): `+0x78` and `+0x7C`, the record's
/// `+0x20` and `+0x24` children: a label and the value it names (a list
/// box in the rules), the second made to run across.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pair {
    pub label: Option<usize>,
    pub value: Option<usize>,
}

/// One choice of a list box (20 bytes from `+0x98`, 32 of them).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ListItem {
    /// `+0x00` the string key's hash (0 for a raw string), `+0x04` the
    /// string, `+0x0C` the value.
    pub key: u32,
    pub text: Vec<u16>,
    pub value: i32,
}

/// A list box's fields (`UIListBox`, 0x31C bytes; `0x3992B8`, its load
/// `0x399370`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ListBox {
    /// `+0x74` bits 0–1: the font (the record's `+0x20`).
    pub font: u8,
    /// `+0x74` bit 2 (the record's `+0x22` bit 0, through vtable `+0xBC`):
    /// a drop shadow in the record's `+0x25`–`+0x27` (with the element's
    /// alpha).
    pub shadow: Option<[f32; 3]>,
    /// `+0x74` bit 4: the first choice drawn whatever is selected.
    pub first_only: bool,
    /// `+0x74` bit 5 (vtable `+0xC4`, `0x3A5258`): passed over, it draws in
    /// its greyed colour ([`GREYED`]).
    pub greyed: bool,
    /// `+0x98`…: the choices (`+0x318` their count), `+0x319` the one
    /// selected.
    pub items: Vec<ListItem>,
    pub selected: u8,
}

/// The character a pair of which breaks a line in a text (gp+0x16D0, `\`).
const BREAK: u16 = 0x5C;

/// The longest string a text takes (`0x3A0A00`: 800 characters).
const MAX_TEXT: usize = 800;

/// `0x3A0A00`: a text's string split into lines at CR and at a doubled
/// backslash (both dropped); none for a string over 800 characters (the
/// old lines freed first, `0x3A0688`).
pub fn split_lines(text: &[u16]) -> Vec<Vec<u16>> {
    if text.len() > MAX_TEXT {
        return Vec::new();
    }
    let mut lines = vec![Vec::new()];
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if c == BREAK && text.get(i + 1) == Some(&BREAK) {
            lines.push(Vec::new());
            i += 2;
        } else {
            if c == 0x0D {
                lines.push(Vec::new());
            } else if let Some(l) = lines.last_mut() {
                l.push(c);
            }
            i += 1;
        }
    }
    lines
}

/// `ui_scrolltext_split` (`0x3A1880`): the string cut into lines. A doubled
/// backslash ends a line (both dropped); else each character's advance
/// (`0x3927B0`) × the x scale is summed, and once the sum passes the box's
/// width the line ends at the last space seen (dropped), or with none at
/// the character before this one (which is dropped with it), unless that
/// is the string's first; the count starts again after it. Each line runs
/// from its start to the next end (`0x3A1748` adds a copy).
pub fn scroll_split(font: &Metrics, text: &[u16], scale_x: f32, width: f32) -> Vec<Vec<u16>> {
    let mut buf = text.to_vec();
    let n = buf.len() as i32;
    let mut lines = Vec::new();
    let line_at = |buf: &[u16], start: i32| buf.iter().skip(start.max(0) as usize).take_while(|&&c| c != 0).copied().collect::<Vec<u16>>();
    let (mut sum, mut space, mut i, mut start) = (0.0f32, -1i32, 0i32, 0i32);
    while i < n {
        let c = buf[i as usize];
        if c == BREAK && buf.get(i as usize + 1) == Some(&BREAK) {
            buf[i as usize] = 0;
            i += 2;
            space = -1;
            lines.push(line_at(&buf, start));
            sum = 0.0;
            start = i;
            continue;
        }
        sum += font.lookup_code(c).map_or(0.0, |g| f32::from(g.advance)) * scale_x;
        if c == 0x20 {
            space = i;
        }
        if width < sum {
            let at = if space < 0 { i - 1 } else { space };
            space = at;
            if at > 0 {
                buf[at as usize] = 0;
                sum = 0.0;
                lines.push(line_at(&buf, start));
                space = -1;
                start = at + 1;
                i = at;
            }
        }
        i += 1;
    }
    if start != i {
        lines.push(line_at(&buf, start));
    }
    lines
}

/// The text's wrap (`0x3A0850`, its refresh's with the element's bit 7):
/// the string's advances (`0x3927B0`: the glyph's advance, 0 for none)
/// summed at the element's x scale, and once the sum passes the box's
/// width (`+0x60`) the last space seen is made a CR and the count starts
/// again from the character after it. A doubled backslash starts the count
/// again and forgets the space; a CR already in the string does neither,
/// and a word with no space before it in its line is never broken.
pub fn wrap_text(font: &Metrics, text: &[u16], scale_x: f32, width: f32) -> Vec<u16> {
    let mut out = text.to_vec();
    let (mut sum, mut space, mut i) = (0.0f32, None::<usize>, 0);
    while i < out.len() {
        let c = out[i];
        if c == BREAK && out.get(i + 1) == Some(&BREAK) {
            (space, sum) = (None, 0.0);
            i += 2;
            continue;
        }
        sum += font.lookup_code(c).map_or(0.0, |g| f32::from(g.advance)) * scale_x;
        if c == 0x20 {
            space = Some(i);
        }
        if width < sum
            && let Some(s) = space
        {
            sum = 0.0;
            out[s] = 0x0D;
            i = s;
            space = None;
        }
        i += 1;
    }
    out
}

/// `0x1C94F8`, the popup's measure of its message for a centred box: the
/// string's advances summed at `scale_x` as one line (a doubled backslash
/// starts the count again; a lone one and a CR count as glyphs), stopping
/// at the first glyph that takes the sum past `width`: the sum less that
/// glyph's advance, or the whole sum when none does.
pub fn measure_run(font: &Metrics, text: &[u16], scale_x: f32, width: f32) -> f32 {
    let (mut sum, mut i) = (0.0f32, 0);
    while i < text.len() {
        let c = text[i];
        if c == BREAK && text.get(i + 1) == Some(&BREAK) {
            sum = 0.0;
            i += 2;
            continue;
        }
        let a = font.lookup_code(c).map_or(0.0, |g| f32::from(g.advance)) * scale_x;
        sum += a;
        if width < sum {
            return sum - a;
        }
        i += 1;
    }
    sum
}

/// A vector's fields (`UIVector`, 0x90 bytes): coloured triangles.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Vector {
    /// `+0x74` bit 0: indexed triangles (else a strip).
    pub indexed: bool,
    /// `+0x78`: three vertex indices a triangle.
    pub indices: Vec<u8>,
    /// `+0x80`: the vertices' positions; `+0x7C` their colours (A, R, G, B,
    /// 0–255).
    pub points: Vec<[f32; 3]>,
    pub colours: Vec<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Data {
    Group,
    Menu(Menu),
    Icon(Icon),
    Text(Text),
    Vector(Vector),
    Progress(Progress),
    Pair(Pair),
    ListBox(ListBox),
    Slider(Slider),
    ScrollText(ScrollText),
    /// A type the port doesn't draw.
    Other,
}

/// An element (`ui_element_new`, `0x39F680`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Element {
    pub kind: u16,
    /// `+0x38`.
    pub hash: u32,
    /// `+0x14` ([`flag`]).
    pub flags: u32,
    /// `+0x18`: a value for the owner (the pause menu's option).
    pub value: u32,
    /// `+0x1C`–`+0x28`: A, R, G, B.
    pub argb: [f32; 4],
    /// `+0x2C`–`+0x34`: turns about x, y and z (radians).
    pub angles: [f32; 3],
    /// `+0x44`–`+0x4C`.
    pub pos: [f32; 3],
    /// `+0x50`–`+0x58`.
    pub scale: [f32; 3],
    /// `+0x60`, `+0x64`: its box (channels 6 and 7).
    pub size: [f32; 2],
    /// `+0x6C`, `+0x70`: the sounds it plays (4 refused, 6 accepted).
    pub sounds: [u32; 2],
    /// The record's `+0x0C`: a thread frame per event.
    pub events: [u16; 10],
    /// `+0x0C`, `+0x10`: the anim on it and its mode (bits 0–2 the mode,
    /// bit 3 loop).
    pub anim: Option<AnimState>,
    pub mode: u8,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub data: Data,
}

impl Element {
    fn new(kind: u16, hash: u32, data: Data) -> Element {
        Element {
            kind,
            hash,
            flags: flag::START,
            value: 0,
            argb: [1.0; 4],
            angles: [0.0; 3],
            pos: [0.0; 3],
            scale: [1.0; 3],
            size: [0.0; 2],
            sounds: [4, 6],
            events: [0xFFFF; 10],
            anim: None,
            mode: 0,
            parent: None,
            children: Vec::new(),
            data,
        }
    }

    /// The layer it draws at: its record's bits 0–4 plus 9.
    pub fn layer(&self) -> i32 {
        (((self.flags >> 8) & 0x1F) + 9) as i32 & 0x1F
    }

    pub fn set(&mut self, bit: u32, on: bool) {
        if on {
            self.flags |= bit;
        } else {
            self.flags &= !bit;
        }
    }

    pub fn is(&self, bit: u32) -> bool {
        self.flags & bit != 0
    }
}

/// Channel scales (`0x4A0528`…): scale per cent, degrees to radians as the
/// game rounds it, colour bytes.
const PER_CENT: f32 = 0.01;
const DEGREE: f32 = 0.017444445;
const BYTE: f32 = 0.003921569;

/// A screen made from its record (`UIScreen`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Screen {
    pub frames: Vec<lui::Frame>,
    /// Element 0 is the root (the screen's `+0x40` group); the rest in the
    /// objects' order.
    pub elements: Vec<Element>,
    pub threads: Vec<Thread>,
    /// The id the next thread takes (where the game keeps a pointer).
    next_thread: u32,
}

/// What the engine reads while it ticks and draws.
pub struct Ctx<'a> {
    pub lui: &'a Lui,
    pub strings: &'a Strings,
    /// The engine's fonts in the `.LUI`'s order (`fefont`, `hudfont`).
    pub fonts: [&'a Metrics; 2],
}

impl Screen {
    /// `ui_screen_load` with `ui_screen_create_objects`: each object made in
    /// record order onto the root; a group or menu takes the children it
    /// names (made before it) off the root, in its own order.
    pub fn new(ctx: &Ctx, screen: &lui::Screen) -> Screen {
        let mut s = Screen { frames: screen.frames.clone(), elements: vec![Element::new(GROUP, 0, Data::Group)], threads: Vec::new(), next_thread: 0 };
        for o in &screen.objects {
            let k = s.elements.len();
            let names: Vec<u32> = match o.kind {
                GROUP => (0..o.u32_at(0x20) as usize).map(|i| o.u32_at(0x24 + 4 * i)).collect(),
                MENU => (0..usize::from(o.u8_at(0x20))).map(|i| o.u32_at(0x24 + 4 * i)).collect(),
                PAIR | PROGRESS => vec![o.u32_at(0x20), o.u32_at(0x24)],
                SLIDER => vec![o.u32_at(0x24), o.u32_at(0x28)],
                _ => Vec::new(),
            };
            let data = match o.kind {
                GROUP => Data::Group,
                // `0x39A650`: the directions up, down, left, right.
                MENU => Data::Menu(Menu { flags: 0, up: 0, down: 1, left: 2, right: 3, selected: 0, count: 0, shown: 0, first: 0, focus: None, pending: 0xFF }),
                ICON => Data::Icon(Icon { flags: 0, loaded: None, texture: None }),
                TEXT => Data::Text(Text { font: 0, shadow: None, key: 0, lines: Vec::new(), greyed: false, greyed_argb: GREYED }),
                VECTOR => Data::Vector(Vector { indexed: false, indices: Vec::new(), points: Vec::new(), colours: Vec::new() }),
                PROGRESS => Data::Progress(Progress { back: None, bar: None, value: 0, max: 0 }),
                SLIDER => Data::Slider(Slider {
                    track: None,
                    knob: None,
                    value: 0,
                    max: 0,
                }),
                PAIR => Data::Pair(Pair { label: None, value: None }),
                // `0x3992B8`: `+0x74` bit 2 set, no choices.
                LIST_BOX => Data::ListBox(ListBox { font: 0, shadow: None, first_only: false, greyed: false, items: Vec::new(), selected: 0 }),
                SCROLL_TEXT => Data::ScrollText(ScrollText { font: 0, shadow: None, key: 0, lines: Vec::new(), first: 0, selected: 0, selectable: false }),
                _ => Data::Other,
            };
            let mut e = Element::new(o.kind, o.hash, data);
            e.parent = Some(0);
            // `ui_object_new`: a pair takes input (flag bit 1).
            if o.kind == PAIR {
                e.flags |= 2;
            }
            s.elements.push(e);
            s.elements[0].children.push(k);
            for (n, h) in names.into_iter().enumerate() {
                if let Some(c) = s.find(h) {
                    let old = s.elements[c].parent.unwrap_or(0);
                    s.elements[old].children.retain(|&x| x != c);
                    s.elements[c].parent = Some(k);
                    s.elements[k].children.push(c);
                    // A pair's or progress bar's two children by their
                    // places; a pair's second runs across.
                    match &mut s.elements[k].data {
                        Data::Progress(p) if n == 0 => p.back = Some(c),
                        Data::Progress(p) => p.bar = Some(c),
                        Data::Slider(sl) if n == 0 => sl.track = Some(c),
                        Data::Slider(sl) => sl.knob = Some(c),
                        Data::Pair(p) if n == 0 => p.label = Some(c),
                        Data::Pair(p) => {
                            p.value = Some(c);
                            s.elements[c].flags &= !flag::DOWN;
                        }
                        _ => {}
                    }
                }
            }
            s.load(ctx, k, o);
        }
        s
    }

    /// `ui_screen_find_object` (`0x39D3B0`): an element by its name's hash.
    pub fn find(&self, hash: u32) -> Option<usize> {
        (1..self.elements.len()).find(|&k| self.elements[k].hash == hash)
    }

    pub fn find_name(&self, name: &str) -> Option<usize> {
        self.find(name_hash(name))
    }

    /// Each type's load (vtable `+0x54`).
    fn load(&mut self, ctx: &Ctx, k: usize, o: &lui::Object) {
        // `ui_element_load` (`0x39F950`).
        let e = &mut self.elements[k];
        e.flags = (e.flags & !0x1F00 & !1) | ((o.flags & 0x1F) << 8) | ((o.flags >> 6) & 1);
        e.set(flag::VISIBLE, (o.flags >> 9) & 1 != 0);
        e.set(flag::WRAP, (o.flags >> 7) & 1 != 0);
        e.events = o.events;
        let count = e.children.len() as u8;
        match &mut e.data {
            // `0x39A610`: the item count, all shown, the directions down.
            Data::Menu(m) => {
                m.count = count;
                m.shown = count;
            }
            // `ui_icon_load` (`0x3984E8`).
            Data::Icon(i) => {
                let f = o.u32_at(0x20);
                i.flags = ((f >> 1) & 2) | ((f & 3) << 2);
                i.texture = ctx.lui.texture_by_hash(o.u32_at(0x24)).copied();
            }
            // `ui_text_load` (`0x39FF40`).
            Data::Text(t) => {
                t.font = o.u8_at(0x20) & 3;
                t.shadow = (o.u8_at(0x22) & 1 != 0).then(|| [o.u8_at(0x29), o.u8_at(0x2A), o.u8_at(0x2B)].map(|b| f32::from(b) * BYTE));
            }
            // `0x3A3010`: the counts, the indices, the vertices at 0.
            Data::Vector(v) => {
                let n = o.u8_at(0x20) as i8;
                let tris = o.u8_at(0x21) as i8;
                v.indexed = o.u8_at(0x22) & 1 != 0;
                if tris != 0 {
                    v.indices = (0..usize::from(tris.max(0) as u8) * 3).map(|i| o.u8_at(0x24 + i)).collect();
                }
                let n = usize::from(n.max(0) as u8);
                v.points = vec![[0.0; 3]; n];
                v.colours = vec![[0.0; 4]; n];
            }
            // `0x39BE18`: the maximum 10.
            Data::Progress(p) => p.max = 10,
            Data::Slider(sl) => sl.max = 10,
            // `0x399370`: the font, the shadow and its colour, and the
            // element made to wrap round (flag bit 7).
            Data::ListBox(l) => {
                l.font = o.u8_at(0x20) & 3;
                l.shadow = (o.u16_at(0x22) & 1 != 0).then(|| [o.u8_at(0x25), o.u8_at(0x26), o.u8_at(0x27)].map(|b| f32::from(b) * BYTE));
                e.flags |= flag::WRAP;
            }
            // `0x3A0D08`: the font, the shadow and its colour.
            Data::ScrollText(t) => {
                t.font = o.u8_at(0x20) & 3;
                t.shadow = (o.u8_at(0x21) & 1 != 0).then(|| [o.u8_at(0x29), o.u8_at(0x2A), o.u8_at(0x2B)].map(|b| f32::from(b) * BYTE));
            }
            _ => {}
        }
        if let Data::Text(_) = self.elements[k].data {
            self.set_text_key(k, o.u32_at(0x24));
        }
        // With a key, the lines dropped and the string set (`0x3A1410`,
        // `0x3A1A68`).
        if let Data::ScrollText(_) = self.elements[k].data
            && o.u32_at(0x24) != 0
        {
            self.scroll_set_key(ctx, k, o.u32_at(0x24));
        }
    }

    /// `0x3A0B80`: a text's size, its string measured in its font at its
    /// scale (refreshed first while not in place); none without lines.
    pub fn text_size(&mut self, ctx: &Ctx, k: usize) -> [f32; 2] {
        if !self.elements[k].is(flag::READY) {
            self.refresh_text(ctx, k);
        }
        let e = &self.elements[k];
        let Data::Text(t) = &e.data else { return [0.0; 2] };
        let font = ctx.fonts[usize::from(t.font == 1)];
        let w = t.lines.iter().map(|l| font.measure_codes(l.iter().copied(), [e.scale[0], e.scale[1]], [0.0; 2], false)[2]).fold(0.0f32, f32::max);
        [w, t.lines.len() as f32 * font.line as f32 * e.scale[1]]
    }

    /// `0x39FDE0`: an element's place plus its parents'.
    pub fn world_pos(&self, k: usize) -> [f32; 3] {
        let mut p = self.elements[k].pos;
        let mut at = self.elements[k].parent;
        while let Some(q) = at {
            for (a, b) in p.iter_mut().zip(self.elements[q].pos) {
                *a += b;
            }
            at = self.elements[q].parent;
        }
        p
    }

    /// Set the colour (vtable `+0x5C`, A, R, G, B 0–1): the element's
    /// (`0x3A4648`); a vector's (`0x3A2EE8`) also every vertex's, each part
    /// × 255 cut to a whole number.
    pub fn set_colour(&mut self, k: usize, argb: [f32; 4]) {
        let e = &mut self.elements[k];
        e.argb = argb;
        if let Data::Vector(v) = &mut e.data {
            let c = argb.map(|x| (x * 255.0) as i32 as f32);
            for col in &mut v.colours {
                *col = c;
            }
        }
    }

    /// `ui_scrolltext_clear` (`0x3A1410`): the lines dropped, the first
    /// shown 0.
    pub fn scroll_clear(&mut self, k: usize) {
        if let Data::ScrollText(t) = &mut self.elements[k].data {
            t.lines.clear();
            t.first = 0;
        }
    }

    /// `ui_scrolltext_set_id` (`0x3A1A68`): the key kept and, when the
    /// strings have it, its lines made (`ui_scrolltext_split`, `0x3A1880`,
    /// added to those there); either way the string marked in place.
    pub fn scroll_set_key(&mut self, ctx: &Ctx, k: usize, key: u32) {
        let e = &mut self.elements[k];
        let Data::ScrollText(t) = &mut e.data else { return };
        t.key = key;
        if let Some(s) = ctx.strings.get(key) {
            let units: Vec<u16> = s.encode_utf16().collect();
            t.lines.extend(scroll_split(ctx.fonts[usize::from(t.font == 1)], &units, e.scale[0], e.size[0]));
        }
        e.flags |= flag::READY;
    }

    /// The scrolling text's refresh (`0x3A0EB0`, vtable `+0x84`, which its
    /// draw runs while the string isn't in place): with a key the strings
    /// have, the lines made again from the first (`0x3A1840`) and the string
    /// marked in place.
    fn scroll_refresh(&mut self, ctx: &Ctx, k: usize) {
        let e = &mut self.elements[k];
        let Data::ScrollText(t) = &mut e.data else { return };
        if t.key == 0 {
            return;
        }
        if let Some(s) = ctx.strings.get(t.key) {
            let units: Vec<u16> = s.encode_utf16().collect();
            t.lines = scroll_split(ctx.fonts[usize::from(t.font == 1)], &units, e.scale[0], e.size[0]);
            t.first = 0;
        }
        e.flags |= flag::READY;
    }

    /// The scrolling text's input (`0x3A0F30`, vtable `+0x7C`): up shows
    /// from the line before while not at the top, down from the line after
    /// while lines remain below the box (with a line chosen, the choice
    /// moves instead and the window follows it). True when either was
    /// pressed.
    pub fn scroll_input(&mut self, ctx: &Ctx, k: usize, up: bool, down: bool) -> bool {
        let shown = self.scroll_shown(ctx, k);
        let Data::ScrollText(t) = &mut self.elements[k].data else { return false };
        let count = t.lines.len() as i32;
        if !t.selectable {
            if up {
                t.first = t.first.saturating_sub(1);
            } else if down {
                if i32::from(t.first) < count - shown {
                    t.first += 1;
                }
            } else {
                return false;
            }
            return true;
        }
        if up {
            t.selected = t.selected.saturating_sub(1);
        } else if down {
            if i32::from(t.selected) < count - 1 {
                t.selected += 1;
            }
        } else {
            // Neither: the window kept round the choice.
            let ahead = i32::from(t.selected) - i32::from(t.first);
            if ahead < 0 {
                t.first = t.selected;
            } else if ahead >= shown {
                t.first = (i32::from(t.selected) - shown + 1) as u16;
            }
            return false;
        }
        true
    }

    /// How many lines the box shows: its height over a line's (the font's
    /// height × the y scale, plus 3), as a signed byte.
    fn scroll_shown(&self, ctx: &Ctx, k: usize) -> i32 {
        let e = &self.elements[k];
        let Data::ScrollText(t) = &e.data else { return 0 };
        let font = ctx.fonts[usize::from(t.font == 1)];
        let step = e.scale[1] * font.line as f32 + 3.0;
        i32::from((e.size[1] / step) as i32 as i8)
    }

    /// `ui_text_set_id` (`0x3A0B50`): the key kept and the string marked
    /// stale (vtable `+0x2C` with 0); the old lines stay until the text's
    /// next draw refreshes it ([`Screen::refresh_text`]).
    pub fn set_text_key(&mut self, k: usize, key: u32) {
        let e = &mut self.elements[k];
        if let Data::Text(t) = &mut e.data {
            t.key = key;
            e.flags &= !flag::READY;
        }
    }

    /// The text's refresh (`0x3A0078`, vtable `+0x84`, which its draw runs
    /// while it has no lines or its string is stale): with a key, the key's
    /// string when the strings have it, wrapped to the box with the
    /// element's bit 7 ([`wrap_text`], `0x3A0850`), split into lines
    /// ([`split_lines`]); not found, the old lines kept. Either way the
    /// string is marked in place.
    pub fn refresh_text(&mut self, ctx: &Ctx, k: usize) {
        let e = &mut self.elements[k];
        let Data::Text(t) = &mut e.data else { return };
        if t.key == 0 {
            return;
        }
        if let Some(s) = ctx.strings.get(t.key) {
            let units: Vec<u16> = s.encode_utf16().collect();
            let units = if e.flags & flag::WRAP != 0 { wrap_text(ctx.fonts[usize::from(t.font == 1)], &units, e.scale[0], e.size[0]) } else { units };
            t.lines = split_lines(&units);
        }
        e.flags |= flag::READY;
    }

    /// The strings looked up again for every text with a key and every
    /// list box choice with one (the root's `+0x84`, after a new language).
    pub fn refresh_strings(&mut self, ctx: &Ctx) {
        for k in 0..self.elements.len() {
            match &mut self.elements[k].data {
                Data::Text(_) => self.refresh_text(ctx, k),
                Data::ListBox(l) => {
                    for item in l.items.iter_mut().filter(|i| i.key != 0) {
                        if let Some(s) = ctx.strings.get(item.key) {
                            item.text = s.encode_utf16().collect();
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// `ui_text_set_raw` (`0x3A07A0`, `0x3A07C0`): the key cleared and the
    /// text itself split into lines ([`split_lines`]) when shorter than 511
    /// characters, never wrapped (its refresh needs a key).
    pub fn set_text_raw(&mut self, k: usize, text: &str) {
        let e = &mut self.elements[k];
        if let Data::Text(t) = &mut e.data {
            t.key = 0;
            e.flags |= flag::READY;
            if text.len() + 1 < 0x200 {
                t.lines = split_lines(&text.encode_utf16().collect::<Vec<u16>>());
            }
        }
    }

    /// `ui_text_wrap`: a string given the text (its key cleared), wrapped
    /// to the box as a key's is ([`wrap_text`]) and split into lines.
    pub fn set_text_wrapped(&mut self, ctx: &Ctx, k: usize, text: &str) {
        let width = self.elements[k].size[0];
        self.set_text_wrapped_to(ctx, k, text, width);
    }

    /// The same wrapped to `width` rather than the box's.
    pub fn set_text_wrapped_to(&mut self, ctx: &Ctx, k: usize, text: &str, width: f32) {
        let e = &mut self.elements[k];
        if let Data::Text(t) = &mut e.data {
            t.key = 0;
            e.flags |= flag::READY;
            let units: Vec<u16> = text.encode_utf16().collect();
            let units = wrap_text(ctx.fonts[usize::from(t.font == 1)], &units, e.scale[0], width);
            t.lines = split_lines(&units);
        }
    }

    /// `ui_screen_play_thread` (`0x39C3C0`): a thread from a frame; unless
    /// alongside, the main thread is stopped and this one is main.
    pub fn play(&mut self, frame: u16, alongside: bool) {
        self.play_id(frame, alongside);
    }

    /// The same, giving the thread's id.
    pub fn play_id(&mut self, frame: u16, alongside: bool) -> u32 {
        if !alongside {
            for t in self.threads.iter_mut().filter(|t| t.main && t.alive) {
                t.alive = false;
            }
        }
        let id = self.next_thread;
        self.next_thread += 1;
        self.threads.push(Thread { frame, last: 0xFFFF, end: 0xFFFF, step: 1, alive: true, main: !alongside, id });
        id
    }

    /// A thread by its id, while it lives.
    pub fn thread_mut(&mut self, id: u32) -> Option<&mut Thread> {
        self.threads.iter_mut().find(|t| t.id == id && t.alive)
    }

    /// `0x39C370`: a thread from a frame as the main one.
    pub fn play_main(&mut self, frame: u16) {
        self.play(frame, false);
    }

    /// `ui_screen_find_thread` (`0x39C2C8`): the frame of a label.
    pub fn labelled(&self, name: &str) -> Option<u16> {
        let h = name_hash(name);
        self.frames.iter().find(|f| f.label == h).map(|f| f.frame)
    }

    /// `ui_screen_tick` (`0x39D2C8`): each thread not at rest steps (one
    /// started by a command runs the same tick); a stopped one goes; then
    /// every element's anim follows the main thread's frame (or the first
    /// thread's).
    pub fn tick(&mut self, ctx: &Ctx, owner: &mut dyn Owner) -> Vec<StateEvent> {
        let mut events = Vec::new();
        let mut i = 0;
        while i < self.threads.len() {
            let t = self.threads[i];
            if t.alive && t.frame != t.last {
                self.step_thread(ctx, owner, i, &mut events);
            }
            i += 1;
        }
        self.threads.retain(|t| t.alive);
        let frame = self.threads.iter().find(|t| t.main).or(self.threads.first()).map_or(0xFFFF, |t| t.frame);
        self.tick_element(ctx, 0, frame);
        events
    }

    /// `ui_thread_step` (`0x39C4C8`).
    fn step_thread(&mut self, ctx: &Ctx, owner: &mut dyn Owner, i: usize, events: &mut Vec<StateEvent>) {
        let t = &mut self.threads[i];
        let now = t.frame;
        t.last = now;
        if t.end == 0xFFFF || (t.step > 0 && now < t.end) || (t.step < 0 && t.end < now) {
            t.frame = now.wrapping_add_signed(i16::from(t.step));
        }
        let Some(f) = self.frames.iter().position(|f| f.frame == now) else { return };
        for c in self.frames[f].commands.clone() {
            match c {
                Command::Stop => self.threads[i].alive = false,
                Command::Goto(label) => {
                    if let Some(to) = self.frames.iter().find(|f| f.label == label).map(|f| f.frame) {
                        self.threads[i].frame = to;
                    }
                }
                Command::Start(label) => {
                    if let Some(to) = self.frames.iter().find(|f| f.label == label).map(|f| f.frame) {
                        self.play(to, true);
                    }
                }
                Command::Animate { anim, object, mode } => {
                    if let (Some(k), Some(a)) = (self.find(object), ctx.lui.anims.iter().position(|a| a.id == anim)) {
                        self.attach(ctx, k, a, mode, now);
                    }
                }
                Command::Set { object, values } => {
                    if let Some(k) = self.find(object) {
                        self.elements[k].anim = None;
                        for (ch, v) in values {
                            self.command(k, ch, f32::from(v));
                        }
                    }
                }
                Command::Event(name) => events.push(StateEvent::Named(name)),
                Command::End => {
                    self.threads[i].alive = false;
                    events.push(StateEvent::Close);
                }
                Command::Running => events.push(StateEvent::Running),
                Command::Leave => {
                    self.activate(ctx, owner, 0, false);
                    events.push(StateEvent::Leave);
                }
                Command::Nothing(_) => {}
            }
        }
    }

    /// An anim found by its id (`ui_anim_new_by_id`, `0x396C90`: the id is
    /// its name's hash) put on an element in a mode (`0x39F818`, from frame
    /// 0); nothing when there's no such anim.
    pub fn animate(&mut self, ctx: &Ctx, k: usize, id: u32, mode: u8) {
        if let Some(a) = ctx.lui.anims.iter().position(|a| a.id == id) {
            self.attach(ctx, k, a, mode, 0);
        }
    }

    /// `0x39F888`: the element's anim destroyed (`+0x0C` cleared), what it
    /// last applied kept.
    pub fn stop_anim(&mut self, k: usize) {
        self.elements[k].anim = None;
    }

    /// `0x39F818`: an anim put on an element in a mode from a frame
    /// (`0x396FB8`: mode 0 keeps the frame it started on, mode 2 runs from
    /// its end).
    fn attach(&mut self, ctx: &Ctx, k: usize, anim: usize, mode: u8, start: u16) {
        let frames = ctx.lui.anims[anim].frames;
        let e = &mut self.elements[k];
        // A new instance each time (`ui_anim_init`: last and start unset).
        e.mode = mode;
        let a = e.anim.insert(AnimState { anim, last: -1, frame: 0, start: 0xFFFF, back: false });
        if mode & 7 == 0 {
            a.start = start;
        }
        if mode & 7 == 2 {
            a.back = true;
            a.frame = frames as i16 - 1;
        } else {
            a.frame = 0;
            a.back = false;
        }
    }

    /// The element's tick (vtable `+0x9C`; the group's `0x398460` its
    /// children first): its anim applied at the thread's frame, then
    /// advanced.
    fn tick_element(&mut self, ctx: &Ctx, k: usize, frame: u16) {
        for c in self.elements[k].children.clone() {
            self.tick_element(ctx, c, frame);
        }
        let mode = self.elements[k].mode;
        let Some(mut a) = self.elements[k].anim.clone() else { return };
        let anim = &ctx.lui.anims[a.anim];
        // `ui_anim_apply` (`0x397130`).
        let mut apply = true;
        if mode & 7 == 0 && a.start != 0xFFFF {
            if frame < a.start || a.frame as i32 == i32::from(frame - a.start) as i16 as i32 {
                apply = false;
            } else {
                a.frame = (frame - a.start) as i16;
            }
        }
        if apply && a.last != a.frame {
            if (a.frame as u16) < anim.frames {
                for ch in &anim.channels {
                    self.set_channel(k, ch.id, ch.value(i32::from(a.frame as u16)));
                }
            }
            a.last = a.frame;
        }
        // `ui_anim_advance` (`0x397000`).
        let n = anim.frames as i16;
        match mode & 7 {
            1 => {
                a.frame += 1;
                if n <= a.frame {
                    a.frame = if mode & 8 == 0 { n - 1 } else { 0 };
                }
            }
            2 => {
                a.frame -= 1;
                if a.frame < 0 {
                    a.frame = if mode & 8 == 0 { 0 } else { n - 1 };
                }
            }
            3 => {
                a.frame += if a.back { -1 } else { 1 };
                if !a.back && n <= a.frame {
                    a.back = true;
                    a.frame = n - 1;
                } else if a.back && a.frame < 0 {
                    a.frame = 0;
                    a.back = false;
                }
            }
            _ => {}
        }
        self.elements[k].anim = Some(a);
    }

    /// `ui_element_set_channel` (`0x39FB98`) and the vector's (`0x3A3220`):
    /// an anim's value to the element.
    pub fn set_channel(&mut self, k: usize, id: u16, v: f32) {
        let e = &mut self.elements[k];
        if let Data::Vector(vec) = &mut e.data {
            if vec.points.is_empty() {
                return;
            }
            if id >= 0x15 {
                let (i, field) = (usize::from((id - 0x15) / 9), (id - 0x15) % 9);
                if i < vec.points.len() {
                    match field {
                        0..=2 => vec.points[i][usize::from(field)] = v,
                        5..=8 => vec.colours[i][usize::from(field - 5)] = v,
                        _ => {}
                    }
                }
                return;
            }
        }
        base_channel(e, id, v, true);
    }

    /// The command 0x21's values (vtable `+0x6C`: the base's `0x39FCA8`, the
    /// vector's `0x3A3358`, which sets no turns).
    pub fn command(&mut self, k: usize, id: i16, v: f32) {
        let e = &mut self.elements[k];
        if let Data::Vector(vec) = &mut e.data {
            if vec.points.is_empty() {
                return;
            }
            if id >= 0x15 {
                let (i, field) = (((id - 0x15) / 9) as usize, (id - 0x15) % 9);
                if i < vec.points.len() {
                    match field {
                        0..=2 => vec.points[i][field as usize] = v,
                        5..=8 => vec.colours[i][(field - 5) as usize] = v,
                        _ => {}
                    }
                }
                return;
            }
            base_channel(e, id as u16, v, false);
            return;
        }
        if (0..0x11).contains(&id) {
            base_channel(e, id as u16, v, true);
        }
    }

    /// Activation (vtable `+0x3C`): the base sets bit 4; a group passes it
    /// to its children (`0x398188`) first; a menu focuses its item
    /// (`0x39A478`).
    pub fn activate(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize, on: bool) {
        match self.elements[k].kind {
            GROUP => {
                for c in self.elements[k].children.clone() {
                    self.activate(ctx, owner, c, on);
                }
                self.elements[k].set(flag::ACTIVE, on);
            }
            MENU => self.menu_activate(ctx, owner, k, on),
            // `0x39B728`: bit 4, the label (de)activated, the value's
            // event-0 (or event-1) thread alongside, it (de)activated and
            // the state told 1 (or 2) of the value.
            PAIR => {
                self.elements[k].set(flag::ACTIVE, on);
                let Data::Pair(p) = self.elements[k].data.clone() else { return };
                if let Some(l) = p.label {
                    self.activate(ctx, owner, l, on);
                }
                if let Some(v) = p.value {
                    if let Some(fr) = self.event_frame(v, usize::from(!on)) {
                        self.play(fr, true);
                    }
                    self.activate(ctx, owner, v, on);
                    owner.element_event(ctx, self, v, if on { 1 } else { 2 });
                }
            }
            _ => self.elements[k].set(flag::ACTIVE, on),
        }
    }

    /// The thread frame of an element's event (`0x39FAC8`), if any.
    pub fn event_frame(&self, k: usize, n: usize) -> Option<u16> {
        self.elements[k].events.get(n).copied().filter(|&f| f != 0xFFFF)
    }

    pub(crate) fn menu(&self, k: usize) -> &Menu {
        match &self.elements[k].data {
            Data::Menu(m) => m,
            _ => unreachable!("not a menu"),
        }
    }

    pub(crate) fn menu_mut(&mut self, k: usize) -> &mut Menu {
        match &mut self.elements[k].data {
            Data::Menu(m) => m,
            _ => unreachable!("not a menu"),
        }
    }

    /// `0x39A478`: the menu (de)activated: off, its focused item's event-1
    /// thread, the item deactivated and the state told it lost the focus
    /// (2); on, the waiting selection taken, else the focus given again or
    /// the first item that may be selected.
    fn menu_activate(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize, on: bool) {
        self.elements[k].set(flag::ACTIVE, on);
        let m = self.menu(k).clone();
        if !on {
            if let Some(f) = m.focus {
                if let Some(fr) = self.event_frame(f, 1) {
                    self.play(fr, true);
                }
                self.elements[f].set(flag::ACTIVE, false);
                owner.element_event(ctx, self, f, 2);
            }
        } else if m.pending == 0xFF {
            match m.focus {
                // `0x39B300`: the first item it may stop on.
                None => {
                    let first = self.menu_first(ctx, owner, k, 0xFF).unwrap_or(0);
                    self.menu_select(ctx, owner, k, first);
                }
                Some(f) if !self.elements[f].is(flag::ACTIVE) => {
                    if let Some(fr) = self.event_frame(f, 0) {
                        self.play(fr, true);
                    }
                    self.elements[f].set(flag::ACTIVE, true);
                    owner.element_event(ctx, self, f, 1);
                }
                _ => {}
            }
        } else {
            self.menu_select(ctx, owner, k, m.pending);
        }
    }

    /// `0x39B4B0`: an item selected; while the menu (or its state) isn't
    /// active, kept for later (`+0xA4`).
    pub fn menu_select(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize, i: u8) {
        if !self.elements[k].is(flag::ACTIVE) {
            self.menu_mut(k).pending = i;
            return;
        }
        let m = self.menu_mut(k);
        m.selected = i;
        if usize::from(i) >= usize::from(m.first) + usize::from(m.shown) {
            m.first = i + 1 - m.shown;
        } else if i < m.first {
            m.first = i;
        }
        let first = m.first;
        let item = self.elements[k].children[usize::from(i - first)];
        self.menu_focus(ctx, owner, k, item, true);
    }

    /// `0x39A888`: the focus moved: the old item's event-1 thread, it
    /// deactivated and told (2); the new one told (1), activated and its
    /// event-0 thread played (alongside, else as the main thread).
    fn menu_focus(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize, item: usize, alongside: bool) {
        self.menu_mut(k).pending = 0xFF;
        if let Some(f) = self.menu(k).focus
            && self.elements[f].is(flag::ACTIVE)
        {
            if let Some(fr) = self.event_frame(f, 1) {
                self.play(fr, true);
            }
            self.elements[f].set(flag::ACTIVE, false);
            owner.element_event(ctx, self, f, 2);
        }
        self.menu_mut(k).focus = Some(item);
        owner.element_event(ctx, self, item, 1);
        self.elements[item].set(flag::ACTIVE, true);
        if let Some(fr) = self.event_frame(item, 0) {
            if alongside {
                self.play(fr, true);
            } else {
                self.play_main(fr);
            }
        }
    }

    /// Whether the menu may stop on item `i`: not passed over, or, with
    /// `+0x90` bit 2 (a list the state keeps, `0x39B2B0`), the state's
    /// answer to 1 (`+0xA4`).
    fn may_stop(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize, i: u8) -> bool {
        if self.menu(k).flags & 4 != 0 {
            owner.menu_ask(ctx, self, k, 1, i) != 0
        } else {
            !self.elements[self.elements[k].children[usize::from(i)]].is(flag::SKIP)
        }
    }

    /// The memory card base's `+0x15C` (`0x1D92A0`) on a menu: its focused
    /// item selected again, or with none focused or the focused one passed
    /// over the first it may stop on (none: item 0). Selecting refocuses
    /// (`ui_menu_select` always calls `ui_menu_focus`: the item's threads
    /// and events again). The item.
    pub fn menu_keep(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize) -> u8 {
        let m = self.menu(k).clone();
        let mut i = m.selected;
        if m.focus.is_none_or(|f| self.elements[f].is(flag::SKIP)) {
            i = self.menu_first(ctx, owner, k, 0).unwrap_or(0xFF);
        }
        let i = if i == 0xFF { 0 } else { i };
        self.menu_select(ctx, owner, k, i);
        i
    }

    /// `0x39B300`: the first item it may stop on from `from`, if any.
    fn menu_first(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize, from: u8) -> Option<u8> {
        let from = if from == 0xFF { 0 } else { from };
        (from..self.menu(k).count).find(|&i| self.may_stop(ctx, owner, k, i))
    }

    /// The next item it may stop on (`0x39A6A0`), wrapping round only with
    /// the wrap bit; the same one when there's none.
    fn menu_next(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize) -> u8 {
        let m = self.menu(k).clone();
        let mut i = m.selected.wrapping_add(1);
        for _ in 0..=m.count {
            if i < m.count {
                if self.may_stop(ctx, owner, k, i) {
                    return i;
                }
                i += 1;
            } else {
                i = 0;
                if !self.elements[k].is(flag::WRAP) {
                    return m.selected;
                }
            }
        }
        0
    }

    /// The one before (`0x39A798`).
    fn menu_prev(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize) -> u8 {
        let m = self.menu(k).clone();
        let mut i = m.selected as i32;
        for _ in 0..=m.count {
            i -= 1;
            if i == -1 {
                if !self.elements[k].is(flag::WRAP) {
                    return m.selected;
                }
                i = i32::from(m.count);
            } else if self.may_stop(ctx, owner, k, i as u8) {
                return i as u8;
            }
        }
        0
    }

    /// `0x39B2B0`: a menu over a list its state keeps: `count` items, the
    /// first selected and shown, as many shown as it has children, and the
    /// state asked which it may stop on (`+0x90` bit 2).
    pub fn menu_set_count(&mut self, k: usize, count: u8) {
        let shown = self.elements[k].children.len() as u8;
        let m = self.menu_mut(k);
        m.selected = 0;
        m.count = count;
        m.flags |= 4;
        m.shown = shown;
        m.first = 0;
    }

    /// `0x39A9E8`: the selection changed from `old`: the shown window moved
    /// and the new item focused.
    fn menu_moved(&mut self, ctx: &Ctx, owner: &mut dyn Owner, k: usize, old: u8) -> bool {
        let m = self.menu(k).clone();
        if old == m.selected {
            return false;
        }
        // The window scrolled: the state asked 2 (up) or 3 (down) with the
        // item or the new first, then 4 with the first (a state keeping the
        // list shows it from there).
        let mut at = i32::from(m.selected) - i32::from(m.first);
        if at < 0 {
            self.menu_mut(k).first = m.selected;
            owner.menu_ask(ctx, self, k, 2, m.selected);
            owner.menu_ask(ctx, self, k, 4, m.selected);
            at = 0;
        } else if i32::from(m.shown) <= at {
            let first = m.selected + 1 - m.shown;
            self.menu_mut(k).first = first;
            owner.menu_ask(ctx, self, k, 3, first);
            owner.menu_ask(ctx, self, k, 4, first);
            at = i32::from(m.shown) - 1;
        }
        let item = self.elements[k].children[at as usize];
        let alongside = m.flags & 1 != 0;
        self.menu_focus(ctx, owner, k, item, alongside);
        let first = self.menu(k).first;
        owner.menu_ask(ctx, self, k, 5, first);
        true
    }

    /// Draws the screen: its root's visible children at (0, 0). A text with
    /// no lines or a stale string is refreshed first, as its draw does
    /// (`0x3A0138`), so it wraps to its box as the threads have set it.
    pub fn draw(&mut self, ctx: &Ctx, out: &mut Output) {
        self.draw_element(ctx, 0, [0.0, 0.0], out);
    }

    fn draw_element(&mut self, ctx: &Ctx, k: usize, at: [f32; 2], out: &mut Output) {
        if let Data::Text(t) = &self.elements[k].data
            && (t.lines.is_empty() || !self.elements[k].is(flag::READY))
        {
            self.refresh_text(ctx, k);
        }
        // The scrolling text's draw (`0x3A10D8`): refreshed while its string
        // isn't in place; the lines from the first shown, as many as the box
        // takes, each placed by the alignment, 3 pixels apart (the chosen
        // line in `+0xA8`'s colour, never here: nothing sets bit 0).
        if let Data::ScrollText(_) = &self.elements[k].data {
            if !self.elements[k].is(flag::READY) {
                self.scroll_refresh(ctx, k);
            }
            let shown = self.scroll_shown(ctx, k).max(0) as usize;
            let e = &self.elements[k];
            if let Data::ScrollText(t) = &e.data {
                let from = usize::from(t.first).min(t.lines.len());
                let to = (from + shown).min(t.lines.len());
                draw_lines(ctx, e, t.font, t.shadow, e.argb, &t.lines[from..to], at, out);
            }
            return;
        }
        // The group's draw (`0x3983B8`) and the menu's (`0x39B1F0`): each
        // visible child at the offset plus its own place.
        if let Data::Group | Data::Menu(_) = self.elements[k].data {
            let at = [at[0] + self.elements[k].pos[0], at[1] + self.elements[k].pos[1]];
            for i in 0..self.elements[k].children.len() {
                let c = self.elements[k].children[i];
                if self.elements[c].is(flag::VISIBLE) {
                    self.draw_element(ctx, c, at, out);
                }
            }
            return;
        }
        // The progress bar's draw (`0x39BE50`, only with both children) and
        // the pair's (`0x39BC80`): its children at the offset plus its own
        // place, drawn or not.
        let children = match &self.elements[k].data {
            Data::Progress(Progress { back: Some(b), bar: Some(r), .. }) => vec![*b, *r],
            Data::Progress(_) => Vec::new(),
            // The slider's draw (`ui_slider_draw`, `0x39DC80`, only with
            // both children): the track at the offset plus its own place,
            // then the knob put along it, (the track's width − the knob's)
            // ÷ (steps − 1) × the value from the track's x, kept in the
            // knob's place.
            Data::Slider(Slider {
                track: Some(t),
                knob: Some(n),
                value,
                max,
            }) => {
                let (t, n, value, max) = (*t, *n, *value, *max);
                let at = [at[0] + self.elements[k].pos[0], at[1] + self.elements[k].pos[1]];
                self.draw_element(ctx, t, at, out);
                let (tw, nw) = (self.size_of(t, [0.0; 2])[0], self.size_of(n, [0.0; 2])[0]);
                self.elements[n].pos[0] = self.elements[t].pos[0] + (tw - nw) / (max as f32 - 1.0) * value as f32;
                self.draw_element(ctx, n, at, out);
                return;
            }
            Data::Slider(_) => Vec::new(),
            Data::Pair(p) => p.label.into_iter().chain(p.value).collect(),
            _ => {
                let e = &self.elements[k];
                match &e.data {
                    Data::Icon(i) => draw_icon(e, i, at, out),
                    Data::Text(t) => draw_text(ctx, e, t, at, out),
                    Data::Vector(v) => draw_vector(e, v, at, out),
                    Data::ListBox(l) => draw_list_box(ctx, e, l, at, out),
                    _ => {}
                }
                return;
            }
        };
        let at = [at[0] + self.elements[k].pos[0], at[1] + self.elements[k].pos[1]];
        for c in children {
            self.draw_element(ctx, c, at, out);
        }
    }

    /// `0x39BF78`: a progress bar's value: the bar's box (vtable `+0xAC`,
    /// `0x3A4800`) made the back's (`+0xA4`, `0x3A47E0`) with its width,
    /// or its height when the bar runs down (flag bit 0), × value ÷ the
    /// maximum; nothing without a bar or with a maximum of 0.
    pub fn progress_set(&mut self, k: usize, value: i32) {
        let down = self.elements[k].is(flag::DOWN);
        let Data::Progress(p) = &mut self.elements[k].data else { return };
        p.value = value;
        let (back, bar, max) = (p.back, p.bar, p.max);
        // The default a size starts from (`0x4FEAD8`, bss: zero).
        let mut size = back.map_or([0.0; 2], |b| self.size_of(b, [0.0; 2]));
        let (Some(bar), true) = (bar, max != 0) else { return };
        let i = usize::from(down);
        size[i] *= value as f32 / max as f32;
        self.set_size(bar, size);
    }

    /// An element's size (vtable `+0xA4`): its box (`0x3A47E0`); a vector's
    /// (`0x3A38C0`) the extent of its points across x and y (from ±1000),
    /// or `default` without points.
    pub fn size_of(&self, k: usize, default: [f32; 2]) -> [f32; 2] {
        match &self.elements[k].data {
            Data::Vector(v) if v.points.is_empty() => default,
            Data::Vector(v) => {
                let (mut lo, mut hi) = ([1000.0f32; 2], [-1000.0f32; 2]);
                for p in &v.points {
                    for a in 0..2 {
                        if p[a] < lo[a] {
                            lo[a] = p[a];
                        }
                        if hi[a] < p[a] {
                            hi[a] = p[a];
                        }
                    }
                }
                [hi[0] - lo[0], hi[1] - lo[1]]
            }
            _ => self.elements[k].size,
        }
    }

    /// An element's size set (vtable `+0xAC`): its box (`0x3A4800`); a
    /// vector of four points (`0x3A3988`) also made the rectangle of that
    /// size from its first point (the second across, the third across and
    /// down, the fourth down).
    pub fn set_size(&mut self, k: usize, size: [f32; 2]) {
        let e = &mut self.elements[k];
        if let Data::Vector(v) = &mut e.data
            && v.points.len() == 4
        {
            let p0 = v.points[0];
            v.points[1] = [p0[0] + size[0], p0[1], p0[2]];
            v.points[2] = [p0[0] + size[0], p0[1] + size[1], p0[2]];
            v.points[3] = [p0[0], p0[1] + size[1], p0[2]];
        }
        e.size = size;
    }

    /// An icon made by a state rather than its screen's records
    /// (`ui_element_new` with the icon's vtable `0x494418`, as the session
    /// overlay's markers are): the flags at first (0x1204B) with bits 8–12
    /// the layer field given, its texture by name (`0x399280`), its place
    /// and box (vtable `+0xAC`, `0x3A4800`: `+0x60`–`+0x68`), hidden, and
    /// pushed last onto the root's list (`uilist_push_back` on the screen's
    /// `+0xB4`). Its index.
    pub fn add_icon(&mut self, ctx: &Ctx, texture: &str, pos: [f32; 3], size: [f32; 2], layer: u32) -> usize {
        let icon = Icon { flags: 0, loaded: None, texture: ctx.lui.texture(texture).copied() };
        let mut e = Element::new(ICON, 0, Data::Icon(icon));
        e.flags = (e.flags & !0x1F00) | ((layer & 0x1F) << 8);
        e.pos = pos;
        e.size = size;
        e.set(flag::VISIBLE, false);
        e.parent = Some(0);
        let k = self.elements.len();
        self.elements.push(e);
        self.elements[0].children.push(k);
        k
    }

    /// The `online` mod's (`crate::online_map`, not the game's): a copy of
    /// element `k` and its children, pushed last onto the root (hashless,
    /// so a name still finds the original). Its index.
    pub fn clone_tree(&mut self, k: usize) -> usize {
        let at = self.copy_tree(k, Some(0));
        self.elements[0].children.push(at);
        at
    }

    fn copy_tree(&mut self, k: usize, parent: Option<usize>) -> usize {
        let mut e = self.elements[k].clone();
        e.hash = 0;
        e.parent = parent;
        e.children = Vec::new();
        e.anim = None;
        let at = self.elements.len();
        self.elements.push(e);
        for c in self.elements[k].children.clone() {
            let n = self.copy_tree(c, Some(at));
            self.elements[at].children.push(n);
        }
        at
    }

    /// The `online` mod's: an element's box on screen (left, top, right,
    /// bottom), from its place and its parents' by its alignment; a text's
    /// by its string.
    pub fn bounds(&mut self, ctx: &Ctx, k: usize) -> [f32; 4] {
        let size = match self.elements[k].data {
            Data::Text(_) => self.text_size(ctx, k),
            _ => self.size_of(k, self.elements[k].size),
        };
        let w = self.world_pos(k);
        let p = align(&self.elements[k], [w[0], w[1]], size);
        [p[0], p[1], p[0] + size[0], p[1] + size[1]]
    }

    /// A slider's steps and value (`+0x78`, `+0x74`), as a state's setup
    /// writes them.
    pub fn slider_set(&mut self, k: usize, max: i32, value: i32) {
        if let Data::Slider(s) = &mut self.elements[k].data {
            (s.max, s.value) = (max, value);
        }
    }

    /// A slider's value (`+0x74`); 0 for anything else.
    pub fn slider_value(&self, k: usize) -> i32 {
        match &self.elements[k].data {
            Data::Slider(s) => s.value,
            _ => 0,
        }
    }

    /// A progress bar's maximum (`+0x80`, which its owner sets).
    pub fn progress_set_max(&mut self, k: usize, max: i32) {
        if let Data::Progress(p) = &mut self.elements[k].data {
            p.max = max;
        }
    }

    /// Drawn or not (vtable `+0x4C`): the base sets bit 6; a pair
    /// (`0x39B6A0`) also its two children.
    pub fn set_drawn(&mut self, k: usize, on: bool) {
        self.elements[k].set(flag::VISIBLE, on);
        if let Data::Pair(p) = &self.elements[k].data {
            for c in p.label.into_iter().chain(p.value) {
                self.elements[c].set(flag::VISIBLE, on);
            }
        }
    }

    fn list(&mut self, k: usize) -> Option<&mut ListBox> {
        match &mut self.elements[k].data {
            Data::ListBox(l) => Some(l),
            _ => None,
        }
    }

    /// `0x39A1C0`: the choices dropped (with `+0x74` bit 4 only the first's
    /// string freed) and the first selected.
    pub fn list_clear(&mut self, k: usize) {
        if let Some(l) = self.list(k) {
            l.items.clear();
            l.selected = 0;
        }
    }

    /// `0x39A0B8`: a choice by a string key and its value. The key's
    /// string is looked up now; without one the count still rises and the
    /// choice is left blank.
    pub fn list_add_key(&mut self, ctx: &Ctx, k: usize, key: u32, value: i32) {
        let text = ctx.strings.get(key).map(|s| s.encode_utf16().collect());
        if let Some(l) = self.list(k) {
            match text {
                Some(text) => l.items.push(ListItem { key, text, value }),
                None => l.items.push(ListItem { key: 0, text: Vec::new(), value: 0 }),
            }
        }
    }

    /// `0x399F48`: a choice by an ASCII string (widened) and its value.
    pub fn list_add_raw(&mut self, k: usize, text: &str, value: i32) {
        if let Some(l) = self.list(k) {
            l.items.push(ListItem { key: 0, text: text.encode_utf16().collect(), value });
        }
    }

    /// `0x39A2B8`: the index of the first choice with this value.
    pub fn list_find(&mut self, k: usize, value: i32) -> Option<u8> {
        self.list(k)?.items.iter().position(|i| i.value == value).map(|i| i as u8)
    }

    /// `0x39A2F8`: a choice selected when there is one.
    pub fn list_select(&mut self, k: usize, i: u8) {
        if let Some(l) = self.list(k)
            && usize::from(i) < l.items.len()
        {
            l.selected = i;
        }
    }

    /// `0x39A288`: the selected choice's value (0 past the last).
    pub fn list_value(&mut self, k: usize) -> i32 {
        self.list(k).and_then(|l| l.items.get(usize::from(l.selected)).map(|i| i.value)).unwrap_or(0)
    }

    /// Greyed (a text's vtable `+0xCC`, `0x3A59F8`; a list box's `+0xC4`,
    /// `0x3A5258`): drawn in [`GREYED`] while passed over.
    /// A text's greyed colour (its `+0x88`).
    pub fn set_greyed_argb(&mut self, k: usize, argb: [f32; 4]) {
        if let Data::Text(t) = &mut self.elements[k].data {
            t.greyed_argb = argb;
        }
    }

    pub fn set_greyed(&mut self, k: usize, on: bool) {
        match &mut self.elements[k].data {
            Data::Text(t) => t.greyed = on,
            Data::ListBox(l) => l.greyed = on,
            _ => {}
        }
    }
}

/// The base channels (`ui_element_set_channel`; the vector's command sets no
/// turns).
fn base_channel(e: &mut Element, id: u16, v: f32, turns: bool) {
    match id {
        0 => e.pos[0] = v,
        1 => e.pos[1] = v,
        3..=5 if turns => e.angles[usize::from(id - 3)] = v * DEGREE,
        6 => e.size[0] = v,
        7 => e.size[1] = v,
        9 => e.scale[0] = v * PER_CENT,
        10 => e.scale[1] = v * PER_CENT,
        12 => e.flags = (e.flags & 0xFFF8_1FFF) | (((v as i32) as u32 & 0x3F) << 13),
        13..=16 => e.argb[usize::from(id - 13)] = v * BYTE,
        _ => {}
    }
}

/// `0x39FA08`: a box's top-left from its anchor by the element's alignment
/// (flags bits 13–18): bit 13 top (else bit 15 bottom, else centred), bit
/// 16 left (else bit 18 right, else centred).
fn align(e: &Element, pos: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let a = e.flags >> 13;
    let mut p = pos;
    if a & 1 == 0 {
        p[1] -= if a & 4 == 0 { size[1] * 0.5 } else { size[1] };
    }
    if a & 8 == 0 {
        p[0] -= if a & 0x20 != 0 { size[0] } else { size[0] * 0.5 };
    }
    p
}

/// What the screens draw, in the order drawn (which breaks ties between
/// equal layers).
#[derive(Debug, Default)]
pub struct Output {
    pub items: Vec<Item>,
    /// Where the movie player's picture is drawn among them: the items
    /// drawn before it (`cFEStateVideoPlayer`'s draw, `0x1D24B0`, shows the
    /// frame before its own screens; none when no player state is drawn).
    pub movie: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Item {
    /// A glyph (axis-aligned).
    Quad(Quad),
    /// An icon or a vector.
    Prim(Prim),
}

impl Output {
    pub fn quads(&self) -> impl Iterator<Item = &Quad> {
        self.items.iter().filter_map(|i| if let Item::Quad(q) = i { Some(q) } else { None })
    }

    pub fn prims(&self) -> impl Iterator<Item = &Prim> {
        self.items.iter().filter_map(|i| if let Item::Prim(p) = i { Some(p) } else { None })
    }

    /// Everything drawn, through the renderer's screen window
    /// ([`crate::draw::window_quad`]): `ui_engine_draw` draws the overlays
    /// through the same viewport as the HUD.
    pub fn through_window(&mut self, top: f32, height: f32) {
        for i in &mut self.items {
            match i {
                Item::Quad(q) => crate::draw::window_quad(top, height, q),
                Item::Prim(p) => crate::draw::window_prim(top, height, p),
            }
        }
    }
}

/// A rotation about an axis (the angle-axis matrix `0x31B918` feeds).
fn turn(m: [[f32; 3]; 3], axis: usize, angle: f32) -> [[f32; 3]; 3] {
    let (s, c) = angle.sin_cos();
    let mut r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    r[i][i] = c;
    r[j][j] = c;
    r[i][j] = -s;
    r[j][i] = s;
    let mut out = [[0.0; 3]; 3];
    for (a, row) in out.iter_mut().enumerate() {
        for (b, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|t| m[a][t] * r[t][b]).sum();
        }
    }
    out
}

/// The icon's draw (`0x3985C8`): its texture's corners (flipped, turned a
/// quarter as its flags say) over its box (its size × its scale, placed by
/// its alignment at its place plus the offset), turned in 3D about its own
/// place by its angles x, y, z, in its colour, at its layer.
fn draw_icon(e: &Element, icon: &Icon, at: [f32; 2], out: &mut Output) {
    let (source, mut uv) = match (&icon.texture, icon.loaded) {
        (Some(t), _) => (Source::Overlay(t.image), [[t.uv[0], t.uv[1]], [t.uv[2], t.uv[1]], [t.uv[0], t.uv[3]], [t.uv[2], t.uv[3]]]),
        // `+0x7C` none: `+0x78`'s texture over the whole of it, else none
        // (page 0xFFFF).
        (None, Some(id)) => (Source::Loaded(id), [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]),
        (None, None) => (Source::Solid, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]),
    };
    // Bit 1: each pair across swapped (`0x3985B0`).
    if icon.flags & 2 != 0 {
        uv.swap(0, 1);
        uv.swap(2, 3);
    }
    // Bits 2–3: the corners turned a quarter each (top-left takes the
    // bottom-left's, and round).
    for _ in 0..((icon.flags >> 2) & 3) {
        uv = [uv[2], uv[0], uv[3], uv[1]];
    }
    let size = [e.size[0] * e.scale[0], e.size[1] * e.scale[1]];
    let p = align(e, [e.pos[0], e.pos[1]], size);
    let p = [p[0] + at[0], p[1] + at[1]];
    let mut m = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for axis in 0..3 {
        if e.angles[axis] != 0.0 {
            m = turn(m, axis, e.angles[axis]);
        }
    }
    let corner = |x: f32, y: f32| {
        let d = [x - e.pos[0], y - e.pos[1], 0.0 - e.pos[2]];
        let r: [f32; 3] = std::array::from_fn(|i| (0..3).map(|j| m[i][j] * d[j]).sum());
        [r[0] + e.pos[0], r[1] + e.pos[1]]
    };
    let corners = [corner(p[0], p[1]), corner(p[0] + size[0], p[1]), corner(p[0], p[1] + size[1]), corner(p[0] + size[0], p[1] + size[1])];
    let rgba = [e.argb[1], e.argb[2], e.argb[3], e.argb[0]];
    let v = |i: usize| Vertex { pos: corners[i], uv: uv[i], rgba };
    out.items.push(Item::Prim(Prim { source, verts: vec![v(0), v(1), v(2), v(1), v(3), v(2)], layer: e.layer() }));
}

/// The text's draw (`0x3A0138`): each line in its font at the element's
/// scale, its box (the line's measure by the font's line height × the
/// scale) placed by its alignment at its place plus the offset; lines 3
/// pixels apart; in its colour, with its shadow.
fn draw_text(ctx: &Ctx, e: &Element, t: &Text, at: [f32; 2], out: &mut Output) {
    let argb = if e.is(flag::SKIP) && t.greyed { t.greyed_argb } else { e.argb };
    draw_lines(ctx, e, t.font, t.shadow, argb, &t.lines, at, out);
}

/// The list box's draw (`0x399A50`): nothing without choices; the selected
/// choice's string (the first's with `+0x74` bit 4) as one line of a text,
/// in its font at the element's scale, in its colour (the greyed one while
/// passed over and greyed), with its shadow; placed by its alignment at its
/// place plus the offset. (The box test with the strings' word bit 26 is
/// left out, as for the text.)
fn draw_list_box(ctx: &Ctx, e: &Element, l: &ListBox, at: [f32; 2], out: &mut Output) {
    let i = if l.first_only { 0 } else { usize::from(l.selected) };
    let Some(item) = l.items.get(i) else { return };
    let argb = if e.is(flag::SKIP) && l.greyed { GREYED } else { e.argb };
    draw_lines(ctx, e, l.font, l.shadow, argb, std::slice::from_ref(&item.text), at, out);
}

#[allow(clippy::too_many_arguments)]
fn draw_lines(ctx: &Ctx, e: &Element, font: u8, shadow_rgb: Option<[f32; 3]>, argb: [f32; 4], lines: &[Vec<u16>], at: [f32; 2], out: &mut Output) {
    if lines.is_empty() {
        return;
    }
    let font_id = if font == 1 { FontId::Hud } else { FontId::Fe };
    let font = ctx.fonts[usize::from(font == 1)];
    let scale = [e.scale[0], e.scale[1]];
    let shadow = shadow_rgb.map_or([0.0, 0.0], |_| [2.0, 2.0]);
    let layer = e.layer();
    let mut y = e.pos[1] + at[1];
    let line_h = font.line as f32 * scale[1];
    for line in lines {
        let w = font.measure_codes(line.iter().copied(), scale, shadow, false)[2];
        let p = align(e, [e.pos[0] + at[0], y], [w, line_h]);
        let (x, yy) = (p[0] + f32::from(font.origin[0]) * scale[0], p[1] + f32::from(font.origin[1]) * scale[1]);
        if let Some(sc) = shadow_rgb {
            let shadow_layer = (layer - 1).max(0);
            glyphs(font, font_id, line, [x + shadow[0], yy + shadow[1]], scale, [e.argb[0], sc[0], sc[1], sc[2]], shadow_layer, out);
        }
        glyphs(font, font_id, line, [x, yy], scale, argb, layer, out);
        y += line_h + 3.0;
    }
}

/// `gfx_draw_glyphs` for 16-bit text: colour × 204 (text at 204/255).
#[allow(clippy::too_many_arguments)]
pub(crate) fn glyphs(font: &Metrics, id: FontId, text: &[u16], at: [f32; 2], scale: [f32; 2], argb: [f32; 4], layer: i32, out: &mut Output) {
    let k = 204.0 / 255.0;
    let rgba = [argb[1] * k, argb[2] * k, argb[3] * k, argb[0]];
    let [aw, ah] = [font.atlas[0] as f32, font.atlas[1] as f32];
    for (pos, size, g) in font.layout_codes(text.iter().copied(), at[0], at[1], scale) {
        let uv = [f32::from(g.x) / aw, f32::from(g.y) / ah, (f32::from(g.x) + f32::from(g.width)) / aw, (f32::from(g.y) + f32::from(g.height)) / ah];
        out.items.push(Item::Quad(Quad { source: Source::Font(id), uv, pos, size, rgba, layer, anchor: crate::draw::CENTRE }));
    }
}

/// The vector's draw (`0x3A3548`): its points × its scale (x and y) at its
/// place plus the offset, untextured, at its layer: indexed, as triangles in
/// their colours (`0x379710`: R, G, B as given, A halved against the GS's
/// 0x80); else as a strip of its points.
/// One of the GS's pixels in the UI's 640 × 480 space (its frame 512 ×
/// 448): a line's thickness.
const LINE_PIXEL: [f32; 2] = [640.0 / 512.0, 480.0 / 448.0];

fn draw_vector(e: &Element, v: &Vector, at: [f32; 2], out: &mut Output) {
    if v.points.is_empty() {
        return;
    }
    let pos = |i: usize| [v.points[i][0] * e.scale[0] + e.pos[0] + at[0], v.points[i][1] * e.scale[1] + e.pos[1] + at[1]];
    // Indexed (`0x379710`): R, G, B as given, A halved (the GS's 0x80 is
    // 1); a strip (`gfx_draw_line_strip` `0x381610`, `0x384B20`): all four
    // halved, so its colour shows at half.
    let colour = |i: usize| {
        let c = v.colours[i];
        let rgb = if v.indexed { 1.0 } else { 0.5 };
        [(c[1] * rgb).trunc() / 255.0, (c[2] * rgb).trunc() / 255.0, (c[3] * rgb).trunc() / 255.0, (c[0] * 0.5).trunc() / 128.0]
    };
    let vert = |i: usize| Vertex { pos: pos(i), uv: [0.0, 0.0], rgba: colour(i) };
    let verts: Vec<Vertex> = if v.indexed {
        v.indices.iter().filter(|&&i| usize::from(i) < v.points.len()).map(|&i| vert(usize::from(i))).collect()
    } else {
        // A Gouraud line strip (PRIM 0x4A), not triangles: each segment a
        // line one of the GS's pixels thick (the 640 × 480 space over its
        // 512 × 448 frame), across its minor axis.
        (1..v.points.len())
            .flat_map(|i| {
                let (a, b) = (vert(i - 1), vert(i));
                let (dx, dy) = (b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]);
                let off = if dx.abs() >= dy.abs() { [0.0, LINE_PIXEL[1]] } else { [LINE_PIXEL[0], 0.0] };
                let shift = |p: &Vertex| Vertex { pos: [p.pos[0] + off[0], p.pos[1] + off[1]], ..*p };
                let (a2, b2) = (shift(&a), shift(&b));
                [a, b, b2, a, b2, a2]
            })
            .collect()
    };
    out.items.push(Item::Prim(Prim { source: Source::Solid, verts, layer: e.layer() }));
}

/// The UI input's queries the menus read (the input object's vtable,
/// `0x46CE10`; `DATA/CONFIG/INPUT.MAP`): the directions repeat while held
/// (on the first tick, 24 ticks on, then every 12), the buttons on a press.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Input {
    /// `+0x14` ids 0–3: `UIUp`, `UIDown`, `UILeft`, `UIRight`.
    pub dirs: [bool; 4],
    /// `+0x24` `UISelect` (Select), `+0x2C` `UINext` (Cross or Start),
    /// `+0x34` `UIPrevious` (Triangle), `+0x3C` `UIOption` (Square),
    /// `+0x44` `UIMisc` (Circle).
    pub select: bool,
    pub next: bool,
    pub previous: bool,
    pub option: bool,
    pub misc: bool,
    /// `+0xCC` `UIRShift1` (R1 pressed, id 0x7E) and `+0xDC` `UILShift1`
    /// (L1 pressed, id 0x80; `input_map_names` registers 0x7E–0x81 as
    /// R1, R2, L1, L2).
    pub r1: bool,
    pub l1: bool,
    /// The rider views' actions (`+0x11C`–`+0x134`, ids 0x90–0x92).
    pub cam: Cam,
    /// A USB keyboard's key waiting this tick (`+0x14C`; `feuiinput_poll`
    /// `0x180528`: one a poll, `usbkb_read_key` of keyboard 0): its code
    /// (`+0x154`) and character (`+0x15C`), each −1 for none.
    pub key: Option<(i32, i32)>,
}

/// The rider views' analogue actions (`DATA/CONFIG/INPUT.MAP`), each an
/// action's value (`input_value` `0x3206B8`); one counts as given when it
/// isn't 0 (`inputmap_test` `0x320BD0`), and any of the three counts as a
/// button for `uistate_input` (`0x180370`'s 0x90–0x92).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cam {
    /// 0x90 `UICamZoom` = L1 − R1.
    pub zoom: f32,
    /// 0x91 `UICamRotate` = RStickR − RStickL.
    pub rotate: f32,
    /// 0x92 `UICamPan` = RStickU − RStickD.
    pub pan: f32,
}

impl Cam {
    /// `fe_charselect_input` (`0x1814C0`) and `fe_charequip_input`
    /// (`0x199A70`) on a view's turn, zoom and height: the turn goes 3° a
    /// unit and is kept in [0, 360) by whole turns; the zoom −0.1 a unit,
    /// held to [0, 1]; the height −0.1 a unit, held to [−1, 1]. Whether any
    /// was given (the state took the input; the screens don't see it).
    pub fn apply(&self, turn: &mut f32, zoom: &mut f32, height: &mut f32) -> bool {
        // The two states' steps, read from gp−0x5A24, gp−0x5A20 and
        // gp−0x59A8, gp−0x59A4: all −0.1.
        const STEP: f32 = -0.1;
        let mut took = false;
        if self.rotate != 0.0 {
            let mut t = *turn + self.rotate * 3.0;
            while t >= 360.0 {
                t -= 360.0;
            }
            while t < 0.0 {
                t += 360.0;
            }
            *turn = t;
            took = true;
        }
        if self.zoom != 0.0 {
            let z = *zoom + self.zoom * STEP;
            *zoom = if z >= 0.0 { z.min(1.0) } else { 0.0 };
            took = true;
        }
        if self.pan != 0.0 {
            let h = *height + self.pan * STEP;
            *height = if h >= -1.0 { h.min(1.0) } else { -1.0 };
            took = true;
        }
        took
    }
}

/// What the state that owns a screen answers its menu with (the state's
/// `+0x9C` and `+0xA4`).
pub trait Owner {
    /// An element's event: 1 focus, 2 focus lost, 4 select button, 5
    /// chosen, 6 back, 7 option, 8 misc, 9 a list box's choice changed.
    fn element_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32);
    /// The menu's question `n` about item `index`: bits 0x100 play the
    /// item's thread, 0x01 play its sound, 0x10 the menu's.
    fn menu_query(&mut self, menu: usize, n: u32, index: u8) -> u32;
    /// The menu's question with its screen (`+0xA4`): 1 may it stop on
    /// `index` (asked with `+0x90` bit 2), 2–5 its window scrolled (4: shown
    /// from `index`), 6–9 a button (as [`Owner::menu_query`]).
    fn menu_ask(&mut self, _ctx: &Ctx, _screen: &mut Screen, menu: usize, n: u32, index: u8) -> u32 {
        self.menu_query(menu, n, index)
    }
    /// A pair's question (`+0xAC`; the base `0x3A5678`: 0x101): 0 next,
    /// 1 previous.
    fn pair_query(&mut self, _screen: &mut Screen, _pair: usize, _n: u32) -> u32 {
        0x101
    }
    /// A list box's question (`+0xB4`; the base `0x3A5680`: 0x101): 0 left,
    /// 1 right, 2 up, 3 down (the choice moved), 4 previous.
    fn list_query(&mut self, _screen: &mut Screen, _list: usize, _n: u32) -> u32 {
        0x101
    }
}

/// An element's input (vtable `+0x7C`): a pair's or a list box's own, a
/// group's or a menu's; the others take none. The sound played (0 none).
pub fn element_input(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, k: usize, input: &Input) -> Option<u32> {
    match screen.elements[k].data {
        Data::Pair(_) => pair_input(ctx, screen, owner, k, input),
        Data::ListBox(_) => list_input(ctx, screen, owner, k, input),
        Data::Slider(_) => slider_input(ctx, screen, owner, k, input),
        Data::Menu(_) => menu_input(ctx, screen, owner, k, input),
        // `0x3A0F30`, for a scrolling text that takes input (flag bit 0):
        // up and down move its lines.
        Data::ScrollText(_) if screen.elements[k].flags & 1 != 0 => screen.scroll_input(ctx, k, input.dirs[0], input.dirs[1]).then_some(0),
        // `0x3982E8`: unless passed over, each child until one takes it.
        Data::Group => {
            if screen.elements[k].is(flag::SKIP) {
                return None;
            }
            for c in screen.elements[k].children.clone() {
                if let Some(s) = element_input(ctx, screen, owner, c, input) {
                    return Some(s);
                }
            }
            None
        }
        _ => None,
    }
}

/// The answer's sound: bit 1 the element's `+0x70` (accepted), else bit
/// 0x10 its `+0x6C` (refused), else none.
fn answer_sound(e: &Element, r: u32) -> u32 {
    if r & 1 != 0 {
        e.sounds[1]
    } else if r & 0x10 != 0 {
        e.sounds[0]
    } else {
        0
    }
}

/// The pair's input (`0x39BA28`): next tells the state 5 and asks 0 (its
/// event-2 thread on 0x100), previous 6 and 1 (event 3), select 4 alone;
/// else the value's input.
fn pair_input(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, k: usize, input: &Input) -> Option<u32> {
    let (event, n, thread) = if input.next {
        (5, 0, 2)
    } else if input.previous {
        (6, 1, 3)
    } else if input.select {
        owner.element_event(ctx, screen, k, 4);
        return Some(0);
    } else {
        let Data::Pair(p) = &screen.elements[k].data else { return None };
        let v = p.value?;
        return element_input(ctx, screen, owner, v, input);
    };
    owner.element_event(ctx, screen, k, event);
    let r = owner.pair_query(screen, k, n);
    if r & 0x100 != 0
        && let Some(fr) = screen.event_frame(k, thread)
    {
        screen.play(fr, true);
    }
    Some(answer_sound(&screen.elements[k], r))
}

/// The list box's input (`0x3994C0`): nothing without choices. Across
/// (flag bit 0 clear) left takes the choice before and right the next;
/// running down, down takes the one before and up the next; at an end it
/// wraps round with flag bit 7 (set at its load). A change (a wrap
/// included) tells the state 9; then the state is asked 0–3 (left, right,
/// up, down: the event-8 or event-9 thread on 0x100; bit 1 plays sound 1
/// itself, else bit 0x10 its `+0x6C`). Else previous tells 6 and asks 4
/// (the event-3 thread).
fn list_input(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, k: usize, input: &Input) -> Option<u32> {
    let Data::ListBox(l) = &screen.elements[k].data else { return None };
    let count = l.items.len() as u8;
    if count == 0 {
        return None;
    }
    let down = screen.elements[k].is(flag::DOWN);
    let wrap = screen.elements[k].is(flag::WRAP);
    let [up, dn, left, right] = input.dirs;
    let back = (left && !down) || (dn && down);
    let forward = !back && ((right && !down) || (up && down));
    if back || forward {
        let Data::ListBox(l) = &mut screen.elements[k].data else { return None };
        let at = l.selected;
        let to = match (back, at) {
            (true, 0) if wrap => Some(count - 1),
            (true, 0) => None,
            (true, _) => Some(at - 1),
            (false, _) if at + 1 < count => Some(at + 1),
            (false, _) if wrap => Some(0),
            (false, _) => None,
        };
        if let Some(to) = to {
            l.selected = to;
            owner.element_event(ctx, screen, k, 9);
        }
        let n = match (back, down) {
            (true, false) => 0,
            (false, false) => 1,
            (false, true) => 2,
            (true, true) => 3,
        };
        let r = owner.list_query(screen, k, n);
        if r & 0x100 != 0
            && let Some(fr) = screen.event_frame(k, if back { 8 } else { 9 })
        {
            screen.play(fr, true);
        }
        return Some(if r & 1 != 0 { 1 } else { answer_sound(&screen.elements[k], r & 0x10) });
    }
    if !input.previous {
        return None;
    }
    owner.element_event(ctx, screen, k, 6);
    let r = owner.list_query(screen, k, 4);
    if r & 0x100 != 0
        && let Some(fr) = screen.event_frame(k, 3)
    {
        screen.play(fr, true);
    }
    Some(answer_sound(&screen.elements[k], r))
}

/// The slider's input (`ui_slider_input`, `0x39DB38`): left (the input's
/// `+0x9C`) takes a step down while above 0, right (`+0xA4`) a step up
/// while below the last; each plays its event thread (8, 9), tells the
/// state 9 and plays sound 1. At an end the press is taken, silent;
/// without either, not taken.
fn slider_input(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, k: usize, input: &Input) -> Option<u32> {
    let [_, _, left, right] = input.dirs;
    let Data::Slider(sl) = &mut screen.elements[k].data else {
        return None;
    };
    let (thread, step) = if left {
        if sl.value < 1 {
            return Some(0);
        }
        (8, -1)
    } else if right {
        if sl.max <= sl.value + 1 {
            return Some(0);
        }
        (9, 1)
    } else {
        return None;
    };
    if let Some(fr) = screen.event_frame(k, thread) {
        screen.play(fr, true);
    }
    if let Data::Slider(sl) = &mut screen.elements[k].data {
        sl.value += step;
    }
    owner.element_event(ctx, screen, k, 9);
    Some(1)
}

/// The menu's input (`0x39AB50`): nothing unless active and taking input
/// with a focused item; up and down (or across) move the selection, a
/// sound for it; next chooses (5), previous goes back (6), option and
/// misc and select their own. The sound played (0 none).
pub fn menu_input(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, k: usize, input: &Input) -> Option<u32> {
    let e = &screen.elements[k];
    if e.is(flag::SKIP) {
        return None;
    }
    let focus = screen.menu(k).focus?;
    if !e.is(flag::ACTIVE) {
        return None;
    }
    // The focused item first, when enabled and not passed over (its
    // `+0x7C`: a pair or a list box takes its own buttons).
    if screen.elements[focus].is(flag::ENABLED)
        && !screen.elements[focus].is(flag::SKIP)
        && let Some(sound) = element_input(ctx, screen, owner, focus, input)
    {
        return Some(sound);
    }
    let e = &screen.elements[k];
    let down = e.is(flag::DOWN);
    let m = screen.menu(k).clone();
    let pressed = |i: u8| input.dirs.get(usize::from(i)).copied().unwrap_or(false);
    let across = |i: u8| pressed(i) && !down;
    let old = m.selected;
    // The focused item's sound (`0x39FE68`).
    let sound_of = |s: &Screen, n: usize| s.elements[s.menu(k).focus.unwrap_or(focus)].sounds[n];
    let forward = across(m.right) || (pressed(m.down) && down);
    if forward || across(m.left) || (pressed(m.up) && down) {
        // The menu's own thread for the move (event 9 or 7 forward, 8 or 6
        // back), then the next or the one before.
        let n = match (forward, across(m.right), across(m.left)) {
            (true, true, _) => 9,
            (true, false, _) => 7,
            (false, _, true) => 8,
            _ => 6,
        };
        if let Some(fr) = screen.event_frame(k, n) {
            screen.play(fr, true);
        }
        let to = if forward { screen.menu_next(ctx, owner, k) } else { screen.menu_prev(ctx, owner, k) };
        screen.menu_mut(k).selected = to;
        let moved = screen.menu_moved(ctx, owner, k, old);
        return Some(if m.flags & 8 != 0 {
            0
        } else if moved {
            1
        } else {
            sound_of(screen, 0)
        });
    }
    // A button on the selected item: next chooses (5, asking 6, its
    // event-2 thread), previous goes back (6, 7, event 3), misc (8, 9, event
    // 5), option (7, 8, event 4), select (4, nothing asked).
    let (event, n, thread) = if input.next {
        (5, 6, 2)
    } else if input.previous {
        (6, 7, 3)
    } else if input.misc {
        (8, 9, 5)
    } else if input.option {
        (7, 8, 4)
    } else if input.select {
        (4, 0, 0)
    } else {
        return None;
    };
    let idx = m.selected - m.first;
    let item = screen.elements[k].children[usize::from(idx)];
    owner.element_event(ctx, screen, item, event);
    if event == 4 {
        return Some(0);
    }
    let r = owner.menu_ask(ctx, screen, k, n, idx);
    if r & 0x100 != 0
        && let Some(fr) = screen.event_frame(item, thread)
    {
        screen.play(fr, true);
    }
    Some(if r & 1 != 0 {
        sound_of(screen, 1)
    } else if r & 0x10 != 0 {
        sound_of(screen, 0)
    } else {
        0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_by_the_flags() {
        let mut e = Element::new(ICON, 0, Data::Other);
        // At first top-left (bits 13 and 16).
        assert_eq!(align(&e, [10.0, 20.0], [4.0, 6.0]), [10.0, 20.0]);
        // 0: centred both ways; bits 15 and 18: bottom-right.
        base_channel(&mut e, 12, 0.0, true);
        assert_eq!(align(&e, [10.0, 20.0], [4.0, 6.0]), [8.0, 17.0]);
        base_channel(&mut e, 12, (4 | 0x20) as f32, true);
        assert_eq!(align(&e, [10.0, 20.0], [4.0, 6.0]), [6.0, 14.0]);
    }

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn splits_lines_at_cr_and_doubled_backslashes() {
        let lines = split_lines(&units("ab\rcd\\\\ef\\g\r"));
        assert_eq!(lines, [units("ab"), units("cd"), units("ef\\g"), units("")]);
        assert_eq!(split_lines(&[]), [Vec::<u16>::new()]);
        // Over 800 characters: none.
        assert!(split_lines(&vec![0x41; 801]).is_empty());
        assert_eq!(split_lines(&vec![0x41; 800]).len(), 1);
    }

    /// The test font's advances: the space 4, 'A' 7.
    #[test]
    fn wraps_at_the_last_space_once_past_the_box() {
        let f = crate::font::tests::font();
        let wrap = |s: &str, w: f32| String::from_utf16(&wrap_text(&f, &units(s), 1.0, w)).unwrap();
        // "AA AA" sums 32: past 30 at the fifth character, so the space
        // before it breaks; the count starts again after it.
        assert_eq!(wrap("AA AA AA", 30.0), "AA\rAA\rAA");
        // Only past the width breaks (32 holds "AA AA"), and a space that
        // takes the sum past it breaks itself.
        assert_eq!(wrap("AA AA AA", 32.0), "AA AA\rAA");
        // At the x scale.
        assert_eq!(String::from_utf16(&wrap_text(&f, &units("AA AA AA"), 2.0, 60.0)).unwrap(), "AA\rAA\rAA");
        // A word with no space before it is never broken.
        assert_eq!(wrap("AAAAAA AA", 10.0), "AAAAAA\rAA");
        // A doubled backslash starts the count again; a CR doesn't.
        assert_eq!(wrap("AA\\\\AA AA", 20.0), "AA\\\\AA\rAA");
        assert_eq!(wrap("AAA\rA AA", 25.0), "AAA\rA\rAA");
    }

    #[test]
    fn a_text_wraps_to_its_box_when_drawn() {
        let font = crate::font::tests::font();
        let key = name_hash("kT_Test");
        let strings = Strings(vec![Loc { strings: vec!["AA AA AA".into()], hashes: vec![(key, 0)] }]);
        let lui = Lui::default();
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&font, &font] };
        let mut root = Element::new(GROUP, 0, Data::Group);
        root.children.push(1);
        let mut text = Element::new(TEXT, 1, Data::Text(Text { font: 0, shadow: None, key: 0, lines: Vec::new(), greyed: false, greyed_argb: GREYED }));
        text.parent = Some(0);
        text.set(flag::WRAP, true);
        let mut s = Screen { frames: Vec::new(), elements: vec![root, text], threads: Vec::new(), next_thread: 0 };
        let lines = |s: &Screen| match &s.elements[1].data {
            Data::Text(t) => t.lines.iter().map(|l| String::from_utf16(l).unwrap()).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        // The key's string waits for the draw, by when a thread has set the box.
        s.set_text_key(1, key);
        s.elements[1].size[0] = 30.0;
        assert!(lines(&s).is_empty());
        s.draw(&ctx, &mut Output::default());
        assert_eq!(lines(&s), ["AA", "AA", "AA"]);
        assert!(s.elements[1].is(flag::READY));
        // Set again, the old lines stay until the next draw.
        s.set_text_key(1, key);
        s.elements[1].size[0] = 32.0;
        assert_eq!(lines(&s).len(), 3);
        s.draw(&ctx, &mut Output::default());
        assert_eq!(lines(&s), ["AA AA", "AA"]);
        // Without bit 7 one line; a key the strings haven't keeps the old.
        s.elements[1].set(flag::WRAP, false);
        s.set_text_key(1, key);
        s.draw(&ctx, &mut Output::default());
        assert_eq!(lines(&s), ["AA AA AA"]);
        s.set_text_key(1, name_hash("kT_None"));
        s.draw(&ctx, &mut Output::default());
        assert_eq!(lines(&s), ["AA AA AA"]);
        // A raw text is split but never wrapped.
        s.elements[1].set(flag::WRAP, true);
        s.set_text_raw(1, "AA AA AA\rB");
        s.draw(&ctx, &mut Output::default());
        assert_eq!(lines(&s), ["AA AA AA", "B"]);
    }

    struct Quiet;
    impl Owner for Quiet {
        fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}
        fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
            0
        }
    }

    #[test]
    fn retail_pause_screen_runs() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let data = a.textures.screen("31paus_freeride").unwrap();
        let mut s = Screen::new(&ctx, &data);
        s.play(0, false);
        let mut events = Vec::new();
        for _ in 0..90 {
            events.extend(s.tick(&ctx, &mut Quiet));
        }
        assert!(events.contains(&StateEvent::Running), "{events:?}");
        let mut out = Output::default();
        s.draw(&ctx, &mut out);
        if std::env::var_os("SSX3_DUMP").is_some() {
            for (k, e) in s.elements.iter().enumerate() {
                if e.is(flag::VISIBLE) && e.kind != GROUP {
                    eprintln!("{k:3} {:#x} {:#010x} pos {:?} size {:?} scale {:?} argb {:?} layer {}", e.kind, e.hash, e.pos, e.size, e.scale, e.argb, e.layer());
                }
            }
            eprintln!("{} quads, {} prims", out.quads().count(), out.prims().count());
        }
        assert!(out.prims().count() > 0 && out.quads().count() > 0);
    }

    #[test]
    fn channels_scale_as_the_game() {
        let mut e = Element::new(ICON, 0, Data::Other);
        base_channel(&mut e, 9, 50.0, true);
        base_channel(&mut e, 5, 90.0, true);
        base_channel(&mut e, 13, 255.0, true);
        base_channel(&mut e, 4, 90.0, false);
        assert_eq!((e.scale[0], e.angles[2], e.argb[0], e.angles[1]), (0.5, 90.0 * DEGREE, 255.0 * BYTE, 0.0));
    }
}
