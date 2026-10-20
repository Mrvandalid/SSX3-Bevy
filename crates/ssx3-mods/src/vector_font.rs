//! `crisp-ui`'s vector face (its `font` option, `docs/mods.md`): the game's
//! text drawn with a bundled vector typeface that looks like its fonts, in
//! the game's places.
//!
//! - **The faces** ([`FACES`]): open-licensed (SIL OFL 1.1) fonts from
//!   Google Fonts, embedded (`assets/fonts/`, each with its licence).
//! - **The fit** ([`fit`]): a face scaled so its cap height is the game
//!   font's ([`GameFont`], measured from the glyphs' ink) and its advances
//!   the game's on average (a horizontal stretch held to ±20%), its digits
//!   made tabular; each glyph's outline turned into a distance field like
//!   `crisp-ui`'s ([`crate::crisp_ui::SDF_SCALE`] texels a game pixel), so
//!   the game side draws it through the same shader.
//! - **The layout** ([`Fitted::layout`]): a string the game laid out
//!   (its glyphs' pens) set again with the face's advances, the difference
//!   from the game's width shared out between the glyphs, so it starts and
//!   ends where the game's does (its alignment, its boxes); or each glyph
//!   centred in the game's own cell ([`Spacing::Game`]). A string with a
//!   character the face lacks stays the game's.
//!
//! This crate holds the generation (no Bevy); the drawing is in
//! `ssx3-game`'s `mods/crisp_ui.rs`, beside `crisp-ui`'s.

use std::collections::HashMap;

use ttf_parser::{Face as TtfFace, OutlineBuilder, Tag};

use crate::crisp_ui::{Sdf, outline, SDF_SCALE, SDF_SPREAD};
use crate::{Mod, Options};

/// A bundled typeface.
pub struct Face {
    /// Its name in the options.
    pub name: &'static str,
    /// The font file (TTF).
    pub data: &'static [u8],
    /// Its weight for `FEFONT` and for `HUDFONT` (the `wght` axis's value;
    /// the game's HUD is bolder than its menus).
    pub weight: [f32; 2],
    /// Characters drawn with another of its glyphs, by name (Orbitron's
    /// open 4, as the game's; its O for the zero, whose slash the game's
    /// zeros don't have: the same shape, 6 units of 834 narrower).
    pub alternates: &'static [(char, &'static str)],
}

/// The faces `crisp-ui`'s `font` offers, in the options' order: Orbitron (Matt
/// McInerney; SIL OFL 1.1), the closest to both game fonts (rounded,
/// squarish, wide); Exo 2 (Natanael Gama; SIL OFL 1.1), a plainer
/// geometric sans for whoever finds Orbitron's lower case hard to read.
pub const FACES: [Face; 2] = [
    Face { name: "Orbitron", data: include_bytes!("../assets/fonts/Orbitron[wght].ttf"), weight: [600.0, 700.0], alternates: &[('4', "four.alt"), ('0', "O")] },
    Face { name: "Exo 2", data: include_bytes!("../assets/fonts/Exo2[wght].ttf"), weight: [600.0, 700.0], alternates: &[] },
];

/// How a string's glyphs are spaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spacing {
    /// The face's advances, the string fitted to the game's width.
    Font,
    /// Each glyph centred on the game's own cell.
    Game,
}

/// What a run asks of the vector face (`crisp-ui`'s `font` option and
/// those beside it, [`crate::crisp_ui::OPTIONS`]), per game font (0
/// `FEFONT`, 1 `HUDFONT`): its text in the face, the face, and for both
/// the weight and size; and the HUD's pictures of characters in the face
/// (`words`: the plain ones, numerals and suffixes; `stylised`: the words
/// too).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub on: [bool; 2],
    pub face: [usize; 2],
    pub weight: f32,
    pub size: f32,
    pub spacing: Spacing,
    pub words: bool,
    pub stylised: bool,
}

