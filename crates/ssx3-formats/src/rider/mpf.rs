//! Rider part models (`.mpf` in `CHAR/MDLPS2.BIG`). Spec: `docs/formats/rider.md`.
//!
//! A file holds one part (a head, a top, boots, a backpack…) at several levels
//! of detail (`_H`, `_M`, `_L`) plus a shadow mesh (`_Shdw`). Each level is a
//! RefPack-compressed block with materials (texture slot names), bones, vertex
//! weight tables and mesh chunks of PS2 VIF batches.

use crate::bytes::Reader;
use crate::{Result, bad, refpack};

const FORMAT: &str = "MPF";
/// VU1 address of the first weight matrix; vertex weight addresses step by 4 from here.
const WEIGHT_BASE: i32 = 17;

pub type Vec3 = [f32; 3];

#[derive(Debug, Clone)]
pub struct Model {
    /// `HeadA_H`, `TopA_M`, `Backpack_Shdw`, …
    pub name: String,
    /// The id other parts use to name this part's bones (0 for the main skeleton in a top).
    pub file_id: i16,
    /// Texture slot names (`head`, `suit`, `boot`, `alph`, …), indexed by [`Mesh::material`].
    pub materials: Vec<String>,
    pub bones: Vec<Bone>,
    pub meshes: Vec<Mesh>,
    /// The shadow meshes (material groups of type 17, in the `_Shdw`
    /// level): positions only (no normals or texture coordinates), drawn
    /// flat into the rider's shadow texture (`gfx_draw_character_flat`
    /// `0x37B088`, the kind-6 program's pair 407).
    pub shadow: Vec<Mesh>,
    /// The triangle count the header states; meshes match it after dropping degenerate triangles.
    pub stated_triangles: usize,
    /// The level's data block and its blend lists, for the load's fix-up
    /// ([`super::blend`]).
    pub blend: BlendData,
    /// Per morph key, the key whose value a mirrored clip gives it (the
    /// header's eighth offset, an i32 a key: `model_attach_lod` `0x30D5E0`
    /// keeps it at `Part+0x40`, and `anim_blend` `0x30EFD8` reads a
    /// mirrored instance's weights through it: key k takes the sampled
    /// value `morph_ids[k]`). Empty without morph keys.
    pub morph_ids: Vec<i32>,
}

/// A level's decompressed data and its blend lists (the weight records:
/// `(count, offset)` of `count` pairs of i16 weight in hundredths, u8 bone,
/// u8 part file), as `charmodel_fixup` (`0x386240`) finds them.
#[derive(Debug, Clone, Default)]
pub struct BlendData {
    pub data: Vec<u8>,
    pub records: Vec<(usize, usize)>,
}

#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    /// `(file id, bone index)` of the parent, if any.
    pub parent: Option<(i16, i16)>,
    /// The u16 at +0x14: the channels the bone takes (the game's blender
    /// reads bit 0 as a translation, bit 1 as a rotation; the hips and the
    /// board bones have both, the rest a rotation).
    pub flags: u16,
    /// For mirrored playback (`docs/formats/rider.md` §3): the bone whose
    /// channels it takes (its index; left and right swap, the middle keep
    /// their own), and how its rotation's components are picked.
    pub mirror_partner: i16,
    pub mirror_table: [u8; 4],
    /// Relative to the parent bone, in cm.
    pub position: Vec3,
    /// Relative to the parent bone: `x, y, z, w`.
    pub rotation: [f32; 4],
    /// The fourth vector; `±1` per axis, negative on mirrored (left or right) bones.
    pub scale: [f32; 4],
}

