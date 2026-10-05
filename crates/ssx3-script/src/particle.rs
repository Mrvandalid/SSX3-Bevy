//! Particle emitters (natives 16, 25, 26; `docs/code/scripts.md`,
//! *Particles*). The game keeps no particles: an emitter's clock runs on the
//! EE (`0x3702C8`) and every particle is drawn from it in closed form, its
//! randoms re-drawn each cycle. The record's meaning and the emitter's
//! timing, shape, velocities, colours and sizes are read
//! (`0x370120`, `0x36C738`, `0x36FB98`, `0x36C940`, `0x36CE58`); the
//! drawing that evaluates a particle runs on VU1 and isn't read, so the
//! motion here (velocity and acceleration, no drag) and the colour and
//! size curves (linear over the longest life) stand in for it.

use glam::{Mat4, Vec3, Vec4};

/// A particle record (0xE0 bytes, 56 words; defaults `0x4FB040`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleParams {
    /// Word 0: the particles alive in a cycle.
    pub count: u32,
    /// 1: flags (8 on the rockets and boosts; not read).
    pub flags: i32,
    /// 2: how long it emits (s); negative: for ever.
    pub duration: f32,
    /// 3: a time scale the velocities and acceleration are divided by
    /// (the same motion in its own units).
    pub time_scale: f32,
    /// 4, 51, 6: a particle's size at birth and at the end (cm), and a
    /// random spread on it.
    pub size: f32,
    pub size_end: f32,
    pub size_spread: f32,
    /// 5 and 7: its life (s) and a random spread on it.
    pub life: f32,
    pub life_spread: f32,
    /// 8: 0.012 mostly (0.032 for blown snow); kept with the time scale
    /// (`+0x34`), probably drag; not used here.
    pub drag: f32,
    /// 9–11, 12–14, 15–17: where it emits from, in its instance's frame: a
    /// parallelogram about a centre with two edges.
    pub centre: Vec3,
    pub edge_a: Vec3,
    pub edge_b: Vec3,
    /// 18–20 and 21–29: a velocity (cm/s, the instance's frame) and three
    /// random spreads on it.
    pub velocity: Vec3,
    pub spread: [Vec3; 3],
    /// 30–32: an acceleration (cm/s², world).
    pub accel: Vec3,
    /// 33–48: four colours, each alpha then RGB (0–1): at birth, at the
    /// end, and two random spreads on it.
    pub colours: [Vec4; 4],
    /// 49: the texture, an index into `particle.ssh`'s 81 ([`TEXTURES`]).
    pub texture: u32,
    /// 50: 0 on the sparks and fireworks, 1 on mist, spray and snow (taken
    /// for additive and alpha blending).
    pub blend: i32,
    /// 52 and 53: frames of a flipbook and their rate (not drawn).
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
            flags: w[1] as i32,
            duration: w[2],
            time_scale: w[3],
            size: w[4],
            life: w[5],
            size_spread: w[6],
            life_spread: w[7],
            drag: w[8],
            centre: v(9),
            edge_a: v(12),
            edge_b: v(15),
            velocity: v(18),
            spread: [v(21), v(24), v(27)],
            accel: v(30),
            colours: [c(33), c(37), c(41), c(45)],
            texture: w[49].max(0.0) as u32,
            blend: w[50] as i32,
            size_end: w[51],
            frames: w[52],
            frame_rate: w[53],
        }
    }

    /// The longest life, and the clock's whole run (`0x370120`): emitting
    /// for ever, a cycle of the longest life; else the time it emits and
    /// the longest life after.
    pub fn longest(&self) -> f32 {
        self.life + self.life_spread * 0.5
    }

    fn run(&self) -> f32 {
        if self.duration < 0.0 { self.longest() } else { self.duration + self.longest() }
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

/// An emitter: its parameters, the frame it was made in (its instance's,
/// unscaled) and its clock.
#[derive(Debug, Clone, PartialEq)]
pub struct Emitter {
    pub params: ParticleParams,
    pub frame: Mat4,
    /// Seconds since it began (emitting for ever, it starts a cycle in,
    /// full: `0x36CF18`).
    pub time: f32,
    /// A seed for its randoms.
    pub seed: u32,
}

/// A particle to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    pub pos: Vec3,
    pub size: f32,
    pub colour: Vec4,
}

