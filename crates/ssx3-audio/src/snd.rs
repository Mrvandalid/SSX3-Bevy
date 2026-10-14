//! EA's sound library (SND) as the game's sound object drives it, for the
//! banks' sounds (`docs/code/sound.md`, *The library's voices*): a play
//! request starts a voice for each region of the sound's patch that takes
//! it ([`Region::plays`]), and the library ticks every voice at 100 Hz
//! (`0x3B5140`): the level the game sets and its fades, the patch's
//! envelope, its tremolo and vibrato tables. A voice's output level is its
//! patch volume × the level × the envelope × the master (`0x3BA300`), its
//! pitch the patch's offset in cents, with the bend, as a ratio
//! (`0x3BA488`). The sequencer's notes (`crate::seq`) also bend (`0x3BC208`)
//! and release (`0x3C6C88`).

use ssx3_formats::ea_audio::Region;

/// The library's ticks a second as it counts them: `0x3B5090` runs as many
/// ticks as make 100 for 94 of its caller's passes (which come 93.75 a
/// second, [`PASS_SAMPLES`]).
pub const TICK_HZ: u32 = 100;

/// The game's play requests (the template at the voice manager's
/// `+0x1DC`, as a race's RAM holds it: `7f 40 3c 7f 7f …`): velocity 127,
/// key 60.
pub const VELOCITY: i8 = 127;
pub const KEY: i8 = 60;

/// The template's bend (byte 1): 64, none.
pub const BEND: i32 = 64;

/// How long `voice_pause` (`0x2ABEA8`, the stop the sound object gives a
/// voice it ends or puts out of reach) takes the level to −1 (`0x3B8080`
/// with 0x19): 25 ticks, then the library stops it.
pub const STOP_TICKS: i32 = 25;

/// The library's random numbers (`0x3BC118`): six words added into each
/// other with their carries, the last counting up.
#[derive(Debug, Clone)]
pub struct Rand {
    s: [u32; 6],
}

/// The words `snd_rand_seed` (`0x3BC0D8`) adds the seed to (`0x44C290`).
const RAND_BASE: [u32; 6] = [0xF22D_0E56, 0x8831_26E9, 0xC624_DD2F, 0x0702_C49C, 0x9E35_3F7D, 0x6FDF_3B64];

/// The library's state as it starts (`0x3B4CA8`, once, as the sound
/// manager comes up): seeded with its config's `+0x24`, which nothing
/// sets (the game's set-up `0x2A8AB8` leaves it, the defaults `0x3C07E0`
/// don't write it, and the word is bss), so 0.
impl Default for Rand {
    fn default() -> Self {
        Rand::seeded(0)
    }
}

impl Rand {
    /// `snd_rand_seed` (`0x3BC0D8`): each word the table's + the seed.
    pub fn seeded(seed: u32) -> Self {
        Rand { s: RAND_BASE.map(|w| w.wrapping_add(seed)) }
    }

    pub fn draw(&mut self) -> u32 {
        let s = &mut self.s;
        let u1 = s[5].wrapping_add(s[4]);
        let c = u32::from(u1 < s[5] || u1 < s[4]);
        let u2 = u1.wrapping_add(s[3]).wrapping_add(c);
        let u3 = u2.wrapping_add(s[2]).wrapping_add(u32::from(u2 < s[3]));
        s[5] = s[5].wrapping_add(1);
        let u4 = u3.wrapping_add(s[1]).wrapping_add(u32::from(u3 < s[2]));
        s[0] = u4.wrapping_add(s[0]).wrapping_add(u32::from(u4 < s[1]));
        (s[1], s[2], s[3], s[4]) = (u4, u3, u2, u1);
        if s[5] == 0 {
            s[4] = u1.wrapping_add(1);
            if s[4] == 0 {
                s[3] = u2.wrapping_add(1);
                if s[3] == 0 {
                    s[2] = u3.wrapping_add(1);
                    if s[2] == 0 {
                        s[1] = u4.wrapping_add(1);
                        if s[1] == 0 {
                            s[0] = s[0].wrapping_add(1);
                        }
                    }
                }
            }
        }
        s[0]
    }

    /// `0x3C6DF0`: a value in [−r, r), r held to 0–0x10000.
    pub fn spread(&mut self, r: i32) -> i32 {
        let r = r.clamp(0, 0x10000);
        (((self.draw() & 0x7FFF) as i32 - 0x4000) * r) >> 14
    }
}

/// The fraction of an octave above 1 for each 256th of one (`0x44C080`):
/// ⌊256 · 2^((i + 1)/256)⌋ − 256, the last held to a byte.
fn octave_fraction(i: usize) -> i32 {
    ((256.0 * 2f64.powf((i as f64 + 1.0) / 256.0)).floor() as i32 - 256).min(255)
}

/// The pan table (`0x44C190`, a constant of the executable, read by
/// `0x3BC0C0`): a region's pan (0–127, 64 the middle) as an azimuth
/// (0x10000 a turn, 0x4000 a quarter turn right): 0 → −0x4000, 64 → 0,
/// 127 → 0x3FFF, along a sine (64 steps to the left, 63 to the right).
/// Copied as the executable holds it.
const PAN_TABLE: [i16; 128] = [
    -16384, -16377, -16362, -16337, -16302, -16258, -16203, -16139, -16065, -15982, -15889, -15786, -15674, -15552, -15421, -15281,
    -15132, -14973, -14806, -14629, -14444, -14250, -14047, -13836, -13617, -13389, -13154, -12910, -12659, -12400, -12134, -11860,
    -11579, -11292, -10997, -10696, -10388, -10074, -9755, -9429, -9097, -8760, -8418, -8071, -7719, -7362, -7001, -6635,
    -6266, -5893, -5516, -5136, -4753, -4367, -3978, -3587, -3194, -2799, -2402, -2004, -1605, -1204, -803, -401,
    0, 408, 816, 1223, 1630, 2036, 2440, 2843, 3244, 3643, 4040, 4434, 4826, 5215, 5600, 5982,
    6360, 6734, 7104, 7470, 7831, 8187, 8538, 8884, 9224, 9559, 9887, 10210, 10526, 10835, 11138, 11434,
    11723, 12004, 12279, 12545, 12804, 13054, 13297, 13531, 13757, 13975, 14183, 14383, 14574, 14756, 14929, 15092,
    15246, 15391, 15526, 15652, 15767, 15873, 15969, 16055, 16132, 16198, 16254, 16300, 16336, 16362, 16377, 16383,
];

