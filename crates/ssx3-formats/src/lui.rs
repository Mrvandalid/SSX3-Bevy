//! Menus and screens (`.LUI`): the header, the texture table and the font
//! table. Spec: `docs/formats/lui.md`.
//!
//! The screens, objects, threads and anims are documented there but not
//! parsed yet; the race HUD needs only the textures (it draws from static
//! layout records in the executable, `docs/code/ui.md`).

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "LUI";

/// The engine's name hash (`name_hash`, `0x317398`): a PJW hash whose high
/// nibble folds back 23 bits down, over the bytes as signed. Screens,
/// objects, threads, textures, fonts and string keys are found by it.
pub fn name_hash(name: &str) -> u32 {
    let mut h: u32 = 0;
    for &b in name.as_bytes() {
        h = (h << 4).wrapping_add(b as i8 as i32 as u32);
        let g = h & 0xF000_0000;
        if g != 0 {
            h ^= g >> 23;
            h ^= g;
        }
    }
    h
}

/// A texture record: a rectangle of one image in the `<name>_1.SSH`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Texture {
    /// The name's hash ([`name_hash`]).
    pub hash: u32,
    /// The image's index in the shape file's directory.
    pub image: u8,
    /// The rectangle as fractions of the image: left, top, right, bottom
    /// (`ui_textures_load`, `0x397C88`, keeps them as the record's u0, v0,
    /// u1, v1).
    pub uv: [f32; 4],
}

#[derive(Debug, Clone, Default)]
pub struct Lui {
    pub textures: Vec<Texture>,
    /// The fonts the screens name: hash and file name (`fefont`, `hudfont`).
    pub fonts: Vec<(u32, String)>,
}

impl Lui {
    /// A texture by its name's hash (`ui_texture_find`, `0x397ED0`).
    pub fn texture(&self, name: &str) -> Option<&Texture> {
        let hash = name_hash(name);
        self.textures.iter().find(|t| t.hash == hash)
    }
}

pub fn parse(data: &[u8]) -> Result<Lui> {
    let mut r = Reader::new(data, FORMAT);
    if &r.array::<4>()? != b"IYF\0" {
        return Err(bad(FORMAT, "missing IYF magic"));
    }
    r.seek(0x10)?;
    let texture_table = r.u32_le()? as usize;
    let font_table = r.u32_le()? as usize;

    r.seek(texture_table)?;
    let count = r.u32_le()? as usize;
    let mut textures = Vec::with_capacity(count.min(data.len() / 24));
    for _ in 0..count {
        let hash = r.u32_le()?;
        let [_, image, _, _] = r.array::<4>()?;
        let uv = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
        textures.push(Texture { hash, image, uv });
    }

    r.seek(font_table)?;
    let count = r.u32_le()? as usize;
    let mut fonts = Vec::with_capacity(count.min(16));
    for _ in 0..count {
        let hash = r.u32_le()?;
        let len = r.u32_le()? as usize;
        let field = r.bytes(len)?;
        let name = field.split(|&b| b == 0).next().unwrap_or_default();
        fonts.push((hash, String::from_utf8_lossy(name).into_owned()));
    }
    Ok(Lui { textures, fonts })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_as_the_engine() {
        // The two values `docs/formats/lui.md` gives.
        assert_eq!(name_hash("fefont"), 0x06CB_D654);
        assert_eq!(name_hash("hud"), 0x6FB4);
    }

    #[test]
    fn parses_synthetic_tables() {
        let mut d = b"IYF\0".to_vec();
        d.extend_from_slice(&3.9f32.to_le_bytes());
        d.extend_from_slice(&[0; 8]);
        d.extend_from_slice(&0x18u32.to_le_bytes()); // textures
        d.extend_from_slice(&0x38u32.to_le_bytes()); // fonts
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&name_hash("go").to_le_bytes());
        d.extend_from_slice(&[0, 4, 9, 9]);
        for v in [0.5f32, 0.25, 1.0, 0.75] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(d.len(), 0x34);
        d.resize(0x38, 0);
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&name_hash("hudfont").to_le_bytes());
        d.extend_from_slice(&8u32.to_le_bytes());
        d.extend_from_slice(b"hudfont\0");
        let lui = parse(&d).unwrap();
        assert_eq!(lui.texture("go"), Some(&Texture { hash: name_hash("go"), image: 4, uv: [0.5, 0.25, 1.0, 0.75] }));
        assert_eq!(lui.fonts, [(name_hash("hudfont"), "hudfont".to_string())]);
    }

    #[test]
    fn retail_overlay_tables() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/UI/OV.LUI").unwrap().unwrap();
        let lui = parse(&iso.read(&e).unwrap()).unwrap();
        assert_eq!(lui.textures.len(), 150);
        assert_eq!(lui.fonts.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["fefont", "hudfont"]);
        // The HUD's countdown and place digits sit on image 3, the meter's pieces on 4.
        assert_eq!(lui.texture("nm1w").map(|t| t.image), Some(3));
        assert_eq!(lui.texture("White Coil Top").map(|t| t.image), Some(4));
        for t in &lui.textures {
            assert!(t.uv.iter().all(|v| (0.0..=1.0).contains(v)), "{t:?}");
        }
    }
}