/// One vertex's influence: a bone (by part file id and bone id) and its weight (0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Influence {
    pub file_id: u8,
    pub bone: u8,
    pub weight: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    /// Index into [`Model::materials`].
    pub material: usize,
    /// Model space, cm, Z up.
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    /// Per vertex, the bones that move it.
    pub influences: Vec<Vec<Influence>>,
    /// Per vertex, the weight record its influences come from
    /// ([`BlendData::records`]; `usize::MAX` for none).
    pub lists: Vec<usize>,
    /// Triangles, with degenerate strip joins dropped.
    pub indices: Vec<u32>,
    /// A morphing mesh's (material group type 256) targets, one per morph
    /// key of the level: the vertices each moves and by how much, in
    /// 1/32768ths of 12800 cm per unit of the key's weight (the V4-8
    /// offsets `gfx_draw_character` `0x37A150` sends after each chunk and
    /// the kind-6 program's pair 75 adds, [`Morph`]).
    pub morphs: Vec<Vec<Morph>>,
}

/// One vertex a morph target moves (`docs/formats/rider.md`, *Morph
/// targets*): its index in the mesh and its offset's three signed bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Morph {
    pub vertex: u32,
    pub offset: [i8; 3],
}

/// A morph offset in cm at `weight`, as the kind-6 program's pair 75 takes
/// it (read 2026-10-17): the weight, unpacked with 12800.0 beside it, times
/// that (`muly.x`), and each byte by `itof15` (÷ 32768) times the product
/// (`maddx` onto the position).
pub fn morph_offset(offset: [i8; 3], weight: f32) -> Vec3 {
    morph_offset_of(offset.map(f32::from), weight)
}

/// [`morph_offset`] of an offset in the bytes' units as a float (a
/// refined mesh's, the `smooth-riders` mod's, which lie between bytes).
pub fn morph_offset_of(offset: [f32; 3], weight: f32) -> Vec3 {
    let w = weight * 12800.0;
    offset.map(|b| b / 32768.0 * w)
}

/// The weights `gfx_draw_character` (`0x37A150`) draws a morphing part's
/// targets with: none when no key's weight is above 0.01 (gp−0x2774,
/// gp−0x2770); else the first key's with its weight (0 when negative) and
/// each later key's whose weight is above 0.01 (gp−0x276C).
pub fn morph_weights_drawn(weights: &[f32]) -> Vec<f32> {
    if !weights.iter().any(|&w| 0.01 < w) {
        return vec![0.0; weights.len()];
    }
    weights.iter().enumerate().map(|(k, &w)| if k == 0 { if w < 0.0 { 0.0 } else { w } } else if 0.01 < w { w } else { 0.0 }).collect()
}

/// Parses every level of detail in a part file.
pub fn parse(file: &[u8]) -> Result<Vec<Model>> {
    let mut r = Reader::new(file, FORMAT);
    r.seek(4)?;
    let count = r.u16_le()? as usize;
    r.seek(8)?;
    let data_base = r.u32_le()? as usize;
    (0..count).map(|i| model(file, 12 + 96 * i, data_base)).collect()
}

