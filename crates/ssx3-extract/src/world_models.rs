//! `world-models <ssb>`: a survey of model shapes and textures, to tell
//! visible props from helper geometry.

use std::path::Path;

use ssx3_formats::world::{World, names};

use crate::Result;

pub fn run(ssb_path: &Path) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |_| true)?;
    let mut uses = std::collections::HashMap::new();
    for (_, i) in &w.instances {
        *uses.entry(i.model).or_insert(0usize) += 1;
    }
    let (mut untextured, mut boxy) = (Vec::new(), Vec::new());
    for (id, m) in &w.models {
        let meshes: Vec<_> = m.objects.iter().flat_map(|o| &o.meshes).collect();
        let verts: usize = meshes.iter().map(|m| m.positions.len()).sum();
        let tex: Vec<i16> = meshes.iter().map(|x| m.materials.get(x.material).and_then(|k| w.materials.get(k)).copied().unwrap_or(-2)).collect();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in meshes.iter().flat_map(|m| &m.positions) {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        let size = (0..3).map(|a| (hi[a] - lo[a]) / 100.0).fold(0.0, f32::max);
        if tex.iter().all(|&t| t < 0) {
            untextured.push((*id, verts, size, uses.get(id).copied().unwrap_or(0)));
        }
        if verts > 0 && verts <= 24 && size > 5.0 {
            boxy.push((*id, verts, size, uses.get(id).copied().unwrap_or(0), tex));
        }
    }
    println!("{} models; {} with no texture on any mesh ({} instances)", w.models.len(), untextured.len(), untextured.iter().map(|u| u.3).sum::<usize>());
    println!("{} low-poly (≤24 vertices) models over 5 m ({} instances)", boxy.len(), boxy.iter().map(|b| b.3).sum::<usize>());
    boxy.sort_by(|a, b| b.2.total_cmp(&a.2));
    for b in boxy.iter().take(8) {
        println!("  model {:?}: {} vertices, {:.0} m, {} instances, textures {:?}", b.0, b.1, b.2, b.3, b.4);
    }
    // The models' flags (`+0x10`, `gfx_draw_model`): how many models and
    // instances have each, and the models with flag 8 (layer 7, added, no
    // Z writes) by name.
    let model_names = names::Names::parse(&std::fs::read(ssb_path.with_extension("psm"))?, &std::fs::read(ssb_path.with_extension("phm"))?).ok();
    let mut by_flags = std::collections::BTreeMap::<u32, (usize, usize)>::new();
    let mut no_z = Vec::new();
    for (id, m) in &w.models {
        let n = uses.get(id).copied().unwrap_or(0);
        let e = by_flags.entry(m.flags).or_default();
        e.0 += 1;
        e.1 += n;
        if m.flags & ssx3_formats::world::model::model_flag::NO_Z_WRITE != 0 {
            let name = model_names.as_ref().and_then(|ns| ns.lists[names::list::MODELS].iter().find(|(k, _)| k == id).map(|(_, s)| s.clone()));
            no_z.push((*id, name.unwrap_or_default(), n));
        }
    }
    println!("model flags (models, instances): {by_flags:?}");
    no_z.sort();
    for (id, name, n) in &no_z {
        println!("  flag 8: {id:?} {name} ({n} instances)");
    }
    // Instances with bit 16 set in the word at 0x90, against the rest.
    for (label, flagged) in [("flagged", true), ("unflagged", false)] {
        let picked: Vec<_> = w.instances.iter().filter(|(_, i)| (i.flags & 0x1_0000 != 0) == flagged).collect();
        let models: std::collections::HashSet<_> = picked.iter().map(|(_, i)| i.model).collect();
        let (mut verts, mut boxy) = (0usize, 0usize);
        for id in &models {
            let n: usize = w.models[id].objects.iter().flat_map(|o| &o.meshes).map(|m| m.positions.len()).sum();
            verts += n;
            boxy += usize::from(n <= 24);
        }
        let tex: std::collections::BTreeMap<i16, usize> = models.iter().flat_map(|id| {
            let m = &w.models[id];
            m.objects.iter().flat_map(|o| &o.meshes).map(|x| m.materials.get(x.material).and_then(|k| w.materials.get(k)).copied().unwrap_or(-2)).collect::<Vec<_>>()
        }).fold(Default::default(), |mut acc, t| { *acc.entry(t).or_default() += 1; acc });
        let mut top: Vec<_> = tex.into_iter().collect();
        top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        println!("{label}: {} instances of {} models, mean {} vertices, {} models with ≤24 vertices; top textures {:?}",
            picked.len(), models.len(), verts / models.len().max(1), boxy, &top[..top.len().min(5)]);
    }
    Ok(())
}

