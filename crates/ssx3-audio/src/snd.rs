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

/// The library's ticks a second: `0x3B5090` runs as many ticks as make 100
/// a second of its caller's 94 calls.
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
/// other with their carries, the last counting up. The state starts at
/// zero (its seeding isn't read).
#[derive(Debug, Clone, Default)]
pub struct Rand {
    s: [u32; 6],
}

impl Rand {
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

/// A region's pan (0–127) as an azimuth (`0x44C190`, through `0x3BC0C0`
/// at the voice's start): 0x4000 a quarter turn right, 0xC000 left, 0 at
/// 64, along a sine (16,384 × sin(π/2 × (pan − 64)/64), over 63 above the
/// middle, truncated, held below 0x4000). The game's table, a constant with
/// no code to make it, lies within 6 of that, nearer the middle between
/// the ends (`docs/deviations.md`, *Sound effects*).
pub fn pan_azimuth(pan: i32) -> i32 {
    let p = pan.clamp(0, 127);
    let x = f64::from(p - 64) / if p >= 64 { 63.0 } else { 64.0 };
    ((16384.0 * (x * std::f64::consts::FRAC_PI_2).sin()) as i32).min(0x3FFF)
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
    /// The envelope: its segments, level (`+0x40`, 16.16), step (`+0x3C`),
    /// ticks left (`+0x44`) and segment (`+0x5D`).
    envelope: Vec<(i32, i32)>,
    env_level: i32,
    env_rate: i32,
    env_left: i32,
    env_seg: usize,
    /// The tremolo table and its place (`+0x78`, `+0x67`), the vibrato
    /// table, its place and depth (`+0x7C`, `+0x68`, `+0x80`).
    tremolo: Vec<i8>,
    trem_at: u8,
    vibrato: Vec<i8>,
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

impl Voice {
    /// The voice start (`0x3BAC90`) for a region at a velocity and key,
    /// at a level (0–127): the draws in the game's order (pan, pitch,
    /// volume, the tables' places), only where the region asks for them.
    pub fn start(r: &Region, rand: &mut Rand, velocity: i8, key: i8, level: i32) -> Voice {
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
        let envelope = if r.envelope.is_empty() { vec![(i32::MAX, 127)] } else { r.envelope.clone() };
        let mut v = Voice {
            volume,
            cents,
            level: level << 16,
            ramp: 0,
            target: 0,
            envelope,
            env_level: i32::from(r.env_start) << 16,
            env_rate: 0,
            env_left: 0,
            env_seg: 0,
            tremolo: r.tremolo.clone(),
            trem_at,
            vibrato: r.vibrato.clone(),
            vib_at,
            vib_depth: i32::from(r.vibrato_depth),
            bend: BEND,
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
        let (time, level) = self.envelope[k];
        self.env_seg = k;
        self.env_left = if time < 0 { i32::MAX } else { time.max(1) };
        self.env_rate = ((level << 16) - self.env_level) / self.env_left;
    }

    /// The voice start with a request's bend (byte 1, which the
    /// sequencer's notes take from their channel; `0x3BAC90` keeps it at
    /// `+0x64`).
    pub fn start_bent(r: &Region, rand: &mut Rand, velocity: i8, key: i8, level: i32, bend: i32) -> Voice {
        let mut v = Voice::start(r, rand, velocity, key, level);
        v.bend = bend;
        v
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
            && let Some(&(time, level)) = self.envelope.get(k)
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
        if !self.vibrato.is_empty() {
            self.vib_at = self.vib_at.wrapping_add(1);
            if usize::from(self.vib_at) >= self.vibrato.len() {
                self.vib_at = 0;
            }
        }
        if !self.tremolo.is_empty() {
            self.trem_at = self.trem_at.wrapping_add(1);
            if usize::from(self.trem_at) >= self.tremolo.len() {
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
            if self.env_seg + 1 >= self.envelope.len() {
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
        if let Some(&t) = self.tremolo.get(usize::from(self.trem_at)) {
            f = f * f32::from(t) / 127.0;
        }
        f * master as f32 / 127.0
    }

    /// The region's azimuth (radians, a quarter turn right π/2), which
    /// `0x3B8750` adds to the azimuth the game sets.
    pub fn azimuth(&self) -> f32 {
        pan_azimuth(self.pan) as f32 * std::f32::consts::FRAC_PI_2 / 16384.0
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
        if let Some(&t) = self.vibrato.get(usize::from(self.vib_at)) {
            cents += ((i32::from(t) - 0x40) * self.vib_depth) >> 6;
        }
        cents_ratio(cents)
    }
}

/// A channel's output (`0x3C25A0`, `SNDIOP_spusetvol`): the factor × 127
/// × the channel's gain cut to the library's byte, as the SPU's volume
/// (× 129 of 0x3FFF).
pub fn channel(factor: f32, gain: f32) -> f32 {
    ((factor * 127.0 * gain) as i32).clamp(-128, 127) as f32 * 129.0 / 16383.0
}

/// Whether the sound object sends a voice a new level (`0x2ABC88`): only
/// when it moves by more than 4 from the last sent.
pub fn level_moves(last: i32, level: i32) -> bool {
    last < 0 || (level - last).unsigned_abs() > 4
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The pan table against the executable's (`0x44C190`), within 6.
    #[test]
    fn the_pan_table_is_near_the_games() {
        assert_eq!((pan_azimuth(0), pan_azimuth(64), pan_azimuth(127)), (-0x4000, 0, 0x3FFF));
        let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/SLES_516.97");
        let Ok(data) = std::fs::read(exe) else { return };
        let elf = ssx3_formats::elf::Image::parse(&data).unwrap();
        let table = elf.read(0x44C190, 256).unwrap();
        for p in 0..128 {
            let game = i32::from(i16::from_le_bytes([table[2 * p], table[2 * p + 1]]));
            assert!((pan_azimuth(p as i32) - game).abs() <= 6, "pan {p}: {} vs {game}", pan_azimuth(p as i32));
        }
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
