//! The `hd-textures` mod's data side (`docs/mods.md`, *hd-textures*): the
//! pack's mapping (`ssx3-extract hd-match`'s `ssx3-port-mapping.toml`, a
//! PS2 texture's key to a DDS and what to do with it), the DDS files, and
//! the HD image made from one as the PS2 texture's draw expects it. The
//! game's side (`ssx3-game`'s `mods/hd.rs`) asks for these off the frame and
//! puts the result in place of the PS2 image.
//!
//! What the mapping says, and what is done here so the HD texture lands as
//! the PS2 one would look:
//! - `gain` 2: the DDS is twice as bright as the PS2 image (the riders'
//!   textures are stored at half brightness and lit at up to 2×): its
//!   colours are halved.
//! - `ps2_alpha`: the DDS is opaque and was matched on colour alone, the
//!   PS2 image's alpha meaning something else (the boards' gloss mask): the
//!   PS2 image's alpha is kept, upscaled (bilinear) to the DDS's size.
//! - Where the site draws the GS's raw values ([`Ps2::raw`]: alpha 0x80 is
//!   1.0, as `ssh::decode_raw` and `world::texture::decode_raw` give it),
//!   the DDS's alpha (0–255 for 0–1) is scaled to 0–0x80, unless the PS2
//!   image's alpha passes 0x80 somewhere (the matcher then compared the
//!   values as they are, `ssh::scale_alpha`).
//!
//! A DDS needing none of these is handed over as it is, block-compressed
//! (BC1, BC2, BC3, BC7), when the GPU takes those; any other is decoded and
//! changed here, uncompressed (RGBA8). Either way with the DDS's own mipmap
//! levels.

use std::collections::HashMap;
use std::path::Path;

use crate::{ModOption, OptionKind};

/// The mod's options: the pack's folder, whether ambiguous matches are
/// used, and the memory the HD images may take.
pub const OPTIONS: [ModOption; 6] = [
    ModOption {
        key: "pack",
        label: "Pack folder",
        about: "The HD pack's folder, holding ssx3-port-mapping.toml: relative to the working directory, else beside extracted/. Set it in the settings file.",
        unit: "",
        kind: OptionKind::Text { default: "ssx3-hd-textures" },
        default: 0.0,
    },
    ModOption {
        key: "overrides",
        label: "Overrides folder",
        about: "Your own textures, named as ssx3-extract writes the PS2's, taking their place ahead of the pack's: relative to the working directory, else beside extracted/. Set it in the settings file.",
        unit: "",
        kind: OptionKind::Text { default: "textures-override" },
        default: 0.0,
    },
    ModOption {
        key: "use_pack",
        label: "The pack",
        about: "Use the HD pack's textures. Off uses only your own (the overrides folder), the PS2's elsewhere.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "ambiguous",
        label: "Ambiguous matches",
        about: "Also use the best DDS where the matcher found another PS2 image nearly as close (mostly snow).",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "snow",
        label: "The pack's snow",
        about: "Use the pack's snow (its category Snow): smoother than the PS2's, its fine grain painted out. Off keeps the PS2's snow.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "budget",
        label: "Memory budget",
        about: "The HD images' memory at most: past it, those longest out of view go back to the PS2's.",
        unit: "MB",
        kind: OptionKind::Range { min: 256.0, max: 8192.0, step: 256.0 },
        default: 2048.0,
    },
];

/// The mapping's file in the pack's folder.
pub const MAPPING: &str = "ssx3-port-mapping.toml";

/// One PS2 texture's DDS.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The DDS, relative to the pack's folder.
    pub dds: String,
    /// The PS2 colours × `gain` match the DDS's (1 or 2).
    pub gain: u8,
    /// The DDS is opaque, matched on colour alone: the PS2 image's alpha is
    /// kept.
    pub ps2_alpha: bool,
    /// The match's mean distance (0 the same).
    pub score: f32,
    /// The matcher found another PS2 image nearly as close to the DDS
    /// (`<mapping>.dds.csv`'s verdict `ambiguous`).
    pub ambiguous: bool,
    /// The pack files it under Snow (`textures/<pack>/Snow/…`), which the
    /// option `snow` may leave out.
    pub snow: bool,
    /// The player's own (an override), which the option `pack` doesn't
    /// leave out.
    pub own: bool,
}

impl Entry {
    /// An entry of the player's own (an override): as it is.
    pub fn own(file: String) -> Entry {
        Entry { dds: file, gain: 1, ps2_alpha: false, score: 0.0, ambiguous: false, snow: false, own: true }
    }