/// A region's pan (0–127) as an azimuth (`0x3BC0C0` at the voice's start,
/// into its `+0x4C`): the pan table's entry.
pub fn pan_azimuth(pan: i32) -> i32 {
    i32::from(PAN_TABLE[pan.clamp(0, 127) as usize])
}

/// The library's sine (`0x3BC2C0`): the angle brought to 2π or below by
/// whole turns, then its Taylor series to x¹³, each term a power times its
/// coefficient, summed in the EE's order.
pub fn lib_sin(mut x: f32) -> f32 {
    let tau = f32::from_bits(0x40C9_0FDB);
    while tau < x {
        x -= tau;
    }
    let x2 = x * x;
    let mut p = x2 * x;
    let mut s = x - p * f32::from_bits(0x3E2A_AAAB);
    p *= x2;
    s += p * f32::from_bits(0x3C08_8885);
    p *= x2;
    s -= p * f32::from_bits(0x3950_0D01);
    p *= x2;
    s += p * f32::from_bits(0x3638_EF1D);
    p *= x2;
    s -= p * f32::from_bits(0x32D7_322B);
    p *= x2;
    s + p * f32::from_bits(0x2F30_9211)
}

/// The library's cosine (`0x3BC390`): likewise, to x¹².
pub fn lib_cos(mut x: f32) -> f32 {
    let tau = f32::from_bits(0x40C9_0FDB);
    while tau < x {
        x -= tau;
    }
    let x2 = x * x;
    let x4 = x2 * x2;
    let x6 = x2 * x4;
    let x8 = x4 * x4;
    let mut c = 1.0 - x2 * 0.5;
    c += x4 * f32::from_bits(0x3D2A_AAAB);
    c -= x6 * f32::from_bits(0x3AB6_0B61);
    c += x8 * f32::from_bits(0x37D0_0D01);
    c -= x2 * x8 * f32::from_bits(0x3493_F27E);
    c + x6 * x6 * f32::from_bits(0x310F_76C8)
}

/// `0x3BBB50`: a sound at azimuth `x` between two speakers at `a` and `b`
/// (0x10000 a turn; each made an angle as (v / 65535 + v / 65535) × π):
/// t = (x − b) / (a − b) × π/2, and the gains (sin t, cos t), `a`'s first.
fn speaker_pair(a: i32, b: i32, x: i32) -> (f32, f32) {
    let angle = |v: i32| (v as f32 / 65535.0 + v as f32 / 65535.0) * std::f32::consts::PI;
    let fb = angle(b);
    let t = (angle(x) - fb) / (angle(a) - fb) * std::f32::consts::FRAC_PI_2;
    (lib_sin(t), lib_cos(t))
}

/// A speaker's gain as its table's byte (`0x3BBC00`): × 65535, rounded half
/// away from zero, the top byte.
fn gain_byte(g: f32) -> u8 {
    let v = g * 65535.0;
    let r = (if v < 0.0 { -0.5 } else { 0.5 } + v) as i32;
    ((r as u32) >> 8) as u8
}

/// The output speakers' gain tables (`0x3BBC00`, built as the library
/// starts, `0x3B4CA8`): a byte for each 256th of a turn of a voice's
/// azimuth, per speaker; between two neighbouring speakers' angles the
/// pair's sine and cosine (`0x3BBB50`), behind the first and past the last
/// the first and last as a pair across the turn; one speaker a flat 0x7F.
/// The angles are the config's (`+0x6C`, six slots for each count; the
/// slot after the last speaker's is read as the pair's end, 0 in the
/// default config).
#[derive(Debug, Clone, PartialEq)]
pub struct Speakers {
    tables: Vec<[u8; 256]>,
}

impl Speakers {
    pub fn new(angles: &[u16]) -> Self {
        let n = angles.len();
        if n < 2 {
            return Speakers { tables: vec![[0x7F; 256]; n] };
        }
        let slot = |k: usize| i32::from(angles.get(k).copied().unwrap_or(0));
        let mut tables = vec![[0u8; 256]; n];
        let mut put = |i: usize, s: usize, t: usize, (g0, g1): (f32, f32)| {
            if let Some(tab) = tables.get_mut(s) {
                tab[i] = gain_byte(g0);
            }
            if let Some(tab) = tables.get_mut(t) {
                tab[i] = gain_byte(g1);
            }
        };
        for i in 0..256 {
            let az = i as i32 * 256;
            let (first, last) = (slot(0), slot(n - 1));
            if first < az {
                if last <= az {
                    put(i, 0, n - 1, speaker_pair(first, last - 0xFFFF, az - 0xFFFF));
                } else {
                    for j in 0..n {
                        let (lo, hi) = (slot(j), slot(j + 1));
                        if lo <= az && az <= hi {
                            put(i, j, j + 1, speaker_pair(lo, hi, az));
                        }
                    }
                }
            } else if n > 4 {
                put(i, 0, 1, speaker_pair(first, slot(1), az));
            } else {
                put(i, 0, n - 1, speaker_pair(first, last - 0xFFFF, az));
            }
        }
        Speakers { tables }
    }

    /// The library's default speakers (its config, `0x3C07E0`), which the
    /// game's set-up (`0x2A8AB8`) keeps for its stereo modes: two, speaker
    /// 0 at 0x4000 (a quarter turn right; the SPU's VOLR) and speaker 1 at
    /// 0xC000 (left, VOLL). Built once.
    pub fn stereo() -> &'static Speakers {
        static STEREO: std::sync::LazyLock<Speakers> = std::sync::LazyLock::new(|| Speakers::new(&[0x4000, 0xC000]));
        &STEREO
    }

    /// A speaker's gain for an azimuth (`0x3BC010`): its table's byte at
    /// the azimuth's top byte, / 255.
    pub fn gain(&self, speaker: usize, azimuth: u16) -> f32 {
        self.tables.get(speaker).map_or(0.0, |t| f32::from(t[usize::from(azimuth >> 8)]) / 255.0)
    }
}

/// A channel's byte for the SPU (`0x3C25A0`, a voice in SPU memory, flag
/// 8): the speaker's gain × the voice's factor × 127, truncated, its low
/// byte.
pub fn channel_byte(gain: f32, factor: f32) -> i8 {
    (gain * factor * 127.0) as i32 as i8
}