impl Settings {
    pub const OFF: Settings = Settings { on: [false; 2], face: [0; 2], weight: 0.0, size: 1.0, spacing: Spacing::Font, words: false, stylised: false };

    /// `crisp-ui`'s options (`on`: the mod on): off unless its text is on
    /// (`fonts`) and `font` names a face.
    pub fn of(on: bool, options: &Options) -> Settings {
        let m = Mod::CrispUi;
        let font = if on { options.get(m, "font") as usize } else { 0 };
        if font == 0 || options.get(m, "fonts") == 0.0 {
            return Settings::OFF;
        }
        let face = (font - 1).min(FACES.len() - 1);
        let words = options.get(m, "images") != 0.0;
        Settings {
            on: [options.get(m, "font_menus") != 0.0, options.get(m, "font_hud") != 0.0],
            face: [face; 2],
            weight: options.get(m, "font_weight"),
            size: options.get(m, "font_size"),
            spacing: if options.get(m, "font_spacing") == 1.0 { Spacing::Game } else { Spacing::Font },
            words,
            stylised: words && options.get(m, "stylised") == 1.0,
        }
    }

    pub fn any(self) -> bool {
        self.on[0] || self.on[1] || self.words
    }

    /// What font `f`'s fit depends on (none when its text isn't in the
    /// face): the face, the weight and the size.
    pub fn fit_key(self, f: usize) -> Option<(usize, u32, u32)> {
        self.on[f].then(|| (self.face[f].min(FACES.len() - 1), self.weight.to_bits(), self.size.to_bits()))
    }

    /// What the HUD's pictures of characters' fit depends on (none when
    /// they aren't set in the face).
    pub fn words_key(self) -> Option<(usize, u32, u32)> {
        self.words.then(|| (self.face[1].min(FACES.len() - 1), self.weight.to_bits(), self.size.to_bits()))
    }

    /// The face fitted to `HUDFONT` (`game`) for the HUD's pictures of
    /// characters: its fields wider ([`crate::crisp_ui::words::FACE_SPREAD`]).
    pub fn fit_words(self, game: &GameFont) -> Option<Fitted> {
        let face = &FACES[self.face[1].min(FACES.len() - 1)];
        fit_spread(face, face.weight[1], self.weight, game, self.size, crate::crisp_ui::words::FACE_SPREAD)
    }

    /// Font `f` (0 `FEFONT`, 1 `HUDFONT`) fitted as these settings ask.
    pub fn fit(self, f: usize, game: &GameFont) -> Option<Fitted> {
        let face = &FACES[self.face[f].min(FACES.len() - 1)];
        fit(face, face.weight[f.min(1)], self.weight, game, self.size)
    }
}

/// A game font's glyph: its rectangle in the atlas, its offsets from the
/// pen and its advance (pixels).
#[derive(Debug, Clone, Copy)]
pub struct GameGlyph {
    pub code: u16,
    pub rect: [u16; 4],
    pub left: f32,
    pub top: f32,
    pub advance: f32,
    /// Its ink's top and bottom below the pen (rows with coverage ≥ ½).
    pub ink: Option<[f32; 2]>,
}

/// A game font as the mod needs it: its glyphs by code and by rectangle,
/// its cap height and baseline (below the pen), its mean advance.
#[derive(Debug, Clone)]
pub struct GameFont {
    pub glyphs: HashMap<u16, GameGlyph>,
    by_rect: HashMap<[u16; 4], u16>,
    pub atlas: [u32; 2],
    pub cap: f32,
    pub baseline: f32,
    pub mean_advance: f32,
    /// Its lower case drawn as capitals (HUDFONT's: x, o, a, e as tall as
    /// the capitals): the face's capitals for them.
    pub caps_only: bool,
}

/// The letters whose ink is the cap height, on the baseline.
const CAPS: &[u8] = b"HEFILT";
/// The characters the advances are averaged over.
const AVERAGED: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

