//! The sample codecs of SSX 3's EA audio: EA-XA ADPCM (v1, and v2 with its
//! raw PCM frames), EA MicroTalk (revision 3, with its PCM patches), PS-ADPCM
//! and signed 8-bit PCM, for bank sounds (`BNKl`, flat data) and block
//! streams (`SCHl` … `SCEl`: speech lines, the music's parts, a movie's
//! audio). Spec and survey: `docs/formats/ea-audio.md`, *Codecs*.
//!
//! Each decoder gives the samples vgmstream gives (the port's reference:
//! `ssx3-extract audio`'s WAVs), checked sample for sample over the disc by
//! `tests/ea_codec.rs`. Block streams decode a block at a time
//! ([`SchlDecoder`]), so a long song needn't be held decoded.

use std::collections::BTreeMap;

use crate::ea_audio::Stream;
use crate::{Result, bad};

const FORMAT: &str = "EA audio codec";

/// What a stream's samples are coded in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Codec {
    /// EA-XA ADPCM, the first revision: 15-byte frames of 28 samples, each
    /// channel its own run (a bank's `0xA0` = 10, or a `PT` stream's).
    EaXa,
    /// EA-XA's second revision: the same frames without the rounding, and
    /// 61-byte raw frames (`0xEE`) among them (the movies' `GSTR` streams).
    EaXaV2,
    /// EA MicroTalk 10:1, revision 3 (`0xA0` = 4): 432-sample frames, each
    /// after a byte that says whether raw samples patch it.
    MicroTalk,
    /// PlayStation ADPCM (no `0xA0` in a version 3 patch): 16-byte frames of 28.
    PsAdpcm,
    /// Signed 8-bit PCM (`0xA0` = 9).
    Pcm8,
}

/// A stream's format from its tags: `0xA0` the codec, `0x80` the header's
/// version, `generic` for a `GSTR` header (the movies'), else `PT`.
pub fn codec(tags: &BTreeMap<u8, u32>, generic: bool) -> Result<Codec> {
    Ok(match (tags.get(&0xA0).copied(), generic) {
        (None, true) => Codec::EaXaV2,
        (Some(10), true) => Codec::EaXaV2,
        (Some(10), false) => Codec::EaXa,
        (Some(4), _) => Codec::MicroTalk,
        (Some(9), _) => Codec::Pcm8,
        (None, false) if tags.get(&0x80).copied().unwrap_or(0) >= 3 => Codec::PsAdpcm,
        (c, _) => return Err(bad(FORMAT, format!("codec {c:?} (version {:?})", tags.get(&0x80)))),
    })
}

/// Decoded samples: interleaved 16-bit frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sound {
    pub channels: usize,
    pub rate: u32,
    pub samples: Vec<i16>,
}

impl Sound {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }
}

fn clamp16(v: i32) -> i16 {
    v.clamp(-32768, 32767) as i16
}

// ---------------------------------------------------------------- EA-XA

/// The predictor's coefficient pairs (× 1/256), by the frame byte's high nibble.
const XA_COEFS: [(i32, i32); 4] = [(0, 0), (240, 0), (460, -208), (392, -220)];

/// One channel's EA-XA predictor.
#[derive(Debug, Clone, Copy, Default)]
struct Xa {
    h1: i32,
    h2: i32,
}

impl Xa {
    /// Up to 28 samples of the frame at `data[..]` into `out` (every
    /// `stride`th), skipping the first `skip`; the frame's size.
    fn frame(&mut self, data: &[u8], v2: bool, skip: usize, count: usize, out: &mut [i16], stride: usize) -> usize {
        let at = |i: usize| data.get(i).copied().unwrap_or(0);
        let info = at(0);
        if v2 && info == 0xEE {
            let be = |i: usize| i32::from(i16::from_be_bytes([at(i), at(i + 1)]));
            self.h1 = be(1);
            self.h2 = be(3);
            for (k, i) in (skip..skip + count).enumerate() {
                out[k * stride] = be(5 + 2 * i) as i16;
            }
            return 61;
        }
        let (c1, c2) = XA_COEFS[usize::from(info >> 4) & 3];
        let shift = u32::from(info & 0x0F) + 8;
        let round = if v2 { 0 } else { 0x80 };
        let mut k = 0;
        for i in 0..28 {
            let byte = at(1 + i / 2);
            let nibble = if i & 1 == 0 { byte >> 4 } else { byte & 0x0F };
            let s = ((i32::from(nibble) << 28) >> shift) + c1 * self.h1 + c2 * self.h2 + round;
            let s = i32::from(clamp16(s >> 8));
            self.h2 = self.h1;
            self.h1 = s;
            if i >= skip && i < skip + count {
                out[k * stride] = s as i16;
                k += 1;
            }
        }
        15
    }
}

