//! Slides: the avalanches, rockslides and crumbling debris (natives 93–96;
//! `docs/code/scripts.md`, *Slides*).
//!
//! Each piece of debris follows a path computed ahead of time and kept in
//! the world (`.ssb` kind 22): a start and one 10-byte record a tick (a
//! step, a colour, a turn). Native 93 puts instances into numbered groups,
//! native 94 starts a group, native 95 lets an instance follow its piece,
//! native 96 gives a piece a trail of snow dust.

use glam::{Mat3, Mat4, Vec3, Vec4};

use crate::particle::{DynamicEmitter, ParticleParams};

/// The slide clock's step a tick (`[gp+0x98C]`, a tunable no code writes).
pub const RATE: f32 = 0.009;
/// Slots playing at once (`0x538338`) and pieces in the pool (`0x4EE170`).
const SLOTS: usize = 16;
const PIECES: usize = 64;
/// The colour's brightness (`[gp+0x9D0]`).
const BRIGHTNESS: f32 = 1.0;
/// A record's turn: 120° over the byte's range (`[gp−0x3D10]`).
const TURN: f32 = 2.094_395 / 255.0;

/// A group member (`slide_add`, `0x2D8FF8`, 0x120 bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub instance: u32,
    /// The path's length, fade in and fade out, in ticks of 1/30 s (`+0x100`,
    /// `+0x104`, `+0x108`: seconds × 30), and the speed it plays at
    /// (`+0x10C`).
    pub ticks: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub speed: f32,
    /// From its box (`+0x110`; used by the precompute).
    pub size: f32,
    /// 0, 1 or 2 (`+0xF0`, from the script's 2, other, 5): a mode-2 piece
    /// doesn't fade out, never ends and takes no dust.
    pub mode: u16,
    /// Its dust (native 96; `+0xF2` and the record's first 54 words).
    pub particles: Option<ParticleParams>,
    /// Where its path starts (`+0xE0`) and its records (`+0xFC`), from the
    /// world's block once bound.
    pub start: Vec3,
    pub records: Vec<[u8; 10]>,
}

/// A group (0x210 bytes): its number and members, in the order they were
/// added (the game's lists are newest first).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Group {
    pub id: i32,
    pub entries: Vec<Entry>,
    /// Sounds at pieces' places as the clock passes their tick (`+0x110`:
    /// tick and piece; not played).
    pub sounds: Vec<(u16, u16)>,
}

/// A piece in play (0x2F0 bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Piece {
    /// Its group's entry (`+0x2E0`); none once ended.
    pub entry: Option<usize>,
    /// The path walked so far: the record reached (`+0x00`), the place
    /// (`+0x10`) and the turn (`+0x20`) there.
    k: usize,
    pos: Vec3,
    rot: Mat3,
    /// Where it is now (`+0x60`), its turn (`+0x70`) and colour (`+0xC0`),
    /// and its fade (`+0xB0` the size, `+0xB4` the alpha).
    pub place: Vec3,
    pub turn: Mat3,
    pub colour: Vec4,
    pub scale: f32,
    pub alpha: f32,
    /// Its dust (`+0xD0`), if its member has a record and isn't mode 2.
    pub dust: Option<DynamicEmitter>,
}

/// A group playing (7 words at `0x538338`): its clock (`+0x18`) and pieces.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slot {
    pub group: usize,
    pub time: f32,
    pub pieces: Vec<Piece>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slides {
    pub groups: Vec<Group>,
    /// The location's block (shared by the copies), and whether the
    /// groups hold its paths.
    data: std::sync::Arc<[u8]>,
    pub bound: bool,
    pub slots: Vec<Slot>,
}

impl Slides {
    pub fn new(data: impl Into<std::sync::Arc<[u8]>>) -> Self {
        Slides { data: data.into(), ..Slides::default() }
    }

    /// Whether the location has paths (`slides_set_data`, `0x2D9CE0`: the
    /// block's magic `0x02BEEF00`; else `[gp+0x9EC]` is set and natives
    /// 94 and 95 do nothing).
    pub fn has_data(&self) -> bool {
        self.data.get(..4) == Some(&0x02BE_EF00u32.to_le_bytes()[..])
    }