/// The IOP driver's sweep rates (`SNDDRV.IRX`'s `volramplut`): the SPU's
/// 7-bit rate by half the step from the volume now to the byte asked for.
const VOLRAMPLUT: [u8; 128] = [
    0, 55, 51, 49, 47, 46, 45, 44, 43, 43, 42, 42, 41, 40, 40, 40, 39, 39, 39, 39, 37, 37, 37, 37, 37, 37, 37, 37, 36, 36, 36, 36,
    35, 35, 35, 35, 35, 35, 35, 35, 34, 34, 34, 34, 34, 34, 34, 34, 33, 33, 33, 33, 33, 33, 33, 33, 32, 32, 32, 32, 32, 32, 32, 32,
    31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
];

/// The SPU2's sample rate, at which a volume sweep steps.
pub const SPU_RATE: u32 = 48_000;

/// The passes a second the library's tick count takes (`0x3B5090(94)`
/// from its service `0x3C14F8`). The service really wakes once per
/// [`PASS_SAMPLES`] SPU samples, 93.75 times a second, so its ticks come
/// 100 × 93.75 / 94 (99.73) a second.
pub const ASSUMED_PASSES: u32 = 94;

/// The SPU samples between the library's service passes: the IOP driver's
/// AutoDMA half (`SNDDRV.IRX`: `SNDIOP_init` hands libsd's
/// `sceSdBlockTrans` a 0x1000-byte loop on core 0, which libsd plays as
/// two halves of 0x800 bytes, 512 stereo 16-bit samples, its transfer
/// interrupt (`SNDIOP_autodmacb`) at the end of each), each waking the
/// driver's thread, which processes the last tag buffer and sends the EE
/// the packet that signals the service (`docs/code/iop-sound.md`). The
/// EE's software mix agrees: 384 samples a pass at its 36 kHz
/// (`0x3C16D0`, `[0x50C1B0]`).
pub const PASS_SAMPLES: u32 = 512;

/// The service passes from the SPU's start to its sample `sample`.
pub fn passes_at(sample: u64) -> u64 {
    sample / u64::from(PASS_SAMPLES)
}

/// `0x3B5090`: how many library ticks a pass runs, so that 94 passes make
/// 100 ticks (ticks run while their count is at most passes × 100 / 94,
/// `divu`). Counted from a voice's start, as if its first pass followed
/// one that ran its own.
#[derive(Debug, Clone, Copy)]
pub struct Pacer {
    passes: u32,
    ticks: u32,
}

impl Default for Pacer {
    fn default() -> Self {
        Pacer { passes: 0, ticks: 1 }
    }
}

impl Pacer {
    /// The service's count with `pass` passes run (every voice's, one
    /// clock): the next [`Pacer::pass`] is pass `pass + 1`.
    pub fn after(pass: u32) -> Self {
        Pacer { passes: pass, ticks: pass.wrapping_mul(TICK_HZ) / ASSUMED_PASSES + 1 }
    }

    /// The passes counted so far.
    pub fn passes(&self) -> u32 {
        self.passes
    }

    pub fn pass(&mut self) -> u32 {
        self.passes = self.passes.wrapping_add(1);
        let due = self.passes.wrapping_mul(TICK_HZ) / ASSUMED_PASSES;
        let mut n = 0;
        while self.ticks <= due {
            self.ticks += 1;
            n += 1;
        }
        n
    }
}

/// One side of an SPU voice's volume (VOLL or VOLR) as the IOP driver sets
/// it (`SNDDRV.IRX`, `SNDIOP_spusetvol`) and the SPU moves it. The driver
/// takes the byte the library asks for at a voice's key-on as it is
/// (`SNDIOP_updatevoices`: byte × 129, no sweep); later, at each tag
/// buffer, while the byte differs from the last it set or a sweep runs, it
/// reads the volume now (VOLX, the register's 15 bits doubled: 0x7FFE at
/// 127) and its top byte: within 3 of the byte asked for it sets the byte
/// (× 129; a negative byte (b << 7) & 0x7F80) and ends any sweep; else it
/// starts a linear sweep toward it, its rate from `volramplut` by half the
/// difference (0x8000 | rate up, 0xA000 | rate down, 0xA01B down to 0 or
/// below; with a negative volume the phase bit's forms 0xB000, 0xB01B,
/// 0x9000), and checks it again at the next buffer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SpuVolume {
    /// The volume now (VOLX: −0x8000..=0x7FFF).
    level: i32,
    /// The byte the driver last set or read (its voice record's `+6`/`+7`).
    set: i8,
    /// The sweep register while one runs (the driver's flag, `0xB338`),
    /// and the samples since its last step.
    sweep: Option<u16>,
    wait: u32,
}

impl SpuVolume {
    /// A key-on: the byte as a fixed volume.
    pub fn key_on(byte: i8) -> Self {
        let mut v = SpuVolume::default();
        v.fix(byte);
        v
    }

    fn fix(&mut self, byte: i8) {
        let reg = if byte >= 0 { i32::from(byte) * 129 } else { (i32::from(byte) << 7) & 0x7F80 };
        // The 15-bit register, sign-extended, doubled.
        self.level = ((reg << 17) >> 17) * 2;
        self.set = byte;
        self.sweep = None;
    }

    /// The driver's look at this side for a tag buffer (`SNDIOP_updatevoices`
    /// → `SNDIOP_spusetvol`).
    pub fn update(&mut self, byte: i8) {
        if byte == self.set && self.sweep.is_none() {
            return;
        }
        let now = i32::from(self.level as i16);
        let cur = now >> 8;
        self.set = cur as i8;
        let half = (i32::from(byte) - cur).abs() >> 1;
        if half < 2 {
            self.fix(byte);
            return;
        }
        let rate = u16::from(VOLRAMPLUT[half as usize]);
        let to = i32::from(byte) << 8;
        let reg = if now < to {
            if now >= 0 {
                0x8000 | rate
            } else if to < 0 {
                0xB000 | rate
            } else {
                0xB01B
            }
        } else if now > 0 {
            if to > 0 { 0xA000 | rate } else { 0xA01B }
        } else {
            0x9000 | rate
        };
        self.sweep = Some(reg);
        self.wait = 0;
    }

    /// One SPU sample of a sweep (the SPU's envelope rule): the rate's top
    /// five bits a shift, its low two a step (+7…+4 up, −8…−5 down); below
    /// shift 11 the step is scaled up by 2^(11 − shift) each sample, above
    /// it taken every 2^(shift − 11) samples; the magnitude held to
    /// 0..=0x7FFF, the phase bit its sign. (The driver starts no
    /// exponential sweep.)
    pub fn step(&mut self) {
        let Some(reg) = self.sweep else { return };
        let rate = u32::from(reg & 0x7F);
        let shift = rate >> 2;
        let base = if reg & 0x2000 != 0 { -8 + (rate & 3) as i32 } else { 7 - (rate & 3) as i32 };
        let cycles = 1u32 << shift.saturating_sub(11);
        self.wait += 1;
        if self.wait < cycles {
            return;
        }
        self.wait = 0;
        let negative = reg & 0x1000 != 0;
        let m = if negative { -self.level } else { self.level };
        let m = (m + (base << 11u32.saturating_sub(shift))).clamp(0, 0x7FFF);
        self.level = if negative { -m } else { m };
    }