// ---------------------------------------------------------------- PS-ADPCM

const PS_COEFS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

#[derive(Debug, Clone, Copy, Default)]
struct Ps {
    h1: i32,
    h2: i32,
}

impl Ps {
    fn frame(&mut self, f: &[u8], out: &mut Vec<i16>) {
        let at = |i: usize| f.get(i).copied().unwrap_or(0);
        let (c1, c2) = PS_COEFS.get(usize::from(at(0) >> 4)).copied().unwrap_or((0, 0));
        let mut shift = u32::from(at(0) & 0x0F);
        if shift > 12 {
            shift = 9;
        }
        for i in 0..28 {
            let byte = at(2 + i / 2);
            let nibble = if i & 1 == 0 { byte & 0x0F } else { byte >> 4 };
            let s = i32::from(((u16::from(nibble) << 12) as i16) >> shift) + ((c1 * self.h1 + c2 * self.h2) >> 6);
            // The predictor keeps the sample before the clamp (vgmstream's).
            self.h2 = self.h1;
            self.h1 = s;
            out.push(clamp16(s));
        }
    }
}

// ---------------------------------------------------------------- MicroTalk

/// The reflection coefficients a frame's indices pick (the game's table,
/// `0x44E4E8`).
#[rustfmt::skip]
#[allow(clippy::excessive_precision)]
const UTK_RC: [f32; 64] = [
    0.0, -0.996_775_98, -0.990_327, -0.983_879_03, -0.977_431, -0.970_982, -0.964_533_98, -0.958_085, -0.951_637_03,
    -0.930_754, -0.904_96, -0.879_167, -0.853_373, -0.827_579, -0.801_786, -0.775_991_98, -0.750_198, -0.724_405,
    -0.698_611, -0.670_635, -0.619_048, -0.567_46, -0.515_873, -0.464_286, -0.412_698, -0.361_110_99, -0.309_524,
    -0.257_937, -0.206_349, -0.154_762, -0.103_175, -0.051_587, 0.0, 0.051_587, 0.103_175, 0.154_762, 0.206_349,
    0.257_937, 0.309_524, 0.361_110_99, 0.412_698, 0.464_286, 0.515_873, 0.567_46, 0.619_048, 0.670_635, 0.698_611,
    0.724_405, 0.750_198, 0.775_991_98, 0.801_786, 0.827_579, 0.853_373, 0.879_167, 0.904_96, 0.930_754,
    0.951_637_03, 0.958_085, 0.964_533_98, 0.970_982, 0.977_431, 0.983_879_03, 0.990_327, 0.996_775_98,
];

/// The pulse codes' commands: the next model, the code's length in bits,
/// the pulse (`0x44E7E8`). Commands 0 and 1 escape to a pulse of 7 or more,
/// 2 and 3 to a run of zeros.
#[rustfmt::skip]
const UTK_COMMANDS: [(usize, u32, f32); 29] = [
    (1, 8, 0.0), (1, 7, 0.0), (0, 8, 0.0), (0, 7, 0.0), (0, 2, 0.0), (0, 2, -1.0), (0, 2, 1.0), (0, 3, -1.0),
    (0, 3, 1.0), (1, 4, -2.0), (1, 4, 2.0), (1, 3, -2.0), (1, 3, 2.0), (1, 5, -3.0), (1, 5, 3.0), (1, 4, -3.0),
    (1, 4, 3.0), (1, 6, -4.0), (1, 6, 4.0), (1, 5, -4.0), (1, 5, 4.0), (1, 7, -5.0), (1, 7, 5.0), (1, 6, -5.0),
    (1, 6, 5.0), (1, 8, -6.0), (1, 8, 6.0), (1, 7, -6.0), (1, 7, 6.0),
];