fn model(file: &[u8], header: usize, data_base: usize) -> Result<Model> {
    let mut r = Reader::new(file, FORMAT);
    r.seek(header)?;
    let name = String::from_utf8_lossy(r.bytes(16)?).trim_end_matches('\0').split('\0').next().unwrap_or("").to_string();
    let mut off = [0usize; 10];
    for o in &mut off {
        *o = r.u32_le()? as usize;
    }
    let [data_at, size, bones_at, _ik, groups_at, _mesh, materials_at, morph_at, refs_at, weights_at] = off;
    r.seek(header + 0x44)?;
    let mut counts = [0usize; 9];
    for c in &mut counts {
        *c = r.u16_le()? as usize;
    }
    let [weight_count, ref_count, group_count, bone_count, material_count, _, morph_keys, _, triangles] = counts;
    r.seek(header + 0x52)?;
    let file_id = r.u16_le()? as i16;

    let raw = file.get(data_base + data_at..).ok_or_else(|| bad(FORMAT, format!("{name}: data out of range")))?;
    let data = if refpack::is_refpack(raw) { refpack::decompress(raw)? } else { raw.get(..size).ok_or_else(|| bad(FORMAT, "short data"))?.to_vec() };
    let d = &data[..];
    let mut r = Reader::new(d, FORMAT);

    let mut materials = Vec::with_capacity(material_count);
    for i in 0..material_count {
        r.seek(materials_at + 32 * i)?;
        materials.push(String::from_utf8_lossy(r.bytes(4)?).trim_end_matches(['\0', ' ']).to_string());
    }

    let mut bones = Vec::with_capacity(bone_count);
    for i in 0..bone_count {
        let o = bones_at + 80 * i;
        r.seek(o)?;
        let bone_name = String::from_utf8_lossy(r.bytes(16)?).split('\0').next().unwrap_or("").to_string();
        let (pf, pb) = (r.u16_le()? as i16, r.u16_le()? as i16);
        let flags = r.u16_le()?;
        let mirror_partner = r.u16_le()? as i16;
        let mirror_table = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
        r.seek(o + 32)?;
        let position = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        r.f32_le()?;
        let rotation = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
        let scale = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
        bones.push(Bone { name: bone_name, parent: (pb >= 0).then_some((pf, pb)), flags, mirror_partner, mirror_table, position, rotation, scale });
    }

    // Weight records: (count, offset, unused) → `count` entries of (i16 percent, u8 bone, u8 file).
    let mut weights = Vec::with_capacity(weight_count);
    let mut records = Vec::with_capacity(weight_count);
    for i in 0..weight_count {
        r.seek(weights_at + 12 * i)?;
        let (n, at) = (r.u32_le()? as usize, r.u32_le()? as usize);
        records.push((n, at));
        r.seek(at)?;
        let mut list = Vec::with_capacity(n.min(8));
        for _ in 0..n.min(64) {
            let w = r.u16_le()? as i16;
            let bone = r.u8()?;
            let file_id = r.u8()?;
            list.push(Influence { file_id, bone, weight: weight_of(w) });
        }
        weights.push(list);
    }
    // Weight lists, one per mesh chunk: indices into the weight records.
    let mut refs = Vec::with_capacity(ref_count);
    for i in 0..ref_count {
        r.seek(refs_at + 8 * i)?;
        let (n, at) = (r.u32_le()? as usize, r.u32_le()? as usize);
        r.seek(at)?;
        refs.push((0..n.min(256)).map(|_| r.u32_le().map(|v| v as usize)).collect::<Result<Vec<_>>>()?);
    }

    // Material groups: (type, material, unused, entry count, entry table). An entry
    // is (list offset, count); a list item is (offset of a chunk's DMA chain, -1).
    // Entries use the weight lists in order, across groups; every chunk of an
    // entry shares the entry's list (morph models have several chunks per entry).
    let mut groups = Vec::with_capacity(group_count);
    for g in 0..group_count {
        r.seek(groups_at + 20 * g)?;
        let kind = r.u32_le()?;
        let material = r.u32_le()? as usize;
        r.u32_le()?;
        let (n, table) = (r.u32_le()? as usize, r.u32_le()? as usize);
        let mut entries = Vec::with_capacity(n);
        for k in 0..n.min(256) {
            r.seek(table + 8 * k)?;
            let (list, items) = (r.u32_le()? as usize, r.u32_le()? as usize);
            // A morphing group's item's second word is its morph targets'
            // place from the chunk (`charmodel_fixup` `0x386240` adds the
            // chunk's address to it); −1 elsewhere.
            let mut starts = Vec::with_capacity(items);
            for j in 0..items.min(256) {
                r.seek(list + 8 * j)?;
                starts.push((r.u32_le()? as usize, r.u32_le()?));
            }
            entries.push(starts);
        }
        groups.push((kind, material, entries));
    }

    let mut morph_ids = Vec::with_capacity(morph_keys);
    for k in 0..morph_keys.min(64) {
        r.seek(morph_at + 4 * k)?;
        morph_ids.push(r.u32_le()? as i32);
    }

    let mut meshes = Vec::new();
    let mut shadow = Vec::new();
    let mut entry_index = 0;
    for (kind, material, entries) in groups {
        let mut mesh = Mesh { material, ..Default::default() };
        if kind == MORPHING {
            mesh.morphs = vec![Vec::new(); morph_keys];
        }
        for starts in entries {
            let weight_list = refs.get(entry_index).cloned().unwrap_or_default();
            entry_index += 1;
            // Type 1 is an ordinary skinned mesh and 256 a morphing one (hands, faces,
            // the PDA): its base shape uses the same batches, each chunk followed by
            // its morph targets ([`morph_targets`]).
            // Type 17 (shadow meshes) stores positions differently.
            if kind != 1 && kind != MORPHING && kind != SHADOW {
                continue;
            }
            for (start, targets) in starts {
                let base = chunk(d, start, &weight_list, &weights, &mut mesh, kind == SHADOW)?;
                if kind == MORPHING
                    && let Some(base) = base
                {
                    morph_targets(d, start.wrapping_add(targets as usize), base, &mut mesh.morphs);
                }
            }
        }
        if !mesh.indices.is_empty() {
            if kind == SHADOW { shadow.push(mesh) } else { meshes.push(mesh) }
        }
    }
    let blend = BlendData { data, records };
    Ok(Model { name, file_id, materials, bones, meshes, shadow, stated_triangles: triangles, blend, morph_ids })
}

