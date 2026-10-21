//! The generic popup's box (`popup`, `fe_popup_new` `0x1C5930`;
//! `docs/code/frontend-online.md`, *The popup*, read 2026-10-11): the
//! confirm popup's layout (`fe_popup_layout` `0x1C6B50`) in its mode 1, the
//! shapes (`cFEPopupConfirm`'s `+0x17C`, 1 offline): the message wrapped in
//! `popupText`, the buttons `Option0`–`4` in `Menu0000`, the box's pieces
//! (`Small shape`, `Small outline`, `Big shape`, `Big outline`, `Shadow`)
//! scaled round them, and the opening (`fe_popup_trans_in` `0x1C5C78`)
//! growing them from a fifth.

use crate::ui::{Ctx, Data, Screen, flag};

/// The texts' boxes as a description changed while open puts them back
/// (`0x1C8A80`'s vector (472, 0, 0)).
const WIDTH: f32 = 472.0;
/// The box's starting width (`fe_popup_layout`: with no width given, 472,
/// or 300 with the description's `+0xBC`, the popup's `+0x2CC`, set: the
/// texts centred. The description's constructor `0x1C5678` sets it to 1
/// and no offline popup clears it (only the online screens' do:
/// `fe_online_popup`, `fe_player_popup_fill`, `fe_acctmem_popup`), so
/// every popup here is the centred kind.)
const CENTRED_WIDTH: f32 = 300.0;
/// The alignment `fe_popup_align_text` (`0x1C8978`) gives the centred
/// kind's texts: 0x11, top and centred across (flags bits 13–18).
const CENTRED_ALIGN: u32 = 0x11;
/// The centred kind's texts' x (`0x1C7C68`): the screen's middle.
const CENTRE_X: f32 = 320.0;
/// The focused button's colour and the others' in modes 0 and 1 (the
/// popup's `+0x32C` and `+0x33C`, `0x1C6730`: `0x4C6188` white,
/// `0x4C6198` black).
const LIT_ARGB: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// The opening's first scale (gp−0x5908, gp−0x5904, gp−0x5900: 0.2 each).
const OPEN_SCALE: f32 = 0.2;
/// The opening's frames when the screen has no `Start` thread.
const OPEN_FRAMES: i32 = 25;
/// Mode 1's widening of the shapes (`0x465CD0`, a double: 1.05).
const SHAPE_WIDEN: f64 = 1.05;
/// The texts' colour in modes 0 and 1 (`0x4C6198`: A 1, black).
const TEXT_ARGB: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

/// The shapes mode 1 shows (`0x1C6730`), with the grey background.
const SHAPES: [&str; 5] = ["Small shape", "Small outline", "Big shape", "Big outline", "Shadow"];

/// The popup's description, as the confirm popup fills it
/// (`fe_confirmpopup_describe` `0x1D9AC8`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desc {
    pub message: String,
    /// The buttons' labels (string keys): none, one, or Yes and No.
    pub labels: Vec<&'static str>,
}

/// The opening's state (`+0xA4` the frame, `+0xA8` the frames, `+0xAC`,
/// `+0xB0` the steps; `+0x278` the box's scale).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Opening {
    frame: i32,
    frames: i32,
    step: [f32; 2],
    scale: [f32; 2],
    /// Every element's place as loaded (`0x1C6278` keeps the pieces'),
    /// which a layout again starts from (`0x1C8A80`).
    loaded: Vec<[f32; 3]>,
}

fn find(s: &Screen, n: &str) -> Option<usize> {
    s.find_name(n)
}

/// `0x1C7780` in mode 1: the scale given each shape (`+0x50`).
fn scale_shapes(screen: &mut Screen, scale: [f32; 2]) {
    for n in SHAPES {
        if let Some(k) = find(screen, n) {
            screen.elements[k].scale = [scale[0], scale[1], 1.0];
        }
    }
}

/// `0x1C5F68`: the texts' and buttons' alpha (`popupText`, `popupPost`,
/// `popupTitle`, `buttons`, `TextBoxPair`, the pad glyphs, `Option0`–`4`).
fn texts_alpha(screen: &mut Screen, a: f32) {
    for n in ["buttons", "popupText", "popupPost", "popupTitle", "TextBoxPair", "ngca", "xba", "ps2x", "Option0", "Option1", "Option2", "Option3", "Option4"] {
        if let Some(k) = find(screen, n) {
            screen.elements[k].argb[0] = a;
        }
    }
}