/// The command for the next eight bits, by model: the game's two 256-entry
/// tables (`0x44E5E8`), rebuilt from [`UTK_CODES`] (a prefix code: the low
/// `len` bits of the eight pick a command).
const UTK_TABLE: [[u8; 256]; 2] = {
    let mut t = [[0u8; 256]; 2];
    let mut m = 0;
    while m < 2 {
        let mut i = 0;
        while i < 256 {
            let mut k = 0;
            while k < UTK_CODES[m].len() {
                let (code, len, cmd) = UTK_CODES[m][k];
                if i as u32 & ((1 << len) - 1) == code {
                    t[m][i] = cmd as u8;
                }
                k += 1;
            }
            i += 1;
        }
        m += 1;
    }
    t
};

fn utk_command(model: usize, bits: u32) -> usize {
    usize::from(UTK_TABLE[model][(bits & 0xFF) as usize])
}

/// Each model's codes (value of the low `len` bits, `len`, the command),
/// read off the game's 256-entry tables.
#[rustfmt::skip]
const UTK_CODES: [&[(u32, u32, usize)]; 2] = [
    &[
        (0b00, 2, 4), (0b01, 2, 6), (0b10, 2, 5),
        (0b0011, 4, 9), (0b1011, 4, 10),
        (0b00111, 5, 13), (0b10111, 5, 14),
        (0b001111, 6, 17), (0b101111, 6, 18),
        (0b0011111, 7, 21), (0b1011111, 7, 22),
        (0b00111111, 8, 25), (0b10111111, 8, 26), (0b01111111, 8, 0), (0b11111111, 8, 2),
    ],
    &[
        (0b00, 2, 4), (0b001, 3, 11), (0b101, 3, 12), (0b010, 3, 7), (0b110, 3, 8),
        (0b0011, 4, 15), (0b1011, 4, 16),
        (0b00111, 5, 19), (0b10111, 5, 20),
        (0b001111, 6, 23), (0b101111, 6, 24),
        (0b0011111, 7, 27), (0b1011111, 7, 28), (0b0111111, 7, 1), (0b1111111, 7, 3),
    ],
];

/// MicroTalk's bit reader: least significant bit first, a byte ahead.
#[derive(Debug, Clone, Default)]
struct Bits {
    pos: usize,
    value: u32,
    count: u32,
}

impl Bits {
    fn start(data: &[u8], pos: usize) -> Bits {
        Bits { pos: pos + 1, value: u32::from(data.get(pos).copied().unwrap_or(0)), count: 8 }
    }
    fn peek8(&self) -> u32 {
        self.value & 0xFF
    }
    fn read(&mut self, data: &[u8], n: u32) -> u32 {
        let v = self.value & ((1 << n) - 1);
        self.value >>= n;
        self.count -= n;
        if self.count < 8 {
            self.value |= u32::from(data.get(self.pos).copied().unwrap_or(0)) << self.count;
            self.pos += 1;
            self.count += 8;
        }
        v
    }
}

/// One channel's MicroTalk decoder. Its state is one run of floats, as
/// in the game's decoder (`0x3CD240`: the gains at `+0x14`, the reflection
/// coefficients `+0x114`, the synthesis filter's history `+0x144`, the
/// adaptive codebook `+0x174`, the frame `+0x684`): a pitch lag above 216
/// reaches back past the codebook into the history and the coefficients,
/// and one below 108 into the frame being made.
#[derive(Debug, Clone)]
struct Utk {
    reduced_bw: bool,
    multipulse_thresh: u32,
    m: [f32; FRAME + 432],
}

const GAINS: usize = 0;
const RC: usize = 64;
const SYNTH: usize = 76;
const ADAPT: usize = 88;
const FRAME: usize = 412;

impl Default for Utk {
    fn default() -> Self {
        Utk { reduced_bw: false, multipulse_thresh: 0, m: [0.0; FRAME + 432] }
    }
}

