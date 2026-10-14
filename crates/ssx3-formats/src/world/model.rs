//! World models, instances and materials (`.ssb` blocks of kind 2, 3 and 0).
//! Spec: `docs/formats/world.md` §8.
//!
//! An instance places a model with a 4×4 matrix. A model is a tree of objects;
//! an object has meshes, each a PS2 DMA chain of VIF packets whose UNPACK
//! commands carry triangle strips in batches. A mesh names a material, and a
//! material names a texture.

use crate::bytes::Reader;
use crate::{Result, bad};

use super::patch::Vec3;

const FORMAT: &str = "model";

/// A `(location, resource id)` reference, packed as u8 location + u24 id.
pub type ObjectId = (u8, u32);

fn object_id(v: u32) -> ObjectId {
    ((v & 0xFF) as u8, v >> 8)
}

#[derive(Debug, Clone)]
pub struct Model {
    /// Material references, indexed by [`Mesh::material`].
    pub materials: Vec<ObjectId>,
    pub objects: Vec<Object>,
    /// The length of its objects' animation (s; header `+0x14`), where an
    /// AnimObject's time ends (`docs/code/scripts.md`).
    pub anim_length: f32,
    /// Its flags (header `+0x10`, [`model_flag`]).
    pub flags: u32,
}

/// Bits of a model's flags (header `+0x10`, read by `gfx_draw_model`
/// `0x37DD78`; `docs/code/render.md`, *Models*).
pub mod model_flag {
    /// The environment map's coordinates come from the normals, turned to
    /// face the camera from the instance's box (draw flag 0x100, the kind-3
    /// program's routine 413): every model with environment-mapped
    /// materials on the disc has it.
    pub const ENV_FACING: u32 = 0x2;
    /// Drawn on layer 7 with Z writes off.
    pub const NO_Z_WRITE: u32 = 0x8;
}

#[derive(Debug, Clone)]
pub struct Object {
    /// Index of the parent object, if any.
    pub parent: Option<usize>,
    /// Row-major, translation in the last row (`p' = p · M`); `None` is identity.
    pub matrix: Option<[[f32; 4]; 4]>,
    pub meshes: Vec<Mesh>,
    /// Its mesh table's bounding box (min, max; object space, cm), which the
    /// rider's contact meets for a model's own collision (`ridertree_box`).
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// The mesh table's word after the box (`+0x18`): bit 0 has the rider's
    /// contact meet its collision two-sided (`instance_query` →
    /// `mesh_query`'s third argument, `0x32A4F0`).
    pub mesh_flags: u32,
    /// Its animation track (the object record's `+0x08`), played by an
    /// AnimObject.
    pub track: Option<Track>,
}

/// An object's animation track (`docs/code/scripts.md`, *Model object
/// animation*): the translation and rotation (degrees) when not animated,
/// and a spline per animated channel.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// tx, ty, tz, rx, ry, rz.
    pub rest: [f32; 6],
    /// Animated channels by index (bit k of the mask: tx, ty, tz, rx, ry, rz,
    /// …), each a list of cubic segments.
    pub channels: Vec<(u8, Vec<Segment>)>,
}

/// A cubic over absolute time: ((c3 t + c2) t + c1) t + c0 for start ≤ t < end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub c: [f32; 4],
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    /// Index into [`Model::materials`].
    pub material: usize,
    /// The record's second half-word: flag 8 makes the renderer treat the
    /// mesh as alpha-blended (adds material flag 0x04, `gfx_draw_model`);
    /// 2 and 4 ask for the second pass ([`Mesh::second_pass`]).
    pub flags: u16,
    /// Whether the kind-3 program draws the mesh a second time, the
    /// environment pass: the model links (`world_model_link_mscal`
    /// `0x3ABB98`, `world_instance_link_chain` `0x3AC058`) add a second
    /// `MSCAL` after each batch whose geometry address has bit 31, the model's
    /// own chains also after every batch of a mesh with record flags 2 or 4
    /// (`docs/code/render.md`, *Models: the environment pass*).
    pub second_pass: bool,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    /// Triangles from the strips, counter-clockwise.
    pub indices: Vec<u32>,
}

