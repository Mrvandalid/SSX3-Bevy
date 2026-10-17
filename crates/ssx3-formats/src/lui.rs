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
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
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

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Lui {
    pub textures: Vec<Texture>,
    /// The fonts the screens name: hash and file name (`fefont`, `hudfont`).
    pub fonts: Vec<(u32, String)>,
    /// The anims the threads play (`ui_anim_new_by_id`, `0x396C90`).
    pub anims: Vec<Anim>,
    /// Each screen's hash and its data, unpacked (`ui_screen_set_data`).
    pub screens: Vec<(u32, Vec<u8>)>,
}

impl Lui {
    /// A texture by its name's hash (`ui_texture_find`, `0x397ED0`).
    pub fn texture(&self, name: &str) -> Option<&Texture> {
        self.texture_by_hash(name_hash(name))
    }

    pub fn texture_by_hash(&self, hash: u32) -> Option<&Texture> {
        self.textures.iter().find(|t| t.hash == hash)
    }

    /// A screen by name, parsed.
    pub fn screen(&self, name: &str) -> Option<Screen> {
        let hash = name_hash(name);
        let (_, data) = self.screens.iter().find(|(h, _)| *h == hash)?;
        parse_screen(data).ok()
    }

    /// An anim by id.
    pub fn anim(&self, id: u32) -> Option<&Anim> {
        self.anims.iter().find(|a| a.id == id)
    }
}

/// An anim: channels of keyed values over its frames.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Anim {
    /// `+0x08`.
    pub id: u32,
    /// `+0x02`: its length in frames.
    pub frames: u16,
    pub channels: Vec<Channel>,
}

/// One channel of an anim: the element channel it drives
/// (`ui_element_set_channel`) and its keys.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Channel {
    /// `+0x02`.
    pub id: u16,
    /// `+0x06`: the key count, the first value counted.
    pub count: u16,
    /// `+0x0A`: the first value.
    pub first: i16,
    /// From `+0x0C`: each key's length in frames and the value it reaches.
    pub keys: Vec<(u16, i16)>,
}

impl Channel {
    /// `ui_anim_channel_value` (`0x396D18`): the value at frame `t`, linear
    /// across each key's frames from the value before; past the last key,
    /// the last. A channel of one key gives 0 (the loop that would return
    /// its value never runs).
    pub fn value(&self, t: i32) -> f32 {
        let mut from = f32::from(self.first);
        let mut v = 0.0;
        let mut at = 0i32;
        for &(n, to) in &self.keys {
            let end = at + i32::from(n);
            v = f32::from(to);
            if t <= end {
                return (t - at) as f32 / f32::from(n) * (v - from) + from;
            }
            from = v;
            at = end;
        }
        v
    }
}

/// A screen: its objects in file order and its threads' frames.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Screen {
    pub hash: u32,
    pub objects: Vec<Object>,
    pub frames: Vec<Frame>,
}

impl Screen {
    /// The frame labelled so (`ui_screen_find_thread`, `0x39C2C8`).
    pub fn labelled(&self, label: u32) -> Option<u16> {
        self.frames.iter().find(|f| f.label == label).map(|f| f.frame)
    }
}

/// An object's record (`ui_object_new`, `0x39CBC8`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Object {
    /// `+0x00`: 0x10 group, 0x11 icon, 0x12 list box, 0x13 menu, 0x15 pair,
    /// 0x16 slider, 0x17 text, 0x18 vector, 0x19 progress, 0x20 scrolling
    /// text, 0x21 scroll.
    pub kind: u16,
    pub hash: u32,
    /// `+0x08`: bits 0–4 its layer, 6 takes input, 7, 9 visible.
    pub flags: u32,
    /// `+0x0C`: the thread frame each of ten events plays (0xFFFF none): 0
    /// focus, 1 focus lost, 2 select, 3 back, 4–9 the menu's own.
    pub events: [u16; 10],
    /// The whole record, so the offsets the docs give apply.
    pub record: Vec<u8>,
}

