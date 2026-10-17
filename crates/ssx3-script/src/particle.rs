//! Particle emitters (natives 16, 25, 26; `docs/code/scripts.md`,
//! *Particles*). The game keeps no particles: an emitter's clock runs on the
//! EE (`emitter_tick`, `0x3702C8`) and the VU1 program at `0x439664`
//! (renderer kind 4, routine 0; `docs/formats/vu.md`) draws every particle
//! from it in closed form. The record's meaning and the emitter's block are
//! read from `emitter_new` (`0x370120`), `emitter_timing` (`0x36C738`) and
//! `emitter_shape` (`0x36FB98`), the evaluation from the microprogram.

use glam::{Mat4, Vec3, Vec4};

/// A particle record (0xE0 bytes, 56 words; defaults `0x4FB040`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ParticleParams {
    /// Word 0: the particles alive in a cycle.
    pub count: u32,
    /// 1: how many copies each particle draws along its own path, older
    /// and fainter (1 − k / copies); 0 draws one. 8 on rockets and boosts.
    pub trail: u32,
    /// 2: how long it emits (s); negative: for ever.
    pub duration: f32,
    /// 3: the time scale: the clock runs `time_scale` units a second.
    /// Velocities are divided by it and the drift by its square; the drag
    /// curve is in clock units, so the scale sets how fast it bites.
    pub time_scale: f32,
    /// 4, 51, 6: a particle's size at birth and at its death (half its
    /// width, cm), and a random spread on it.
    pub size: f32,
    pub size_end: f32,
    pub size_spread: f32,
    /// 5 and 7: its life (s) and a random spread on it.
    pub life: f32,
    pub life_spread: f32,
    /// 8: the time between a trail's copies (s; 0.012 mostly).
    pub trail_gap: f32,
    /// 9–11, 12–14, 15–17: where it emits from, in its instance's frame: a
    /// parallelogram about a centre with two edges.
    pub centre: Vec3,
    pub edge_a: Vec3,
    pub edge_b: Vec3,
    /// 18–20 and 21–29: a velocity (cm/s, the instance's frame) and three
    /// random spreads on it.
    pub velocity: Vec3,
    pub spread: [Vec3; 3],
    /// 30–32: the drift (world): `drift / time_scale` is the velocity a
    /// particle settles to (cm/s) through the drag curve.
    pub drift: Vec3,
    /// 33–48: four colours, each alpha then RGB (1 is the GS's 128): at
    /// birth, at the end of the longest life, and two random spreads.
    pub colours: [Vec4; 4],
    /// 49: the texture, an index into `particle.ssh`'s 81 ([`TEXTURES`]).
    pub texture: u32,
    /// 50: the blend (`0x44B020` → the GS's ALPHA): 0 additive
    /// (`Cs·As + Cd`), 1 alpha (`(Cs − Cd)·As + Cd`), 2 subtractive
    /// (`Cd − Cs·As`).
    pub blend: i32,
    /// 52 and 53: a flipbook: how many textures, from word 49 on, and how
    /// many a second.
    pub frames: f32,
    pub frame_rate: f32,
}

/// The names of `particle.ssh`'s textures in the order the record's word
/// 49 counts them (`0x488B20`, loaded by `0x2DBA38`).
pub const TEXTURES: [&str; 81] = [
    "part", "ftr0", "ftr1", "ftr2", "fog0", "spry", "impt", "nois", "sfal", "ftr3", "ftr4", "spla", "ftr5", "star", "tmb1", "tmb2", "tmb3", "tmb4", "tmb5", "tmb6", "tmb7", "tmb8", "sprk", "exlm", "ospk", "brth", "spx0", "spx1", "spx2", "spx3", "spx4", "spx5", "spx6", "mnav", "ftr7", "ftr8", "ftr9", "blha", "bsha", "gcha", "orha", "rdha", "whha", "beam", "halo", "lens", "spec", "rim_", "glow", "pspc", "shad", "sun1", "sun2", "shal", "mhal", "btrl", "wake", "yrbn", "orbn", "rrbn", "brbn", "prbn", "psmr", "strm", "smal", "flsh", "ices", "icel", "gltr", "mist", "load", "env0", "env1", "env2", "env3", "env4", "env5", "env6", "env7", "env8", "env9",
];

