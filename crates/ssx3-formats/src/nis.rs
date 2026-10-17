//! The in-game cinematics' files (`DATA/SCRIPTS/SCDAT.BIG`;
//! `docs/formats/nis.md`): the script list (`scmaster.dat`, its names in
//! `scmasterdbg.dat`), an event's choice table (`scfilter<event>.dat`) and
//! the scripts themselves (`scrNNNNNNNN.isb`), as the script engine reads
//! them (`docs/code/nis.md`).
//!
//! A script is a list of **objects** (cameras, a director, riders, a cue
//! list), each a header and **tracks**: float curves, clips, intervals and
//! events, keyed by frame (one a game tick).

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "nis";

/// A script in `scmaster.dat` (12 bytes each after the u32 count).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MasterEntry {
    /// A counter the choice prefers the lowest of (0 on the disc; what
    /// would raise it isn't found).
    pub count: u32,
    /// A hash of its name.
    pub hash: u32,
    /// Its name's offset in `scmasterdbg.dat`.
    pub name: u32,
}

pub fn parse_master(data: &[u8]) -> Result<Vec<MasterEntry>> {
    let mut r = Reader::new(data, FORMAT);
    let n = r.u32_le()? as usize;
    if n > data.len() / 12 {
        return Err(bad(FORMAT, format!("{n} scripts in {} bytes", data.len())));
    }
    (0..n).map(|_| Ok(MasterEntry { count: r.u32_le()?, hash: r.u32_le()?, name: r.u32_le()? })).collect()
}

/// The scripts' names from `scmasterdbg.dat` (`race\ra_sga_ara1` …).
pub fn master_names(entries: &[MasterEntry], dbg: &[u8]) -> Vec<String> {
    entries
        .iter()
        .map(|e| {
            let s = dbg.get(e.name as usize..).unwrap_or_default();
            let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
            String::from_utf8_lossy(&s[..end]).into_owned()
        })
        .collect()
}

/// A script a situation may play: its index in `scmaster.dat` and, per
/// role, the characters it is made for (bit k character k; 0 any).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Candidate {
    pub script: u32,
    pub cast: [u16; 21],
}

/// An event's choice table (`scfilter<event>.dat`, parsed by
/// `scriptengine_filter_loaded` `0x27B3D8`): per situation its candidates.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Filter {
    pub situations: Vec<Vec<Candidate>>,
}

pub fn parse_filter(data: &[u8]) -> Result<Filter> {
    let mut r = Reader::new(data, FORMAT);
    let n = r.u32_le()? as usize;
    if n > data.len() / 8 {
        return Err(bad(FORMAT, format!("{n} situations in {} bytes", data.len())));
    }
    let heads: Vec<(usize, usize)> = (0..n).map(|_| Ok((r.u32_le()? as usize, r.u32_le()? as usize))).collect::<Result<_>>()?;
    let mut situations = Vec::with_capacity(n);
    for (count, at) in heads {
        let mut list = Vec::with_capacity(count.min(64));
        for k in 0..count {
            r.seek(at + 0x30 * k)?;
            let script = r.u32_le()?;
            let mut cast = [0u16; 21];
            for c in &mut cast {
                *c = r.u16_le()?;
            }
            list.push(Candidate { script, cast });
        }
        situations.push(list);
    }
    Ok(Filter { situations })
}

/// A screen transition a script asks for at its start or its end (the
/// header's `+0x08` and `+0x10`): the wipe's kind (0 none, 1 a plain colour,
/// 2–6 wipes, 7 another sort, 8 none) and colour (0 black, 1 white), and its
/// fade in, hold and fade out in frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Transition {
    pub kind: u8,
    pub colour: u8,
    pub fade_in: i16,
    pub hold: i16,
    pub fade_out: i16,
}

impl Transition {
    /// Whether it lasts at all (in + hold + out > 0).
    pub fn lasts(&self) -> bool {
        i32::from(self.fade_in) + i32::from(self.hold) + i32::from(self.fade_out) > 0
    }
}

/// The script header's extension (`+0x0C`, 0x20 bytes; `0x274960`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Header {
    /// `+0x00`: 0 when the script's places and handlers are the race
    /// event's location's, else the engine's own (`0x27BD98`'s byte).
    pub own: u8,
    pub start: Transition,
    pub end: Transition,
    /// `+0x18`: the script's index in `scmaster.dat`.
    pub id: u32,
}

