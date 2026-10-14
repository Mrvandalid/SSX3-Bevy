//! The board's sparks, grind flashes and dust (the rider's effects object at
//! machine `+0x470`, "Board Spark Emitter"; `docs/code/effects.md`, *Sparks,
//! grind flashes and board dust*). `fx_sparks_init` (`0x2DA0B8`) builds a
//! dynamic emitter for the dust (the spray's kind, [`crate::spray::Emitter`],
//! drawn by the tinted routine 320) and an emitter block for the sparks
//! ([`ssx3_script::particle::Emitter`], set up in code and drawn by routine
//! 0 every frame they're on); `fx_sparks_step` (`0x2DA8F0`) runs them each
//! tick and picks the three flashes' places; `fx_sparks_draw` (`0x2DB1A0`)
//! draws the dust's ring, the sparks and the flashes. Places and velocities
//! in the game's axes (cm, cm/s, Z up); colours as the records keep them
//! (1.0 the GS's 128).

use glam::{Mat4, Vec3, Vec4};
use ssx3_script::particle::{Emitter as Block, Particle, ParticleParams};

use crate::spray::{Bone, Emitter, r};
use crate::trail::FxRand;
use ssx3_script::rand::Rand;

/// The step (s): the sparks' slide (1 / the frame rate, 60) and the dust's
/// ticks (gp−0x3C74, gp−0x3C70: 0.016666668).
pub const DT: f32 = 0.016_666_668;

/// The texture the sparks and the flashes draw (`fx_sparks_reset`: the
/// renderer's texture 22, `sprk`).
pub const SPARK_TEXTURE: u32 = 22;

/// Surface word 34 (`+0x88`, `surfaces_build`): dust off the board while
/// grinding: surfaces 0–4, 9, 11, 13 and 14.
pub fn grind_dust(surface: u16) -> bool {
    matches!(surface, 0..=4 | 9 | 11 | 13 | 14)
}

/// Surface word 35 (`+0x8C`): sparks: surfaces 7, 8, 10 and 16–18.
pub fn sparky(surface: u16) -> bool {
    matches!(surface, 7 | 8 | 10 | 16..=18)
}

/// The dust's record (`mEmitterData`, 0xD8 bytes, written word by word by
/// `fx_sparks_init`): one particle a slot for ever, 6 cm (spread 6, no
/// change) for 4 s, thrown up at 600 cm/s (spreads 200, 200, 100) and
/// settling at 800 cm/s down; white fading to clear brown; `tmb1`–`tmb8`
/// at 27 frames a second, alpha blended.
pub fn dust_record() -> ParticleParams {
    ParticleParams {
        count: 1,
        trail: 0,
        duration: -1.0,
        time_scale: 1.0,
        size: 6.0,
        size_end: 6.0,
        size_spread: 6.0,
        life: 4.0,
        life_spread: 0.0,
        trail_gap: 0.0,
        centre: Vec3::ZERO,
        edge_a: Vec3::ZERO,
        edge_b: Vec3::ZERO,
        velocity: Vec3::new(0.0, 0.0, 600.0),
        spread: [Vec3::new(200.0, 0.0, 0.0), Vec3::new(0.0, 200.0, 0.0), Vec3::new(0.0, 0.0, 100.0)],
        drift: Vec3::new(0.0, 0.0, -800.0),
        colours: [Vec4::ONE, Vec4::new(0.2156, 0.18, 0.137, 0.0), Vec4::ZERO, Vec4::ZERO],
        texture: 14,
        blend: 1,
        frames: 8.0,
        frame_rate: 27.0,
    }
}

/// The sparks' colours (`emitter_colours`, RGBA in the GS's 0–255): blue
/// white cooling to red, or magenta while the trick level's timer runs.
const COLD: Vec4 = Vec4::new(77.0, 77.0, 255.0, 153.0);
const HOT: Vec4 = Vec4::new(255.0, 51.0, 51.0, 102.0);
const UBER_COLD: Vec4 = Vec4::new(255.0, 0.0, 255.0, 153.0);
const UBER_HOT: Vec4 = Vec4::new(255.0, 0.0, 255.0, 102.0);