impl ParticleParams {
    /// From the record's words (`words[k]` is word k).
    pub fn from_words(w: &[f32; 56]) -> Self {
        let v = |k: usize| Vec3::new(w[k], w[k + 1], w[k + 2]);
        let c = |k: usize| Vec4::new(w[k + 1], w[k + 2], w[k + 3], w[k]);
        ParticleParams {
            count: w[0].max(0.0) as u32,
            trail: w[1].max(0.0) as u32,
            duration: w[2],
            time_scale: w[3],
            size: w[4],
            life: w[5],
            size_spread: w[6],
            life_spread: w[7],
            trail_gap: w[8],
            centre: v(9),
            edge_a: v(12),
            edge_b: v(15),
            velocity: v(18),
            spread: [v(21), v(24), v(27)],
            drift: v(30),
            colours: [c(33), c(37), c(41), c(45)],
            texture: w[49].max(0.0) as u32,
            blend: w[50] as i32,
            size_end: w[51],
            frames: w[52],
            frame_rate: w[53],
        }
    }

    /// The longest life (s).
    pub fn longest(&self) -> f32 {
        self.life + self.life_spread * 0.5
    }

    /// The time between births in clock units (`emitter_timing`): a
    /// cycle of the longest life over the count for ever, else the
    /// emitting time over the count.
    fn interval(&self) -> f32 {
        let span = if self.duration < 0.0 { self.longest() } else { self.duration };
        span * self.time_scale / self.count.max(1) as f32
    }
}

/// The defaults of natives 16 and 25 (`0x4FB040`, `0x4FB258`).
pub fn default_words() -> [f32; 56] {
    let mut w = [0.0; 56];
    w[0] = 1.0;
    w[2] = -1.0;
    w[3] = 1.0;
    w[4] = 4.0;
    w[33] = 1.0;
    w[37..41].copy_from_slice(&[1.0; 4]);
    w[41] = 1.0;
    w[45] = 1.0;
    w[49] = 16.0;
    w[52] = 1.0;
    w[53] = 20.0;
    w[54] = -1.0;
    w
}

/// A VU's R register step (`RNEXT`) on a 23-bit mantissa: shifted left one,
/// bits 22 and 4 fed back into bit 0. Sony's *VU User's Manual* gives the
/// random unit's M-series as x²³ + x⁵ + 1; PCSX2 and Play! (written
/// independently) arrange it this way. Its period is 2²³ − 1, and a zero
/// seed stays zero (1.0 for ever).
pub fn rnext(r: u32) -> u32 {
    ((r << 1) ^ ((r >> 4) & 1) ^ ((r >> 22) & 1)) & 0x7F_FFFF
}

/// A mantissa as the float in [1, 2) the R register reads as.
fn unit(r: u32) -> f32 {
    f32::from_bits(0x3F80_0000 | r)
}

/// The nine random chains, by what they pick (their place in the block).
const POS_A: usize = 0;
const POS_B: usize = 1;
const VEL: usize = 2;
const COL_A: usize = 5;
const COL_B: usize = 6;
const SIZE: usize = 7;
const LIFE: usize = 8;

/// An emitter: its parameters, the frame it was made in (its instance's,
/// unscaled) and its clock.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Emitter {
    pub params: ParticleParams,
    pub frame: Mat4,
    /// The run left (s; emitter `+0`): the emitting time and the longest
    /// life after, counted down; −1 for ever.
    pub left: f32,
    /// The oldest particle's age in clock units (block `+0x08`). For ever,
    /// it starts a cycle in (`0x36CF18`) and slides back a birth whenever it
    /// passes the cycle (`0x36CF68`).
    pub clock: f32,
    /// The time between births in clock units (block `+0x0C`,
    /// `emitter_timing`: its span × the time scale / the count). From a
    /// record, the span is the emitting time or for ever the longest life;
    /// an emitter built in code passes its own (the rider's sparks).
    pub interval: f32,
    /// The random chains' seeds (block `+0x38`–`+0x5C`, mantissas): drawn
    /// at creation (`0x36C7F8`), each taking a step (`0x36CF40`) as the
    /// window slides, so particle k keeps its randoms all its life.
    pub seeds: [u32; 9],
    /// The flipbook's frame (emitter `+0x184`).
    pub flip: f32,
    /// What it was seeded with (the game draws the seeds from its random
    /// generator, `0x317518`; this port from its own).
    pub seed: u32,
}

