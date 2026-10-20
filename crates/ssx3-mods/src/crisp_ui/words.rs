//! The HUD's pictures of characters and words (`docs/mods.md`, crisp-ui,
//! *Pictures of characters*): what each says, its look measured from the
//! picture ([`WordStyle`]: the fill's colours top and bottom, the outline's
//! colour and width, each line's box), and two ways to draw it sharp:
//!
//! - [`trace`]: the picture's own shapes, two outlines traced as the
//!   fonts' glyphs are ([`super::outline`], corners kept): the fill's and
//!   the whole ink's, each a distance field (red and green of one texture);
//!   kept when, drawn back at the picture's size in the measured colours,
//!   it matches the picture ([`TraceCheck`]).
//! - [`set`]: its text in a vector face ([`crate::vector_font`]), each
//!   line fitted to the fill's box in the picture, the outline drawn from
//!   the face's field a distance out.
//!
//! The game side draws either through `crisp-ui`'s shader, a mesh over the
//! picture's quad as a unit square, so the game's own motion of the quad
//! (its growth, fade, pop) moves it.

use super::outline;
use crate::vector_font::Fitted;

/// What kind of lettering a picture holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordKind {
    /// Plain characters (the place's numerals, which the countdown shows
    /// too, its suffixes, the slash): set in the face with `font =
    /// orbitron | exo2`.
    Plain,
    /// A stylised word (GO!, FINISH!, TIME'S UP, …): set in the face only
    /// with `stylised = font`.
    Stylised,
}

/// A picture of characters: its texture record's name, what it says (lines
/// split by `\n`) and its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordPicture {
    pub name: &'static str,
    pub text: &'static str,
    pub kind: WordKind,
}

const fn w(name: &'static str, text: &'static str, kind: WordKind) -> WordPicture {
    WordPicture { name, text, kind }
}

/// The HUD's (`OV`'s) pictures of characters (`hud text1` and `hudelem`).
pub const WORD_PICTURES: [WordPicture; 20] = [
    w("nm1w", "1", WordKind::Plain),
    w("nm2w", "2", WordKind::Plain),
    w("nm3w", "3", WordKind::Plain),
    w("nm4w", "4", WordKind::Plain),
    w("nm5w", "5", WordKind::Plain),
    w("nm6w", "6", WordKind::Plain),
    w("st_w", "ST", WordKind::Plain),
    w("nd_w", "ND", WordKind::Plain),
    w("rd_w", "RD", WordKind::Plain),
    w("th_w", "TH", WordKind::Plain),
    w("slash", "/", WordKind::Plain),
    w("go", "GO!", WordKind::Stylised),
    w("fini", "FINISH!", WordKind::Stylised),
    w("timeup", "TIME'S UP", WordKind::Stylised),
    w("ckpt", "CHECKPOINT", WordKind::Stylised),
    w("tmbo", "TIME BONUS", WordKind::Stylised),
    w("knkd", "KNOCKDOWN", WordKind::Stylised),
    w("Off Limits", "OFF\nLIMITS", WordKind::Stylised),
    w("monster trick", "MONSTER\nTRICK", WordKind::Stylised),
    w("stylebonus", "STYLE\nBONUS", WordKind::Stylised),
];

/// The picture a texture record names, if it holds characters.
pub fn word(name: &str) -> Option<&'static WordPicture> {
    WORD_PICTURES.iter().find(|w| w.name == name)
}

/// The face's field's range for the pictures of characters (face pixels
/// either side of the edge): room for their outlines, 2.6–4.7 of the
/// pictures' pixels, 2–3 of the face's.
pub const FACE_SPREAD: f32 = 4.0;

/// Texels a picture's pixel in a traced word's field.
pub const WORD_SCALE: usize = 4;
/// The distance a traced word's field holds either side of an edge, in the
/// picture's pixels.
pub const WORD_SPREAD: f32 = 2.0;

/// A word picture's look, measured from its pixels. Colours are straight
/// sRGB, 0..1; boxes are fractions of the picture (left, top, right,
/// bottom).
#[derive(Debug, Clone, PartialEq)]
pub struct WordStyle {
    /// The fill's colour at the picture's top and bottom (a vertical
    /// gradient, extrapolated from its ink's top and bottom quarters).
    pub fill: [[f32; 4]; 2],
    /// The outline's colour.
    pub outline: [f32; 4],
    /// The outline's width, in the picture's pixels (0: none).
    pub width: f32,
    /// Each line's fill box (one when the fill's rows don't part as the
    /// text's lines do: the lines then share its height).
    pub lines: Vec<[f32; 4]>,
    /// The picture's size in pixels.
    pub size: [usize; 2],
}