impl Emitter {
    pub fn new(params: ParticleParams, frame: Mat4, seed: u32) -> Self {
        let time = if params.duration < 0.0 { params.longest() } else { 0.0 };
        Emitter { params, frame, time, seed }
    }

    /// A tick (`0x3702C8`).
    pub fn tick(&mut self, dt: f32) {
        self.time += dt;
    }

    /// Whether it has run its course (its modifier's `+0x1E4`).
    pub fn done(&self) -> bool {
        self.params.duration >= 0.0 && self.time >= self.params.run()
    }

    /// The particles now. Particle k is born every `run / count` seconds
    /// after the last (`0x36C738`); emitting for ever, the births repeat
    /// each cycle with new randoms (`0x36CF68`).
    pub fn particles(&self) -> Vec<Particle> {
        let p = &self.params;
        let mut out = Vec::new();
        if p.count == 0 || self.done() {
            return out;
        }
        let run = p.run();
        let interval = run / p.count as f32;
        let longest = p.longest().max(1e-3);
        for k in 0..p.count {
            let since = self.time - k as f32 * interval;
            if since < 0.0 {
                continue;
            }
            let (cycle, age) = if p.duration < 0.0 { ((since / run) as u32, since % run) } else { (0, since) };
            if p.duration >= 0.0 && k as f32 * interval > p.duration {
                continue;
            }
            let mut rng = Rng(self.seed ^ k.wrapping_mul(0x9E37_79B9) ^ cycle.wrapping_mul(0x85EB_CA6B));
            let mut r = || rng.next() - 0.5;
            let life = p.life + p.life_spread * r();
            if age >= life {
                continue;
            }
            let local = p.centre + p.edge_a * r() + p.edge_b * r();
            let velocity = p.velocity + p.spread[0] * r() + p.spread[1] * r() + p.spread[2] * r();
            let f = (age / longest).min(1.0);
            let colour = (p.colours[0] + p.colours[2] * r() + p.colours[3] * r() + (p.colours[1] - p.colours[0]) * f).clamp(Vec4::ZERO, Vec4::ONE);
            let size = (p.size + p.size_spread * r() + (p.size_end - p.size) * f).max(0.0);
            let pos = self.frame.transform_point3(local) + self.frame.transform_vector3(velocity) * age + p.accel * (0.5 * age * age);
            out.push(Particle { pos, size, colour });
        }
        out
    }
}

/// A small xorshift for a particle's randoms (the game's are drawn per
/// cycle, `0x36CF40`; not the same numbers).
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        let mut x = self.0 | 1;
        for _ in 0..2 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
        }
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fountain for ever: full from the start, every particle within its
    /// life, falling under gravity from where it was thrown up.
    #[test]
    fn an_endless_emitter_starts_full() {
        let mut w = default_words();
        w[0] = 20.0;
        w[4] = 100.0;
        w[51] = 300.0;
        w[5] = 2.0;
        w[20] = 1000.0;
        w[32] = -3000.0;
        let e = Emitter::new(ParticleParams::from_words(&w), Mat4::IDENTITY, 7);
        let ps = e.particles();
        assert_eq!(ps.len(), 20);
        assert!(ps.iter().all(|p| p.pos.z <= 1000.0 * 1000.0 / 6000.0 + 1.0 && p.size >= 100.0 && p.size <= 300.0));
        // A burst that emits for 0.2 s is over after its last life.
        let mut w = default_words();
        w[0] = 10.0;
        w[2] = 0.2;
        w[5] = 1.0;
        let mut e = Emitter::new(ParticleParams::from_words(&w), Mat4::IDENTITY, 1);
        e.tick(0.1);
        assert!(!e.particles().is_empty());
        e.tick(1.2);
        assert!(e.done() && e.particles().is_empty());
    }
}