    /// Whether it's used with the options `use_pack`, `ambiguous` and
    /// `snow`: the player's own always, the pack's as they say.
    pub fn used(&self, pack: bool, ambiguous: bool, snow: bool) -> bool {
        self.own || pack && (ambiguous || !self.ambiguous) && (snow || !self.snow)
    }
}

/// A pack's mapping: a PS2 texture's key (`docs/mods.md`, *The key*) to its
/// DDS.
#[derive(Debug, Clone, Default)]
pub struct Mapping {
    pub entries: HashMap<String, Entry>,
}

impl Mapping {
    /// The mapping of the pack in `dir` ([`MAPPING`], and its `.dds.csv`
    /// beside it for the ambiguous DDS; without the CSV none is).
    pub fn read(dir: &Path) -> Result<Mapping, String> {
        let toml_path = dir.join(MAPPING);
        let text = std::fs::read_to_string(&toml_path).map_err(|e| format!("{}: {e}", toml_path.display()))?;
        let csv = std::fs::read_to_string(dir.join("ssx3-port-mapping.dds.csv")).ok();
        Mapping::parse(&text, csv.as_deref())
    }

    /// The mapping from its text and its CSV's.
    pub fn parse(text: &str, csv: Option<&str>) -> Result<Mapping, String> {
        let ambiguous: std::collections::HashSet<&str> = csv.map_or_else(Default::default, |c| {
            c.lines()
                .skip(1)
                .filter_map(|l| {
                    // The first field is quoted (paths hold commas), the
                    // second the verdict.
                    let rest = l.strip_prefix('"')?;
                    let (dds, rest) = rest.split_once("\",")?;
                    rest.starts_with("ambiguous,").then_some(dds)
                })
                .collect()
        });
        let doc: toml::Table = text.parse().map_err(|e| format!("{MAPPING}: {e}"))?;
        match doc.get("version").and_then(toml::Value::as_integer) {
            Some(1) => {}
            v => return Err(format!("{MAPPING}: version {v:?}, expected 1")),
        }
        let textures = doc.get("textures").and_then(toml::Value::as_table).ok_or_else(|| format!("{MAPPING}: no [textures]"))?;
        let mut entries = HashMap::with_capacity(textures.len());
        for (key, v) in textures {
            let Some(t) = v.as_table() else { continue };
            let Some(dds) = t.get("dds").and_then(toml::Value::as_str) else { continue };
            let gain = t.get("gain").and_then(toml::Value::as_integer).unwrap_or(1).clamp(1, 255) as u8;
            let ps2_alpha = t.get("ps2_alpha").and_then(toml::Value::as_bool).unwrap_or(false);
            let score = t.get("score").and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64))).unwrap_or(0.0) as f32;
            let snow = dds.to_ascii_lowercase().split('/').rev().nth(1) == Some("snow");
            entries.insert(key.clone(), Entry { dds: dds.to_string(), gain, ps2_alpha, score, ambiguous: ambiguous.contains(dds), snow, own: false });
        }
        Ok(Mapping { entries })
    }

    /// The DDS for the PS2 texture `key`, leaving out the ambiguous ones
    /// unless `ambiguous`.
    pub fn get(&self, key: &str, ambiguous: bool) -> Option<&Entry> {
        self.entries.get(key).filter(|e| ambiguous || !e.ambiguous)
    }
}

/// A DDS's texel format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Bc1,
    Bc2,
    Bc3,
    Bc7,
    /// 32-bit, R G B A in memory.
    Rgba8,
    /// 32-bit by its channel masks (R, G, B, A; a zero mask is 255).
    Masks([u32; 4]),
}

impl Format {
    /// The bytes of a 4 × 4 block (block-compressed formats).
    fn block(self) -> Option<usize> {
        match self {
            Format::Bc1 => Some(8),
            Format::Bc2 | Format::Bc3 | Format::Bc7 => Some(16),
            Format::Rgba8 | Format::Masks(_) => None,
        }
    }

    pub fn is_bc(self) -> bool {
        self.block().is_some()
    }

    /// A level's bytes at `w` × `h`.
    fn level_bytes(self, w: usize, h: usize) -> usize {
        match self.block() {
            Some(b) => w.div_ceil(4) * h.div_ceil(4) * b,
            None => w * h * 4,
        }
    }
}

/// A DDS's header and its levels' bytes.
#[derive(Debug)]
pub struct Dds<'a> {
    pub format: Format,
    pub width: usize,
    pub height: usize,
    /// Each mipmap level's bytes, the largest first.
    pub levels: Vec<&'a [u8]>,
}