/// A particle to draw: a square facing the screen, `size` cm from its
/// centre to each side.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Particle {
    pub pos: Vec3,
    pub size: f32,
    pub colour: Vec4,
}

/// Where a particle is after `t` clock units (VU1 `0x439664` pairs 86–97):
/// thrown from `p0` at `v`, it settles to the drift `a`, by a polynomial
/// that stands for drag and stops changing after 2.7 units:
/// `p0 + a t + (a − v) d`, `d = t' (0.113 t' − 0.73)`, `t' = min(t, 2.7)`.
pub fn place(p0: Vec3, v: Vec3, a: Vec3, t: f32) -> Vec3 {
    let tc = t.min(2.7);
    p0 + a * t + (a - v) * (tc * (0.113 * tc - 0.73))
}

impl Emitter {
    pub fn new(params: ParticleParams, frame: Mat4, seed: u32) -> Self {
        let mut x = seed | 1;
        let seeds = std::array::from_fn(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x & 0x7F_FFFF
        });
        Emitter { seed, ..Emitter::seeded(params, frame, seeds) }
    }

    /// An emitter whose nine seeds are drawn by `draw` in the order
    /// `emitter_seeds` (`0x36C7F8`) draws them from `rand_clock`
    /// (`0x317518`): each the draw's low 23 bits, the mantissa of a float
    /// in [1, 2) (the blocks `+0x38`–`+0x48`, then `+0x50`–`+0x5C`).
    pub fn drawing(params: ParticleParams, frame: Mat4, draw: &mut impl FnMut() -> u32) -> Self {
        let seeds = std::array::from_fn(|_| draw() & 0x7F_FFFF);
        Emitter::seeded(params, frame, seeds)
    }

    fn seeded(params: ParticleParams, frame: Mat4, seeds: [u32; 9]) -> Self {
        let seed = seeds[0];
        let forever = params.duration < 0.0;
        let left = if forever { -1.0 } else { params.duration + params.longest() };
        let clock = if forever { params.longest() * params.time_scale } else { 0.0 };
        Emitter { params, frame, left, clock, interval: params.interval(), seeds, flip: 0.0, seed }
    }

    /// A tick (`emitter_tick`, `0x3702C8`): the clock, the run left, the
    /// flipbook.
    pub fn tick(&mut self, dt: f32) {
        let p = &self.params;
        if self.left == 0.0 {
            return;
        }
        self.clock += dt * p.time_scale;
        if self.left < 0.0 {
            let interval = self.interval;
            let cycle = p.count as f32 * interval;
            while interval > 0.0 && self.clock > cycle {
                self.clock -= interval;
                for s in &mut self.seeds {
                    *s = rnext(*s);
                }
            }
        } else {
            self.left = (self.left - dt).max(0.0);
        }
        self.flip += p.frame_rate * dt;
        if p.frames as i32 <= self.flip as i32 {
            self.flip = 0.0;
        }
    }

    /// Whether it has run its course (its modifier's `+0x1E4`).
    pub fn done(&self) -> bool {
        self.left == 0.0
    }

    /// The texture it draws now: word 49 plus the flipbook's frame
    /// (`0x370400`).
    pub fn texture(&self) -> u32 {
        self.params.texture + self.flip.max(0.0) as u32
    }

    /// The particles now, as the VU1 program draws them (`0x439664`,
    /// routine 0): particle k is `k` births younger than the oldest; each
    /// draws while its age is under its life, and the walk stops at the
    /// first not yet born.
    pub fn particles(&self) -> Vec<Particle> {
        let p = &self.params;
        let mut out = Vec::new();
        if p.count == 0 || self.done() {
            return out;
        }
        let ts = p.time_scale;
        let m = self.frame;
        // The block (`emitter_shape`): world vectors, randoms in [1, 2)
        // centred by taking 1.5 × each spread off its base.
        let edges = [m.transform_vector3(p.edge_a), m.transform_vector3(p.edge_b)];
        let corner = m.transform_point3(p.centre) - (edges[0] + edges[1]) * 1.5;
        let spreads = p.spread.map(|s| m.transform_vector3(s) / ts);
        let base_velocity = m.transform_vector3(p.velocity) / ts - (spreads[0] + spreads[1] + spreads[2]) * 1.5;
        let mut seeds = self.seeds;
        let mut age = self.clock;
        for _ in 0..p.count {
            let mut r = [0.0; 9];
            for (s, r) in seeds.iter_mut().zip(&mut r) {
                *s = rnext(*s);
                *r = unit(*s);
            }
            let life = (p.life - 1.5 * p.life_spread + p.life_spread * r[LIFE]) * ts;
            if age < life {
                let p0 = corner + edges[0] * r[POS_A] + edges[1] * r[POS_B];
                let v = base_velocity + spreads[0] * r[VEL] + spreads[1] * r[VEL + 1] + spreads[2] * r[VEL + 2];
                draw(p, age, life, r[SIZE], [r[COL_A], r[COL_B]], p0, v, None, None, &mut out);
            }
            age -= self.interval;
            if age < 0.0 {
                break;
            }
        }
        out
    }
}