impl Object {
    pub fn u8_at(&self, o: usize) -> u8 {
        self.record.get(o).copied().unwrap_or(0)
    }

    pub fn u16_at(&self, o: usize) -> u16 {
        self.record.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32_at(&self, o: usize) -> u32 {
        self.record.get(o..o + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// A frame of the screen's threads: the commands a thread runs when it
/// reaches `frame` (`ui_thread_step`, `0x39C4C8`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    /// A label's hash (0 none): threads start and jump to frames by it.
    pub label: u32,
    pub frame: u16,
    pub commands: Vec<Command>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Command {
    /// 0x10: the thread ends.
    Stop,
    /// 0x11: the thread goes to the frame labelled so.
    Goto(u32),
    /// 0x12: a thread starts alongside at the frame labelled so.
    Start(u32),
    /// 0x20: an anim played on an object in a mode.
    Animate { anim: u32, object: u32, mode: u8 },
    /// 0x21: channel values set on an object (its anim stopped first).
    Set { object: u32, values: Vec<(i16, i16)> },
    /// 0x30: an event by name to the owning state.
    Event(u32),
    /// 0x41: the thread ends and the owning state closes (phase 7).
    End,
    /// 0x42: the owning state runs (phase 3).
    Running,
    /// 0x43: the screen's root resets and the owning state leaves (phase 6).
    Leave,
    /// 0x22, 0x31, 0x40: nothing.
    Nothing(u8),
}

pub fn parse(data: &[u8]) -> Result<Lui> {
    let mut r = Reader::new(data, FORMAT);
    if &r.array::<4>()? != b"IYF\0" {
        return Err(bad(FORMAT, "missing IYF magic"));
    }
    r.seek(0x08)?;
    let anim_table = r.u32_le()? as usize;
    let screen_table = r.u32_le()? as usize;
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

    // The anims: a count, then records of their own size (`+0x0C`).
    let mut anims = Vec::new();
    if anim_table != 0 {
        r.seek(anim_table)?;
        let count = r.u32_le()? as usize;
        for _ in 0..count {
            let at = r.pos();
            r.u16_le()?;
            let frames = r.u16_le()?;
            let channels = r.u32_le()? as usize;
            let id = r.u32_le()?;
            let size = r.u32_le()? as usize;
            let mut cs = Vec::with_capacity(channels.min(256));
            for _ in 0..channels {
                let c = r.pos();
                r.u16_le()?;
                let id = r.u16_le()?;
                let len = usize::from(r.u16_le()?);
                let count = r.u16_le()?;
                r.u16_le()?;
                let first = r.u16_le()? as i16;
                let keys = (1..count).map(|_| Ok((r.u16_le()?, r.u16_le()? as i16))).collect::<Result<Vec<_>>>()?;
                cs.push(Channel { id, count, first, keys });
                r.seek(c + len.max(0x0C))?;
            }
            anims.push(Anim { id, frames, channels: cs });
            r.seek(at + size.max(0x10))?;
        }
    }

    // The screens: a count, then (hash, offset from the table) pairs; the
    // data RefPack-compressed when it starts `10 FB`.
    let mut screens = Vec::new();
    if screen_table != 0 {
        r.seek(screen_table)?;
        let count = r.u32_le()? as usize;
        for _ in 0..count {
            let hash = r.u32_le()?;
            let at = screen_table + r.u32_le()? as usize;
            let raw = data.get(at..).ok_or_else(|| bad(FORMAT, format!("screen {hash:#x} past the end")))?;
            let unpacked = if crate::refpack::is_refpack(raw) { crate::refpack::decompress(raw)? } else { raw.to_vec() };
            screens.push((hash, unpacked));
        }
    }
    Ok(Lui { textures, fonts, anims, screens })
}

/// A screen's unpacked data: its hash, then its objects' and threads'
/// offsets.
pub fn parse_screen(data: &[u8]) -> Result<Screen> {
    let mut r = Reader::new(data, FORMAT);
    let hash = r.u32_le()?;
    let objects_at = r.u32_le()? as usize;
    let threads_at = r.u32_le()? as usize;
    r.seek(objects_at)?;
    let count = r.u32_le()? as usize;
    let mut objects = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let at = r.pos();
        let kind = r.u16_le()?;
        let size = usize::from(r.u16_le()?);
        if size < 0x20 {
            return Err(bad(FORMAT, format!("object at {at:#x} of {size} bytes")));
        }
        r.seek(at)?;
        let record = r.bytes(size)?.to_vec();
        let u16_at = |o: usize| u16::from_le_bytes([record[o], record[o + 1]]);
        let u32_at = |o: usize| u32::from_le_bytes([record[o], record[o + 1], record[o + 2], record[o + 3]]);
        let events = std::array::from_fn(|i| u16_at(0x0C + 2 * i));
        objects.push(Object { kind, hash: u32_at(4), flags: u32_at(8), events, record });
    }
    r.seek(threads_at)?;
    let count = r.u32_le()? as usize;
    let mut frames = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let at = r.pos();
        let label = r.u32_le()?;
        let size = r.u32_le()? as usize;
        let frame = r.u16_le()?;
        let n = r.u16_le()?;
        let mut commands = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let c = r.pos();
            let op = r.u8()?;
            r.u8()?;
            let len = usize::from(r.u16_le()?);
            if len < 4 {
                return Err(bad(FORMAT, format!("command at {c:#x} of {len} bytes")));
            }
            let body = r.bytes(len - 4)?;
            let word = |i: usize| body.get(4 * i..4 * i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            commands.push(match op {
                0x10 => Command::Stop,
                0x11 => Command::Goto(word(0)),
                0x12 => Command::Start(word(0)),
                0x20 => Command::Animate { anim: word(0), object: word(1), mode: body.get(8).copied().unwrap_or(0) },
                0x21 => {
                    let n = word(1) as usize;
                    let values = (0..n).map(|i| word(2 + i)).map(|w| (w as u16 as i16, (w >> 16) as u16 as i16)).collect();
                    Command::Set { object: word(0), values }
                }
                0x30 => Command::Event(word(0)),
                0x41 => Command::End,
                0x42 => Command::Running,
                0x43 => Command::Leave,
                op => Command::Nothing(op),
            });
        }
        frames.push(Frame { label, frame, commands });
        r.seek(at + size)?;
    }
    Ok(Screen { hash, objects, frames })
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
        // The screens and anims: the pause menu's 117 objects (its menu of
        // eight items) and 57 frames.
        assert_eq!((lui.screens.len(), lui.anims.len()), (38, 353));
        let pause = lui.screen("31paus_freeride").unwrap();
        assert_eq!((pause.objects.len(), pause.frames.len()), (117, 57));
        let menu = pause.objects.iter().find(|o| o.hash == name_hash("Menu")).unwrap();
        assert_eq!((menu.kind, menu.u8_at(0x20)), (0x13, 8));
        assert!(pause.labelled(name_hash("trans_out")).is_some());
        for (h, _) in &lui.screens {
            let data = &lui.screens.iter().find(|(x, _)| x == h).unwrap().1;
            parse_screen(data).unwrap();
        }
    }

    #[test]
    fn channels_ease_between_keys() {
        let c = Channel { id: 0, count: 3, first: 10, keys: vec![(10, 20), (5, 0)] };
        assert_eq!((c.value(0), c.value(5), c.value(10), c.value(15), c.value(99)), (10.0, 15.0, 20.0, 0.0, 0.0));
        // One key: 0, as the game's loop leaves it.
        assert_eq!(Channel { id: 0, count: 1, first: 7, keys: vec![] }.value(0), 0.0);
    }
}