impl Utk {
    fn header(&mut self, d: &[u8], b: &mut Bits) {
        *self = Utk::default();
        // The first bit says whether the excitation is coded at half
        // bandwidth; every sound on the disc is, and vgmstream decodes all
        // of them so whatever the bit (32 banks' sounds clear it, and only
        // the half-band reading parses their frames to where their raw
        // samples start).
        let _ = b.read(d, 1);
        self.reduced_bw = true;
        self.multipulse_thresh = 32 - b.read(d, 4);
        self.m[GAINS] = 8.0 * (1 + b.read(d, 4)) as f32;
        let n6 = b.read(d, 6);
        let m = 1.04 + n6 as f32 * 0.001;
        for i in 1..64 {
            self.m[GAINS + i] = self.m[GAINS + i - 1] * m;
        }
    }

    fn excitation(d: &[u8], b: &mut Bits, multipulse: bool, out: &mut [f32], start: usize, stride: usize) {
        let mut i = 0;
        if multipulse {
            let mut model = 0;
            while i < 108 {
                let cmd = utk_command(model, b.peek8());
                let (next, len, pulse) = UTK_COMMANDS[cmd];
                model = next;
                b.read(d, len);
                if cmd > 3 {
                    out[start + i] = pulse;
                    i += stride;
                } else if cmd > 1 {
                    let mut count = 7 + b.read(d, 6) as usize;
                    if i + count * stride > 108 {
                        count = (108 - i) / stride;
                    }
                    for _ in 0..count {
                        out[start + i] = 0.0;
                        i += stride;
                    }
                } else {
                    let mut x = 7;
                    while b.read(d, 1) == 1 {
                        x += 1;
                    }
                    if b.read(d, 1) != 1 {
                        x = -x;
                    }
                    out[start + i] = x as f32;
                    i += stride;
                }
            }
        } else {
            while i < 108 {
                out[start + i] = if b.read(d, 1) == 0 {
                    0.0
                } else if b.read(d, 1) == 0 {
                    -2.0
                } else {
                    2.0
                };
                i += stride;
            }
        }
    }

    fn lpc(&self) -> [f32; 12] {
        let rc = &self.m[RC..RC + 12];
        let mut lpc = [0.0f32; 12];
        let mut t1 = [0.0f32; 12];
        let mut t2 = [0.0f32; 12];
        t2[1..12].copy_from_slice(&rc[0..11]);
        t2[0] = 1.0;
        for i in 0..12 {
            let mut x = -(t2[11] * rc[11]);
            for j in (0..11).rev() {
                x -= t2[j] * rc[j];
                t2[j + 1] = x * rc[j] + t2[j];
            }
            t1[i] = x;
            t2[0] = x;
            for j in 0..i {
                x -= t1[i - 1 - j] * lpc[j];
            }
            lpc[i] = x;
        }
        lpc
    }

    fn synthesis(&mut self, offset: usize, blocks: usize) {
        let lpc = self.lpc();
        let mut p = FRAME + offset;
        for _ in 0..blocks {
            for j in 0..12 {
                // The history is a ring of 12, newest at 11 − j.
                let mut x = self.m[p];
                for (k, l) in lpc.iter().enumerate() {
                    x += l * self.m[SYNTH + (k + 12 - j) % 12];
                }
                self.m[SYNTH + 11 - j] = x;
                self.m[p] = x;
                p += 1;
            }
        }
    }

