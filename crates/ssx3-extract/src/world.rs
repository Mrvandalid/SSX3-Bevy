//! World commands: survey and export of `bam.ssb` and its tables.

use std::collections::BTreeMap;
use std::path::Path;

use ssx3_formats::world::{aip, patch, ssb, texture};

use crate::Result;

/// `world-stats <ssb>`: block counts and sizes per kind, and the track bytes seen.
pub fn stats(ssb_path: &Path) -> Result {
    let file = std::fs::read(ssb_path)?;
    let groups = ssb::groups(&file)?;
    let mut per_kind: BTreeMap<u8, (usize, usize, BTreeMap<u8, usize>)> = BTreeMap::new();
    let mut total = 0;
    for g in &groups {
        total += g.len();
        for b in ssb::blocks(g)? {
            let e = per_kind.entry(b.kind).or_default();
            e.0 += 1;
            e.1 += b.data.len();
            *e.2.entry(b.track).or_default() += 1;
        }
    }
    println!("{} groups, {:.1} MB decompressed", groups.len(), total as f64 / 1_048_576.0);
    for (kind, (count, bytes, tracks)) in per_kind {
        let tracks: Vec<String> = tracks.iter().map(|(t, n)| format!("{t}:{n}")).collect();
        println!("{kind:>2} {:<18} {count:>6} blocks {:>9.1} KB  tracks {}", ssb::kind::name(kind), bytes as f64 / 1024.0, tracks.join(" "));
    }
    Ok(())
}

/// `world-dump <ssb> <kind> <count> <dir>`: writes the first blocks of a kind as raw files.
pub fn dump(ssb_path: &Path, kind: u8, count: usize, dir: &Path) -> Result {
    let file = std::fs::read(ssb_path)?;
    std::fs::create_dir_all(dir)?;
    let mut n = 0;
    for g in ssb::groups(&file)? {
        for b in ssb::blocks(&g)?.into_iter().filter(|b| b.kind == kind) {
            if n == count {
                return Ok(());
            }
            std::fs::write(dir.join(format!("k{kind:02}_{n:05}_t{}_r{}.bin", b.track, b.rid)), b.data)?;
            n += 1;
        }
    }
    Ok(())
}

/// `world-textures <ssb> <dir> [limit]`: decodes texture and lightmap blocks
/// to PNG, their mipmap levels beside them.
pub fn textures(ssb_path: &Path, dir: &Path, limit: usize) -> Result {
    let file = std::fs::read(ssb_path)?;
    std::fs::create_dir_all(dir)?;
    let (mut written, mut mipped, mut failed) = (0, 0, Vec::new());
    let mut seen = std::collections::HashSet::new();
    for g in ssb::groups(&file)? {
        for b in ssb::blocks(&g)? {
            let prefix = match b.kind {
                ssb::kind::TEXTURES => "tex",
                ssb::kind::LIGHTMAPS => "lm",
                _ => continue,
            };
            // The same texture is stored again in later groups; keep the first.
            if written >= limit || !seen.insert((b.kind, b.rid)) {
                continue;
            }
            match texture::decode(b.data) {
                Ok(t) => {
                    crate::convert::write_png(&dir.join(format!("{prefix}_{:04}.png", b.rid)), t.width, t.height, &t.rgba)?;
                    // The mipmap levels, each half the last.
                    for (k, m) in t.mips.iter().enumerate() {
                        let (w, h) = ((t.width >> (k + 1)).max(1), (t.height >> (k + 1)).max(1));
                        crate::convert::write_png(&dir.join(format!("{prefix}_{:04}_m{}.png", b.rid, k + 1)), w, h, m)?;
                    }
                    mipped += usize::from(!t.mips.is_empty());
                    written += 1;
                }
                Err(e) => failed.push(format!("{prefix} {}: {e}", b.rid)),
            }
        }
    }
    println!("wrote {written} PNGs ({mipped} with mipmap levels, written beside them as _m1, _m2…), {} failures", failed.len());
    failed.iter().take(10).for_each(|f| println!("  {f}"));
    Ok(())
}