impl GameFont {
    pub fn new(font: &ssx3_formats::sfn::Font) -> GameFont {
        let aw = font.atlas_width as usize;
        let mut glyphs = HashMap::new();
        let mut by_rect = HashMap::new();
        for g in &font.glyphs {
            let rect = [g.x, g.y, u16::from(g.width), u16::from(g.height)];
            let mut rows = (0..usize::from(g.height)).filter(|&y| {
                (0..usize::from(g.width)).any(|x| font.coverage.get((usize::from(g.y) + y) * aw + usize::from(g.x) + x).is_some_and(|&c| c / 17 >= 8))
            });
            let first = rows.next();
            let last = rows.next_back().or(first);
            let ink = first.zip(last).map(|(a, b)| [f32::from(g.top) + a as f32, f32::from(g.top) + b as f32 + 1.0]);
            glyphs.insert(g.code, GameGlyph { code: g.code, rect, left: f32::from(g.left), top: f32::from(g.top), advance: f32::from(g.advance as i8), ink });
            by_rect.entry(rect).or_insert(g.code);
        }
        let caps: Vec<[f32; 2]> = CAPS.iter().filter_map(|c| glyphs.get(&u16::from(*c))?.ink).collect();
        let n = caps.len().max(1) as f32;
        let cap = caps.iter().map(|i| i[1] - i[0]).sum::<f32>() / n;
        let baseline = caps.iter().map(|i| i[1]).sum::<f32>() / n;
        let adv: Vec<f32> = AVERAGED.iter().filter_map(|c| glyphs.get(&u16::from(*c)).map(|g| g.advance)).collect();
        let mean_advance = adv.iter().sum::<f32>() / adv.len().max(1) as f32;
        let small: Vec<f32> = b"xoae".iter().filter_map(|c| glyphs.get(&u16::from(*c))?.ink).map(|i| i[0]).collect();
        let caps_only = !small.is_empty() && (small.iter().sum::<f32>() / small.len() as f32 - (baseline - cap)).abs() <= 1.5;
        GameFont { glyphs, by_rect, atlas: [font.atlas_width, font.atlas_height], cap, baseline, mean_advance, caps_only }
    }

    /// The glyph a quad's texture coordinates (fractions of the atlas,
    /// either way round) show.
    pub fn by_uv(&self, uv: [f32; 4]) -> Option<&GameGlyph> {
        let [w, h] = [self.atlas[0] as f32, self.atlas[1] as f32];
        let (x0, x1) = ((uv[0].min(uv[2]) * w).round(), (uv[0].max(uv[2]) * w).round());
        let (y0, y1) = ((uv[1].min(uv[3]) * h).round(), (uv[1].max(uv[3]) * h).round());
        let rect = [x0 as u16, y0 as u16, (x1 - x0) as u16, (y1 - y0) as u16];
        self.glyphs.get(self.by_rect.get(&rect)?)
    }
}

/// A face's glyph fitted to a game font, in game pixels at scale 1: its
/// field's rectangle in the atlas (fractions), its box's offset from the
/// pen (x) and from the pen's y (the game's baseline below it), its size,
/// and its advance. A glyph with no ink has no box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VGlyph {
    pub uv: [f32; 4],
    pub off: [f32; 2],
    pub size: [f32; 2],
    pub advance: f32,
    /// Its ink's box from the pen, as `off` (left, top, right, bottom).
    pub ink: [f32; 4],
}

/// A face fitted to a game font: the fields' atlas and the glyphs.
#[derive(Debug, Clone)]
pub struct Fitted {
    pub sdf: Sdf,
    pub glyphs: HashMap<u16, VGlyph>,
    /// Font units to game pixels, x and y.
    pub scale: [f32; 2],
    /// The game font's cap height (game pixels).
    pub cap: f32,
    /// The fields' range either side of the edge (game pixels).
    pub spread: f32,
}