    /// The volume as a gain (the SPU's 0x8000 the sample's own).
    pub fn gain(&self) -> f32 {
        self.level as f32 / 32768.0
    }

    /// Whether a sweep runs.
    pub fn sweeping(&self) -> bool {
        self.sweep.is_some()
    }
}

/// An SPU channel's envelope (ENVX) as the IOP driver keys it on
/// (`SNDIOP_updatevoices`: ADSR1 0x000F, ADSR2 0x0005) and the library's
/// key-off (`snd_voice_keyoff` `0x3C1F90`: the channel's tag record's
/// address 0, which the driver's next buffer keys off, `SNDIOP_keyoff`)
/// releases: a linear attack at rate 0 (+7 << 11 a sample, full in three
/// samples), sustain at full (level 15, rate 0 up), a linear release at
/// rate 5 (−8 << 6 a sample: 64 samples, 1.3 ms, from full).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SpuEnvelope {
    level: i32,
    released: bool,
}

impl SpuEnvelope {
    /// One SPU sample.
    pub fn step(&mut self) {
        self.level = if self.released { (self.level - (8 << 6)).max(0) } else { (self.level + (7 << 11)).min(0x7FFF) };
    }

    /// The key-off: the release from where it stands.
    pub fn key_off(&mut self) {
        self.released = true;
    }

    /// Whether a key-off has run it down to nothing.
    pub fn ended(&self) -> bool {
        self.released && self.level == 0
    }

    /// The envelope as a gain (the SPU's `sample × ENVX >> 15`).
    pub fn gain(&self) -> f32 {
        self.level as f32 / 32768.0
    }
}

/// `0x3BA3D8`: cents as a 4.12 pitch ratio: whole octaves by shifts, the
/// rest in 256ths of an octave (cents × 0x369D >> 16) through the table.
pub fn cents_ratio(mut cents: i32) -> i32 {
    let mut r = 0x1000;
    while cents > 0x4AF {
        r <<= 1;
        cents -= 0x4B0;
    }
    while cents < -0x4AF {
        r >>= 1;
        cents += 0x4B0;
    }
    let i = ((cents * 0x369D) >> 16).max(-0xFF);
    if i < 0 { (r * (octave_fraction((256 + i) as usize) + 0x100)) >> 9 } else { (r * (octave_fraction(i as usize) + 0x100)) >> 8 }
}

/// One of the library's voices (its record, 0x8C bytes at `0x50A4D8`):
/// what its tick and its output need.
#[derive(Debug, Clone)]
pub struct Voice {
    /// The patch volume for this play (`+0x2B`): the region's, spread, ×
    /// the velocity / 127.
    volume: i32,
    /// The pitch offset (`+0x84`, cents): the fine tune, the key against
    /// the root, the spread.
    cents: i32,
    /// The level the game sets (`+0x38`, 16.16; the voice's output takes
    /// its whole part, `+0x3A`) and a fade's step and end (`+0x30`,
    /// `+0x34`).
    level: i32,
    ramp: i32,
    target: i32,
    /// The region's envelope segments and tremolo and vibrato tables,
    /// shared by every voice of the region.
    tables: std::sync::Arc<Tables>,
    /// The envelope's level (`+0x40`, 16.16), step (`+0x3C`), ticks left
    /// (`+0x44`) and segment (`+0x5D`).
    env_level: i32,
    env_rate: i32,
    env_left: i32,
    env_seg: usize,
    /// The tremolo table's place (`+0x67`; the table `+0x78`), the
    /// vibrato table's place and depth (`+0x68`, `+0x80`; the table
    /// `+0x7C`).
    trem_at: u8,
    vib_at: u8,
    vib_depth: i32,
    /// The bend (`+0x64`, 64 none) and its range (`+0x82`: tag 0x0A × 100
    /// cents); the envelope's release segment (`+0x5E`, tag 8; −1 none).
    bend: i32,
    bend_range: i32,
    release: i8,
    /// The region's pan (0–127, 64 the middle; spread).
    pub pan: i32,
}

/// A region's tables as its voices read them: the envelope's segments (one
/// held at 127 for ever when it has none), the tremolo and the vibrato.
/// Made once per region, so that a voice's start allocates nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tables {
    envelope: Vec<(i32, i32)>,
    tremolo: Vec<i8>,
    vibrato: Vec<i8>,
}

impl Tables {
    pub fn of(r: &Region) -> std::sync::Arc<Tables> {
        let envelope = if r.envelope.is_empty() { vec![(i32::MAX, 127)] } else { r.envelope.clone() };
        std::sync::Arc::new(Tables { envelope, tremolo: r.tremolo.clone(), vibrato: r.vibrato.clone() })
    }
}

impl Voice {
    /// The voice start (`0x3BAC90`) for a region at a velocity and key,
    /// at a level (0–127): the draws in the game's order (pan, pitch,
    /// volume, the tables' places), only where the region asks for them.
    pub fn start(r: &Region, rand: &mut Rand, velocity: i8, key: i8, level: i32) -> Voice {
        Voice::start_with(r, Tables::of(r), rand, velocity, key, level, BEND)
    }

    /// [`Voice::start`] on the region's tables made beforehand
    /// ([`Tables::of`]), with a request's bend (byte 1, which the
    /// sequencer's notes take from their channel; `0x3BAC90` keeps it at
    /// `+0x64`): no allocation.
    pub fn start_with(r: &Region, tables: std::sync::Arc<Tables>, rand: &mut Rand, velocity: i8, key: i8, level: i32, bend: i32) -> Voice {
        let mut pan = i32::from(r.pan);
        if r.pan_spread != 0 {
            pan = (pan + rand.spread(i32::from(r.pan_spread))).clamp(0, 127);
        }
        let mut cents = i32::from(r.fine_tune) + (i32::from(r.root_key) - i32::from(key)) * -100;
        if r.pitch_spread != 0 {
            cents += rand.spread(i32::from(r.pitch_spread));
        }
        let mut volume = i32::from(r.volume);
        if r.volume_spread != 0 {
            volume += rand.spread(i32::from(r.volume_spread));
        }
        let volume = volume.clamp(0, 127) * i32::from(velocity) / 127;
        let trem_at = if r.tremolo_start == 0 { 0 } else { ((rand.draw() as i32) % i32::from(r.tremolo_start as i8)) as u8 };
        let vib_at = if !r.vibrato_random || r.vibrato.is_empty() { 0 } else { ((rand.draw() as i32) % r.vibrato.len() as i32) as u8 };
        let mut v = Voice {
            volume,
            cents,
            level: level << 16,
            ramp: 0,
            target: 0,
            tables,
            env_level: i32::from(r.env_start) << 16,
            env_rate: 0,
            env_left: 0,
            env_seg: 0,
            trem_at,
            vib_at,
            vib_depth: i32::from(r.vibrato_depth),
            bend,
            bend_range: i32::from(r.bend_range) * 100,
            release: r.release,
            pan,
        };
        v.segment(0);
        v
    }