/// A curve's key: from `time` (frames) the value is the cubic
/// ((a t + b) t + c) t + d in the frames since (`0x272298`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CurveKey {
    pub time: u16,
    pub coeffs: [f32; 4],
}

impl CurveKey {
    /// The value `t` frames after the key (`0x272298`: d itself at 0).
    pub fn at(&self, t: f32) -> f32 {
        let [a, b, c, d] = self.coeffs;
        if t == 0.0 { d } else { ((a * t + b) * t + c) * t + d }
    }
}

/// A clip's key (kind 1, cached in 0x24 bytes, `0x273588`): live from
/// `start` to `end`, its `value` (an anim clip, a sound), a time that starts
/// at `time` and runs at `rate` a frame, and a word.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClipKey {
    pub slot: u16,
    pub start: u16,
    pub end: u16,
    pub value: u32,
    pub time: i32,
    pub rate: f32,
    pub word: u32,
    pub extra: Vec<u8>,
}

/// An interval's key (kind 2, cached in 0x1C bytes, `0x272DE8`): live from
/// `start` to `end`, its `value` and a `length` (frames).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IntervalKey {
    pub slot: u16,
    pub start: u16,
    pub end: u16,
    pub value: u32,
    pub length: u32,
    pub extra: Vec<u8>,
}

/// An event's key (kind 3, cached in 8 bytes, `0x273140`): fired at `time`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EventKey {
    pub time: u16,
    pub value: u32,
    pub extra: Vec<u8>,
}

/// A track (`u16` kind, `u16` size, then its data; `0x2737D0`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Track {
    /// Kind 0 (`0x2722E0`, vtable `0x481380`): a float curve.
    Curve(Vec<CurveKey>),
    /// Kind 1 (`0x2731D0`, vtable `0x481260`).
    Clips(Vec<ClipKey>),
    /// Kind 2 (`0x272A90`, vtable `0x481320`).
    Intervals(Vec<IntervalKey>),
    /// Kind 3 (`0x272EA8`, vtable `0x4812C0`).
    Events(Vec<EventKey>),
}

/// An object: its header (`u16` header size, `u8` track count, `u8` type,
/// `u32` length in frames, then the type's own bytes) and tracks.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Object {
    /// 0 manual camera, 1 target camera, 2 subject camera, 3 algorithmic
    /// camera, 4 the director, 5 a rider, 7 the cue list.
    pub kind: u8,
    /// Frames (`0x274070`); the script lasts as long as its longest object.
    pub length: u32,
    /// The type's own bytes (`+0x08` of the header; `0x27BDC0` …).
    pub ext: Vec<u8>,
    pub tracks: Vec<Track>,
}

/// A script (`.isb`): u8 1, u8 the object count, u16 the header's size, a
/// hash and the file's size, then the [`Header`] when the header is longer
/// than 12 bytes; then the objects, each a record (u32 its size, u32 1, u32
/// the offset of its header within it).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Script {
    pub hash: u32,
    pub header: Option<Header>,
    pub objects: Vec<Object>,
}

impl Script {
    /// Its length in frames (`0x274998`): its longest object's.
    pub fn length(&self) -> u32 {
        self.objects.iter().map(|o| o.length).max().unwrap_or(0)
    }
}

fn transition(b: &[u8]) -> Transition {
    let s = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
    Transition { kind: b[0], colour: b[1], fade_in: s(2), hold: s(4), fade_out: s(6) }
}

pub fn parse_script(data: &[u8]) -> Result<Script> {
    let mut r = Reader::new(data, FORMAT);
    let _version = r.u8()?;
    let objects = r.u8()? as usize;
    let header_size = r.u16_le()? as usize;
    let hash = r.u32_le()?;
    let _size = r.u32_le()?;
    let header = if header_size > 12 {
        let b = r.bytes(0x20)?;
        Some(Header { own: b[0], start: transition(&b[8..16]), end: transition(&b[16..24]), id: u32::from_le_bytes([b[24], b[25], b[26], b[27]]) })
    } else {
        None
    };
    let mut at = header_size;
    let mut list = Vec::with_capacity(objects);
    for _ in 0..objects {
        r.seek(at)?;
        let size = r.u32_le()? as usize;
        let _one = r.u32_le()?;
        let head = at + r.u32_le()? as usize;
        r.seek(head)?;
        let head_size = r.u16_le()? as usize;
        let tracks = r.u8()? as usize;
        let kind = r.u8()?;
        let length = r.u32_le()?;
        let ext = r.bytes(head_size.saturating_sub(8))?.to_vec();
        let mut ts = Vec::with_capacity(tracks);
        let mut t = head + head_size;
        for _ in 0..tracks {
            r.seek(t)?;
            let tk = r.u16_le()?;
            let size = r.u16_le()? as usize;
            ts.push(track(tk, r.bytes(size)?)?);
            t += 4 + size;
        }
        list.push(Object { kind, length, ext, tracks: ts });
        if size == 0 {
            return Err(bad(FORMAT, "an object of size 0"));
        }
        at += size;
    }
    Ok(Script { hash, header, objects: list })
}

