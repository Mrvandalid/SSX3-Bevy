//! The `online` mod's things on screen, drawn in the game's own UI
//! (`docs/online.md`, *On screen*): not the game's. Its pieces are the
//! game's: the fonts (`fefont`, `hudfont`) with their shadow, the song
//! box's chyron (`chyronleft`, `chyron`, `chyronright`) as the panels' and
//! the notes' ground, the button glyphs of the HUD's glyph texts (`@x`, `@circle`),
//! and the generic confirm popup (`popup`, [`crate::popup`]) for an
//! invitation, opened as the game opens it.
//!
//! The game's side (`ssx3-game`'s `mods::online_hud`) says what to show
//! each frame; with the mod off nothing here is used.

use crate::Assets;
use crate::draw::{FontId, Painter, Quad};
use crate::popup::{self, Desc, Opening};
use crate::ui::{self, Ctx, Data, Output, Screen};

/// The layer the panel, the notes and the tags draw at: over the HUD's
/// own (its records' run to 27), under the overlays' screens drawn after.
pub const LAYER: i32 = 28;

/// Colours (ARGB, as the HUD's records give them): the text's white and
/// black (the song box's), the game's orange highlight (the menus' focus,
/// the map's open event), a ghost's blue and a racer's amber.
pub const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
pub const BLACK: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
pub const ORANGE: [f32; 4] = [1.0, 1.0, 0.55, 0.1];
pub const GREY: [f32; 4] = [1.0, 0.62, 0.62, 0.62];
pub const BLUE: [f32; 4] = [1.0, 0.55, 0.85, 1.0];
pub const AMBER: [f32; 4] = [1.0, 1.0, 0.78, 0.25];

/// The song box's pieces and their ends' widths (`hud_draw_song_box`).
const CHYRON: [&str; 3] = ["chyronleft", "chyron", "chyronright"];
const CHYRON_ENDS: [f32; 2] = [42.0, 14.0];
/// The song box's text: 20 in from its left, its first line 14 down; the
/// lines' scale (record 60's 0.8, `fefont` × 0.75).
const INSET: [f32; 2] = [20.0, 14.002357];
const SCALE: f32 = 0.8;
const FE_SCALE: f32 = SCALE * 0.75001717;
/// The fonts' shadow (`0x4A5460`: 2, 2).
const SHADOW: [f32; 2] = [2.0, 2.0];

/// A string as the fonts take it: Latin-1, '?' for what isn't.
fn bytes(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect()
}

fn painter(a: &Assets, layer: i32, anchor: f32) -> Painter<'_> {
    let mut p = Painter::new(a);
    p.set_layer(layer);
    p.anchor = anchor;
    p
}

/// A line's width and height in a font at a scale (its shadow's reach in).
pub fn measure(a: &Assets, f: FontId, text: &str, scale: f32) -> [f32; 2] {
    let m = if f == FontId::Fe { &a.fefont } else { &a.hudfont };
    let b = m.measure(&bytes(text), [scale, scale], SHADOW, false);
    [b[2], m.line as f32 * scale]
}

/// A line of text with its pen at `pos` (the font's origin added), its
/// shadow (2, 2) in black at its alpha a layer down.
#[allow(clippy::too_many_arguments)]
pub fn text(a: &Assets, f: FontId, text: &str, pos: [f32; 2], scale: f32, argb: [f32; 4], layer: i32, anchor: f32) -> Vec<Quad> {
    let mut p = painter(a, layer, anchor);
    p.shadow = [SHADOW; 2];
    p.shadow_colour[f as usize] = [argb[0], 0.0, 0.0, 0.0];
    p.string(f, pos[0], pos[1], &bytes(text), [scale, scale], argb);
    p.out
}

