//! Rider animation banks (`.afl` in `CHAR/ANM.BIG`). Spec: `docs/formats/rider.md` §6.
//!
//! A bank holds clips. A clip has channels (2–4), each split into segments; a
//! segment is a compressed set of curves, one float per curve per frame. The
//! first channel drives the skeleton: hip translation (3 floats, cm), then three
//! rotation values per bone in skeleton order. Animation runs at 30 frames per second.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "AFL";
pub const FPS: f32 = 30.0;

#[derive(Debug, Clone)]
pub struct Clip {
    /// Hash of the clip's name (the hash function is unknown).
    pub hash: u32,
    /// First entry in the pointer table (8-byte entries).
    pub first_pointer: u32,
    pub channels: u16,
    pub segments: u16,
    pub frames: u16,
    /// Frames per segment; consecutive segments share their boundary frame.
    pub segment_frames: u16,
    /// The clip's first entry in the marker table, and how many it has
    /// (`anim_start_clip` adds the i-th as bit i of a playing instance).
    pub first_marker: u16,
    pub marker_count: u16,
}

/// An entry of the marker table (4 bytes): a frame, and a word whose bit 15
/// marks a sound marker, its low 15 bits the sound's id (`anim_marker_sounds`,
/// `0x103AA0`, plays `rider_anim_sound` with them; `docs/formats/rider.md` §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marker {
    pub frame: u16,
    pub word: u16,
}

impl Marker {
    /// The sound's id, when the word marks a sound (bit 15).
    pub fn sound(self) -> Option<u16> {
        (self.word & 0x8000 != 0).then_some(self.word & 0x7FFF)
    }
}

#[derive(Clone)]
pub struct Bank<'a> {
    data: &'a [u8],
    pointers: usize,
    markers: usize,
    curves: usize,
    pub clips: std::sync::Arc<[Clip]>,
}

/// A parsed bank's header and clip records, to bind to its data again
/// without parsing it ([`Bank::head`], [`Bank::with_head`]).
#[derive(Clone, Debug)]
pub struct Head {
    pointers: usize,
    markers: usize,
    curves: usize,
    clips: std::sync::Arc<[Clip]>,
}

impl<'a> Bank<'a> {
    /// Its header and clips.
    pub fn head(&self) -> Head {
        Head { pointers: self.pointers, markers: self.markers, curves: self.curves, clips: self.clips.clone() }
    }

    /// The bank `head` was taken from, bound to its `data` again.
    pub fn with_head(data: &'a [u8], head: &Head) -> Self {
        Bank { data, pointers: head.pointers, markers: head.markers, curves: head.curves, clips: head.clips.clone() }
    }
}

pub fn parse(data: &[u8]) -> Result<Bank<'_>> {
    let mut r = Reader::new(data, FORMAT);
    r.seek(2)?;
    let count = r.u16_le()? as usize;
    let pointers = r.u32_le()? as usize;
    let markers = r.u32_le()? as usize;
    let curves = r.u32_le()? as usize;
    if 16 + 20 * count > pointers || pointers > data.len() || curves > data.len() {
        return Err(bad(FORMAT, "header offsets out of range"));
    }
    let mut clips = Vec::with_capacity(count);
    for _ in 0..count {
        let hash = r.u32_le()?;
        let first_pointer = r.u32_le()?;
        let channels = r.u16_le()?;
        let segments = r.u16_le()?.max(1);
        let frames = r.u16_le()?;
        let segment_frames = r.u16_le()?;
        let first_marker = r.u16_le()?;
        let marker_count = r.u16_le()?;
        clips.push(Clip { hash, first_pointer, channels, segments, frames, segment_frames, first_marker, marker_count });
    }
    Ok(Bank { data, pointers, markers, curves, clips: clips.into() })
}