pub fn parse_model(data: &[u8]) -> Result<Model> {
    let mut r = Reader::new(data, FORMAT);
    r.seek(4)?;
    let object_count = r.u32_le()? as usize;
    let objects_at = r.u32_le()? as usize;
    r.seek(0x10)?;
    let flags = r.u32_le()?;
    let anim_length = r.f32_le()?;
    let scale = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
    let data_base = r.u32_le()? as usize;
    let material_count = r.u32_le()? as usize;
    if material_count > data.len() / 4 || object_count > data.len() / 16 {
        return Err(bad(FORMAT, format!("{object_count} objects, {material_count} materials cannot fit")));
    }
    let materials = (0..material_count).map(|_| r.u32_le().map(object_id)).collect::<Result<_>>()?;

    let mut objects = Vec::with_capacity(object_count);
    for k in 0..object_count {
        r.seek(objects_at + 16 * k)?;
        let parent = r.u32_le()? as i32;
        let meshes_at = r.u32_le()? as usize;
        let track_at = r.u32_le()? as usize;
        let matrix_at = r.u32_le()? as i32;
        let matrix = if matrix_at > 0 {
            let mut m = [[0.0; 4]; 4];
            r.seek(matrix_at as usize)?;
            for row in &mut m {
                *row = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
            }
            Some(m)
        } else {
            None
        };
        let meshes = if meshes_at == 0 { Vec::new() } else { meshes_of(data, meshes_at, data_base, scale)? };
        let (bounds, mesh_flags) = if meshes_at == 0 {
            (None, 0)
        } else {
            let mut r = Reader::new(data, FORMAT);
            r.seek(meshes_at)?;
            let mut v = [0.0; 6];
            for x in &mut v {
                *x = r.f32_le()?;
            }
            (Some(([v[0], v[1], v[2]], [v[3], v[4], v[5]])), r.u32_le()?)
        };
        let track = if track_at == 0 { None } else { Some(track(data, track_at)?) };
        objects.push(Object { parent: usize::try_from(parent).ok().filter(|&p| p < object_count), matrix, meshes, bounds, mesh_flags, track });
    }
    Ok(Model { materials, objects, anim_length, flags })
}

/// A track: six rest floats, a channel mask (`+0x18`), the channel count
/// (`+0x1C`) and the offset of a list of channel offsets (`+0x20`); a
/// channel is a segment count and the offset of 24-byte segments (c3, c2,
/// c1, c0, start, end).
fn track(data: &[u8], at: usize) -> Result<Track> {
    let mut r = Reader::new(data, FORMAT);
    r.seek(at)?;
    let mut rest = [0.0; 6];
    for v in &mut rest {
        *v = r.f32_le()?;
    }
    let mask = r.u32_le()?;
    r.u32_le()?;
    let list = r.u32_le()? as usize;
    let mut channels = Vec::new();
    for (j, bit) in (0..16u8).filter(|&b| mask >> b & 1 != 0).enumerate() {
        r.seek(list + 4 * j)?;
        let channel = r.u32_le()? as usize;
        r.seek(channel)?;
        let count = r.u32_le()? as usize;
        let segments_at = r.u32_le()? as usize;
        if count > data.len() / 24 {
            return Err(bad(FORMAT, format!("track at {at:#x}: {count} segments")));
        }
        r.seek(segments_at)?;
        let mut segments = Vec::with_capacity(count);
        for _ in 0..count {
            let c = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
            segments.push(Segment { c: [c[3], c[2], c[1], c[0]], start: r.f32_le()?, end: r.f32_le()? });
        }
        channels.push((bit, segments));
    }
    Ok(Track { rest, channels })
}

impl Track {
    /// Its six values at time `t` (`0x351000`): each animated channel from
    /// its segment holding `t` (else the nearest), the rest as stored.
    pub fn sample(&self, t: f32) -> [f32; 6] {
        let mut v = self.rest;
        for (bit, segments) in &self.channels {
            let Some(s) = segments.iter().find(|s| s.start <= t && t < s.end).or_else(|| if t < segments.first()?.start { segments.first() } else { segments.last() }) else { continue };
            let value = ((s.c[3] * t + s.c[2]) * t + s.c[1]) * t + s.c[0];
            if let Some(slot) = v.get_mut(usize::from(*bit)) {
                *slot = value;
            }
        }
        v
    }