/// A live particle's sprites (the VU1 routines alike): its size from the
/// base, a spread × r and the change × age / life; its colour from the
/// base, the two spreads × r and the change × age over the longest life
/// (RGB clamped); its place ([`place`]) with the drift; its trail's copies.
/// With a `tint` (routine 320) the colour's base is multiplied by it and
/// RGB clamped at 1 (128) rather than 255 / 128; `alpha_spread`, if set,
/// replaces the first spread's alpha after the base was made (the slides'
/// dust, `+0x12C`).
#[allow(clippy::too_many_arguments)]
fn draw(p: &ParticleParams, age: f32, life: f32, size_r: f32, colour_r: [f32; 2], p0: Vec3, v: Vec3, tint: Option<Vec4>, alpha_spread: Option<f32>, out: &mut Vec<Particle>) {
    let ts = p.time_scale;
    let [c0, c1, s1, s2] = p.colours;
    let size = p.size - 1.5 * p.size_spread + p.size_spread * size_r + (p.size_end - p.size) * age / life;
    let base = c0 - (s1 + s2) * 1.5;
    let s1 = alpha_spread.map_or(s1, |a| s1.with_w(a));
    let colour = base * tint.unwrap_or(Vec4::ONE) + s1 * colour_r[0] + s2 * colour_r[1] + (c1 - c0) / (p.longest() * ts) * age;
    let colour = match tint {
        None => colour.clamp(Vec4::ZERO, Vec4::splat(255.0 / 128.0)),
        Some(_) => colour.max(Vec4::ZERO).min(Vec4::new(1.0, 1.0, 1.0, f32::MAX)),
    };
    let drift = p.drift / (ts * ts);
    let fade = 1.0 / p.trail.max(1) as f32;
    for k in 0..p.trail.max(1) {
        let t = age - k as f32 * p.trail_gap * ts;
        out.push(Particle { pos: place(p0, v, drift, t), size, colour: colour.with_w(colour.w * (1.0 - k as f32 * fade)) });
    }
}