/// The HUD's glyph text (`hud_glyph_text_layout`): `@x`, `@circle`,
/// `@square`, `@tri`, `@l1`, `@r1` the pad's buttons, the rest in
/// `fefont`; placed by `align` (−1 from the left or top, 0 centred, 1 from
/// the right or bottom) at `pos`.
#[allow(clippy::too_many_arguments)]
pub fn glyph_text(a: &Assets, text: &str, pos: [f32; 2], scale: f32, argb: [f32; 4], align: [i8; 2], layer: i32, anchor: f32) -> Vec<Quad> {
    let mut p = painter(a, layer, anchor);
    p.shadow = [SHADOW; 2];
    p.shadow_colour[FontId::Fe as usize] = [argb[0], 0.0, 0.0, 0.0];
    p.glyph_text_at(text, pos, [scale, scale], argb, align);
    // (`glyph_text_at` notes its own anchor: ours kept.)
    for q in &mut p.out {
        q.anchor = anchor;
    }
    p.out
}

/// A glyph text's size at a scale.
pub fn glyph_size(a: &Assets, text: &str, scale: f32) -> [f32; 2] {
    let p = Painter::new(a);
    let (_, size, _) = p.glyph_layout(text);
    [size[0] * scale, size[1] * scale]
}

/// The song box's chyron over a box (its three pieces, white at `alpha`).
pub fn chyron(a: &Assets, pos: [f32; 2], size: [f32; 2], alpha: f32, layer: i32, anchor: f32) -> Vec<Quad> {
    let mut p = painter(a, layer, anchor);
    let middle = (size[0] - CHYRON_ENDS[0] - CHYRON_ENDS[1]).max(0.0);
    let mut x = pos[0];
    for (name, w) in CHYRON.into_iter().zip([CHYRON_ENDS[0], middle, CHYRON_ENDS[1]]) {
        p.sprite(name, [x, pos[1]], [w, size[1]], |uv| uv, [1.0, 1.0, 1.0, alpha]);
        x += w;
    }
    p.out
}

/// A line of a panel: its words and colour, `fefont` or (a heading)
/// `hudfont`.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub argb: [f32; 4],
    pub heading: bool,
    /// × the song box's scale.
    pub scale: f32,
}

impl Line {
    pub fn new(text: impl Into<String>, argb: [f32; 4]) -> Line {
        Line { text: text.into(), argb, heading: false, scale: 1.0 }
    }

    pub fn heading(text: impl Into<String>, argb: [f32; 4]) -> Line {
        Line { text: text.into(), argb, heading: true, scale: 1.0 }
    }

    /// At `k` × the song box's scale.
    pub fn scaled(mut self, k: f32) -> Line {
        self.scale = k;
        self
    }

    fn font(&self) -> (FontId, f32) {
        if self.heading { (FontId::Hud, SCALE * self.scale) } else { (FontId::Fe, FE_SCALE * self.scale) }
    }
}

/// Lines wrapped to `width` (their fonts and scales), each wrapped line
/// keeping its colour.
fn wrapped(a: &Assets, lines: &[Line], width: f32) -> Vec<Line> {
    let mut out = Vec::new();
    for l in lines {
        let (f, s) = l.font();
        let m = if f == FontId::Fe { &a.fefont } else { &a.hudfont };
        let all = bytes(&l.text);
        let mut rest = Some(all.as_slice());
        while let Some(t) = rest {
            let (line, next) = m.wrap(t, s, width, SHADOW[0], 0x60);
            if line.is_empty() && next.is_some_and(|n| n.len() == t.len()) {
                break;
            }
            out.push(Line { text: line.iter().map(|&c| char::from(c)).collect(), ..l.clone() });
            rest = next;
        }
    }
    out
}

/// A panel's box: the lines' widest + the song box's margins (40) by
/// their heights + its 28.
fn panel_size(a: &Assets, lines: &[Line]) -> [f32; 2] {
    let mut size = [0.0f32, 0.0];
    for l in lines {
        let (f, s) = l.font();
        let m = measure(a, f, &l.text, s);
        size[0] = size[0].max(m[0]);
        size[1] += m[1];
    }
    [size[0] + 40.0, size[1] + 28.004713]
}