    /// Its six values' rates of change at time `t` (`0x351128`): each
    /// animated channel's segment cubic differentiated, 3c₃t² + 2c₂t + c₁,
    /// summed as the game sums it; 0 for the channels it doesn't animate.
    pub fn rates(&self, t: f32) -> [f32; 6] {
        let mut v = [0.0; 6];
        for (bit, segments) in &self.channels {
            let Some(s) = segments.iter().find(|s| s.start <= t && t < s.end).or_else(|| if t < segments.first()?.start { segments.first() } else { segments.last() }) else { continue };
            let rate = s.c[3] * t * 3.0 * t + (s.c[2] + s.c[2]) * t + s.c[1];
            if let Some(slot) = v.get_mut(usize::from(*bit)) {
                *slot = rate;
            }
        }
        v
    }

    /// Where its animation starts (`0x350FD0`): the first channel's first
    /// segment's start.
    pub fn start(&self) -> f32 {
        self.channels.first().and_then(|(_, s)| s.first()).map_or(0.0, |s| s.start)
    }
}

/// An animated object's matrix from its six values (`0x3512C8`): rotations of
/// −rx, −ry, −rz (degrees), rows for `p' = p · M`, the translation last.
pub fn track_matrix(v: [f32; 6]) -> [[f32; 4]; 4] {
    let (sx, cx) = (-v[3].to_radians()).sin_cos();
    let (sy, cy) = (-v[4].to_radians()).sin_cos();
    let (sz, cz) = (-v[5].to_radians()).sin_cos();
    [
        [cy * cz, -cy * sz, sy, 0.0],
        [sx * sy * cz + cx * sz, cx * cz - sx * sy * sz, -sx * cy, 0.0],
        [sx * sz - cx * sy * cz, cx * sy * sz + sx * cz, cx * cy, 0.0],
        [v[0], v[1], v[2], 1.0],
    ]
}

/// The mesh table: a bounding box, a word, a count and an array offset; each
/// array entry points to an 8-byte header (i16 material, i16, u24 DMA chain offset).
fn meshes_of(data: &[u8], at: usize, data_base: usize, scale: Vec3) -> Result<Vec<Mesh>> {
    let mut r = Reader::new(data, FORMAT);
    r.seek(at + 28)?;
    let count = r.u32_le()? as usize;
    let array = r.u32_le()? as usize;
    if count > data.len() / 4 {
        return Err(bad(FORMAT, format!("{count} meshes cannot fit")));
    }
    let mut meshes = Vec::with_capacity(count);
    for m in 0..count {
        r.seek(array + 4 * m)?;
        let header = r.u32_le()? as usize;
        r.seek(header)?;
        let material = r.u16_le()? as usize;
        let flags = r.u16_le()?;
        let chain = r.u24_le()? as usize;
        let mut m = mesh(data, data_base + chain, data_base, scale, material)?;
        m.flags = flags;
        // The model's own chain (lit instances) also after every batch of
        // a mesh flagged 2 or 4 (`world_model_link_mscal`).
        m.second_pass |= flags & 6 != 0;
        meshes.push(m);
    }
    Ok(meshes)
}

/// Walks a DMA chain of `ref` tags (data at `data_base + addr`) until `ret`,
/// and assembles the strip batches from the UNPACK commands.
fn mesh(data: &[u8], chain: usize, data_base: usize, scale: Vec3, material: usize) -> Result<Mesh> {
    let mut out = Mesh { material, ..Default::default() };
    let mut batch = Batch::default();
    let mut tag = chain;
    for _ in 0..4096 {
        let mut r = Reader::new(data, FORMAT);
        r.seek(tag)?;
        let lo = r.u32_le()?;
        // Bit 31 is the DMA scratchpad flag, which the model links take for
        // a batch with a second pass; the address is still relative to the
        // data base.
        let word = r.u32_le()?;
        let addr = (word & 0x7FFF_FFFF) as usize;
        match (lo >> 28) & 7 {
            3 => {
                out.second_pass |= word & 0x8000_0000 != 0;
                let qwc = (lo & 0xFFFF) as usize * 16;
                let packet = data.get(data_base + addr..data_base + addr + qwc).ok_or_else(|| bad(FORMAT, "packet out of range"))?;
                // The tag's upper 8 bytes can hold VIF codes too.
                for codes in [&data[tag + 8..tag + 16], packet] {
                    vif(codes, &mut |cmd, num, bytes| batch.unpack(cmd, num, bytes, scale, &mut out))?;
                }
                tag += 16;
            }
            6 => {
                batch.flush(&mut out);
                return Ok(out);
            }
            id => return Err(bad(FORMAT, format!("unexpected DMA tag id {id} at {tag:#x}"))),
        }
    }
    Err(bad(FORMAT, "DMA chain does not end"))
}