impl Bank<'_> {
    /// A clip's markers in order (marker i is the instance's bit i), read from
    /// the marker table at the header's offset 8. Entries past the data are left out.
    pub fn markers(&self, clip: usize) -> Vec<Marker> {
        let Some(c) = self.clips.get(clip) else { return Vec::new() };
        (0..usize::from(c.marker_count))
            .map_while(|i| {
                let at = self.markers + 4 * (usize::from(c.first_marker) + i);
                let b = self.data.get(at..at + 4)?;
                Some(Marker { frame: u16::from_le_bytes([b[0], b[1]]), word: u16::from_le_bytes([b[2], b[3]]) })
            })
            .collect()
    }

    /// The model part a clip's channel drives: the byte at +4 of its pointer
    /// entries (0 the body, 1 the board bones, 2 the board's flex, 7 morphs,
    /// others accessories), read by the game's blender (`docs/code/anim.md`).
    pub fn channel_part(&self, clip: usize, channel: usize) -> Option<u8> {
        let c = self.clips.get(clip)?;
        if channel >= usize::from(c.channels) {
            return None;
        }
        let entry = self.pointers + 8 * (c.first_pointer as usize + channel * usize::from(c.segments));
        self.data.get(entry + 4).copied()
    }

    /// Every curve of the channel driving model part `part` at `frame`, if the clip has one.
    pub fn sample_part(&self, clip: usize, part: u8, frame: f32) -> Option<Vec<f32>> {
        let channels = usize::from(self.clips.get(clip)?.channels);
        let channel = (0..channels).find(|&ch| self.channel_part(clip, ch) == Some(part))?;
        self.sample(clip, channel, frame).ok()
    }

    /// Every curve of `channel` at `frame` (0-based, fractional frames interpolate).
    pub fn sample(&self, clip: usize, channel: usize, frame: f32) -> Result<Vec<f32>> {
        let c = self.clips.get(clip).ok_or_else(|| bad(FORMAT, format!("no clip {clip}")))?;
        if channel >= usize::from(c.channels) {
            return Err(bad(FORMAT, format!("clip {clip} has {} channels", c.channels)));
        }
        let last = f32::from(c.frames.saturating_sub(1));
        let frame = frame.clamp(0.0, last);
        let span = f32::from(c.segment_frames.saturating_sub(1).max(1));
        let segment = ((frame / span) as usize).min(usize::from(c.segments) - 1);
        let local = frame - segment as f32 * span;
        let entry = self.pointers + 8 * (c.first_pointer as usize + channel * usize::from(c.segments) + segment);
        let mut r = Reader::new(self.data, FORMAT);
        r.seek(entry)?;
        let offset = r.u32_le()? as usize;
        r.u8()?; // part id
        r.u8()?; // cache slot
        let frames = usize::from(r.u16_le()?);
        Segment::parse(self.data, self.curves + offset, frames)?.sample(local)
    }
}

/// The float operations the game's sampler takes its values with (the EE's
/// `mul.s`, `add.s`, `sub.s`), for [`Bank::sample_at`] to be computed in
/// the console's arithmetic by a crate that has it.
pub trait Arith {
    fn mul(&self, a: f32, b: f32) -> f32;
    fn add(&self, a: f32, b: f32) -> f32;
    fn sub(&self, a: f32, b: f32) -> f32;
}

