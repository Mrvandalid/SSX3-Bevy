//! `rider-stances`: finds riding poses among the animation clips, whose names
//! are only hashes. On a board both feet stay level and a fixed distance apart,
//! and the line between them is the board's direction in model space.

use std::path::Path;

use glam::{Mat4, Quat, Vec3};
use ssx3_formats::rider::{afl, mpf};

use crate::Result;

/// One clip's feet, over its frames.
struct Stance {
    clip: usize,
    hash: u32,
    frames: u16,
    /// Worst height difference between the feet (cm).
    level: f32,
    /// Mean distance between the feet and its worst deviation (cm).
    width: f32,
    spread: f32,
    /// Mean height of the hips above the feet (cm).
    hips: f32,
    /// Mean horizontal direction from the right foot to the left.
    axis: Vec3,
    /// Farthest the hips' translation strays from its mean (cm).
    motion: f32,
}

pub fn stances(extracted: &Path, rider: &str) -> Result {
    let char_dir = extracted.join("DATA/CHAR");
    let top = mpf::parse(&std::fs::read(char_dir.join("MDLPS2.BIG").join(format!("{rider}_TopA.mpf")))?)?;
    let bones = top.into_iter().find(|m| m.file_id == 0 && !m.bones.is_empty()).ok_or("no skeleton in the top")?.bones;
    let foot = |side: &str| bones.iter().position(|b| b.name.to_ascii_lowercase().contains("foot") && b.name.to_ascii_lowercase().contains(side));
    let (Some(left), Some(right)) = (foot("left"), foot("right")) else {
        return Err(format!("no foot bones in {:?}", bones.iter().map(|b| &b.name).collect::<Vec<_>>()).into());
    };
    let data = std::fs::read(char_dir.join("ANM.BIG/data/char/basic.afl"))?;
    let bank = afl::parse(&data)?;
    // Per clip: worst foot height difference, mean and spread of the foot
    // distance, hips above the feet, the foot line's direction, and how much
    // the hips move.
    let mut rows = Vec::new();
    for (c, clip) in bank.clips.iter().enumerate() {
        let (mut dz, mut widths, mut hips, mut axis, mut hip_path) = (0f32, Vec::new(), Vec::new(), Vec3::ZERO, Vec::new());
        let mut frame = 0.0;
        while frame < f32::from(clip.frames.max(1)) {
            let Ok(v) = bank.sample(c, 0, frame) else { break };
            if v.len() < 3 + 3 * bones.len() {
                break;
            }
            let mut world: Vec<Mat4> = Vec::with_capacity(bones.len());
            for (i, b) in bones.iter().enumerate() {
                let [x, y, z, w] = afl::quaternion([v[3 + 3 * i], v[4 + 3 * i], v[5 + 3 * i]]);
                let t = if i == 0 { Vec3::new(v[0], v[1], v[2]) } else { Vec3::from(b.position) };
                let local = Mat4::from_rotation_translation(Quat::from_xyzw(x, y, z, w), t);
                let parent = b.parent.and_then(|(_, p)| world.get(p as usize).copied()).unwrap_or(Mat4::IDENTITY);
                world.push(parent * local);
            }
            let (l, r) = (world[left].w_axis.truncate(), world[right].w_axis.truncate());
            dz = dz.max((l.z - r.z).abs());
            widths.push((l - r).truncate().length());
            hips.push(world[0].w_axis.z - (l.z + r.z) / 2.0);
            axis += (l - r).with_z(0.0).normalize_or_zero();
            hip_path.push(Vec3::new(v[0], v[1], v[2]));
            frame += 2.0;
        }
        if widths.is_empty() {
            continue;
        }
        let n = widths.len() as f32;
        let mean = widths.iter().sum::<f32>() / n;
        let spread = widths.iter().map(|w| (w - mean).abs()).fold(0.0, f32::max);
        let hip = hips.iter().sum::<f32>() / n;
        let centre = hip_path.iter().copied().sum::<Vec3>() / n;
        let motion = hip_path.iter().map(|p| p.distance(centre)).fold(0.0, f32::max);
        rows.push(Stance { clip: c, hash: clip.hash, frames: clip.frames, level: dz, width: mean, spread, hips: hip, axis: (axis / n).normalize_or_zero(), motion });
    }
    // Histograms: worst height difference and spread of the foot distance, in 5 cm bins.
    let hist = |f: &dyn Fn(&Stance) -> f32| {
        let mut h = [0usize; 8];
        rows.iter().for_each(|r| h[((f(r) / 5.0) as usize).min(7)] += 1);
        h
    };
    println!("{} clips; feet level within 0-5, 5-10, … 35+ cm: {:?}", rows.len(), hist(&|r| r.level));
    println!("foot distance spread 0-5, 5-10, … cm: {:?}", hist(&|r| r.spread));
    let on_board: Vec<_> = rows.iter().filter(|r| r.level < 15.0 && r.spread < 15.0 && (30.0..80.0).contains(&r.width) && (50.0..95.0).contains(&r.hips)).collect();
    println!("{} clips keep the feet level and about a stance apart, with the hips 50-95 cm above them", on_board.len());
    let mut calm = on_board.clone();
    calm.sort_by(|a, b| a.motion.total_cmp(&b.motion));
    println!("calmest of those (least hip movement):");
    for r in calm.iter().take(20) {
        println!(
            "  clip {:>3} {:#010x}: {:>3} frames, feet {:.0}±{:.0} cm apart (level within {:.0}), hips {:.0} cm up, left foot towards {:.2?}, hips move {:.0} cm",
            r.clip,
            r.hash,
            r.frames,
            r.width,
            r.spread,
            r.level,
            r.hips,
            r.axis.to_array(),
            r.motion
        );
    }
    Ok(())
}