/// One VU batch: header (strip and vertex counts), strip lengths, UVs, positions, normals.
#[derive(Default)]
struct Batch {
    strips: Vec<u8>,
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<[f32; 2]>,
    active: bool,
}

impl Batch {
    fn unpack(&mut self, cmd: u8, num: usize, bytes: &[u8], scale: Vec3, out: &mut Mesh) {
        let i16s = |n: usize| -> Vec<f32> { bytes.chunks_exact(2).take(n).map(|c| f32::from(i16::from_le_bytes([c[0], c[1]]))).collect() };
        match cmd & 0x6F {
            // V4-32: the batch header (a GIF tag, then strip count and vertex count).
            0x6C if num == 2 => {
                self.flush(out);
                self.active = true;
            }
            // V2-8: strip lengths.
            0x66 => self.strips.extend_from_slice(&bytes[..(2 * num).min(bytes.len())]),
            // V2-16: UVs, 4096 = 1.0.
            0x65 => self.uvs.extend(i16s(2 * num).chunks_exact(2).map(|c| [c[0] / 4096.0, c[1] / 4096.0])),
            // V3-16: positions first (scaled by the model's extent), then normals.
            0x69 => {
                let v: Vec<Vec3> = i16s(3 * num).chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
                if self.positions.is_empty() {
                    self.positions = v.iter().map(|c| std::array::from_fn(|k| c[k] / 32768.0 * scale[k])).collect();
                } else {
                    self.normals = v.iter().map(|c| c.map(|x| x / 32768.0)).collect();
                }
            }
            _ => {}
        }
    }

    /// Appends the finished batch's strips to the mesh as triangles.
    fn flush(&mut self, out: &mut Mesh) {
        if self.active && !self.positions.is_empty() {
            let base = out.positions.len() as u32;
            let n = self.positions.len();
            out.positions.append(&mut self.positions);
            self.normals.resize(n, [0.0, 0.0, 1.0]);
            out.normals.extend(self.normals.drain(..n));
            self.uvs.resize(n, [0.0, 0.0]);
            out.uvs.extend(self.uvs.drain(..n));
            let mut start = 0u32;
            for &len in &self.strips {
                let len = u32::from(len);
                for i in 0..len.saturating_sub(2) {
                    let (a, b, c) = (start + i, start + i + 1, start + i + 2);
                    if c as usize >= n {
                        break;
                    }
                    let tri = if i % 2 == 0 { [a, b, c] } else { [b, a, c] };
                    out.indices.extend(tri.map(|v| base + v));
                }
                start += len;
            }
        }
        *self = Batch::default();
    }
}

/// Calls `on_unpack(cmd, num, data)` for each UNPACK in a VIF code stream.
/// Stops quietly at unknown codes (packets are padded with 0xDEADBEEF).
fn vif(codes: &[u8], on_unpack: &mut impl FnMut(u8, usize, &[u8])) -> Result<()> {
    let mut p = 0;
    while p + 4 <= codes.len() {
        let code = u32::from_le_bytes(codes[p..p + 4].try_into().unwrap());
        p += 4;
        let cmd = ((code >> 24) & 0x7F) as u8;
        let num = ((code >> 16) & 0xFF) as usize;
        match cmd {
            0x60..=0x7F => {
                let num = if num == 0 { 256 } else { num };
                let (vn, vl) = (usize::from((cmd >> 2) & 3) + 1, cmd & 3);
                let bytes = if vl == 3 { 2 * num } else { vn * [4, 2, 1][usize::from(vl)] * num };
                let len = bytes.div_ceil(4) * 4;
                let data = codes.get(p..p + len).ok_or_else(|| bad(FORMAT, "UNPACK overruns its packet"))?;
                on_unpack(cmd, num, data);
                p += len;
            }
            0x20 => p += 4,        // STMASK + mask word
            0x30 | 0x31 => p += 16, // STROW / STCOL + 4 words
            0x00..=0x07 | 0x10 | 0x11 | 0x13 | 0x14 | 0x15 | 0x17 => {}
            _ => return Ok(()),
        }
    }
    Ok(())
}