/// The sparks' block as `fx_sparks_init` sets it up: `emitter_timing` (30
/// particles over a 0.4 s cycle, 8 trail copies 0.012 s apart, time scale
/// 1.5, drift 3000 cm/s down), `emitter_sizes` (7.5 cm shrinking to
/// nothing, spread 7.5), `emitter_lives` (0.1–0.194 s), the per-birth offset
/// cleared and the clock at 0; each step sets the velocity (400 cm/s up,
/// spreads of 600 on each axis), the colours and the shape.
fn spark_block(clock: &mut Rand) -> Block {
    let (shortest, longest) = (0.1f32, 0.194f32);
    let params = ParticleParams {
        count: 30,
        trail: 8,
        duration: -1.0,
        time_scale: 1.5,
        size: 7.5,
        size_end: 0.0,
        size_spread: 7.5,
        // `emitter_lives(0.1, 0.194)`: lives uniform between the two, the
        // record's life and spread being their middle and their gap.
        life: (shortest + longest) * 0.5,
        life_spread: longest - shortest,
        trail_gap: 0.012,
        centre: Vec3::ZERO,
        edge_a: Vec3::ZERO,
        edge_b: Vec3::ZERO,
        velocity: Vec3::new(0.0, 0.0, 400.0),
        spread: [Vec3::new(600.0, 0.0, 0.0), Vec3::new(0.0, 600.0, 0.0), Vec3::new(0.0, 0.0, 600.0)],
        drift: Vec3::new(0.0, 0.0, -3000.0),
        colours: [COLD / 128.0, HOT / 128.0, Vec4::ZERO, Vec4::ZERO],
        texture: SPARK_TEXTURE,
        blend: 0,
        frames: 1.0,
        frame_rate: 0.0,
    };
    let mut block = Block::drawing(params, Mat4::IDENTITY, &mut || clock.draw());
    // `emitter_timing`'s birth interval from the 0.4 s cycle, not the
    // lives; `emitter_set_clock(0)`.
    block.interval = 0.4 * 1.5 / 30.0;
    block.clock = 0.0;
    block
}

/// What the step reads of its rider each tick (game axes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    /// The velocity (`C+0x1E0`) and the frame's side axis (`C+0x1A0`).
    pub velocity: Vec3,
    pub side: Vec3,
    /// Grinding a rail (physics mode 4).
    pub grinding: bool,
    /// The surface type (`C+0x438`) and the ground point (`C+0x460`).
    pub surface: u16,
    pub ground_point: Vec3,
    /// `board_childg`'s matrix (`C+0x8A4`, the second bone table): its X
    /// axis along the board, its Z across.
    pub board: Bone,
    /// The view record's ground colour (A, R, G, B; `+0x28`).
    pub ground: [f32; 4],
    /// The trick level's timer (`C+0x2F0`, s).
    pub trick_timer: f32,
}

/// A rider's sparks, flashes and dust.
#[derive(Debug, Clone, PartialEq)]
pub struct Sparks {
    /// The dust's ring (`+0x20`, its record `+0x24`).
    pub dust: Emitter,
    /// The sparks' block (`+0x28`).
    pub block: Block,
    /// Where they come from this tick (`+0x10`): the ground point a
    /// hundredth of a second ahead.
    pub place: Vec3,
    /// The sparks (`+0x70`), the flashes (`+0x74`) and the dust (`+0x78`)
    /// on this tick.
    pub sparking: bool,
    pub flashing: bool,
    pub dusting: bool,
    /// The three flashes' places (`+0x30`) and half sizes (`+0x60`, cm).
    pub flashes: [(Vec3, f32); 3],
}