impl Bank<'_> {
    /// The curves `from..to` of `channel` (fewer when the segment holds
    /// fewer) at `time` seconds, pushed on `out`, as the game's channel
    /// lookup (`0x311040`) and sampler (`0x312948`) take them, in `ar`'s
    /// arithmetic: the frame `time × 30`, held at the last (in the last
    /// segment); else the segment the frame's integer part ÷ (a segment's
    /// frames − 1), an integer division, and the time in it the frame less
    /// its start. In the segment the row is the time cut to an integer and
    /// the fraction the rest, the half-rate stream's row and fraction from
    /// half the time; a fraction under 0.001 (gp−0x3230) is 0. With both 0
    /// each stream's value is its row's, else each lerps a + f × (b − a) to
    /// the next row (the half-rate stream by its own fraction). The
    /// polynomials by Horner's rule; the integer streams scaled and offset
    /// (v × p₁ + p₀).
    #[allow(clippy::too_many_arguments)]
    pub fn sample_at<A: Arith>(&self, ar: &A, clip: usize, channel: usize, time: f32, from: usize, to: usize, out: &mut Vec<f32>) -> Result<()> {
        let c = self.clips.get(clip).ok_or_else(|| bad(FORMAT, format!("no clip {clip}")))?;
        if channel >= usize::from(c.channels) {
            return Err(bad(FORMAT, format!("clip {clip} has {} channels", c.channels)));
        }
        let mut frame = ar.mul(time, FPS);
        let last = f32::from(c.frames) - 1.0;
        let span = i32::from(c.segment_frames) - 1;
        let segment = if last <= frame {
            frame = last;
            usize::from(c.segments) - 1
        } else {
            usize::try_from((frame as i32) / span.max(1)).unwrap_or(0).min(usize::from(c.segments) - 1)
        };
        let t = ar.sub(frame, (segment as i32 * span) as f32);
        let entry = self.pointers + 8 * (c.first_pointer as usize + channel * usize::from(c.segments) + segment);
        let mut r = Reader::new(self.data, FORMAT);
        r.seek(entry)?;
        let offset = r.u32_le()? as usize;
        r.u8()?;
        r.u8()?;
        let frames = usize::from(r.u16_le()?);
        Segment::parse(self.data, self.curves + offset, frames)?.sample_at(ar, t, from, to, out)
    }

    /// The channel driving model part `part`, if the clip has one.
    pub fn part_channel(&self, clip: usize, part: u8) -> Option<usize> {
        let channels = usize::from(self.clips.get(clip)?.channels);
        (0..channels).find(|&ch| self.channel_part(clip, ch) == Some(part))
    }
}

/// Converts a bone's three rotation values to a quaternion `[x, y, z, w]`, as
/// the game's blender does (its VU code in `anim_blend`, `docs/code/anim.md`).
/// Each value is an angle running round the circle as the value runs from 0 to
/// 4, with the sine shaped as a parabola in each half: `u = v mod 2`,
/// `|sin| = u·(2 − u)`, negative when bit 1 of ⌊v⌋ is set; `cos = ±√(1 − sin²)`,
/// negative when bit 1 of ⌊v⌋ + 1 is set. ⌊v⌋ is the hardware's: truncated,
/// then one less for v ≤ 0. Then `q = (c₀, s₀·s₁·c₂, s₀·c₁, s₀·s₁·s₂)`.
/// Checked against the game's own blended bone rotations in RAM: within 1.3°.
pub fn quaternion(v: [f32; 3]) -> [f32; 4] {
    let (mut c, mut s) = ([0f32; 3], [0f32; 3]);
    for k in 0..3 {
        let n = v[k].trunc() as i32;
        let m = if v[k] + v[k].abs() == 0.0 { n - 1 } else { n };
        let u = v[k] - 2.0 * (m >> 1) as f32;
        s[k] = u * (2.0 - u);
        if m & 2 != 0 {
            s[k] = -s[k];
        }
        c[k] = (1.0 - s[k] * s[k]).max(0.0).sqrt();
        if (m + 1) & 2 != 0 {
            c[k] = -c[k];
        }
    }
    [c[0], s[0] * s[1] * c[2], s[0] * c[1], s[0] * s[1] * s[2]]
}

#[derive(Debug, Clone, Copy)]
struct Curve {
    kind: u8,
    p: [f32; 4],
    slot: usize,
}

struct Segment<'a> {
    data: &'a [u8],
    curves: Vec<Curve>,
    /// Sample streams for kinds 6 (u8 per frame), 7 (u8 every other frame),
    /// 8 (u16 per frame) and 9 (f32 per frame): start offset and values per row.
    streams: [(usize, usize); 4],
    frames: usize,
}

