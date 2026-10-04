//! Converts extracted files to open formats next to the original
//! (`x.ssh` → `x.ssh.<image>.png`, `x.loc` → `x.loc.json`, `x.sfn` → `x.sfn.png` + `x.sfn.json`,
//! joined speech streams `x.dat` → `x.dat.000.asf`, `x.dat.001.asf`, …).

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use ssx3_formats::{ea_audio, loc, sfn, ssh};

use crate::Result;

/// Converts `data` (just written to `dest`) if its format is known. Returns how many files were produced.
pub fn convert(dest: &Path, data: &[u8]) -> Result<usize> {
    if data.starts_with(b"SHPS") {
        return ssh_to_png(dest, data);
    }
    if data.starts_with(b"LOCH") {
        return loc_to_json(dest, data);
    }
    if data.starts_with(b"FNTS") {
        return sfn_to_png(dest, data);
    }
    // `.mus` files also start with SCHl, but vgmstream reads them whole through their `.mpf`.
    let is_mus = dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("mus"));
    if data.starts_with(b"SCHl") && !is_mus {
        return split_speech(dest, data);
    }
    Ok(0)
}

fn ssh_to_png(dest: &Path, data: &[u8]) -> Result<usize> {
    let images = ssh::decode(data)?;
    let base = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for (i, img) in images.iter().enumerate() {
        let name: String = img.name().chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
        let name = if name.is_empty() { i.to_string() } else { name };
        write_png(&dest.with_file_name(format!("{base}.{name}.png")), img.width, img.height, &img.rgba)?;
    }
    Ok(images.len())
}

fn loc_to_json(dest: &Path, data: &[u8]) -> Result<usize> {
    let loc = loc::parse(data)?;
    let hashes: Vec<_> = loc.hashes.iter().map(|&(h, i)| serde_json::json!([format!("{h:#010x}"), i])).collect();
    let json = serde_json::json!({ "strings": loc.strings, "hashes": hashes });
    std::fs::write(with_suffix(dest, ".json"), serde_json::to_string_pretty(&json)?)?;
    Ok(1)
}

fn sfn_to_png(dest: &Path, data: &[u8]) -> Result<usize> {
    let font = sfn::parse(data)?;
    let rgba: Vec<u8> = font.coverage.iter().flat_map(|&c| [255, 255, 255, c]).collect();
    write_png(&with_suffix(dest, ".png"), font.atlas_width, font.atlas_height, &rgba)?;
    let glyphs: Vec<_> = font
        .glyphs
        .iter()
        .map(|g| {
            serde_json::json!({
                "char": char::from_u32(g.code.into()).map(String::from), "code": g.code,
                "x": g.x, "y": g.y, "w": g.width, "h": g.height,
                "advance": g.advance, "left": g.left, "top": g.top,
            })
        })
        .collect();
    let json = serde_json::json!({ "line_height": font.line_height, "glyphs": glyphs, "kerning": font.kerning });
    std::fs::write(with_suffix(dest, ".json"), serde_json::to_string_pretty(&json)?)?;
    Ok(2)
}

/// Writes each stream of a joined `SCHl` file as its own `.asf`, which vgmstream can open.
fn split_speech(dest: &Path, data: &[u8]) -> Result<usize> {
    let streams = ea_audio::split_streams(data)?;
    for (i, range) in streams.iter().enumerate() {
        std::fs::write(with_suffix(dest, &format!(".{i:03}.asf")), &data[range.clone()])?;
    }
    Ok(streams.len())
}

/// `dest` with `suffix` appended to the whole file name (`a.sfn` → `a.sfn.png`).
fn with_suffix(dest: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result {
    let mut enc = png::Encoder::new(BufWriter::new(File::create(path)?), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}