/// A DynamicParticleModifier's emitter (native 26, `0x2FEBC0` → `0x3557D8`
/// → `0x345758`; the emitter `0x3706A0`, set up by `0x370908`): it keeps a
/// ring of one slot a tick (`ceil(span × 60)`, the span its emitting time or
/// for ever its longest life). Each tick (`0x345A58` → `0x370C10`) the next
/// slot takes where its instance's model object is now and that object's
/// turn of the record's velocity, and a seed while it emits (none when it
/// has stopped). Its particles follow (VU1 `0x439664` routine 162, from
/// `0x380058`'s sibling `0x3802E0`): `count` from each slot, between it and
/// the slot before. The fireworks' trails.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DynamicEmitter {
    /// The record (its velocity moved out to [`DynamicEmitter::velocity`]).
    pub params: ParticleParams,
    /// The record's velocity, in the object's frame (`+0x50`).
    pub velocity: Vec3,
    /// The model object it rides (word 55) and an offset in its frame
    /// (56–58).
    pub object: usize,
    pub offset: Vec3,
    /// The ring: place, velocity (world, cm/s) and seed (none: empty).
    pub slots: Vec<(Vec3, Vec3, Option<u32>)>,
    /// The slot written next (`+0x17C`, counting down).
    pub head: usize,
    /// No more births (`+0x14`); it ends once its slots are empty.
    pub stopped: bool,
    /// The flipbook's frame (`+0x10`).
    pub flip: f32,
    /// What it was seeded with, and its own generator for slot seeds.
    pub seed: u32,
    rng: u32,
    /// A colour a slot (`+0x204`, RGBA bytes as fractions), for the slides'
    /// dust: drawn by routine 320 instead of 162.
    pub tints: Option<Vec<Vec4>>,
    /// The first colour spread's alpha, set from outside (the slide
    /// piece's alpha, `+0x12C`).
    pub alpha_spread: Option<f32>,
}

impl DynamicEmitter {
    pub fn new(mut params: ParticleParams, object: usize, offset: Vec3, seed: u32) -> Self {
        let velocity = std::mem::replace(&mut params.velocity, Vec3::ZERO);
        let span = if params.duration < 0.0 { params.longest() } else { params.duration };
        let n = ((span * 60.0).ceil() as usize).max(1);
        DynamicEmitter { params, velocity, object, offset, slots: vec![(Vec3::ZERO, Vec3::ZERO, None); n], head: 0, stopped: false, flip: 0.0, seed, rng: seed | 1, tints: None, alpha_spread: None }
    }

    /// A slide piece's dust (`slide_start`: `dynemitter_setup` on the
    /// record as it is, its velocity kept in the block), placed and tinted
    /// each tick by [`DynamicEmitter::tick_at`].
    pub fn coloured(params: ParticleParams, seed: u32) -> Self {
        let mut e = DynamicEmitter::new(params, 0, Vec3::ZERO, seed);
        e.params = params;
        e.velocity = Vec3::ZERO;
        e.tints = Some(vec![Vec4::ONE; e.slots.len()]);
        e
    }

    /// The sprites' cap, in multiples of the usual 64 pixels: routine 320
    /// lets the dust's grow to 128.
    pub fn sprite_cap(&self) -> f32 {
        if self.tints.is_some() { 2.0 } else { 1.0 }
    }

    /// A tick with its object's matrix now (`0x3459C0`: the place is the
    /// matrix × the offset, the velocity the matrix × the record's).
    pub fn tick(&mut self, object: Mat4, dt: f32) {
        self.tick_at(object.transform_point3(self.offset), object.transform_vector3(self.velocity), Vec4::ONE, dt);
    }