/// A float from three bytes: the top 24 bits of an IEEE single.
fn f24(b: &[u8]) -> f32 {
    f32::from_bits(u32::from(b[0]) << 8 | u32::from(b[1]) << 16 | u32::from(b[2]) << 24)
}

impl<'a> Segment<'a> {
    fn parse(data: &'a [u8], at: usize, frames: usize) -> Result<Self> {
        let short = || bad(FORMAT, format!("curve block at {at:#x} is truncated"));
        let n = usize::from(*data.get(at).ok_or_else(short)?);
        let kinds: Vec<u8> = (0..n)
            .map(|k| data.get(at + 1 + k / 2).map(|&b| if k % 2 == 0 { b >> 4 } else { b & 0xF }).ok_or_else(short))
            .collect::<Result<_>>()?;
        let mut p = at + 1 + n.div_ceil(2);
        let mut counts = [0usize; 4];
        let mut curves = Vec::with_capacity(n);
        for &kind in &kinds {
            let slot = if (6..=9).contains(&kind) {
                counts[usize::from(kind - 6)] += 1;
                counts[usize::from(kind - 6)] - 1
            } else {
                0
            };
            let floats = match kind {
                1 => 1,
                2 | 6 | 7 | 8 => 2,
                3 | 5 => 3,
                4 => 4,
                _ => 0,
            };
            let mut params = [0f32; 4];
            for (i, v) in params.iter_mut().enumerate().take(floats) {
                *v = f24(data.get(p + 3 * i..p + 3 * i + 3).ok_or_else(short)?);
            }
            p += 3 * floats;
            if kind == 5 {
                params[3] = f32::from(u16::from_le_bytes(data.get(p..p + 2).ok_or_else(short)?.try_into().unwrap()));
                p += 2;
            }
            curves.push(Curve { kind, p: params, slot });
        }
        // Stream layout and alignment, relative to the block start, as the game computes it.
        let [n6, n7, n8, n9] = counts;
        let half = (frames.saturating_sub(2) / 2 + 2) * n7;
        let s6 = p;
        let s7 = s6 + frames * n6;
        let pad1 = (p + half + frames * n6 - at) & 1;
        let s8 = s7 + pad1 + half;
        let pad2 = (p + half + frames * n6 - at + pad1 + frames * n8 * 2) & 3;
        let s9 = s7 + pad2 + frames * n8 * 2 + half;
        Ok(Segment { data, curves, streams: [(s6, n6), (s7, n7), (s8, n8), (s9, n9)], frames })
    }