/// `world-pages <ssb> [location]`: each page of the stream index (`bam.sdb`
/// beside the `.ssb`, `docs/formats/sdb.md`): the location whose pages hold
/// it, leaf or base, its 32 KB chunks on disc up to its `CEND`, its
/// decompressed bytes by where the world cache puts them (the location's
/// pools, the main heap for shared blocks and AI paths; blocks seen in an
/// earlier page skipped, as `worldcache_block_alloc` skips a repeat), and
/// how many instances and patches the draw test streams by it.
pub fn pages(ssb_path: &Path, only: Option<u8>) -> Result {
    use ssx3_formats::world::{model, sdb};
    let file = std::fs::read(ssb_path)?;
    let index = sdb::parse(&std::fs::read(ssb_path.with_extension("sdb"))?)?;
    let owner = |p: usize| {
        index.locations.iter().position(|l| {
            let base = l.base_page as usize;
            (base + 1).saturating_sub(l.page_count as usize) <= p && p <= base
        })
    };
    let (mut seen, mut on_page) = (std::collections::HashSet::new(), BTreeMap::<(u8, i16), (usize, usize)>::new());
    let mut rows = Vec::new();
    for (p, page) in index.pages.iter().enumerate() {
        // The chunks from the page's offset through its CEND.
        let (mut at, mut chunks, mut packed) = (page.offset as usize, 0, 0);
        let mut group = Vec::new();
        loop {
            let tag = &file[at..at + 4];
            let size = u32::from_le_bytes(file[at + 4..at + 8].try_into()?) as usize;
            group.extend(ssx3_formats::refpack::decompress(&file[at + 8..at + size])?);
            chunks += 1;
            packed += size;
            at += size;
            if tag == b"CEND" {
                break;
            }
        }
        let (mut own, mut shared, mut heap, mut repeats) = (0, 0, 0, 0);
        for b in ssb::blocks(&group)? {
            if !seen.insert((b.kind, b.track, b.rid)) {
                repeats += 1;
                continue;
            }
            match (b.kind, b.track) {
                (_, 0xFF) => shared += b.data.len(),
                (ssb::kind::AI_PATHS, _) => heap += b.data.len(),
                _ => own += b.data.len(),
            }
            if b.kind == ssb::kind::INSTANCES {
                on_page.entry(model::parse_instance(b.data)?.stream).or_default().0 += 1;
            } else if b.kind == ssb::kind::PATCHES {
                on_page.entry(patch::parse(b.data)?.stream).or_default().1 += 1;
            }
        }
        rows.push((p, owner(p), chunks, packed, group.len(), own, shared, heap, repeats));
    }
    println!("page owner  base chunks packed_KB  size_KB   own_KB shared_KB heap_KB repeats instances patches");
    for (p, owner, chunks, packed, size, own, shared, heap, repeats) in rows {
        let Some(o) = owner else { continue };
        if only.is_some_and(|l| usize::from(l) != o) {
            continue;
        }
        let l = &index.locations[o];
        let (inst, pat) = on_page.iter().filter(|((_, h), _)| usize::try_from(*h).ok() == Some(p)).fold((0, 0), |a, (_, n)| (a.0 + n.0, a.1 + n.1));
        let kb = |n: usize| n as f64 / 1024.0;
        println!(
            "{p:>4} {:<7} {:>4} {chunks:>6} {:>9.1} {:>8.1} {:>8.1} {:>9.1} {:>7.1} {repeats:>7} {inst:>9} {pat:>7}",
            l.name, if l.base_page as usize == p { "base" } else { "" }, kb(packed), kb(size), kb(own), kb(shared), kb(heap)
        );
    }
    let unpaged: Vec<String> = on_page.iter().filter(|((_, h), _)| *h < 0).map(|((l, h), n)| format!("location {l} page {h}: {} instances, {} patches", n.0, n.1)).collect();
    if !unpaged.is_empty() {
        println!("not on a page: {}", unpaged.join("; "));
    }
    Ok(())
}

