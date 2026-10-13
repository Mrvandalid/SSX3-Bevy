//! `hd-match <pack> <extracted> <out> [--pairs <dir>]`: matches a Dolphin
//! (GameCube) HD texture pack to the PS2 textures the port draws, by
//! content (`docs/mods.md`, *HD texture packs*).
//!
//! A Dolphin pack names each replacement by the hash of the GameCube
//! texture's data, which can't be computed from the PS2's, so each DDS is
//! decoded, brought down to the GameCube size its name gives, and compared
//! with every PS2 texture of the same shape: a coarse pass on 16 × 16
//! thumbnails picks the closest few, a fine pass compares those at the
//! smaller of the two sizes ([`compare`]).
//!
//! The mapping (PS2 key → DDS) is written to `<out>` (meant for the pack's
//! own folder: the pack and anything made from it stay out of the
//! repository), with a review list and every DDS's two best candidates
//! beside it.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Instant;

use rayon::prelude::*;
use ssx3_formats::world::{ssb, texture};
use ssx3_formats::{sfn, ssh};

use crate::Result;

/// The gains tried on the PS2 colours ([`gain`]).
const GAINS: [u8; 2] = [1, 2];
/// Thumbnail side for the coarse pass.
const THUMB: usize = 16;
/// Candidates the coarse pass hands the fine pass, per DDS.
const SHORTLIST: usize = 12;
/// A sure match: the mean distance at most this ([`compare`]) and the
/// worst block at most [`WORST`] (a texture that differs in one part, a
/// hat's band or an icon's colour, is another texture, however close the
/// rest).
pub const SURE: f32 = 0.04;
pub const WORST: f32 = 0.25;
/// A match by its lead: the mean distance at most [`LIKELY`], the
/// runner-up at least [`LEAD`] times as far, and the worst block at most
/// [`WORST_LED`] (the pack's repainted logos and crisper skies differ from
/// the PS2's in places, but nothing else comes close).
pub const LIKELY: f32 = 0.12;
pub const LEAD: f32 = 1.5;
pub const WORST_LED: f32 = 0.4;
/// A DDS whose [`detail`] is under this is near-flat: matched further than
/// its detail (or 0.012) only with twice the distance to the runner-up (the
/// GameCube's flat 32 × 32 lightmaps come near many dark textures).
pub const FLAT: f32 = 0.03;
/// Two candidates are a tie (the DDS is ambiguous between them) when the
/// second is within this factor of the first.
pub const TIE: f32 = 1.2;

/// An image as straight RGBA8.
#[derive(Clone)]
struct Rgba {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

/// A PS2 texture the port can draw.
struct Ps2 {
    /// The key the port looks it up by ([`key`]).
    key: String,
    /// Its source, for the report: the folder or BIG it comes from.
    source: String,
    /// Its name in the file (the shape's name, `tex/12`, `lm/3`, `atlas`).
    name: String,
    img: Rgba,
}

/// The mapping key of image `index` of a file at `rel` (its path under
/// `extracted/`, `/`-separated): lower case, then `#` and the index, as
/// the port's loaders can form it from the path they read and the image's
/// place in the file. World blocks use `#tex/<rid>` and `#lm/<rid>`, font
/// atlases `#atlas`.
pub fn key(rel: &str, index: &str) -> String {
    format!("{}#{index}", rel.replace('\\', "/").to_ascii_lowercase())
}

/// One DDS of the pack.
struct Dds {
    /// Path under the pack folder, `/`-separated.
    rel: String,
    /// The first folder under `textures/<game id>/` (the pack's category).
    category: String,
    /// The GameCube size from the name.
    w: usize,
    h: usize,
}

/// Features for comparing: Oklab and alpha (0–1) per pixel.
struct Feat {
    w: usize,
    h: usize,
    lab: Vec<[f32; 3]>,
    a: Vec<f32>,
}

/// A PS2 candidate for a DDS, scored.
#[derive(Clone, Copy)]
struct Cand {
    /// The distinct PS2 image.
    u: usize,
    /// The mean distance and the worst block's ([`compare`]).
    mean: f32,
    worst: f32,
    /// The gain on the PS2 colours it was scored at ([`gain`]).
    gain: u8,
    /// Scored on colour alone: the DDS is opaque, the PS2 image's alpha
    /// isn't, and the mod keeps the PS2's.
    colour_only: bool,
}

/// One DDS's result.
struct Matched {
    /// The shortlist, scored, best (smallest mean) first.
    cands: Vec<Cand>,
    /// The coarse pass liked the vertically flipped image better (a check
    /// on the orientation: GameCube and PS2 both store rows top first).
    flipped_better: bool,
    /// How much the DDS varies ([`detail`]).
    detail: f32,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Verdict {
    Matched,
    /// Matched, but another PS2 image ties ([`TIE`]).
    Ambiguous,
    Unmatched,
    Unreadable,
}

impl Matched {
    fn verdict(&self) -> Verdict {
        if self.error.is_some() {
            return Verdict::Unreadable;
        }
        let Some(top) = self.cands.first() else { return Verdict::Unmatched };
        let second = self.cands.get(1).map_or(f32::INFINITY, |c| c.mean);
        let led = second >= LEAD * top.mean;
        // A near-flat DDS is close to every texture of its colour: further
        // than it varies, it needs a clear lead.
        let flat_doubt = self.detail < FLAT && top.mean > self.detail.max(0.012) && second < 2.0 * top.mean;
        let accepted = !flat_doubt && ((top.mean <= SURE && top.worst <= WORST) || (top.mean <= LIKELY && led && top.worst <= WORST_LED));
        match accepted {
            false => Verdict::Unmatched,
            true if second <= TIE * top.mean + 0.002 => Verdict::Ambiguous,
            true => Verdict::Matched,
        }
    }