/// A placed model.
#[derive(Debug, Clone)]
pub struct Instance {
    /// Its own id (the block's).
    pub id: ObjectId,
    /// Row-major, translation in the last row, with [`Instance::scale`]
    /// applied (the stored rows are a pure rotation).
    pub matrix: [[f32; 4]; 4],
    /// Its uniform scale (0x84), between the model and the stored matrix
    /// (`instance_query`, `0x334350`; the instance's box at 0x60 fits the
    /// scaled model). Half the instances have one, 0.6 to 1.5.
    pub scale: f32,
    /// The rows as stored (`+0x10`–`+0x4C`): a rotation and the place,
    /// without the scale (what `instance_query` multiplies by).
    pub rows: [[f32; 4]; 4],
    pub model: ObjectId,
    /// The word at 0x90: `0xFFFF` for 39,910 instances, `0x1FFFF` for 1,203.
    /// Bit 16 marks trees (the 1,203 use 90 models, textured with bark and pine).
    pub flags: u32,
    /// Its box in the world (min, max; cm, game axes; `+0x60`–`+0x74`): what
    /// it collides by (`instance_list_query` `0x333F20`: the world's queries
    /// test an instance with flag 0x20 by it before its parts) and what
    /// `gfx_draw_model` turns the environment map to face from.
    pub bounds: ([f32; 3], [f32; 3]),
    /// Its bounding sphere (`+0x50`: centre, radius; cm): what the draw
    /// test (`0x229FB8`) hands the occluders' test.
    pub sphere: [f32; 4],
    /// Its own vertex colours, RGBA 5551 ([`unpack_rgba5551`]), one list per
    /// mesh of its model in object and mesh order, from its tail
    /// ([`instance_colours`]). Drawn in place of lighting unless the
    /// instance is lit (`docs/code/render.md`, *Models*).
    pub colours: Vec<Vec<u16>>,
    /// The bytes after its id (`+0x7C`–`+0x7F`): byte `+0x7D` and i16
    /// `+0x7E`, what the draw test streams it by (`0x229FB8`).
    pub stream: (u8, i16),
}

pub fn parse_instance(data: &[u8]) -> Result<Instance> {
    let mut r = Reader::new(data, "instance");
    r.seek(0x10)?;
    let mut matrix = [[0.0; 4]; 4];
    for row in &mut matrix {
        *row = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
    }
    r.seek(0x50)?;
    let sphere = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
    let mut bounds = ([0.0; 3], [0.0; 3]);
    for v in bounds.0.iter_mut().chain(bounds.1.iter_mut()) {
        *v = r.f32_le()?;
    }
    r.seek(0x78)?;
    let id = object_id(r.u32_le()?);
    let stream_bytes = r.u32_le()?.to_le_bytes();
    let stream = (stream_bytes[1], i16::from_le_bytes([stream_bytes[2], stream_bytes[3]]));
    r.seek(0x80)?;
    let model = object_id(r.u32_le()?);
    let scale = r.f32_le()?;
    let rows = matrix;
    for row in &mut matrix[..3] {
        for x in &mut row[..3] {
            *x *= scale;
        }
    }
    r.seek(0x90)?;
    let flags = r.u32_le()?;
    r.seek(0x98)?;
    let tail = r.u32_le()? as usize;
    let colours = instance_colours(data, tail)?;
    Ok(Instance { id, matrix, scale, rows, model, flags, bounds, sphere, colours, stream })
}