fn lum(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The pixel `i`'s colour (0..1) and alpha.
fn px(rgba: &[u8], i: usize) -> ([f32; 3], f32) {
    let p = &rgba[i * 4..i * 4 + 4];
    ([f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0], f32::from(p[3]) / 255.0)
}

/// How far a colour is from the outline's toward the fill's (0..1).
fn fillness(c: [f32; 3], fill: [f32; 3], out: [f32; 3]) -> f32 {
    let d = [fill[0] - out[0], fill[1] - out[1], fill[2] - out[2]];
    let dd = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if dd < 1e-6 {
        return 1.0;
    }
    (((c[0] - out[0]) * d[0] + (c[1] - out[1]) * d[1] + (c[2] - out[2]) * d[2]) / dd).clamp(0.0, 1.0)
}

/// The word's look (`lines`: its text's lines), from its picture
/// (`rgba`, straight, `w × h`); none when it has no ink.
pub fn style(rgba: &[u8], w: usize, h: usize, lines: usize) -> Option<WordStyle> {
    let n = w * h;
    // The opaque pixels' colours split in two (2-means from the darkest
    // and the brightest): the brighter the fill, the darker the outline.
    let solid: Vec<[f32; 3]> = (0..n).map(|i| px(rgba, i)).filter(|(_, a)| *a >= 0.9).map(|(c, _)| c).collect();
    if solid.is_empty() {
        return None;
    }
    let mut hi = *solid.iter().max_by(|a, b| lum(**a).total_cmp(&lum(**b)))?;
    let mut lo = *solid.iter().min_by(|a, b| lum(**a).total_cmp(&lum(**b)))?;
    for _ in 0..12 {
        let (mut sh, mut sl, mut nh, mut nl) = ([0.0f32; 3], [0.0f32; 3], 0.0f32, 0.0f32);
        for c in &solid {
            let dh: f32 = (0..3).map(|k| (c[k] - hi[k]).powi(2)).sum();
            let dl: f32 = (0..3).map(|k| (c[k] - lo[k]).powi(2)).sum();
            if dh <= dl {
                (0..3).for_each(|k| sh[k] += c[k]);
                nh += 1.0;
            } else {
                (0..3).for_each(|k| sl[k] += c[k]);
                nl += 1.0;
            }
        }
        if nh > 0.0 {
            hi = sh.map(|v| v / nh);
        }
        if nl > 0.0 {
            lo = sl.map(|v| v / nl);
        }
    }
    let two_tone = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt() > 0.15;
    let out = if two_tone { lo } else { hi };
    // The fill's coverage: alpha × how fill-coloured a pixel is.
    let cov = fill_coverage(rgba, w, h, hi, out);
    let filled = |x: usize, y: usize| cov[y * w + x] >= 0.5;
    // The fill's rows, in runs parted by empty rows.
    let rows: Vec<bool> = (0..h).map(|y| (0..w).any(|x| filled(x, y))).collect();
    let mut runs: Vec<[usize; 2]> = Vec::new();
    for (y, &r) in rows.iter().enumerate() {
        if r {
            match runs.last_mut() {
                Some(run) if run[1] == y => run[1] = y + 1,
                _ => runs.push([y, y + 1]),
            }
        }
    }
    if runs.is_empty() {
        return None;
    }
    let cols = |y0: usize, y1: usize| -> [usize; 2] {
        let xs: Vec<usize> = (0..w).filter(|&x| (y0..y1).any(|y| filled(x, y))).collect();
        [xs[0], xs[xs.len() - 1] + 1]
    };
    let unit = |x0: usize, y0: usize, x1: usize, y1: usize| [x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32];
    let (top, bottom) = (runs[0][0], runs[runs.len() - 1][1]);
    let line_boxes: Vec<[f32; 4]> = if runs.len() == lines {
        runs.iter().map(|r| {
            let c = cols(r[0], r[1]);
            unit(c[0], r[0], c[1], r[1])
        }).collect()
    } else {
        let c = cols(top, bottom);
        let step = (bottom - top) as f32 / lines as f32;
        (0..lines).map(|i| [c[0] as f32 / w as f32, (top as f32 + step * i as f32) / h as f32, c[1] as f32 / w as f32, (top as f32 + step * (i + 1) as f32) / h as f32]).collect()
    };
    // The fill's gradient: its colour in the ink's top and bottom
    // quarters, extrapolated to the picture's top and bottom.
    let band = |y0: usize, y1: usize| -> Option<[f32; 3]> {
        let (mut s, mut k) = ([0.0f32; 3], 0.0f32);
        for y in y0..y1 {
            for x in 0..w {
                let (c, a) = px(rgba, y * w + x);
                if a >= 0.9 && cov[y * w + x] >= 0.9 {
                    (0..3).for_each(|j| s[j] += c[j]);
                    k += 1.0;
                }
            }
        }
        (k > 0.0).then(|| s.map(|v| v / k))
    };
    let q = ((bottom - top) / 4).max(1);
    let (ct, cb) = (band(top, top + q).unwrap_or(hi), band(bottom - q, bottom).unwrap_or(hi));
    let (yt, yb) = ((top as f32 + q as f32 * 0.5) / h as f32, (bottom as f32 - q as f32 * 0.5) / h as f32);
    let at = |y: f32| -> [f32; 4] {
        let t = if yb > yt { (y - yt) / (yb - yt) } else { 0.0 };
        [(ct[0] + (cb[0] - ct[0]) * t).clamp(0.0, 1.0), (ct[1] + (cb[1] - ct[1]) * t).clamp(0.0, 1.0), (ct[2] + (cb[2] - ct[2]) * t).clamp(0.0, 1.0), 1.0]
    };
    // The outline's width: its pixels over the fill's edge's.
    let mut width = 0.0;
    if two_tone {
        let outline_px = (0..n).filter(|&i| px(rgba, i).1 >= 0.5 && cov[i] < 0.5).count();
        let edge = (0..n)
            .filter(|&i| {
                let (x, y) = (i % w, i / w);
                filled(x, y) && [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)].iter().any(|&(a, b)| a >= w || b >= h || !filled(a, b))
            })
            .count();
        width = outline_px as f32 / edge.max(1) as f32;
    }
    Some(WordStyle { fill: [at(0.0), at(1.0)], outline: [out[0], out[1], out[2], 1.0], width, lines: line_boxes, size: [w, h] })
}