/// A glyph of a string as the game laid it out: its code, its pen (the
/// 640 × 480 space) and the string's scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pen {
    pub code: u16,
    pub x: f32,
    pub y: f32,
    pub scale: [f32; 2],
}

/// A glyph placed: its box in the 640 × 480 space and its field's
/// rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub uv: [f32; 4],
}

/// Collects a glyph's outline as polylines in game pixels (y down from
/// the baseline), its curves flattened.
struct Flatten {
    sx: f32,
    sy: f32,
    loops: Vec<Vec<[f32; 2]>>,
    cur: Vec<[f32; 2]>,
}

impl Flatten {
    fn p(&self, x: f32, y: f32) -> [f32; 2] {
        [x * self.sx, -y * self.sy]
    }

    fn steps(&self, a: [f32; 2], b: [f32; 2]) -> usize {
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        ((l * 6.0).sqrt().ceil() as usize).clamp(2, 32)
    }
}

impl OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.cur.len() > 2 {
            self.loops.push(std::mem::take(&mut self.cur));
        }
        self.cur.clear();
        let p = self.p(x, y);
        self.cur.push(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.cur.push(p);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let a = *self.cur.last().unwrap_or(&[0.0, 0.0]);
        let (c, b) = (self.p(x1, y1), self.p(x, y));
        let n = self.steps(a, b).max(self.steps(a, c));
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.cur.push([u * u * a[0] + 2.0 * u * t * c[0] + t * t * b[0], u * u * a[1] + 2.0 * u * t * c[1] + t * t * b[1]]);
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let a = *self.cur.last().unwrap_or(&[0.0, 0.0]);
        let (c1, c2, b) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        let n = self.steps(a, b).max(self.steps(a, c1)).max(self.steps(c2, b));
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            self.cur.push([w[0] * a[0] + w[1] * c1[0] + w[2] * c2[0] + w[3] * b[0], w[0] * a[1] + w[1] * c1[1] + w[2] * c2[1] + w[3] * b[1]]);
        }
    }

    fn close(&mut self) {
        if self.cur.len() > 2 {
            self.loops.push(std::mem::take(&mut self.cur));
        }
        self.cur.clear();
    }
}

/// The character a game code is: Unicode (Latin-1 below 0x100; the
/// fonts' codes above it are Unicode's: œ, the dashes and quotes, …, ™).
fn char_of(code: u16) -> Option<char> {
    char::from_u32(u32::from(code))
}

/// The atlas's width in texels.
const ATLAS_WIDTH: u32 = 2048;

/// `spec`'s face fitted to `game`: its weight `weight + bolder` (the
/// `wght` axis when it has one; else its outline grown by `bolder / 100 ×
/// 4%` of the cap height), letters `size` × the game's cap height. None
/// when the file can't be read.
pub fn fit(spec: &Face, weight: f32, bolder: f32, game: &GameFont, size: f32) -> Option<Fitted> {
    fit_spread(spec, weight, bolder, game, size, SDF_SPREAD)
}