    /// The candidates a matched DDS may stand for: its best, and those tied
    /// with it that are sure matches themselves.
    fn takes(&self) -> impl Iterator<Item = &Cand> {
        let ok = matches!(self.verdict(), Verdict::Matched | Verdict::Ambiguous);
        let top = self.cands.first().map_or(0.0, |c| c.mean);
        self.cands.iter().enumerate().filter(move |&(i, c)| ok && (i == 0 || (c.mean <= TIE * top + 0.002 && c.mean <= SURE && c.worst <= WORST))).map(|(_, c)| c)
    }
}

pub fn run(pack: &Path, extracted: &Path, out: &Path, pairs: Option<&Path>) -> Result {
    let t0 = Instant::now();
    let ps2 = enumerate_ps2(extracted)?;
    // Identical images (the same pixels at the same size) are one candidate.
    let mut groups: HashMap<u64, usize> = HashMap::new();
    let mut unique: Vec<Vec<usize>> = Vec::new();
    for (i, t) in ps2.iter().enumerate() {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (t.img.w, t.img.h, &t.img.px).hash(&mut h);
        let u = *groups.entry(h.finish()).or_insert_with(|| {
            unique.push(Vec::new());
            unique.len() - 1
        });
        unique[u].push(i);
    }
    let uimg: Vec<&Rgba> = unique.iter().map(|g| &ps2[g[0]].img).collect();
    // Thumbnails at each gain.
    let uthumb: Vec<[Feat; 2]> = uimg.par_iter().map(|i| GAINS.map(|g| feat(&gain(&resize(i, THUMB, THUMB), g)))).collect();
    println!("{} PS2 images ({} distinct) in {:.1} s", ps2.len(), unique.len(), t0.elapsed().as_secs_f32());

    let dds = enumerate_dds(pack)?;
    println!("{} DDS files", dds.len());
    if let Some(dir) = pairs {
        std::fs::create_dir_all(dir)?;
    }
    let t1 = Instant::now();
    let results: Vec<Matched> = (0..dds.len())
        .into_par_iter()
        .map(|d| {
            let fail = |e: String| Matched { cands: Vec::new(), flipped_better: false, detail: 0.0, error: Some(e) };
            let img = match std::fs::read(pack.join(&dds[d].rel)).map_err(|e| e.to_string()).and_then(|b| decode_dds(&b)) {
                Ok(i) => i,
                Err(e) => return fail(e),
            };
            let (w, h) = (dds[d].w, dds[d].h);
            if img.w * h != img.h * w {
                return fail(format!("{}x{} isn't the shape of {w}x{h}", img.w, img.h));
            }
            let small = resize(&img, w, h);
            drop(img);
            let thumb = feat(&resize(&small, THUMB, THUMB));
            let flip = feat(&resize(&flip_v(&small), THUMB, THUMB));
            // An opaque DDS (its GameCube format had no alpha, or none was
            // used) is also compared on colour alone: the PS2 texture may
            // keep something else in its alpha (the boards' gloss).
            let modes: &[bool] = if small.px.chunks_exact(4).all(|p| p[3] >= 250) { &[false, true] } else { &[false] };
            let best_of = |x: &Feat, ys: &[Feat; 2]| ys.iter().flat_map(|y| modes.iter().map(move |&m| compare(x, y, m).0)).fold(f32::INFINITY, f32::min);
            // Same shape only.
            let mut coarse: Vec<(usize, f32, f32)> = uimg
                .iter()
                .enumerate()
                .filter(|(_, p)| p.w * h == p.h * w)
                .map(|(u, _)| (u, best_of(&thumb, &uthumb[u]), best_of(&flip, &uthumb[u])))
                .collect();
            coarse.sort_by(|a, b| a.1.total_cmp(&b.1));
            let flipped_better = match (coarse.first(), coarse.iter().map(|c| c.2).min_by(f32::total_cmp)) {
                (Some(c), Some(f)) => f + 0.02 < c.1,
                _ => false,
            };
            let mut cands: Vec<Cand> = coarse
                .iter()
                .take(SHORTLIST)
                .filter_map(|&(u, _, _)| {
                    let p = uimg[u];
                    let (cw, ch) = (w.min(p.w), h.min(p.h));
                    let a = feat(&resize(&small, cw, ch));
                    let b = resize(p, cw, ch);
                    GAINS
                        .iter()
                        .flat_map(|&g| {
                            let b = feat(&gain(&b, g));
                            modes.iter().map(|&colour_only| (g, colour_only, compare(&a, &b, colour_only))).collect::<Vec<_>>()
                        })
                        .map(|(g, colour_only, (mean, worst))| Cand { u, mean, worst, gain: g, colour_only })
                        // Colour alone only where it does better.
                        .min_by(|x, y| (x.mean + if x.colour_only { 1e-4 } else { 0.0 }).total_cmp(&(y.mean + if y.colour_only { 1e-4 } else { 0.0 })))
                })
                .collect();
            cands.sort_by(|a, b| a.mean.total_cmp(&b.mean));
            if let (Some(dir), Some(c)) = (pairs, cands.first()) {
                // The DDS and its best candidate side by side, at the
                // smaller size, the gain applied.
                let p = uimg[c.u];
                let (cw, ch) = (w.min(p.w), h.min(p.h));
                let (a, mut b) = (resize(&small, cw, ch), gain(&resize(p, cw, ch), c.gain));
                if c.colour_only {
                    b.px.chunks_exact_mut(4).for_each(|q| q[3] = 255);
                }
                let px: Vec<u8> = a.px.chunks_exact(cw * 4).zip(b.px.chunks_exact(cw * 4)).flat_map(|(x, y)| x.iter().chain(y).copied()).collect();
                let name = dds[d].rel.trim_start_matches("textures/").replace('/', "~");
                let _ = crate::convert::write_png(&dir.join(format!("{:.3}_{name}.png", c.mean)), 2 * cw as u32, ch as u32, &px);
            }
            Matched { cands, flipped_better, detail: detail(&feat(&small)), error: None }
        })
        .collect();
    let match_time = t1.elapsed().as_secs_f32();

    // Each distinct PS2 image takes the DDS that scores best on it among
    // the matched DDS that may stand for it ([`Matched::takes`]): a DDS
    // between two near-identical PS2 images stands for both unless the
    // other has a closer DDS of its own.
    let mut take: HashMap<usize, (usize, Cand)> = HashMap::new();
    for (d, m) in results.iter().enumerate() {
        for &c in m.takes() {
            let e = take.entry(c.u).or_insert((d, c));
            if c.mean < e.1.mean {
                *e = (d, c);
            }
        }
    }

    // The mapping.
    let mut toml = String::new();
    writeln!(toml, "# Written by `ssx3-extract hd-match` (docs/mods.md, \"HD texture packs\"); regenerate rather than edit.")?;
    writeln!(toml, "# [textures]: PS2 texture key (its file under extracted/, lower case, `#`, the image) -> the pack's DDS:")?;
    writeln!(toml, "#   dds: path under the pack folder; gain: the PS2 colours x gain match the DDS (2: the DDS is twice as")?;
    writeln!(toml, "#   bright, as the GameCube stores what the PS2 lights at 2x); ps2_alpha: the DDS is opaque and matched on")?;
    writeln!(toml, "#   colour alone, the PS2 image's alpha (another use: gloss) is to be kept; score, worst: mean and worst-block distance")?;
    writeln!(toml, "#   (Oklab, coverage-weighted, plus alpha difference; 0 = same); name, size: the PS2 image's.")?;
    writeln!(toml, "version = 1\n\n[textures]")?;
    let mut rows: Vec<(String, String)> = Vec::new();
    for (&u, &(d, c)) in &take {
        for &i in &unique[u] {
            let t = &ps2[i];
            rows.push((
                t.key.clone(),
                format!(
                    "{{ dds = {}, gain = {}, ps2_alpha = {}, score = {:.4}, worst = {:.4}, name = {}, size = [{}, {}] }}",
                    quote(&dds[d].rel),
                    c.gain,
                    c.colour_only,
                    c.mean,
                    c.worst,
                    quote(&t.name),
                    t.img.w,
                    t.img.h
                ),
            ));
        }
    }
    rows.sort();
    for (k, v) in &rows {
        writeln!(toml, "{} = {v}", quote(k))?;
    }
    std::fs::write(out, toml)?;

    // Every DDS's two best candidates.
    let mut csv = String::from("dds,verdict,detail,score,worst,gain,colour_only,ps2,second_score,second_ps2\n");
    let verdicts: Vec<Verdict> = results.iter().map(Matched::verdict).collect();
    for ((m, v), d) in results.iter().zip(&verdicts).zip(&dds) {
        let c = |i: usize| m.cands.get(i);
        let v = match v {
            Verdict::Matched => "matched",
            Verdict::Ambiguous => "ambiguous",
            Verdict::Unmatched => "unmatched",
            Verdict::Unreadable => "unreadable",
        };
        let first = c(0).map_or(",,,,".into(), |c| format!("{:.4},{:.4},{},{},{}", c.mean, c.worst, c.gain, c.colour_only, ps2[unique[c.u][0]].key));
        let second = c(1).map_or(",".into(), |c| format!("{:.4},{}", c.mean, ps2[unique[c.u][0]].key));
        writeln!(csv, "\"{}\",{v},{:.4},{first},{second}", d.rel, m.detail)?;
    }
    std::fs::write(out.with_extension("dds.csv"), csv)?;

    // The report: by the pack's category.
    #[derive(Default)]
    struct Count {
        total: usize,
        matched: usize,
        ambiguous: usize,
        unmatched: usize,
        failed: usize,
    }
    let mut by_cat: BTreeMap<&str, Count> = BTreeMap::new();
    let edges = [0.01, 0.02, 0.04, 0.06, 0.08, 0.12, 0.2, f32::INFINITY];
    let mut hist = [[0usize; 2]; 8];
    let (mut flipped, mut gains) = (0, BTreeMap::new());
    for ((m, &v), d) in results.iter().zip(&verdicts).zip(&dds) {
        let c = by_cat.entry(&d.category).or_default();
        c.total += 1;
        match v {
            Verdict::Matched => c.matched += 1,
            Verdict::Ambiguous => c.ambiguous += 1,
            Verdict::Unmatched => c.unmatched += 1,
            Verdict::Unreadable => c.failed += 1,
        }
        flipped += usize::from(m.flipped_better);
        if let Some(top) = m.cands.first() {
            let ok = matches!(v, Verdict::Matched | Verdict::Ambiguous);
            hist[edges.iter().position(|&e| top.mean <= e).unwrap_or(7)][usize::from(ok)] += 1;
            if ok {
                *gains.entry(top.gain).or_insert(0usize) += 1;
            }
        }
    }
    let mut report = String::new();
    writeln!(report, "by pack category (DDS): total, matched, ambiguous (matched, another PS2 image within {TIE}x), unmatched, unreadable")?;
    let mut sum = Count::default();
    for (cat, c) in &by_cat {
        writeln!(report, "  {:<48} {:>5} {:>5} {:>5} {:>5} {:>3}", cat, c.total, c.matched, c.ambiguous, c.unmatched, c.failed)?;
        sum.total += c.total;
        sum.matched += c.matched;
        sum.ambiguous += c.ambiguous;
        sum.unmatched += c.unmatched;
        sum.failed += c.failed;
    }
    writeln!(report, "  {:<48} {:>5} {:>5} {:>5} {:>5} {:>3}", "all", sum.total, sum.matched, sum.ambiguous, sum.unmatched, sum.failed)?;
    writeln!(report, "best score per DDS (accepted, not):")?;
    let mut lo = 0.0;
    for (e, [no, yes]) in edges.iter().zip(hist) {
        writeln!(report, "  {lo:.2} - {e:<5.2} {yes:>5} {no:>5}")?;
        lo = *e;
    }
    writeln!(report, "DDS the coarse pass liked better flipped vertically: {flipped}")?;
    writeln!(report, "accepted DDS by the gain on the PS2 colours: {gains:?}")?;
    // By PS2 source: images with a DDS, of all.
    let mut by_src: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut mapped = vec![false; ps2.len()];
    for &u in take.keys() {
        for &i in &unique[u] {
            mapped[i] = true;
        }
    }
    for (t, &m) in ps2.iter().zip(&mapped) {
        let e = by_src.entry(&t.source).or_default();
        e.0 += 1;
        e.1 += usize::from(m);
    }
    writeln!(report, "by PS2 source: images, with a DDS")?;
    for (s, (n, m)) in &by_src {
        writeln!(report, "  {s:<48} {n:>5} {m:>5}")?;
    }
    writeln!(report, "PS2 images mapped: {} of {} ({} distinct of {})", mapped.iter().filter(|&&m| m).count(), ps2.len(), take.len(), unique.len())?;
    writeln!(report, "match time {match_time:.1} s, total {:.1} s", t0.elapsed().as_secs_f32())?;
    print!("{report}");
    for (m, d) in results.iter().zip(&dds).filter(|(m, _)| m.error.is_some()).take(10) {
        println!("  unreadable: {}: {}", d.rel, m.error.as_deref().unwrap_or_default());
    }

    // The review list: the closest calls among the matched, then the
    // nearest misses.
    let mut list = String::new();
    let line = |list: &mut String, c: &Cand| -> std::fmt::Result {
        let t = &ps2[unique[c.u][0]];
        let more = if unique[c.u].len() > 1 { format!(" (+{} same)", unique[c.u].len() - 1) } else { String::new() };
        let colour = if c.colour_only { " colour only" } else { "" };
        writeln!(list, "  {:.4} worst {:.3} x{}{colour} {} {} {}x{}{more}", c.mean, c.worst, c.gain, t.key, t.name, t.img.w, t.img.h)
    };
    let lead = |m: &Matched| m.cands.get(1).map_or(f32::INFINITY, |s| s.mean / m.cands[0].mean.max(1e-4));
    let mut close: Vec<usize> = (0..results.len()).filter(|&d| verdicts[d] == Verdict::Ambiguous).collect();
    close.sort_by(|&a, &b| lead(&results[a]).total_cmp(&lead(&results[b])));
    writeln!(list, "# hd-match review. Ambiguous DDS, closest first: the DDS, then its candidates (score, worst block, gain, PS2 key, name, size).")?;
    for &d in close.iter().take(100) {
        writeln!(list, "{}", dds[d].rel)?;
        for c in results[d].cands.iter().take(3) {
            line(&mut list, c)?;
        }
    }
    let mut misses: Vec<usize> = (0..results.len()).filter(|&d| verdicts[d] == Verdict::Unmatched && !results[d].cands.is_empty()).collect();
    misses.sort_by(|&a, &b| results[a].cands[0].mean.total_cmp(&results[b].cands[0].mean));
    writeln!(list, "\n# Unmatched DDS, nearest first: the DDS, its two best candidates.")?;
    for &d in misses.iter().take(100) {
        writeln!(list, "{}", dds[d].rel)?;
        for c in results[d].cands.iter().take(2) {
            line(&mut list, c)?;
        }
    }
    std::fs::write(out.with_extension("review.txt"), list)?;
    println!("wrote {} keys to {} (the review list and every DDS's candidates beside it)", rows.len(), out.display());
    Ok(())
}

/// A TOML basic string.
fn quote(s: &str) -> String {
    let mut q = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => q.push_str("\\\""),
            '\\' => q.push_str("\\\\"),
            c if c.is_control() => q.push_str(&format!("\\u{:04X}", c as u32)),
            c => q.push(c),
        }
    }
    q.push('"');
    q
}

