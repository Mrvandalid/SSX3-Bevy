//! `ssx3-extract crisp-ui <extracted>`: what the `crisp-ui` mod makes of
//! the UI's pictures (`ssx3_mods::crisp_ui`): each screens' file's
//! texture records' rectangles, flat or not, traced or not, and its
//! fonts' distance fields, with the time each takes (no cache).

use std::path::Path;
use std::time::Instant;

use ssx3_formats::{lui, sfn, ssh};
use ssx3_mods::crisp_ui::{self, Outcome};

use crate::Result;

pub fn run(extracted: &Path, previews: Option<&Path>) -> Result {
    let ui = extracted.join("DATA/UI");
    let (mut photos, mut rejected, mut vectors, mut tris) = (0, 0, 0, 0usize);
    let t0 = Instant::now();
    for name in ["FE", "FL", "GL", "SU", "OV"] {
        let lui = lui::parse(&std::fs::read(ui.join(format!("{name}.LUI")))?)?;
        let images = ssh::decode(&std::fs::read(ui.join(format!("{name}_1.SSH")))?)?;
        let sizes: Vec<(u32, u32)> = images.iter().map(|i| (i.width, i.height)).collect();
        let regions = crisp_ui::regions(&lui, &sizes);
        println!("{name}: {} records, {} pictures", lui.textures.len(), regions.len());
        let rect = |t: &str| lui.texture(t).and_then(|t| crisp_ui::Region::of(t.image, t.uv, sizes[usize::from(t.image)].0, sizes[usize::from(t.image)].1));
        for t in ["x NML", "circle NML", "triangle NML", "square NML", "bsl1", "bsl2", "bsr1", "bsr2"] {
            if let Some(r) = rect(t) {
                println!("  {t}: {} {:?}", images[usize::from(r.image)].name(), r.px);
            }
        }
        // The pictures of characters: their look and their tracing.
        for wp in &crisp_ui::WORD_PICTURES {
            let Some(r) = rect(wp.name) else { continue };
            let img = &images[usize::from(r.image)];
            let (w, h) = r.size();
            let rgba = r.crop(&img.rgba, img.width);
            let Some(st) = crisp_ui::words::style(&rgba, w, h, wp.text.lines().count()) else { continue };
            let t = crisp_ui::words::trace(&rgba, w, h, &st);
            let c = t.check;
            let hex = |c: [f32; 4]| format!("#{:02x}{:02x}{:02x}", (c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8);
            println!(
                "  word {} {:?} ({:?}): {} {:?}, fill {}..{}, outline {} {:.1} px; traced {} (fill worst {:.2} mean {:.3}, ink worst {:.2} mean {:.3}, colour mean {:.3}, {:.1}% bad)",
                wp.name, wp.text, wp.kind, img.name(), r.px, hex(st.fill[0]), hex(st.fill[1]), hex(st.outline), st.width,
                if c.passes() { "kept" } else { "failed" }, c.fill.worst, c.fill.mean, c.ink.worst, c.ink.mean, c.mean, c.bad * 100.0
            );
        }
        for r in regions {
            let img = &images[usize::from(r.image)];
            let (w, h) = r.size();
            let o = crisp_ui::vectorize(&r.crop(&img.rgba, img.width), w, h);
            let [x0, y0, x1, y1] = r.px;
            let what = match &o {
                Outcome::Photo { colours, flat } => {
                    photos += 1;
                    format!("photo ({colours} colours, {:.0}% flat)", flat * 100.0)
                }
                Outcome::Rejected { error, bad } => {
                    rejected += 1;
                    format!("flat, kept as the image (error {error:.3}, {:.1}% bad)", bad * 100.0)
                }
                Outcome::Vector { shape, error, bad } => {
                    vectors += 1;
                    tris += shape.verts.len() / 3;
                    format!("vector, {} triangles (error {error:.3}, {:.1}% bad)", shape.verts.len() / 3, bad * 100.0)
                }
            };
            println!("  {} [{x0},{y0} {w}x{h}]: {what}", img.name());
            let _ = (x1, y1);
            if let Some(dir) = previews {
                let crop = r.crop(&img.rgba, img.width);
                let best = if matches!(o, Outcome::Rejected { .. }) { crisp_ui::trace(&crop, w, h, true) } else { o.clone() };
                preview(dir, &format!("{name}-{}-{x0}-{y0}", img.name().replace(' ', "_")), &crop, w, h, &best)?;
            }
        }
    }
    println!("pictures: {vectors} vectors ({tris} triangles), {rejected} flat but kept, {photos} photos; {:.2} s", t0.elapsed().as_secs_f32());
    for f in ["FEFONT", "HUDFONT"] {
        let font = sfn::parse(&std::fs::read(extracted.join(format!("DATA/FONTS/{f}.SFN")))?)?;
        let t = Instant::now();
        let (sdf, checks) = crisp_ui::font_sdf_with(&font, true);
        println!("{f}: {} glyphs, atlas {}x{}, field {}x{} ({} KB), {:.0} ms", font.glyphs.len(), font.atlas_width, font.atlas_height, sdf.width, sdf.height, sdf.data.len() / 1024, t.elapsed().as_secs_f32() * 1000.0);
        let taken: Vec<_> = checks.iter().filter(|c| c.2).collect();
        let worst = taken.iter().map(|c| c.1.worst).fold(0.0f32, f32::max);
        let mean = taken.iter().map(|c| c.1.mean).sum::<f32>() / taken.len().max(1) as f32;
        let over: usize = taken.iter().map(|c| c.1.over).sum();
        println!("  outlines: {} of {} glyphs (largest pixel difference {worst:.2}, {over} pixels past {}, mean {mean:.3})", taken.len(), checks.len(), crisp_ui::outline::MAX_PIXEL);
        for (code, fit, _) in checks.iter().filter(|c| !c.2) {
            println!("  kept the bitmap's edge: {:?} (U+{code:04X}): {fit:?}", char::from_u32(u32::from(*code)).unwrap_or('?'));
        }
        if let Some(dir) = previews {
            let (old, _) = crisp_ui::font_sdf_with(&font, false);
            font_preview(dir, f, &font, &old, &sdf)?;
        }
    }
    Ok(())
}

/// A font's glyphs (the digits and some letters) at 12 × their size, in
/// three rows: the bitmap (nearest), the field from the upsampled bitmap,
/// the field from the smooth outline (drawn as the shader draws it, its
/// edge a screen pixel wide), white over dark grey.
fn font_preview(dir: &Path, name: &str, font: &sfn::Font, old: &crisp_ui::Sdf, new: &crisp_ui::Sdf) -> Result {
    const Z: usize = 12;
    let k = crisp_ui::SDF_SCALE as usize;
    let glyphs: Vec<&sfn::Glyph> = "0123456789SOXWVw/\\%&@sxgae".chars().filter_map(|c| font.glyphs.iter().find(|g| g.code == c as u16)).collect();
    let gap = 4;
    let width: usize = glyphs.iter().map(|g| usize::from(g.width) * Z + gap).sum::<usize>() + gap;
    let gh = glyphs.iter().map(|g| usize::from(g.height)).max().unwrap_or(1) * Z;
    let height = 3 * (gh + gap) + gap;
    let mut out = vec![40u8; width * height * 4];
    let aw = font.atlas_width as usize;
    let mut x0 = gap;
    for g in glyphs {
        let (w, h) = (usize::from(g.width), usize::from(g.height));
        for (row, field) in [None, Some(old), Some(new)].into_iter().enumerate() {
            let y0 = gap + row * (gh + gap);
            for py in 0..h * Z {
                for px in 0..w * Z {
                    let a = match field {
                        None => f32::from(font.coverage[(usize::from(g.y) + py / Z) * aw + usize::from(g.x) + px / Z] / 17) / 15.0,
                        Some(f) => {
                            // Bilinear, within the glyph's own texels.
                            let fx = ((px as f32 + 0.5) / Z as f32 * k as f32 - 0.5).clamp(0.0, (w * k - 1) as f32);
                            let fy = ((py as f32 + 0.5) / Z as f32 * k as f32 - 0.5).clamp(0.0, (h * k - 1) as f32);
                            let (ix, iy) = (fx as usize, fy as usize);
                            let (tx, ty) = (fx - ix as f32, fy - iy as f32);
                            let s = |x: usize, y: usize| f32::from(f.data[(usize::from(g.y) * k + y.min(h * k - 1)) * f.width as usize + usize::from(g.x) * k + x.min(w * k - 1)]) / 255.0;
                            let d = (s(ix, iy) * (1.0 - tx) + s(ix + 1, iy) * tx) * (1.0 - ty) + (s(ix, iy + 1) * (1.0 - tx) + s(ix + 1, iy + 1) * tx) * ty;
                            let wdt = 1.0 / (2.0 * crisp_ui::SDF_SPREAD * Z as f32);
                            ((d - 0.5) / wdt + 0.5).clamp(0.0, 1.0)
                        }
                    };
                    let o = &mut out[((y0 + py) * width + x0 + px) * 4..][..4];
                    let v = (40.0 + a * 215.0).round() as u8;
                    o.copy_from_slice(&[v, v, v, 255]);
                }
            }
        }
        x0 += w * Z + gap;
    }
    for p in out.chunks_exact_mut(4) {
        p[3] = 255;
    }
    std::fs::create_dir_all(dir)?;
    crate::convert::write_png(&dir.join(format!("font-{name}.png")), width as u32, height as u32, &out)
}

/// A flat picture beside its tracing, 8 × its size, over grey: the image
/// (nearest), the traced shape (or nothing).
fn preview(dir: &Path, name: &str, rgba: &[u8], w: usize, h: usize, o: &Outcome) -> Result {
    let shape = match o {
        Outcome::Photo { .. } => return Ok(()),
        Outcome::Rejected { .. } => None,
        Outcome::Vector { shape, .. } => Some(shape),
    };
    const K: usize = 8;
    let (pw, ph) = (w * K * 2 + K, h * K);
    let traced = shape.map(|s| crisp_ui::rasterize(s, w * K, h * K, 2));
    let grey = 0.35;
    let mut out = vec![0u8; pw * ph * 4];
    for y in 0..ph {
        for x in 0..pw {
            let px: [f32; 4] = if x < w * K {
                let i = ((y / K) * w + x / K) * 4;
                let a = f32::from(rgba[i + 3]) / 255.0;
                std::array::from_fn(|k| if k < 3 { f32::from(rgba[i + k]) / 255.0 * a } else { a })
            } else if x >= w * K + K {
                traced.as_ref().map_or([0.0; 4], |t| t[y * w * K + x - w * K - K])
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            let o = &mut out[(y * pw + x) * 4..][..4];
            for k in 0..3 {
                o[k] = ((px[k] + grey * (1.0 - px[3])) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            o[3] = 255;
        }
    }
    std::fs::create_dir_all(dir)?;
    crate::convert::write_png(&dir.join(format!("{name}.png")), pw as u32, ph as u32, &out)
}