    /// Takes up envelope segment `k`: its time (a negative one for ever)
    /// and the step to its level.
    fn segment(&mut self, k: usize) {
        let (time, level) = self.tables.envelope[k];
        self.env_seg = k;
        self.env_left = if time < 0 { i32::MAX } else { time.max(1) };
        self.env_rate = ((level << 16) - self.env_level) / self.env_left;
    }

    /// The voice start with a request's bend (byte 1, which the
    /// sequencer's notes take from their channel; `0x3BAC90` keeps it at
    /// `+0x64`).
    pub fn start_bent(r: &Region, rand: &mut Rand, velocity: i8, key: i8, level: i32, bend: i32) -> Voice {
        Voice::start_with(r, Tables::of(r), rand, velocity, key, level, bend)
    }

    /// A new bend (`0x3BC208`): nothing when it's the voice's already or the
    /// region has no range; true when the pitch changes.
    pub fn set_bend(&mut self, bend: i32) -> bool {
        if bend == self.bend || self.bend_range == 0 {
            return false;
        }
        self.bend = bend;
        true
    }

    /// A MIDI note-off (`0x3C6C88`): the envelope jumps to its release
    /// segment (its time and the step to its level taken as they are),
    /// unless it is there or past it already. A region without one is keyed
    /// off (`0x3C1F90`, the SPU's own release, which isn't modelled): false,
    /// the voice ends.
    pub fn release(&mut self) -> bool {
        if self.release < 0 {
            return false;
        }
        let k = self.release as usize;
        if self.env_seg < k
            && let Some(&(time, level)) = self.tables.envelope.get(k)
        {
            self.env_seg = k;
            self.env_left = time;
            self.env_rate = ((level << 16) - self.env_level).checked_div(time).unwrap_or(0);
        }
        true
    }

    /// The level the game sets (`0x3B8140`), its fade dropped.
    pub fn set_level(&mut self, level: i32) {
        self.ramp = 0;
        self.level = level << 16;
    }

    /// A fade to `target` over `ticks` (`0x3B8080`); a level below 0 stops
    /// the voice.
    pub fn fade(&mut self, ticks: i32, target: i32) {
        self.target = target << 16;
        self.ramp = (self.target - self.level) / ticks.max(1);
    }

    /// `voice_pause`'s stop: a fade to −1 over [`STOP_TICKS`].
    pub fn stop(&mut self) {
        self.fade(STOP_TICKS, -1);
    }

    /// The library's tick for this voice (`0x3B5140`): the vibrato and
    /// tremolo step on, a fade moves, the envelope moves and takes up its
    /// next segment when one runs out. False once the library has stopped
    /// it (a faded level below 0, the envelope's last segment over).
    pub fn tick(&mut self) -> bool {
        let t = &*self.tables;
        if !t.vibrato.is_empty() {
            self.vib_at = self.vib_at.wrapping_add(1);
            if usize::from(self.vib_at) >= t.vibrato.len() {
                self.vib_at = 0;
            }
        }
        if !t.tremolo.is_empty() {
            self.trem_at = self.trem_at.wrapping_add(1);
            if usize::from(self.trem_at) >= t.tremolo.len() {
                self.trem_at = 0;
            }
        }
        if self.ramp != 0 {
            self.level = self.level.wrapping_add(self.ramp);
            let short = if self.ramp < 0 { self.target < self.level } else { self.level < self.target };
            if !short {
                self.level = self.target;
                self.ramp = 0;
            }
            if self.level < 0 {
                return false;
            }
        }
        self.env_left -= 1;
        self.env_level = self.env_level.wrapping_add(self.env_rate);
        if self.env_left == 0 {
            if self.env_seg + 1 >= self.tables.envelope.len() {
                return false;
            }
            self.segment(self.env_seg + 1);
        }
        true
    }

    /// The output factor (`0x3BA300`): the patch volume × the level × the
    /// envelope / 127³, × the tremolo's entry / 127, × the master / 127.
    pub fn factor(&self, master: i32) -> f32 {
        let level = i32::from((self.level >> 16) as i16);
        let env = i32::from((self.env_level >> 16) as i16);
        let mut f = (self.volume * level * env) as f32 / 2_048_383.0;
        if let Some(&t) = self.tables.tremolo.get(usize::from(self.trem_at)) {
            f = f * f32::from(t) / 127.0;
        }
        f * master as f32 / 127.0
    }

    /// The region's azimuth (`+0x4C`, 0x10000 a turn), which `0x3B8750`
    /// adds to the azimuth the game sets (`+0x1C`, wrapping).
    pub fn azimuth(&self) -> u16 {
        pan_azimuth(self.pan) as u16
    }

    /// The pitch ratio (4.12, `0x3BA488`): the offset in cents, plus the
    /// bend less 64 × its range >> 6 (when it has one; the bend's curve
    /// table, the region's `+0x24`, is on no sound of the disc's), plus the
    /// vibrato's entry less 64 × its depth >> 6.
    pub fn pitch(&self) -> i32 {
        let mut cents = self.cents;
        if self.bend_range != 0 {
            cents += ((self.bend - 0x40) * self.bend_range) >> 6;
        }
        if let Some(&t) = self.tables.vibrato.get(usize::from(self.vib_at)) {
            cents += ((i32::from(t) - 0x40) * self.vib_depth) >> 6;
        }
        cents_ratio(cents)
    }
}

/// Whether the sound object sends a voice a new level (`0x2ABC88`): only
/// when it moves by more than 4 from the last sent.
pub fn level_moves(last: i32, level: i32) -> bool {
    last < 0 || (level - last).unsigned_abs() > 4
}

/// `0x2AB860`: a cleared game voice's last-sent pitch (`+0xB0`).
pub const PITCH_UNSENT: i32 = 0x8000;