/// The size of level `k` of a `w` × `h` image.
fn level_size(w: usize, h: usize, k: usize) -> (usize, usize) {
    ((w >> k).max(1), (h >> k).max(1))
}

/// Reads a DDS: BC1, BC2, BC3, BC7 (legacy or DX10 header) or 32-bit
/// uncompressed, with its mipmap levels (those the file holds whole).
pub fn parse_dds(b: &[u8]) -> Result<Dds<'_>, String> {
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or("short header");
    if b.get(0..4) != Some(b"DDS ") {
        return Err("not a DDS".into());
    }
    let (height, width) = (u32_at(12)? as usize, u32_at(16)? as usize);
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(format!("size {width} x {height}"));
    }
    let mips = if u32_at(8)? & 0x2_0000 != 0 { (u32_at(28)? as usize).max(1) } else { 1 };
    let pf_flags = u32_at(80)?;
    let (format, start) = if pf_flags & 4 != 0 {
        match &b[84..88] {
            b"DXT1" => (Format::Bc1, 128),
            b"DXT3" => (Format::Bc2, 128),
            b"DXT5" => (Format::Bc3, 128),
            b"DX10" => {
                let f = match u32_at(128)? {
                    70..=72 => Format::Bc1,
                    73..=75 => Format::Bc2,
                    76..=78 => Format::Bc3,
                    97..=99 => Format::Bc7,
                    27..=29 => Format::Rgba8,
                    87 | 90 | 91 => Format::Masks([0xFF_0000, 0xFF00, 0xFF, 0xFF00_0000]),
                    f => return Err(format!("DXGI format {f}")),
                };
                (f, 148)
            }
            f => return Err(format!("fourcc {}", String::from_utf8_lossy(f))),
        }
    } else if u32_at(88)? == 32 {
        (Format::Masks([u32_at(92)?, u32_at(96)?, u32_at(100)?, if pf_flags & 1 != 0 { u32_at(104)? } else { 0 }]), 128)
    } else {
        return Err(format!("{}-bit uncompressed", u32_at(88)?));
    };
    let mut levels = Vec::new();
    let mut at = start;
    for k in 0..mips.min(15) {
        let (w, h) = level_size(width, height, k);
        let n = format.level_bytes(w, h);
        let Some(level) = b.get(at..at + n) else { break };
        levels.push(level);
        at += n;
        if w == 1 && h == 1 {
            break;
        }
    }
    if levels.is_empty() {
        return Err("truncated".into());
    }
    Ok(Dds { format, width, height, levels })
}

/// One level decoded to RGBA8.
fn decode_level(format: Format, src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut px = vec![0u8; w * h * 4];
    type Block = fn(&[u8], &mut [u8], usize);
    let block_fn: Option<(usize, Block)> = match format {
        Format::Bc1 => Some((8, bcdec_rs::bc1)),
        Format::Bc2 => Some((16, bcdec_rs::bc2)),
        Format::Bc3 => Some((16, bcdec_rs::bc3)),
        Format::Bc7 => Some((16, bcdec_rs::bc7)),
        _ => None,
    };
    match (block_fn, format) {
        (Some((size, f)), _) => {
            let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
            let mut block = [0u8; 64];
            for by in 0..bh {
                for bx in 0..bw {
                    let i = (by * bw + bx) * size;
                    f(&src[i..i + size], &mut block, 16);
                    for y in 0..4.min(h - by * 4) {
                        let o = ((by * 4 + y) * w + bx * 4) * 4;
                        let n = 4.min(w - bx * 4) * 4;
                        px[o..o + n].copy_from_slice(&block[y * 16..y * 16 + n]);
                    }
                }
            }
        }
        (None, Format::Masks(m)) => {
            let ch = |v: u32, mask: u32| if mask == 0 { 255 } else { (((v & mask) >> mask.trailing_zeros()) * 255 / (mask >> mask.trailing_zeros())) as u8 };
            for (o, s) in px.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                let v = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                o.copy_from_slice(&[ch(v, m[0]), ch(v, m[1]), ch(v, m[2]), ch(v, m[3])]);
            }
        }
        _ => px.copy_from_slice(&src[..w * h * 4]),
    }
    px
}