/// A text's lines measured (`0x1C85B0`) and the box grown by each
/// (`fe_popup_grow`: the widest, the heights summed, each + 3).
fn grow_by_lines(ctx: &Ctx, screen: &Screen, k: usize, size: &mut [f32; 2]) {
    let e = &screen.elements[k];
    let Data::Text(t) = &e.data else { return };
    let font = ctx.fonts[usize::from(t.font == 1)];
    for line in &t.lines {
        let m = font.measure_codes(line.iter().copied(), [e.scale[0], e.scale[1]], [0.0, 0.0], false);
        size[0] = size[0].max(m[2]);
        size[1] += m[3] + 3.0;
    }
}

/// `fe_popup_layout` (`0x1C6B50`) for the confirm popup on a freshly
/// loaded `popup` screen; the box's scale.
pub fn layout(ctx: &Ctx, screen: &mut Screen, desc: &Desc) -> [f32; 2] {
    let pos = |s: &Screen, n: &str| find(s, n).map(|k| s.elements[k].pos).unwrap_or([0.0; 3]);
    let title = pos(screen, "popupTitle");
    let small = find(screen, "Small shape").map(|k| screen.size_of(k, [1.0, 1.0])).unwrap_or([1.0, 1.0]);
    let mut size = [CENTRED_WIDTH, 0.0];
    // No title (`fe_popup_layout_title`): `popupTitle` hidden.
    if let Some(k) = find(screen, "popupTitle") {
        screen.set_drawn(k, false);
    }
    // The message (`fe_popup_layout_message`, `0x1C72A0`): `popupText` at
    // the title's place below the box so far. The centred kind first
    // measures the string as one line against its box (`0x1C93F8` →
    // `0x1C94F8`) and, when that passes the box's width, gives the texts'
    // boxes that width (`fe_popup_set_text_boxes` `0x1C7138`: `popupText`'s
    // and `popupTitle`'s the vector itself, (width, 0), `popupPost`'s its
    // width); then the string wrapped to `popupText`'s box (`0x1C9980`),
    // each line growing the box, then 10; and the text centred (0x11).
    if let Some(k) = find(screen, "popupText") {
        screen.elements[k].pos = [title[0], title[1] + size[1], title[2]];
        let measured = match &screen.elements[k].data {
            Data::Text(t) => {
                let units: Vec<u16> = desc.message.encode_utf16().collect();
                let e = &screen.elements[k];
                crate::ui::measure_run(ctx.fonts[usize::from(t.font == 1)], &units, e.scale[0], e.size[0])
            }
            _ => 0.0,
        };
        if size[0] < measured {
            for (n, height) in [("popupText", Some(0.0)), ("popupTitle", Some(0.0)), ("popupPost", None)] {
                if let Some(j) = find(screen, n) {
                    let s = &mut screen.elements[j].size;
                    s[0] = measured;
                    if let Some(h) = height {
                        s[1] = h;
                    }
                }
            }
        }
        screen.set_text_wrapped(ctx, k, &desc.message);
        grow_by_lines(ctx, screen, k, &mut size);
        size[1] += 10.0;
        let e = &mut screen.elements[k];
        e.flags = e.flags & !(0x3F << 13) | CENTRED_ALIGN << 13;
    }
    let message_h = size[1];
    // The buttons (`fe_popup_layout_buttons`): `Menu0000` wraps for none or
    // one; `buttons` shown with any; the options past the count passed
    // over and hidden; each used one labelled, the box grown by its box
    // and the widest label kept; then 10.
    let n = desc.labels.len();
    if let Some(k) = find(screen, "Menu0000")
        && let Data::Menu(m) = &mut screen.elements[k].data
    {
        if n <= 1 {
            m.flags |= 8;
        } else {
            m.flags &= !8;
        }
    }
    if let Some(k) = find(screen, "buttons") {
        screen.set_drawn(k, n > 0);
    }
    // No text field (`0x1C6D78`): `TextBoxPair`, `StaticTextBoxLabel` and
    // `EnterTextBox` passed over and hidden, `EnterBackground` hidden; the
    // box grown by `EnterTextBox`'s box all the same.
    for n in ["TextBoxPair", "StaticTextBoxLabel", "EnterTextBox"] {
        if let Some(k) = find(screen, n) {
            screen.elements[k].set(flag::SKIP, true);
            screen.set_drawn(k, false);
        }
    }
    if let Some(k) = find(screen, "EnterBackground") {
        screen.set_drawn(k, false);
    }
    if let Some(k) = find(screen, "EnterTextBox") {
        let b = screen.size_of(k, [0.0, 0.0]);
        size[0] = size[0].max(b[0]);
        size[1] += b[1];
    }
    let mut widest = 0.0f32;
    for i in 0..5 {
        let Some(k) = find(screen, &format!("Option{i}")) else { continue };
        screen.elements[k].value = i as u32;
        if i >= n {
            screen.elements[k].set(flag::SKIP, true);
            screen.set_drawn(k, false);
            continue;
        }
        screen.set_text_key(k, ssx3_formats::lui::name_hash(desc.labels[i]));
        let b = screen.size_of(k, [0.0, 0.0]);
        let e = &screen.elements[k];
        if let Data::Text(t) = &e.data {
            let label = ctx.strings.get(ssx3_formats::lui::name_hash(desc.labels[i])).unwrap_or("");
            let w = ctx.fonts[usize::from(t.font == 1)].measure_codes(label.encode_utf16(), [e.scale[0], e.scale[1]], [0.0, 0.0], false)[2];
            widest = widest.max(w);
        }
        size[0] = size[0].max(b[0]);
        size[1] += b[1];
        screen.elements[k].set(flag::SKIP, false);
        screen.set_drawn(k, true);
    }
    size[1] += 10.0;
    // `0x1C87A0`, `0x1C8910`: the menu and `buttons` across by the widest
    // label centred, down by the message's height.
    let option0 = pos(screen, "Option0");
    let off = (640.0 - widest) * 0.5 - option0[0];
    for n in ["Menu0000", "buttons"] {
        if let Some(k) = find(screen, n) {
            let p = &mut screen.elements[k].pos;
            p[0] += off;
            p[1] += message_h;
        }
    }
    // Mode 1's pieces (`0x1C6730`): the grey background and the shapes
    // shown, `whitefg`, `redbg` and `black bg` hidden, the texts black.
    for (n, on) in [("grey background", true), ("whitefg", false), ("redbg", false), ("black bg", false)] {
        if let Some(k) = find(screen, n) {
            screen.set_drawn(k, on);
        }
    }
    for n in SHAPES {
        if let Some(k) = find(screen, n) {
            screen.set_drawn(k, true);
        }
    }
    for n in ["popupText", "popupPost", "popupTitle", "EnterTextBox"] {
        if let Some(k) = find(screen, n) {
            screen.elements[k].argb = TEXT_ARGB;
        }
    }
    // `0x1C7C68`: the centred kind's texts at the screen's middle
    // (`0x1C7C28`'s offset 0, the position 0); the shapes' scale
    // (`0x1C7668`, mode 1: the box plus 20 by the small shape's width,
    // × 1.05 in doubles; plus 15 by its height) and their height
    // (`0x1C7908`: the title's y plus half the box, less 7.5, in doubles).
    for n in ["popupText", "popupTitle", "popupPost"] {
        if let Some(k) = find(screen, n) {
            screen.elements[k].pos[0] = CENTRE_X;
        }
    }
    let scale = [((f64::from((size[0] + 20.0) / small[0])) * SHAPE_WIDEN) as f32, (size[1] + 15.0) / small[1]];
    let y = (f64::from(title[1] + size[1] * 0.5) - 7.5) as f32;
    for n in SHAPES {
        if let Some(k) = find(screen, n) {
            screen.elements[k].pos[1] = y;
        }
    }
    scale
}