    /// One frame (432 samples, in `buf[324..]`).
    fn frame(&mut self, d: &[u8], b: &mut Bits) {
        let mut exc = [0.0f32; 5 + 108 + 5];
        let mut delta = [0.0f32; 12];
        let mut multipulse = false;
        for (i, dl) in delta.iter_mut().enumerate() {
            let idx = if i == 0 {
                let idx = b.read(d, 6);
                multipulse = idx < self.multipulse_thresh;
                idx
            } else if i < 4 {
                b.read(d, 6)
            } else {
                16 + b.read(d, 5)
            };
            *dl = (UTK_RC[idx as usize] - self.m[RC + i]) * 0.25;
        }
        for i in 0..4 {
            let lag = b.read(d, 8) as usize;
            let pg = b.read(d, 4) as f32;
            // × 1/15 as a float, as vgmstream (and the game, `0x3CD3C8`) has it.
            let pitch_gain = pg * 0.066_666_67;
            let mut fixed_gain = self.m[GAINS + b.read(d, 6) as usize];
            if !self.reduced_bw {
                Utk::excitation(d, b, multipulse, &mut exc, 5, 1);
            } else {
                let align = b.read(d, 1) as usize;
                let zero = b.read(d, 1) == 1;
                Utk::excitation(d, b, multipulse, &mut exc, 5 + align, 2);
                let other = 5 + (1 - align);
                if zero {
                    for j in 0..54 {
                        exc[other + 2 * j] = 0.0;
                    }
                } else {
                    for j in (0..108).step_by(2) {
                        let p = other + j;
                        // Grouped as vgmstream sums it (the order decides the
                        // last bit).
                        exc[p] = ((exc[p - 5] + exc[p + 5]) * 0.018_032_68 - (exc[p - 3] * 0.114_591_56 + exc[p + 3] * 0.114_591_56)) + (exc[p - 1] * 0.597_385_94 + exc[p + 1] * 0.597_385_94);
                    }
                    fixed_gain *= 0.5;
                }
            }
            for j in 0..108 {
                self.m[FRAME + 108 * i + j] = fixed_gain * exc[5 + j] + pitch_gain * self.m[ADAPT + 108 * i + 216 + j - lag];
            }
        }
        self.m.copy_within(FRAME + 108..FRAME + 432, ADAPT);
        for i in 0..4 {
            for (r, dl) in self.m[RC..RC + 12].iter_mut().zip(&delta) {
                *r += dl;
            }
            self.synthesis(12 * i, if i < 3 { 1 } else { 33 });
        }
    }

    fn sample(x: f32) -> i16 {
        let r = if x >= 0.0 { x + 0.5 } else { x - 0.5 };
        // A float past an int's range (or NaN) truncates to the x86's
        // "indefinite" integer, i32::MIN, as vgmstream's C cast does.
        let i = if (-2_147_483_648.0..2_147_483_648.0).contains(&r) { r as i32 } else { i32::MIN };
        i.clamp(-32768, 32767) as i16
    }
}

/// A MicroTalk channel being decoded from a run of revision-3 frames.
#[derive(Debug, Clone, Default)]
struct UtkRun {
    utk: Utk,
    bits: Bits,
    /// Raw samples patch the frame being decoded.
    pcm: bool,
    skip_pcm: bool,
    /// A block stream's run has read its header (in its first block).
    started: bool,
    /// The frames one bit stream (a block stream's), not each after a
    /// marker byte and byte-aligned, raw samples after it (a bank's).
    continuous: bool,
}

impl UtkRun {
    /// From the first frame's marker at `pos`, the header read when `header`.
    fn start(&mut self, d: &[u8], pos: usize, header: bool) {
        self.pcm = d.get(pos) == Some(&0xEE);
        self.bits = Bits::start(d, pos + 1);
        if header {
            let mut b = std::mem::take(&mut self.bits);
            self.utk.header(d, &mut b);
            self.bits = b;
        }
    }

    /// A new run from the next frame's marker, its header read again.
    fn restart(&mut self, d: &[u8]) {
        let marker = self.bits.pos - 2;
        self.start(d, marker, true);
    }

    /// The next frame's 432 samples into `out`.
    fn frame(&mut self, d: &[u8], out: &mut [i16; 432]) {
        let mut b = std::mem::take(&mut self.bits);
        self.utk.frame(d, &mut b);
        if self.continuous {
            self.bits = b;
            for (o, &x) in out.iter_mut().zip(&self.utk.m[FRAME..]) {
                *o = Utk::sample(x);
            }
            return;
        }
        // The byte the reader holds ahead is unread; the frame ends there.
        let mut p = b.pos - 1;
        if self.pcm {
            let be = |i: usize| i16::from_be_bytes([d.get(i).copied().unwrap_or(0), d.get(i + 1).copied().unwrap_or(0)]);
            let offset = be(p) as usize;
            let count = be(p + 2).max(0) as usize;
            for k in 0..count {
                if let Some(s) = self.utk.m.get_mut(FRAME + offset + k).filter(|_| !self.skip_pcm) {
                    *s = f32::from(be(p + 4 + 2 * k));
                }
            }
            p += 4 + 2 * count;
        }
        self.pcm = d.get(p) == Some(&0xEE);
        self.skip_pcm = false;
        self.bits = Bits::start(d, p + 1);
        for (o, &x) in out.iter_mut().zip(&self.utk.m[FRAME..]) {
            *o = Utk::sample(x);
        }
    }
}