/// The vertex colours in an instance's tail (at `tail`, the word at 0x98,
/// 0xA0 on the disc), one list per DMA chain, so per mesh of its model in
/// object and mesh order: the instance link (`0x3ABDF8` → `0x3ABEA8`) walks
/// the model's meshes and relocates one chain each (`0x3AC058`).
///
/// A chain mirrors the model's own: per batch a `ref` to the model's
/// geometry packet (relative to the model's data base) and a `ref` to the
/// instance's colour packet (relative to the tail) in place of the model's
/// normals packet; the colours are one `UNPACK V4-5` to the normals' address,
/// and the kind-3 program's unlit outputs (pairs 1313, 1445) send that slot
/// as each vertex's colour. When the geometry address has bit 31 (the
/// scratchpad flag), the group holds more: with a `ret` at its fourth tag,
/// geometry, colours and a model packet the link moves behind a VIF snippet
/// (the ret becomes a fifth tag over a spare qword); otherwise six tags, two
/// batches' geometry and colours and two model packets. The chains end where
/// the first packet starts.
pub fn instance_colours(data: &[u8], tail: usize) -> Result<Vec<Vec<u16>>> {
    const FORMAT: &str = "instance tail";
    let tag = |at: usize| -> Result<(u32, usize, u32)> {
        let mut r = Reader::new(data, FORMAT);
        r.seek(at)?;
        let lo = r.u32_le()?;
        let addr = r.u32_le()?;
        Ok(((lo >> 28) & 7, (lo & 0xFFFF) as usize, addr))
    };
    let mut chains = Vec::new();
    let mut at = tail;
    let mut first_packet = data.len();
    while at < first_packet {
        let mut colours = Vec::new();
        loop {
            let (id, _, addr) = tag(at)?;
            match id {
                3 => {
                    let mut packets = vec![at + 16];
                    let step = if addr & 0x8000_0000 == 0 {
                        0x20
                    } else if tag(at + 0x30)?.0 == 6 {
                        // Geometry, colours, a model packet, then the ret
                        // the link rewrites into the qword after it.
                        0x40
                    } else {
                        packets.push(at + 0x30);
                        0x60
                    };
                    for p in packets {
                        let (pid, qwc, paddr) = tag(p)?;
                        if pid != 3 {
                            return Err(bad(FORMAT, format!("tag at {p:#x} is not a ref")));
                        }
                        let start = tail + (paddr & 0x7FFF_FFFF) as usize;
                        first_packet = first_packet.min(start);
                        let packet = data.get(start..start + 16 * qwc).ok_or_else(|| bad(FORMAT, "colour packet out of range"))?;
                        vif(packet, &mut |cmd, num, bytes| {
                            if cmd & 0x6F == 0x6F {
                                colours.extend(bytes.chunks_exact(2).take(num).map(|c| u16::from_le_bytes([c[0], c[1]])));
                            }
                        })?;
                    }
                    at += step;
                    if step == 0x40 {
                        at += 0x10;
                        break;
                    }
                }
                6 => {
                    at += 0x10;
                    break;
                }
                id => return Err(bad(FORMAT, format!("unexpected DMA tag id {id} at {at:#x}"))),
            }
        }
        chains.push(colours);
    }
    Ok(chains)
}

/// An RGBA 5551 colour as VIF's `UNPACK V4-5` expands it: each 5-bit
/// channel shifted up 3, the 1-bit alpha up 7 (so 0x80 or 0).
pub fn unpack_rgba5551(v: u16) -> [u8; 4] {
    let c = |shift: u16| ((v >> shift & 0x1F) << 3) as u8;
    [c(0), c(5), c(10), ((v >> 15) << 7) as u8]
}

/// A material's texture id (the first field of the 20-byte block); -1 for none.
/// The block: i16 texture, i16 second texture (−1 or the environment map), −1,
/// six zero bytes, u16 (1, or 0x31 with an environment map), u16 flags
/// ([`material_flag`]), −1.
pub fn material_texture(data: &[u8]) -> Result<i16> {
    Ok(Reader::new(data, "material").u16_le()? as i16)
}