/// `world-near-race <ssb> <location>`: instances within 8 m of the location's
/// race line, with their model's size, vertex count and textures.
pub fn near_race(ssb_path: &Path, location: u8) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |t| t == location)?;
    let race: Vec<[f32; 3]> = w.paths.iter().filter(|(_, rid, _)| *rid == 0).flat_map(|(_, _, p)| &p.track).flat_map(|p| p.points.clone()).collect();
    let dist = |a: [f32; 3], b: [f32; 3]| ((0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>()).sqrt();
    let mut rows = Vec::new();
    for (k, (_, i)) in w.instances.iter().enumerate() {
        let pos = [i.matrix[3][0], i.matrix[3][1], i.matrix[3][2]];
        let near = race.iter().map(|&p| dist(p, pos)).fold(f32::MAX, f32::min);
        if near > 800.0 {
            continue;
        }
        let m = &w.models[&i.model];
        let meshes: Vec<_> = m.objects.iter().flat_map(|o| &o.meshes).collect();
        let verts: usize = meshes.iter().map(|x| x.positions.len()).sum();
        let tex: Vec<i16> = meshes.iter().map(|x| m.materials.get(x.material).and_then(|id| w.materials.get(id)).copied().unwrap_or(-2)).collect();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in meshes.iter().flat_map(|x| &x.positions) {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        let size = (0..3).map(|a| ((hi[a] - lo[a]) / 100.0).round()).collect::<Vec<_>>();
        rows.push((near, k, i.model, verts, size, tex, m.objects.len()));
    }
    rows.sort_by(|a, b| b.4.iter().copied().fold(0.0, f32::max).total_cmp(&a.4.iter().copied().fold(0.0, f32::max)));
    for (near, k, model, verts, size, tex, objs) in rows.iter().take(15) {
        println!("instance {k:>4} model {model:?}: {verts:>4} vertices, {objs} objects, size m {size:?}, {:.0} m from line, textures {tex:?}", near / 100.0);
    }
    Ok(())
}

/// `world-alpha <ssb>`: world textures whose alpha is all but zero, and how
/// many patches and models use them (they would vanish under alpha masking).
pub fn alpha(ssb_path: &Path) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |_| true)?;
    let mut faint = std::collections::BTreeSet::new();
    for (&id, block) in &w.textures {
        if let Ok(t) = ssx3_formats::world::texture::decode(block) {
            let max = t.rgba.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0);
            if max <= 8 {
                faint.insert(id as i16);
            }
        }
    }
    let patches = w.patches.iter().filter(|(_, p)| faint.contains(&p.texture)).count();
    let mesh_uses = w.models.values().flat_map(|m| m.objects.iter().flat_map(|o| &o.meshes).map(move |x| (m, x)))
        .filter(|(m, x)| m.materials.get(x.material).and_then(|id| w.materials.get(id)).is_some_and(|t| faint.contains(t))).count();
    println!("{} of {} textures have alpha ≤ 8 everywhere; used by {patches} patches and {mesh_uses} model meshes", faint.len(), w.textures.len());
    println!("  ids: {:?}", faint.iter().take(20).collect::<Vec<_>>());
    Ok(())
}

/// Collision blocks (kind 12): sizes, normals against the triangles, and how
/// the blocks relate to models and instances by id.
pub fn collision(ssb_path: &Path) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |_| true)?;
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (mut meshes, mut tris, mut verts, mut boxes) = (0usize, 0usize, 0usize, 0usize);
    let (mut agree, mut flipped, mut degenerate) = (0usize, 0usize, 0usize);
    let mut extent = 0f32;
    let mut per_block = std::collections::BTreeMap::<usize, usize>::new();
    let mut kinds = std::collections::BTreeMap::<u16, usize>::new();
    for c in w.collision.values() {
        *kinds.entry(c.kind).or_default() += 1;
        *per_block.entry(c.meshes.len()).or_default() += 1;
        for m in &c.meshes {
            meshes += 1;
            tris += m.triangles.len();
            verts += m.vertices.len();
            boxes += m.boxes.len();
            for v in &m.vertices {
                extent = extent.max(v.iter().fold(0f32, |a, x| a.max(x.abs())));
            }
            for (t, n) in m.triangles.iter().zip(&m.normals) {
                let [a, b, c] = t.map(|k| m.vertices[usize::from(k)]);
                let f = cross(sub(b, a), sub(c, a));
                let len = dot(f, f).sqrt();
                if len < 1e-3 {
                    degenerate += 1;
                } else if dot(f, *n) / len > 0.99 {
                    agree += 1;
                } else if dot(f, *n) / len < -0.99 {
                    flipped += 1;
                }
            }
        }
    }
    println!("{} blocks, {meshes} meshes, {tris} triangles, {verts} vertices, {boxes} boxes; largest |coordinate| {extent:.0} cm", w.collision.len());
    println!("blocks by type: {kinds:?}; meshes per block: {per_block:?}");
    println!("normal vs (b-a)x(c-a): {agree} agree, {flipped} opposite, {degenerate} degenerate, {} other", tris - agree - flipped - degenerate);
    let names = names::Names::parse(&std::fs::read(ssb_path.with_extension("psm"))?, &std::fs::read(ssb_path.with_extension("phm"))?)?;
    let owners = names::collision_instances(&names);
    let mut kinds = std::collections::BTreeMap::<&str, usize>::new();
    for (_, name) in &names.lists[names::list::COLLISION] {
        *kinds.entry(name.rsplit_once("_CollideModel_").map_or("(no suffix)", |(_, k)| k)).or_default() += 1;
    }
    println!("hull kinds by name: {kinds:?}; {} of {} blocks name an instance", owners.len(), w.collision.len());
    Ok(())
}