// ---------------------------------------------------------------- banks

/// A bank sound's samples: `bank` the whole bank's bytes, `stream` its
/// region's stream tags (`0x88` the first channel's data from the bank's
/// start, `0x89`… the others'; `0x85` the samples per channel).
pub fn decode_bank(bank: &[u8], stream: &Stream) -> Result<Sound> {
    let codec = codec(&stream.tags, false)?;
    let channels = stream.channels() as usize;
    let frames = stream.samples() as usize;
    let first = *stream.tags.get(&0x88).ok_or_else(|| bad(FORMAT, "no data offset"))? as usize;
    let mut offsets = vec![first];
    for c in 1..channels {
        let tag = 0x88 + c as u8;
        offsets.push(match stream.tags.get(&tag) {
            Some(&o) => o as usize,
            None => return Err(bad(FORMAT, format!("no offset for channel {c}"))),
        });
    }
    let mut samples = vec![0i16; frames * channels];
    for (c, &start) in offsets.iter().enumerate() {
        let d = bank.get(start..).ok_or_else(|| bad(FORMAT, "data past the bank's end"))?;
        let mut mono = Vec::with_capacity(frames + 432);
        match codec {
            Codec::EaXa | Codec::EaXaV2 => {
                let mut xa = Xa::default();
                let mut pos = 0;
                let mut buf = [0i16; 28];
                while mono.len() < frames {
                    pos += xa.frame(&d[pos.min(d.len())..], codec == Codec::EaXaV2, 0, 28, &mut buf, 1);
                    mono.extend_from_slice(&buf);
                }
            }
            Codec::MicroTalk => {
                // A looped sound's loop starts a run of its own: the frame
                // holding the loop's first sample is patched with raw samples
                // up to it, and a new run (its header read again, the state
                // reset) follows, its first sample that one.
                let mut restart = stream.tags.get(&0x86).map(|&s| s as usize).filter(|&s| s > 0);
                let mut run = UtkRun::default();
                run.start(d, 0, true);
                // A loop in the first frame: vgmstream leaves that frame's raw samples
                // out (the world banks' sounds then match it to the sample).
                run.skip_pcm = restart.is_some_and(|s| s <= 432);
                let mut buf = [0i16; 432];
                while mono.len() < frames {
                    let at = mono.len();
                    run.frame(d, &mut buf);
                    mono.extend_from_slice(&buf);
                    if let Some(s) = restart.filter(|&s| s > at && s <= at + 432) {
                        mono.truncate(s);
                        run.restart(d);
                        restart = None;
                    }
                }
            }
            Codec::PsAdpcm => {
                let mut ps = Ps::default();
                let mut pos = 0;
                while mono.len() < frames {
                    ps.frame(&d[pos.min(d.len())..], &mut mono);
                    pos += 16;
                }
            }
            // After a 16-byte header of its own (the codec, the loop, the length).
            Codec::Pcm8 => mono.extend((0..frames).map(|i| i16::from(d.get(0x10 + i).copied().unwrap_or(0) as i8) << 8)),
        }
        for (i, s) in mono.into_iter().take(frames).enumerate() {
            samples[i * channels + c] = s;
        }
    }
    Ok(Sound { channels, rate: stream.rate(), samples })
}

// ---------------------------------------------------------------- block streams

/// A block stream's header (`SCHl`): its tags, and whether it is the
/// generic kind (`GSTR`: the movies', its blocks' words big-endian).
#[derive(Debug, Clone)]
pub struct SchlHeader {
    pub tags: BTreeMap<u8, u32>,
    pub generic: bool,
    pub codec: Codec,
}