/// The fill's coverage of each pixel: its alpha × how fill-coloured it is.
fn fill_coverage(rgba: &[u8], w: usize, h: usize, fill: [f32; 3], out: [f32; 3]) -> Vec<f32> {
    (0..w * h)
        .map(|i| {
            let (c, a) = px(rgba, i);
            a * fillness(c, fill, out)
        })
        .collect()
}

/// A traced word: its fields (red the fill's, green the whole ink's, each
/// [`WORD_SCALE`] texels a pixel over ±[`WORD_SPREAD`]), and its check.
#[derive(Debug, Clone)]
pub struct TracedWord {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    pub check: TraceCheck,
}

/// How a traced word drawn back at its picture's size (in the measured
/// colours) differs from the picture: the outlines' own checks (the
/// fonts', [`outline::Fit`]) and the colour's (the largest premultiplied
/// channel's difference).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceCheck {
    pub fill: outline::Fit,
    pub ink: outline::Fit,
    /// The mean colour difference over the pixels either covers.
    pub mean: f32,
    /// The share of those pixels off by more than [`BAD`].
    pub bad: f32,
}

/// A pixel's colour is off when it differs by more than this.
pub const BAD: f32 = 0.25;
/// The colour check's budget: the mean, and the share of bad pixels.
pub const MAX_COLOUR_MEAN: f32 = 0.06;
pub const MAX_BAD: f32 = 0.08;

impl TraceCheck {
    /// The outlines within the fonts' budget and the colours within this.
    pub fn passes(&self) -> bool {
        self.fill.passes() && self.ink.passes() && self.mean <= MAX_COLOUR_MEAN && self.bad <= MAX_BAD
    }
}