impl Sparks {
    /// `fx_sparks_init` and `fx_sparks_reset` (everything off, the place at
    /// the origin): the block's nine seeds (`emitter_seeds`) and then the
    /// dust's flipbook frame (`dynemitter_setup`) drawn from `clock`
    /// (`rand_clock`), in that order.
    pub fn new(clock: &mut Rand) -> Self {
        let block = spark_block(clock);
        Sparks {
            dust: Emitter::new(dust_record(), clock, true),
            block,
            place: Vec3::ZERO,
            sparking: false,
            flashing: false,
            dusting: false,
            flashes: [(Vec3::ZERO, 0.0); 3],
        }
    }

    /// `fx_sparks_reset` (`0x2DA7A0`, from `machine_reset`): the sparks,
    /// flashes and dust off (`+0x70`–`+0x78`), the place at the origin
    /// (`+0x10`); its two render states set again (the draw's own here).
    pub fn reset(&mut self) {
        self.sparking = false;
        self.flashing = false;
        self.dusting = false;
        self.place = Vec3::ZERO;
    }

    /// A step (`fx_sparks_step`).
    pub fn step(&mut self, i: &Input, rand: &mut FxRand, clock: &mut Rand) {
        // The sparks' clock slides on whether they show or not.
        self.block.tick(DT);
        self.sparking = false;
        self.flashing = false;
        self.dusting = false;
        let speed = i.velocity.length();
        // Above 10 km/h: sparks on a surface with word 35, flashes too
        // while grinding one; dust grinding a surface with word 34, or on
        // surface 9.
        if speed > 277.77777 {
            if sparky(i.surface) {
                self.sparking = true;
                self.flashing = i.grinding;
            }
            self.dusting = i.grinding && grind_dust(i.surface) || i.surface == 9;
        }
        let place = i.ground_point + i.velocity * 0.01;
        self.place = place;
        if self.dusting {
            // Brown on surface 9 and rarer, else the ground's colour × 2.
            let (colour, cap) = if i.surface == 9 {
                (Vec4::new(0.2156, 0.18, 0.137, 1.0), 0.1)
            } else {
                (Vec4::new(i.ground[1] * 2.0, i.ground[2] * 2.0, i.ground[3] * 2.0, 1.0), 0.6)
            };
            // Thrown a quarter of the speed either way along the side.
            let throw = i.side * speed * 0.25;
            let chance = (speed / 1666.6667 * 0.1).min(cap);
            let k = r(rand);
            let velocity = (i.velocity * 1.2 + throw) - throw * (k + k);
            let emit = r(rand) < chance;
            self.dust.tick(place, Some(velocity), Some(colour), emit, clock);
        } else {
            self.dust.tick(place, None, None, false, clock);
        }
        if self.sparking {
            let p = &mut self.block.params;
            let (cold, hot) = if i.trick_timer > 0.0 { (UBER_COLD, UBER_HOT) } else { (COLD, HOT) };
            p.colours = [cold / 128.0, hot / 128.0, Vec4::ZERO, Vec4::ZERO];
            // The shape (`0x36CA38`): the place ± a ± b, a across the board
            // and b along it, 10 and 10 cm on a rail, 15 and 90 otherwise.
            let (across, along) = if i.grinding { (10.0, 10.0) } else { (15.0, 90.0) };
            p.centre = place;
            p.edge_a = i.board[2] * across * 2.0;
            p.edge_b = i.board[0] * along * 2.0;
        }
        // A flash on three steps in ten: three sprites 20–30 cm (half) a
        // few cm about the place.
        if self.flashing && r(rand) > 0.7 {
            for f in &mut self.flashes {
                let size = r(rand) * 10.0 + 20.0;
                let x = r(rand) * 8.0 + -4.0;
                let y = r(rand) * 8.0 + -4.0;
                let z = r(rand) * 8.0 + -4.0;
                *f = (place + Vec3::new(x, y, z), size);
            }
        } else {
            self.flashing = false;
        }
    }

    /// The dust's particles and texture, while its ring has live slots.
    pub fn dust_particles(&self) -> Option<(u32, Vec<Particle>)> {
        self.dust.live().then(|| (self.dust.ring.texture(), self.dust.ring.particles()))
    }