/// A material's second texture (+2; -1 for none): `gfx_draw_model` makes it
/// the render state's second texture, the environment map (world textures
/// 50, 62, 198 and 297 on the disc).
pub fn material_second_texture(data: &[u8]) -> Result<i16> {
    let mut r = Reader::new(data, "material");
    r.seek(2)?;
    Ok(r.u16_le()? as i16)
}

/// Bits of a material's flags word (+14), told from the textures they go with
/// (`docs/formats/world.md` §8, survey: `ssx3-extract world-material-flags`)
/// and read in `gfx_draw_model` (`docs/code/render.md`, *Models*).
pub mod material_flag {
    /// Alpha-tested (cut out): 480 of the 522 materials with only bits 0–1 set
    /// have textures whose alpha is all or nothing.
    pub const ALPHA_TEST: u16 = 0x2;
    /// Alpha-blended: 370 of 397 with bits 0–2 have partial alpha.
    pub const ALPHA_BLEND: u16 = 0x4;
    /// Environment-mapped with the second texture ([`material_second_texture`]),
    /// added (ALPHA_2 mode 2).
    pub const ENV_MAP: u16 = 0x20;
    /// With [`ENV_MAP`], the map weighted by the frame's alpha (ALPHA_2 mode
    /// 17): where neither alpha bit is set, the texture's alpha is the
    /// reflection mask.
    pub const ENV_MASKED: u16 = 0x40;
}

/// A material's flags word (+14).
pub fn material_flags(data: &[u8]) -> Result<u16> {
    let mut r = Reader::new(data, "material");
    r.seek(14)?;
    r.u16_le()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_wind_alternately() {
        let mut out = Mesh::default();
        let mut b = Batch { strips: vec![4], positions: vec![[0.0; 3]; 4], active: true, ..Default::default() };
        b.flush(&mut out);
        assert_eq!(out.indices, [0, 1, 2, 2, 1, 3]);
        assert_eq!(out.uvs.len(), 4);
    }

    #[test]
    fn rgba5551_expands_as_the_vif_does() {
        assert_eq!(unpack_rgba5551(0xA4A4), [32, 40, 72, 128]);
        assert_eq!(unpack_rgba5551(0x7FFF), [248, 248, 248, 0]);
    }

    #[test]
    fn instance_tail_has_a_colour_list_per_chain() {
        // Two chains of one batch each, then their colour packets (STCYCL,
        // UNPACK V4-5 at the normals' address, the colours).
        let mut d = vec![0u8; 0x20];
        let qword = |d: &mut Vec<u8>, words: [u32; 4]| words.iter().for_each(|w| d.extend_from_slice(&w.to_le_bytes()));
        qword(&mut d, [0x3000_000C, 0x30, 0, 0]); // ref the model's geometry
        qword(&mut d, [0x3000_0001, 0x60, 0, 0]); // ref the colours (from the tail)
        qword(&mut d, [0x6000_0000, 0, 0, 0]); // ret
        qword(&mut d, [0x3000_000C, 0x30, 0, 0]);
        qword(&mut d, [0x3000_0001, 0x70, 0, 0]);
        qword(&mut d, [0x6000_0000, 0, 0, 0]);
        qword(&mut d, [0x0100_0101, 0x6F02_8026, 0x8000_A4A4, 0]);
        qword(&mut d, [0x0100_0101, 0x6F01_8026, 0x0000_7FFF, 0]);
        let chains = instance_colours(&d, 0x20).unwrap();
        assert_eq!(chains, [vec![0xA4A4, 0x8000], vec![0x7FFF]]);
    }

    #[test]
    fn vif_reads_unpacks_and_skips_padding() {
        let mut codes = Vec::new();
        codes.extend_from_slice(&0x2000_0000u32.to_le_bytes()); // STMASK
        codes.extend_from_slice(&0u32.to_le_bytes());
        codes.extend_from_slice(&0x7501_0022u32.to_le_bytes()); // UNPACK V2-16 ×1
        codes.extend_from_slice(&[0x00, 0x10, 0x00, 0x08]);
        codes.extend_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        let mut seen = Vec::new();
        vif(&codes, &mut |cmd, num, data| seen.push((cmd, num, data.to_vec()))).unwrap();
        assert_eq!(seen, [(0x75, 1, vec![0x00, 0x10, 0x00, 0x08])]);
    }
}
