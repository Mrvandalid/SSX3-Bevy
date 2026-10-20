//! `ssx3-extract vector-font <extracted> <png> [<face.ttf>[@weight] …]`:
//! `crisp-ui`'s vector faces (its `font` option) beside the game's fonts (`docs/mods.md`).
//! For each game font, some of the game's strings in its bitmap (nearest),
//! then in each face as the mod fits and lays it out (its fields shaded as
//! the shader does), at 2×; with no faces given, the bundled ones.

use std::path::Path;

use ssx3_formats::sfn;
use ssx3_mods::crisp_ui::SDF_SPREAD;
use ssx3_mods::vector_font::{self, Face, Fitted, GameFont, Pen, Spacing};

use crate::Result;

/// Output pixels a game pixel.
const S: f32 = 2.0;

const HUD: &[&str] = &["0:41.27  1:08.90", "4TH  62 KM/H", "BACKSIDE 540 TAILGRAB", "x2  125,400 PTS", "Uber Trick!  MONSTER"];
const FE: &[&str] = &["MAIN MENU  World Circuit", "Options  Quick Race", "Start Snow Jam?  Yes  No", "RESULTS  Place 1st  0:45.12", "Peak 1  Snow Jam  Élise Æ"];

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<f32>,
}

impl Canvas {
    fn put(&mut self, x: i32, y: i32, a: f32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let p = &mut self.px[y as usize * self.w + x as usize];
            *p = (*p + a).min(1.0);
        }
    }
}

/// A string in the game's bitmap at (x, y) (output pixels; the pen's y).
fn bitmap(c: &mut Canvas, font: &sfn::Font, g: &GameFont, text: &str, x: f32, y: f32, scale: f32) {
    let aw = font.atlas_width as usize;
    let mut pen = x;
    for ch in text.chars() {
        let Some(gl) = g.glyphs.get(&(ch as u16)) else { continue };
        let [rx, ry, rw, rh] = gl.rect.map(usize::from);
        let (ox, oy) = (pen + gl.left * scale, y + gl.top * scale);
        for py in 0..(rh as f32 * scale) as i32 {
            for px in 0..(rw as f32 * scale) as i32 {
                let (sx, sy) = ((px as f32 / scale) as usize, (py as f32 / scale) as usize);
                let cov = f32::from(font.coverage[(ry + sy) * aw + rx + sx] / 17) / 15.0;
                c.put((ox + px as f32) as i32, (oy + py as f32) as i32, cov);
            }
        }
        pen += gl.advance * scale;
    }
}