    /// The sparks' particles (texture [`SPARK_TEXTURE`]), on the steps that
    /// turned them on.
    pub fn spark_particles(&self) -> Vec<Particle> {
        if self.sparking { self.block.particles() } else { Vec::new() }
    }

    /// The flashes (place, half size; texture [`SPARK_TEXTURE`], white),
    /// on the steps that flashed.
    pub fn flash_sprites(&self) -> &[(Vec3, f32)] {
        if self.flashing { &self.flashes } else { &[] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rider grinding (or riding) along +X at `speed` on `surface`.
    fn rider(speed: f32, surface: u16, grinding: bool) -> Input {
        Input {
            velocity: Vec3::new(speed, 0.0, 0.0),
            side: Vec3::Y,
            grinding,
            surface,
            ground_point: Vec3::new(1000.0, 0.0, 50.0),
            board: [Vec3::X, Vec3::Z, Vec3::Y, Vec3::new(1000.0, 0.0, 55.0)],
            ground: [0.5, 0.4, 0.4, 0.5],
            trick_timer: 0.0,
        }
    }

    fn seeded(s: &Sparks) -> usize {
        s.dust.ring.slots.iter().filter(|s| s.2.is_some()).count()
    }

    #[test]
    fn a_metal_rail_sparks_and_flashes() {
        let mut s = Sparks::new(&mut Rand::seeded(1));
        let mut rand = FxRand::default();
        let i = rider(1500.0, 7, true);
        let mut flashes = 0;
        for _ in 0..200 {
            s.step(&i, &mut rand, &mut Rand::seeded(9));
            assert!(s.sparking && !s.dusting);
            flashes += usize::from(s.flashing);
        }
        // Three steps in ten.
        assert!((40..80).contains(&flashes), "{flashes}");
        let sparks = s.spark_particles();
        // 30 a cycle of 0.6 clock units, living 0.15–0.29 of them, 8 copies.
        assert!(!sparks.is_empty() && sparks.len() <= 15 * 8, "{}", sparks.len());
        for p in &sparks {
            assert!((p.pos - s.place).length() < 500.0, "{:?}", p.pos);
            assert!(p.size <= 7.5 * 1.5 + 0.01);
        }
        // The same rail ridden without grinding (a ledge of metal): sparks,
        // no flashes.
        s.step(&rider(1500.0, 7, false), &mut rand, &mut Rand::seeded(9));
        assert!(s.sparking && !s.flashing);
    }

    #[test]
    fn snow_grinds_throw_dust_and_slow_riders_nothing() {
        let mut s = Sparks::new(&mut Rand::seeded(2));
        let mut rand = FxRand::default();
        for _ in 0..240 {
            s.step(&rider(1666.6667, 0, true), &mut rand, &mut Rand::seeded(9));
        }
        assert!(s.dusting && !s.sparking);
        // A slot in ten at 60 km/h, over a ring of 4 s.
        let n = seeded(&s);
        assert!((10..50).contains(&n), "{n}");
        assert_eq!(s.dust.ring.slots.len(), 240);
        s.step(&rider(200.0, 0, true), &mut rand, &mut Rand::seeded(9));
        assert!(!s.dusting && !s.sparking && !s.flashing);
        assert!(s.dust_particles().is_some());
    }

    #[test]
    fn the_trick_timer_turns_the_sparks_magenta() {
        let mut s = Sparks::new(&mut Rand::seeded(3));
        let mut rand = FxRand::default();
        let mut i = rider(1000.0, 8, false);
        i.trick_timer = 5.0;
        s.step(&i, &mut rand, &mut Rand::seeded(9));
        assert_eq!(s.block.params.colours[0], UBER_COLD / 128.0);
        i.trick_timer = 0.0;
        s.step(&i, &mut rand, &mut Rand::seeded(9));
        assert_eq!(s.block.params.colours[1], HOT / 128.0);
    }
}