    /// [`Bank::sample_at`]'s sampler (`0x312948`).
    fn sample_at<A: Arith>(&self, ar: &A, t: f32, from: usize, to: usize, out: &mut Vec<f32>) -> Result<()> {
        let short = || bad(FORMAT, "sample stream is truncated");
        let last = self.frames.saturating_sub(1);
        let fi = t as i32;
        let mut frac = ar.sub(t, fi as f32);
        let half = ar.mul(t, 0.5);
        let hi = half as i32;
        let mut frac_h = ar.sub(half, hi as f32);
        if frac < 0.001 {
            frac = 0.0;
        }
        if frac_h < 0.001 {
            frac_h = 0.0;
        }
        let (f, h) = (usize::try_from(fi).unwrap_or(0).min(last), usize::try_from(hi).unwrap_or(0));
        let lerping = frac != 0.0 || frac_h != 0.0;
        let byte = |at: usize| self.data.get(at).copied().map(f32::from).ok_or_else(short);
        let word = |at: usize| self.data.get(at..at + 2).map(|b| f32::from(u16::from_le_bytes([b[0], b[1]]))).ok_or_else(short);
        let float = |at: usize| self.data.get(at..at + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).ok_or_else(short);
        // a + f × (b − a), as the sampler lerps a stream.
        let lerp = |a: f32, b: f32, x: f32| ar.add(a, ar.mul(x, ar.sub(b, a)));
        let next = (f + 1).min(last);
        let poly = |k: &[f32]| k[1..].iter().fold(k[0], |acc, &p| ar.add(ar.mul(t, acc), p));
        for c in self.curves.iter().take(to).skip(from) {
            let [p0, p1, p2, p3] = c.p;
            out.push(match c.kind {
                1 => p0,
                2 => poly(&[p0, p1]),
                3 => poly(&[p0, p1, p2]),
                4 => poly(&[p0, p1, p2, p3]),
                5 if t <= p3 => poly(&[p0, p1]),
                5 => ar.add(ar.add(ar.mul(p0, p3), p1), ar.mul(p2, ar.sub(t, p3))),
                6 => {
                    let (base, n) = self.streams[0];
                    let a = byte(base + f * n + c.slot)?;
                    let v = if lerping { lerp(a, byte(base + next * n + c.slot)?, frac) } else { a };
                    ar.add(ar.mul(v, p1), p0)
                }
                7 => {
                    let (base, n) = self.streams[1];
                    let a = byte(base + h * n + c.slot)?;
                    let v = if lerping { lerp(a, byte(base + (h + 1) * n + c.slot)?, frac_h) } else { a };
                    ar.add(ar.mul(v, p1), p0)
                }
                8 => {
                    let (base, n) = self.streams[2];
                    let a = word(base + 2 * (f * n + c.slot))?;
                    let v = if lerping { lerp(a, word(base + 2 * (next * n + c.slot))?, frac) } else { a };
                    ar.add(ar.mul(v, p1), p0)
                }
                9 => {
                    let (base, n) = self.streams[3];
                    let a = float(base + 4 * (f * n + c.slot))?;
                    if lerping { lerp(a, float(base + 4 * (next * n + c.slot))?, frac) } else { a }
                }
                _ => 0.0,
            });
        }
        Ok(())
    }

