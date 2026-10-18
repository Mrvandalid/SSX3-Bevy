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
        for t in ["x NML", "circle NML", "triangle NML", "square NML", "bsl1", "bsl2", "bsr1", "bsr2"] {
            if let Some(r) = lui.texture(t).and_then(|t| crisp_ui::Region::of(t.image, t.uv, sizes[usize::from(t.image)].0, sizes[usize::from(t.image)].1)) {
                println!("  {t}: {} {:?}", images[usize::from(r.image)].name(), r.px);
            }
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
        let sdf = crisp_ui::font_sdf(&font);
        println!("{f}: {} glyphs, atlas {}x{}, field {}x{} ({} KB), {:.0} ms", font.glyphs.len(), font.atlas_width, font.atlas_height, sdf.width, sdf.height, sdf.data.len() / 1024, t.elapsed().as_secs_f32() * 1000.0);
    }
    Ok(())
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