impl SchlHeader {
    /// From the `SCHl` block's body.
    pub fn parse(body: &[u8]) -> Result<SchlHeader> {
        let (generic, mut pos) = if body.starts_with(b"PT") {
            (false, 4)
        } else if body.starts_with(b"GSTR") {
            (true, 8)
        } else {
            return Err(bad(FORMAT, "SCHl without PT or GSTR"));
        };
        let mut tags = BTreeMap::new();
        while let Some(&tag) = body.get(pos) {
            pos += 1;
            match tag {
                0xFF => break,
                0xFC..=0xFE => continue,
                _ => {
                    let n = usize::from(*body.get(pos).ok_or_else(|| bad(FORMAT, "truncated tag"))?);
                    let v = body.get(pos + 1..pos + 1 + n).ok_or_else(|| bad(FORMAT, "truncated tag"))?;
                    tags.insert(tag, v.iter().fold(0u32, |v, &b| v << 8 | u32::from(b)));
                    pos += 1 + n;
                }
            }
        }
        let codec = codec(&tags, generic)?;
        Ok(SchlHeader { tags, generic, codec })
    }
    pub fn channels(&self) -> usize {
        self.tags.get(&0x82).copied().unwrap_or(1) as usize
    }
    pub fn rate(&self) -> u32 {
        self.tags.get(&0x84).copied().unwrap_or(22050)
    }
    /// The samples per channel the header announces.
    pub fn samples(&self) -> u32 {
        self.tags.get(&0x85).copied().unwrap_or(0)
    }
}

/// Decodes one block stream (`SCHl` … `SCEl`) a block at a time from bytes
/// it holds (a speech line, a music part, a movie's `SC*` chunks joined).
pub struct SchlDecoder<D> {
    data: D,
    pos: usize,
    pub header: SchlHeader,
    xa: Vec<Xa>,
    utk: Vec<UtkRun>,
    ended: bool,
}

impl<D: AsRef<[u8]>> SchlDecoder<D> {
    /// The stream starting at `data`'s first byte (an `SCHl` block).
    pub fn new(data: D) -> Result<Self> {
        let d = data.as_ref();
        if d.get(..4) != Some(b"SCHl") {
            return Err(bad(FORMAT, "no SCHl"));
        }
        let size = u32::from_le_bytes(d.get(4..8).ok_or_else(|| bad(FORMAT, "short"))?.try_into().unwrap()) as usize;
        let header = SchlHeader::parse(d.get(8..size.max(8).min(d.len())).unwrap_or_default())?;
        if !matches!(header.codec, Codec::EaXa | Codec::EaXaV2 | Codec::MicroTalk) {
            return Err(bad(FORMAT, format!("{:?} in a block stream", header.codec)));
        }
        let ch = header.channels();
        Ok(SchlDecoder { pos: size, xa: vec![Xa::default(); ch], utk: vec![UtkRun::default(); ch], header, data, ended: false })
    }

    pub fn channels(&self) -> usize {
        self.header.channels()
    }

    /// The next data block's samples appended to `out` (interleaved); false
    /// at the stream's end.
    pub fn next_block(&mut self, out: &mut Vec<i16>) -> Result<bool> {
        let d = self.data.as_ref();
        while !self.ended {
            let Some(tag) = d.get(self.pos..self.pos + 4) else {
                self.ended = true;
                break;
            };
            let size = u32::from_le_bytes(d[self.pos + 4..self.pos + 8].try_into().unwrap()) as usize;
            if size < 8 {
                return Err(bad(FORMAT, format!("block of size {size} at {:#x}", self.pos)));
            }
            let block = self.pos;
            self.pos += size;
            match tag {
                b"SCEl" => self.ended = true,
                b"SCDl" => {
                    let body = d.get(block + 8..(block + size).min(d.len())).ok_or_else(|| bad(FORMAT, "short block"))?;
                    decode_block(&self.header, &mut self.xa, &mut self.utk, body, out);
                    return Ok(true);
                }
                _ => {}
            }
        }
        Ok(false)
    }