/// Lines in the song box's look: the chyron's ground, the lines 20 in from
/// its left, 14 down, in their colours at `alpha` (the box's own alpha
/// `ground`); the box placed by `align` at `at`, the lines wrapped to
/// `width`. Its quads and box.
#[allow(clippy::too_many_arguments)]
pub fn panel(a: &Assets, lines: &[Line], at: [f32; 2], align: [i8; 2], width: f32, ground: f32, alpha: f32, layer: i32) -> (Vec<Quad>, [f32; 4]) {
    let lines = wrapped(a, lines, width);
    let size = panel_size(a, &lines);
    let pos = place(at, size, align);
    let anchor = if align[0] < 0 { pos[0] } else if align[0] > 0 { pos[0] + size[0] } else { pos[0] + size[0] * 0.5 };
    (panel_at(a, &lines, pos, size, ground, alpha, layer, anchor), [pos[0], pos[1], size[0], size[1]])
}

/// [`panel`]'s drawing, its lines wrapped and its box placed.
#[allow(clippy::too_many_arguments)]
fn panel_at(a: &Assets, lines: &[Line], pos: [f32; 2], size: [f32; 2], ground: f32, alpha: f32, layer: i32, anchor: f32) -> Vec<Quad> {
    let mut out = chyron(a, pos, size, ground, layer, anchor);
    let mut y = pos[1] + INSET[1];
    for l in lines {
        let (f, s) = l.font();
        let mut c = l.argb;
        c[0] *= alpha;
        out.extend(text(a, f, &l.text, [pos[0] + INSET[0], y], s, c, layer + 2, anchor));
        y += measure(a, f, &l.text, s)[1];
    }
    out
}

fn place(at: [f32; 2], size: [f32; 2], align: [i8; 2]) -> [f32; 2] {
    let side = |p: f32, s: f32, al: i8| match al {
        a if a < 0 => p,
        0 => p - s * 0.5,
        _ => p - s,
    };
    [side(at[0], size[0], align[0]), side(at[1], size[1], align[1])]
}

/// A note's look over its life as the song box's (`hud_update_song_box`'s
/// marks, its 8 s stretched to `hold`): the box eased in over 0.4 s, the
/// text faded in by 0.8 s, both held, the text out over the last 0.8 s to
/// 0.4 s, the box eased out over the last 0.4 s. (Box in, text alpha.)
pub fn note_look(t: f32, hold: f32) -> (f32, f32) {
    let end = hold.max(1.6);
    let left = end - t;
    let box_in = (t / 0.4).min(left / 0.4).clamp(0.0, 1.0);
    let text = ((t - 0.4) / 0.4).min((left - 0.4) / 0.4).clamp(0.0, 1.0);
    (box_in, text)
}

/// A note shown: its words, seconds since it began, how long it shows (none:
/// while it applies, a status).
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub text: String,
    pub t: f32,
    pub hold: Option<f32>,
}

/// The notes in one box in the song box's look: an `ONLINE` heading in
/// `hudfont` (as the box's "EA RADIO BIG"), each note a line under it in
/// `fefont`, white, fading in and out on its own; the box at the left
/// with its foot at `bottom`, sliding in from the left edge (`(1 − in)²`
/// of its width) as the song box does while any note is in.
pub fn notes(a: &Assets, notes: &[Note], left: f32, bottom: f32, layer: i32) -> Vec<Quad> {
    let looks: Vec<(f32, f32)> = notes
        .iter()
        .map(|n| match n.hold {
            Some(h) => note_look(n.t, h),
            None => note_look(n.t.min(1.0), f32::INFINITY),
        })
        .collect();
    let box_in = looks.iter().fold(0.0f32, |m, l| m.max(l.0));
    if box_in <= 0.0 {
        return Vec::new();
    }
    let alpha = looks.iter().fold(0.0f32, |m, l| m.max(l.1));
    let mut lines = vec![Line::heading("ONLINE", [alpha, 0.0, 0.0, 0.0])];
    for (n, (inn, text_alpha)) in notes.iter().zip(&looks) {
        if *inn > 0.0 {
            lines.push(Line::new(n.text.clone(), [*text_alpha, 1.0, 1.0, 1.0]));
        }
    }
    let lines = wrapped(a, &lines, 300.0);
    let size = panel_size(a, &lines);
    let f = (1.0 - box_in) * (1.0 - box_in);
    let pos = [left - f * (left + 30.0 + size[0]), bottom - size[1]];
    panel_at(a, &lines, pos, size, 1.0, 1.0, layer, left)
}