/// `world-patches <ssb>`: overall and per-track bounds, and the mean normal.
pub fn patches(ssb_path: &Path) -> Result {
    let file = std::fs::read(ssb_path)?;
    let mut per_track: BTreeMap<u8, (usize, [f32; 3], [f32; 3])> = BTreeMap::new();
    let mut normal = [0.0f64; 3];
    let mut seen = std::collections::HashSet::new();
    // Distinct values of the unknown fields: header words, then tail halfwords.
    let mut fields: Vec<BTreeMap<i64, usize>> = vec![BTreeMap::new(); 10];
    let mut down = 0;
    let mut surfaces: BTreeMap<u32, (usize, BTreeMap<i16, usize>, f32)> = BTreeMap::new();
    for g in ssb::groups(&file)? {
        for b in ssb::blocks(&g)?.into_iter().filter(|b| b.kind == ssb::kind::PATCHES) {
            if !seen.insert((b.track, b.rid)) {
                continue;
            }
            let p = patch::parse(b.data)?;
            for (k, v) in p.header.iter().map(|&h| i64::from(h)).chain(p.tail.iter().map(|&t| i64::from(t))).enumerate() {
                *fields[k].entry(v).or_default() += 1;
            }
            let n = p.normal(0.5, 0.5);
            down += usize::from(n[2] < 0.0);
            let e = surfaces.entry(p.header[2] & 0xFFFF).or_insert((0, BTreeMap::new(), 0.0));
            e.0 += 1;
            *e.1.entry(p.texture).or_insert(0usize) += 1;
            e.2 += n[2] / (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            (0..3).for_each(|a| normal[a] += f64::from(n[a]));
            let e = per_track.entry(b.track).or_insert((0, [f32::MAX; 3], [f32::MIN; 3]));
            e.0 += 1;
            (0..3).for_each(|a| {
                e.1[a] = e.1[a].min(p.bounds_min[a]);
                e.2[a] = e.2[a].max(p.bounds_max[a]);
            });
        }
    }
    let total: usize = per_track.values().map(|t| t.0).sum();
    println!("{total} unique patches; mean normal {:?}; {down} face down", normal.map(|x| (x / total as f64 * 1000.0).round() / 1000.0));
    for (k, f) in fields.iter().enumerate() {
        let mut top: Vec<_> = f.iter().map(|(v, n)| (*n, *v)).collect();
        top.sort_unstable_by(|a, b| b.cmp(a));
        let name = if k < 4 { format!("header[{k}]") } else { format!("tail[{}]", k - 4) };
        println!("{name}: {} distinct; top (count, value) {:x?}", f.len(), &top[..top.len().min(if k == 2 || k == 3 { 20 } else { 6 })]);
    }
    for (s, (n, tex, nz)) in &surfaces {
        let mut top: Vec<_> = tex.iter().map(|(t, c)| (*c, *t)).collect();
        top.sort_unstable_by(|a, b| b.cmp(a));
        println!("header[2] low {s:>2}: {n:>5} patches, mean normal z {:.2}, top textures (count, id) {:?}", nz / *n as f32, &top[..top.len().min(5)]);
    }
    for (t, (n, lo, hi)) in &per_track {
        let km = |a: usize| (hi[a] - lo[a]) / 100_000.0;
        println!("track {t:>2}: {n:>5} patches  min {:>8.0} {:>8.0} {:>8.0}  size km {:.1} {:.1} {:.1}", lo[0], lo[1], lo[2], km(0), km(1), km(2));
    }
    Ok(())
}

/// `world-blocks <ssb> <kind>`: one line per block of a kind: group, track, rid, size.
pub fn blocks(ssb_path: &Path, kind: u8) -> Result {
    let file = std::fs::read(ssb_path)?;
    for (gi, g) in ssb::groups(&file)?.iter().enumerate() {
        for b in ssb::blocks(g)?.into_iter().filter(|b| b.kind == kind) {
            println!("{gi}	{}	{}	{}", b.track, b.rid, b.data.len());
        }
    }
    Ok(())
}

/// Maps patch `(u, v)` to lightmap-rectangle coordinates.
type Orientation = fn(f32, f32) -> (f32, f32);
/// A patch edge: start corner, end corner, and edge parameter → `(u, v)`.
type Edge = ([f32; 3], [f32; 3], fn(f32) -> (f32, f32));
/// Edge endpoints (rounded) → `(patch index, edge index, reversed)`.
type EdgeIndex = std::collections::HashMap<([i64; 3], [i64; 3]), Vec<(usize, usize, bool)>>;

/// `world-lightmap-fit <ssb> <track>`: for patches that share an edge, compares
/// the lightmap along the edge under each of the 8 ways to orient (u, v) in the
/// patch's lightmap rectangle. The right orientation makes shared edges agree.
pub fn lightmap_fit(ssb_path: &Path, track: u8) -> Result {
    let file = std::fs::read(ssb_path)?;
    let w = ssx3_formats::world::World::load(&file, |t| t == track)?;
    let lms: std::collections::HashMap<i16, texture::Texture> =
        w.lightmaps.iter().filter_map(|(&r, b)| Some((i16::try_from(r).ok()?, texture::decode(b).ok()?))).collect();
    let orient: [Orientation; 8] = [
        |u, v| (u, v), |u, v| (v, u), |u, v| (1.0 - u, v), |u, v| (u, 1.0 - v),
        |u, v| (1.0 - u, 1.0 - v), |u, v| (v, 1.0 - u), |u, v| (1.0 - v, u), |u, v| (1.0 - v, 1.0 - u),
    ];
    let sample = |p: &patch::Patch, o: usize, u: f32, v: f32| -> Option<f32> {
        let lm = lms.get(&p.lightmap)?;
        let (a, b) = orient[o](u, v);
        let [x, y, rw, rh] = p.lightmap_rect;
        let (px, py) = (((x + a * rw) * lm.width as f32) as usize, ((y + b * rh) * lm.height as f32) as usize);
        let (px, py) = (px.min(lm.width as usize - 1), py.min(lm.height as usize - 1));
        Some(f32::from(lm.rgba[(py * lm.width as usize + px) * 4]))
    };
    // Edges as (start, end, param) in corner order P00, P10, P01, P11.
    let edges = |p: &patch::Patch| -> [Edge; 4] {
        let c = p.corners;
        [(c[0], c[1], |t| (t, 0.0)), (c[1], c[3], |t| (1.0, t)), (c[2], c[3], |t| (t, 1.0)), (c[0], c[2], |t| (0.0, t))]
    };
    let key = |q: [f32; 3]| q.map(|x| (x / 2.0).round() as i64);
    let mut by_corner: EdgeIndex = Default::default();
    for (i, (_, p)) in w.patches.iter().enumerate() {
        for (e, (a, b, _)) in edges(p).iter().enumerate() {
            let (ka, kb) = (key(*a), key(*b));
            let (k, flipped) = if ka <= kb { ((ka, kb), false) } else { ((kb, ka), true) };
            by_corner.entry(k).or_default().push((i, e, flipped));
        }
    }
    let mut err = [0.0f64; 8];
    let mut pairs = 0;
    for list in by_corner.values().filter(|l| l.len() == 2) {
        let ((i, ei, fi), (j, ej, fj)) = (list[0], list[1]);
        let (pi, pj) = (&w.patches[i].1, &w.patches[j].1);
        if pi.lightmap < 0 || pj.lightmap < 0 {
            continue;
        }
        pairs += 1;
        for (o, e) in err.iter_mut().enumerate() {
            for k in 1..8 {
                let t = k as f32 / 8.0;
                let (ti, tj) = (if fi { 1.0 - t } else { t }, if fj { 1.0 - t } else { t });
                let (ui, vi) = edges(pi)[ei].2(ti);
                let (uj, vj) = edges(pj)[ej].2(tj);
                if let (Some(a), Some(b)) = (sample(pi, o, ui, vi), sample(pj, o, uj, vj)) {
                    *e += f64::from((a - b).abs());
                }
            }
        }
    }
    println!("{pairs} shared edges");
    let names = ["(u,v)", "(v,u)", "(1-u,v)", "(u,1-v)", "(1-u,1-v)", "(v,1-u)", "(1-v,u)", "(1-v,1-u)"];
    for (o, e) in err.iter().enumerate() {
        println!("{:<10} mean edge difference {:.1}", names[o], e / (pairs as f64 * 7.0));
    }
    Ok(())
}

/// `world-seams <ssb> [location]`: the patch edges two patches share, by
/// what changes across them: the texture, or with the same texture its
/// mapping (the corner UVs apart by more than a whole number of repeats).
pub fn seams(ssb_path: &Path, location: Option<u8>) -> Result {
    let file = std::fs::read(ssb_path)?;
    let w = ssx3_formats::world::World::load(&file, |t| location.is_none_or(|l| l == t))?;
    // Edges as corner index pairs, in corner order P00, P10, P01, P11.
    const EDGES: [(usize, usize); 4] = [(0, 1), (1, 3), (2, 3), (0, 2)];
    let key = |q: [f32; 3]| q.map(|x| (x / 2.0).round() as i64);
    let mut by_corner: EdgeIndex = Default::default();
    for (i, (_, p)) in w.patches.iter().enumerate() {
        for (e, &(a, b)) in EDGES.iter().enumerate() {
            let (ka, kb) = (key(p.corners[a].into()), key(p.corners[b].into()));
            let (k, flipped) = if ka <= kb { ((ka, kb), false) } else { ((kb, ka), true) };
            by_corner.entry(k).or_default().push((i, e, flipped));
        }
    }
    // Two UVs the same up to whole repeats.
    let wraps = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(x, y)| ((x - y) - (x - y).round()).abs() < 0.02);
    let (mut same, mut jump, mut differ, mut differ_aligned, mut scale_jump) = (0, 0, 0, 0, 0);
    let mut kinds: std::collections::HashMap<(i16, i16), usize> = Default::default();
    for list in by_corner.values().filter(|l| l.len() == 2) {
        let ((i, ei, fi), (j, ej, fj)) = (list[0], list[1]);
        let (pi, pj) = (&w.patches[i].1, &w.patches[j].1);
        if pi.texture < 0 || pj.texture < 0 {
            continue;
        }
        // Each patch's UVs at the edge's two world ends, in the same order.
        let ends = |p: &ssx3_formats::world::patch::Patch, e: usize, f: bool| {
            let (a, b) = EDGES[e];
            if f { (p.uvs[b], p.uvs[a]) } else { (p.uvs[a], p.uvs[b]) }
        };
        let ((a0, a1), (b0, b1)) = (ends(pi, ei, fi), ends(pj, ej, fj));
        let len = |u: [f32; 2], v: [f32; 2]| ((u[0] - v[0]).powi(2) + (u[1] - v[1]).powi(2)).sqrt();
        let aligned = wraps(a0, b0) && wraps(a1, b1);
        if pi.texture == pj.texture {
            if aligned {
                same += 1;
            } else {
                jump += 1;
                let (la, lb) = (len(a0, a1), len(b0, b1));
                if (la - lb).abs() > 0.05 * la.max(lb) {
                    scale_jump += 1;
                }
            }
        } else {
            differ += 1;
            differ_aligned += usize::from(aligned);
            *kinds.entry((pi.texture.min(pj.texture), pi.texture.max(pj.texture))).or_default() += 1;
        }
    }
    let total = same + jump + differ;
    let pc = |n: usize| 100.0 * n as f64 / total.max(1) as f64;
    println!("{total} shared edges between textured patches");
    println!("  same texture, mapping continuous: {same} ({:.1}%)", pc(same));
    println!("  same texture, mapping jumps:      {jump} ({:.1}%), {scale_jump} of them in scale", pc(jump));
    println!("  texture changes:                  {differ} ({:.1}%), {differ_aligned} with the mapping continuous", pc(differ));
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by(|a, b| b.1.cmp(&a.1));
    let top: Vec<String> = kinds.iter().take(12).map(|((a, b), n)| format!("{a}|{b} {n}")).collect();
    println!("  most common texture pairs: {}", top.join(", "));
    Ok(())
}