fn track(kind: u16, d: &[u8]) -> Result<Track> {
    let mut r = Reader::new(d, FORMAT);
    match kind {
        0 => {
            let n = r.u32_le()? as usize;
            let mut keys = Vec::with_capacity(n.min(256));
            let mut at = 4;
            for _ in 0..n {
                r.seek(at)?;
                let size = r.u16_le()? as usize;
                let time = r.u16_le()?;
                let coeffs = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
                keys.push(CurveKey { time, coeffs });
                if size < 0x14 {
                    return Err(bad(FORMAT, format!("a curve key of {size} bytes")));
                }
                at += size;
            }
            Ok(Track::Curve(keys))
        }
        1..=3 => {
            let n = r.u16_le()? as usize;
            let _cache = r.u16_le()?;
            let mut at = 4;
            let mut clips = Vec::new();
            let mut intervals = Vec::new();
            let mut events = Vec::new();
            for _ in 0..n {
                r.seek(at)?;
                let size = r.u16_le()? as usize;
                match kind {
                    1 => {
                        let (slot, start, end) = (r.u16_le()?, r.u16_le()?, r.u16_le()?);
                        let (value, time, rate, word) = (r.u32_le()?, r.u32_le()? as i32, r.f32_le()?, r.u32_le()?);
                        let extra = d.get(at + 0x18..at + size).unwrap_or_default().to_vec();
                        clips.push(ClipKey { slot, start, end, value, time, rate, word, extra });
                    }
                    2 => {
                        let (slot, start, end) = (r.u16_le()?, r.u16_le()?, r.u16_le()?);
                        let (value, length) = (r.u32_le()?, r.u32_le()?);
                        let extra = d.get(at + 0x10..at + size).unwrap_or_default().to_vec();
                        intervals.push(IntervalKey { slot, start, end, value, length, extra });
                    }
                    _ => {
                        let time = r.u16_le()?;
                        let value = r.u32_le()?;
                        let extra = d.get(at + 8..at + size).unwrap_or_default().to_vec();
                        events.push(EventKey { time, value, extra });
                    }
                }
                if size < 8 {
                    return Err(bad(FORMAT, format!("a key of {size} bytes")));
                }
                at += size;
            }
            Ok(match kind {
                1 => Track::Clips(clips),
                2 => Track::Intervals(intervals),
                _ => Track::Events(events),
            })
        }
        _ => Err(bad(FORMAT, format!("track kind {kind}"))),
    }
}

/// A camera's own bytes (types 0–2, `0x27BDC0`, `0x27BFD0`, `0x27C1E0`):
/// the near and far planes it asks for, a place and turn (degrees) in its
/// reference's frame, the reference (`0x279E00`'s kind) and its number,
/// which the director's keys name it by.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CameraExt {
    pub near: f32,
    pub far: f32,
    pub offset: [f32; 3],
    /// Yaw, pitch and roll (`+0x14`, `+0x18`, `+0x1C`), degrees.
    pub turn: [f32; 3],
    pub reference: u8,
    pub number: u8,
}

impl CameraExt {
    pub fn parse(ext: &[u8]) -> Option<CameraExt> {
        let f = |i: usize| Some(f32::from_le_bytes(ext.get(i..i + 4)?.try_into().ok()?));
        Some(CameraExt {
            near: f(0)?,
            far: f(4)?,
            offset: [f(8)?, f(0xC)?, f(0x10)?],
            turn: [f(0x14)?, f(0x18)?, f(0x1C)?],
            reference: *ext.get(0x20)?,
            number: *ext.get(0x21)?,
        })
    }
}