/// `world-splines <ssb> <location>`: spline names by pattern across the world,
/// then the location's splines with name, segment count, length and ends.
pub fn splines(ssb_path: &Path, location: u8) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |_| true)?;
    let names = names::Names::parse(&std::fs::read(ssb_path.with_extension("psm"))?, &std::fs::read(ssb_path.with_extension("phm"))?)?;
    let by_id = names.by_id(names::list::SPLINES);
    // Names with digits replaced, to group them.
    let mut patterns = std::collections::BTreeMap::<String, usize>::new();
    for (_, n) in &names.lists[names::list::SPLINES] {
        *patterns.entry(n.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect()).or_default() += 1;
    }
    let mut top: Vec<_> = patterns.into_iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("{} spline names, {} patterns; most common:", names.lists[names::list::SPLINES].len(), top.len());
    for (p, n) in top.iter().take(400) {
        println!("  {n:>5}  {p}");
    }
    // The flags and surfaces the scripts give, over the whole world.
    let flags: std::collections::HashMap<(u8, u32), _> = w.scripts.iter().flat_map(|(l, s)| s.splines.iter().enumerate().map(move |(k, f)| ((*l, k as u32), *f))).collect();
    let mut tally = std::collections::BTreeMap::<(u16, i16), usize>::new();
    for (t, rid, _) in &w.splines {
        let f = flags.get(&(*t, *rid)).copied().unwrap_or_default();
        *tally.entry((f.flags, f.surface)).or_default() += 1;
    }
    println!("flags and surface over every location's splines:");
    for ((f, s), n) in &tally {
        println!("  flags {f:#x} surface {s:>3}: {n}");
    }
    println!("location {location}:");
    for (t, rid, s) in w.splines.iter().filter(|(t, _, _)| *t == location) {
        let f = flags.get(&(*t, *rid)).copied().unwrap_or_default();
        let len: f32 = s.segments.iter().map(|g| g.length).sum();
        let (a, b) = (s.segments.first().map(|g| g.eval(0.0)), s.segments.last().map(|g| g.eval(1.0)));
        println!("  {rid:>5} {:<40} flags {:#x} surface {:>3} {:>3} segs {:>8.0} cm  {a:?} -> {b:?}", by_id.get(&(*t, *rid)).copied().unwrap_or("?"), f.flags, f.surface, s.segments.len(), len);
    }
    Ok(())
}