/// The picture's two outlines traced, their fields and the check.
pub fn trace(rgba: &[u8], w: usize, h: usize, s: &WordStyle) -> TracedWord {
    let out_c = [s.outline[0], s.outline[1], s.outline[2]];
    // The fill measured against the gradient's colour at its row.
    let cov: Vec<f32> = if s.width > 0.0 {
        (0..w * h)
            .map(|i| {
                let t = (i / w) as f32 / h.max(1) as f32;
                let f = [0, 1, 2].map(|k| s.fill[0][k] + (s.fill[1][k] - s.fill[0][k]) * t);
                let (c, a) = px(rgba, i);
                a * fillness(c, f, out_c)
            })
            .collect()
    } else {
        (0..w * h).map(|i| px(rgba, i).1).collect()
    };
    let ink: Vec<f32> = (0..w * h).map(|i| px(rgba, i).1).collect();
    let (of, oi) = (outline::outline(&cov, w, h), outline::outline(&ink, w, h));
    let (ff, fi) = (outline::field(&of, w, h, WORD_SCALE, WORD_SPREAD), outline::field(&oi, w, h, WORD_SCALE, WORD_SPREAD));
    let data: Vec<u8> = ff.iter().zip(&fi).flat_map(|(a, b)| [*a, *b]).collect();
    // Drawn back: the fill over the outline's colour, within the ink.
    let (rf, ri) = (outline::rasterize(&of, w, h, 8), outline::rasterize(&oi, w, h, 8));
    let (mut sum, mut n, mut bad) = (0.0f32, 0usize, 0usize);
    for i in 0..w * h {
        let (c, a) = px(rgba, i);
        let ia = ri[i].max(rf[i]);
        if a <= 0.0 && ia <= 0.0 {
            continue;
        }
        let t = (i / w) as f32 / h.max(1) as f32;
        let fa = rf[i].min(ia);
        let mut d = (a - ia).abs();
        for k in 0..3 {
            let f = s.fill[0][k] + (s.fill[1][k] - s.fill[0][k]) * t;
            let drawn = (out_c[k] * (ia - fa) + f * fa).clamp(0.0, 1.0);
            d = d.max((drawn - c[k] * a).abs());
        }
        sum += d;
        n += 1;
        bad += usize::from(d > BAD);
    }
    let n1 = n.max(1) as f32;
    let check = TraceCheck { fill: outline::check(&of, &cov, w, h), ink: outline::check(&oi, &ink, w, h), mean: sum / n1, bad: bad as f32 / n1 };
    TracedWord { width: (w * WORD_SCALE) as u32, height: (h * WORD_SCALE) as u32, data, check }
}

/// [`trace`] through the cache (`dir`, [`super::cache_dir`]), only when
/// its check passes (else none, also cached).
pub fn trace_cached(rgba: &[u8], w: usize, h: usize, s: &WordStyle, dir: Option<&std::path::Path>) -> Option<TracedWord> {
    let name = format!("word-{:016x}.sdf", super::key(&[rgba, &(w as u32).to_le_bytes(), &(h as u32).to_le_bytes(), &WORD_SCALE.to_le_bytes(), &WORD_SPREAD.to_le_bytes()]));
    const MAGIC: &[u8; 8] = b"SSX3WRD1";
    if let Some(body) = super::cache_read(dir, &name, MAGIC)
        && body.len() >= 9
    {
        let (fw, fh) = (u32::from_le_bytes(body[1..5].try_into().ok()?), u32::from_le_bytes(body[5..9].try_into().ok()?));
        if body[0] == 0 {
            return None;
        }
        if body.len() == 9 + (fw * fh * 2) as usize {
            let check = TraceCheck { fill: outline::Fit { worst: 0.0, mean: 0.0, over: 0 }, ink: outline::Fit { worst: 0.0, mean: 0.0, over: 0 }, mean: 0.0, bad: 0.0 };
            return Some(TracedWord { width: fw, height: fh, data: body[9..].to_vec(), check });
        }
    }
    let t = trace(rgba, w, h, s);
    let ok = t.check.passes();
    let mut body = vec![u8::from(ok)];
    body.extend_from_slice(&t.width.to_le_bytes());
    body.extend_from_slice(&t.height.to_le_bytes());
    if ok {
        body.extend_from_slice(&t.data);
    }
    super::cache_write(dir, &name, MAGIC, &body);
    ok.then_some(t)
}

/// A glyph of a word set in the face: its box over the picture as a unit
/// square, and its field's rectangle in the face's atlas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetGlyph {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub uv: [f32; 4],
}

/// A word set in the face: its glyphs, and the outline's distance out
/// from the letters' edge as a share of the face field's range (the
/// shader's offset: the field's 0..1 is ±[`Fitted::spread`] face pixels).
#[derive(Debug, Clone, PartialEq)]
pub struct SetWord {
    pub glyphs: Vec<SetGlyph>,
    pub outline: f32,
}