    /// Every remaining block.
    pub fn decode_all(mut self) -> Result<Sound> {
        let mut samples = Vec::with_capacity(self.header.samples() as usize * self.channels());
        while self.next_block(&mut samples)? {}
        Ok(Sound { channels: self.channels(), rate: self.header.rate(), samples })
    }
}

/// One `SCDl` block's body decoded onto `out`: u32 the samples per channel,
/// a u32 per channel its data's offset after these words (both big-endian
/// in a `GSTR` stream), each channel's run (EA-XA's after four bytes
/// in a `PT` stream, its predictor carried over; MicroTalk's restarting at each block).
fn decode_block(header: &SchlHeader, xas: &mut [Xa], utks: &mut [UtkRun], body: &[u8], out: &mut Vec<i16>) {
    {
        let generic = header.generic;
        let word = |i: usize| {
            let b: [u8; 4] = body.get(i..i + 4).and_then(|s| s.try_into().ok()).unwrap_or_default();
            if generic { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) }
        };
        let ch = header.channels();
        let n = word(0) as usize;
        let base = 4 + 4 * ch;
        let start = out.len();
        out.resize(start + n * ch, 0);
        let o = &mut out[start..];
        for c in 0..ch {
            let at = base + word(4 + 4 * c) as usize;
            let d = body.get(at..).unwrap_or_default();
            match header.codec {
                Codec::EaXa | Codec::EaXaV2 => {
                    let v2 = header.codec == Codec::EaXaV2;
                    let mut pos = 0;
                    let xa = &mut xas[c];
                    if !v2 {
                        // Four bytes before the frames (zeros in the first
                        // block, the predictor's samples' place); vgmstream
                        // carries its predictor over from the block before.
                        pos = 4;
                    }
                    let mut done = 0;
                    while done < n {
                        let count = (n - done).min(28);
                        pos += xa.frame(d.get(pos..).unwrap_or_default(), v2, 0, count, &mut o[done * ch + c..], ch);
                        done += count;
                    }
                }
                Codec::MicroTalk => {
                    let run = &mut utks[c];
                    // In a stream a block's run is one bit stream after a
                    // byte, the header in the first block only: the
                    // decoder's state carries on from block to block.
                    run.continuous = true;
                    let header = !run.started;
                    run.start(d, 0, header);
                    run.started = true;
                    let mut buf = [0i16; 432];
                    let mut done = 0;
                    while done < n {
                        run.frame(d, &mut buf);
                        let count = (n - done).min(432);
                        for (k, &s) in buf[..count].iter().enumerate() {
                            o[(done + k) * ch + c] = s;
                        }
                        done += count;
                    }
                }
                _ => unreachable!(),
            }
        }
    }
}

/// A whole block stream decoded.
pub fn decode_schl(data: &[u8]) -> Result<Sound> {
    SchlDecoder::new(data)?.decode_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utk_codes_match_the_games_tables() {
        // Rebuilds the game's 256-entry tables' first bytes: model 0 starts
        // 4, 6, 5, 9, 4, 6, 5, 13 and holds 0 at 127, 2 at 255; model 1
        // starts 4, 11, 7, 15 and holds 1 at 63, 3 at 127.
        let t = |m, i| utk_command(m, i);
        assert_eq!([t(0, 0), t(0, 1), t(0, 2), t(0, 3), t(0, 7), t(0, 127), t(0, 255), t(0, 31), t(0, 63)], [4, 6, 5, 9, 13, 0, 2, 21, 25]);
        assert_eq!([t(1, 0), t(1, 1), t(1, 2), t(1, 3), t(1, 7), t(1, 63), t(1, 127), t(1, 31), t(1, 5), t(1, 6)], [4, 11, 7, 15, 19, 1, 3, 27, 12, 8]);
    }

    #[test]
    fn xa_v2_raw_frame() {
        let mut f = vec![0xEE, 0, 1, 0, 2];
        for i in 0..28i16 {
            f.extend_from_slice(&(i * 100).to_be_bytes());
        }
        let mut out = [0i16; 28];
        let mut xa = Xa::default();
        assert_eq!(xa.frame(&f, true, 0, 28, &mut out, 1), 61);
        assert_eq!(out[27], 2700);
        assert_eq!((xa.h1, xa.h2), (1, 2));
    }
}