/// The PS2 image a texture replaces, as its site uploads it.
#[derive(Debug, Clone)]
pub struct Ps2 {
    pub width: usize,
    pub height: usize,
    /// Its first level, RGBA8 as uploaded.
    pub rgba: Vec<u8>,
    /// The site draws the GS's values: alpha 0x80 is 1.0 (`decode_raw`).
    /// Else alpha 255 is 1.0 (`decode`).
    pub raw: bool,
    /// Where the site picks the mipmap level by the GS's formula (the
    /// world's textures, `gs_lod` in the shaders): the PS2 image's smallest
    /// level's size. The HD image keeps no level smaller than it, so that
    /// far away it is no blurrier than the PS2's. None where the GPU picks
    /// the level (the full chain, down to 1 × 1).
    pub smallest: Option<(usize, usize)>,
}

impl Ps2 {
    /// The DDS's alpha (0–255 for 0–1) to be brought to 0–0x80: the site
    /// draws raw values and the PS2 image's alpha stays within 0x80 (the
    /// matcher scaled it to 0–255 then, `ssh::scale_alpha`).
    fn scales_alpha(&self) -> bool {
        self.raw && self.rgba.chunks_exact(4).all(|p| p[3] <= 0x80)
    }

    /// Its alpha at (`u`, `v`) (0–1 across the image), bilinear between
    /// texel centres, held to the edges.
    fn alpha_at(&self, u: f32, v: f32) -> u8 {
        let (w, h) = (self.width, self.height);
        let x = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
        let y = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let a = |x: usize, y: usize| f32::from(self.rgba[(y * w + x) * 4 + 3]);
        let top = a(x0, y0) * (1.0 - fx) + a(x1, y0) * fx;
        let bottom = a(x0, y1) * (1.0 - fx) + a(x1, y1) * fx;
        (top * (1.0 - fy) + bottom * fy).round() as u8
    }
}

/// An HD image ready for the GPU: its format, size and every level's bytes
/// one after another, the largest first.
#[derive(Debug)]
pub struct Prepared {
    /// [`Format::Rgba8`] (decoded and changed) or the DDS's block format
    /// (as the file has it).
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub levels: u32,
    pub data: Vec<u8>,
}

/// The levels an HD image of `w` × `h` gets: down to 1 × 1, or to the
/// smallest no smaller than the PS2's smallest level ([`Ps2::smallest`]).
fn level_count(w: usize, h: usize, smallest: Option<(usize, usize)>) -> usize {
    let full = (usize::BITS - w.max(h).leading_zeros()) as usize;
    match smallest {
        None => full,
        Some((sw, sh)) => (1..full).take_while(|&k| (w >> k) >= sw.max(1) && (h >> k) >= sh.max(1)).count() + 1,
    }
}

/// The next level down: each texel the mean of the 2 × 2 above it (held to
/// the edge where the size is odd or 1).
fn halve(px: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = ((x * 2).min(w - 1), (y * 2).min(h - 1));
            let (x1, y1) = ((x * 2 + 1).min(w - 1), (y * 2 + 1).min(h - 1));
            for c in 0..4 {
                let t = |x: usize, y: usize| u32::from(px[(y * w + x) * 4 + c]);
                out[(y * nw + x) * 4 + c] = ((t(x0, y0) + t(x1, y0) + t(x0, y1) + t(x1, y1) + 2) / 4) as u8;
            }
        }
    }
    (out, nw, nh)
}

/// The HD image for `ps2` from the DDS bytes `dds` as `entry` says
/// ([module docs](self)), with its mipmap levels ([`level_count`]): the
/// DDS's blocks as they are when nothing needs changing, the file holds the
/// levels and `bc` (the GPU samples BC formats); else decoded, changed and
/// uncompressed, the levels the file lacks made by halving (most of the
/// packs' DDS have none).
pub fn prepare(dds: &[u8], entry: &Entry, ps2: &Ps2, bc: bool) -> Result<Prepared, String> {
    prepare_from(parse_dds(dds)?, entry, ps2, bc)
}

/// [`prepare`] for a file of either kind the overrides take: a DDS, or a
/// PNG (`png`; uncompressed, its levels made by halving).
pub fn prepare_file(bytes: &[u8], png: bool, entry: &Entry, ps2: &Ps2, bc: bool) -> Result<Prepared, String> {
    if !png {
        return prepare(bytes, entry, ps2, bc);
    }
    let (width, height, rgba) = decode_png(bytes)?;
    prepare_from(Dds { format: Format::Rgba8, width, height, levels: vec![&rgba] }, entry, ps2, bc)
}

/// A PNG as RGBA8: any colour type, 8 or 16 bits, palettes expanded.
pub fn decode_png(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = d.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("PNG too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("PNG palette not expanded".into()),
    };
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return Err(format!("PNG {w} x {h}: {} bytes", rgba.len()));
    }
    Ok((w, h, rgba))
}