/// `world-near <ssb> <location> <x,y,z> <radius m>`: the location's instances
/// within `radius` of a game-space point (cm), largest first, with instance and
/// model names, size, flags and textures. Pipe it through `head` or `grep`.
pub fn near(ssb_path: &Path, location: u8, at: [f32; 3], radius: f32) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |t| t == location)?;
    let names = names::Names::parse(&std::fs::read(ssb_path.with_extension("psm"))?, &std::fs::read(ssb_path.with_extension("phm"))?)?;
    let (inst_names, model_names) = (names.by_id(names::list::INSTANCES), names.by_id(names::list::MODELS));
    let mut rows = Vec::new();
    for (_, i) in &w.instances {
        let pos = [i.matrix[3][0], i.matrix[3][1], i.matrix[3][2]];
        let d = ((0..3).map(|k| (pos[k] - at[k]).powi(2)).sum::<f32>()).sqrt();
        if d > radius * 100.0 {
            continue;
        }
        let Some(m) = w.models.get(&i.model) else { continue };
        let meshes: Vec<_> = m.objects.iter().flat_map(|o| &o.meshes).collect();
        let verts: usize = meshes.iter().map(|x| x.positions.len()).sum();
        let tex: Vec<i16> = meshes.iter().map(|x| m.materials.get(x.material).and_then(|id| w.materials.get(id)).copied().unwrap_or(-2)).collect();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in meshes.iter().flat_map(|x| &x.positions) {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        let size: Vec<f32> = (0..3).map(|a| ((hi[a] - lo[a]) / 100.0).round()).collect();
        let big = size.iter().copied().fold(0.0, f32::max);
        rows.push((big, d, i, verts, size, tex));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, d, i, verts, size, tex) in &rows {
        println!(
            "{:>4.0} m  {:<44} model {:<40} {verts:>5} verts, size m {size:?}, flags {:#x}, textures {tex:?}, at {:?}",
            d / 100.0,
            inst_names.get(&i.id).copied().unwrap_or("?"),
            model_names.get(&i.model).copied().unwrap_or("?"),
            i.flags,
            [i.matrix[3][0], i.matrix[3][1], i.matrix[3][2]].map(|x| (x / 100.0).round())
        );
    }
    Ok(())
}

/// `world-helpers <ssb> <texture>`: name patterns of the instances whose model
/// uses `texture`, then those with only it that their entries draw (flag 1),
/// with their streaming bytes and event scripts.
pub fn helpers(ssb_path: &Path, texture: i16) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |_| true)?;
    let names = names::Names::parse(&std::fs::read(ssb_path.with_extension("psm"))?, &std::fs::read(ssb_path.with_extension("phm"))?)?;
    let inst_names = names.by_id(names::list::INSTANCES);
    let pattern = |n: &str| -> String {
        let n = n.to_ascii_lowercase();
        let n = n.strip_prefix("mdl_").unwrap_or(&n);
        // Drop the course code and digits.
        let n = n.split_once('_').filter(|(c, _)| c.len() <= 5 && c.chars().any(|ch| ch.is_ascii_digit())).map_or(n, |(_, r)| r);
        n.chars().filter(|c| !c.is_ascii_digit()).collect::<String>().trim_matches('_').to_string()
    };
    let (mut with, mut only) = (std::collections::BTreeMap::<String, usize>::new(), 0usize);
    for (_, i) in &w.instances {
        let Some(m) = w.models.get(&i.model) else { continue };
        let tex: Vec<i16> = m.objects.iter().flat_map(|o| &o.meshes).map(|x| m.materials.get(x.material).and_then(|id| w.materials.get(id)).copied().unwrap_or(-2)).collect();
        if tex.contains(&texture) {
            *with.entry(pattern(inst_names.get(&i.id).copied().unwrap_or("?"))).or_default() += 1;
            only += usize::from(tex.iter().all(|&t| t == texture));
        }
    }
    let mut rows: Vec<_> = with.into_iter().collect();
    rows.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("{} instances use texture {texture} ({only} only it), {} name patterns:", rows.iter().map(|r| r.1).sum::<usize>(), rows.len());
    println!("{}", rows.iter().take(80).map(|(p, n)| format!("{p}:{n}")).collect::<Vec<_>>().join(", "));
    // The instances with only this texture whose entry gives draw flag 1:
    // the draw test (`0x229FB8`) shows them as any other, by their streaming
    // bytes (byte `+0x7D` a location, i16 `+0x7E` a page) and the scripts.
    let scripts: std::collections::HashMap<u8, _> = w.scripts.iter().map(|(l, s)| (*l, s)).collect();
    let mut shown = 0;
    for (l, i) in &w.instances {
        let Some(m) = w.models.get(&i.model) else { continue };
        let Some(s) = scripts.get(l) else { continue };
        let mut tex = m.objects.iter().flat_map(|o| &o.meshes).filter(|x| !x.indices.is_empty()).map(|x| m.materials.get(x.material).and_then(|id| w.materials.get(id)).copied().unwrap_or(-2)).peekable();
        let only_it = tex.peek().is_some() && tex.all(|t| t == texture);
        if !only_it || s.instance_flags.get(i.id.1 as usize).is_none_or(|f| f & 1 == 0) {
            continue;
        }
        shown += 1;
        let events = s.instance_events.get(i.id.1 as usize).copied().flatten().and_then(|e| s.events.get(e as usize));
        println!("  {:?} {} at ({:.0}, {:.0}, {:.0}) entry flags {:#x}, location {} page {}, event scripts {:?}", i.id, inst_names.get(&i.id).copied().unwrap_or("?"), i.matrix[3][0], i.matrix[3][1], i.matrix[3][2], s.instance_flags[i.id.1 as usize], i.stream.0, i.stream.1, events);
    }
    println!("{shown} instances with only texture {texture} have draw flag 1");
    let own = w.instances.iter().filter(|(l, i)| i.stream.0 == *l).count();
    println!("{own} of {} instances name their own location in byte +0x7D", w.instances.len());
    Ok(())
}