    /// A tick at a place, with a velocity and, for a tinted emitter, the
    /// slot's colour (`dynemitter_tick_coloured` `0x371300`: each channel
    /// × 255 into a byte; `dynemitter_tick` `0x370C10`).
    pub fn tick_at(&mut self, place: Vec3, velocity: Vec3, colour: Vec4, dt: f32) {
        let mut rng = self.rng;
        self.tick_drawing(place, velocity, colour, dt, &mut || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            rng
        });
        self.rng = rng;
    }

    /// [`DynamicEmitter::tick_at`] with the slot's seed drawn by `draw`, as
    /// `dynemitter_tick` draws it from `rand_clock` (`0x317518`) while it
    /// emits: the draw's low 23 bits, the mantissa of a float in [1, 2).
    pub fn tick_drawing(&mut self, place: Vec3, velocity: Vec3, colour: Vec4, dt: f32, draw: &mut impl FnMut() -> u32) {
        if let Some(t) = &mut self.tints {
            t[self.head] = (colour * 255.0).clamp(Vec4::ZERO, Vec4::splat(255.0)).floor() / 255.0;
        }
        let seed = (!self.stopped).then(|| draw() & 0x7F_FFFF);
        self.slots[self.head] = (place, velocity, seed);
        self.head = self.head.checked_sub(1).unwrap_or(self.slots.len() - 1);
        let p = &self.params;
        self.flip += p.frame_rate * dt;
        if p.frames as i32 <= self.flip as i32 {
            self.flip = 0.0;
        }
    }

    /// Whether it has stopped and its last particles have gone.
    pub fn done(&self) -> bool {
        self.stopped && self.slots.iter().all(|s| s.2.is_none())
    }

    pub fn texture(&self) -> u32 {
        self.params.texture + self.flip.max(0.0) as u32
    }

    /// The particles now (routine 162): the slots youngest first, particle j
    /// at age j × the birth interval; each slot's `count` particles part of
    /// the way (k / count) toward the slot before, from one random chain
    /// seeded by the slot (nine steps a particle: the two edges, the three
    /// velocity spreads, the two colour spreads, the size, the life). The
    /// block is the world's (the shape isn't turned by the object), and the
    /// slot's velocity goes in as it is, not divided by the time scale.
    pub fn particles(&self) -> Vec<Particle> {
        let mut out = Vec::new();
        self.particles_with(|p, _, _| out.push(p));
        out
    }

    /// [`DynamicEmitter::particles`] with each one's velocity (world, cm/s:
    /// the rate of [`place`] at its age) and a key that stays the particle's
    /// while it lives (its slot's seed, its place in the slot and its trail
    /// copy). For drawings of the particles that aren't the game's (mods);
    /// the particles and their order are [`DynamicEmitter::particles`]'.
    pub fn particles_moving(&self) -> Vec<(Particle, Vec3, u32)> {
        let mut out = Vec::new();
        self.particles_with(|p, v, key| out.push((p, v, key)));
        out
    }

    fn particles_with(&self, mut each: impl FnMut(Particle, Vec3, u32)) {
        let p = &self.params;
        let mut out = Vec::new();
        let (n, c) = (self.slots.len(), p.count.max(1) as usize);
        let ts = p.time_scale;
        let span = if p.duration < 0.0 { p.longest() } else { p.duration };
        let interval = span * ts / (c * n) as f32;
        let corner = p.centre - (p.edge_a + p.edge_b) * 1.5;
        let spreads = p.spread.map(|s| s / ts);
        // The record's own velocity (zero once moved out to the slots').
        let base = p.velocity / ts - (spreads[0] + spreads[1] + spreads[2]) * 1.5;
        for s in 0..n {
            let (pos, vel, seed) = self.slots[(self.head + 1 + s) % n];
            let Some(mut r) = seed else { continue };
            let slot_seed = r;
            let (next_pos, next_vel, _) = self.slots[(self.head + 2 + s) % n];
            let tints = self.tints.as_ref().map(|t| (t[(self.head + 1 + s) % n], t[(self.head + 2 + s) % n]));
            for k in 0..c {
                let mut q = [0.0; 9];
                for q in &mut q {
                    r = rnext(r);
                    *q = unit(r);
                }
                let age = (s * c + k) as f32 * interval;
                let life = (p.life - 1.5 * p.life_spread + p.life_spread * q[8]) * ts;
                if age >= life {
                    continue;
                }
                let f = k as f32 / c as f32;
                let p0 = pos.lerp(next_pos, f) + corner + p.edge_a * q[0] + p.edge_b * q[1];
                let v = vel.lerp(next_vel, f) + base + spreads[0] * q[2] + spreads[1] * q[3] + spreads[2] * q[4];
                out.clear();
                draw(p, age, life, q[7], [q[5], q[6]], p0, v, tints.map(|(a, b)| a.lerp(b, f)), self.alpha_spread, &mut out);
                let drift = p.drift / (ts * ts);
                for (j, particle) in out.drain(..).enumerate() {
                    // The rate of `place` at the copy's age, a clock unit
                    // being 1 / ts s.
                    let t = age - j as f32 * p.trail_gap * ts;
                    let d = if t < 2.7 { 2.0 * 0.113 * t - 0.73 } else { 0.0 };
                    let velocity = (drift + (drift - v) * d) * ts;
                    each(particle, velocity, slot_seed ^ ((k as u32) << 23) ^ ((j as u32) << 28));
                }
            }
        }
    }
}