/// [`fit`] with fields `spread` game pixels either side of the edge (the
/// HUD's pictures of characters, whose outlines are drawn from the field
/// further out than the text's edge).
pub fn fit_spread(spec: &Face, weight: f32, bolder: f32, game: &GameFont, size: f32, spread: f32) -> Option<Fitted> {
    let mut face = TtfFace::parse(spec.data, 0).ok()?;
    let wght = Tag::from_bytes(b"wght");
    let axis = face.variation_axes().into_iter().find(|a| a.tag == wght);
    let mut grow_units = 0.0;
    if let Some(a) = axis {
        face.set_variation(wght, (weight + bolder).clamp(a.min_value, a.max_value));
    } else {
        grow_units = bolder / 100.0 * 0.04;
    }
    let ink = |c: u8| -> Option<f32> {
        let id = face.glyph_index(char::from(c))?;
        struct Nothing;
        impl OutlineBuilder for Nothing {
            fn move_to(&mut self, _: f32, _: f32) {}
            fn line_to(&mut self, _: f32, _: f32) {}
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
            fn close(&mut self) {}
        }
        let r = face.outline_glyph(id, &mut Nothing)?;
        Some(f32::from(r.y_max) - f32::from(r.y_min))
    };
    let caps: Vec<f32> = CAPS.iter().filter_map(|&c| ink(c)).collect();
    let face_cap = caps.iter().sum::<f32>() / caps.len().max(1) as f32;
    if face_cap <= 0.0 || game.cap <= 0.0 {
        return None;
    }
    let sy = game.cap * size / face_cap;
    let glyph_of = |c: char| match spec.alternates.iter().find(|(a, _)| *a == c) {
        Some((_, name)) => face.glyph_index_by_name(name).or_else(|| face.glyph_index(c)),
        None => face.glyph_index(c),
    };
    let adv = |c: char| glyph_of(c).and_then(|id| face.glyph_hor_advance(id)).map(f32::from);
    let advs: Vec<f32> = AVERAGED.iter().filter_map(|&c| adv(char::from(c))).collect();
    let face_mean = advs.iter().sum::<f32>() / advs.len().max(1) as f32;
    let stretch = (game.mean_advance / (face_mean * sy)).clamp(0.8, 1.2);
    let sx = sy * stretch;
    // Tabular digits: each the widest digit's advance, centred in it.
    let digit = (b'0'..=b'9').filter_map(|c| adv(char::from(c))).fold(0.0f32, f32::max);
    let grow = grow_units * game.cap;
    let k = SDF_SCALE as usize;
    let pad = spread + 1.0;
    let mut glyphs = HashMap::new();
    // The fields, packed in shelves.
    let mut fields: Vec<(u16, usize, usize, Vec<u8>, VGlyph)> = Vec::new();
    let mut codes: Vec<u16> = game.glyphs.keys().copied().collect();
    codes.sort_unstable();
    for code in codes {
        let Some(mut ch) = char_of(code) else { continue };
        if game.caps_only && ch.is_lowercase() {
            let mut up = ch.to_uppercase();
            if let (Some(u), None) = (up.next(), up.next()) {
                ch = u;
            }
        }
        let Some(id) = glyph_of(ch) else { continue };
        let Some(a) = face.glyph_hor_advance(id).map(f32::from) else { continue };
        let (advance, shift) = if ch.is_ascii_digit() { (digit * sx, (digit - a) * 0.5 * sx) } else { (a * sx, 0.0) };
        let mut fl = Flatten { sx, sy, loops: Vec::new(), cur: Vec::new() };
        let has = face.outline_glyph(id, &mut fl).is_some();
        fl.close();
        if !has || fl.loops.is_empty() {
            glyphs.insert(code, VGlyph { uv: [0.0; 4], off: [0.0; 2], size: [0.0; 2], advance, ink: [0.0; 4] });
            continue;
        }
        let (mut b0, mut b1) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in fl.loops.iter().flatten() {
            b0 = [b0[0].min(p[0]), b0[1].min(p[1])];
            b1 = [b1[0].max(p[0]), b1[1].max(p[1])];
        }
        let (ox, oy) = ((b0[0] - pad).floor(), (b0[1] - pad).floor());
        let (w, h) = (((b1[0] + pad).ceil() - ox) as usize, ((b1[1] + pad).ceil() - oy) as usize);
        let o = outline::Outline { loops: fl.loops.iter().map(|lp| lp.iter().map(|p| [p[0] - ox, p[1] - oy]).collect()).collect() };
        let field = outline::field_with(&o, w, h, k, spread, true, grow);
        let g = VGlyph { uv: [0.0; 4], off: [ox + shift, oy + game.baseline], size: [w as f32, h as f32], advance, ink: [b0[0] + shift, b0[1] + game.baseline, b1[0] + shift, b1[1] + game.baseline] };
        fields.push((code, w * k, h * k, field, g));
    }
    // Tallest first, in rows of the atlas's width.
    fields.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    let aw = ATLAS_WIDTH as usize;
    let (mut x, mut y, mut row) = (0usize, 0usize, 0usize);
    let mut places = Vec::with_capacity(fields.len());
    for (_, fw, fh, _, _) in &fields {
        if x + fw > aw {
            (x, y, row) = (0, y + row, 0);
        }
        places.push((x, y));
        x += fw;
        row = row.max(*fh);
    }
    let ah = (y + row).max(1);
    let mut data = vec![0u8; aw * ah];
    for ((code, fw, fh, field, mut g), (px, py)) in fields.into_iter().zip(places) {
        for r in 0..fh {
            data[(py + r) * aw + px..(py + r) * aw + px + fw].copy_from_slice(&field[r * fw..(r + 1) * fw]);
        }
        g.uv = [px as f32 / aw as f32, py as f32 / ah as f32, (px + fw) as f32 / aw as f32, (py + fh) as f32 / ah as f32];
        glyphs.insert(code, g);
    }
    Some(Fitted { sdf: Sdf { width: aw as u32, height: ah as u32, data }, glyphs, scale: [sx, sy], cap: game.cap, spread })
}