/// A name tag: the name in `fefont` (its shadow), on a dark ground, centred over `at` with its foot there, `scale` × the
/// glyph texts' 0.7, faded by `alpha`.
pub fn tag(a: &Assets, name: &str, at: [f32; 2], scale: f32, argb: [f32; 4], alpha: f32, layer: i32) -> Vec<Quad> {
    let s = 0.7 * scale;
    let m = measure(a, FontId::Fe, name, s);
    let pad = [8.0 * scale, 3.0 * scale];
    let size = [m[0] + pad[0] * 2.0, m[1] + pad[1] * 2.0];
    let pos = [at[0] - size[0] * 0.5, at[1] - size[1]];
    // A dark ground, a little of the tag's colour in it: the name kept
    // legible on snow and sky alike.
    let mut p = painter(a, layer, crate::draw::CENTRE);
    p.solid(pos, size, [argb[1] * 0.1, argb[2] * 0.1, argb[3] * 0.1, 0.55 * alpha]);
    let mut out = p.out;
    let mut c = argb;
    c[0] *= alpha;
    out.extend(text(a, FontId::Fe, name, [pos[0] + pad[0], pos[1] + pad[1]], s, c, layer + 2, crate::draw::CENTRE));
    out
}

/// The confirm popup ([`crate::popup`], the `popup` screen of the race's
/// `.LUI`) as the game's message popups open it: loaded with its thread
/// 0, grown from a fifth (`fe_popup_trans_in`), then started on its first
/// button; described again as its words change (`0x1C5E20`). Ticked at
/// the game's 60 a second by the caller.
#[derive(Default)]
pub struct Prompt {
    screen: Option<Screen>,
    open: Opening,
    desc: Option<Desc>,
    running: bool,
    again: bool,
}

/// An owner that takes nothing (the popup's events are the caller's).
struct Quiet;

impl ui::Owner for Quiet {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

impl Prompt {
    /// Whether it shows.
    pub fn up(&self) -> bool {
        self.screen.is_some()
    }

    /// A tick: `want` what to show (none: put away). True when it opened
    /// this tick (the caller plays the popup's sound).
    pub fn tick(&mut self, ctx: &Ctx, want: Option<&Desc>) -> bool {
        let Some(want) = want else {
            *self = Prompt::default();
            return false;
        };
        let mut opened = false;
        if self.screen.is_none() {
            let Some(data) = ctx.lui.screen("popup") else { return false };
            let mut s = Screen::new(ctx, &data);
            s.play(0, false);
            *self = Prompt { screen: Some(s), open: Opening::default(), desc: Some(want.clone()), running: false, again: true };
            opened = true;
        }
        let Some(s) = self.screen.as_mut() else { return false };
        s.tick(ctx, &mut Quiet);
        let desc = self.desc.clone().unwrap_or_else(|| want.clone());
        if !self.running {
            let again = std::mem::take(&mut self.again);
            if self.open.transition_in(ctx, s, &desc, again) {
                self.running = true;
                start(ctx, s);
            }
        } else if self.desc.as_ref() != Some(want) {
            self.desc = Some(want.clone());
            self.open.redescribe(ctx, s, want);
            start(ctx, s);
        }
        opened
    }

    /// Its screen drawn: the box, the words and the buttons, not its
    /// backgrounds over the whole screen (the grey wash, the white and
    /// black grounds: the riding goes on under it).
    pub fn draw(&mut self, ctx: &Ctx, out: &mut Output) {
        let Some(s) = self.screen.as_mut() else { return };
        let mut mine = Output::default();
        s.draw(ctx, &mut mine);
        let whole = |x0: f32, y0: f32, x1: f32, y1: f32| x1 - x0 >= 600.0 && y1 - y0 >= 440.0;
        out.items.extend(mine.items.into_iter().filter(|i| match i {
            ui::Item::Quad(q) => !whole(q.pos[0], q.pos[1], q.pos[0] + q.size[0], q.pos[1] + q.size[1]),
            ui::Item::Prim(p) => {
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for v in &p.verts {
                    (x0, y0, x1, y1) = (x0.min(v.pos[0]), y0.min(v.pos[1]), x1.max(v.pos[0]), y1.max(v.pos[1]));
                }
                !whole(x0, y0, x1, y1)
            }
        }));
    }