impl Opening {
    /// `fe_popup_trans_in` (`0x1C5C78`): the first time (`again`) the
    /// layout, the shapes at a fifth, the texts transparent, the frames
    /// the `Start` thread's (25 without one, never 1) and the steps to the
    /// box's scale; each call the shapes a step larger, done once the
    /// frames are counted.
    pub fn transition_in(&mut self, ctx: &Ctx, screen: &mut Screen, desc: &Desc, again: bool) -> bool {
        if again {
            self.loaded = screen.elements.iter().map(|e| e.pos).collect();
            self.scale = layout(ctx, screen, desc);
            scale_shapes(screen, [OPEN_SCALE, OPEN_SCALE]);
            texts_alpha(screen, 0.0);
            self.frames = screen.labelled("Start").map_or(OPEN_FRAMES, i32::from);
            if self.frames == 1 {
                self.frames = 2;
            }
            self.frame = 1;
            let d = (self.frames - 1) as f32;
            self.step = [(self.scale[0] - OPEN_SCALE) / d, (self.scale[1] - OPEN_SCALE) / d];
        }
        let k = self.frame as f32;
        scale_shapes(screen, [k * self.step[0] + OPEN_SCALE, k * self.step[1] + OPEN_SCALE]);
        if self.frame < self.frames {
            self.frame += 1;
            return false;
        }
        true
    }