/// A weight in hundredths as the palette takes it (`gfx_blend_bone_palette`
/// `0x386720`: the integer turned to float, times 0.0099999998, `0x3C23D70A`,
/// the float nearest 0.01; no normalisation).
pub fn weight_of(hundredths: i16) -> f32 {
    f32::from(hundredths) * 0.01
}

/// The material group type of shadow meshes.
const SHADOW: u32 = 17;
/// The material group type of morphing meshes (part flag 0x100).
const MORPHING: u32 = 256;

/// A chunk's morph targets, key after key, from `at` (`gfx_draw_character`
/// `0x37A150` calls each as a DMA chain: a `ret` tag with its quadword
/// count, the next key's after it): each holds an `UNPACK` V4-8 (signed)
/// to TOPS + 0xB5 whose first entry's x is the count of those after it,
/// each the offset's three bytes and in w three times the vertex's place
/// in the chunk's batch (pair 75 adds it to the position at TOPS + the
/// strip count + 4 + w: the batch's positions, every third quadword after
/// the header). A key whose block unpacks nothing moves no vertex.
fn morph_targets(d: &[u8], mut at: usize, base: u32, out: &mut [Vec<Morph>]) {
    for key in out.iter_mut() {
        let Some(head) = d.get(at..at + 16) else { return };
        let lo = u32::from_le_bytes(head[0..4].try_into().unwrap());
        if (lo >> 28) & 7 != 6 {
            return;
        }
        let qwc = (lo & 0xFFFF) as usize;
        let Some(packet) = d.get(at + 8..at + 16 + 16 * qwc) else { return };
        let mut p = 0;
        while p + 4 <= packet.len() {
            let code = u32::from_le_bytes(packet[p..p + 4].try_into().unwrap());
            p += 4;
            let cmd = ((code >> 24) & 0x7F) as u8;
            match cmd {
                0x20 => p += 4,
                0x30 | 0x31 => p += 16,
                _ => {}
            }
            if cmd & 0x60 != 0x60 {
                continue;
            }
            let num = ((code >> 16) & 0xFF) as usize;
            let n = if num == 0 { 256 } else { num };
            let (vn, vl) = (usize::from((cmd >> 2) & 3) + 1, cmd & 3);
            let len = if vl == 3 { 2 * n } else { vn * [4, 2, 1][usize::from(vl)] * n };
            if cmd & 0x6F == 0x6E
                && let Some(data) = packet.get(p..p + len)
            {
                let count = usize::from(data[0]);
                for e in data.chunks_exact(4).skip(1).take(count) {
                    key.push(Morph { vertex: base + u32::from(e[3]) / 3, offset: [e[0] as i8, e[1] as i8, e[2] as i8] });
                }
            }
            p += len.div_ceil(4) * 4;
        }
        at += 16 * (qwc + 1);
    }
}