/// A rider's own bytes (type 5, 0x20; `actor_ext` `0x27C680`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActorExt {
    /// Its role in the cast plus 1 (0 any rider; `0x280288`).
    pub role: u8,
    /// Its reference (`nis_reference_frame` `0x279E00`).
    pub reference: u8,
    /// The characters it is made for (bit k character k; 0 any).
    pub characters: u16,
    /// `+0x04`–`+0x07` (`rider_reset_for_run` `0x123640`): `+0x04` into
    /// `Rider+0xAD0`, `+0x06` the worn items' parts hidden, `+0x07` into
    /// `Rider+0xAFC` (the velocity from the hips' motion).
    pub flags: [u8; 4],
    pub offset: [f32; 3],
    /// Yaw, pitch and roll (`+0x14`, `+0x18`, `+0x1C`), degrees.
    pub turn: [f32; 3],
}

impl ActorExt {
    pub fn parse(ext: &[u8]) -> Option<ActorExt> {
        let f = |i: usize| Some(f32::from_le_bytes(ext.get(i..i + 4)?.try_into().ok()?));
        Some(ActorExt {
            role: *ext.first()?,
            reference: *ext.get(1)?,
            characters: u16::from_le_bytes(ext.get(2..4)?.try_into().ok()?),
            flags: ext.get(4..8)?.try_into().ok()?,
            offset: [f(8)?, f(0xC)?, f(0x10)?],
            turn: [f(0x14)?, f(0x18)?, f(0x1C)?],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le32(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    /// A script of one object with one curve and one interval.
    fn sample() -> Vec<u8> {
        let mut obj = Vec::new();
        // The object's record: size, 1, header offset 12.
        let mut head = Vec::new();
        head.extend_from_slice(&8u16.to_le_bytes());
        head.push(2);
        head.push(4);
        head.extend_from_slice(&le32(60));
        // A curve of one key at frame 0: 150.
        let mut curve = Vec::new();
        curve.extend_from_slice(&le32(1));
        curve.extend_from_slice(&0x14u16.to_le_bytes());
        curve.extend_from_slice(&0u16.to_le_bytes());
        for f in [0.0f32, 0.0, 0.0, 150.0] {
            curve.extend_from_slice(&f.to_le_bytes());
        }
        // An interval from 0 to 60, value 1, then an extra byte 8.
        let mut iv = Vec::new();
        iv.extend_from_slice(&1u16.to_le_bytes());
        iv.extend_from_slice(&2u16.to_le_bytes());
        iv.extend_from_slice(&0x18u16.to_le_bytes());
        for v in [0u16, 0, 60] {
            iv.extend_from_slice(&v.to_le_bytes());
        }
        iv.extend_from_slice(&le32(1));
        iv.extend_from_slice(&le32(0));
        iv.extend_from_slice(&[8, 0, 0, 0, 0, 0, 0, 0]);
        let mut body = head;
        for (k, t) in [(0u16, curve), (2u16, iv)] {
            body.extend_from_slice(&k.to_le_bytes());
            body.extend_from_slice(&(t.len() as u16).to_le_bytes());
            body.extend_from_slice(&t);
        }
        obj.extend_from_slice(&le32(12 + body.len() as u32));
        obj.extend_from_slice(&le32(1));
        obj.extend_from_slice(&le32(12));
        obj.extend_from_slice(&body);
        let mut f = vec![1, 1];
        f.extend_from_slice(&12u16.to_le_bytes());
        f.extend_from_slice(&le32(0xABCD));
        f.extend_from_slice(&le32(0));
        f.extend_from_slice(&obj);
        f
    }

    #[test]
    fn a_script_parses_to_its_objects_and_tracks() {
        let s = parse_script(&sample()).unwrap();
        assert_eq!((s.hash, s.header, s.objects.len(), s.length()), (0xABCD, None, 1, 60));
        let o = &s.objects[0];
        assert_eq!((o.kind, o.length, o.ext.len()), (4, 60, 0));
        assert_eq!(o.tracks[0], Track::Curve(vec![CurveKey { time: 0, coeffs: [0.0, 0.0, 0.0, 150.0] }]));
        assert_eq!(o.tracks[1], Track::Intervals(vec![IntervalKey { slot: 0, start: 0, end: 60, value: 1, length: 0, extra: vec![8, 0, 0, 0, 0, 0, 0, 0] }]));
    }

    #[test]
    fn a_curve_key_is_a_cubic_from_its_time() {
        let k = CurveKey { time: 10, coeffs: [1.0, -2.0, 3.0, 4.0] };
        assert_eq!(k.at(0.0), 4.0);
        assert_eq!(k.at(2.0), ((2.0 - 2.0) * 2.0 + 3.0) * 2.0 + 4.0);
    }
}