/// The word `text` set in the face `fitted`, each line fitted to its fill
/// box in the picture ([`WordStyle::lines`]): its ink as tall as the box,
/// as wide too (the gaps between letters widened, or the letters narrowed
/// to fit). None when the face lacks a character.
pub fn set(fitted: &Fitted, text: &str, s: &WordStyle) -> Option<SetWord> {
    let spread = fitted.spread;
    let mut glyphs = Vec::new();
    let mut scale_y = 0.0f32;
    let (pw, ph) = (s.size[0] as f32, s.size[1] as f32);
    for (line, b) in text.split('\n').zip(&s.lines) {
        let codes: Vec<u16> = line.chars().map(|c| u16::try_from(u32::from(c)).ok()).collect::<Option<_>>()?;
        let gs: Vec<_> = codes.iter().map(|c| fitted.glyphs.get(c).copied()).collect::<Option<_>>()?;
        // The line's ink at scale 1, from a pen at 0.
        let (mut pen, mut pens) = (0.0f32, Vec::new());
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for g in &gs {
            pens.push(pen);
            if g.size[0] > 0.0 {
                x0 = x0.min(pen + g.ink[0]);
                x1 = x1.max(pen + g.ink[2]);
                y0 = y0.min(g.ink[1]);
                y1 = y1.max(g.ink[3]);
            }
            pen += g.advance;
        }
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        // The box in the picture's pixels.
        let (bx0, by0, bw, bh) = (b[0] * pw, b[1] * ph, (b[2] - b[0]) * pw, (b[3] - b[1]) * ph);
        let sy = bh / (y1 - y0);
        let mut sx = sy;
        let inked: Vec<usize> = (0..gs.len()).filter(|&i| gs[i].size[0] > 0.0).collect();
        let gaps = inked.len().saturating_sub(1) as f32;
        let mut extra = bw - (x1 - x0) * sx;
        if extra < 0.0 || gaps == 0.0 {
            sx = bw / (x1 - x0);
            extra = 0.0;
        }
        let per_gap = if gaps > 0.0 { extra / gaps } else { 0.0 };
        scale_y = scale_y.max(sy);
        let mut k = 0.0;
        for (i, g) in gs.iter().enumerate() {
            if g.size[0] <= 0.0 {
                continue;
            }
            let x = bx0 + (pens[i] + g.off[0] - x0) * sx + k * per_gap;
            let y = by0 + (g.off[1] - y0) * sy;
            glyphs.push(SetGlyph { pos: [x / pw, y / ph], size: [g.size[0] * sx / pw, g.size[1] * sy / ph], uv: g.uv });
            k += 1.0;
        }
    }
    if glyphs.is_empty() {
        return None;
    }
    // The outline's width in face pixels, kept within the field's range
    // (with room for the edge's blend).
    let face_px = if scale_y > 0.0 { s.width / scale_y } else { 0.0 };
    let outline = face_px.min(spread * 0.85) / (2.0 * spread);
    Some(SetWord { glyphs, outline })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white bar with a 2-pixel dark outline, `w × h`, on clear.
    fn bar(w: usize, h: usize) -> Vec<u8> {
        let mut v = vec![0u8; w * h * 4];
        for y in 2..h - 2 {
            for x in 2..w - 2 {
                let inner = (4..w - 4).contains(&x) && (4..h - 4).contains(&y);
                let c = if inner { [255, 255, 255, 255] } else { [0, 60, 60, 255] };
                v[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&c);
            }
        }
        v
    }

    #[test]
    fn a_bar_measured_and_traced() {
        let (w, h) = (30, 16);
        let rgba = bar(w, h);
        let s = style(&rgba, w, h, 1).unwrap();
        assert!(s.fill[0][0] > 0.95 && s.outline[0] < 0.05 && (s.outline[1] - 60.0 / 255.0).abs() < 0.01);
        assert!((s.width - 2.0).abs() < 0.5, "{}", s.width);
        assert_eq!(s.lines, vec![[4.0 / 30.0, 4.0 / 16.0, 26.0 / 30.0, 12.0 / 16.0]]);
        let t = trace(&rgba, w, h, &s);
        assert!(t.check.passes(), "{:?}", t.check);
        assert_eq!(t.data.len(), w * h * WORD_SCALE * WORD_SCALE * 2);
    }

    #[test]
    fn two_lines_found_apart() {
        let (w, h) = (20, 20);
        let mut rgba = vec![0u8; w * h * 4];
        for y in (2..7).chain(11..18) {
            for x in 3..17 {
                rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[255, 128, 0, 255]);
            }
        }
        let s = style(&rgba, w, h, 2).unwrap();
        assert_eq!(s.width, 0.0);
        assert_eq!(s.lines.len(), 2);
        assert_eq!(s.lines[1][1], 11.0 / 20.0);
    }

    #[test]
    fn the_table_names_each_once() {
        for (i, a) in WORD_PICTURES.iter().enumerate() {
            assert!(WORD_PICTURES[i + 1..].iter().all(|b| b.name != a.name));
        }
        assert_eq!(word("fini").map(|w| w.text), Some("FINISH!"));
    }
}