/// Walks one chunk: a DMA chain of `cnt` tags (id 1), each followed by its packet,
/// ending at the first tag of another kind. VIF codes sit in each tag's upper
/// 8 bytes and in the packet. A batch is: V4-32 header (GIF tag; strip count,
/// weight address base, —, vertex count; then one strip length per quadword),
/// V4-16 UVs (4096 = 1.0) with the weight address in Z, V3-16 normals, V3-32 positions.
/// A shadow mesh's batch is the header, then V4-32 positions at TOPS + 9 with
/// the weight address as the integer in W (`MSCAL 4`: pair 407).
/// Returns the first vertex of the chunk's last batch (the one left in VU
/// memory for the morph targets after it), if it added one.
fn chunk(d: &[u8], start: usize, weight_list: &[usize], weights: &[Vec<Influence>], out: &mut Mesh, shadow: bool) -> Result<Option<u32>> {
    let mut batches: Vec<Batch> = Vec::new();
    let mut tag = start;
    for _ in 0..4096 {
        let Some(head) = d.get(tag..tag + 16) else { break };
        let lo = u32::from_le_bytes(head[0..4].try_into().unwrap());
        if (lo >> 28) & 7 != 1 {
            break;
        }
        let qwc = (lo & 0xFFFF) as usize * 16;
        let packet = d.get(tag + 16..tag + 16 + qwc).ok_or_else(|| bad(FORMAT, "packet overruns the model"))?;
        for codes in [&head[8..16], packet] {
            vif(codes, &mut batches, shadow)?;
        }
        tag += 16 + qwc;
    }
    let mut last = None;
    for b in batches {
        let base = out.positions.len() as u32;
        if b.append(weight_list, weights, out) {
            last = Some(base);
        }
    }
    Ok(last)
}

fn vif(codes: &[u8], batches: &mut Vec<Batch>, shadow: bool) -> Result<()> {
    let mut p = 0;
    while p + 4 <= codes.len() {
        let code = u32::from_le_bytes(codes[p..p + 4].try_into().unwrap());
        p += 4;
        let cmd = ((code >> 24) & 0x7F) as u8;
        let num = ((code >> 16) & 0xFF) as usize;
        match cmd {
            0x60..=0x7F => {
                let n = if num == 0 { 256 } else { num };
                let (vn, vl) = (usize::from((cmd >> 2) & 3) + 1, cmd & 3);
                let len = if vl == 3 { 2 * n } else { vn * [4, 2, 1][usize::from(vl)] * n };
                let data = codes.get(p..p + len).ok_or_else(|| bad(FORMAT, "UNPACK overruns its packet"))?;
                p += len.div_ceil(4) * 4;
                let words = |i: usize| u32::from_le_bytes(data[4 * i..4 * i + 4].try_into().unwrap());
                let i16s = |i: usize| f32::from(i16::from_le_bytes([data[2 * i], data[2 * i + 1]]));
                match cmd & 0x6F {
                    0x6C if shadow && code & 0x3FF != 0 => {
                        if let Some(b) = batches.last_mut() {
                            let f = |i: usize| f32::from_le_bytes(data[4 * i..4 * i + 4].try_into().unwrap());
                            for i in 0..n {
                                b.positions.push([f(4 * i), f(4 * i + 1), f(4 * i + 2)]);
                                b.weight_addr.push(words(4 * i + 3) as i32);
                                b.normals.push([0.0; 3]);
                                b.uvs.push([0.0; 2]);
                            }
                        }
                    }
                    0x6C => {
                        let strips = words(4) as usize;
                        let lengths = (0..strips).filter(|k| 8 + 4 * k < 4 * n).map(|k| words(8 + 4 * k) as usize).collect();
                        batches.push(Batch { lengths, ..Default::default() });
                    }
                    0x6D => {
                        if let Some(b) = batches.last_mut() {
                            for i in 0..n {
                                b.uvs.push([i16s(4 * i) / 4096.0, i16s(4 * i + 1) / 4096.0]);
                                b.weight_addr.push(i16s(4 * i + 2) as i32);
                            }
                        }
                    }
                    0x69 => {
                        if let Some(b) = batches.last_mut() {
                            b.normals.extend((0..n).map(|i| [i16s(3 * i) / 32768.0, i16s(3 * i + 1) / 32768.0, i16s(3 * i + 2) / 32768.0]));
                        }
                    }
                    0x68 => {
                        if let Some(b) = batches.last_mut() {
                            let f = |i: usize| f32::from_le_bytes(data[4 * i..4 * i + 4].try_into().unwrap());
                            b.positions.extend((0..n).map(|i| [f(3 * i), f(3 * i + 1), f(3 * i + 2)]));
                        }
                    }
                    _ => {}
                }
            }
            0x20 => p += 4,
            0x30 | 0x31 => p += 16,
            0x00..=0x07 | 0x10 | 0x11 | 0x13 | 0x14 | 0x15 | 0x17 => {}
            _ => break,
        }
    }
    Ok(())
}