    /// The buttons' boxes as drawn (Yes, No), once it has started.
    pub fn buttons(&mut self, ctx: &Ctx) -> [Option<[f32; 4]>; 2] {
        let mut out = [None; 2];
        let Some(s) = self.screen.as_mut().filter(|_| self.running) else { return out };
        for (i, b) in out.iter_mut().enumerate() {
            if let Some(k) = s.find_name(&format!("Option{i}"))
                && s.elements[k].is(ui::flag::VISIBLE)
                && matches!(s.elements[k].data, Data::Text(_))
            {
                *b = Some(s.bounds(ctx, k));
            }
        }
        out
    }

    /// The button at a point of the 640 × 480 space: 0 the first (Yes), 1
    /// the second.
    pub fn button_at(&mut self, ctx: &Ctx, p: [f32; 2]) -> Option<usize> {
        self.buttons(ctx).iter().position(|b| b.is_some_and(|b| p[0] >= b[0] - 6.0 && p[0] <= b[2] + 6.0 && p[1] >= b[1] - 4.0 && p[1] <= b[3] + 4.0))
    }
}

/// `0x1C5BD0` and the caller's: the texts opaque, the menu on its first
/// button and active.
fn start(ctx: &Ctx, s: &mut Screen) {
    popup::start(s);
    if let Some(m) = s.find_name("Menu0000") {
        s.menu_select(ctx, &mut Quiet, m, 1);
        s.activate(ctx, &mut Quiet, m, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_eases_in_holds_and_eases_out() {
        assert_eq!(note_look(0.0, 6.0), (0.0, 0.0));
        assert_eq!(note_look(0.2, 6.0).0, 0.5);
        assert_eq!(note_look(1.0, 6.0), (1.0, 1.0));
        assert_eq!(note_look(5.8, 6.0).1, 0.0);
        assert!(note_look(6.0, 6.0).0 <= 0.0);
    }

    #[test]
    fn retail_pieces_draw() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let (q, b) = panel(&a, &[Line::heading("ONLINE", BLACK), Line::new("Bob joined", WHITE)], [20.0, 400.0], [-1, 1], 300.0, 1.0, 1.0, LAYER);
        assert!(q.len() > 10 && b[2] > 60.0 && (b[1] + b[3] - 400.0).abs() < 0.01, "{b:?}");
        assert!(!tag(&a, "Ann", [320.0, 200.0], 1.0, BLUE, 1.0, LAYER).is_empty());
        let w = glyph_size(&a, "@x Yes   @circle No", 1.0);
        assert!(w[0] > 60.0 && w[1] >= 20.0, "{w:?}");
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = ui::Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut p = Prompt::default();
        let desc = Desc { message: "Ann is starting Snow Jam (race). Join? 14 s".into(), labels: vec!["kT_CMNYes", "kT_CMNNo"] };
        assert!(p.tick(&ctx, Some(&desc)));
        for _ in 0..40 {
            p.tick(&ctx, Some(&desc));
        }
        assert!(p.running);
        let mut out = Output::default();
        p.draw(&ctx, &mut out);
        assert!(out.quads().count() > 0);
        // Its box, not the backgrounds over the whole screen.
        let wide = |p: &crate::draw::Prim| p.verts.iter().map(|v| v.pos[0]).fold(f32::MIN, f32::max) - p.verts.iter().map(|v| v.pos[0]).fold(f32::MAX, f32::min);
        assert!(out.prims().count() > 0 && out.prims().all(|p| wide(p) < 600.0));
        // Its buttons where they are drawn.
        let s = p.screen.as_mut().unwrap();
        let k = s.find_name("Option1").unwrap();
        let b = s.bounds(&ctx, k);
        assert_eq!(p.button_at(&ctx, [(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5]), Some(1));
        p.tick(&ctx, None);
        assert!(!p.up());
    }
}