    fn sample(&self, t: f32) -> Result<Vec<f32>> {
        let short = || bad(FORMAT, "sample stream is truncated");
        let last = self.frames.saturating_sub(1);
        let f = (t.floor() as usize).min(last);
        let frac = t - f as f32;
        let (h, frac_h) = ((t * 0.5).floor() as usize, t * 0.5 - (t * 0.5).floor());
        let byte = |at: usize| self.data.get(at).copied().map(f32::from).ok_or_else(short);
        let word = |at: usize| self.data.get(at..at + 2).map(|b| f32::from(u16::from_le_bytes([b[0], b[1]]))).ok_or_else(short);
        let float = |at: usize| self.data.get(at..at + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).ok_or_else(short);
        let lerp = |a: f32, b: f32, x: f32| a + x * (b - a);
        self.curves
            .iter()
            .map(|c| {
                let [p0, p1, p2, p3] = c.p;
                Ok(match c.kind {
                    1 => p0,
                    2 => p0 * t + p1,
                    3 => (p0 * t + p1) * t + p2,
                    4 => ((p0 * t + p1) * t + p2) * t + p3,
                    5 if t <= p3 => p0 * t + p1,
                    5 => p0 * p3 + p1 + p2 * (t - p3),
                    6 => {
                        let (base, n) = self.streams[0];
                        let a = byte(base + f * n + c.slot)?;
                        let b = if frac > 0.0 { byte(base + (f + 1).min(last) * n + c.slot)? } else { a };
                        lerp(a, b, frac) * p1 + p0
                    }
                    7 => {
                        let (base, n) = self.streams[1];
                        let a = byte(base + h * n + c.slot)?;
                        let b = if frac_h > 0.0 { byte(base + (h + 1) * n + c.slot)? } else { a };
                        lerp(a, b, frac_h) * p1 + p0
                    }
                    8 => {
                        let (base, n) = self.streams[2];
                        let a = word(base + 2 * (f * n + c.slot))?;
                        let b = if frac > 0.0 { word(base + 2 * ((f + 1).min(last) * n + c.slot))? } else { a };
                        lerp(a, b, frac) * p1 + p0
                    }
                    9 => {
                        let (base, n) = self.streams[3];
                        let a = float(base + 4 * (f * n + c.slot))?;
                        let b = if frac > 0.0 { float(base + 4 * ((f + 1).min(last) * n + c.slot))? } else { a };
                        lerp(a, b, frac)
                    }
                    _ => 0.0,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_values_give_identity() {
        let q = quaternion([1.0, 1.0, 1.0]);
        assert!((q[0].abs() + q[1].abs() + q[2].abs()) < 1e-6 && (q[3] - 1.0).abs() < 1e-6);
        let q = quaternion([0.7, 1.3, 0.4]);
        let len: f32 = q.iter().map(|x| x * x).sum();
        assert!((len - 1.0).abs() < 1e-5);
    }

    /// Values running through 2 or dipping below 0 turn the bone smoothly (the
    /// riding clip's arm did both and snapped under an earlier reading).
    #[test]
    fn rotations_are_continuous_through_2_and_0() {
        let close = |a: [f32; 4], b: [f32; 4]| (a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>()).abs() > 0.999;
        for (lo, hi) in [(1.9999, 2.0001), (-0.0001, 0.0001), (3.9999, 4.0001)] {
            for k in 0..3 {
                let (mut a, mut b) = ([0.4, 1.04, 0.6], [0.4, 1.04, 0.6]);
                a[k] = lo;
                b[k] = hi;
                assert!(close(quaternion(a), quaternion(b)), "value {k} from {lo} to {hi}: {:?} vs {:?}", quaternion(a), quaternion(b));
            }
        }
    }

    /// Every clip's first channel decodes at its first, middle and last frame,
    /// with finite values; most have 69 curves (hips translation + 22 bones × 3).
    #[test]
    fn retail_clips_decode() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/CHAR/ANM.BIG").unwrap().unwrap();
        let big = iso.read(&e).unwrap();
        let index = crate::big::parse_index(&big).unwrap();
        let m = index.members.iter().find(|m| m.name.ends_with("basic.afl")).unwrap();
        let data = crate::big::unpack(big[m.offset as usize..(m.offset + m.size) as usize].to_vec()).unwrap();
        let bank = parse(&data).unwrap();
        assert_eq!(bank.clips.len(), 497);
        let frames: Vec<u16> = bank.markers(166).iter().map(|m| m.frame).collect();
        assert_eq!(frames, [7, 14, 20, 21], "Method's start anim");
        // The sound markers (bit 15): the Ubers' (225–274, markers 4–7), the
        // Uber grinds' starts and ends (347–381), the meter's reaction (72),
        // and clip 300's, whose id 0 plays nothing.
        let sounding: Vec<usize> = (0..bank.clips.len()).filter(|&c| bank.markers(c).iter().any(|m| m.sound().is_some())).collect();
        assert_eq!(sounding.len(), 72);
        assert_eq!(bank.markers(243).iter().map(|m| m.sound()).collect::<Vec<_>>(), [None, None, None, None, Some(0x50), Some(0x51), Some(0), Some(0)]);
        let mut sixty_nine = 0;
        for (i, c) in bank.clips.iter().enumerate() {
            for f in [0.0, f32::from(c.frames) / 2.0, f32::from(c.frames.saturating_sub(1))] {
                let v = bank.sample(i, 0, f).unwrap_or_else(|e| panic!("clip {i} frame {f}: {e}"));
                assert!(v.iter().all(|x| x.is_finite()), "clip {i} frame {f}");
                sixty_nine += usize::from(v.len() == 69 && f == 0.0);
            }
        }
        assert!(sixty_nine > 400, "{sixty_nine}");
    }
}