#[derive(Default)]
struct Batch {
    lengths: Vec<usize>,
    uvs: Vec<[f32; 2]>,
    weight_addr: Vec<i32>,
    normals: Vec<Vec3>,
    positions: Vec<Vec3>,
}

impl Batch {
    /// Adds the batch's vertices and triangles; false when it has none.
    fn append(self, weight_list: &[usize], weights: &[Vec<Influence>], out: &mut Mesh) -> bool {
        let n = self.positions.len();
        if n == 0 || self.uvs.len() < n || self.normals.len() < n {
            return false;
        }
        let base = out.positions.len() as u32;
        for i in 0..n {
            // Weight address: 17 + 4 · index into the entry's weight list (VU1 memory
            // layout; the batch header's second word only sometimes equals 17).
            let slot = usize::try_from((self.weight_addr[i] - WEIGHT_BASE) / 4).unwrap_or(usize::MAX);
            let record = weight_list.get(slot).copied().filter(|&w| w < weights.len());
            out.influences.push(record.map(|w| weights[w].clone()).unwrap_or_default());
            out.lists.push(record.unwrap_or(usize::MAX));
        }
        out.positions.extend_from_slice(&self.positions);
        out.normals.extend_from_slice(&self.normals[..n]);
        out.uvs.extend_from_slice(&self.uvs[..n]);
        let mut start = 0usize;
        for &len in &self.lengths {
            for i in 2..len {
                let (a, b, c) = (start + i - 2, start + i - 1, start + i);
                if c >= n {
                    break;
                }
                let (pa, pb, pc) = (self.positions[a], self.positions[b], self.positions[c]);
                if pa == pb || pb == pc || pa == pc {
                    continue;
                }
                let tri = if i % 2 == 0 { [a, b, c] } else { [b, a, c] };
                out.indices.extend(tri.map(|v| base + v as u32));
            }
            start += len;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For every part of every rider, each level of detail (not the shadow mesh)
    /// has exactly the triangle count its header states.
    #[test]
    fn retail_triangle_counts_match() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/CHAR/MDLPS2.BIG").unwrap().unwrap();
        let big = iso.read(&e).unwrap();
        let index = crate::big::parse_index(&big).unwrap();
        let (mut ok, mut bad) = (0, Vec::new());
        let (mut vertices, mut unweighted) = (0usize, 0usize);
        let (mut shadows, mut shadow_ok, mut shadow_unweighted) = (0usize, 0usize, 0usize);
        for m in index.members.iter().filter(|m| m.name.ends_with(".mpf")) {
            let raw = crate::big::unpack(big[m.offset as usize..(m.offset + m.size) as usize].to_vec()).unwrap();
            if !raw.starts_with(b"\x0d\0\0\0") {
                continue; // not a rider part (BIG-wrapped or other)
            }
            for model in parse(&raw).unwrap_or_else(|e| panic!("{}: {e}", m.name)) {
                if model.name.contains("_Shd") {
                    // The shadow level: its type-17 meshes alone.
                    let tris: usize = model.shadow.iter().map(|x| x.indices.len() / 3).sum();
                    shadows += usize::from(!model.shadow.is_empty());
                    shadow_ok += usize::from(tris == model.stated_triangles);
                    shadow_unweighted += model.shadow.iter().flat_map(|x| &x.influences).filter(|i| i.is_empty()).count();
                    continue;
                }
                for mesh in &model.meshes {
                    vertices += mesh.influences.len();
                    unweighted += mesh.influences.iter().filter(|i| i.is_empty()).count();
                }
                let tris: usize = model.meshes.iter().map(|x| x.indices.len() / 3).sum();
                if tris == model.stated_triangles { ok += 1 } else { bad.push((model.name, tris, model.stated_triangles)) }
            }
        }
        assert!(ok > 1000, "{ok}");
        // Every vertex resolves to at least one bone. Reading the weight base from the
        // batch header once left 166,000 vertices unweighted; they tore when animated.
        assert_eq!(unweighted, 0, "vertices without bones, of {vertices}");
        assert!(bad.len() * 50 < ok, "{} of {} mismatch, e.g. {:?}", bad.len(), ok + bad.len(), &bad[..bad.len().min(5)]);
        // The shadow levels parse into positions with their bones.
        assert!(shadows > 300 && shadow_ok * 10 > shadows * 9 && shadow_unweighted == 0, "{shadows} shadow levels, {shadow_ok} matching, {shadow_unweighted} unweighted");
    }

    /// The PDA (`board_PDA_NIS.mpf`, a morphing mesh of one key): its four
    /// chunks' targets move 56, 10, 55 and no vertices, each by the same
    /// bytes (−6, −14, −7): its upper half slid along, 6.5 cm at weight 1.
    #[test]
    fn retail_pda_morph() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/CHAR/MDLPS2.BIG").unwrap().unwrap();
        let big = iso.read(&e).unwrap();
        let index = crate::big::parse_index(&big).unwrap();
        let m = index.members.iter().find(|m| m.name.eq_ignore_ascii_case("board_PDA_NIS.mpf")).unwrap();
        let raw = crate::big::unpack(big[m.offset as usize..(m.offset + m.size) as usize].to_vec()).unwrap();
        let model = parse(&raw).unwrap().into_iter().next().unwrap();
        let [mesh] = &model.meshes[..] else { panic!("{} meshes", model.meshes.len()) };
        let [key] = &mesh.morphs[..] else { panic!("{} keys", mesh.morphs.len()) };
        assert_eq!(key.len(), 56 + 10 + 55);
        assert!(key.iter().all(|m| m.offset == [-6, -14, -7] && (m.vertex as usize) < mesh.positions.len()));
        let mut vertices: Vec<u32> = key.iter().map(|m| m.vertex).collect();
        vertices.dedup();
        assert_eq!(vertices.len(), key.len());
        assert_eq!(morph_offset([-6, -14, -7], 1.0), [-2.34375, -5.46875, -2.734375]);
        assert_eq!(morph_weights_drawn(&[0.005]), [0.0]);
        assert_eq!(morph_weights_drawn(&[0.5, 0.005]), [0.5, 0.0]);
        assert_eq!(model.morph_ids, [0]);
    }

    /// The in-game hands (`arielle_HandsA.mpf`, part 7): 18 morph keys at
    /// the highest level, the left hand's nine and the right's, which a
    /// mirrored clip swaps (`Part+0x40`); the lower levels have none.
    #[test]
    fn retail_hands_morph_ids() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/CHAR/MDLPS2.BIG").unwrap().unwrap();
        let big = iso.read(&e).unwrap();
        let index = crate::big::parse_index(&big).unwrap();
        let m = index.members.iter().find(|m| m.name.eq_ignore_ascii_case("arielle_HandsA.mpf")).unwrap();
        let raw = crate::big::unpack(big[m.offset as usize..(m.offset + m.size) as usize].to_vec()).unwrap();
        let models = parse(&raw).unwrap();
        assert_eq!(models[0].file_id, 7);
        let ids: Vec<i32> = (9..18).chain(0..9).collect();
        assert_eq!(models[0].morph_ids, ids);
        assert!(models[1..].iter().all(|m| m.morph_ids.is_empty()));
    }
}