/// `rider-parts`: every part file of `rider`, its file id and the bone files
/// its vertices hang on; the bones of the parts that bring their own
/// (accessories: hair, backpacks) with their parents; and which model parts
/// the clips of `basic.afl` drive, with their curve counts.
pub fn parts(extracted: &Path, rider: &str) -> Result {
    let char_dir = extracted.join("DATA/CHAR");
    let mut names: Vec<_> = std::fs::read_dir(char_dir.join("MDLPS2.BIG"))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.to_ascii_lowercase().starts_with(&format!("{}_", rider.to_ascii_lowercase())) && !n.to_ascii_lowercase().contains("_nis"))
        .collect();
    names.sort();
    // The default outfit's part files and texture items (`BOLTPS2.DAT`), as
    // the viewer loads them.
    let bolt = ssx3_formats::rider::bolt::parse(&std::fs::read(char_dir.join("BOLTPS2.DAT"))?)?;
    if let Some(character) = bolt.character(rider) {
        let outfit: Vec<String> = bolt.default_outfit(character).iter().filter_map(|item| item.part_file().map(str::to_string)).collect();
        println!("default outfit: {}", outfit.join(", "));
        for item in bolt.default_outfit(character).iter().filter(|i| !i.texture_path.is_empty()) {
            println!("  texture item {} {:?} (category {}, parent {}): {}", item.id, item.name, item.category, item.parent, item.texture_path);
        }
    }
    for name in &names {
        let models = mpf::parse(&std::fs::read(char_dir.join("MDLPS2.BIG").join(name))?)?;
        for m in &models {
            let mut files: Vec<u8> = m.meshes.iter().flat_map(|x| &x.influences).flatten().map(|i| i.file_id).collect();
            files.sort();
            files.dedup();
            let mut bones: Vec<(u8, u8)> = m.meshes.iter().flat_map(|x| &x.influences).flatten().filter(|i| i.weight > 0.0).map(|i| (i.file_id, i.bone)).collect();
            bones.sort();
            bones.dedup();
            let z = m.meshes.iter().flat_map(|x| &x.positions).map(|p| p[2]);
            let (lo, hi) = z.fold((f32::MAX, f32::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));
            println!("{name} {:?}: file {}, {} bones, vertices on files {files:?}, z {lo:.0}..{hi:.0} cm, on bones {bones:?}", m.name, m.file_id, m.bones.len());
            if m.file_id != 0 {
                for (k, b) in m.bones.iter().enumerate() {
                    println!("    {k} {:?} parent {:?} flags {:#x} at {:?} rot {:?}", b.name, b.parent, b.flags, b.position, b.rotation);
                }
            }
        }
    }
    let data = std::fs::read(char_dir.join("ANM.BIG/data/char/basic.afl"))?;
    let bank = afl::parse(&data)?;
    // Each accessory bone's rotation in the still flap clips (476, 483, 490)
    // against its bind rotation: a check of the channel's layout.
    for name in &names {
        let Some(m) = mpf::parse(&std::fs::read(char_dir.join("MDLPS2.BIG").join(name))?)?.into_iter().next() else { continue };
        let Ok(file) = u8::try_from(m.file_id) else { continue };
        let Some(v) = [476, 483, 490].iter().find_map(|&c| bank.sample_part(c, file, 0.0)) else { continue };
        let mut at = 0;
        let mut angles = Vec::new();
        for b in &m.bones {
            at += 3 * usize::from(b.flags & 1);
            if b.flags & 2 != 0 {
                let [x, y, z, w] = afl::quaternion([v[at], v[at + 1], v[at + 2]]);
                let q = Quat::from_xyzw(x, y, z, w);
                let [bx, by, bz, bw] = b.rotation;
                angles.push(format!("{:.0}°", q.angle_between(Quat::from_xyzw(bx, by, bz, bw).normalize()).to_degrees()));
                at += 3;
            }
        }
        println!("{name}: part {file}, still clip against bind {}", angles.join(" "));
    }
    let mut by_part = std::collections::BTreeMap::<u8, (usize, Vec<usize>, Vec<usize>)>::new();
    for clip in 0..bank.clips.len() {
        for ch in 0..usize::from(bank.clips[clip].channels) {
            if let Some(part) = bank.channel_part(clip, ch) {
                let e = by_part.entry(part).or_default();
                e.0 += 1;
                if e.1.len() < 12 {
                    e.1.push(clip);
                }
                if let Ok(v) = bank.sample(clip, ch, 0.0)
                    && !e.2.contains(&v.len())
                {
                    e.2.push(v.len());
                }
            }
        }
    }
    for (part, (n, clips, curves)) in by_part {
        println!("part {part}: {n} clips (first {clips:?}), curves {curves:?}");
    }
    Ok(())
}