/// `voice_set_pitch` (`0x2ABBA0`): clamp the request to SPU 4.12 units,
/// then send only beyond 0xFF from the last sent value. Suppressed
/// requests do not change that value; a cleared record sends any pitch.
pub fn pitch_change(last: i32, requested: i32) -> Option<i32> {
    let pitch = requested.clamp(0, 0x3FFF);
    ((pitch.wrapping_sub(last).wrapping_add(0xFF) as u32) > 0x1FE).then_some(pitch)
}

/// Whether the sound object sends a voice a new azimuth
/// (`voice_set_azimuth`, `0x2ABAB8`): only when it moves by more than 0x1FF
/// from the last sent (the voice's `+0xB8`, compared as plain ints, no
/// wrap). Every start clears the record's to 0xFFFF first
/// (`voice_start` → `voice_record_clear` `0x2AB860`; the constructor's
/// −30,000, `voice_record_init` `0x2AB708`, never meets a send), and no
/// azimuth (±0x8000) lies within 0x1FF of it, so a start sends any.
pub fn azimuth_moves(last: Option<i32>, azimuth: i32) -> bool {
    last.is_none_or(|l| (azimuth.wrapping_sub(l).wrapping_add(0x1FF) as u32) > 0x3FE)
}

/// The SPU voices the library's default config gives (`0x3C07E0` →
/// `0x50A318`): the range a bank sound's regions take their voices from.
pub const SPU_VOICES: usize = 48;

/// The highest priority a voice can be stolen at (`voice_alloc`).
pub const STEALABLE_PRIORITY: i8 = 100;

/// One of the library's voice records as `voice_alloc` sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceRecord {
    pub busy: bool,
    /// The priority it was taken at (the region's, `+0x2A`).
    pub priority: i8,
    /// When it was last taken or freed (`+0x2C`, from `0x50A468`).
    pub stamp: u32,
}

/// `voice_alloc` (`0x3B9C00`): `n` records for a region of `priority`.
/// The free ones first, the least recently freed first; when too few are
/// free, the busy ones of priority at most 100 and below the new one's
/// (the config byte `0x50A324` that allows equal is 0), the lowest
/// priority first, the oldest stamp breaking ties. None (−9) when `n`
/// can't be found, and then nothing is taken. The caller stops each busy
/// record it gets back (`snd_voice_stop`) and marks them all busy.
pub fn voice_alloc(records: &[VoiceRecord], n: usize, priority: i8) -> Option<Vec<usize>> {
    voice_alloc_into(records, n, priority).map(|t| t.as_slice().to_vec())
}

/// The records [`voice_alloc_into`] takes, in index order.
#[derive(Debug, Clone, Copy)]
pub struct Taken {
    idx: [usize; SPU_VOICES],
    len: usize,
}

impl Taken {
    pub fn as_slice(&self) -> &[usize] {
        &self.idx[..self.len]
    }
}