    /// An instance into a group (`slide_add`): times in seconds, the speed,
    /// its size and the script's mode. The paths are bound again.
    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, group: i32, instance: u32, times: [f32; 3], speed: f32, size: f32, mode: i32) {
        let g = match self.groups.iter().position(|g| g.id == group) {
            Some(g) => g,
            None => {
                self.groups.push(Group { id: group, entries: Vec::new(), sounds: Vec::new() });
                self.groups.len() - 1
            }
        };
        let mode = match mode {
            2 => 0,
            5 => 2,
            _ => 1,
        };
        let [t1, t2, t3] = times.map(|t| t * 30.0);
        self.groups[g].entries.push(Entry { instance, ticks: t1, fade_in: t2, fade_out: t3, speed, size, mode, particles: None, start: Vec3::ZERO, records: Vec::new() });
        self.bound = false;
    }

    /// An instance's dust (`slide_set_particles`, `0x2D9260`): its newest
    /// entry, unless that is mode 2.
    pub fn set_particles(&mut self, instance: u32, params: ParticleParams) {
        let entry = self.groups.iter_mut().rev().flat_map(|g| g.entries.iter_mut().rev()).find(|e| e.instance == instance);
        if let Some(e) = entry.filter(|e| e.mode != 2) {
            e.particles = Some(params);
        }
    }

    /// Hands each member its path (`0x2D9D50`): after the magic and a
    /// size, the groups newest first, each one's members newest first: a
    /// 16-byte head (the start at +4) and `ticks` records, then the group's
    /// counts of 8-byte and 4-byte events and the events (the 8-byte ones
    /// dropped: their count is cleared; the 4-byte ones a piece and a
    /// tick). Returns whether it all fitted.
    pub fn bind(&mut self) -> bool {
        if !self.has_data() {
            return false;
        }
        let d = &self.data;
        let mut p = 8;
        let u16_at = |p: usize| d.get(p..p + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let f32_at = |p: usize| d.get(p..p + 4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let u32_at = |p: usize| d.get(p..p + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        for g in self.groups.iter_mut().rev() {
            for e in g.entries.iter_mut().rev() {
                let (Some(x), Some(y), Some(z)) = (f32_at(p + 4), f32_at(p + 8), f32_at(p + 12)) else { return false };
                e.start = Vec3::new(x, y, z);
                let n = e.ticks as usize;
                let Some(bytes) = d.get(p + 16..p + 16 + n * 10) else { return false };
                e.records = bytes.chunks_exact(10).map(|r| r.try_into().unwrap()).collect();
                p += 16 + n * 10;
            }
            let (Some(a), Some(b)) = (u16_at(p), u16_at(p + 2)) else { return false };
            p += 4 + 8 * usize::from(a);
            g.sounds = (0..usize::from(b)).map_while(|k| Some((u16_at(p + 4 * k + 2)?, u16_at(p + 4 * k)?))).collect();
            p += 4 * usize::from(b);
        }
        // The block's own length follows the magic.
        self.bound = u32_at(4).is_some_and(|n| p == 8 + n as usize);
        self.bound
    }

    /// Starts group `id` (native 94, `slide_start` `0x2D94D0`): not if it's
    /// playing or 16 are; a piece for each member from the pool of 64 (if
    /// it runs dry, none), at its instance's place `places(instance)`, not
    /// turned, faded for time 0.
    pub fn start(&mut self, id: i32, places: impl Fn(u32) -> Vec3) -> bool {
        if !self.bound && !self.bind() {
            return false;
        }
        let Some(g) = self.groups.iter().position(|g| g.id == id) else { return false };
        if self.slots.iter().any(|s| s.group == g) || self.slots.len() >= SLOTS {
            return false;
        }
        let in_use: usize = self.slots.iter().map(|s| s.pieces.len()).sum();
        let entries = &self.groups[g].entries;
        if in_use + entries.len() > PIECES {
            return false;
        }
        let pieces = (0..entries.len())
            .rev()
            .map(|k| {
                let e = &entries[k];
                let (scale, alpha) = fade(e, 0.0, (1.0, 1.0));
                let dust = e.particles.map(|p| DynamicEmitter::coloured(p, 0x2D94D0 ^ e.instance));
                Piece { entry: Some(k), k: 0, pos: e.start, rot: Mat3::IDENTITY, place: places(e.instance), turn: Mat3::IDENTITY, colour: Vec4::ONE, scale, alpha, dust }
            })
            .collect();
        self.slots.push(Slot { group: g, time: 0.0, pieces });
        true
    }

    /// A tick (`0x2D8670` → `slide_slot_tick` `0x2D7C20` for each group
    /// playing): binds the paths if need be; each clock runs by [`RATE`] and
    /// each piece moves on; a group whose pieces have all ended stops.
    /// Returns the instances whose pieces ended (their objects go:
    /// `slide_piece_end` `0x2D7B00`, vtable `+0xC` with 3).
    pub fn tick(&mut self) -> Vec<u32> {
        if !self.bound && !self.bind() {
            return Vec::new();
        }
        let mut ended = Vec::new();
        for slot in &mut self.slots {
            slot.time += RATE;
            let entries = &self.groups[slot.group].entries;
            let mut any = false;
            for piece in &mut slot.pieces {
                any |= update(piece, entries, slot.time, &mut ended);
            }
            if !any {
                for piece in &mut slot.pieces {
                    if let Some(k) = piece.entry.take() {
                        ended.push(entries[k].instance);
                    }
                    piece.dust = None;
                }
                slot.pieces.clear();
            }
        }
        self.slots.retain(|s| !s.pieces.is_empty());
        ended
    }

    /// Where an instance following its piece is drawn (`0x2D9928`, from
    /// native 95's modifier): the piece's turn scaled by its size, at its
    /// place; none without a piece.
    pub fn matrix(&self, instance: u32) -> Option<Mat4> {
        self.slots.iter().find_map(|s| {
            let entries = &self.groups[s.group].entries;
            let p = s.pieces.iter().find(|p| p.entry.is_some_and(|k| entries[k].instance == instance))?;
            let mut m = Mat4::from_mat3(p.turn * p.scale);
            m.w_axis = p.place.extend(1.0);
            Some(m)
        })
    }
}

/// The fade at `t` s along the path (`slide_fade`, `0x2D7928`): the alpha
/// rising over the fade in; full until the fade out, then (not mode 2)
/// falling to 0, the size with its square root. `was`: (size, alpha) kept
/// where nothing changes.
fn fade(e: &Entry, t: f32, was: (f32, f32)) -> (f32, f32) {
    let x = t * 30.0;
    if x < e.fade_in {
        (1.0, x / e.fade_in)
    } else if x < e.ticks - e.fade_out {
        (1.0, 1.0)
    } else if e.mode != 2 {
        let a = (e.ticks - x) / e.fade_out;
        (if a > 0.0 { a.sqrt() } else { a }, a)
    } else {
        was
    }
}

/// A piece's tick (`slide_piece_tick`, `0x2D79D0`): at its clock × its
/// speed, before the path's end it takes its place, turn and colour there
/// ([`walk`]); at the end it ends, unless mode 2 (it stays). Returns
/// whether it's still in play.
fn update(piece: &mut Piece, entries: &[Entry], time: f32, ended: &mut Vec<u32>) -> bool {
    let Some(k) = piece.entry else { return false };
    let e = &entries[k];
    let t = time * e.speed;
    (piece.scale, piece.alpha) = fade(e, t, (piece.scale, piece.alpha));
    if t * 30.0 < e.ticks {
        (piece.place, piece.turn, piece.colour) = walk(piece, e, t);
        // Its dust, at its place, still, tinted by its colour; emitting
        // while t (s) is under the length in ticks, so throughout.
        if e.mode != 2
            && let Some(d) = &mut piece.dust
        {
            d.stopped = t >= e.ticks;
            d.alpha_spread = Some(piece.alpha);
            d.tick_at(piece.place, Vec3::ZERO, piece.colour, 1.0 / 60.0);
        }
        true
    } else if e.mode != 2 {
        piece.entry = None;
        piece.dust = None;
        ended.push(e.instance);
        false
    } else {
        true
    }
}

/// The path at `t` s (`slide_piece_at`, `0x2D54A0`): records walked up to
/// tick k = ⌊30 t⌋ (from the start again if it went back; at most to the
/// next to last), each one a step of twice its first three bytes (signed,
/// cm) and a turn of its last byte × 120° / 255 about its axis (bytes 6–8,
/// signed); then part f of record k: the place, the turn, and the colour
/// (bytes 3–5 / 128, toward record k + 1's).
fn walk(piece: &mut Piece, e: &Entry, t: f32) -> (Vec3, Mat3, Vec4) {
    let n = e.ticks as usize;
    let mut k = (t * 30.0) as usize;
    let mut f = t * 30.0 - k as f32;
    if k + 1 >= n {
        f = 1.0;
        k = n.saturating_sub(2);
    }
    let rec = |i: usize| e.records.get(i).copied().unwrap_or([0; 10]);
    let step = |r: [u8; 10]| Vec3::new(r[0] as i8 as f32, r[1] as i8 as f32, r[2] as i8 as f32) * 2.0;
    let turn = |r: [u8; 10], part: f32| {
        let axis = Vec3::new(r[6] as i8 as f32, r[7] as i8 as f32, r[8] as i8 as f32) / 127.0;
        let axis = axis.try_normalize().unwrap_or(axis);
        // The game builds the rotation's matrix row by row and applies it
        // to row vectors: in column terms, the opposite angle.
        Mat3::from_axis_angle(axis, -(f32::from(r[9]) * TURN * part))
    };
    if k != piece.k {
        if k == 0 || k < piece.k {
            (piece.k, piece.pos, piece.rot) = (0, e.start, Mat3::IDENTITY);
        }
        while piece.k < k {
            let r = rec(piece.k);
            piece.pos += step(r);
            piece.rot = turn(r, 1.0) * piece.rot;
            piece.k += 1;
        }
    }
    let (r, next) = (rec(k), rec(k + 1));
    let colour = |i: usize| f32::from(r[i]) * (1.0 - f) + f32::from(next[i]) * f;
    let colour = Vec4::new(colour(3), colour(4), colour(5), 0.0) / 128.0 * BRIGHTNESS;
    (piece.pos + step(r) * f, turn(r, f) * piece.rot, colour.with_w(piece.alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block for one group of one member: 4 records, each 2 × (5, 0, 0)
    /// along and a quarter of the byte range about z.
    fn data() -> Vec<u8> {
        let mut d = 0x02BE_EF00u32.to_le_bytes().to_vec();
        d.extend(0u32.to_le_bytes());
        d.extend([0; 4]);
        for v in [100.0f32, 200.0, 300.0] {
            d.extend(v.to_le_bytes());
        }
        for _ in 0..4 {
            d.extend([5, 0, 0, 128, 64, 0, 0, 0, 127, 64]);
        }
        d.extend([0, 0, 1, 0]);
        d.extend([0, 0, 2, 0]);
        let n = (d.len() - 8) as u32;
        d[4..8].copy_from_slice(&n.to_le_bytes());
        d
    }

    #[test]
    fn a_group_plays_its_paths_and_ends() {
        let mut s = Slides::new(data());
        // 4 ticks long, no fades, played at 30 / (0.009 × 30) ≈ 3.7 times
        // the clock: a record a tick.
        s.add(7, 42, [4.0 / 30.0, 0.0, 0.0], 1.0 / (RATE * 30.0), 1.0, 0);
        assert!(s.bind());
        assert_eq!((s.groups[0].entries[0].start, s.groups[0].sounds.as_slice()), (Vec3::new(100.0, 200.0, 300.0), &[(2, 0)][..]));
        assert!(s.start(7, |_| Vec3::ZERO));
        assert!(!s.start(7, |_| Vec3::ZERO), "already playing");
        assert!(s.tick().is_empty());
        // One record in: 10 cm along x, turned about z (the game's way).
        let m = s.matrix(42).unwrap();
        assert!((m.w_axis.truncate() - Vec3::new(110.0, 200.0, 300.0)).length() < 0.1, "{m:?}");
        let x = m.transform_vector3(Vec3::X);
        assert!(x.y < -0.1 && x.length() > 0.9, "{x:?}");
        assert!((s.slots[0].pieces[0].colour - Vec4::new(1.0, 0.5, 0.0, 1.0)).length() < 1e-3);
        let mut ended = Vec::new();
        for _ in 0..10 {
            ended.extend(s.tick());
        }
        assert_eq!(ended, vec![42]);
        assert!(s.slots.is_empty() && s.matrix(42).is_none());
    }
}