impl Fitted {
    /// A string the game laid out (`pens`, one scale) set in the face:
    /// each glyph's box, none for a glyph with no ink. None when the face
    /// lacks one of its characters (the string stays the game's).
    pub fn layout(&self, game: &GameFont, pens: &[Pen], spacing: Spacing) -> Option<Vec<Option<Placed>>> {
        let first = pens.first()?;
        let last = pens.last()?;
        let [sx, sy] = first.scale;
        let v: Vec<&VGlyph> = pens.iter().map(|p| self.glyphs.get(&p.code)).collect::<Option<_>>()?;
        let gadv: Vec<f32> = pens.iter().map(|p| game.glyphs.get(&p.code).map_or(0.0, |g| g.advance)).collect();
        let n = pens.len();
        // Where each glyph's pen goes, and the horizontal squeeze.
        let (xs, q): (Vec<f32>, f32) = match spacing {
            Spacing::Game => (pens.iter().zip(&v).zip(&gadv).map(|((p, g), a)| p.x + (a - g.advance) * 0.5 * sx).collect(), 1.0),
            Spacing::Font => {
                let width = last.x + gadv[n - 1] * sx - first.x;
                let font: f32 = v.iter().map(|g| g.advance).sum::<f32>() * sx;
                // Wider than the game's: the letters narrowed to fit with
                // the face's own spacing (to 70% at most), not crowded.
                let q = if font > width && font > 0.0 { (width / font).clamp(0.7, 1.0) } else { 1.0 };
                let slack = (width - font * q) / n as f32;
                let mut pen = first.x;
                let xs = v
                    .iter()
                    .enumerate()
                    .map(|(i, g)| {
                        let x = pen + slack * (i as f32 + 0.5);
                        pen += g.advance * sx * q;
                        x
                    })
                    .collect();
                (xs, q)
            }
        };
        Some(
            pens.iter()
                .zip(&v)
                .zip(xs)
                .map(|((p, g), x)| {
                    (g.size[0] > 0.0).then(|| Placed { pos: [x + g.off[0] * sx * q, p.y + g.off[1] * sy], size: [g.size[0] * sx * q, g.size[1] * sy], uv: g.uv })
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    /// A game font of the space, H (cap 10 on a baseline 12 below the pen)
    /// and the digits 0 and 1, advances 4, 8, 7, 7.
    fn game() -> GameFont {
        let mut glyphs = HashMap::new();
        let mut by_rect = HashMap::new();
        for (i, (c, adv, ink)) in [(b' ', 4.0, None), (b'H', 8.0, Some([2.0, 12.0])), (b'0', 7.0, Some([2.0, 12.0])), (b'1', 7.0, Some([2.0, 12.0]))].into_iter().enumerate() {
            let rect = [i as u16 * 10, 0, 8, 14];
            glyphs.insert(u16::from(c), GameGlyph { code: u16::from(c), rect, left: 0.0, top: 0.0, advance: adv, ink });
            by_rect.insert(rect, u16::from(c));
        }
        GameFont { glyphs, by_rect, atlas: [64, 16], cap: 10.0, baseline: 12.0, mean_advance: 7.3, caps_only: false }
    }

    #[test]
    fn faces_fit_with_the_game_cap_height() {
        let g = game();
        for f in &FACES {
            let face = TtfFace::parse(f.data, 0).unwrap();
            for (c, name) in f.alternates {
                assert!(face.glyph_index_by_name(name).is_some(), "{}: {c} {name}", f.name);
            }
            let fit = fit(f, f.weight[1], 0.0, &g, 1.0).expect(f.name);
            let h = fit.glyphs[&u16::from(b'H')];
            // The H's box: its ink 10 high (± the padding) on the baseline.
            let pad = SDF_SPREAD + 1.0;
            assert!((h.size[1] - (10.0 + 2.0 * pad)).abs() <= 2.0, "{}: {:?}", f.name, h);
            assert!((h.off[1] + h.size[1] - pad - 12.0).abs() <= 1.0, "{}: {:?}", f.name, h);
            // Tabular digits.
            assert_eq!(fit.glyphs[&u16::from(b'0')].advance, fit.glyphs[&u16::from(b'1')].advance);
            assert!(fit.glyphs[&u16::from(b' ')].size[0] == 0.0);
        }
    }

    #[test]
    fn a_string_keeps_the_game_width() {
        let g = game();
        let fit = fit(&FACES[0], 600.0, 0.0, &g, 1.0).unwrap();
        // "H01" at 2× from x = 100: the game's pens 100, 116, 130; ends 144.
        let pens: Vec<Pen> = [(b'H', 100.0), (b'0', 116.0), (b'1', 130.0)].iter().map(|&(c, x)| Pen { code: u16::from(c), x, y: 50.0, scale: [2.0, 2.0] }).collect();
        let out = fit.layout(&g, &pens, Spacing::Font).unwrap();
        let ink: Vec<[f32; 2]> = out.iter().flatten().map(|p| [p.pos[0], p.pos[0] + p.size[0]]).collect();
        // Within the game's extent (the boxes carry the padding).
        let pad = (SDF_SPREAD + 1.0) * 2.0;
        assert!(ink[0][0] + pad >= 100.0 - 2.0 && ink[2][1] - pad <= 144.0 + 2.0, "{ink:?}");
        // A character the face lacks: none.
        assert!(fit.layout(&g, &[Pen { code: 0x2000, x: 0.0, y: 0.0, scale: [1.0; 2] }], Spacing::Font).is_none());
        // The game's cells: each glyph centred on its own.
        let cells = fit.layout(&g, &pens, Spacing::Game).unwrap();
        let mid = |p: &Placed| p.pos[0] + p.size[0] * 0.5;
        assert!((mid(cells[1].as_ref().unwrap()) - (116.0 + 7.0)).abs() < 2.0);
    }

    #[test]
    fn finds_glyphs_by_their_rectangles() {
        let g = game();
        assert_eq!(g.by_uv([10.0 / 64.0, 0.0, 18.0 / 64.0, 14.0 / 16.0]).map(|g| g.code), Some(u16::from(b'H')));
        // Upside down too.
        assert_eq!(g.by_uv([10.0 / 64.0, 14.0 / 16.0, 18.0 / 64.0, 0.0]).map(|g| g.code), Some(u16::from(b'H')));
    }
}