/// The same string through the mod: the game's pens, the face's layout.
fn vector(c: &mut Canvas, fit: &Fitted, g: &GameFont, text: &str, x: f32, y: f32, scale: f32) {
    let mut pens = Vec::new();
    let mut pen = x;
    for ch in text.chars() {
        let Some(gl) = g.glyphs.get(&(ch as u16)) else { continue };
        pens.push(Pen { code: ch as u16, x: pen, y, scale: [scale, scale] });
        pen += gl.advance * scale;
    }
    let Some(placed) = fit.layout(g, &pens, Spacing::Font) else {
        return bitmap_fallback(c, text);
    };
    let (fw, fh) = (fit.sdf.width as usize, fit.sdf.height as usize);
    let sample = |u: f32, v: f32| -> f32 {
        let (x, y) = (u * fw as f32 - 0.5, v * fh as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let at = |i: f32, j: f32| f32::from(fit.sdf.data[(j.clamp(0.0, fh as f32 - 1.0) as usize) * fw + i.clamp(0.0, fw as f32 - 1.0) as usize]) / 255.0;
        (at(x0, y0) * (1.0 - tx) + at(x0 + 1.0, y0) * tx) * (1.0 - ty) + (at(x0, y0 + 1.0) * (1.0 - tx) + at(x0 + 1.0, y0 + 1.0) * tx) * ty
    };
    for p in placed.into_iter().flatten() {
        let [u0, v0, u1, v1] = p.uv;
        for py in 0..p.size[1].ceil() as i32 {
            for px in 0..p.size[0].ceil() as i32 {
                let (fx, fy) = ((px as f32 + 0.5) / p.size[0], (py as f32 + 0.5) / p.size[1]);
                let d = sample(u0 + (u1 - u0) * fx, v0 + (v1 - v0) * fy);
                let a = ((d - 0.5) * scale * 2.0 * SDF_SPREAD + 0.5).clamp(0.0, 1.0);
                c.put((p.pos[0] + px as f32) as i32, (p.pos[1] + py as f32) as i32, a);
            }
        }
    }
}

fn bitmap_fallback(_: &mut Canvas, text: &str) {
    println!("  (a character the face lacks: {text:?} stays the game's)");
}

pub fn run(extracted: &Path, out: &Path, faces: &[&str]) -> Result {
    // Each face with its weights for FEFONT and HUDFONT.
    let mut list: Vec<(String, &Face)> = Vec::new();
    if faces.is_empty() {
        for f in &vector_font::FACES {
            list.push((format!("{} {:?}", f.name, f.weight), f));
        }
    }
    for f in faces {
        let (path, weight) = f.split_once('@').map_or((*f, 600.0), |(p, w)| (p, w.parse().unwrap_or(600.0)));
        let name = Path::new(path).file_stem().map_or(path.to_string(), |s| s.to_string_lossy().into_owned());
        let data: &'static [u8] = Box::leak(std::fs::read(path)?.into_boxed_slice());
        let face: &'static Face = Box::leak(Box::new(Face { name: "", data, weight: [weight; 2], alternates: &[] }));
        list.push((format!("{name} {weight}"), face));
    }
    let fonts: Vec<(sfn::Font, GameFont)> = ["FEFONT", "HUDFONT"]
        .iter()
        .map(|n| -> Result<_> {
            let f = sfn::parse(&std::fs::read(extracted.join(format!("DATA/FONTS/{n}.SFN")))?)?;
            let g = GameFont::new(&f);
            println!("{n}: cap {:.2} px, baseline {:.2} px below the pen, mean advance {:.2} px", g.cap, g.baseline, g.mean_advance);
            Ok((f, g))
        })
        .collect::<Result<_>>()?;
    let (fe, fe_g) = &fonts[0];
    let line = |g: &GameFont| (g.baseline + 6.0) * S;
    // Per game font: a label row, the bitmap's strings, each face's.
    let block = |g: &GameFont, n: usize| fe_g.baseline + 4.0 + n as f32 * line(g) + 12.0;
    let mut height = 0.0;
    for (k, (_, g)) in fonts.iter().enumerate() {
        let strings = if k == 0 { FE } else { HUD };
        height += (list.len() + 1) as f32 * block(g, strings.len());
    }
    let mut c = Canvas { w: 1400, h: height as usize + 20, px: vec![0.0; 1400 * (height as usize + 20)] };
    let mut y = 10.0;
    for (k, (font, g)) in fonts.iter().enumerate() {
        let (name, strings) = if k == 0 { ("FEFONT", FE) } else { ("HUDFONT", HUD) };
        for row in 0..=list.len() {
            let label = if row == 0 { format!("{name}: the game's bitmap") } else { format!("{name}: {}", list[row - 1].0) };
            bitmap(&mut c, fe, fe_g, &label, 10.0, y, 1.0);
            y += fe_g.baseline + 4.0;
            let fit = (row > 0).then(|| vector_font::fit(list[row - 1].1, list[row - 1].1.weight[k], 0.0, g, 1.0)).flatten();
            if let Some(fit) = &fit {
                let mut missing: Vec<u16> = g.glyphs.keys().filter(|c| !fit.glyphs.contains_key(c)).copied().collect();
                missing.sort_unstable();
                println!("{label}: {} of {} codes lacking: {}", missing.len(), g.glyphs.len(), missing.iter().map(|c| format!("{c:02X}")).collect::<Vec<_>>().join(" "));
            }
            for s in strings {
                if let Some(fit) = &fit {
                    vector(&mut c, fit, g, s, 20.0, y, S);
                } else {
                    bitmap(&mut c, font, g, s, 20.0, y, S);
                }
                y += line(g);
            }
            y += 12.0;
        }
    }
    let rgba: Vec<u8> = c.px.iter().flat_map(|&a| {
        let v = (24.0 + a * 231.0) as u8;
        [v, v, v, 255]
    }).collect();
    crate::convert::write_png(out, c.w as u32, c.h as u32, &rgba)?;
    println!("{}", out.display());
    Ok(())
}