/// Every texture the port draws from `extracted/`: each shape file's
/// images (the riders' parts, boards and icons, the HUD, the front end,
/// effects), the world's textures and lightmaps, and the fonts' atlases.
fn enumerate_ps2(extracted: &Path) -> Result<Vec<Ps2>> {
    let mut files = Vec::new();
    walk(extracted, &mut files)?;
    let rel = |p: &Path| p.strip_prefix(extracted).unwrap_or(p).to_string_lossy().replace('\\', "/");
    let source = |r: &str| {
        let parts: Vec<&str> = r.split('/').collect();
        parts[..parts.len().saturating_sub(1).min(2)].join("/")
    };
    let mut out: Vec<Ps2> = files
        .par_iter()
        .flat_map_iter(|p| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let r = rel(p);
            let mut v = Vec::new();
            match ext.as_str() {
                "ssh" => {
                    if let Some(images) = std::fs::read(p).ok().and_then(|d| ssh::decode(&d).ok()) {
                        for (i, img) in images.into_iter().enumerate() {
                            v.push(Ps2 { key: key(&r, &i.to_string()), source: source(&r), name: img.name().to_string(), img: Rgba { w: img.width as usize, h: img.height as usize, px: img.rgba } });
                        }
                    }
                }
                "sfn" => {
                    // As the port uploads it (`canvas::font_atlas`): white,
                    // the coverage as alpha.
                    if let Some(f) = std::fs::read(p).ok().and_then(|d| sfn::parse(&d).ok()) {
                        let px = f.coverage.iter().flat_map(|&c| [255, 255, 255, c]).collect();
                        v.push(Ps2 { key: key(&r, "atlas"), source: source(&r), name: "atlas".into(), img: Rgba { w: f.atlas_width as usize, h: f.atlas_height as usize, px } });
                    }
                }
                "ssb" => v = world_textures(p, &r).unwrap_or_default(),
                _ => {}
            }
            v
        })
        .collect();
    out.retain(|t| t.img.w > 0 && t.img.h > 0 && t.img.px.len() == t.img.w * t.img.h * 4);
    out.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(out)
}