/// `world-model <ssb> <name>`: the models whose name contains `name`: each
/// object's parent, matrix, meshes (vertices, indices, texture, bounds) and the
/// texture's alpha histogram (eight bins of 32, percent of pixels).
pub fn model(ssb_path: &Path, pattern: &str) -> Result {
    let w = World::load(&std::fs::read(ssb_path)?, |_| true)?;
    let names = names::Names::parse(&std::fs::read(ssb_path.with_extension("psm"))?, &std::fs::read(ssb_path.with_extension("phm"))?)?;
    let pattern = pattern.to_ascii_lowercase();
    let mut found: Vec<_> = names.lists[names::list::MODELS].iter().filter(|(_, n)| n.to_ascii_lowercase().contains(&pattern)).collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    for (id, name) in found.iter().take(4) {
        let Some(m) = w.models.get(id) else {
            println!("{name} {id:?}: not parsed ({:?})", w.model_errors.iter().find(|e| e.0 == *id).map(|e| &e.1));
            continue;
        };
        println!("{name} {id:?}: {} objects, {} materials", m.objects.len(), m.materials.len());
        for (k, o) in m.objects.iter().enumerate() {
            let mat = o.matrix.map(|m| (m[3][0].round(), m[3][1].round(), m[3][2].round(), (m[0][0] * 100.0).round() / 100.0));
            println!("  object {k}: parent {:?}, matrix translation+m00 {mat:?}", o.parent);
            for mesh in &o.meshes {
                let tex = m.materials.get(mesh.material).and_then(|id| w.materials.get(id)).copied().unwrap_or(-2);
                // Alpha histogram in eight bins, percent of pixels.
                let hist = w.textures.get(&(tex as u32)).and_then(|b| ssx3_formats::world::texture::decode(b).ok()).map(|t| {
                    let mut h = [0usize; 8];
                    for p in t.rgba.chunks_exact(4) {
                        h[usize::from(p[3] / 32)] += 1;
                    }
                    let n = (t.rgba.len() / 4).max(1) as f32;
                    h.map(|c| (c as f32 / n * 100.0).round() as u32)
                });
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for p in &mesh.positions {
                    for a in 0..3 {
                        lo[a] = lo[a].min(p[a]);
                        hi[a] = hi[a].max(p[a]);
                    }
                }
                let (mut uv_lo, mut uv_hi) = ([f32::MAX; 2], [f32::MIN; 2]);
                for uv in &mesh.uvs {
                    for a in 0..2 {
                        uv_lo[a] = uv_lo[a].min(uv[a]);
                        uv_hi[a] = uv_hi[a].max(uv[a]);
                    }
                }
                println!(
                    "    mesh: {} verts, {} indices, texture {tex} (alpha histogram % {:?}), bounds {:?}..{:?}, uv {:?}..{:?}, mesh flags {:#x}",
                    mesh.positions.len(),
                    mesh.indices.len(),
                    hist,
                    lo.map(|x| x.round()),
                    hi.map(|x| x.round()),
                    uv_lo.map(|x| (x * 100.0).round() / 100.0),
                    uv_hi.map(|x| (x * 100.0).round() / 100.0),
                    mesh.flags
                );
            }
        }
    }
    Ok(())
}

