//! The `crisp-ui` mod (`docs/mods.md`): the game's 2D UI sharp at any
//! resolution, made from the player's own data at first use and cached.
//!
//! - **Fonts** ([`font_sdf`]): each glyph of a font's atlas (4-bit coverage)
//!   traced into a smooth outline ([`outline`]: its staircases straight,
//!   its rounded corners curves, its corners sharp; checked against the
//!   bitmap) and turned into a signed distance field [`SDF_SCALE`] × its
//!   size, the exact distance to the outline (a glyph whose outline fails
//!   the check: its coverage upsampled by a Catmull-Rom spline and cut at
//!   one half); the game side draws the same quads
//!   (advances, offsets, shadows, colours: the game's) through a distance
//!   shader.
//! - **Flat pictures** ([`vectorize`]): a texture record's rectangle of a
//!   UI shape file whose pixels are a few flat colours ([`classify`]) traced
//!   by colour into outlines (visioncortex, the engine of vtracer), tessellated
//!   (lyon) and drawn as triangles; kept only when the triangles, drawn
//!   back at the picture's own size, match it ([`MAX_ERROR`], [`MAX_BAD`]).
//! - **Button glyphs** ([`glyphs`]): our own SVG drawings of the pad's
//!   buttons (`assets/crisp-ui/*.svg`), parsed by [`svg`], in place of the
//!   game's pictures of them.
//!
//! This crate holds the generation (no Bevy); the drawing is the game's
//! (`ssx3-game`'s `mods/crisp_ui.rs`).

use std::path::{Path, PathBuf};

use crate::{Mod, ModOption, OptionKind, Options};

pub mod svg;
pub mod outline;
mod trace;
pub mod words;
pub use words::{WORD_PICTURES, WordKind, WordPicture};

pub use trace::{Class, Out, Outcome, Shape, Vert, classify, error, map_through, rasterize, trace, vectorize};