/// A world's textures and lightmaps (`World::load`'s maps: by resource id,
/// the last block of an id kept).
fn world_textures(path: &Path, rel: &str) -> Result<Vec<Ps2>> {
    let file = std::fs::read(path)?;
    let mut blocks: BTreeMap<(bool, u32), Vec<u8>> = BTreeMap::new();
    for g in ssb::groups(&file)? {
        for b in ssb::blocks(&g)? {
            let lm = match b.kind {
                ssb::kind::TEXTURES => false,
                ssb::kind::LIGHTMAPS => true,
                _ => continue,
            };
            blocks.insert((lm, b.rid), b.data.to_vec());
        }
    }
    Ok(blocks
        .into_par_iter()
        .filter_map(|((lm, rid), data)| {
            let t = texture::decode(&data).ok()?;
            let index = format!("{}/{rid}", if lm { "lm" } else { "tex" });
            let source = if lm { "world lightmaps" } else { "world textures" };
            Some(Ps2 { key: key(rel, &index), source: source.into(), name: index, img: Rgba { w: t.width as usize, h: t.height as usize, px: t.rgba } })
        })
        .collect())
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            walk(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

/// The pack's DDS files under `textures/`, with the size their names give.
fn enumerate_dds(pack: &Path) -> Result<Vec<Dds>> {
    let mut files = Vec::new();
    walk(&pack.join("textures"), &mut files)?;
    let mut out = Vec::new();
    for p in files {
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dds")) {
            continue;
        }
        let rel = p.strip_prefix(pack).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        let Some((w, h)) = dolphin_size(&p.file_stem().unwrap_or_default().to_string_lossy()) else {
            println!("  skipped (not a Dolphin name): {rel}");
            continue;
        };
        // textures/<game id>/<category>/…
        let category = rel.split('/').nth(2).filter(|_| rel.matches('/').count() > 2).unwrap_or("(top)").to_string();
        out.push(Dds { rel, category, w, h });
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

/// The GameCube size in a Dolphin name, `tex1_<w>x<h>_…`.
pub fn dolphin_size(stem: &str) -> Option<(usize, usize)> {
    let size = stem.strip_prefix("tex1_")?.split('_').next()?;
    let (w, h) = size.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// The first level of a DDS: BC1, BC2, BC3, BC7 (legacy or DX10 header) or
/// 32-bit uncompressed by its channel masks.
fn decode_dds(b: &[u8]) -> std::result::Result<Rgba, String> {
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or("short header");
    if b.get(0..4) != Some(b"DDS ") {
        return Err("not a DDS".into());
    }
    let (h, w) = (u32_at(12)? as usize, u32_at(16)? as usize);
    let pf_flags = u32_at(80)?;
    let fourcc = &b[84..88];
    enum Kind {
        Bc(usize, fn(&[u8], &mut [u8], usize)),
        Masks([u32; 4]),
        Rgba8,
    }
    let (kind, data) = if pf_flags & 4 != 0 {
        match fourcc {
            b"DXT1" => (Kind::Bc(8, bcdec_rs::bc1), 128),
            b"DXT3" => (Kind::Bc(16, bcdec_rs::bc2), 128),
            b"DXT5" => (Kind::Bc(16, bcdec_rs::bc3), 128),
            b"DX10" => {
                let k = match u32_at(128)? {
                    70..=72 => Kind::Bc(8, bcdec_rs::bc1),
                    73..=75 => Kind::Bc(16, bcdec_rs::bc2),
                    76..=78 => Kind::Bc(16, bcdec_rs::bc3),
                    97..=99 => Kind::Bc(16, bcdec_rs::bc7),
                    27..=29 => Kind::Rgba8,
                    87 | 90 | 91 => Kind::Masks([0xFF0000, 0xFF00, 0xFF, 0xFF00_0000]),
                    f => return Err(format!("DXGI format {f}")),
                };
                (k, 148)
            }
            f => return Err(format!("fourcc {}", String::from_utf8_lossy(f))),
        }
    } else if u32_at(88)? == 32 {
        (Kind::Masks([u32_at(92)?, u32_at(96)?, u32_at(100)?, if pf_flags & 1 != 0 { u32_at(104)? } else { 0 }]), 128)
    } else {
        return Err(format!("{}-bit uncompressed", u32_at(88)?));
    };
    let src = &b[data.min(b.len())..];
    let mut px = vec![0u8; w * h * 4];
    match kind {
        Kind::Bc(size, f) => {
            let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
            if src.len() < bw * bh * size {
                return Err("truncated".into());
            }
            let mut block = [0u8; 64];
            for by in 0..bh {
                for bx in 0..bw {
                    let i = (by * bw + bx) * size;
                    f(&src[i..i + size], &mut block, 16);
                    for y in 0..4.min(h - by * 4) {
                        for x in 0..4.min(w - bx * 4) {
                            let o = ((by * 4 + y) * w + bx * 4 + x) * 4;
                            px[o..o + 4].copy_from_slice(&block[(y * 4 + x) * 4..][..4]);
                        }
                    }
                }
            }
        }
        Kind::Rgba8 => px.copy_from_slice(src.get(..w * h * 4).ok_or("truncated")?),
        Kind::Masks(m) => {
            let src = src.get(..w * h * 4).ok_or("truncated")?;
            let ch = |v: u32, mask: u32| if mask == 0 { 255 } else { ((v & mask) >> mask.trailing_zeros()) as u8 };
            for (o, s) in px.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                let v = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                o.copy_from_slice(&[ch(v, m[0]), ch(v, m[1]), ch(v, m[2]), ch(v, m[3])]);
            }
        }
    }
    Ok(Rgba { w, h, px })
}

/// The PS2 colours times `g`, held to 255: the GS's MODULATE takes 0x80 in
/// the vertex colour as 1.0, so a texture lit at up to 2.0 (the riders') is
/// stored at half its brightness, and the GameCube's is stored at full.
fn gain(i: &Rgba, g: u8) -> Rgba {
    if g == 1 {
        return i.clone();
    }
    let px = i.px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]].map(|c| (u16::from(c) * u16::from(g)).min(255) as u8).into_iter().chain([p[3]])).collect();
    Rgba { w: i.w, h: i.h, px }
}