    /// The description changed while open (`0x1C5E20`): put back as
    /// loaded (`0x1C8A80`) and laid out again at full size. `0x1C8A80`:
    /// the shapes' scale 1 and every piece at its loaded place; the texts
    /// aligned again (`fe_popup_align_text`, `0x1C8978`, a no-op on an
    /// element already at that alignment, as the first layout left them);
    /// the texts' boxes (`0x1C7138` with (472, 0, 0), the zero vector at
    /// `0x4FEAD8`): `popupText`'s and `popupTitle`'s set to the vector
    /// itself, `popupPost`'s width 472 and its height kept; the box's
    /// scale 1; and the layers shifted back by the description's `+0x90`
    /// (`0x1C9D18`, which the layout shifts them by; 0 for every dialog
    /// but the full card's, 3, which the port's card never meets).
    pub fn redescribe(&mut self, ctx: &Ctx, screen: &mut Screen, desc: &Desc) {
        for (e, p) in screen.elements.iter_mut().zip(&self.loaded) {
            e.pos = *p;
        }
        for (n, height) in [("popupText", Some(0.0)), ("popupTitle", Some(0.0)), ("popupPost", None)] {
            if let Some(k) = find(screen, n) {
                let size = &mut screen.elements[k].size;
                size[0] = WIDTH;
                if let Some(h) = height {
                    size[1] = h;
                }
            }
        }
        self.scale = layout(ctx, screen, desc);
        scale_shapes(screen, self.scale);
    }
}

/// `0x1C7610`: the menu's item for the description's default button
/// (`+0xAC`, the confirm popup's `+0xCC`; its describe sets 0) among
/// `count` buttons (−1 a text field): the default + 1 (item 0 is the text
/// field's pair), at least 1 (0 for a text field) and at most the count
/// (1 for a text field). So 0 is the first button, 1 the second: the
/// memory card's questions' `+0xCC(1)` light No.
pub fn default_item(default: i32, count: i32) -> u8 {
    let field = count == -1;
    let (lo, hi) = if field { (0, 1) } else { (1, count) };
    let mut item = lo;
    if lo <= default + 1 {
        item = default + 1;
        if hi < item {
            item = hi;
        }
    }
    item as u8
}

/// The popup's menu answer (`0x1CA1C8`, `+0xA4` of the popup and the
/// confirm popup): 5 (the selection moved, and asked by the start) colours
/// the menu's items, the selected one in the lit colour and the others in
/// the unlit (the text field's pair by `StaticTextBoxLabel`), and
/// answers 0x101; 6 (chosen) 0x101; 7 (back) 0, the confirm popup's
/// describe leaving back off (`+0x310`); 8 and 9 0; else 0x101.
pub fn answer(screen: &mut Screen, menu: usize, n: u32) -> u32 {
    match n {
        5 => {
            let (selected, count) = match &screen.elements[menu].data {
                Data::Menu(m) => (m.selected, m.count),
                _ => return 0x101,
            };
            let pair = find(screen, "TextBoxPair");
            let label = find(screen, "StaticTextBoxLabel");
            for i in 0..count {
                let Some(mut k) = screen.elements[menu].children.get(usize::from(i)).copied() else { break };
                if Some(k) == pair {
                    let Some(l) = label else { continue };
                    k = l;
                }
                screen.elements[k].argb = if i == selected { LIT_ARGB } else { TEXT_ARGB };
            }
            0x101
        }
        7..=9 => 0,
        _ => 0x101,
    }
}

/// The start (`0x1C5BD0`): the texts opaque again, the menu not passed
/// over; the caller selects the default button and activates the menu.
pub fn start(screen: &mut Screen) {
    texts_alpha(screen, 1.0);
    if let Some(k) = find(screen, "Menu0000") {
        screen.elements[k].set(flag::SKIP, false);
    }
}