/// The mod's options.
pub const OPTIONS: [ModOption; 11] = [
    ModOption { key: "fonts", label: "Sharp text", about: "The fonts drawn from distance fields made from their glyphs: sharp edges at any size; the game's letters, places and colours.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "images", label: "Vector pictures", about: "The UI's flat-coloured pictures (icons, arrows, badges) traced into shapes and drawn as geometry; the others stay the game's.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "glyphs", label: "Button glyphs", about: "The pad's buttons drawn from the port's own vector glyphs instead of the game's pictures of them.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "softness", label: "Edge softness", about: "The text's edges' blend in screen pixels: 1 one pixel, lower harder, higher softer.", unit: "px", kind: OptionKind::Range { min: 0.5, max: 2.0, step: 0.25 }, default: 1.0 },
    ModOption { key: "font", label: "Font", about: "game: the game's own glyphs, smoothed; orbitron or exo2: a bundled vector typeface like them (SIL OFL), in the game's places, sizes and colours, and the HUD's numerals and place suffixes with it.", unit: "", kind: OptionKind::Named(&FONT_NAMES), default: 0.0 },
    ModOption { key: "font_hud", label: "Face: HUD text", about: "With a vector font: the race HUD's font (HUDFONT: the clock, speed, score, trick names) in the face.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "font_menus", label: "Face: menu text", about: "With a vector font: the menus' font (FEFONT: the front end, the pause menu, popups, results) in the face.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "font_weight", label: "Face weight", about: "With a vector font: lighter or bolder than the face's default (its weight axis).", unit: "", kind: OptionKind::Range { min: -300.0, max: 300.0, step: 50.0 }, default: 0.0 },
    ModOption { key: "font_size", label: "Face size", about: "With a vector font: the letters' height, × the game font's cap height (the places and spacing stay the game's).", unit: "x", kind: OptionKind::Range { min: 0.85, max: 1.15, step: 0.05 }, default: 1.0 },
    ModOption { key: "font_spacing", label: "Face spacing", about: "With a vector font. font: the face's own spacing, each string fitted to the game's width; game: each letter centred where the game's is.", unit: "", kind: OptionKind::Named(&["font", "game"]), default: 0.0 },
    ModOption { key: "stylised", label: "Stylised words", about: "With a vector font: traced: the HUD's stylised words (GO, FINISH!, TIME UP) stay the game's pictures, traced; font: set in the face, in the pictures' boxes, colours and motion.", unit: "", kind: OptionKind::Named(&["traced", "font"]), default: 0.0 },
];

/// `font`'s values: the game's glyphs, then [`crate::vector_font::FACES`].
const FONT_NAMES: [&str; 3] = ["game", "orbitron", "exo2"];

/// What a run asks of the mod (all off when the mod is).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub fonts: bool,
    pub images: bool,
    pub glyphs: bool,
    pub softness: f32,
}

impl Settings {
    pub const OFF: Settings = Settings { fonts: false, images: false, glyphs: false, softness: 1.0 };

    pub fn of(on: bool, options: &Options) -> Settings {
        if !on {
            return Settings::OFF;
        }
        let m = Mod::CrispUi;
        Settings { fonts: options.get(m, "fonts") != 0.0, images: options.get(m, "images") != 0.0, glyphs: options.get(m, "glyphs") != 0.0, softness: options.get(m, "softness") }
    }

    pub fn any(self) -> bool {
        self.fonts || self.images || self.glyphs
    }
}

/// The distance fields' resolution: texels a font pixel a side.
pub const SDF_SCALE: u32 = 8;
/// The distance a field holds either side of the edge, in font pixels
/// (0 and 255 past it; 128 on the edge).
pub const SDF_SPREAD: f32 = 2.0;
/// The generation's version, part of every cache key: a change to it makes
/// everything again.
const VERSION: u32 = 3;

/// The folder the mod's generated files go in: `$SSX3_CACHE_DIR/crisp-ui`,
/// else the port's cache folder (`%LOCALAPPDATA%\ssx3-port\cache` on
/// Windows, `~/Library/Caches/ssx3-port` on macOS, `$XDG_CACHE_HOME/ssx3-port`
/// or `~/.cache/ssx3-port` elsewhere). Made from the player's disc; never
/// shipped.
pub fn cache_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if let Some(d) = var("SSX3_CACHE_DIR") {
        d
    } else if cfg!(windows) {
        var("LOCALAPPDATA")?.join("ssx3-port").join("cache")
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Caches/ssx3-port")
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))?.join("ssx3-port")
    };
    Some(base.join("crisp-ui"))
}