/// `world-paths <ssb>`: per location and block id, AI paths and race-line pieces.
pub fn paths(ssb_path: &Path, location: Option<u8>) -> Result {
    let file = std::fs::read(ssb_path)?;
    let mut seen = std::collections::HashSet::new();
    for g in ssb::groups(&file)? {
        for b in ssb::blocks(&g)?.into_iter().filter(|b| b.kind == ssb::kind::AI_PATHS) {
            if !seen.insert((b.track, b.rid)) || b.data.is_empty() {
                continue;
            }
            let p = aip::parse(b.data)?;
            let kinds: BTreeMap<u32, usize> = p.track.iter().fold(BTreeMap::new(), |mut m, t| {
                *m.entry(t.kind).or_default() += 1;
                m
            });
            let km = p.track.iter().map(|t| t.to_finish).fold(0.0, f32::max) / 100_000.0;
            println!("location {:>2} id {}: {:>3} AI paths, {:>2} race pieces {kinds:?}, race {km:.2} km", b.track, b.rid, p.ai.len(), p.track.len());
            if Some(b.track) == location {
                // The events on the AI paths, by type: count, then a few (value, start, end).
                let mut by_type: BTreeMap<u32, Vec<(u32, f32, f32)>> = BTreeMap::new();
                for path in &p.ai {
                    for &(t, v, s0, s1) in &path.events {
                        by_type.entry(t).or_default().push((v, s0, s1));
                    }
                }
                for (t, evs) in &by_type {
                    let sample: Vec<String> = evs.iter().take(6).map(|(v, a, b)| format!("{v:#x} {a:.0}..{b:.0}")).collect();
                    println!("  type {t:>3}: {:>4} events; {}", evs.len(), sample.join(", "));
                }
            }
        }
    }
    Ok(())
}