fn flip_v(i: &Rgba) -> Rgba {
    let px = i.px.chunks_exact(i.w * 4).rev().flatten().copied().collect();
    Rgba { w: i.w, h: i.h, px }
}

/// Area-average resampling to `w` × `h`, colours weighted by alpha (a
/// transparent texel's colour doesn't bleed into its neighbours), falling
/// back to the plain mean where everything is transparent.
fn resize(i: &Rgba, w: usize, h: usize) -> Rgba {
    if (i.w, i.h) == (w, h) {
        return i.clone();
    }
    // Per texel: r·a, g·a, b·a, a, r, g, b.
    let src: Vec<[f32; 7]> = i
        .px
        .chunks_exact(4)
        .map(|p| {
            let a = f32::from(p[3]);
            let [r, g, b] = [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])];
            [r * a, g * a, b * a, a, r, g, b]
        })
        .collect();
    // The source span [start, end) of output cell `o` of `n` from `len`, as
    // (index, weight) pairs.
    let spans = |len: usize, n: usize| -> Vec<Vec<(usize, f32)>> {
        (0..n)
            .map(|o| {
                let (s, e) = (o as f64 * len as f64 / n as f64, (o + 1) as f64 * len as f64 / n as f64);
                (s.floor() as usize..(e.ceil() as usize).min(len))
                    .map(|k| (k, ((e.min(k as f64 + 1.0) - s.max(k as f64)) as f32).max(0.0)))
                    .filter(|&(_, wt)| wt > 0.0)
                    .collect()
            })
            .collect()
    };
    let (xs, ys) = (spans(i.w, w), spans(i.h, h));
    let mut rows = vec![[0f32; 7]; w * i.h];
    for y in 0..i.h {
        for (x, span) in xs.iter().enumerate() {
            let mut acc = [0f32; 7];
            for &(k, wt) in span {
                for c in 0..7 {
                    acc[c] += src[y * i.w + k][c] * wt;
                }
            }
            rows[y * w + x] = acc;
        }
    }
    let mut px = Vec::with_capacity(w * h * 4);
    for span in &ys {
        for x in 0..w {
            let (mut acc, mut total) = ([0f32; 7], 0.0);
            for &(k, wt) in span {
                for c in 0..7 {
                    acc[c] += rows[k * w + x][c] * wt;
                }
                total += wt;
            }
            let area = total * xs[x].iter().map(|s| s.1).sum::<f32>();
            let rgb = if acc[3] > 1e-3 { [acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3]] } else { [acc[4] / area, acc[5] / area, acc[6] / area] };
            px.extend(rgb.iter().chain([&(acc[3] / area)]).map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    Rgba { w, h, px }
}

/// sRGB to Oklab (Björn Ottosson's matrices).
fn oklab(p: &[u8]) -> [f32; 3] {
    let lin = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(p[0]), lin(p[1]), lin(p[2]));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn feat(i: &Rgba) -> Feat {
    Feat { w: i.w, h: i.h, lab: i.px.chunks_exact(4).map(oklab).collect(), a: i.px.chunks_exact(4).map(|p| f32::from(p[3]) / 255.0).collect() }
}

/// How much an image varies: the coverage-weighted mean Oklab distance of
/// its texels from its mean colour (0 for a flat colour).
fn detail(f: &Feat) -> f32 {
    let wsum = f.a.iter().sum::<f32>().max(1e-6);
    let mut mean = [0f32; 3];
    for (p, &a) in f.lab.iter().zip(&f.a) {
        (0..3).for_each(|c| mean[c] += p[c] * a / wsum);
    }
    f.lab.iter().zip(&f.a).map(|(p, &a)| a * (0..3).map(|c| (p[c] - mean[c]).powi(2)).sum::<f32>().sqrt()).sum::<f32>() / wsum
}

/// The distance of two images of one size, as (mean, worst block): per
/// texel, the Oklab ΔE weighted by the smaller of the two coverages (a
/// colour under transparency is never seen, and the two often differ
/// there: black on the PS2, white on the GameCube), plus the alpha
/// difference, which counts where one is transparent and the other not.
/// The mean is the weighted ΔE's mean plus the alpha difference's. The
/// worst block is the largest over the cells of an 8 × 8 grid of the
/// weighted ΔE's sum over the cell's texels (not its weights, so a cell
/// both leave transparent counts for nothing) plus the alpha difference's.
/// `colour_only` compares every texel's colour, unweighted, and not alpha.
fn compare(a: &Feat, b: &Feat, colour_only: bool) -> (f32, f32) {
    debug_assert_eq!((a.w, a.h), (b.w, b.h));
    const GRID: usize = 8;
    let (gw, gh) = (GRID.min(a.w), GRID.min(a.h));
    // Per cell: weighted ΔE, weight, alpha difference, texels.
    let mut cells = vec![[0f32; 4]; gw * gh];
    for y in 0..a.h {
        for x in 0..a.w {
            let k = y * a.w + x;
            let wt = if colour_only { 1.0 } else { a.a[k].min(b.a[k]).max(1e-3) };
            let [l1, a1, b1] = a.lab[k];
            let [l2, a2, b2] = b.lab[k];
            let c = &mut cells[(y * gh / a.h) * gw + x * gw / a.w];
            c[0] += wt * ((l1 - l2).powi(2) + (a1 - a2).powi(2) + (b1 - b2).powi(2)).sqrt();
            c[1] += wt;
            c[2] += if colour_only { 0.0 } else { (a.a[k] - b.a[k]).abs() };
            c[3] += 1.0;
        }
    }
    let all = cells.iter().fold([0f32; 4], |s, c| [s[0] + c[0], s[1] + c[1], s[2] + c[2], s[3] + c[3]]);
    (all[0] / all[1] + all[2] / all[3], cells.iter().map(|c| (c[0] + c[2]) / c[3]).fold(0.0, f32::max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dolphin_names_give_their_size() {
        assert_eq!(dolphin_size("tex1_128x64_m_029e59af0b0bb363_cb43ce4366ab2f5e_9"), Some((128, 64)));
        assert_eq!(dolphin_size("tex1_256x256_029e59af0b0bb363_14_arb (1) (1)"), Some((256, 256)));
        assert_eq!(dolphin_size("logo"), None);
    }

    #[test]
    fn keys_are_lower_case_paths_and_an_index() {
        assert_eq!(key("DATA\\CHAR/MACTXP.BIG/mac_bord_C01.ssh", "0"), "data/char/mactxp.big/mac_bord_c01.ssh#0");
    }

    #[test]
    fn area_average_keeps_flat_colours_and_ignores_transparent_texels() {
        let px = [[200, 100, 50, 255], [0, 0, 0, 0]].iter().cycle().take(16).flatten().copied().collect();
        let small = resize(&Rgba { w: 4, h: 4, px }, 2, 2);
        assert_eq!(&small.px[0..4], &[200, 100, 50, 128]);
        // Thirds: 3 → 2 splits the middle texel.
        let px = [10u8, 10, 10, 255, 40, 40, 40, 255, 70, 70, 70, 255].to_vec();
        assert_eq!(resize(&Rgba { w: 3, h: 1, px }, 2, 1).px, [20, 20, 20, 255, 60, 60, 60, 255]);
    }

    #[test]
    fn identical_images_score_zero() {
        let i = Rgba { w: 2, h: 1, px: vec![10, 200, 30, 255, 90, 9, 250, 128] };
        assert!(compare(&feat(&i), &feat(&i), false).0 < 1e-6);
        let j = Rgba { w: 2, h: 1, px: vec![10, 200, 30, 255, 90, 9, 250, 0] };
        assert!((compare(&feat(&i), &feat(&j), false).0 - 0.5 * 128.0 / 255.0).abs() < 1e-3);
        // On colour alone they're the same.
        assert!(compare(&feat(&i), &feat(&j), true).0 < 1e-6);
    }
}