/// `world-materials <ssb> <texture,...>`: the distinct material blocks (kind 0,
/// 20 bytes) naming each texture, as hex, with how many there are.
pub fn materials(ssb_path: &Path, textures: &[i16]) -> Result {
    use ssx3_formats::world::ssb;
    let data = std::fs::read(ssb_path)?;
    let mut seen = std::collections::BTreeMap::<(i16, Vec<u8>), usize>::new();
    let mut ids = std::collections::HashSet::new();
    for group in ssb::groups(&data)? {
        for b in ssb::blocks(&group)? {
            if b.kind != ssb::kind::MATERIALS || !ids.insert((b.track, b.rid)) || b.data.len() < 2 {
                continue;
            }
            let tex = i16::from_le_bytes([b.data[0], b.data[1]]);
            if textures.contains(&tex) {
                *seen.entry((tex, b.data.to_vec())).or_default() += 1;
            }
        }
    }
    for ((tex, bytes), n) in &seen {
        println!("texture {tex:>4} x{n:<4} {}", bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "));
    }
    Ok(())
}

/// `world-material-flags <ssb>`: material blocks grouped by the word at +14
/// (and whether a second texture is set), with how their textures' alpha
/// looks: opaque (≥95% of pixels above 240), binary (the rest at or below 32),
/// or partial.
pub fn material_flags(ssb_path: &Path) -> Result {
    use ssx3_formats::world::{ssb, texture};
    let data = std::fs::read(ssb_path)?;
    let w = World::load(&data, |_| false)?;
    let mut class = std::collections::HashMap::<i16, &str>::new();
    let mut rows = std::collections::BTreeMap::<(u16, bool, u16), [usize; 4]>::new();
    let mut ids = std::collections::HashSet::new();
    for group in ssb::groups(&data)? {
        for b in ssb::blocks(&group)? {
            if b.kind != ssb::kind::MATERIALS || !ids.insert((b.track, b.rid)) || b.data.len() < 16 {
                continue;
            }
            let word = |o: usize| u16::from_le_bytes([b.data[o], b.data[o + 1]]);
            let tex = word(0) as i16;
            let c = *class.entry(tex).or_insert_with(|| {
                let Some(t) = w.textures.get(&(tex as u32)).and_then(|b| texture::decode(b).ok()) else { return "none" };
                let n = (t.rgba.len() / 4).max(1) as f32;
                let high = t.rgba.chunks_exact(4).filter(|p| p[3] > 240).count() as f32 / n;
                let low = t.rgba.chunks_exact(4).filter(|p| p[3] <= 32).count() as f32 / n;
                if high >= 0.95 {
                    "opaque"
                } else if high + low >= 0.95 {
                    "binary"
                } else {
                    "partial"
                }
            });
            let e = rows.entry((word(14), word(2) != 0xFFFF, word(12))).or_default();
            e[["opaque", "binary", "partial", "none"].iter().position(|&x| x == c).unwrap_or(3)] += 1;
        }
    }
    println!("flags@14 second-texture word@12: materials by texture alpha [opaque, binary, partial, none]");
    for ((f, second, w12), n) in &rows {
        println!("  {f:#06x} {second:<5} {w12:#06x}: {n:?}");
    }
    Ok(())
}

/// `world-env <ssb>`: the meshes whose material asks for an environment map
/// (flags 0x20, 0x40) or whose record asks for the second pass, with what
/// decides whether and how the game draws it (`docs/code/render.md`,
/// *Models: the environment pass*): the model's flags (`+0x10`; 2 the
/// normals' matrix, draw flag 0x100), the mesh record's flags (2 and 4 have
/// the model link add the second `MSCAL`), the batches whose geometry
/// address has bit 31 (their groups carry the second pass's packet, whose
/// VIF codes are counted by kind), and the material's second texture.
pub fn env_maps(ssb_path: &Path) -> Result {
    use ssx3_formats::world::ssb;
    let data = std::fs::read(ssb_path)?;
    let names = names::Names::parse(&std::fs::read(ssb_path.with_extension("psm"))?, &std::fs::read(ssb_path.with_extension("phm"))?)?;
    let w = World::load(&data, |_| true)?;
    let mut uses = std::collections::HashMap::<(u8, u32), usize>::new();
    for (_, i) in &w.instances {
        *uses.entry(i.model).or_default() += 1;
    }
    let mut materials = std::collections::HashMap::<(u8, u32), (u16, i16)>::new();
    let mut models = Vec::new();
    let mut instances = Vec::new();
    for group in ssb::groups(&data)? {
        for b in ssb::blocks(&group)? {
            match b.kind {
                ssb::kind::MATERIALS if b.data.len() >= 16 => {
                    let h = |o: usize| u16::from_le_bytes([b.data[o], b.data[o + 1]]);
                    materials.insert((b.track, b.rid), (h(14), h(2) as i16));
                }
                ssb::kind::MODELS => models.push(((b.track, b.rid), b.data.to_vec())),
                ssb::kind::INSTANCES if b.data.len() >= 0xA0 => instances.push(b.data.to_vec()),
                _ => {}
            }
        }
    }
    let u32_at = |d: &[u8], o: usize| d.get(o..o + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    // A packet's VIF codes, the UNPACKs' data skipped.
    let codes = |p: &[u8]| -> String {
        let mut out = Vec::new();
        let mut at = 0;
        while at + 4 <= p.len() {
            let c = u32_at(p, at);
            at += 4;
            let cmd = (c >> 24) & 0x7F;
            let num = (c >> 16) & 0xFF;
            match cmd {
                0x60..=0x7F => {
                    let n = if num == 0 { 256 } else { num } as usize;
                    let (vn, vl) = (((cmd >> 2) & 3) as usize + 1, (cmd & 3) as usize);
                    let bytes = if vl == 3 { 2 * n } else { vn * [4, 2, 1][vl] * n };
                    out.push(format!("UNPACK{cmd:02x}@{:#x}", c & 0xFFFF));
                    at += bytes.div_ceil(4) * 4;
                }
                0x20 => {
                    out.push("STMASK".into());
                    at += 4;
                }
                0x30 | 0x31 => {
                    out.push(format!("ST{cmd:02x}"));
                    at += 16;
                }
                0x01..=0x05 | 0x14 | 0x15 | 0x17 => out.push(format!("{cmd:02x}:{}", c & 0xFFFF)),
                0x00 => {}
                _ => {
                    out.push(format!("?{c:08x}"));
                    break;
                }
            }
        }
        out.join(" ")
    };
    let mut rows = std::collections::BTreeMap::<(u32, u16, u16, bool, i16), (usize, usize, usize, usize)>::new();
    let mut env_models = std::collections::HashMap::new();
    models.sort_by_key(|m| m.0);
    for (id, d) in &models {
        let (objects, objects_at, flags, base) = (u32_at(d, 4) as usize, u32_at(d, 8) as usize, u32_at(d, 0x10), u32_at(d, 0x24) as usize);
        let mats: Vec<(u8, u32)> = (0..u32_at(d, 0x28) as usize).map(|k| u32_at(d, 0x2C + 4 * k)).map(|v| ((v & 0xFF) as u8, v >> 8)).collect();
        let mut listed = false;
        for o in 0..objects.min(4096) {
            let meshes_at = u32_at(d, objects_at + 16 * o + 4) as usize;
            if meshes_at == 0 {
                continue;
            }
            let (count, array) = (u32_at(d, meshes_at + 28) as usize, u32_at(d, meshes_at + 32) as usize);
            for m in 0..count.min(4096) {
                let rec = u32_at(d, array + 4 * m) as usize;
                let (mat, mflags, chain) = (u32_at(d, rec) & 0xFFFF, (u32_at(d, rec) >> 16) as u16, u32_at(d, rec + 4) & 0xFF_FFFF);
                let Some(&(mf, second)) = mats.get(mat as usize).and_then(|k| materials.get(k)) else { continue };
                if mf & 0x60 == 0 && mflags & 6 == 0 {
                    continue;
                }
                env_models.insert(*id, base);
                // The chain's batches, and those whose geometry address has
                // bit 31: a group of geometry, normals, a spare qword and the
                // ret (the last batch), or of two batches and two spare qwords.
                let (mut at, mut batches, mut flagged) = (base + chain as usize, 0, 0);
                for _ in 0..4096 {
                    if (u32_at(d, at) >> 28) & 7 != 3 {
                        break;
                    }
                    if u32_at(d, at + 4) & 0x8000_0000 == 0 {
                        batches += 1;
                        at += 0x20;
                    } else if (u32_at(d, at + 0x30) >> 28) & 7 == 6 {
                        batches += 1;
                        flagged += 1;
                        break;
                    } else {
                        batches += 2;
                        flagged += 2;
                        at += 0x60;
                    }
                }
                let n = uses.get(id).copied().unwrap_or(0);
                let e = rows.entry((flags, mf, mflags, flagged == batches, second)).or_default();
                e.0 += 1;
                e.1 += n;
                e.2 += batches;
                e.3 += flagged;
                if !listed && n > 0 {
                    listed = true;
                    let name = names.lists[names::list::MODELS].iter().find(|(k, _)| k == id).map_or("?", |(_, s)| s.as_str());
                    println!("{name} {id:?}: model flags {flags:#x}, mesh flags {mflags:#x}, material {mf:#06x} second {second}, {flagged}/{batches} batches flagged, {n} instances");
                }
            }
        }
    }
    println!("(model flags, material flags, mesh flags, every batch flagged, second texture): meshes, instances of their models, batches, flagged");
    for (k, v) in &rows {
        println!("  {k:x?}: {v:?}");
    }
    // The second textures' alpha: the second context's alpha test (TEST_2,
    // GREATER 20 on a tested mesh) takes the map's As, T.a × C.a >> 7.
    let seconds: std::collections::BTreeSet<i16> = rows.keys().map(|k| k.4).filter(|&s| s >= 0).collect();
    for s in seconds {
        let Some(t) = w.textures.get(&(s as u32)).and_then(|b| ssx3_formats::world::texture::decode(b).ok()) else { continue };
        let a: Vec<u8> = t.rgba.chunks_exact(4).map(|p| p[3]).collect();
        let (lo, hi) = (a.iter().min().copied().unwrap_or(0), a.iter().max().copied().unwrap_or(0));
        println!("second texture {s}: alpha {lo:#x}..{hi:#x}, {} of {} at 20 or below", a.iter().filter(|&&x| x <= 20).count(), a.len());
    }
    // The instances' tails: what the model packet of each flagged group
    // (relative to the model's data base) holds.
    let model_data: std::collections::HashMap<_, _> = models.iter().map(|(id, d)| (*id, d)).collect();
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for d in &instances {
        let model = u32_at(d, 0x80);
        let model = ((model & 0xFF) as u8, model >> 8);
        let (Some(&base), Some(md)) = (env_models.get(&model), model_data.get(&model)) else { continue };
        let name = names.lists[names::list::MODELS].iter().find(|(k, _)| *k == model).map_or("?", |(_, s)| s.as_str());
        if name.contains("groomer") {
            // Where it stands, and the box `gfx_draw_model` centres the map on.
            let f = |o: usize| f32::from_bits(u32_at(d, o));
            println!("{name} {model:?}: at ({}, {}, {}), box +0x60 ({}, {}, {})..({}, {}, {})", f(0x40), f(0x44), f(0x48), f(0x60), f(0x64), f(0x68), f(0x6C), f(0x70), f(0x74));
        }
        let mut at = u32_at(d, 0x98) as usize;
        for _ in 0..4096 {
            match (u32_at(d, at) >> 28) & 7 {
                6 => {
                    at += 0x10;
                    continue;
                }
                3 => {}
                _ => break,
            }
            let packets: &[usize] = if u32_at(d, at + 4) & 0x8000_0000 == 0 {
                &[]
            } else if (u32_at(d, at + 0x30) >> 28) & 7 == 6 {
                &[0x20]
            } else {
                &[0x40, 0x50]
            };
            for &p in packets {
                let (lo, addr) = (u32_at(d, at + p), u32_at(d, at + p + 4));
                let start = base + (addr & 0x7FFF_FFFF) as usize;
                let bytes = md.get(start..start + 16 * (lo & 0xFFFF) as usize).unwrap_or(&[]);
                *kinds.entry(codes(bytes)).or_default() += 1;
            }
            at += match packets.len() {
                0 => 0x20,
                1 => 0x40,
                _ => 0x60,
            };
        }
    }
    // The box's centre against the model's own extent placed by the
    // instance's matrix: whether the map's centre can be taken from the model.
    let (mut worst, mut near, mut all) = (0.0f32, 0, 0);
    for (_, inst) in w.instances.iter().filter(|(_, i)| env_models.contains_key(&i.model)) {
        let Some(model) = w.models.get(&inst.model) else { continue };
        let (mut lo, mut hi) = (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN));
        for (k, o) in model.objects.iter().enumerate() {
            let mut to_model = glam::Mat4::IDENTITY;
            let mut at = Some(k);
            while let Some(i) = at {
                if let Some(m) = &model.objects[i].matrix {
                    to_model = glam::Mat4::from_cols_array_2d(m) * to_model;
                }
                at = model.objects[i].parent;
            }
            let to_world = glam::Mat4::from_cols_array_2d(&inst.matrix) * to_model;
            for p in o.meshes.iter().flat_map(|m| &m.positions) {
                let q = to_world.transform_point3(glam::Vec3::from(*p));
                lo = lo.min(q);
                hi = hi.max(q);
            }
        }
        let stored = (glam::Vec3::from(inst.bounds.0) + glam::Vec3::from(inst.bounds.1)) * 0.5;
        let apart = (stored - (lo + hi) * 0.5).length();
        if apart > worst {
            worst = apart;
            println!("  {:?} of {:?}: its box's centre {apart} cm from its placed extent's", inst.id, inst.model);
        }
        near += usize::from(apart < 2.0);
        all += 1;
    }
    println!("the boxes' centres against the placed models' extents: {near} of {all} within 2 cm, at most {worst} cm apart");
    // The normals: V3-16 (with the mask) to positions + 2n.
    let normals: usize = kinds.iter().filter(|(k, _)| k.starts_with("STMASK UNPACK79@")).map(|(_, n)| n).sum();
    println!("the model packets in the tails' flagged groups: {} in all, {normals} the model's normals; by VIF codes:", kinds.values().sum::<usize>());
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|k| std::cmp::Reverse(k.1));
    for (k, n) in kinds.iter().take(12) {
        println!("  {n:6} {k}");
    }
    Ok(())
}