/// FNV-1a over the parts, with [`VERSION`]: the cache's keys.
pub fn key(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in VERSION.to_le_bytes().iter().chain(parts.iter().flat_map(|p| p.iter().chain(&[0xFF]))) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// A file of the cache read, none when absent or not `magic`'s.
fn cache_read(dir: Option<&Path>, name: &str, magic: &[u8; 8]) -> Option<Vec<u8>> {
    let data = std::fs::read(dir?.join(name)).ok()?;
    data.starts_with(magic).then(|| data[8..].to_vec())
}

/// A file of the cache written (through a temporary, so a reader never
/// sees half of one); failures ignored: the cache only saves time.
fn cache_write(dir: Option<&Path>, name: &str, magic: &[u8; 8], body: &[u8]) {
    let Some(dir) = dir else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    let mut data = magic.to_vec();
    data.extend_from_slice(body);
    if std::fs::write(&tmp, data).is_ok() && std::fs::rename(&tmp, dir.join(name)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// A distance field: one byte a texel, 128 on the edge, higher inside.
#[derive(Debug, Clone, PartialEq)]
pub struct Sdf {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// A glyph's coverage as the game draws it: alpha i × 128 / 15 of the
/// GS's 128 for the atlas's 4-bit i (`canvas::font_atlas`).
fn coverage(c: u8) -> f32 {
    f32::from(c / 17) / 15.0
}

/// The font's atlas as a distance field [`SDF_SCALE`] × its size, each
/// glyph's from its own rectangle (outside it nothing: the quads sample
/// only within it).
pub fn font_sdf(font: &ssx3_formats::sfn::Font) -> Sdf {
    font_sdf_with(font, true).0
}

/// A glyph's outline check ([`outline::check`]): its code, the fit
/// and whether the outline was taken.
pub type GlyphCheck = (u16, outline::Fit, bool);

/// [`font_sdf`], each glyph's field from its smooth outline
/// ([`outline`]) when `smooth` and the outline passes its check (else
/// from the upsampled bitmap, cut at one half), with the checks.
pub fn font_sdf_with(font: &ssx3_formats::sfn::Font, smooth: bool) -> (Sdf, Vec<GlyphCheck>) {
    let k = SDF_SCALE as usize;
    let (aw, ah) = (font.atlas_width as usize, font.atlas_height as usize);
    let (w, h) = (aw * k, ah * k);
    let mut data = vec![0u8; w * h];
    let mut checks = Vec::new();
    for g in &font.glyphs {
        let (gx, gy, gw, gh) = (usize::from(g.x), usize::from(g.y), usize::from(g.width), usize::from(g.height));
        if gw == 0 || gh == 0 || gx + gw > aw || gy + gh > ah {
            continue;
        }
        let cov = |x: i32, y: i32| -> f32 {
            if x < 0 || y < 0 || x as usize >= gw || y as usize >= gh {
                0.0
            } else {
                coverage(font.coverage[(gy + y as usize) * aw + gx + x as usize])
            }
        };
        let mut field = None;
        if smooth {
            let c: Vec<f32> = (0..gw * gh).map(|i| cov((i % gw) as i32, (i / gw) as i32)).collect();
            let o = outline::outline(&c, gw, gh);
            let fit = outline::check(&o, &c, gw, gh);
            let ok = fit.passes();
            checks.push((g.code, fit, ok));
            if ok {
                field = Some(outline::field(&o, gw, gh, k, SDF_SPREAD));
            }
        }
        let field = field.unwrap_or_else(|| glyph_field(gw, gh, k, cov));
        for y in 0..gh * k {
            let row = (gy * k + y) * w + gx * k;
            data[row..row + gw * k].copy_from_slice(&field[y * gw * k..(y + 1) * gw * k]);
        }
    }
    (Sdf { width: w as u32, height: h as u32, data }, checks)
}

/// [`font_sdf`] through the cache (`dir`, [`cache_dir`]): read when made
/// before from the same font, else made and written.
pub fn font_sdf_cached(font: &ssx3_formats::sfn::Font, dir: Option<&Path>) -> Sdf {
    let rects: Vec<u8> = font.glyphs.iter().flat_map(|g| [g.x.to_le_bytes(), g.y.to_le_bytes(), [g.width, g.height]].concat()).collect();
    let dims = [font.atlas_width.to_le_bytes(), font.atlas_height.to_le_bytes(), SDF_SCALE.to_le_bytes(), SDF_SPREAD.to_le_bytes()].concat();
    let name = format!("font-{:016x}.sdf", key(&[&font.coverage, &rects, &dims]));
    const MAGIC: &[u8; 8] = b"SSX3SDF1";
    if let Some(body) = cache_read(dir, &name, MAGIC)
        && body.len() >= 8
    {
        let w = u32::from_le_bytes(body[0..4].try_into().unwrap());
        let h = u32::from_le_bytes(body[4..8].try_into().unwrap());
        if body.len() == 8 + (w * h) as usize {
            return Sdf { width: w, height: h, data: body[8..].to_vec() };
        }
    }
    let sdf = font_sdf(font);
    let mut body = [sdf.width.to_le_bytes(), sdf.height.to_le_bytes()].concat();
    body.extend_from_slice(&sdf.data);
    cache_write(dir, &name, MAGIC, &body);
    sdf
}

/// The Catmull-Rom weights of the four taps around `t` (0..1 past the second).
fn catmull_rom(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [(-t3 + 2.0 * t2 - t) * 0.5, (3.0 * t3 - 5.0 * t2 + 2.0) * 0.5, (-3.0 * t3 + 4.0 * t2 + t) * 0.5, (t3 - t2) * 0.5]
}

/// One glyph's field, `gw × k` by `gh × k` bytes: its coverage (`cov`, by
/// pixel, 0 outside) upsampled, cut at one half, and each texel's distance
/// to the cut, in font pixels, mapped over ±[`SDF_SPREAD`].
fn glyph_field(gw: usize, gh: usize, k: usize, cov: impl Fn(i32, i32) -> f32) -> Vec<u8> {
    let (w, h) = (gw * k, gh * k);
    // Inside or not, a texel of the upsampled coverage (pixel centres at
    // i + 0.5), with a texel of outside around for the distances.
    let (pw, ph) = (w + 2, h + 2);
    let mut inside = vec![false; pw * ph];
    for y in 0..h {
        let fy = (y as f32 + 0.5) / k as f32 - 0.5;
        let (iy, ty) = (fy.floor() as i32, fy - fy.floor());
        let wy = catmull_rom(ty);
        for x in 0..w {
            let fx = (x as f32 + 0.5) / k as f32 - 0.5;
            let (ix, tx) = (fx.floor() as i32, fx - fx.floor());
            let wx = catmull_rom(tx);
            let mut v = 0.0;
            for (j, wyj) in wy.iter().enumerate() {
                for (i, wxi) in wx.iter().enumerate() {
                    v += wyj * wxi * cov(ix - 1 + i as i32, iy - 1 + j as i32);
                }
            }
            inside[(y + 1) * pw + x + 1] = v >= 0.5;
        }
    }
    let to_in = edt(&inside, pw, ph, true);
    let to_out = edt(&inside, pw, ph, false);
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = (y + 1) * pw + x + 1;
            // Texel centres to the nearest texel of the other side, less half
            // a texel: the edge between them.
            let d = if inside[i] { to_out[i].sqrt() - 0.5 } else { -(to_in[i].sqrt() - 0.5) };
            let v = 0.5 + d / k as f32 / (2.0 * SDF_SPREAD);
            out[y * w + x] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    out
}

/// The squared distance of every texel to the nearest texel whose `inside`
/// is `of` (Felzenszwalb and Huttenlocher's two passes).
fn edt(inside: &[bool], w: usize, h: usize, of: bool) -> Vec<f32> {
    // Farther than any texel (and small enough for f32's integers).
    let far = ((w + h) * (w + h)) as f32;
    let mut d: Vec<f32> = inside.iter().map(|&v| if v == of { 0.0 } else { far }).collect();
    let n = w.max(h);
    let (mut f, mut out, mut v, mut z) = (vec![0.0f32; n], vec![0.0f32; n], vec![0usize; n], vec![0.0f32; n + 1]);
    let mut pass = |d: &mut [f32], len: usize, at: &dyn Fn(usize) -> usize| {
        for (q, fq) in f.iter_mut().enumerate().take(len) {
            *fq = d[at(q)];
        }
        edt_1d(&f[..len], &mut out[..len], &mut v, &mut z);
        for (q, oq) in out.iter().enumerate().take(len) {
            d[at(q)] = *oq;
        }
    };
    for x in 0..w {
        pass(&mut d, h, &|q| q * w + x);
    }
    for y in 0..h {
        pass(&mut d, w, &|q| y * w + q);
    }
    d
}

fn edt_1d(f: &[f32], out: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    let mut k = 0;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    let cut = |q: usize, p: usize| ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
    for q in 1..n {
        let mut s = cut(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = cut(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dq = q as f32 - v[k] as f32;
        *o = dq * dq + f[v[k]];
    }
}

/// [`vectorize`] through the cache: a picture's outcome by its pixels.
pub fn vectorize_cached(rgba: &[u8], w: usize, h: usize, dir: Option<&Path>) -> Outcome {
    let name = format!("pic-{:016x}.vec", key(&[rgba, &(w as u32).to_le_bytes(), &(h as u32).to_le_bytes()]));
    const MAGIC: &[u8; 8] = b"SSX3VEC1";
    if let Some(body) = cache_read(dir, &name, MAGIC)
        && let Some(o) = Outcome::decode(&body)
    {
        return o;
    }
    let o = vectorize(rgba, w, h);
    cache_write(dir, &name, MAGIC, &o.encode());
    o
}

/// A picture of a UI shape file: an image's rectangle a texture record
/// of the screens' file names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Region {
    /// The image's index in the shape file.
    pub image: u8,
    /// Left, top, right, bottom in its pixels.
    pub px: [u32; 4],
}

impl Region {
    /// The pixels a record's rectangle (fractions of a `w × h` image)
    /// touches, none when empty.
    pub fn of(image: u8, uv: [f32; 4], w: u32, h: u32) -> Option<Region> {
        let (fw, fh) = (w as f32, h as f32);
        let x0 = (uv[0].min(uv[2]) * fw + 1e-3).floor().clamp(0.0, fw) as u32;
        let x1 = (uv[0].max(uv[2]) * fw - 1e-3).ceil().clamp(0.0, fw) as u32;
        let y0 = (uv[1].min(uv[3]) * fh + 1e-3).floor().clamp(0.0, fh) as u32;
        let y1 = (uv[1].max(uv[3]) * fh - 1e-3).ceil().clamp(0.0, fh) as u32;
        (x1 > x0 && y1 > y0).then_some(Region { image, px: [x0, y0, x1, y1] })
    }

    /// Its rectangle as fractions of the `w × h` image.
    pub fn uv(&self, w: u32, h: u32) -> [f32; 4] {
        let (fw, fh) = (w as f32, h as f32);
        [self.px[0] as f32 / fw, self.px[1] as f32 / fh, self.px[2] as f32 / fw, self.px[3] as f32 / fh]
    }

    pub fn size(&self) -> (usize, usize) {
        ((self.px[2] - self.px[0]) as usize, (self.px[3] - self.px[1]) as usize)
    }

    /// Its pixels out of the image's (straight RGBA, `w` wide).
    pub fn crop(&self, rgba: &[u8], w: u32) -> Vec<u8> {
        let (rw, _) = self.size();
        (self.px[1]..self.px[3])
            .flat_map(|y| {
                let at = ((y * w + self.px[0]) * 4) as usize;
                rgba[at..at + rw * 4].iter().copied()
            })
            .collect()
    }
}

/// The pictures a screens' file's texture records name, once each, in
/// order (`images`: each image's size).
pub fn regions(lui: &ssx3_formats::lui::Lui, images: &[(u32, u32)]) -> Vec<Region> {
    let mut out: Vec<Region> = lui
        .textures
        .iter()
        .filter_map(|t| {
            let &(w, h) = images.get(usize::from(t.image))?;
            Region::of(t.image, t.uv, w, h)
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The port's button glyphs, each an SVG drawing of ours: the name a
/// glyph text or a picture takes, and the file.
pub const GLYPHS: [(&str, &str); 18] = [
    ("x", include_str!("../assets/crisp-ui/cross.svg")),
    ("circle", include_str!("../assets/crisp-ui/circle.svg")),
    ("square", include_str!("../assets/crisp-ui/square.svg")),
    ("tri", include_str!("../assets/crisp-ui/triangle.svg")),
    ("l1", include_str!("../assets/crisp-ui/l1.svg")),
    ("r1", include_str!("../assets/crisp-ui/r1.svg")),
    ("l2", include_str!("../assets/crisp-ui/l2.svg")),
    ("r2", include_str!("../assets/crisp-ui/r2.svg")),
    ("l3", include_str!("../assets/crisp-ui/l3.svg")),
    ("r3", include_str!("../assets/crisp-ui/r3.svg")),
    ("start", include_str!("../assets/crisp-ui/start.svg")),
    ("select", include_str!("../assets/crisp-ui/select.svg")),
    ("dpad", include_str!("../assets/crisp-ui/dpad.svg")),
    ("up", include_str!("../assets/crisp-ui/up.svg")),
    ("down", include_str!("../assets/crisp-ui/down.svg")),
    ("left", include_str!("../assets/crisp-ui/left.svg")),
    ("right", include_str!("../assets/crisp-ui/right.svg")),
    ("stick", include_str!("../assets/crisp-ui/stick.svg")),
];

/// A glyph by its name ([`GLYPHS`]), tessellated: its shape over 0..1
/// of its drawing's box, and that box's width over its height.
pub fn glyph(name: &str) -> Option<(Shape, f32)> {
    let (_, text) = GLYPHS.iter().find(|(n, _)| *n == name)?;
    svg::parse(text).ok()
}

/// The size (px in the 640 × 480 space) the glyph texts give the port's
/// own buttons the game has no picture of (`ssx3_hud`'s `PORT_BUTTONS`):
/// the shoulder buttons' 28 × 16 for the named ones, the face buttons'
/// 20 × 20 for the D-pad's.
pub fn glyph_size(name: &str) -> [f32; 2] {
    match name {
        "up" | "down" | "left" | "right" | "dpad" | "stick" => [20.0, 20.0],
        _ => [28.0, 16.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edt_measures_squared_distance() {
        // One inside texel in a 5 × 1 row.
        let inside = [false, false, true, false, false];
        let d = edt(&inside, 5, 1, true);
        assert_eq!(d, vec![4.0, 1.0, 0.0, 1.0, 4.0]);
        let inside = [true, false, false, false, true];
        let d = edt(&inside, 5, 1, true);
        assert_eq!(d, vec![0.0, 1.0, 4.0, 1.0, 0.0]);
    }

    #[test]
    fn a_filled_glyph_is_inside_with_its_edge_halfway() {
        // A 4 × 4 glyph, its middle 2 × 2 fully covered.
        let cov = |x: i32, y: i32| if (1..3).contains(&x) && (1..3).contains(&y) { 1.0 } else { 0.0 };
        let k = SDF_SCALE as usize;
        let f = glyph_field(4, 4, k, cov);
        let at = |x: f32, y: f32| f[(y * k as f32) as usize * 4 * k + (x * k as f32) as usize];
        assert!(at(2.0, 2.0) > 160, "the middle is inside");
        assert!(at(0.2, 0.2) < 60, "the corner is outside");
        // The edge near x = 1 (the coverage's half way between pixel centres
        // 0.5 and 1.5).
        let e = at(1.0, 2.0);
        assert!((100..=156).contains(&e), "the edge at 128: {e}");
    }

    #[test]
    fn settings_follow_the_mod() {
        let o = Options::default();
        assert_eq!(Settings::of(false, &o), Settings::OFF);
        let s = Settings::of(true, &o);
        assert!(s.fonts && s.images && s.glyphs && s.softness == 1.0);
    }

    #[test]
    fn every_glyph_parses() {
        for (name, _) in GLYPHS {
            let (shape, aspect) = glyph(name).unwrap_or_else(|| panic!("{name} doesn't parse"));
            assert!(!shape.verts.is_empty() && shape.verts.len() % 3 == 0, "{name}");
            assert!(aspect > 0.5 && aspect < 2.5, "{name}: {aspect}");
            assert!(shape.verts.iter().all(|v| (-0.01..=1.01).contains(&v.pos[0]) && (-0.01..=1.01).contains(&v.pos[1])), "{name} leaves its box");
        }
    }

    #[test]
    fn the_cache_returns_what_it_was_given() {
        let dir = std::env::temp_dir().join(format!("ssx3-crisp-test-{}", std::process::id()));
        // A red square with a clear border.
        let (w, h) = (12, 12);
        let mut rgba = vec![0u8; w * h * 4];
        for y in 2..10 {
            for x in 2..10 {
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let a = vectorize_cached(&rgba, w, h, Some(&dir));
        let b = vectorize_cached(&rgba, w, h, Some(&dir));
        assert_eq!(a, b);
        assert!(matches!(a, Outcome::Vector { .. }), "{a:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