fn prepare_from(d: Dds<'_>, entry: &Entry, ps2: &Ps2, bc: bool) -> Result<Prepared, String> {
    if ps2.width == 0 || ps2.height == 0 || ps2.rgba.len() < ps2.width * ps2.height * 4 {
        return Err("no PS2 image".into());
    }
    let levels = level_count(d.width, d.height, ps2.smallest);
    let scale_alpha = ps2.scales_alpha();
    let as_is = entry.gain == 1 && !entry.ps2_alpha && !scale_alpha;
    // A block-compressed texture's first level must be whole blocks.
    if as_is && bc && d.format.is_bc() && d.width.is_multiple_of(4) && d.height.is_multiple_of(4) && d.levels.len() >= levels {
        let data: Vec<u8> = d.levels[..levels].concat();
        return Ok(Prepared { format: d.format, width: d.width as u32, height: d.height as u32, levels: levels as u32, data });
    }
    let gain = u16::from(entry.gain.max(1));
    let mut data = Vec::new();
    let mut last: Option<(Vec<u8>, usize, usize)> = None;
    for k in 0..levels {
        let (w, h) = level_size(d.width, d.height, k);
        let Some(src) = d.levels.get(k) else {
            let (px, lw, lh) = last.as_ref().expect("level 0 is the file's");
            let next = halve(px, *lw, *lh);
            data.extend_from_slice(&next.0);
            last = Some(next);
            continue;
        };
        let mut px = decode_level(d.format, src, w, h);
        for (i, p) in px.chunks_exact_mut(4).enumerate() {
            if gain != 1 {
                for c in &mut p[..3] {
                    *c = ((u16::from(*c) + gain / 2) / gain) as u8;
                }
            }
            if entry.ps2_alpha {
                let (x, y) = (i % w, i / w);
                p[3] = ps2.alpha_at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            } else if scale_alpha {
                p[3] = ((u32::from(p[3]) * 0x80 + 127) / 255) as u8;
            }
        }
        data.extend_from_slice(&px);
        last = Some((px, w, h));
    }
    Ok(Prepared { format: Format::Rgba8, width: d.width as u32, height: d.height as u32, levels: levels as u32, data })
}

/// The player's own textures (`docs/mods.md`, *Overrides*): a folder of
/// PNG or DDS files named as `ssx3-extract` writes the PS2 textures, each
/// taking its texture's place ahead of the pack's.
///
/// - A shape file's image: the `.ssh`'s path under `extracted/`, `.`, the
///   image's name as the extracted PNG has it, then `.png` or `.dds`
///   (`DATA/CHAR/ALLEGTXP.BIG/arielle_alph_a01.ssh.alph.png`); or its index
///   in the file in place of the name (`….ssh.0.png`).
/// - A world texture or lightmap: `world/tex_<id>` or `world/lm_<id>`, the
///   id in four digits, as `ssx3-extract world-textures` names them
///   (`world/tex_0042.png`).
///
/// Names are matched without case. The values are the extracted PNG's:
/// colours as the PS2 stores them (the riders' at half brightness), alpha
/// 0–255 for 0–1, and the alpha's own meaning kept (the boards' gloss mask).
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    /// Each file by its path under the folder, lower case, `/`-separated,
    /// without its extension.
    files: HashMap<String, std::path::PathBuf>,
    /// The shape files with an override by name (their path, lower case).
    by_name: std::collections::HashSet<String>,
}

impl Overrides {
    /// The PNG and DDS files under `dir` (none if it isn't there).
    pub fn read(dir: &Path) -> Overrides {
        let mut o = Overrides::default();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else { continue };
            for e in entries.flatten() {
                let path = e.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
                if !matches!(ext.as_deref(), Some("png" | "dds")) {
                    continue;
                }
                let Ok(rel) = path.with_extension("").strip_prefix(dir).map(Path::to_path_buf) else { continue };
                let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
                let rel = rel.join("/");
                if let Some(k) = rel.rfind(".ssh.") {
                    o.by_name.insert(rel[..k + 4].to_string());
                }
                // A DDS before a PNG of the same name.
                if ext.as_deref() == Some("dds") || !o.files.contains_key(&rel) {
                    o.files.insert(rel, path);
                }
            }
        }
        o
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The file for the PS2 texture `key`; `name` gives the image's name in
    /// its shape file, asked only when the file has overrides by name.
    pub fn find(&self, key: &str, name: impl FnOnce() -> Option<String>) -> Option<&Path> {
        let (path, what) = key.rsplit_once('#')?;
        if let Some(id) = what.strip_prefix("tex/").or_else(|| what.strip_prefix("lm/")) {
            let kind = if what.starts_with("tex/") { "tex" } else { "lm" };
            let id: i64 = id.parse().ok()?;
            return self.files.get(&format!("world/{kind}_{id:04}")).map(|p| p.as_path());
        }
        let k: usize = what.parse().ok()?;
        if let Some(p) = self.files.get(&format!("{path}.{k}")) {
            return Some(p);
        }
        if !self.by_name.contains(path) {
            return None;
        }
        let name = png_name(&name()?, k).to_lowercase();
        self.files.get(&format!("{path}.{name}")).map(|p| p.as_path())
    }
}