/// [`voice_alloc`] without allocating (the library's thread, the
/// sequencer's notes): at most [`SPU_VOICES`] records, `n` at most that.
pub fn voice_alloc_into(records: &[VoiceRecord], n: usize, priority: i8) -> Option<Taken> {
    let records = &records[..records.len().min(SPU_VOICES)];
    let mut t = Taken { idx: [0; SPU_VOICES], len: 0 };
    if n > SPU_VOICES {
        return None;
    }
    // The free ones, the least recently freed first (index order among
    // equals, as a stable sort), as many as are wanted.
    let mut picked = [false; SPU_VOICES];
    let mut take = |want: &dyn Fn(&VoiceRecord) -> bool, key: &dyn Fn(&VoiceRecord) -> (i8, u32), t: &mut Taken| {
        while t.len < n {
            let best = (0..records.len()).filter(|&i| !picked[i] && want(&records[i])).min_by_key(|&i| (key(&records[i]), i));
            let Some(i) = best else { break };
            picked[i] = true;
            t.idx[t.len] = i;
            t.len += 1;
        }
    };
    take(&|r| !r.busy, &|r| (0, r.stamp), &mut t);
    if t.len < n {
        take(&|r| r.busy && r.priority <= STEALABLE_PRIORITY && r.priority < priority, &|r| (r.priority, r.stamp), &mut t);
    }
    (t.len == n).then(|| {
        t.idx[..t.len].sort_unstable();
        t
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_alloc_steals_the_lowest_older_voice() {
        let rec = |busy, priority, stamp| VoiceRecord { busy, priority, stamp };
        let mut t = vec![rec(true, 50, 1), rec(true, 20, 5), rec(true, 20, 3), rec(true, 101, 0)];
        // None free: the lowest priority below 60, the older of the two.
        assert_eq!(voice_alloc(&t, 1, 60), Some(vec![2]));
        assert_eq!(voice_alloc(&t, 2, 60), Some(vec![1, 2]));
        // Equal priority isn't taken, nor above 100.
        assert_eq!(voice_alloc(&t, 1, 20), None);
        assert_eq!(voice_alloc(&t, 4, 127), None);
        t[0].busy = false;
        assert_eq!(voice_alloc(&t, 1, 0), Some(vec![0]));
    }

    #[test]
    fn game_pitch_uses_last_sent_and_strict_threshold() {
        assert_eq!(pitch_change(PITCH_UNSENT, 0), Some(0));
        assert_eq!(pitch_change(PITCH_UNSENT, 0x3FFF), Some(0x3FFF));
        assert_eq!(pitch_change(4096, 4096 + 0xFF), None);
        assert_eq!(pitch_change(4096, 4096 - 0xFF), None);
        assert_eq!(pitch_change(4096, 4096 + 0x100), Some(4352));
        assert_eq!(pitch_change(4096, 4096 - 0x100), Some(3840));
        let mut sent = 4096;
        let updates: Vec<_> = [4200, 4300, 4400, 4450, 4500, 4660].into_iter().filter_map(|request| {
            let pitch = pitch_change(sent, request)?;
            sent = pitch;
            Some(pitch)
        }).collect();
        assert_eq!(updates, [4400, 4660]);
        // Clamp before comparing, and retain only clamped sent values.
        assert_eq!(pitch_change(0, i32::MIN), None);
        assert_eq!(pitch_change(0x3FFF, i32::MAX), None);
        assert_eq!(pitch_change(PITCH_UNSENT, i32::MAX), Some(0x3FFF));
        // Clearing/reusing the voice resets its cache, so the same
        // pitch is sent again rather than suppressed as unchanged.
        assert_eq!(pitch_change(sent, sent), None);
        assert_eq!(pitch_change(PITCH_UNSENT, sent), Some(sent));
    }

    #[test]
    fn cents_as_ratios() {
        assert_eq!(cents_ratio(0), (0x1000 * (octave_fraction(0) + 0x100)) >> 8);
        assert_eq!(cents_ratio(1200), (0x2000 * (octave_fraction(0) + 0x100)) >> 8);
        // −400 cents: 2^(−1/3) of 4096 is 3251; a race's voice at −400 held 0xCB0.
        assert_eq!(cents_ratio(-400), 0xCB0);
    }

    /// The table against the executable's (`0x44C080`), when the dump has it.
    #[test]
    fn the_octave_table_is_the_games() {
        let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/SLES_516.97");
        let Ok(data) = std::fs::read(exe) else { return };
        let elf = ssx3_formats::elf::Image::parse(&data).unwrap();
        let table = elf.read(0x44C080, 256).unwrap();
        for (i, &b) in table.iter().enumerate() {
            assert_eq!(octave_fraction(i), i32::from(b), "entry {i}");
        }
    }

    /// The pan table is the executable's (`0x44C190`).
    #[test]
    fn the_pan_table_is_the_games() {
        assert_eq!((pan_azimuth(0), pan_azimuth(64), pan_azimuth(127), pan_azimuth(200)), (-0x4000, 0, 0x3FFF, 0x3FFF));
        let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/SLES_516.97");
        let Ok(data) = std::fs::read(exe) else { return };
        let elf = ssx3_formats::elf::Image::parse(&data).unwrap();
        let table = elf.read(0x44C190, 256).unwrap();
        for p in 0..128 {
            assert_eq!(pan_azimuth(p as i32), i32::from(i16::from_le_bytes([table[2 * p], table[2 * p + 1]])), "pan {p}");
        }
    }

    /// The stereo tables as `0x3BBC00` builds them from the default angles
    /// equal a race's RAM (PCSX2, the tables at `[0x50A638]`, `[0x50A63C]`).
    #[test]
    fn the_stereo_tables_are_the_games() {
        const RIGHT: &str = "b5b7b9bbbdbfc1c3c5c7c9cbcdcfd1d3d4d6d8d9dbdddee0e1e3e4e6e7e8eaebecedeeeff1f2f3f4f4f5f6f7f8f9f9fafbfbfcfcfdfdfefefefffffffffffffffffffffffffffffffefefefdfdfcfcfbfbfaf9f9f8f7f6f5f4f4f3f2f1efeeedecebeae8e7e6e4e3e1e0dedddbd9d8d6d4d3d1cfcdcbc9c7c5c3c1bfbdbbb9b7b5b2b0aeaba9a7a4a29f9d9b989593908e8b888683807e7b787573706d6a6764615f5c595653504d4a4744413e3b3835312e2b2825221f1c1915120f0c090603000306090c0f1215191c1f2225282b2e3135383b3e4144474a4d505356595c5f6164676a6d707375787b7e808386888b8e909395989b9d9fa2a4a7a9abaeb0b2";
        const LEFT: &str = "b5b2b0aeaba9a7a4a29f9d9b989593908e8b888683807e7b787573706d6a6764615f5c595653504d4a4744413e3b3835312e2b2825221f1c1915120f0c090603000306090c0f1215191c1f2225282b2e3135383b3e4144474a4d505356595c5f6164676a6d707375787b7e808386888b8e909395989b9d9fa2a4a7a9abaeb0b2b5b7b9bbbdbfc1c3c5c7c9cbcdcfd1d3d4d6d8d9dbdddee0e1e3e4e6e7e8eaebecedeeeff1f2f3f4f4f5f6f7f8f9f9fafbfbfcfcfdfdfefefefffffffffffffffffffffffffffffffefefefdfdfcfcfbfbfaf9f9f8f7f6f5f4f4f3f2f1efeeedecebeae8e7e6e4e3e1e0dedddbd9d8d6d4d3d1cfcdcbc9c7c5c3c1bfbdbbb9b7";
        let hex = |s: &str| (0..256).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>();
        let s = Speakers::stereo();
        assert_eq!(s.tables[0].to_vec(), hex(RIGHT));
        assert_eq!(s.tables[1].to_vec(), hex(LEFT));
        // Ahead both at 181/255; a quarter turn right all right.
        assert_eq!((s.gain(0, 0), s.gain(1, 0)), (181.0 / 255.0, 181.0 / 255.0));
        assert_eq!((s.gain(0, 0x4000), s.gain(1, 0x4000)), (1.0, 0.0));
        assert_eq!(Speakers::new(&[0]).gain(0, 0x1234), 127.0 / 255.0);
    }

    #[test]
    fn the_library_sine_and_cosine() {
        for k in 0..=16 {
            let x = k as f32 * std::f32::consts::FRAC_PI_2 / 16.0;
            assert!((lib_sin(x) - x.sin()).abs() < 1e-6 && (lib_cos(x) - x.cos()).abs() < 1e-6, "{x}");
        }
    }

    /// The sweep table is the IOP driver's (`SNDDRV.IRX`'s `volramplut`),
    /// when the dump has it.
    #[test]
    fn the_sweep_rates_are_the_drivers() {
        let irx = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/DATA/MODULES/SNDDRV.IRX");
        let Ok(data) = std::fs::read(irx) else { return };
        let at = data.windows(8).position(|w| w == &VOLRAMPLUT[..8]).expect("volramplut");
        assert_eq!(&data[at..at + 128], &VOLRAMPLUT[..]);
    }

    /// The service wakes 93.75 times a second: 375 passes in 4 s of the
    /// SPU's samples.
    #[test]
    fn the_service_wakes_once_an_autodma_half() {
        assert_eq!(passes_at(4 * u64::from(SPU_RATE)), 375);
        assert_eq!((passes_at(511), passes_at(512)), (0, 1));
    }

    /// 94 passes run 100 ticks, one or two a pass.
    #[test]
    fn passes_run_100_ticks_in_94() {
        let mut p = Pacer::default();
        let ticks: Vec<u32> = (0..94).map(|_| p.pass()).collect();
        assert_eq!(ticks.iter().sum::<u32>(), 100);
        assert!(ticks.iter().all(|&n| n == 1 || n == 2));
        assert_eq!(ticks[..15], [1; 15]);
    }

    /// A step under 4 is set at once; from 0 to 127 the SPU sweeps up at
    /// rate 32 (+56 a sample, 585 samples, about 12 ms), the driver checking
    /// again at each buffer (511 samples at 48 kHz) with a slower rate as
    /// the gap closes, then fixing the byte.
    #[test]
    fn the_spu_sweeps_a_big_step() {
        let mut v = SpuVolume::key_on(100);
        assert_eq!(v.level, 100 * 258);
        v.update(102);
        assert_eq!((v.level, v.sweeping()), (102 * 258, false));
        let mut v = SpuVolume::key_on(0);
        v.update(127);
        assert_eq!(v.sweep, Some(0x8000 | 32));
        for _ in 0..100 {
            v.step();
        }
        assert_eq!(v.level, 5600);
        let (mut samples, mut buffers) = (100, 0);
        while v.sweeping() {
            if samples % 511 == 0 {
                v.update(127);
                buffers += 1;
            }
            v.step();
            samples += 1;
        }
        assert_eq!((v.level, buffers), (127 * 258, 2));
        // Down to nothing at 0xA01B: −160 a sample from the top, 205 samples.
        v.update(0);
        assert_eq!(v.sweep, Some(0xA01B));
        let n = std::iter::from_fn(|| {
            v.step();
            (v.level > 0).then_some(())
        })
        .count();
        assert_eq!(n, 204);
        // Slow at the small end: a step of 4 is rate 51, +4 every 2 samples.
        let mut v = SpuVolume::key_on(60);
        v.update(64);
        assert_eq!(v.sweep, Some(0x8000 | 51));
        v.step();
        assert_eq!(v.level, 60 * 258);
        v.step();
        assert_eq!(v.level, 60 * 258 + 4);
    }

    /// Attack in three samples, release in 64 from full.
    #[test]
    fn the_spu_envelope_keys_on_and_off() {
        let mut e = SpuEnvelope::default();
        let attack = std::iter::from_fn(|| {
            e.step();
            (e.level < 0x7FFF).then_some(())
        })
        .count();
        assert_eq!(attack, 2);
        e.key_off();
        let release = std::iter::from_fn(|| {
            e.step();
            (!e.ended()).then_some(())
        })
        .count();
        assert_eq!(release + 1, 64);
    }

    /// A voice started after pass `p` runs what the shared count owes
    /// from there.
    #[test]
    fn the_pacer_runs_the_shared_count() {
        let mut whole = Pacer::default();
        let ticks: Vec<u32> = (0..200).map(|_| whole.pass()).collect();
        let mut late = Pacer::after(57);
        let from: Vec<u32> = (57..200).map(|_| late.pass()).collect();
        assert_eq!(from, ticks[57..]);
        assert_eq!(Pacer::after(0).pass(), Pacer::default().pass());
    }

    /// The seed's table as the library starts.
    #[test]
    fn the_library_rand_starts_from_its_table() {
        let mut r = Rand::default();
        assert_eq!(r.s[0], 0xF22D_0E56);
        let first = r.draw();
        assert_ne!(first, Rand { s: [0; 6] }.draw());
    }

    #[test]
    fn azimuths_move_past_0x1ff() {
        assert!(azimuth_moves(None, 0));
        assert!(!azimuth_moves(Some(100), 100 + 0x1FF) && !azimuth_moves(Some(100), 100 - 0x1FF));
        assert!(azimuth_moves(Some(100), 100 + 0x200) && azimuth_moves(Some(100), 100 - 0x200));
        assert!(azimuth_moves(Some(0xFFFF), 0x7FFF));
    }

    #[test]
    fn the_envelope_runs_its_segments_and_ends() {
        let r = Region { env_count: 2, envelope: vec![(2, 64), (3, 0)], env_start: 0, ..Region::default() };
        let mut v = Voice::start(&r, &mut Rand::default(), VELOCITY, KEY, 127);
        assert_eq!(v.factor(127), 0.0);
        assert!(v.tick());
        assert!(v.tick());
        assert_eq!((v.env_level >> 16, v.env_seg), (64, 1));
        assert!(v.tick() && v.tick());
        assert!(!v.tick());
    }

    #[test]
    fn a_stop_fades_over_25_ticks() {
        let mut v = Voice::start(&Region::default(), &mut Rand::default(), VELOCITY, KEY, 127);
        v.stop();
        let ticks = std::iter::from_fn(|| v.tick().then_some(())).take(100).count();
        assert_eq!(ticks, 24);
    }

    #[test]
    fn a_patch_below_its_key_and_quieter() {
        let r = Region { root_key: 72, volume: 64, ..Region::default() };
        let v = Voice::start(&r, &mut Rand::default(), VELOCITY, KEY, 127);
        assert_eq!(v.pitch(), 0x800);
        assert!((v.factor(127) - 64.0 / 127.0).abs() < 1e-6);
    }

    /// A bend of 96 with a 7-semitone range: 32 × 700 / 64 = 350 cents up;
    /// none without a range.
    #[test]
    fn a_bend_within_its_range() {
        let r = Region { bend_range: 7, ..Region::default() };
        let mut v = Voice::start(&r, &mut Rand::default(), VELOCITY, KEY, 127);
        assert!(!v.set_bend(64) && v.set_bend(96));
        assert_eq!(v.pitch(), cents_ratio(350));
        let mut flat = Voice::start(&Region::default(), &mut Rand::default(), VELOCITY, KEY, 127);
        assert!(!flat.set_bend(96));
        assert_eq!(flat.pitch(), 0x1000);
        assert_eq!(Voice::start_bent(&r, &mut Rand::default(), VELOCITY, KEY, 127, 0).pitch(), cents_ratio(-700));
    }

    /// A note-off takes the envelope to its release, then the voice ends;
    /// without a release it's keyed off at once.
    #[test]
    fn a_note_off_releases() {
        let r = Region { env_count: 4, envelope: vec![(2, 127), (2, 96), (-1, 96), (4, 0)], release: 3, ..Region::default() };
        let mut v = Voice::start(&r, &mut Rand::default(), VELOCITY, KEY, 127);
        for _ in 0..10 {
            assert!(v.tick());
        }
        assert_eq!((v.env_seg, v.env_level >> 16), (2, 96));
        assert!(v.release());
        assert_eq!(v.env_seg, 3);
        assert_eq!(std::iter::from_fn(|| v.tick().then_some(())).take(10).count(), 3);
        assert!(!Voice::start(&Region::default(), &mut Rand::default(), VELOCITY, KEY, 127).release());
    }

    #[test]
    fn levels_move_past_4() {
        assert!(level_moves(-1, 0));
        assert!(!level_moves(10, 14) && !level_moves(10, 6));
        assert!(level_moves(10, 15) && level_moves(10, 5));
    }
}
