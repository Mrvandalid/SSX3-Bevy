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
    println!("location {location}:");
    for (t, rid, s) in w.splines.iter().filter(|(t, _, _)| *t == location) {
        let len: f32 = s.segments.iter().map(|g| g.length).sum();
        let (a, b) = (s.segments.first().map(|g| g.eval(0.0)), s.segments.last().map(|g| g.eval(1.0)));
        println!("  {rid:>5} {:<40} {:>3} segs {:>8.0} cm  {a:?} -> {b:?}", by_id.get(&(*t, *rid)).copied().unwrap_or("?"), s.segments.len(), len);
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
/// uses `texture`, and of the rest, to tell helper geometry by texture.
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
    Ok(())
}