/// An image's name in its extracted PNG's (`ssx3-extract`'s `ssh_to_png`):
/// letters, digits and `-_.` kept, anything else `_`; its index if empty.
pub fn png_name(name: &str, k: usize) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    if n.is_empty() { k.to_string() } else { n }
}

/// The PS2 texture's key: its file's path under `extracted` (`/`-separated,
/// lower case), `#`, and `what` (the image's index in a shape file, `tex/<id>`
/// for a world texture, …). None when `path` isn't under `extracted`.
pub fn key(extracted: &Path, path: &Path, what: impl std::fmt::Display) -> Option<String> {
    let rel = path.strip_prefix(extracted).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    Some(format!("{}#{what}", parts.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DDS header (legacy, 128 bytes) for `w` × `h` with `mips` levels.
    fn header(w: u32, h: u32, mips: u32, fourcc: Option<&[u8; 4]>) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[0..4].copy_from_slice(b"DDS ");
        b[4..8].copy_from_slice(&124u32.to_le_bytes());
        b[8..12].copy_from_slice(&(0x1007u32 | if mips > 1 { 0x2_0000 } else { 0 }).to_le_bytes());
        b[12..16].copy_from_slice(&h.to_le_bytes());
        b[16..20].copy_from_slice(&w.to_le_bytes());
        b[28..32].copy_from_slice(&mips.to_le_bytes());
        b[76..80].copy_from_slice(&32u32.to_le_bytes());
        match fourcc {
            Some(f) => {
                b[80..84].copy_from_slice(&4u32.to_le_bytes());
                b[84..88].copy_from_slice(f);
            }
            None => {
                b[80..84].copy_from_slice(&0x41u32.to_le_bytes());
                b[88..92].copy_from_slice(&32u32.to_le_bytes());
                for (k, m) in [0xFFu32, 0xFF00, 0xFF_0000, 0xFF00_0000].iter().enumerate() {
                    b[92 + k * 4..96 + k * 4].copy_from_slice(&m.to_le_bytes());
                }
            }
        }
        b
    }

    /// An uncompressed 8 × 4 DDS with its 4 levels, each texel (200, 100, 50, 255).
    fn plain_dds() -> Vec<u8> {
        let mut b = header(8, 4, 4, None);
        for (w, h) in [(8, 4), (4, 2), (2, 1), (1, 1)] {
            for _ in 0..w * h {
                b.extend_from_slice(&[200, 100, 50, 255]);
            }
        }
        b
    }

    fn ps2(raw: bool, alpha: u8) -> Ps2 {
        Ps2 { width: 2, height: 1, rgba: vec![100, 50, 25, alpha, 100, 50, 25, 0], raw, smallest: None }
    }

    fn entry(gain: u8, ps2_alpha: bool) -> Entry {
        Entry { dds: "a.dds".into(), gain, ps2_alpha, score: 0.01, ambiguous: false, snow: false, own: false }
    }

    #[test]
    fn dds_levels() {
        let b = plain_dds();
        let d = parse_dds(&b).unwrap();
        assert_eq!((d.format, d.width, d.height), (Format::Masks([0xFF, 0xFF00, 0xFF_0000, 0xFF00_0000]), 8, 4));
        assert_eq!(d.levels.iter().map(|l| l.len()).collect::<Vec<_>>(), [128, 32, 8, 4]);
        // A BC1 file, 8 × 8 with its levels: 2 × 2, 1, 1, 1 blocks.
        let mut b = header(8, 8, 4, Some(b"DXT1"));
        b.extend(std::iter::repeat_n(0u8, 8 * (4 + 1 + 1 + 1)));
        let d = parse_dds(&b).unwrap();
        assert_eq!((d.format, d.levels.len(), d.levels[0].len()), (Format::Bc1, 4, 32));
        assert!(parse_dds(b"DDS short").is_err() && parse_dds(&[0u8; 200]).is_err());
    }

    /// Raw alpha: the DDS's 255 is 0x80; gain 2 halves the colours; the
    /// PS2's alpha kept, upscaled; the PS2's alpha past 0x80 left as the
    /// DDS has it.
    #[test]
    fn changed_as_the_entry_says() {
        let b = plain_dds();
        let p = prepare(&b, &entry(1, false), &ps2(true, 0x80), true).unwrap();
        assert_eq!((p.format, p.width, p.height, p.levels, p.data.len()), (Format::Rgba8, 8, 4, 4, (32 + 8 + 2 + 1) * 4));
        assert_eq!(&p.data[..4], &[200, 100, 50, 0x80]);
        let p = prepare(&b, &entry(2, false), &ps2(false, 0x80), true).unwrap();
        assert_eq!(&p.data[..4], &[100, 50, 25, 255]);
        let p = prepare(&b, &entry(1, false), &ps2(true, 0xFF), true).unwrap();
        assert_eq!(&p.data[..4], &[200, 100, 50, 255]);
        // The PS2's alpha, 0x80 on the left and 0 on the right, across the
        // first row of 8: held at the edges, bilinear between the centres.
        let p = prepare(&b, &entry(1, true), &ps2(true, 0x80), true).unwrap();
        let row: Vec<u8> = (0..8).map(|x| p.data[x * 4 + 3]).collect();
        assert_eq!(row, [128, 128, 112, 80, 48, 16, 0, 0]);
    }

    /// The levels made where the file has none, and held to the PS2's
    /// smallest where the GS picks them.
    #[test]
    fn levels_made_and_held() {
        assert_eq!((level_count(768, 768, None), level_count(768, 384, None), level_count(1, 1, None)), (10, 10, 1));
        assert_eq!((level_count(768, 768, Some((128, 128))), level_count(768, 768, Some((32, 64))), level_count(64, 64, Some((128, 128)))), (3, 4, 1));
        let mut b = header(8, 4, 1, None);
        for x in 0..32u8 {
            b.extend_from_slice(&[x * 8, 0, 0, 255]);
        }
        let p = prepare(&b, &entry(1, false), &ps2(false, 0x80), true).unwrap();
        assert_eq!((p.levels, p.data.len()), (4, (32 + 8 + 2 + 1) * 4));
        // The second level's first texel: the mean of (0, 8, 64, 72).
        assert_eq!(&p.data[128..132], &[36, 0, 0, 255]);
        let p = prepare(&b, &entry(1, false), &Ps2 { smallest: Some((4, 2)), ..ps2(false, 0x80) }, true).unwrap();
        assert_eq!(p.levels, 2);
    }

    /// Nothing to change and a GPU taking BC: the blocks as they are.
    #[test]
    fn blocks_pass_through() {
        let mut b = header(8, 8, 4, Some(b"DXT5"));
        b.extend(std::iter::repeat_n(7u8, 16 * (4 + 1 + 1 + 1)));
        let p = prepare(&b, &entry(1, false), &ps2(false, 0x80), true).unwrap();
        assert_eq!((p.format, p.levels, p.data.len()), (Format::Bc3, 4, 112));
        // Held to the PS2's smallest: the file's first levels.
        let p = prepare(&b, &entry(1, false), &Ps2 { smallest: Some((4, 4)), ..ps2(false, 0x80) }, true).unwrap();
        assert_eq!((p.format, p.levels, p.data.len()), (Format::Bc3, 2, 80));
        // Raw alpha to scale, or no BC on the GPU: decoded.
        assert_eq!(prepare(&b, &entry(1, false), &ps2(true, 0x80), true).unwrap().format, Format::Rgba8);
        assert_eq!(prepare(&b, &entry(1, false), &ps2(false, 0x80), false).unwrap().format, Format::Rgba8);
    }

    #[test]
    fn mapping_and_ambiguous() {
        let toml = r#"version = 1
[textures]
"data/char/a.ssh#0" = { dds = "textures/x, y.dds", gain = 2, ps2_alpha = true, score = 0.0123, worst = 0.05, name = "head", size = [128, 128] }
"data/worlds/bam.big/data/worlds/bam.ssb#tex/5" = { dds = "textures/GXB/Snow/w.dds", gain = 1, ps2_alpha = false, score = 0.02, worst = 0.05, name = "w", size = [64, 64] }
"#;
        let csv = "dds,verdict,detail\n\"textures/GXB/Snow/w.dds\",ambiguous,0.1\n\"textures/x, y.dds\",matched,0.2\n";
        let m = Mapping::parse(toml, Some(csv)).unwrap();
        let a = m.get("data/char/a.ssh#0", false).unwrap();
        assert_eq!((a.dds.as_str(), a.gain, a.ps2_alpha, a.ambiguous), ("textures/x, y.dds", 2, true, false));
        assert!(m.get("data/worlds/bam.big/data/worlds/bam.ssb#tex/5", false).is_none());
        let w = m.get("data/worlds/bam.big/data/worlds/bam.ssb#tex/5", true).unwrap();
        assert!(w.ambiguous && w.snow && !a.snow);
        assert!(w.used(true, true, true) && !w.used(true, false, true) && !w.used(true, true, false) && a.used(true, false, false));
        // Without the pack only the player's own.
        assert!(!w.used(false, true, true) && !a.used(false, true, true) && Entry::own("x.png".into()).used(false, false, false));
        assert!(Mapping::parse("version = 2\n[textures]\n", None).is_err());
    }

    #[test]
    fn keys() {
        let root = Path::new("extracted");
        assert_eq!(key(root, &root.join("DATA/CHAR/MACTXP.BIG/mac_Bord_c01.ssh"), 0).as_deref(), Some("data/char/mactxp.big/mac_bord_c01.ssh#0"));
        assert_eq!(key(root, Path::new("elsewhere/x.ssh"), 0), None);
    }

    /// Overrides by index, by name (asked only for a file that has one),
    /// and the world's, without case; a DDS before a PNG; a PNG decoded.
    #[test]
    fn overrides_found_by_their_names() {
        let dir = std::env::temp_dir().join(format!("ssx3-overrides-test-{}", std::process::id()));
        let char_dir = dir.join("DATA/CHAR/ALLEGTXP.BIG");
        std::fs::create_dir_all(&char_dir).unwrap();
        std::fs::create_dir_all(dir.join("world")).unwrap();
        let mut png = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png, 2, 1);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&[1, 2, 3, 4, 5, 6]).unwrap();
        }
        for f in ["arielle_Alph_a01.ssh.alph.png", "arielle_alph_b01.ssh.1.png", "arielle_alph_b01.ssh.1.dds", "notes.txt"] {
            std::fs::write(char_dir.join(f), &png).unwrap();
        }
        std::fs::write(dir.join("world/TEX_0042.png"), &png).unwrap();
        let o = Overrides::read(&dir);
        assert_eq!(o.len(), 3);
        let name = |p: Option<&Path>| p.map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!(name(o.find("data/char/allegtxp.big/arielle_alph_a01.ssh#0", || Some("alph".into()))).as_deref(), Some("arielle_Alph_a01.ssh.alph.png"));
        assert_eq!(name(o.find("data/char/allegtxp.big/arielle_alph_b01.ssh#1", || panic!("by index"))).as_deref(), Some("arielle_alph_b01.ssh.1.dds"));
        assert!(o.find("data/char/allegtxp.big/arielle_alph_c01.ssh#0", || panic!("no override by name there")).is_none());
        assert_eq!(name(o.find("data/worlds/bam.big/data/worlds/bam.ssb#tex/42", || None)).as_deref(), Some("TEX_0042.png"));
        assert!(o.find("data/worlds/bam.big/data/worlds/bam.ssb#lm/42", || None).is_none());
        assert_eq!(decode_png(&png).unwrap(), (2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]));
        let p = prepare_file(&png, true, &entry(1, false), &ps2(true, 0x80), true).unwrap();
        assert_eq!((p.format, p.levels, &p.data[..4]), (Format::Rgba8, 2, &[1u8, 2, 3, 0x80][..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The user's pack, when `SSX3_HD_PACK` names it (never read otherwise):
    /// its mapping reads, and an entry's DDS prepares at its own size.
    #[test]
    fn the_pack_when_named() {
        let Some(dir) = std::env::var_os("SSX3_HD_PACK") else { return };
        let dir = Path::new(&dir);
        let m = Mapping::read(dir).unwrap();
        assert!(m.entries.len() > 1000, "{}", m.entries.len());
        assert!(m.entries.values().any(|e| e.ambiguous));
        let (_, e) = m.entries.iter().find(|(k, e)| k.starts_with("data/char/") && e.gain == 2 && e.ps2_alpha).unwrap();
        let b = std::fs::read(dir.join(&e.dds)).unwrap();
        let p = prepare(&b, e, &Ps2 { width: 4, height: 4, rgba: vec![0x40; 64], raw: true, smallest: None }, true).unwrap();
        assert_eq!(p.format, Format::Rgba8);
        assert!(p.levels > 1 && p.width >= 64);
    }
}