/// A MultiParticle (natives 105 and 106; one of the manager's four slots,
/// `[gp+0xF50]`; `0x3578A0`): one emitter, built in its own frame
/// (`0x357AE8`), ticked once (`0x357BE8`) and drawn at each of its
/// instances' places, moved but not turned (`0x357D28` → `0x3703C8`): the
/// same particles at every one. The road flares.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MultiParticle {
    pub emitter: Emitter,
    /// How many instances it takes (record word 55; 128).
    pub capacity: usize,
    /// Its instances, in the order they came.
    pub instances: Vec<u32>,
}

impl MultiParticle {
    pub fn new(emitter: Emitter, capacity: usize) -> Self {
        MultiParticle { emitter, capacity, instances: Vec::new() }
    }

    /// Native 106 (`0x357C80`): appended while there's room; the same
    /// instance can come twice.
    pub fn add(&mut self, id: u32) {
        if self.instances.len() < self.capacity {
            self.instances.push(id);
        }
    }

    /// Native 106 with parameter 2 set (`0x357C08`). The game compares the
    /// low byte of each stored id (index << 8 | location: the location)
    /// with the whole id it's given, so only instance 0 matches, and then
    /// every entry does: taking out instance 0 empties the list, any other
    /// takes out nothing (the flares stay on).
    pub fn remove(&mut self, location: u8, id: u32) {
        if (id << 8) | u32::from(location) == u32::from(location) {
            self.instances.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A MultiParticle takes instances while there's room, the same one
    /// twice; taking one out works only for instance 0, and then empties it.
    #[test]
    fn a_multiparticle_keeps_its_instances() {
        let e = Emitter::new(ParticleParams::from_words(&default_words()), Mat4::IDENTITY, 3);
        let mut m = MultiParticle::new(e, 3);
        for id in [5, 7, 5, 9] {
            m.add(id);
        }
        assert_eq!(m.instances, [5, 7, 5]);
        m.remove(8, 7);
        assert_eq!(m.instances.len(), 3);
        m.remove(8, 0);
        assert!(m.instances.is_empty());
    }

    /// A dynamic emitter carried along a line leaves a trail along it, the
    /// youngest particles nearest the carrier; stopped, it fades out.
    #[test]
    fn a_dynamic_emitter_trails_its_object() {
        let mut w = default_words();
        (w[0], w[5], w[3]) = (2.0, 0.5, 1.0);
        (w[41], w[45]) = (0.0, 0.0);
        let mut e = DynamicEmitter::new(ParticleParams::from_words(&w), 0, Vec3::ZERO, 5);
        assert_eq!(e.slots.len(), 30);
        for k in 0..20 {
            e.tick(Mat4::from_translation(Vec3::X * (100.0 * k as f32)), 1.0 / 60.0);
        }
        let ps = e.particles();
        assert_eq!(ps.len(), 40);
        // The first two come from the newest slot, at the carrier.
        assert!((ps[0].pos.x - 1900.0).abs() < 1.0);
        assert!(ps.iter().all(|p| p.pos.x >= -1.0 && p.pos.x <= 1901.0));
        e.stopped = true;
        for _ in 0..30 {
            e.tick(Mat4::IDENTITY, 1.0 / 60.0);
        }
        assert!(e.done() && e.particles().is_empty());
    }

    /// The particles with their motion are the particles; each velocity is
    /// the rate of its place, and a particle's key stays as it ages.
    #[test]
    fn a_dynamic_emitters_motion_is_its_places_rate() {
        let mut w = default_words();
        (w[0], w[5], w[3]) = (2.0, 0.5, 1.0);
        let mut e = DynamicEmitter::new(ParticleParams::from_words(&w), 0, Vec3::ZERO, 5);
        e.velocity = Vec3::new(300.0, 0.0, 50.0);
        for k in 0..20 {
            e.tick(Mat4::from_translation(Vec3::X * (100.0 * k as f32)), 1.0 / 60.0);
        }
        let moving = e.particles_moving();
        assert_eq!(moving.iter().map(|m| m.0).collect::<Vec<_>>(), e.particles());
        e.stopped = true;
        e.tick(Mat4::IDENTITY, 1.0 / 60.0);
        let later = e.particles_moving();
        // A slot's particles one slot older: the span over the slots, in seconds.
        let dt = e.params.longest() / e.slots.len() as f32;
        let mut matched = 0;
        for (p, v, key) in &moving {
            let Some((q, v2, _)) = later.iter().find(|l| l.2 == *key) else { continue };
            let rate = (q.pos - p.pos) / dt;
            let mean = (*v + *v2) / 2.0;
            assert!((rate - mean).length() <= 0.02 * mean.length().max(100.0), "{rate} vs {mean}");
            matched += 1;
        }
        assert!(matched > 10, "{matched}");
    }

    #[test]
    fn the_r_register_shifts_and_feeds_back() {
        assert_eq!(rnext(1), 2);
        assert_eq!(rnext(1 << 4), (1 << 5) | 1);
        assert_eq!(rnext(1 << 22), 1);
        assert_eq!(unit(0), 1.0);
    }

    /// Thrown up at 10 m/s with no drift and a time scale of 1: it rises
    /// 0.73 t − 0.113 t² metres a 10 m/s, and stays put after 2.7 s.
    #[test]
    fn drag_slows_a_throw() {
        let v = Vec3::new(0.0, 0.0, 1000.0);
        let z = |t: f32| place(Vec3::ZERO, v, Vec3::ZERO, t).z;
        assert!((z(1.0) - 1000.0 * (0.73 - 0.113)).abs() < 1e-3);
        assert!((z(2.7) - z(10.0)).abs() < 1e-3);
        // A drift is the velocity it settles to.
        let a = Vec3::new(0.0, 0.0, -500.0);
        let fall = place(Vec3::ZERO, v, a, 5.0) - place(Vec3::ZERO, v, a, 4.0);
        assert!((fall.z + 500.0).abs() < 1e-3);
    }

    /// For ever: full from the start (all but the oldest, whose age is its
    /// life); as the window slides, each particle keeps its randoms.
    #[test]
    fn an_endless_emitter_slides_its_window() {
        let mut w = default_words();
        w[0] = 20.0;
        w[3] = 1.5;
        w[4] = 100.0;
        w[51] = 300.0;
        w[5] = 2.0;
        w[20] = 1000.0;
        w[32] = -3000.0;
        let mut e = Emitter::new(ParticleParams::from_words(&w), Mat4::IDENTITY, 7);
        let before = e.particles();
        assert_eq!(before.len(), 19);
        assert!(before.iter().all(|p| p.size >= 100.0 && p.size <= 300.0));
        // It starts at the cycle: a moment later the oldest is dropped and
        // the first drawn is the same particle, a moment older.
        e.tick(1e-3);
        let after = e.particles();
        assert_eq!(after.len(), 20);
        let (a, b) = (after[0].pos, before[0].pos);
        assert!(a.distance(b) < 2.0, "{a} vs {b}");
    }

    /// A burst that emits for 0.2 s is over after its last life; a trail
    /// fades along its copies.
    #[test]
    fn a_burst_ends_and_trails_fade() {
        let mut w = default_words();
        w[0] = 10.0;
        w[1] = 4.0;
        w[8] = 0.05;
        w[2] = 0.2;
        w[5] = 1.0;
        (w[41], w[45]) = (0.0, 0.0);
        let mut e = Emitter::new(ParticleParams::from_words(&w), Mat4::IDENTITY, 1);
        e.tick(0.1);
        let ps = e.particles();
        assert_eq!(ps.len() % 4, 0);
        let alphas: Vec<f32> = ps[..4].iter().map(|p| p.colour.w).collect();
        assert_eq!(alphas, [1.0, 0.75, 0.5, 0.25]);
        e.tick(1.2);
        assert!(e.done() && e.particles().is_empty());
    }
}
